// Entiende los links de YouTube y YouTube Music tal como se copian del navegador:
//
//   https://music.youtube.com/watch?v=N_o44QYm2wE                → una canción
//   https://music.youtube.com/playlist?list=OLAK5uy_…             → un álbum o playlist
//   https://music.youtube.com/watch?v=N_o44QYm2wE&list=OLAK5uy_…  → el álbum, desde esa canción
//   https://youtu.be/N_o44QYm2wE                                  → una canción
//   N_o44QYm2wE                                                   → el ID solo, también vale

/// Lo que se sacó de un link
#[derive(Debug, PartialEq, Eq)]
pub enum Enlace {
    Video(String),
    Lista {
        lista: String,
        /// La canción por la que empezar, si el link traía una
        desde: Option<String>,
    },
}

/// Lee un link (o un ID suelto). `None` si no se entiende.
pub fn leer(texto: &str) -> Option<Enlace> {
    let texto = texto.trim();

    // youtu.be/ID: el ID va en la ruta, no en los parámetros
    if let Some(resto) = texto
        .split_once("youtu.be/")
        .map(|(_, resto)| resto)
    {
        let id = resto
            .split([
                '?', '&', '/',
            ])
            .next()?;
        return es_id_de_video(id).then(|| Enlace::Video(id.to_owned()));
    }

    // Un link con parámetros (?v=…&list=…)
    if let Some((_, parametros)) = texto.split_once('?') {
        let video = parametro(parametros, "v").filter(|id| es_id_de_video(id));
        let lista = parametro(parametros, "list").filter(|id| es_id_de_lista(id));
        return match (lista, video) {
            (Some(lista), desde) => Some(Enlace::Lista {
                lista: lista.to_owned(),
                desde: desde.map(str::to_owned),
            }),
            (None, Some(video)) => Some(Enlace::Video(video.to_owned())),
            (None, None) => None,
        };
    }

    // Un ID suelto: los de video tienen 11 caracteres, los de lista son más largos
    if es_id_de_video(texto) {
        Some(Enlace::Video(texto.to_owned()))
    } else if es_id_de_lista(texto) {
        Some(Enlace::Lista {
            lista: texto.to_owned(),
            desde: None,
        })
    } else {
        None
    }
}

/// El valor de `nombre` en "a=1&b=2&…"
fn parametro<'a>(parametros: &'a str, nombre: &str) -> Option<&'a str> {
    parametros
        .split('&')
        .filter_map(|par| par.split_once('='))
        .find(|(clave, _)| *clave == nombre)
        .map(|(_, valor)| {
            // Por si el link trae algo pegado después (#…)
            valor
                .split('#')
                .next()
                .unwrap_or(valor)
        })
}

/// Los IDs de video de YouTube: 11 caracteres de letras, números, - y _
fn es_id_de_video(id: &str) -> bool {
    id.len() == 11 && solo_caracteres_de_id(id)
}

/// Los IDs de listas: OLAK5uy_… (álbumes), PL… (playlists), RD… (mixes)…
/// Todos son más largos que los de video.
fn es_id_de_lista(id: &str) -> bool {
    id.len() > 11 && solo_caracteres_de_id(id)
}

fn solo_caracteres_de_id(id: &str) -> bool {
    id.chars()
        .all(|caracter| caracter.is_ascii_alphanumeric() || caracter == '-' || caracter == '_')
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    const ALBUM: &str = "OLAK5uy_ndQHwiHLu5jI33BpuUjKD9u7qupslLm6s";

    fn video(id: &str) -> Option<Enlace> {
        Some(Enlace::Video(id.into()))
    }

    fn lista(id: &str, desde: Option<&str>) -> Option<Enlace> {
        Some(Enlace::Lista {
            lista: id.into(),
            desde: desde.map(Into::into),
        })
    }

    #[test]
    fn link_de_cancion() {
        assert_eq!(
            leer("https://music.youtube.com/watch?v=N_o44QYm2wE"),
            video("N_o44QYm2wE")
        );
        assert_eq!(
            leer("https://www.youtube.com/watch?v=N_o44QYm2wE&t=42s"),
            video("N_o44QYm2wE")
        );
        assert_eq!(
            leer("https://youtu.be/N_o44QYm2wE?si=abc"),
            video("N_o44QYm2wE")
        );
    }

    #[test]
    fn link_de_album() {
        let link = format!("https://music.youtube.com/playlist?list={ALBUM}");
        assert_eq!(leer(&link), lista(ALBUM, None));
    }

    #[test]
    fn cancion_dentro_de_un_album() {
        let link = format!("https://music.youtube.com/watch?v=L1aT02361cc&list={ALBUM}");
        assert_eq!(leer(&link), lista(ALBUM, Some("L1aT02361cc")));
    }

    #[test]
    fn ids_sueltos() {
        assert_eq!(leer("  N_o44QYm2wE  "), video("N_o44QYm2wE"));
        assert_eq!(leer(ALBUM), lista(ALBUM, None));
    }

    #[test]
    fn lo_que_no_es_link_no_se_entiende() {
        assert_eq!(leer(""), None);
        assert_eq!(leer("hola"), None);
        assert_eq!(leer("https://music.youtube.com/"), None);
        assert_eq!(leer("https://music.youtube.com/watch?v=corto"), None);
        assert_eq!(leer("N_o44QYm2w!"), None);
    }
}
