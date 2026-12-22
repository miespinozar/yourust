// La página de un artista, como en YouTube Music: su foto, cuánta gente lo escucha,
// sus canciones más escuchadas, su radio (el "Mix" de la cabecera) y los carruseles de
// álbumes, singles, videos, playlists y artistas parecidos.
//
// Se pide con `browse` y el ID del canal ("UC…") como el cliente web de YouTube Music,
// sin sesión. Sirve tanto el ID del artista de YouTube Music como el de
// su canal oficial de YouTube: YouTube Music abre los dos como la misma página.
//
// Los carruseles se leen con las mismas tarjetas de la biblioteca (biblioteca.rs):
// un álbum suena, una playlist suena, un artista abre su página.
//
// Lo que falta: la descripción y "Ver todo" (todas las canciones, todos los álbumes);
// aquí va lo que trae la primera página.

use anyhow::Context as _;
use serde_json::{Value, json};

use crate::biblioteca::{self, Estante, Forma};
use crate::cancion::{Cancion, Origen};
use crate::innertube::{self, id_de_artista, texto};

/// La página de un artista
#[derive(Clone, Debug, PartialEq)]
pub struct Artista {
    pub id: String,
    pub nombre: String,
    /// La foto ancha de la cabecera (viene como un banner, no cuadrada)
    pub banner: Option<String>,
    /// "137 K suscriptores · 1,11 M usuarios mensuales" (lo que venga)
    pub detalle: String,
    /// Su radio, si la página la trae (ver `innertube::radio_de_artista`)
    pub radio: Option<RadioDelArtista>,
    /// Las canciones más escuchadas
    pub canciones: Vec<Cancion>,
    /// Álbumes, singles, videos, playlists, artistas parecidos…
    pub estantes: Vec<Estante>,
}

/// La radio de un artista: el botón "Mix" de su página en YouTube Music. Es una lista
/// `RDEM…` con sus parámetros, que se le pide a /next como cualquier radio.
#[derive(Clone, Debug, PartialEq)]
pub struct RadioDelArtista {
    pub lista: String,
    pub params: String,
}

/// Pide la página de un artista. Usa internet: en segundo plano.
pub fn pedir(id: &str) -> anyhow::Result<Artista> {
    let respuesta = innertube::browse_web(json!({ "browseId": id }))
        .context("YouTube Music no respondió la página del artista")?;
    leer(id, &respuesta).context("YouTube Music no mandó la página del artista")
}

// ---- Leer la respuesta -----------------------------------------------------------

