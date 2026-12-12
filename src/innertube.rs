// InnerTube: la API interna de YouTube, la que usan sus propias apps.
// Aquí solo se usa para una cosa: dado un video, conseguir la URL de su audio.
//
// Igual que ytm-rs, se le pregunta a /player haciéndose pasar por el cliente de
// visionOS (Apple Vision). Hoy ese cliente recibe URLs sin cifrar que no necesitan
// PO token, así que no hay que descifrar nada. Los datos del cliente son los de
// yt-dlp (yt_dlp/extractor/youtube/_base.py): si YouTube lo cambia, actualizar junto.
//
// Ojo: esto se rompe de vez en cuando, porque YouTube cambia sus clientes. Es parte
// del juego (ver la memoria del proyecto): cuando pase, mirar qué cambió yt-dlp.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde_json::{Value, json};

use crate::stream::{Fuente, Rango};

// ---- El cliente visionOS -------------------------------------------------------

const CLIENTE: &str = "VISIONOS";
/// `X-YouTube-Client-Name`: el número de cliente de visionOS
const CLIENTE_NUMERO: &str = "101";
const CLIENTE_VERSION: &str = "1.02";
const MODELO: &str = "RealityDevice17,1";
const SISTEMA: &str = "visionOS";
const SISTEMA_VERSION: &str = "26.5.23O471";

/// El navegador de visionOS. Con este mismo hay que pedir después el audio a googlevideo.
pub const AGENTE_VISIONOS: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

/// Para leer music.youtube.com como un Chrome normal
const AGENTE_WEB: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// Acepta el aviso de cookies de Google, que en Europa tapa la página
const CONSENTIMIENTO: &str = "SOCS=CAISAiAD";

/// El "visitante" se renueva una vez al día
const VISITANTE_DURA: Duration = Duration::from_secs(24 * 3600);

/// Calidades que se buscan, en orden: por ahora solo AAC (itag 140, ~128 kbps).
/// Opus (251) llega cuando tengamos su decodificador. La 139 (HE-AAC) no sirve:
/// necesita SBR, que el AAC de Symphonia no hace.
const ITAGS: &[u64] = &[140];

// ---- Lo que sale de aquí -------------------------------------------------------

/// El audio de un video, listo para el streaming
#[derive(Debug)]
pub struct Audio {
    pub url: String,
    pub tamano: u64,
    /// Lo que YouTube dice que dura (el MP4 a veces no lo trae)
    pub duracion: Option<Duration>,
}

impl Audio {
    /// googlevideo quiere los rangos como `&range=` en la URL y el mismo
    /// navegador con el que se pidió /player
    pub fn fuente(self) -> Fuente {
        Fuente {
            url: self.url,
            tamano: Some(self.tamano),
            rango: Rango::Parametro,
            agente: AGENTE_VISIONOS,
        }
    }
}

/// Pregunta a YouTube por el audio del video `video_id`
pub fn audio_de(video_id: &str) -> anyhow::Result<Audio> {
    let agente = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();

    let visitante = visitante(&agente)?;
    let respuesta = reproductor(&agente, video_id, &visitante)?;
    elegir_audio(&respuesta)
        .with_context(|| format!("{video_id}: YouTube no mandó audio que sepamos tocar"))
}

// ---- El "visitante" ------------------------------------------------------------

/// El último visitante que se consiguió y cuándo
static VISITANTE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// YouTube identifica a quien no tiene sesión con un "visitorData", que viene
/// en la página de music.youtube.com. Se guarda un día para no bajarla cada vez.
fn visitante(agente: &ureq::Agent) -> anyhow::Result<String> {
    let mut guardado = VISITANTE
        .lock()
        .unwrap_or_else(|envenenado| envenenado.into_inner());
    if let Some((visitante, cuando)) = guardado.as_ref()
        && cuando.elapsed() < VISITANTE_DURA
    {
        return Ok(visitante.clone());
    }

    let pagina = agente
        .get("https://music.youtube.com")
        .header("User-Agent", AGENTE_WEB)
        .header("Cookie", CONSENTIMIENTO)
        .call()
        .context("no se pudo abrir music.youtube.com")?
        .body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_to_string()?;

    let visitante = entre(&pagina, "\"VISITOR_DATA\":\"", "\"")
        .filter(|visitante| !visitante.is_empty())
        .context("music.youtube.com no trajo el VISITOR_DATA")?
        .to_owned();

    *guardado = Some((visitante.clone(), Instant::now()));
    Ok(visitante)
}

/// El texto entre `antes` y `despues`
fn entre<'a>(texto: &'a str, antes: &str, despues: &str) -> Option<&'a str> {
    let desde = texto.find(antes)? + antes.len();
    let largo = texto[desde..].find(despues)?;
    Some(&texto[desde..desde + largo])
}

// ---- /player -------------------------------------------------------------------

