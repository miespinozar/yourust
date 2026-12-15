// El solver: resuelve los "acertijos" de las URLs del reproductor web de YouTube.
//
// Las URLs que YouTube le da a una sesión (las de Premium) vienen con dos trampas:
// - `sig`: una firma cifrada que hay que descifrar para que la URL sirva
// - `n`: un parámetro que, sin transformar, hace que googlevideo baje a paso de tortuga
// Las funciones que las resuelven están escondidas en el reproductor de YouTube
// (`base.js`, ~2,5 MB de JavaScript ofuscado), y cambian cada pocos días.
//
// Igual que ytm-rs: el solver EJS de yt-dlp (assets/ejs, licencia Unlicense; la `lib`
// trae meriyah, ISC, y astring, MIT) lee `base.js` y saca solo esas funciones. Eso
// corre en QuickJS (rquickjs), dentro de la app: sin Node, sin Deno, sin yt-dlp.
// - Preparar un reproductor nuevo toma unos segundos y se guarda en la caché del disco
//   (`~/.cache/yourust/ejs/`), así se hace una vez por versión.
// - QuickJS vive en un solo hilo (su contexto no se puede mover entre hilos) que recibe
//   los pedidos por un canal. ytm-rs además lo apaga cuando no se usa y guarda el
//   código ya compilado; aquí queda cargado mientras la app esté abierta.
//
// Mati quería que esto se rompa de vez en cuando para tener cosas que arreglar: cuando
// YouTube cambie su reproductor y el solver no lo entienda, hay que traer los archivos
// nuevos de github.com/yt-dlp/ejs.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context as _, ensure};
use rquickjs::{Context, Runtime};

use crate::{cache, red};

const LIB: &str = include_str!("../assets/ejs/yt.solver.lib.min.js");

/// Lo más que puede usar QuickJS. Preparar un reproductor (leer los ~2,5 MB de base.js
/// y armar su árbol) es lo que más usa: entre 128 y 256 MB (medido en diciembre de
/// 2026). Esto le da el doble y aun así no deja que un base.js raro se coma la RAM (en
/// un notebook con la RAM compartida, eso congela el escritorio).
const MEMORIA_JS: usize = 512 << 20;
const CORE: &str = include_str!("../assets/ejs/yt.solver.core.min.js");

/// Cada cuánto se revisa si YouTube publicó otra versión de su reproductor
const VERSION_DURA: Duration = Duration::from_secs(3600);

/// Mucho más de lo que toma preparar o resolver, aun en un PC lento: si el código de
/// YouTube se cuelga, que no trabe las canciones para siempre
const LIMITE_JS: Duration = Duration::from_secs(60);

/// La subcarpeta de la caché
const CARPETA: &str = "ejs";

// ---- El reproductor de YouTube ---------------------------------------------------

/// Una versión del reproductor, ya preparada
#[derive(Clone, Debug, PartialEq)]
pub struct Reproductor {
    pub id: String,
    /// La "marca de tiempo de firma": /player la pide, si no responde "recarga la página"
    pub sts: u32,
}

/// La versión actual y cuándo se revisó
static ACTUAL: Mutex<Option<(Reproductor, Instant)>> = Mutex::new(None);

/// La versión actual del reproductor, preparada y lista. La primera vez (o con una
/// versión nueva) baja base.js y lo prepara: unos segundos.
pub fn reproductor() -> anyhow::Result<Reproductor> {
    let mut actual = ACTUAL
        .lock()
        .unwrap_or_else(|envenenado| envenenado.into_inner());
    if let Some((reproductor, cuando)) = actual.as_ref()
        && cuando.elapsed() < VERSION_DURA
    {
        return Ok(reproductor.clone());
    }

    let reproductor = preparar()?;
    *actual = Some((reproductor.clone(), Instant::now()));
    Ok(reproductor)
}

