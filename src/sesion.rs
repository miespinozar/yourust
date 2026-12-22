// La sesión de YouTube: las cookies de la cuenta, guardadas en el llavero del sistema
// (KWallet en KDE, por el Secret Service), igual que Nimbo guarda sus tokens.
//
// Con la sesión, cada pedido a YouTube lleva:
// - la cabecera `Cookie` con las cookies de la cuenta
// - `Authorization: SAPISIDHASH …`: un SHA-1 de la hora, la cookie SAPISID y la página
//   de origen. Es lo que manda la web de YouTube (yt-dlp hace lo mismo).
//
// Google va CAMBIANDO las cookies de una sesión a medida que se usa (`Set-Cookie` en las
// respuestas), y una copia que nunca toma las nuevas parece robada y se corta. Así que,
// cada respuesta firmada se revisa y las cookies nuevas se guardan.
// Y además, igual que una pestaña de YouTube abierta, cada 10 minutos se
// le piden cookies nuevas a Google con RotateCookies (ver `mantener`). Si Google dice que
// la sesión ya no existe, se confirma dos veces antes de creerle y cerrarla.
//
// Ojo: las cookies son la llave de la cuenta. Nunca van al registro ni a la caché.

use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::Context as _;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::{cache, red};

/// Dónde va en el llavero
const LLAVERO_SERVICIO: &str = "yourust";
const LLAVERO_CUENTA: &str = "sesion-youtube";

/// El cliente web de YouTube Music (el mismo que la búsqueda)
const VERSION_WEB_REMIX: &str = "1.20261006.10.00";

/// El cliente web de YouTube (para preguntar si hay Premium)
const VERSION_WEB: &str = "2.20260708.00.00";

const AGENTE_WEB: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

// ---- La sesión -----------------------------------------------------------------

#[derive(Clone, PartialEq)]
pub struct Sesion {
    /// La cabecera `Cookie` entera ("SAPISID=…; SID=…; …")
    cookies: String,
}

/// Las cookies son la cuenta entera: nunca se muestran, ni en el registro ni en una
/// prueba que falle
impl fmt::Debug for Sesion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Sesion(<oculta>)")
    }
}

/// Lo que se sabe de la cuenta
#[derive(Clone, Debug, PartialEq)]
pub struct Cuenta {
    pub nombre: String,
    pub premium: bool,
}

impl Sesion {
    pub fn new(cookies: &str) -> Self {
        Self {
            cookies: cookies
                .trim()
                .to_owned(),
        }
    }

    /// El valor de una cookie
    fn cookie(&self, nombre: &str) -> Option<&str> {
        self.cookies
            .split(';')
            .filter_map(|par| {
                par.trim()
                    .split_once('=')
            })
            .find(|(clave, _)| *clave == nombre)
            .map(|(_, valor)| valor)
    }

    /// `SAPISIDHASH <hora>_<sha1>` (y sus hermanas 1P y 3P), como la web de YouTube
    fn autorizacion(&self, origen: &str, ahora: u64) -> anyhow::Result<String> {
        let partes: Vec<String> = [
            ("SAPISIDHASH", "SAPISID"),
            ("SAPISID1PHASH", "__Secure-1PAPISID"),
            ("SAPISID3PHASH", "__Secure-3PAPISID"),
        ]
        .iter()
        .filter_map(|(esquema, cookie)| {
            let valor = self.cookie(cookie)?;
            let hash = Sha1::digest(format!("{ahora} {valor} {origen}"));
            Some(format!("{esquema} {ahora}_{hash:x}"))
        })
        .collect();
        anyhow::ensure!(!partes.is_empty(), "la sesión no tiene la cookie SAPISID");
        Ok(partes.join(" "))
    }

