// Portadas de las canciones. Cada una se baja una sola vez, en segundo plano,
// y queda en memoria mientras la app esté abierta.
//
// YouTube no manda la carátula cuadrada a quien no tiene sesión, pero sí la miniatura
// del video: para las canciones de un álbum es la carátula al centro de un cuadro 16:9.
// Recortando el centro (ObjectFit::Cover en un cuadrado) queda la carátula justa.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::ensure;
use gpui::{Image, ImageFormat};

/// La miniatura mediana (320×180): recortada al centro da 180×180,
/// suficiente para el reproductor y la cabecera de la cola
fn url_de(video_id: &str) -> String {
    format!("https://i.ytimg.com/vi/{video_id}/mqdefault.jpg")
}

/// Tope de una portada (las miniaturas pesan unos 20 KB)
const MAXIMO: u64 = 2 * 1024 * 1024;

enum Portada {
    Bajando,
    Lista(Arc<Image>),
    /// No se pudo; no se vuelve a intentar hasta reabrir la app
    Fallo,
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

    /// Anota que se va a bajar. `false` si ya se pidió antes (o ya está).
    pub fn empezar(&mut self, video_id: &str) -> bool {
        if self
            .guardadas
            .contains_key(video_id)
        {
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
                Portada::Fallo
            }
        };
        self.guardadas
            .insert(video_id.to_owned(), portada);
    }
}

/// Baja la portada de un video. Usa internet: se llama en segundo plano.
pub fn bajar(video_id: &str) -> anyhow::Result<Arc<Image>> {
    let agente: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let bytes = agente
        .get(url_de(video_id))
        .call()?
        .body_mut()
        .with_config()
        .limit(MAXIMO)
        .read_to_vec()?;
    ensure!(!bytes.is_empty(), "llegó vacía");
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

        // Aunque falle, no se vuelve a pedir
        portadas.terminar("uno", Err(anyhow::anyhow!("sin internet")));
        assert!(!portadas.empezar("uno"));
        assert!(
            portadas
                .de("uno")
                .is_none()
        );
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