fn preparar() -> anyhow::Result<Reproductor> {
    let iframe = red::cliente()
        .get("https://www.youtube.com/iframe_api")
        .call()?
        .body_mut()
        .read_to_string()?;
    let id = id_del_reproductor(&iframe).context("YouTube no dijo la versión de su reproductor")?;

    let carpeta = cache::carpeta(CARPETA).context("no hay carpeta de caché")?;
    let guion = carpeta.join(format!("{id}.js"));
    let guardado = std::fs::read_to_string(carpeta.join(format!("{id}.sts")))
        .ok()
        .and_then(|texto| {
            texto
                .trim()
                .parse()
                .ok()
        });

    let sts = match guardado {
        Some(sts) if guion.exists() => sts,
        _ => {
            let empezo = Instant::now();
            let base = red::cliente()
                .get(format!(
                    "https://www.youtube.com/s/player/{id}/player_ias.vflset/en_US/base.js"
                ))
                .call()?
                .body_mut()
                .with_config()
                .limit(20 * 1024 * 1024)
                .read_to_string()?;
            let sts = marca_de_firma(&base).context("el reproductor no trae signatureTimestamp")?;
            let preparado = pedir(|respuesta| Pedido::Preparar { base, respuesta })?
                .with_context(|| format!("no se pudo preparar el reproductor {id}"))?;

            // Solo se guarda la versión actual: cada una pesa unos 4 MB
            if let Ok(viejos) = std::fs::read_dir(&carpeta) {
                for viejo in viejos.flatten() {
                    let _ = std::fs::remove_file(viejo.path());
                }
            }
            std::fs::write(&guion, preparado)?;
            std::fs::write(carpeta.join(format!("{id}.sts")), sts.to_string())?;
            log::info!(
                "reproductor de YouTube {id} preparado en {:?}",
                empezo.elapsed()
            );
            sts
        }
    };
    Ok(Reproductor { id, sts })
}

/// Resuelve el `n` y la `sig` de una URL con el reproductor ya preparado
pub fn resolver(
    reproductor: &Reproductor,
    n: Option<String>,
    sig: Option<String>,
) -> anyhow::Result<(Option<String>, Option<String>)> {
    let guion = cache::carpeta(CARPETA)
        .context("no hay carpeta de caché")?
        .join(format!("{}.js", reproductor.id));
    pedir(|respuesta| Pedido::Resolver {
        guion,
        n,
        sig,
        respuesta,
    })?
    .with_context(|| format!("reproductor {}", reproductor.id))
}

// ---- El hilo de QuickJS ----------------------------------------------------------

type Respuesta<T> = Sender<anyhow::Result<T>>;

enum Pedido {
    Preparar {
        base: String,
        respuesta: Respuesta<String>,
    },
    Resolver {
        guion: PathBuf,
        n: Option<String>,
        sig: Option<String>,
        respuesta: Respuesta<(Option<String>, Option<String>)>,
    },
}

static HILO: Mutex<Option<Sender<Pedido>>> = Mutex::new(None);

/// Le manda un pedido al hilo de QuickJS (lo arranca si no está) y espera la respuesta
fn pedir<T>(armar: impl FnOnce(Respuesta<T>) -> Pedido) -> anyhow::Result<anyhow::Result<T>> {
    let (respuesta, recibida) = channel();
    let pedido = armar(respuesta);
    {
        let mut hilo = HILO
            .lock()
            .unwrap_or_else(|envenenado| envenenado.into_inner());
        if hilo.is_none() {
            let (envio, pedidos) = channel::<Pedido>();
            thread::Builder::new()
                .name("quickjs".into())
                .spawn(move || {
                    let mut cargado: Option<(PathBuf, Runtime, Context)> = None;
                    for pedido in pedidos {
                        atender(pedido, &mut cargado);
                    }
                })
                .context("no se pudo crear el hilo de QuickJS")?;
            *hilo = Some(envio);
        }
        hilo.as_ref()
            .context("no hay hilo de QuickJS")?
            .send(pedido)
            .map_err(|_| anyhow::anyhow!("el hilo de QuickJS se cayó"))?;
    }
    recibida
        .recv()
        .map_err(|_| anyhow::anyhow!("el hilo de QuickJS no respondió"))
}