    /// La sesión con las cookies nuevas que mandó Google (`Set-Cookie`), si cambió algo.
    /// Solo cuentan las de todo youtube.com, y las que se borran se ignoran (una sesión
    /// cerrada se nota porque las respuestas llegan sin cuenta).
    pub fn con_cookies_nuevas<'a>(
        &self,
        set_cookies: impl IntoIterator<Item = &'a str>,
    ) -> Option<Self> {
        let mut frasco: Vec<(String, String)> = self
            .cookies
            .split(';')
            .filter_map(|par| {
                par.trim()
                    .split_once('=')
                    .map(|(clave, valor)| (clave.to_owned(), valor.to_owned()))
            })
            .collect();
        let mut cambio = false;

        for linea in set_cookies {
            let mut partes = linea.split(';');
            let Some((nombre, valor)) = partes
                .next()
                .and_then(|par| {
                    par.trim()
                        .split_once('=')
                })
            else {
                continue;
            };
            let atributo = |clave: &str| {
                partes
                    .clone()
                    .find_map(|parte| {
                        parte
                            .trim()
                            .split_once('=')
                            .filter(|(otra, _)| otra.eq_ignore_ascii_case(clave))
                            .map(|(_, valor)| valor.trim())
                    })
            };
            let de_todo_youtube = atributo("domain").is_some_and(|dominio| {
                dominio
                    .trim_start_matches('.')
                    .eq_ignore_ascii_case("youtube.com")
            });
            let se_borra = valor.is_empty()
                || atributo("max-age").is_some_and(|edad| {
                    edad.parse::<i64>()
                        .is_ok_and(|edad| edad <= 0)
                });
            if !de_todo_youtube || se_borra {
                continue;
            }

            match frasco
                .iter_mut()
                .find(|(clave, _)| clave == nombre)
            {
                Some((_, actual)) if actual == valor => {}
                Some((_, actual)) => {
                    *actual = valor.to_owned();
                    cambio = true;
                }
                None => {
                    frasco.push((nombre.to_owned(), valor.to_owned()));
                    cambio = true;
                }
            }
        }

        cambio.then(|| Self {
            cookies: frasco
                .iter()
                .map(|(clave, valor)| format!("{clave}={valor}"))
                .collect::<Vec<_>>()
                .join("; "),
        })
    }
}

// ---- La sesión actual (una sola para toda la app) ------------------------------

static ACTUAL: Mutex<Option<Sesion>> = Mutex::new(None);

/// Si la cuenta tiene Premium (se sabe después de `cuenta`). Sin Premium, el reproductor
/// web le pide a la sesión un PO token y googlevideo corta en 1 MiB, así que solo se usa
/// con Premium.
static PREMIUM: AtomicBool = AtomicBool::new(false);

/// Si hay sesión con Premium: entonces suena en calidad Premium (ver premium.rs)
pub fn tiene_premium() -> bool {
    PREMIUM.load(Ordering::Relaxed) && actual().is_some()
}

fn actual_candado() -> std::sync::MutexGuard<'static, Option<Sesion>> {
    ACTUAL
        .lock()
        .unwrap_or_else(|envenenado| envenenado.into_inner())
}

/// La sesión iniciada, si hay
pub fn actual() -> Option<Sesion> {
    actual_candado().clone()
}

/// Al abrir la app: la sesión guardada en el llavero, si hay
pub fn cargar() -> Option<Sesion> {
    let cookies = match llavero::leer() {
        Ok(cookies) => cookies,
        Err(keyring::Error::NoEntry) => return None,
        Err(error) => {
            log::warn!("no se pudo leer el llavero: {error}");
            return None;
        }
    };
    let sesion = Sesion::new(&cookies);
    sesion
        .cookie("SAPISID")
        .is_some()
        .then(|| {
            *actual_candado() = Some(sesion.clone());
            sesion
        })
}

/// Recién entró: queda como la sesión actual y se guarda en el llavero
pub fn iniciar(cookies: &str) -> anyhow::Result<Sesion> {
    let sesion = Sesion::new(cookies);
    anyhow::ensure!(
        sesion
            .cookie("SAPISID")
            .is_some(),
        "Google no entregó la sesión"
    );
    guardar(&sesion)?;
    *actual_candado() = Some(sesion.clone());
    Ok(sesion)
}

/// Cerrar sesión: se borra del llavero y de la memoria
pub fn salir() {
    *actual_candado() = None;
    PREMIUM.store(false, Ordering::Relaxed);
    match llavero::borrar() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => log::warn!("no se pudo borrar la sesión del llavero: {error}"),
    }
}

fn guardar(sesion: &Sesion) -> anyhow::Result<()> {
    llavero::escribir(&sesion.cookies).context("no se pudo guardar la sesión en el llavero")
}

/// Leer, guardar y borrar las cookies en el llavero del sistema
#[cfg(not(windows))]
mod llavero {
    use super::{LLAVERO_CUENTA, LLAVERO_SERVICIO};

