// La biblioteca de la cuenta y su página de inicio, como las muestra YouTube Music.
//
// Todo se pide con la sesión (ver sesion.rs, `browse_music`), igual que ytm-rs:
// - "Canciones que te gustan": la playlist LM (en `browse` va como "VLLM").
// - "Tus playlists" y "Tus álbumes": las páginas FEmusic_liked_playlists y
//   FEmusic_liked_albums, abiertas con el mismo token fijo que usa music.youtube.com
//   (y ytm-rs) para que vengan ordenadas por lo último que se usó.
// - El inicio: FEmusic_home con la cuenta, sus carruseles ("Escuchar de nuevo",
//   "Selección rápida", tus mixes…).
//
// Diferencia con ytm-rs: ellos siguen las páginas siguientes (continuaciones) hasta
// traer todo; aquí nos quedamos con la primera página de cada cosa, que ya es harto.
//
// Las cookies nunca salen de sesion.rs; aquí solo llegan las respuestas.

use anyhow::Context as _;
use serde_json::{Value, json};

use crate::cancion::{Cancion, Origen};
use crate::innertube::{leer_duracion, texto};
use crate::sesion::{self, Sesion};

/// Los tokens fijos con que music.youtube.com abre las playlists y álbumes guardados,
/// ordenados por actividad reciente (los mismos de ytm-rs)
const TUS_PLAYLISTS: &str =
    "4qmFsgIrEhdGRW11c2ljX2xpa2VkX3BsYXlsaXN0cxoQZ2dNR0tnUUlBQkFCb0FZQg%3D%3D";
const TUS_ALBUMES: &str = "4qmFsgIoEhRGRW11c2ljX2xpa2VkX2FsYnVtcxoQZ2dNR0tnUUlBQkFCb0FZQg%3D%3D";

/// La playlist de "Canciones que te gustan"
pub const GUSTADAS: &str = "LM";

// ---- Lo que sale de aquí -------------------------------------------------------

/// Qué pasa al hacer clic en una tarjeta
#[derive(Clone, Debug, PartialEq)]
pub enum Destino {
    /// Una canción suelta: suena (y sigue con su radio)
    Cancion(Cancion),
    /// Un álbum: su lista `OLAK5uy_…` (la que ya sabemos tocar sin sesión)
    Album(String),
    /// Una playlist (PL…, RD…, LM…): se pide con la sesión, porque puede ser privada
    Playlist(String),
}

/// Una tarjeta: álbum, playlist, mix o canción
#[derive(Clone, Debug, PartialEq)]
pub struct Tarjeta {
    pub titulo: String,
    /// "Álbum • Artista", "Playlist • 25 canciones"…
    pub subtitulo: String,
    /// La carátula cuadrada, si viene
    pub portada: Option<String>,
    pub destino: Destino,
}

impl Tarjeta {
    /// La clave de su portada (ver portadas.rs): el video o la lista
    pub fn clave(&self) -> String {
        match &self.destino {
            Destino::Cancion(cancion) => cancion
                .video_id()
                .unwrap_or_default()
                .to_owned(),
            Destino::Album(lista) | Destino::Playlist(lista) => lista.clone(),
        }
    }
}

/// Un carrusel del inicio
#[derive(Clone, Debug, PartialEq)]
pub struct Estante {
    pub titulo: String,
    pub tarjetas: Vec<Tarjeta>,
}

/// Todo lo de la cuenta
#[derive(Clone, Debug, Default)]
pub struct Biblioteca {
    pub gustadas: Vec<Cancion>,
    pub playlists: Vec<Tarjeta>,
    pub albumes: Vec<Tarjeta>,
    pub inicio: Vec<Estante>,
}

// ---- Pedirla -------------------------------------------------------------------