fn atender(pedido: Pedido, cargado: &mut Option<(PathBuf, Runtime, Context)>) {
    match pedido {
        Pedido::Preparar { base, respuesta } => {
            let _ = respuesta.send(preparar_en_js(&base));
        }
        Pedido::Resolver {
            guion,
            n,
            sig,
            respuesta,
        } => {
            // El reproductor preparado se carga una vez y queda en memoria
            if cargado
                .as_ref()
                .is_none_or(|(ruta, ..)| *ruta != guion)
            {
                *cargado = None;
                match cargar(&guion) {
                    Ok((js, contexto)) => *cargado = Some((guion, js, contexto)),
                    Err(error) => {
                        let _ = respuesta.send(Err(error));
                        return;
                    }
                }
            }
            let Some((_, js, contexto)) = cargado.as_ref() else {
                return;
            };
            vigilar(js);
            let _ = respuesta.send(resolver_en_js(contexto, n, sig));
        }
    }
}

/// Un QuickJS nuevo, con pila grande (el código de YouTube es profundo) y un tope de
/// memoria: el código viene de afuera y no debe poder comerse la RAM (ver `MEMORIA_JS`)
fn nuevo() -> anyhow::Result<(Runtime, Context)> {
    let js = Runtime::new()?;
    js.set_max_stack_size(64 << 20);
    js.set_memory_limit(MEMORIA_JS);
    vigilar(&js);
    let contexto = Context::full(&js)?;
    Ok((js, contexto))
}

/// Corta lo que se ejecute desde ahora si pasa `LIMITE_JS`
fn vigilar(js: &Runtime) {
    let hasta = Instant::now() + LIMITE_JS;
    js.set_interrupt_handler(Some(Box::new(move || Instant::now() >= hasta)));
}

/// El error de JavaScript con su mensaje
fn error_js(contexto: &rquickjs::Ctx, error: rquickjs::Error) -> anyhow::Error {
    if matches!(error, rquickjs::Error::Exception) {
        let excepcion = contexto.catch();
        let mensaje = excepcion
            .as_exception()
            .map(|excepcion| excepcion.to_string())
            .or_else(|| {
                excepcion
                    .as_string()
                    .and_then(|texto| {
                        texto
                            .to_string()
                            .ok()
                    })
            });
        anyhow::anyhow!("js: {}", mensaje.unwrap_or_else(|| "excepción".into()))
    } else {
        anyhow::anyhow!("js: {error}")
    }
}

/// Le pasa base.js al solver de yt-dlp, que devuelve solo las funciones necesarias
fn preparar_en_js(base: &str) -> anyhow::Result<String> {
    let (_js, contexto) = nuevo()?;
    contexto.with(|contexto| {
        let entrada = serde_json::json!({
            "type": "player",
            "player": base,
            "output_preprocessed": true,
            "requests": [],
        });
        let codigo = format!(
            "{LIB}\nObject.assign(globalThis, lib);\n{CORE}\nJSON.stringify(jsc({entrada}))"
        );
        let salida: String = contexto
            .eval(codigo)
            .map_err(|error| error_js(&contexto, error))?;
        let valor: serde_json::Value = serde_json::from_str(&salida)?;
        valor["preprocessed_player"]
            .as_str()
            .map(str::to_owned)
            .context("el solver no devolvió el reproductor preparado")
    })
}

/// Carga el reproductor preparado: deja en `_r` las funciones `n` y `sig`
fn cargar(guion: &PathBuf) -> anyhow::Result<(Runtime, Context)> {
    let preparado = std::fs::read_to_string(guion)?;
    let (js, contexto) = nuevo()?;
    contexto.with(|contexto| {
        let codigo = format!(
            "var _r = {{n: null, sig: null}};\n(function (_result) {{\n{preparado}\n}})(_r);"
        );
        contexto
            .eval::<(), _>(codigo)
            .map_err(|error| error_js(&contexto, error))
    })?;
    Ok((js, contexto))
}