    fn entrada() -> keyring::Result<keyring::Entry> {
        keyring::Entry::new(LLAVERO_SERVICIO, LLAVERO_CUENTA)
    }

    pub fn leer() -> keyring::Result<String> {
        entrada()?.get_password()
    }

    pub fn escribir(cookies: &str) -> keyring::Result<()> {
        entrada()?.set_password(cookies)
    }

    pub fn borrar() -> keyring::Result<()> {
        entrada()?.delete_credential()
    }
}

/// En Windows, el Administrador de credenciales guarda como mucho 2.560 bytes por
/// clave (1.280 letras, porque las guarda en UTF-16), y las cookies de YouTube son más
/// largas. Así que van en trozos: `sesion-youtube-1`, `sesion-youtube-2`… y en
/// `sesion-youtube` se anota cuántos son (`trozos:3`).
#[cfg(windows)]
mod llavero {
    use super::{LLAVERO_CUENTA, LLAVERO_SERVICIO};

    /// Letras por trozo, con harto margen bajo el tope
    const POR_TROZO: usize = 1000;

    fn entrada(numero: Option<usize>) -> keyring::Result<keyring::Entry> {
        match numero {
            None => keyring::Entry::new(LLAVERO_SERVICIO, LLAVERO_CUENTA),
            Some(numero) => {
                keyring::Entry::new(LLAVERO_SERVICIO, &format!("{LLAVERO_CUENTA}-{numero}"))
            }
        }
    }

    /// Cuántos trozos hay anotados (lo que dice `trozos:N`)
    fn cuantos() -> keyring::Result<usize> {
        let anotado = entrada(None)?.get_password()?;
        anotado
            .strip_prefix("trozos:")
            .and_then(|numero| {
                numero
                    .parse()
                    .ok()
            })
            .ok_or_else(|| keyring::Error::Invalid("trozos".into(), anotado.clone()))
    }

    pub fn leer() -> keyring::Result<String> {
        let mut cookies = String::new();
        for numero in 1..=cuantos()? {
            cookies.push_str(&entrada(Some(numero))?.get_password()?);
        }
        Ok(cookies)
    }