/// Pide todo a la vez (cuatro pedidos en paralelo). Si una parte falla, las demás
/// igual llegan: esa queda vacía y se anota en el registro.
pub fn cargar(sesion: &Sesion) -> Biblioteca {
    let (gustadas, playlists, albumes, inicio) = std::thread::scope(|hilos| {
        let gustadas = hilos.spawn(|| playlist(sesion, GUSTADAS).map(|(_, canciones)| canciones));
        let playlists = hilos.spawn(|| guardadas(sesion, TUS_PLAYLISTS));
        let albumes = hilos.spawn(|| guardadas(sesion, TUS_ALBUMES));
        let inicio = hilos.spawn(|| {
            sesion::browse_music(sesion, json!({ "browseId": "FEmusic_home" }))
                .map(|respuesta| leer_inicio(&respuesta))
        });
        (
            gustadas.join(),
            playlists.join(),
            albumes.join(),
            inicio.join(),
        )
    });

    Biblioteca {
        gustadas: o_vacio("canciones que te gustan", gustadas),
        playlists: o_vacio("tus playlists", playlists),
        albumes: o_vacio("tus álbumes", albumes),
        inicio: o_vacio("el inicio", inicio),
    }
}

/// Lo que llegó, o vacío (con un aviso en el registro) si falló
fn o_vacio<T: Default>(que: &str, resultado: std::thread::Result<anyhow::Result<T>>) -> T {
    match resultado {
        Ok(Ok(valor)) => valor,
        Ok(Err(error)) => {
            log::warn!("no se pudo traer {que}: {error:#}");
            T::default()
        }
        Err(_) => {
            log::warn!("se cayó el pedido de {que}");
            T::default()
        }
    }
}

/// Las playlists o álbumes guardados (la primera página)
fn guardadas(sesion: &Sesion, token: &str) -> anyhow::Result<Vec<Tarjeta>> {
    let respuesta = sesion::browse_music(sesion, json!({ "continuation": token }))?;
    Ok(leer_guardadas(&respuesta))
}

/// Una playlist con la sesión (puede ser privada, como LM): su título y sus canciones
/// (la primera página, unas 100)
pub fn playlist(sesion: &Sesion, id: &str) -> anyhow::Result<(String, Vec<Cancion>)> {
    let respuesta = sesion::browse_music(sesion, json!({ "browseId": format!("VL{id}") }))?;
    leer_playlist(&respuesta).context("YouTube no mandó las canciones de la playlist")
}

// ---- Leer las respuestas -------------------------------------------------------