fn resolver_en_js(
    contexto: &Context,
    n: Option<String>,
    sig: Option<String>,
) -> anyhow::Result<(Option<String>, Option<String>)> {
    contexto.with(|contexto| {
        let correr = |funcion: &str, entrada: Option<String>| -> anyhow::Result<Option<String>> {
            let Some(entrada) = entrada else {
                return Ok(None);
            };
            let codigo = format!("_r.{funcion}({})", serde_json::to_string(&entrada)?);
            let salida: String = contexto
                .eval(codigo)
                .map_err(|error| error_js(&contexto, error))?;
            ensure!(!salida.is_empty(), "el solver devolvió vacío");
            Ok(Some(salida))
        };
        Ok((correr("n", n)?, correr("sig", sig)?))
    })
}

// ---- Leer la versión y la marca de firma -----------------------------------------

/// La versión del reproductor en iframe_api: "…/s/player/1a2b3c4d/…" (8 hexadecimales)
fn id_del_reproductor(iframe: &str) -> Option<String> {
    iframe
        .match_indices("player")
        .find_map(|(desde, _)| {
            let resto = iframe[desde + 6..].trim_start_matches([
                '\\', '/',
            ]);
            let id = resto.get(..8)?;
            let es_hexa = id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit());
            (es_hexa
                && resto[8..].starts_with([
                    '\\', '/',
                ]))
            .then(|| id.to_owned())
        })
}

/// `signatureTimestamp:20732` (o `sts:20732`) en base.js
fn marca_de_firma(base: &str) -> Option<u32> {
    [
        "signatureTimestamp",
        "sts",
    ]
    .iter()
    .find_map(|clave| {
        base.match_indices(clave)
            .find_map(|(desde, _)| {
                let resto = base[desde + clave.len()..]
                    .trim_start()
                    .strip_prefix(':')?
                    .trim_start();
                let digitos: String = resto
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                (digitos.len() == 5)
                    .then(|| {
                        digitos
                            .parse()
                            .ok()
                    })
                    .flatten()
            })
    })
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_lee_la_version_del_reproductor() {
        let iframe = r#"var scriptUrl = 'https:\/\/www.youtube.com\/s\/player\/9a3c7f1e\/www-widgetapi.vflset\/www-widgetapi.js';"#;
        assert_eq!(id_del_reproductor(iframe).as_deref(), Some("9a3c7f1e"));
        assert_eq!(id_del_reproductor("nada que ver"), None);
        // "player" seguido de algo que no es una versión
        assert_eq!(id_del_reproductor("/s/player/no-es-hexa/x"), None);
    }

    #[test]
    fn se_lee_la_marca_de_firma() {
        assert_eq!(marca_de_firma("a,signatureTimestamp:20732,b"), Some(20732));
        assert_eq!(marca_de_firma("x={sts: 20450}"), Some(20450));
        assert_eq!(marca_de_firma("sts:123"), None);
        assert_eq!(marca_de_firma("nada"), None);
    }

    /// Usa internet y QuickJS de verdad: `cargo test -- --ignored`.
    /// Prepara el reproductor actual de YouTube y resuelve un `n` de prueba.
    #[test]
    #[ignore]
    fn el_solver_entiende_el_reproductor_actual() {
        let reproductor = reproductor().expect("no se pudo preparar el reproductor");
        assert!(reproductor.sts > 10_000);
        let (n, sig) =
            resolver(&reproductor, Some("ahUnaPruebaDeN1234".into()), None).expect("no resolvió");
        let n = n.expect("sin n");
        assert!(!n.is_empty());
        assert_ne!(
            n, "ahUnaPruebaDeN1234",
            "el n quedó igual: no se transformó"
        );
        assert!(sig.is_none());
    }
}