    pub fn escribir(cookies: &str) -> keyring::Result<()> {
        // Primero se borra la sesión anterior, que pudo tener más trozos
        match borrar() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(error) => return Err(error),
        }
        let trozos = super::trozos(cookies, POR_TROZO);
        for (indice, trozo) in trozos
            .iter()
            .enumerate()
        {
            entrada(Some(indice + 1))?.set_password(trozo)?;
        }
        // Lo último: así una sesión a medio guardar nunca se lee como buena
        entrada(None)?.set_password(&format!("trozos:{}", trozos.len()))
    }

    pub fn borrar() -> keyring::Result<()> {
        let total = cuantos()?;
        entrada(None)?.delete_credential()?;
        for numero in 1..=total {
            match entrada(Some(numero))?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// Parte un texto en trozos de `por_trozo` letras como mucho (sin cortar una letra)
#[cfg_attr(not(windows), allow(dead_code))]
fn trozos(texto: &str, por_trozo: usize) -> Vec<String> {
    let letras: Vec<char> = texto
        .chars()
        .collect();
    letras
        .chunks(por_trozo)
        .map(|trozo| {
            trozo
                .iter()
                .collect()
        })
        .collect()
}

// ---- Pedidos firmados ----------------------------------------------------------

/// Un cliente de YouTube con el que firmar: su nombre, versión y número
struct Cliente {
    nombre: &'static str,
    version: &'static str,
    numero: &'static str,
}

const WEB_REMIX: Cliente = Cliente {
    nombre: "WEB_REMIX",
    version: VERSION_WEB_REMIX,
    numero: "67",
};

const WEB: Cliente = Cliente {
    nombre: "WEB",
    version: VERSION_WEB,
    numero: "1",
};

/// Un POST a InnerTube como la cuenta. Las cookies nuevas que mande Google quedan
/// guardadas (en memoria y en el llavero).
fn pedir_firmado(
    sesion: &Sesion,
    origen: &str,
    ruta: &str,
    cliente: &Cliente,
    mut cuerpo: Value,
) -> anyhow::Result<Value> {
    cuerpo["context"] = json!({
        "client": {
            "clientName": cliente.nombre,
            "clientVersion": cliente.version,
            "hl": "es",
            "gl": "CL",
        }
    });
    let ahora = cache::ahora();

    let mut respuesta = red::cliente()
        .post(format!("{origen}/youtubei/v1/{ruta}?prettyPrint=false"))
        .header("User-Agent", AGENTE_WEB)
        .header("Origin", origen)
        .header("Cookie", &sesion.cookies)
        .header("Authorization", sesion.autorizacion(origen, ahora)?)
        .header("X-Goog-AuthUser", "0")
        .header("X-YouTube-Client-Name", cliente.numero)
        .header("X-YouTube-Client-Version", cliente.version)
        .send_json(&cuerpo)
        .with_context(|| format!("YouTube no respondió a {ruta}"))?;

    tomar_cookies_nuevas(sesion, &respuesta);

    Ok(respuesta
        .body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_json()?)
}

/// Un aviso a YouTube Music como la cuenta: un GET a una URL que mandó YouTube (las de
/// las estadísticas de reproducción, ver escuchas.rs), con lo que se le suma a la URL.
/// No se lee la respuesta: solo importa que YouTube la haya aceptado.
///
/// La URL viene en una respuesta, y el aviso lleva las cookies de la sesión: solo se
/// manda a YouTube y por https (ver `es_de_youtube`).
pub(crate) fn avisar_music(
    sesion: &Sesion,
    url: &str,
    datos: &[(&str, &str)],
) -> anyhow::Result<()> {
    anyhow::ensure!(
        es_de_youtube(url),
        "el aviso no es para YouTube: no se manda la sesión"
    );
    let origen = "https://music.youtube.com";
    let ahora = cache::ahora();

    let respuesta = red::cliente()
        .get(url)
        .query_pairs(
            datos
                .iter()
                .copied(),
        )
        .header("User-Agent", AGENTE_WEB)
        .header("Origin", origen)
        .header("Referer", origen)
        .header("Cookie", &sesion.cookies)
        .header("Authorization", sesion.autorizacion(origen, ahora)?)
        .header("X-Goog-AuthUser", "0")
        .call()
        .context("YouTube no respondió al aviso")?;

    tomar_cookies_nuevas(sesion, &respuesta);
    Ok(())
}

/// Las cookies nuevas que mandó Google en una respuesta (`Set-Cookie`): quedan como la
/// sesión actual y se guardan en el llavero. Si mientras tanto la sesión cambió (otro
/// pedido ya trajo las suyas, o salió de la cuenta), estas se ignoran.
fn tomar_cookies_nuevas(sesion: &Sesion, respuesta: &ureq::http::Response<ureq::Body>) {
    let nuevas: Vec<String> = respuesta
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|valor| {
            valor
                .to_str()
                .ok()
        })
        .map(str::to_owned)
        .collect();
    let Some(renovada) = sesion.con_cookies_nuevas(
        nuevas
            .iter()
            .map(String::as_str),
    ) else {
        return;
    };
    let mut actual = actual_candado();
    if actual.as_ref() == Some(sesion) {
        *actual = Some(renovada.clone());
        drop(actual);
        if let Err(error) = guardar(&renovada) {
            log::warn!("{error:#}");
        }
    }
}

// ---- Renovar las cookies ---------------------------------------------------------

/// Cada cuánto se le piden cookies nuevas a Google (lo mismo que una pestaña abierta)
pub const RENOVAR_CADA: Duration = Duration::from_secs(10 * 60);

/// No dos veces en menos de esto: Google responde 429 (y las cookies ya están frescas)
const ENTRE_RENOVACIONES: u64 = 60;

/// Cuándo se renovó la última vez (segundos desde 1970)
static ULTIMA_RENOVACION: AtomicU64 = AtomicU64::new(0);

/// Si una URL es de YouTube y va cifrada: https y youtube.com (o un subdominio, como
/// s.youtube.com). Solo a esas se les mandan las cookies.
fn es_de_youtube(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|dominio| dominio == "youtube.com" || dominio.ends_with(".youtube.com"))
}

/// Google dijo que la sesión ya no existe (respondió 401 al renovar)
#[derive(Debug)]
pub struct SesionCerrada;

impl fmt::Display for SesionCerrada {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Google cerró esta sesión")
    }
}

impl std::error::Error for SesionCerrada {}

/// Cómo resultó mantener la sesión
#[derive(Debug, PartialEq, Eq)]
pub enum Mantenimiento {
    /// Sin sesión, o recién renovada: nada que hacer
    Bien,
    /// No se pudo esta vez (sin internet, por ejemplo): se intenta en 10 minutos
    Fallo(String),
    /// Google la cerró de verdad (se confirmó dos veces): hay que entrar de nuevo
    Cerrada,
}