fn leer(id: &str, respuesta: &Value) -> Option<Artista> {
    // La cabecera: la de los artistas con foto grande, o la sencilla
    let cabecera = [
        "musicImmersiveHeaderRenderer",
        "musicVisualHeaderRenderer",
    ]
    .iter()
    .map(|nombre| &respuesta["header"][nombre])
    .find(|cabecera| !cabecera.is_null())?;

    let nombre = texto(&cabecera["title"])?;
    let banner = biblioteca::portada(&cabecera["thumbnail"]["musicThumbnailRenderer"]);
    let suscriptores =
        texto(&cabecera["subscriptionButton"]["subscribeButtonRenderer"]["subscriberCountText"])
            .map(|cuantos| format!("{cuantos} suscriptores"));
    let oyentes = texto(&cabecera["monthlyListenerCount"]);
    let radio = radio_de_la_cabecera(cabecera);
    let detalle = [
        suscriptores,
        oyentes,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    let secciones = respuesta["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();

    // "Canciones más escuchadas": la lista de filas
    let canciones = secciones
        .iter()
        .find_map(|seccion| seccion["musicShelfRenderer"]["contents"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|fila| {
            cancion_de_artista(&fila["musicResponsiveListItemRenderer"], &nombre, id)
        })
        .collect();

    // Los carruseles
    let estantes = secciones
        .iter()
        .filter_map(|seccion| {
            let carrusel = &seccion["musicCarouselShelfRenderer"];
            let titulo =
                texto(&carrusel["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"])?;
            let tarjetas: Vec<_> = carrusel["contents"]
                .as_array()?
                .iter()
                .filter_map(|elemento| biblioteca::tarjeta(&elemento["musicTwoRowItemRenderer"]))
                .collect();
            (!tarjetas.is_empty()).then_some(Estante {
                titulo,
                tarjetas,
                forma: Forma::Tarjetas,
            })
        })
        .collect();

    Some(Artista {
        id: id.to_owned(),
        nombre,
        banner,
        detalle,
        radio,
        canciones,
        estantes,
    })
}

/// El "Mix" de la cabecera: su lista y sus parámetros (si no trae parámetros, los que
/// usa la web)
fn radio_de_la_cabecera(cabecera: &Value) -> Option<RadioDelArtista> {
    let destino = &cabecera["startRadioButton"]["buttonRenderer"]["navigationEndpoint"]["watchPlaylistEndpoint"];
    let lista = destino["playlistId"].as_str()?;
    let params = destino["params"]
        .as_str()
        .unwrap_or("wAEB");
    Some(RadioDelArtista {
        lista: lista.to_owned(),
        params: params.to_owned(),
    })
}

/// Una de las canciones más escuchadas. Sus columnas son título | artista |
/// reproducciones | álbum (no como en una playlist, donde la tercera es el álbum).
fn cancion_de_artista(
    fila: &Value,
    nombre_del_artista: &str,
    id_del_artista: &str,
) -> Option<Cancion> {
    let columna = |numero: usize| {
        &fila["flexColumns"][numero]["musicResponsiveListItemFlexColumnRenderer"]["text"]
    };
    let video_id = fila["playlistItemData"]["videoId"]
        .as_str()
        .or_else(|| {
            columna(0)["runs"]
                .as_array()?
                .iter()
                .find_map(|parte| parte["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str())
        })?;

    // El álbum es la última columna, si no es la de las reproducciones
    let columnas = fila["flexColumns"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0);
    let album = (columnas >= 4)
        .then(|| texto(columna(columnas - 1)))
        .flatten();

    Some(Cancion {
        titulo: texto(columna(0))?,
        artista: texto(columna(1)).unwrap_or_else(|| nombre_del_artista.to_owned()),
        duracion: None,
        album,
        portada: biblioteca::portada(&fila["thumbnail"]["musicThumbnailRenderer"]),
        artista_id: id_de_artista(columna(1)).or_else(|| Some(id_del_artista.to_owned())),
        entrada: None,
        origen: Origen::YouTube(video_id.to_owned()),
    })
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::biblioteca::Destino;

    /// La página de un artista como la manda YouTube Music (recortada)
    fn pagina() -> Value {
        json!({
            "header": { "musicImmersiveHeaderRenderer": {
                "title": { "runs": [{ "text": "KISIDA KYODAN & THE AKEBOSI ROCKETS" }] },
                "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                    { "url": "https://chica=w540-h225" },
                    { "url": "https://grande=w1440-h600" }
                ] } } },
                "subscriptionButton": { "subscribeButtonRenderer": {
                    "subscriberCountText": { "runs": [{ "text": "137 K" }] }
                } },
                "monthlyListenerCount": { "runs": [{ "text": "1,11 M usuarios mensuales" }] }
            } },
            "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
                "sectionListRenderer": { "contents": [
                    { "musicShelfRenderer": {
                        "title": { "runs": [{ "text": "Canciones más escuchadas" }] },
                        "contents": [ { "musicResponsiveListItemRenderer": {
                            "playlistItemData": { "videoId": "sGvauo9HeBA" },
                            "flexColumns": [
                                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "No buts!" }] } } },
                                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{
                                    "text": "KISIDA KYODAN & THE AKEBOSI ROCKETS",
                                    "navigationEndpoint": { "browseEndpoint": { "browseId": "UCSDwXTEapUN0qI5mBx9XzTw" } }
                                }] } } },
                                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "527 K reproducciones" }] } } },
                                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Melt Downer" }] } } }
                            ]
                        } } ]
                    } },
                    { "musicCarouselShelfRenderer": {
                        "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Puede que también te guste" }] } } },
                        "contents": [ { "musicTwoRowItemRenderer": {
                            "title": { "runs": [{ "text": "SAYURI" }] },
                            "subtitle": { "runs": [{ "text": "1,3 M usuarios mensuales" }] },
                            "navigationEndpoint": { "browseEndpoint": {
                                "browseId": "UCj-s48Irk1pcgnqvYIh4Xuw",
                                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
                            } }
                        } } ]
                    } },
                    // Un carrusel sin nada que sepamos mostrar: se salta
                    { "musicCarouselShelfRenderer": {
                        "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Raro" }] } } },
                        "contents": [ { "algoQueNoConocemos": {} } ]
                    } }
                ] }
            } } } ] } }
        })
    }

    #[test]
    fn lee_la_cabecera() {
        let artista = leer("UCSDwXTEapUN0qI5mBx9XzTw", &pagina()).unwrap();
        assert_eq!(artista.nombre, "KISIDA KYODAN & THE AKEBOSI ROCKETS");
        assert_eq!(
            artista
                .banner
                .as_deref(),
            Some("https://grande=w1440-h600")
        );
        assert_eq!(
            artista.detalle,
            "137 K suscriptores · 1,11 M usuarios mensuales"
        );
    }

    #[test]
    fn las_canciones_toman_el_album_de_la_ultima_columna() {
        let artista = leer("UCSDwXTEapUN0qI5mBx9XzTw", &pagina()).unwrap();
        assert_eq!(
            artista
                .canciones
                .len(),
            1
        );
        let cancion = &artista.canciones[0];
        assert_eq!(cancion.titulo, "No buts!");
        // No "527 K reproducciones"
        assert_eq!(
            cancion
                .album
                .as_deref(),
            Some("Melt Downer")
        );
        assert_eq!(
            cancion
                .artista_id
                .as_deref(),
            Some("UCSDwXTEapUN0qI5mBx9XzTw")
        );
        assert_eq!(cancion.origen, Origen::YouTube("sGvauo9HeBA".into()));
    }

    #[test]
    fn los_artistas_parecidos_abren_su_pagina() {
        let artista = leer("UCSDwXTEapUN0qI5mBx9XzTw", &pagina()).unwrap();
        // El carrusel raro se saltó
        assert_eq!(
            artista
                .estantes
                .len(),
            1
        );
        let estante = &artista.estantes[0];
        assert_eq!(estante.titulo, "Puede que también te guste");
        assert_eq!(
            estante.tarjetas[0].destino,
            Destino::Artista("UCj-s48Irk1pcgnqvYIh4Xuw".into())
        );
    }

    #[test]
    fn sin_cabecera_no_hay_pagina() {
        assert!(leer("UCx", &json!({})).is_none());
    }

    #[test]
    fn lee_la_radio_de_la_cabecera() {
        let cabecera = json!({
            "startRadioButton": { "buttonRenderer": { "navigationEndpoint": {
                "watchPlaylistEndpoint": { "playlistId": "RDEMabc", "params": "wAEB" }
            } } }
        });
        assert_eq!(
            radio_de_la_cabecera(&cabecera),
            Some(RadioDelArtista {
                lista: "RDEMabc".into(),
                params: "wAEB".into(),
            })
        );
        assert_eq!(radio_de_la_cabecera(&json!({})), None);
    }

    /// Usa internet (sin sesión): `cargo test -- --ignored`.
    /// El artista del álbum BERSERKERS, con el ID de su canal oficial de YouTube.
    #[test]
    #[ignore]
    fn youtube_music_entrega_la_pagina_de_un_artista() {
        let artista = pedir("UCl7OsED7y9eavZJbTGnK0xg").expect("no llegó");
        assert_eq!(artista.nombre, "KISIDA KYODAN & THE AKEBOSI ROCKETS");
        assert!(
            !artista
                .canciones
                .is_empty(),
            "sin canciones"
        );
        assert!(
            artista
                .estantes
                .iter()
                .any(|estante| !estante
                    .tarjetas
                    .is_empty()),
            "sin carruseles"
        );
        let radio = artista
            .radio
            .expect("sin radio");
        assert!(
            radio
                .lista
                .starts_with("RDEM"),
            "radio rara: {radio:?}"
        );
        let canciones = innertube::radio_de_artista(&radio).expect("no llegó la radio");
        assert!(canciones.len() >= 10, "llegaron {}", canciones.len());
    }
}
