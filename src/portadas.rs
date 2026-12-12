// Portadas de las canciones. Cada una se baja una sola vez, en segundo plano,
// y queda en memoria mientras la app esté abierta y en la caché del disco
// (así al reabrir la app aparecen sin internet). Si una falla, se reintenta
// pasados 30 s, como en ytm-rs.
//
// YouTube no manda la carátula cuadrada a quien no tiene sesión, pero sí la miniatura
// del video: para las canciones de un álbum es la carátula al centro de un cuadro 16:9.
// Recortando el centro (ObjectFit::Cover en un cuadrado) queda la carátula justa.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::ensure;
use gpui::{Image, ImageFormat};

use crate::{cache, red};

/// La miniatura mediana (320×180): recortada al centro da 180×180,
/// suficiente para el reproductor y la cabecera de la cola
fn url_de(video_id: &str) -> String {
    format!("https://i.ytimg.com/vi/{video_id}/mqdefault.jpg")
}

/// Tope de una portada (las miniaturas pesan unos 20 KB)
const MAXIMO: u64 = 2 * 1024 * 1024;

/// Solo se guardan en disco las de hasta este tamaño (como en ytm-rs)
const MAXIMO_EN_DISCO: usize = 256 * 1024;

/// Una que falló se vuelve a intentar pasado este tiempo
const REINTENTAR: Duration = Duration::from_secs(30);

enum Portada {
    Bajando,
    Lista(Arc<Image>),
    /// No se pudo (y cuándo): se reintenta pasado `REINTENTAR`
    Fallo(Instant),
}

#[derive(Default)]
pub struct Portadas {
    /// Por ID de video
    guardadas: HashMap<String, Portada>,
}

impl Portadas {
    /// La portada del video, si ya llegó
    pub fn de(&self, video_id: &str) -> Option<Arc<Image>> {
        match self
            .guardadas
            .get(video_id)
        {
            Some(Portada::Lista(imagen)) => Some(imagen.clone()),
            _ => None,
        }
    }

    /// Anota que se va a bajar. `false` si ya está, si va en camino,
    /// o si falló hace poco.
    pub fn empezar(&mut self, video_id: &str) -> bool {
        let pedir = match self
            .guardadas
            .get(video_id)
        {
            None => true,
            Some(Portada::Fallo(cuando)) => cuando.elapsed() >= REINTENTAR,
            Some(Portada::Bajando | Portada::Lista(_)) => false,
        };
        if !pedir {
            return false;
        }
        self.guardadas
            .insert(video_id.to_owned(), Portada::Bajando);
        true
    }

    /// Guarda lo que llegó (o que falló)
    pub fn terminar(&mut self, video_id: &str, resultado: anyhow::Result<Arc<Image>>) {
        let portada = match resultado {
            Ok(imagen) => Portada::Lista(imagen),
            Err(error) => {
                log::warn!("portada de {video_id}: {error:#}");
                Portada::Fallo(Instant::now())
            }
        };
        self.guardadas
            .insert(video_id.to_owned(), portada);
    }
}

/// La portada de un video: de la caché del disco si está, si no de internet
/// (y queda guardada). Se llama en segundo plano.
pub fn bajar(video_id: &str) -> anyhow::Result<Arc<Image>> {
    let nombre = format!("{video_id}.jpg");
    if let Some(bytes) = cache::leer_bytes(cache::PORTADAS, &nombre)
        && !bytes.is_empty()
    {
        return Ok(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)));
    }

    let bytes = red::cliente()
        .get(url_de(video_id))
        .call()?
        .body_mut()
        .with_config()
        .limit(MAXIMO)
        .read_to_vec()?;
    ensure!(!bytes.is_empty(), "llegó vacía");
    if bytes.len() <= MAXIMO_EN_DISCO {
        cache::guardar_bytes(cache::PORTADAS, &nombre, &bytes);
    }
    Ok(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_url_es_la_miniatura_mediana() {
        assert_eq!(
            url_de("N_o44QYm2wE"),
            "https://i.ytimg.com/vi/N_o44QYm2wE/mqdefault.jpg"
        );
    }

    #[test]
    fn cada_portada_se_pide_una_sola_vez() {
        let mut portadas = Portadas::default();
        assert!(portadas.empezar("uno"));
        assert!(!portadas.empezar("uno"));
        assert!(
            portadas
                .de("uno")
                .is_none()
        );

        // Recién fallada no se vuelve a pedir
        portadas.terminar("uno", Err(anyhow::anyhow!("sin internet")));
        assert!(!portadas.empezar("uno"));
        assert!(
            portadas
                .de("uno")
                .is_none()
        );
    }

    #[test]
    fn una_que_fallo_se_reintenta_pasados_30_segundos() {
        let mut portadas = Portadas::default();
        let hace_un_rato = Instant::now()
            .checked_sub(REINTENTAR + Duration::from_secs(1))
            .unwrap();
        portadas
            .guardadas
            .insert("uno".into(), Portada::Fallo(hace_un_rato));
        assert!(portadas.empezar("uno"));
    }

    #[test]
    fn la_que_llega_queda_guardada() {
        let mut portadas = Portadas::default();
        portadas.empezar("dos");
        let imagen = Arc::new(Image::from_bytes(
            ImageFormat::Jpeg,
            vec![
                1, 2, 3,
            ],
        ));
        portadas.terminar("dos", Ok(imagen));
        assert!(
            portadas
                .de("dos")
                .is_some()
        );
    }

    /// Usa internet: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn youtube_entrega_la_portada() {
        let imagen = bajar("N_o44QYm2wE").expect("no bajó");
        // Un JPEG empieza con FF D8
        assert_eq!(
            &imagen.bytes[..2],
            &[
                0xFF, 0xD8
            ]
        );
    }
}