/// Lo que se hace cada 10 minutos: pedir cookies nuevas y, si Google dice que la sesión
/// ya no existe, confirmarlo antes de cerrarla. Usa internet (y puede esperar un minuto
/// en la confirmación): se llama en segundo plano.
pub fn mantener() -> Mantenimiento {
    if actual().is_none() {
        return Mantenimiento::Bien;
    }
    match renovar_cookies() {
        Ok(()) => {
            log::debug!("cookies de la sesión renovadas");
            Mantenimiento::Bien
        }
        Err(error) if error.is::<SesionCerrada>() => {
            if confirmar_cierre() {
                Mantenimiento::Cerrada
            } else {
                Mantenimiento::Bien
            }
        }
        Err(error) => Mantenimiento::Fallo(format!("{error:#}")),
    }
}

/// Le pide cookies nuevas a Google, como una pestaña de YouTube abierta cada tantos
/// minutos
fn renovar_cookies() -> anyhow::Result<()> {
    let sesion = actual().context("no hay sesión")?;
    let ahora = cache::ahora();
    if !toca_renovar(ULTIMA_RENOVACION.load(Ordering::Relaxed), ahora) {
        return Ok(());
    }
    ULTIMA_RENOVACION.store(ahora, Ordering::Relaxed);

    let respuesta = red::cliente()
        .post("https://accounts.youtube.com/RotateCookies")
        .header("User-Agent", AGENTE_WEB)
        .header("Origin", "https://accounts.youtube.com")
        .header("Content-Type", "application/json")
        .header("Cookie", &sesion.cookies)
        .send(r#"[000,"-0000000000000000000"]"#);
    match respuesta {
        Ok(respuesta) => {
            tomar_cookies_nuevas(&sesion, &respuesta);
            Ok(())
        }
        Err(error) if es_no_autorizado(&error) => Err(SesionCerrada.into()),
        Err(error) => Err(anyhow::Error::new(error).context("Google no respondió a la renovación")),
    }
}

/// Si ya pasó un minuto desde la última renovación
fn toca_renovar(ultima: u64, ahora: u64) -> bool {
    ahora.saturating_sub(ultima) >= ENTRE_RENOVACIONES
}

/// Si Google respondió 401 (no autorizado): la sesión no existe más
fn es_no_autorizado(error: &ureq::Error) -> bool {
    matches!(error, ureq::Error::StatusCode(401))
}

/// Un 401 al renovar no basta para cerrar la sesión: puede ser un tropiezo de Google.
/// Se mira si YouTube todavía reconoce la cuenta, dos veces con un minuto
/// entre medio (renovando antes de cada vez, que a veces la revive). `true` solo si las
/// dos veces YouTube respondió sin cuenta. Si salió de la cuenta mientras tanto, o no hay
/// internet, no se cierra nada.
fn confirmar_cierre() -> bool {
    for intento in 0..2 {
        let Some(sesion) = actual() else {
            return false;
        };
        if intento > 0 {
            std::thread::sleep(Duration::from_secs(ENTRE_RENOVACIONES));
            let _ = renovar_cookies();
        }
        let sesion = actual().unwrap_or(sesion);
        match sigue_abierta(&sesion) {
            Ok(true) => return false,
            Ok(false) => log::warn!("YouTube no reconoce la sesión (vez {} de 2)", intento + 1),
            Err(error) => {
                log::info!("no se pudo confirmar si la sesión sigue: {error:#}");
                return false;
            }
        }
    }
    true
}

/// Si YouTube todavía reconoce la sesión: su menú de cuenta trae la cuenta
fn sigue_abierta(sesion: &Sesion) -> anyhow::Result<bool> {
    let menu = pedir_firmado(
        sesion,
        "https://music.youtube.com",
        "account/account_menu",
        &WEB_REMIX,
        json!({}),
    )?;
    Ok(menu_trae_cuenta(&menu))
}

fn menu_trae_cuenta(menu: &Value) -> bool {
    buscar_clave(menu, "activeAccountHeaderRenderer")
        .and_then(|cabecera| texto(&cabecera["accountName"]))
        .is_some()
}

/// /player como la web de YouTube Music, con la sesión. `sts`: la marca de firma del
/// reproductor (ver solver.rs); sin ella responde "UNPLAYABLE: recarga la página".
pub(crate) fn reproductor_web(sesion: &Sesion, video_id: &str, sts: u32) -> anyhow::Result<Value> {
    let cuerpo = json!({
        "videoId": video_id,
        "playbackContext": {
            "contentPlaybackContext": {
                "html5Preference": "HTML5_PREF_WANTS",
                "signatureTimestamp": sts,
            }
        },
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    pedir_firmado(
        sesion,
        "https://music.youtube.com",
        "player",
        &WEB_REMIX,
        cuerpo,
    )
}

/// Un `browse` de YouTube Music como la cuenta: la biblioteca, el inicio, una playlist
/// (ver biblioteca.rs). Firmado igual que los demás, y con las cookies nuevas guardadas.
pub(crate) fn browse_music(sesion: &Sesion, cuerpo: Value) -> anyhow::Result<Value> {
    pedir_firmado(
        sesion,
        "https://music.youtube.com",
        "browse",
        &WEB_REMIX,
        cuerpo,
    )
}

/// Un cambio en la cuenta (me gusta, editar una playlist…), como la web de YouTube Music.
/// Si YouTube responde con un `status` que no es de éxito, el cambio no se hizo.
pub(crate) fn cambiar_music(sesion: &Sesion, ruta: &str, cuerpo: Value) -> anyhow::Result<Value> {
    let respuesta = pedir_music(sesion, ruta, cuerpo)?;
    if !cambio_aceptado(&respuesta) {
        anyhow::bail!("YouTube Music no aceptó el cambio");
    }
    Ok(respuesta)
}

/// Cualquier pedido a YouTube Music como la cuenta, sin revisar la respuesta
pub(crate) fn pedir_music(sesion: &Sesion, ruta: &str, cuerpo: Value) -> anyhow::Result<Value> {
    pedir_firmado(
        sesion,
        "https://music.youtube.com",
        ruta,
        &WEB_REMIX,
        cuerpo,
    )
}

/// Un pedido a youtube.com (no Music) como la cuenta. Algunas cosas solo las
/// responde bien youtube.com, como en qué playlists ya está una canción.
pub(crate) fn pedir_youtube(sesion: &Sesion, ruta: &str, cuerpo: Value) -> anyhow::Result<Value> {
    pedir_firmado(sesion, "https://www.youtube.com", ruta, &WEB, cuerpo)
}

/// Si la respuesta a un cambio dice que se hizo. Muchas no traen `status` (me gusta):
/// esas cuentan como hechas, porque un error de verdad llega como error HTTP.
pub(crate) fn cambio_aceptado(respuesta: &Value) -> bool {
    respuesta["status"]
        .as_str()
        .is_none_or(|estado| estado.contains("SUCCEEDED"))
}

// ---- La cuenta -----------------------------------------------------------------

/// El nombre de la cuenta y si tiene Premium. Usa internet: en segundo plano.
pub fn cuenta(sesion: &Sesion) -> anyhow::Result<Cuenta> {
    let menu = pedir_firmado(
        sesion,
        "https://music.youtube.com",
        "account/account_menu",
        &WEB_REMIX,
        json!({}),
    )?;
    let nombre = buscar_clave(&menu, "activeAccountHeaderRenderer")
        .and_then(|cabecera| texto(&cabecera["accountName"]))
        .context("YouTube no reconoció la sesión (¿se cerró?)")?;

    // Premium: la portada de YouTube muestra el logo de Premium
    let portada = pedir_firmado(
        sesion,
        "https://www.youtube.com",
        "browse",
        &WEB,
        json!({ "browseId": "FEwhat_to_watch" }),
    )?;
    let premium = portada_dice_premium(&portada);
    PREMIUM.store(premium, Ordering::Relaxed);

    Ok(Cuenta { nombre, premium })
}

fn portada_dice_premium(portada: &Value) -> bool {
    let logo = &portada["topbar"]["desktopTopbarRenderer"]["logo"]["topbarLogoRenderer"];
    logo["iconImage"]["iconType"] == "YOUTUBE_PREMIUM_LOGO"
        || logo["tooltipText"]
            .to_string()
            .to_lowercase()
            .contains("premium")
}

/// El primer objeto con esa clave, en cualquier parte de la respuesta
fn buscar_clave<'a>(valor: &'a Value, clave: &str) -> Option<&'a Value> {
    match valor {
        Value::Object(mapa) => mapa
            .get(clave)
            .or_else(|| {
                mapa.values()
                    .find_map(|hijo| buscar_clave(hijo, clave))
            }),
        Value::Array(lista) => lista
            .iter()
            .find_map(|hijo| buscar_clave(hijo, clave)),
        _ => None,
    }
}

/// Los textos de YouTube: `{"runs": [{"text": …}]}` o `{"simpleText": …}`
fn texto(valor: &Value) -> Option<String> {
    if let Some(simple) = valor["simpleText"].as_str() {
        return Some(simple.to_owned());
    }
    let unido: String = valor["runs"]
        .as_array()?
        .iter()
        .filter_map(|parte| parte["text"].as_str())
        .collect();
    (!unido.is_empty()).then_some(unido)
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_cookies_largas_se_parten_en_trozos() {
        let cookies = "SAPISID=abc; ".repeat(200);
        let partes = trozos(&cookies, 1000);
        assert_eq!(partes.len(), 3);
        assert!(
            partes
                .iter()
                .all(|trozo| trozo
                    .chars()
                    .count()
                    <= 1000)
        );
        assert_eq!(partes.concat(), cookies);
        // Una letra de varios bytes no se corta por la mitad
        assert_eq!(
            trozos("ñañaña", 4),
            [
                "ñaña", "ña"
            ]
        );
        assert!(trozos("", 1000).is_empty());
    }

    #[test]
    fn la_sesion_no_muestra_sus_cookies() {
        let mostrada = format!("{:?}", sesion());
        assert_eq!(mostrada, "Sesion(<oculta>)");
        assert!(!mostrada.contains("secreto"));
    }

    #[test]
    fn la_sesion_solo_va_a_youtube_por_https() {
        assert!(es_de_youtube(
            "https://s.youtube.com/api/stats/playback?docid=abc"
        ));
        assert!(es_de_youtube("https://youtube.com/x"));
        assert!(
            !es_de_youtube("http://s.youtube.com/api/stats/playback"),
            "sin cifrar"
        );
        assert!(
            !es_de_youtube("https://youtube.com.otro.net/x"),
            "otro dominio"
        );
        assert!(!es_de_youtube("https://malyoutube.com/x"), "otro dominio");
        assert!(
            !es_de_youtube("https://s.youtube.com@otro.net/x"),
            "usuario falso"
        );
        assert!(!es_de_youtube("no es una url"));
    }

    fn sesion() -> Sesion {
        Sesion::new("SID=uno; SAPISID=secreto; __Secure-3PAPISID=otro")
    }

    #[test]
    fn la_autorizacion_es_como_la_de_la_web() {
        let autorizacion = sesion()
            .autorizacion("https://music.youtube.com", 1_700_000_000)
            .unwrap();
        // SHA-1 de "1700000000 secreto https://music.youtube.com"
        let esperado = format!(
            "{:x}",
            Sha1::digest("1700000000 secreto https://music.youtube.com")
        );
        assert!(autorizacion.starts_with(&format!("SAPISIDHASH 1700000000_{esperado}")));
        // La 3P va porque está su cookie; la 1P no
        assert!(autorizacion.contains("SAPISID3PHASH 1700000000_"));
        assert!(!autorizacion.contains("SAPISID1PHASH"));
    }

    #[test]
    fn sin_sapisid_no_hay_autorizacion() {
        assert!(
            Sesion::new("SID=uno")
                .autorizacion("https://music.youtube.com", 1)
                .is_err()
        );
    }

    #[test]
    fn las_cookies_nuevas_de_youtube_se_toman() {
        let renovada = sesion()
            .con_cookies_nuevas([
                "SID=dos; Domain=.youtube.com; Path=/; Secure",
                "SIDCC=nueva; Domain=.youtube.com; Path=/",
            ])
            .unwrap();
        assert_eq!(renovada.cookie("SID"), Some("dos"));
        assert_eq!(renovada.cookie("SIDCC"), Some("nueva"));
        assert_eq!(renovada.cookie("SAPISID"), Some("secreto"));
    }

    #[test]
    fn las_que_se_borran_o_son_de_otro_lado_no() {
        let sin_cambios = sesion().con_cookies_nuevas([
            // Borrada
            "SID=; Domain=.youtube.com; Max-Age=0",
            "SAPISID=x; Domain=.youtube.com; Max-Age=0",
            // De otro dominio
            "SID=ajena; Domain=.google.com",
            // Igual que antes
            "SAPISID=secreto; Domain=.youtube.com",
        ]);
        assert!(sin_cambios.is_none());
    }

    #[test]
    fn no_se_renueva_dos_veces_en_un_minuto() {
        assert!(toca_renovar(0, 1_700_000_000));
        assert!(!toca_renovar(1_700_000_000, 1_700_000_030));
        assert!(toca_renovar(1_700_000_000, 1_700_000_060));
        // Si el reloj anduvo para atrás, no se traba para siempre
        assert!(!toca_renovar(1_700_000_100, 1_700_000_000));
    }

    #[test]
    fn un_401_es_una_sesion_cerrada() {
        assert!(es_no_autorizado(&ureq::Error::StatusCode(401)));
        assert!(!es_no_autorizado(&ureq::Error::StatusCode(429)));
        assert!(!es_no_autorizado(&ureq::Error::StatusCode(500)));
        // Y se reconoce como tal dentro de un anyhow
        let error: anyhow::Error = SesionCerrada.into();
        assert!(error.is::<SesionCerrada>());
    }

    #[test]
    fn el_menu_dice_si_la_sesion_sigue() {
        let con_cuenta = json!({ "actions": [ { "openPopupAction": { "popup": { "multiPageMenuRenderer": {
            "header": { "activeAccountHeaderRenderer": { "accountName": { "runs": [{ "text": "uh oh" }] } } }
        } } } } ] });
        // Sin sesión, el menú trae el botón de acceder en vez de la cuenta
        let sin_cuenta = json!({ "actions": [ { "openPopupAction": { "popup": { "multiPageMenuRenderer": {
            "sections": [ { "multiPageMenuSectionRenderer": { "items": [] } } ]
        } } } } ] });
        assert!(menu_trae_cuenta(&con_cuenta));
        assert!(!menu_trae_cuenta(&sin_cuenta));
    }

    #[test]
    fn la_renovacion_toma_las_cookies_que_manda_google() {
        // Lo que responde RotateCookies: cookies nuevas para todo youtube.com
        let renovada = sesion()
            .con_cookies_nuevas([
                "__Secure-1PSIDTS=nueva; Domain=.youtube.com; Path=/; Secure; HttpOnly",
                "__Secure-3PSIDTS=otra; Domain=.youtube.com; Path=/; Secure; HttpOnly",
            ])
            .unwrap();
        assert_eq!(renovada.cookie("__Secure-1PSIDTS"), Some("nueva"));
        assert_eq!(renovada.cookie("__Secure-3PSIDTS"), Some("otra"));
        // Las de siempre siguen ahí
        assert_eq!(renovada.cookie("SAPISID"), Some("secreto"));
    }

    #[test]
    fn se_reconoce_premium_por_el_logo() {
        let con = json!({ "topbar": { "desktopTopbarRenderer": { "logo": { "topbarLogoRenderer": {
            "iconImage": { "iconType": "YOUTUBE_PREMIUM_LOGO" }
        } } } } });
        let sin = json!({ "topbar": { "desktopTopbarRenderer": { "logo": { "topbarLogoRenderer": {
            "iconImage": { "iconType": "YOUTUBE_LOGO" },
            "tooltipText": { "runs": [{ "text": "Página principal de YouTube" }] }
        } } } } });
        assert!(portada_dice_premium(&con));
        assert!(!portada_dice_premium(&sin));
    }

    #[test]
    fn un_cambio_sin_status_o_con_exito_se_hizo() {
        assert!(cambio_aceptado(&json!({})));
        assert!(cambio_aceptado(&json!({ "status": "STATUS_SUCCEEDED" })));
        assert!(!cambio_aceptado(&json!({ "status": "STATUS_FAILED" })));
    }

    #[test]
    fn el_nombre_se_encuentra_donde_este() {
        let menu = json!({ "actions": [ { "openPopupAction": { "popup": { "multiPageMenuRenderer": {
            "header": { "activeAccountHeaderRenderer": { "accountName": { "runs": [{ "text": "Matías" }] } } }
        } } } } ] });
        let cabecera = buscar_clave(&menu, "activeAccountHeaderRenderer").unwrap();
        assert_eq!(texto(&cabecera["accountName"]).as_deref(), Some("Matías"));
    }
}