fn reproductor(agente: &ureq::Agent, video_id: &str, visitante: &str) -> anyhow::Result<Value> {
    let cuerpo = json!({
        "context": {
            "client": {
                "clientName": CLIENTE,
                "clientVersion": CLIENTE_VERSION,
                "deviceMake": "Apple",
                "deviceModel": MODELO,
                "userAgent": AGENTE_VISIONOS,
                "osName": SISTEMA,
                "osVersion": SISTEMA_VERSION,
                "hl": "es",
                "gl": "CL",
                "visitorData": visitante,
            }
        },
        "videoId": video_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });

    let respuesta: Value = agente
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("User-Agent", AGENTE_VISIONOS)
        .header("X-YouTube-Client-Name", CLIENTE_NUMERO)
        .header("X-YouTube-Client-Version", CLIENTE_VERSION)
        .header("X-Goog-Visitor-Id", visitante)
        .header("Origin", "https://www.youtube.com")
        .send_json(&cuerpo)
        .context("YouTube no respondió a /player")?
        .body_mut()
        .read_json()?;

    // "OK", o por qué no se puede: LOGIN_REQUIRED, UNPLAYABLE, ERROR…
    let estado = &respuesta["playabilityStatus"];
    if estado["status"] != "OK" {
        bail!(
            "YouTube no deja reproducirla ({}: {})",
            estado["status"]
                .as_str()
                .unwrap_or("?"),
            estado["reason"]
                .as_str()
                .unwrap_or("sin motivo"),
        );
    }
    Ok(respuesta)
}

/// Elige el audio de la respuesta de /player
fn elegir_audio(respuesta: &Value) -> Option<Audio> {
    let formatos = respuesta["streamingData"]["adaptiveFormats"].as_array()?;

    ITAGS
        .iter()
        .find_map(|&itag| {
            let formato = formato_original(formatos, itag)?;
            let audio = Audio {
                url: formato["url"]
                    .as_str()?
                    .to_owned(),
                tamano: formato["contentLength"]
                    .as_str()?
                    .parse()
                    .ok()?,
                duracion: formato["approxDurationMs"]
                    .as_str()
                    .and_then(|ms| {
                        ms.parse()
                            .ok()
                    })
                    .map(Duration::from_millis),
            };
            log::info!(
                "YouTube: itag {itag}, {} kbps, {} KB",
                formato["averageBitrate"]
                    .as_u64()
                    .unwrap_or(0)
                    / 1000,
                audio.tamano / 1024
            );
            Some(audio)
        })
}

/// El formato `itag` en el idioma original. Los videos doblados traen cada itag
/// una vez por idioma; el original es el que viene marcado por defecto.
fn formato_original(formatos: &[Value], itag: u64) -> Option<&Value> {
    let con_itag = || {
        formatos
            .iter()
            .filter(move |formato| formato["itag"] == itag)
    };
    con_itag()
        .find(|formato| formato["audioTrack"]["audioIsDefault"] == true)
        .or_else(|| con_itag().next())
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn entre_saca_el_visitante_de_la_pagina() {
        let pagina =
            r#"ytcfg.set({"INNERTUBE_CLIENT_VERSION":"1.2026","VISITOR_DATA":"Cgt4eXo%3D"});"#;
        assert_eq!(
            entre(pagina, "\"VISITOR_DATA\":\"", "\""),
            Some("Cgt4eXo%3D")
        );
        assert_eq!(entre(pagina, "\"NO_ESTA\":\"", "\""), None);
    }

    #[test]
    fn elige_la_140_en_el_idioma_original() {
        let respuesta = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 251, "url": "https://opus", "contentLength": "1" },
                    {
                        "itag": 140,
                        "url": "https://doblada",
                        "contentLength": "2",
                        "audioTrack": { "audioIsDefault": false }
                    },
                    {
                        "itag": 140,
                        "url": "https://original",
                        "contentLength": "3456",
                        "approxDurationMs": "187000",
                        "audioTrack": { "audioIsDefault": true }
                    }
                ]
            }
        });

        let audio = elegir_audio(&respuesta).unwrap();
        assert_eq!(audio.url, "https://original");
        assert_eq!(audio.tamano, 3456);
        assert_eq!(audio.duracion, Some(Duration::from_secs(187)));
    }

    #[test]
    fn sin_aac_no_hay_audio() {
        let respuesta = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 251, "url": "https://opus", "contentLength": "1" }
                ]
            }
        });
        assert!(elegir_audio(&respuesta).is_none());
    }

    /// Usa internet: `cargo test -- --ignored`.
    /// "Me at the zoo", el primer video de YouTube: corto y no se va a borrar.
    #[test]
    #[ignore]
    fn youtube_entrega_el_audio_de_un_video() {
        let audio = audio_de("jNQXAC9IVRw").expect("YouTube no lo entregó");
        assert!(audio.tamano > 0);
        assert!(
            audio
                .url
                .starts_with("https://")
        );
    }
}