/// Las secciones de una página de una columna (inicio, biblioteca)
fn secciones(respuesta: &Value) -> &[Value] {
    respuesta["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["sectionListRenderer"]["contents"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// Los carruseles del inicio. Los que traen filas de canciones ("Selección rápida")
/// quedan como tarjetas de canción. Los videos se saltan, como en ytm-rs.
fn leer_inicio(respuesta: &Value) -> Vec<Estante> {
    secciones(respuesta)
        .iter()
        .filter_map(|seccion| {
            let carrusel = &seccion["musicCarouselShelfRenderer"];
            let titulo =
                texto(&carrusel["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"])?;
            let tarjetas: Vec<Tarjeta> = carrusel["contents"]
                .as_array()?
                .iter()
                .filter_map(|elemento| {
                    tarjeta(&elemento["musicTwoRowItemRenderer"])
                        .or_else(|| tarjeta_de_fila(&elemento["musicResponsiveListItemRenderer"]))
                })
                .collect();
            (!tarjetas.is_empty()).then_some(Estante { titulo, tarjetas })
        })
        .collect()
}

/// Las tarjetas de una página de guardadas: viene como continuación de una grilla
fn leer_guardadas(respuesta: &Value) -> Vec<Tarjeta> {
    let desde_continuacion =
        respuesta["continuationContents"]["sectionListContinuation"]["contents"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
    desde_continuacion
        .iter()
        .chain(secciones(respuesta))
        .filter_map(|seccion| seccion["gridRenderer"]["items"].as_array())
        .flatten()
        .filter_map(|elemento| tarjeta(&elemento["musicTwoRowItemRenderer"]))
        .collect()
}

/// Una tarjeta cuadrada (`musicTwoRowItemRenderer`), como `two_row` de ytm-rs
fn tarjeta(r: &Value) -> Option<Tarjeta> {
    let titulo = texto(&r["title"])?;
    let subtitulo = texto(&r["subtitle"]).unwrap_or_default();
    let portada = portada(&r["thumbnailRenderer"]["musicThumbnailRenderer"]);
    let navegar = &r["navigationEndpoint"];

    let destino = if let Some(video_id) = navegar["watchEndpoint"]["videoId"].as_str() {
        // Una canción mostrada como tarjeta
        Destino::Cancion(Cancion {
            titulo: titulo.clone(),
            artista: subtitulo
                .split(" • ")
                .next()
                .unwrap_or_default()
                .to_owned(),
            duracion: None,
            album: None,
            portada: portada.clone(),
            origen: Origen::YouTube(video_id.to_owned()),
        })
    } else if let Some(lista) = navegar["watchPlaylistEndpoint"]["playlistId"].as_str() {
        Destino::Playlist(lista.to_owned())
    } else {
        let id = navegar["browseEndpoint"]["browseId"].as_str()?;
        let tipo = navegar["browseEndpoint"]["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"]
            .as_str()?;
        match tipo {
            // Un álbum se abre por su página (MPREb…); para tocarlo hace falta su lista
            // OLAK5uy_…, que viene en el botón de play de la portada o en el menú
            "MUSIC_PAGE_TYPE_ALBUM" => Destino::Album(lista_del_album(r)?),
            "MUSIC_PAGE_TYPE_PLAYLIST" => Destino::Playlist(
                id.strip_prefix("VL")
                    .unwrap_or(id)
                    .to_owned(),
            ),
            // Artistas, podcasts y lo demás: todavía no tenemos esas páginas
            _ => return None,
        }
    };

    Some(Tarjeta {
        titulo,
        subtitulo,
        portada,
        destino,
    })
}

/// La lista `OLAK5uy_…` de un álbum: en el play de la portada o en el menú
fn lista_del_album(r: &Value) -> Option<String> {
    let del_play = r["thumbnailOverlay"]["musicItemThumbnailOverlayRenderer"]["content"]["musicPlayButtonRenderer"]
        ["playNavigationEndpoint"]["watchPlaylistEndpoint"]["playlistId"]
        .as_str();
    let del_menu = || {
        r["menu"]["menuRenderer"]["items"]
            .as_array()?
            .iter()
            .filter_map(|item| item["menuNavigationItemRenderer"]["navigationEndpoint"]["watchPlaylistEndpoint"]["playlistId"].as_str())
            .find(|lista| lista.starts_with("OLAK"))
    };
    del_play
        .or_else(del_menu)
        .map(str::to_owned)
}

/// Una fila de canción del inicio ("Selección rápida"), como tarjeta
fn tarjeta_de_fila(r: &Value) -> Option<Tarjeta> {
    let cancion = cancion_de_fila(r)?;
    Some(Tarjeta {
        titulo: cancion
            .titulo
            .clone(),
        subtitulo: cancion
            .artista
            .clone(),
        portada: cancion
            .portada
            .clone(),
        destino: Destino::Cancion(cancion),
    })
}

/// Una canción en una fila (`musicResponsiveListItemRenderer`) de una playlist o del
/// inicio: título | artista | álbum, y la duración en la columna fija de la derecha
fn cancion_de_fila(r: &Value) -> Option<Cancion> {
    let columna = |numero: usize| {
        &r["flexColumns"][numero]["musicResponsiveListItemFlexColumnRenderer"]["text"]
    };
    let video_id = r["playlistItemData"]["videoId"]
        .as_str()
        .or_else(|| {
            columna(0)["runs"]
                .as_array()?
                .iter()
                .find_map(|parte| parte["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str())
        })?;
    let duracion =
        texto(&r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"])
            .and_then(|duracion| leer_duracion(&duracion));

    Some(Cancion {
        titulo: texto(columna(0))?,
        artista: texto(columna(1)).unwrap_or_default(),
        duracion,
        album: texto(columna(2)),
        portada: portada(&r["thumbnail"]["musicThumbnailRenderer"]),
        origen: Origen::YouTube(video_id.to_owned()),
    })
}

/// El título y las canciones de una página de playlist (dos columnas: la cabecera a
/// un lado y las canciones al otro), como `parse_playlist` de ytm-rs
fn leer_playlist(respuesta: &Value) -> Option<(String, Vec<Cancion>)> {
    let dos_columnas = &respuesta["contents"]["twoColumnBrowseResultsRenderer"];
    let estante = &dos_columnas["secondaryContents"]["sectionListRenderer"]["contents"][0];
    let estante = if estante["musicPlaylistShelfRenderer"].is_null() {
        &estante["musicShelfRenderer"]
    } else {
        &estante["musicPlaylistShelfRenderer"]
    };
    let canciones: Vec<Cancion> = estante["contents"]
        .as_array()?
        .iter()
        .filter_map(|fila| cancion_de_fila(&fila["musicResponsiveListItemRenderer"]))
        .collect();

    // El título está en la cabecera, que según la página viene con uno u otro nombre
    let cabecera =
        &dos_columnas["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"][0];
    let titulo = [
        "musicResponsiveHeaderRenderer",
        "musicEditablePlaylistDetailHeaderRenderer",
    ]
    .iter()
    .find_map(|nombre| {
        let cabecera = &cabecera[nombre];
        texto(&cabecera["title"])
            .or_else(|| texto(&cabecera["header"]["musicResponsiveHeaderRenderer"]["title"]))
    })
    .unwrap_or_else(|| "Playlist".into());

    Some((titulo, canciones))
}

/// La portada más grande de un `musicThumbnailRenderer`
fn portada(r: &Value) -> Option<String> {
    r["thumbnail"]["thumbnails"]
        .as_array()?
        .last()?["url"]
        .as_str()
        .map(str::to_owned)
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    fn miniatura(url: &str) -> Value {
        json!({ "thumbnail": { "thumbnails": [ { "url": "https://chica" }, { "url": url } ] } })
    }

    fn tarjeta_de_album() -> Value {
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": "BERSERKERS" }] },
            "subtitle": { "runs": [{ "text": "Álbum" }, { "text": " • " }, { "text": "KISIDA KYODAN" }] },
            "thumbnailRenderer": { "musicThumbnailRenderer": miniatura("https://album=w226-h226") },
            "navigationEndpoint": { "browseEndpoint": {
                "browseId": "MPREb_3MwTgRIqHra",
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } }
            } },
            "thumbnailOverlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": {
                "playNavigationEndpoint": { "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_ndQHwiHLu5jI33BpuUjKD9u7qupslLm6s" } }
            } } } }
        } })
    }

    fn tarjeta_de_playlist() -> Value {
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": "Para programar" }] },
            "subtitle": { "runs": [{ "text": "Playlist • 25 canciones" }] },
            "thumbnailRenderer": { "musicThumbnailRenderer": miniatura("https://playlist") },
            "navigationEndpoint": { "browseEndpoint": {
                "browseId": "VLPLabc",
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_PLAYLIST" } }
            } }
        } })
    }

    fn fila_de_cancion(video_id: &str, titulo: &str) -> Value {
        json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": video_id },
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": titulo }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "KISIDA KYODAN" }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "BERSERKERS" }] } } }
            ],
            "fixedColumns": [
                { "musicResponsiveListItemFixedColumnRenderer": { "text": { "runs": [{ "text": "3:26" }] } } }
            ],
            "thumbnail": { "musicThumbnailRenderer": miniatura("https://cancion") }
        } })
    }

    #[test]
    fn un_album_se_toca_por_su_lista() {
        let leida = tarjeta(&tarjeta_de_album()["musicTwoRowItemRenderer"]).unwrap();
        assert_eq!(leida.titulo, "BERSERKERS");
        assert_eq!(leida.subtitulo, "Álbum • KISIDA KYODAN");
        assert_eq!(
            leida
                .portada
                .as_deref(),
            Some("https://album=w226-h226")
        );
        assert_eq!(
            leida.destino,
            Destino::Album("OLAK5uy_ndQHwiHLu5jI33BpuUjKD9u7qupslLm6s".into())
        );
    }

    #[test]
    fn una_playlist_pierde_el_vl() {
        let leida = tarjeta(&tarjeta_de_playlist()["musicTwoRowItemRenderer"]).unwrap();
        assert_eq!(leida.destino, Destino::Playlist("PLabc".into()));
        assert_eq!(leida.clave(), "PLabc");
    }

    #[test]
    fn un_artista_todavia_no_se_muestra() {
        let artista = json!({
            "title": { "runs": [{ "text": "Alguien" }] },
            "navigationEndpoint": { "browseEndpoint": {
                "browseId": "UCx",
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
            } }
        });
        assert!(tarjeta(&artista).is_none());
    }

    #[test]
    fn una_cancion_como_tarjeta() {
        let cancion = json!({
            "title": { "runs": [{ "text": "Losers" }] },
            "subtitle": { "runs": [{ "text": "KISIDA KYODAN • 2 M de reproducciones" }] },
            "navigationEndpoint": { "watchEndpoint": { "videoId": "dW0oA3Yx7Qk" } }
        });
        let leida = tarjeta(&cancion).unwrap();
        let Destino::Cancion(cancion) = leida.destino else {
            panic!("no es canción");
        };
        assert_eq!(cancion.artista, "KISIDA KYODAN");
        assert_eq!(cancion.origen, Origen::YouTube("dW0oA3Yx7Qk".into()));
    }

    #[test]
    fn el_inicio_trae_sus_carruseles() {
        let respuesta = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
            "sectionListRenderer": { "contents": [
                { "musicCarouselShelfRenderer": {
                    "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Escuchar de nuevo" }] } } },
                    "contents": [ tarjeta_de_album(), tarjeta_de_playlist() ]
                } },
                { "musicCarouselShelfRenderer": {
                    "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Selección rápida" }] } } },
                    "contents": [ fila_de_cancion("N_o44QYm2wE", "Eight Beat Berserker") ]
                } },
                // Un carrusel vacío no se muestra
                { "musicCarouselShelfRenderer": {
                    "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Vacío" }] } } },
                    "contents": []
                } }
            ] }
        } } } ] } } });

        let estantes = leer_inicio(&respuesta);
        assert_eq!(estantes.len(), 2);
        assert_eq!(estantes[0].titulo, "Escuchar de nuevo");
        assert_eq!(
            estantes[0]
                .tarjetas
                .len(),
            2
        );
        assert_eq!(estantes[1].titulo, "Selección rápida");
        assert!(
            matches!(&estantes[1].tarjetas[0].destino, Destino::Cancion(cancion) if cancion.titulo == "Eight Beat Berserker")
        );
    }

    #[test]
    fn las_guardadas_vienen_en_una_grilla() {
        let respuesta = json!({ "continuationContents": { "sectionListContinuation": { "contents": [
            { "gridRenderer": { "items": [ tarjeta_de_playlist(), tarjeta_de_album() ] } }
        ] } } });
        let tarjetas = leer_guardadas(&respuesta);
        assert_eq!(tarjetas.len(), 2);
        assert_eq!(tarjetas[0].titulo, "Para programar");
    }

    #[test]
    fn una_playlist_trae_su_titulo_y_canciones() {
        let respuesta = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [ { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                { "musicResponsiveHeaderRenderer": { "title": { "runs": [{ "text": "Canciones que te gustan" }] } } }
            ] } } } } ],
            "secondaryContents": { "sectionListRenderer": { "contents": [
                { "musicPlaylistShelfRenderer": { "contents": [
                    fila_de_cancion("N_o44QYm2wE", "Eight Beat Berserker"),
                    fila_de_cancion("dW0oA3Yx7Qk", "Losers"),
                    // Una fila sin video (borrada): se salta
                    { "musicResponsiveListItemRenderer": { "flexColumns": [] } }
                ] } }
            ] } }
        } } });

        let (titulo, canciones) = leer_playlist(&respuesta).unwrap();
        assert_eq!(titulo, "Canciones que te gustan");
        assert_eq!(canciones.len(), 2);
        let primera = &canciones[0];
        assert_eq!(primera.titulo, "Eight Beat Berserker");
        assert_eq!(primera.artista, "KISIDA KYODAN");
        assert_eq!(
            primera
                .album
                .as_deref(),
            Some("BERSERKERS")
        );
        assert_eq!(primera.duracion, Some(std::time::Duration::from_secs(206)));
        assert_eq!(
            primera
                .portada
                .as_deref(),
            Some("https://cancion")
        );
    }

    /// Usa internet y la cuenta del llavero (no imprime nada de ella):
    /// `cargo test -- --ignored`. Sin sesión guardada, no hace nada.
    #[test]
    #[ignore]
    fn la_cuenta_trae_su_biblioteca() {
        let Some(sesion) = sesion::cargar() else {
            return;
        };
        let biblioteca = cargar(&sesion);
        assert!(
            !biblioteca
                .inicio
                .is_empty(),
            "el inicio llegó vacío"
        );
    }
}
