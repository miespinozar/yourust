// Portadas de las canciones. Cada una se baja una sola vez, en segundo plano,
// y queda en memoria mientras la app esté abierta y en la caché del disco
// (así al reabrir la app aparecen sin internet). Si una falla, se reintenta
// pasados 30 s, como en ytm-rs.
//
// Cada portada tiene una clave (el ID del video, o la lista de un álbum) y una URL:
// - La búsqueda trae la carátula cuadrada de verdad (googleusercontent), que se pide
//   del tamaño que se va a mostrar.
// - Las canciones de un álbum (de /next) no la traen, pero sí está la miniatura del
//   video: la carátula al centro de un cuadro 16:9. Recortando el centro
//   (ObjectFit::Cover en un cuadrado) queda la carátula justa.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::ensure;
use gpui::{Image, ImageFormat};

use crate::cancion::Cancion;
use crate::innertube::Album;
use crate::{cache, red};

/// La miniatura mediana del video (320×180): recortada al centro da 180×180,
/// suficiente para el reproductor y la cabecera de la cola
fn miniatura(video_id: &str) -> String {
    format!("https://i.ytimg.com/vi/{video_id}/mqdefault.jpg")
}

/// El tamaño (en píxeles) con que se piden las carátulas cuadradas
const LADO: u32 = 226;

/// Las carátulas de googleusercontent traen su tamaño al final ("=w60-h60-l90-rj"):
/// se cambia por el que se quiere. "-rj" pide que llegue en JPEG.
fn agrandar(url: &str, lado: u32) -> String {
    match url.rfind('=') {
        Some(igual) if url[igual + 1..].starts_with('w') => {
            format!("{}=w{lado}-h{lado}-l90-rj", &url[..igual])
        }
        _ => url.to_owned(),
    }
}

/// La clave y la URL de la portada de una canción
pub fn de_cancion(cancion: &Cancion) -> Option<(String, String)> {
    let video_id = cancion.video_id()?;
    let url = match &cancion.portada {
        Some(cuadrada) => agrandar(cuadrada, LADO),
        None => miniatura(video_id),
    };
    Some((video_id.to_owned(), url))
}

/// La portada de una canción como la quiere el sistema (MPRIS): el archivo de la
/// caché si ya está guardada (KDE lo carga al tiro), si no la URL de internet
pub fn para_el_sistema(cancion: &Cancion) -> Option<String> {
    let (clave, url) = de_cancion(cancion)?;
    let archivo = cache::carpeta(cache::PORTADAS)?.join(format!("{clave}.jpg"));
    if archivo.is_file() {
        return Some(format!("file://{}", archivo.display()));
    }
    Some(url)
}

/// La clave y la URL de una portada cuadrada cualquiera (las tarjetas de la biblioteca
/// y del inicio), pedida del tamaño que se muestra
pub fn de_url(clave: &str, url: &str) -> (String, String) {
    (clave.to_owned(), agrandar(url, LADO))
}

/// La clave y la URL de la portada de un álbum
pub fn de_album(album: &Album) -> Option<(String, String)> {
    let url = agrandar(
        album
            .portada
            .as_deref()?,
        LADO,
    );
    Some((
        album
            .lista
            .clone(),
        url,
    ))
}

/// Qué formato tiene una imagen, mirando sus primeros bytes
fn formato(bytes: &[u8]) -> ImageFormat {
    if bytes.starts_with(b"\x89PNG") {
        ImageFormat::Png
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        ImageFormat::Webp
    } else if bytes.starts_with(b"GIF8") {
        ImageFormat::Gif
    } else {
        ImageFormat::Jpeg
    }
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
    /// Por clave (el ID del video, o la lista del álbum)
    guardadas: HashMap<String, Portada>,
}

impl Portadas {
    /// La portada con esa clave, si ya llegó
    pub fn de(&self, clave: &str) -> Option<Arc<Image>> {
        match self
            .guardadas
            .get(clave)
        {
            Some(Portada::Lista(imagen)) => Some(imagen.clone()),
            _ => None,
        }
    }

    /// Anota que se va a bajar. `false` si ya está, si va en camino,
    /// o si falló hace poco.
    pub fn empezar(&mut self, clave: &str) -> bool {
        let pedir = match self
            .guardadas
            .get(clave)
        {
            None => true,
            Some(Portada::Fallo(cuando)) => cuando.elapsed() >= REINTENTAR,
            Some(Portada::Bajando | Portada::Lista(_)) => false,
        };
        if !pedir {
            return false;
        }
        self.guardadas
            .insert(clave.to_owned(), Portada::Bajando);
        true
    }

    /// Guarda lo que llegó (o que falló)
    pub fn terminar(&mut self, clave: &str, resultado: anyhow::Result<Arc<Image>>) {
        let portada = match resultado {
            Ok(imagen) => Portada::Lista(imagen),
            Err(error) => {
                log::warn!("portada de {clave}: {error:#}");
                Portada::Fallo(Instant::now())
            }
        };
        self.guardadas
            .insert(clave.to_owned(), portada);
    }
}

/// Una portada: de la caché del disco si está, si no de internet
/// (y queda guardada). Se llama en segundo plano.
pub fn bajar(clave: &str, url: &str) -> anyhow::Result<Arc<Image>> {
    let nombre = format!("{clave}.jpg");
    if let Some(bytes) = cache::leer_bytes(cache::PORTADAS, &nombre)
        && !bytes.is_empty()
    {
        return Ok(Arc::new(Image::from_bytes(formato(&bytes), bytes)));
    }

    let bytes = red::cliente()
        .get(url)
        .call()?
        .body_mut()
        .with_config()
        .limit(MAXIMO)
        .read_to_vec()?;
    ensure!(!bytes.is_empty(), "llegó vacía");
    if bytes.len() <= MAXIMO_EN_DISCO {
        cache::guardar_bytes(cache::PORTADAS, &nombre, &bytes);
    }
    Ok(Arc::new(Image::from_bytes(formato(&bytes), bytes)))
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_url_es_la_miniatura_mediana() {
        assert_eq!(
            miniatura("N_o44QYm2wE"),
            "https://i.ytimg.com/vi/N_o44QYm2wE/mqdefault.jpg"
        );
    }

    #[test]
    fn las_caratulas_se_piden_del_tamano_que_se_muestran() {
        assert_eq!(
            agrandar("https://yt3.googleusercontent.com/abc=w60-h60-l90-rj", 226),
            "https://yt3.googleusercontent.com/abc=w226-h226-l90-rj"
        );
        // Una URL sin tamaño queda igual
        assert_eq!(
            agrandar("https://i.ytimg.com/vi/x/mqdefault.jpg", 226),
            "https://i.ytimg.com/vi/x/mqdefault.jpg"
        );
    }

    #[test]
    fn se_reconoce_el_formato_por_los_primeros_bytes() {
        assert_eq!(formato(b"\x89PNG\r\n"), ImageFormat::Png);
        assert_eq!(formato(b"RIFF\0\0\0\0WEBPVP8"), ImageFormat::Webp);
        assert_eq!(
            formato(&[
                0xFF, 0xD8, 0xFF
            ]),
            ImageFormat::Jpeg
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
        let imagen = bajar("prueba-N_o44QYm2wE", &miniatura("N_o44QYm2wE")).expect("no bajó");
        // Un JPEG empieza con FF D8
        assert_eq!(
            &imagen.bytes[..2],
            &[
                0xFF, 0xD8
            ]
        );
    }
}
