// Calidad Premium: el audio de una canción pedido con la sesión, como la web de
// YouTube Music (el cliente WEB_REMIX), en vez del cliente visionOS sin sesión.
//
// Con Premium, YouTube entrega la itag 774 (Opus a ~256 kbps) y la 141 (AAC a 256 kbps),
// además de las de siempre, y deja tocar canciones que son solo para Premium o piden
// edad. A cambio, sus URLs vienen con los acertijos `sig` y `n` (ver solver.rs).
// Igual que ytm-rs: solo se usa con Premium (sin Premium, googlevideo corta en 1 MiB
// porque pide un PO token), y si algo falla se vuelve al camino sin sesión.

use anyhow::Context as _;
use serde_json::Value;
use url::Url;

use crate::innertube::{self, Audio};
use crate::{sesion, solver};

/// Las calidades que se buscan, en orden (las mismas de ytm-rs para tocar):
/// Opus ~256 kbps, AAC 256 kbps, y las de siempre si no hay de esas
const ITAGS: &[u64] = &[
    774, 141, 251, 140,
];

/// Las de Opus en WebM (las demás son AAC en MP4)
const ITAGS_OPUS: &[u64] = &[
    774, 251,
];

/// El audio de `video_id` en calidad Premium. Usa internet y el solver: en segundo plano.
pub fn audio(video_id: &str) -> anyhow::Result<Audio> {
    let sesion = sesion::actual().context("no hay sesión")?;
    let reproductor = solver::reproductor()?;
    let respuesta = sesion::reproductor_web(&sesion, video_id, reproductor.sts)?;

    let estado = &respuesta["playabilityStatus"];
    anyhow::ensure!(
        estado["status"] == "OK",
        "YouTube no deja reproducirla ({}: {})",
        estado["status"]
            .as_str()
            .unwrap_or("?"),
        estado["reason"]
            .as_str()
            .unwrap_or("sin motivo"),
    );

    let formatos = respuesta["streamingData"]["adaptiveFormats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let (itag, formato) = ITAGS
        .iter()
        .find_map(|&itag| {
            innertube::formato_original(formatos, itag).map(|formato| (itag, formato))
        })
        .context("el reproductor web no mandó audio que sepamos tocar")?;

    let tamano = formato["contentLength"]
        .as_str()
        .and_then(|tamano| {
            tamano
                .parse()
                .ok()
        })
        .context("sin tamaño")?;
    let duracion = formato["approxDurationMs"]
        .as_str()
        .and_then(|ms| {
            ms.parse()
                .ok()
        })
        .map(std::time::Duration::from_millis);

    let url = url_resuelta(formato, &reproductor)?;
    log::info!(
        "Premium: itag {itag}, {} kbps",
        formato["averageBitrate"]
            .as_u64()
            .or(formato["bitrate"].as_u64())
            .unwrap_or(0)
            / 1000
    );

    Ok(Audio {
        url,
        tamano,
        duracion,
        sonoridad_db: innertube::sonoridad(&respuesta, formato),
        opus: ITAGS_OPUS.contains(&itag),
        premium: true,
    })
}

/// La URL lista para usar. Viene directa, o como `signatureCipher`
/// ("s=<firma cifrada>&sp=<nombre>&url=<url>"); en los dos casos el `n` se transforma.
fn url_resuelta(formato: &Value, reproductor: &solver::Reproductor) -> anyhow::Result<String> {
    let (cruda, cifrado) = partes_de_la_url(formato)?;
    let mut url = Url::parse(&cruda)?;
    let mut parametros: Vec<(String, String)> = url
        .query_pairs()
        .into_owned()
        .collect();

    let n = parametros
        .iter()
        .find(|(clave, _)| clave == "n")
        .map(|(_, valor)| valor.clone());
    let firma = cifrado
        .as_ref()
        .map(|(firma, _)| firma.clone());
    let (n_resuelto, firma_resuelta) = solver::resolver(reproductor, n, firma)?;

    if let Some(n) = n_resuelto {
        for (clave, valor) in &mut parametros {
            if clave == "n" {
                *valor = n.clone();
            }
        }
    }
    if let (Some(firma), Some((_, nombre))) = (firma_resuelta, cifrado) {
        parametros.push((nombre, firma));
    }

    url.query_pairs_mut()
        .clear()
        .extend_pairs(parametros);
    Ok(url.into())
}

/// La URL del formato y, si viene cifrada, la firma y el nombre del parámetro donde va
fn partes_de_la_url(formato: &Value) -> anyhow::Result<(String, Option<(String, String)>)> {
    if let Some(url) = formato["url"].as_str() {
        return Ok((url.to_owned(), None));
    }
    let cifrado = formato["signatureCipher"]
        .as_str()
        .context("el formato no trae URL")?;
    // Es una "query string": se lee igual que los parámetros de una URL
    let parametros: Vec<(String, String)> = Url::parse(&format!("http://x/?{cifrado}"))?
        .query_pairs()
        .into_owned()
        .collect();
    let leer = |nombre: &str| {
        parametros
            .iter()
            .find(|(clave, _)| clave == nombre)
            .map(|(_, valor)| valor.clone())
    };
    let url = leer("url").context("el cifrado no trae la URL")?;
    let firma = leer("s").context("el cifrado no trae la firma")?;
    let nombre = leer("sp").unwrap_or_else(|| "signature".into());
    Ok((url, Some((firma, nombre))))
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use serde_json::json;

    use super::*;

    #[test]
    fn una_url_directa_no_trae_firma() {
        let formato = json!({ "url": "https://rr1.googlevideo.com/videoplayback?n=abc&itag=774" });
        let (url, cifrado) = partes_de_la_url(&formato).unwrap();
        assert_eq!(
            url,
            "https://rr1.googlevideo.com/videoplayback?n=abc&itag=774"
        );
        assert!(cifrado.is_none());
    }

    #[test]
    fn una_url_cifrada_trae_firma_y_donde_va() {
        // La URL va codificada dentro del cifrado
        let formato = json!({
            "signatureCipher": "s=FIRMA%3D%3D&sp=sig&url=https%3A%2F%2Frr1.googlevideo.com%2Fvideoplayback%3Fn%3Dabc%26itag%3D141"
        });
        let (url, cifrado) = partes_de_la_url(&formato).unwrap();
        assert_eq!(
            url,
            "https://rr1.googlevideo.com/videoplayback?n=abc&itag=141"
        );
        assert_eq!(cifrado, Some(("FIRMA==".into(), "sig".into())));
    }

    #[test]
    fn sin_url_ni_cifrado_es_un_error() {
        assert!(partes_de_la_url(&json!({ "itag": 774 })).is_err());
    }

    /// Usa internet, el llavero y tu cuenta: `cargo test -- --ignored`.
    /// Solo corre si hay una sesión guardada (si no, no prueba nada). No imprime nada
    /// de la cuenta.
    #[test]
    #[ignore]
    fn con_la_sesion_suena_en_calidad_premium() {
        if sesion::cargar().is_none() {
            eprintln!("sin sesión guardada: no se prueba");
            return;
        }
        let audio = audio("N_o44QYm2wE").expect("no se pudo pedir con la sesión");
        assert!(audio.premium);
        assert!(audio.tamano > 0);
    }
}
