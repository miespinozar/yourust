// La sesión de YouTube: las cookies de la cuenta, guardadas en el llavero del sistema
// (KWallet en KDE, por el Secret Service), igual que Nimbo guarda sus tokens.
//
// Con la sesión, cada pedido a YouTube lleva:
// - la cabecera `Cookie` con las cookies de la cuenta
// - `Authorization: SAPISIDHASH …`: un SHA-1 de la hora, la cookie SAPISID y la página
//   de origen. Es lo que manda la web de YouTube (ytm-rs y yt-dlp hacen lo mismo).
//
// Google va CAMBIANDO las cookies de una sesión a medida que se usa (`Set-Cookie` en las
// respuestas), y una copia que nunca toma las nuevas parece robada y se corta. Así que,
// como ytm-rs, cada respuesta firmada se revisa y las cookies nuevas se guardan.
// (ytm-rs además le pide cookies nuevas a Google cada tantos minutos con RotateCookies;
// eso queda para después.)
//
// Ojo: las cookies son la llave de la cuenta. Nunca van al registro ni a la caché.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::red;

/// Dónde va en el llavero
const LLAVERO_SERVICIO: &str = "yourust";
const LLAVERO_CUENTA: &str = "sesion-youtube";

/// El cliente web de YouTube Music (el mismo que la búsqueda)
const VERSION_WEB_REMIX: &str = "1.20261006.10.00";

/// El cliente web de YouTube (para preguntar si hay Premium; el mismo de ytm-rs)
const VERSION_WEB: &str = "2.20260708.00.00";

const AGENTE_WEB: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

// ---- La sesión -----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Sesion {
    /// La cabecera `Cookie` entera ("SAPISID=…; SID=…; …")
    cookies: String,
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
    /// cerrada se nota porque las respuestas llegan sin cuenta). Como `updated` de ytm-rs.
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
/// con Premium (como ytm-rs).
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
    let entrada = keyring::Entry::new(LLAVERO_SERVICIO, LLAVERO_CUENTA).ok()?;
    let cookies = match entrada.get_password() {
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
    if let Ok(entrada) = keyring::Entry::new(LLAVERO_SERVICIO, LLAVERO_CUENTA) {
        match entrada.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(error) => log::warn!("no se pudo borrar la sesión del llavero: {error}"),
        }
    }
}

fn guardar(sesion: &Sesion) -> anyhow::Result<()> {
    keyring::Entry::new(LLAVERO_SERVICIO, LLAVERO_CUENTA)
        .and_then(|entrada| entrada.set_password(&sesion.cookies))
        .context("no se pudo guardar la sesión en el llavero")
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
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();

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

    // Las cookies nuevas de la sesión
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
    if let Some(renovada) = sesion.con_cookies_nuevas(
        nuevas
            .iter()
            .map(String::as_str),
    ) {
        let mut actual = actual_candado();
        if actual.as_ref() == Some(sesion) {
            *actual = Some(renovada.clone());
            drop(actual);
            if let Err(error) = guardar(&renovada) {
                log::warn!("{error:#}");
            }
        }
    }

    Ok(respuesta
        .body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_json()?)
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

    // Premium: la portada de YouTube muestra el logo de Premium (como ytm-rs)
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
    fn el_nombre_se_encuentra_donde_este() {
        let menu = json!({ "actions": [ { "openPopupAction": { "popup": { "multiPageMenuRenderer": {
            "header": { "activeAccountHeaderRenderer": { "accountName": { "runs": [{ "text": "Matías" }] } } }
        } } } } ] });
        let cabecera = buscar_clave(&menu, "activeAccountHeaderRenderer").unwrap();
        assert_eq!(texto(&cabecera["accountName"]).as_deref(), Some("Matías"));
    }
}
