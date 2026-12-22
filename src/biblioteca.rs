// La biblioteca de la cuenta y su página de inicio, como las muestra YouTube Music.
//
// Todo se pide con la sesión (ver sesion.rs, `browse_music`):
// - "Canciones que te gustan": la playlist LM (en `browse` va como "VLLM").
// - "Tus playlists" y "Tus álbumes": las páginas FEmusic_liked_playlists y
//   FEmusic_liked_albums, abiertas con el mismo token fijo que usa music.youtube.com
//   para que vengan ordenadas por lo último que se usó.
// - El inicio: FEmusic_home con la cuenta, sus carruseles ("Escuchar de nuevo",
//   "Selección rápida", tus mixes…).
//
// Cada cosa llega por páginas: la primera trae una "ficha" (continuation token) para
// pedir la siguiente, y así. Se siguen hasta traer todo, con un tope
// de 100 páginas para no colgarse con listas de miles. La primera página se muestra
// altiro y el resto se agrega cuando llega (ver `completar` y `resto_de_playlist`).
//
// Las tarjetas de artistas abren su página (ver artista.rs).
//
// El historial (FEmusic_history) también es de la cuenta: lo que se escuchó en YouTube
// Music, en yourust (ver escuchas.rs) o en cualquier otro lado, agrupado por cuándo.
//
// Las cookies nunca salen de sesion.rs; aquí solo llegan las respuestas.

use anyhow::Context as _;
use serde_json::{Value, json};

use crate::cancion::{Cancion, Origen};
use crate::innertube::{self, id_de_artista, leer_duracion, texto};
use crate::sesion::{self, Sesion};

/// Los tokens fijos con que music.youtube.com abre las playlists y álbumes guardados,
/// ordenados por actividad reciente
const TUS_PLAYLISTS: &str =
    "4qmFsgIrEhdGRW11c2ljX2xpa2VkX3BsYXlsaXN0cxoQZ2dNR0tnUUlBQkFCb0FZQg%3D%3D";
const TUS_ALBUMES: &str = "4qmFsgIoEhRGRW11c2ljX2xpa2VkX2FsYnVtcxoQZ2dNR0tnUUlBQkFCb0FZQg%3D%3D";
/// Los podcasts guardados, con las listas de la cuenta primero ("Episodios nuevos",
/// "Episodios para más tarde"), como en YouTube Music
const TUS_PODCASTS: &str = "FEmusic_library_non_music_audio_list";

/// La playlist de "Canciones que te gustan"
pub const GUSTADAS: &str = "LM";

/// Lo más que se siguen las páginas de una lista: unas 10.000 canciones
/// o miles de playlists, más de lo que tiene casi cualquiera
const TOPE_PAGINAS: usize = 100;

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
    /// Un artista ("UC…"): se abre su página (ver artista.rs)
    Artista(String),
    /// Un podcast ("MPSP…"): se abre su página con los episodios (ver podcast.rs)
    Podcast(String),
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
            Destino::Album(lista)
            | Destino::Playlist(lista)
            | Destino::Artista(lista)
            | Destino::Podcast(lista) => lista.clone(),
        }
    }
}

/// Un carrusel del inicio
#[derive(Clone, Debug, PartialEq)]
pub struct Estante {
    pub titulo: String,
    pub tarjetas: Vec<Tarjeta>,
    pub forma: Forma,
}

/// Cómo viene un carrusel: tarjetas cuadradas (álbumes, playlists, mixes) o filas de
/// canciones ("Selección rápida"), que en el inicio se muestran en columnas de cuatro
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forma {
    Tarjetas,
    Filas,
}

/// Todo lo de la cuenta
#[derive(Clone, Debug, Default)]
pub struct Biblioteca {
    pub gustadas: Vec<Cancion>,
    pub playlists: Vec<Tarjeta>,
    pub albumes: Vec<Tarjeta>,
    /// Los podcasts guardados (y las listas de episodios de la cuenta)
    pub podcasts: Vec<Tarjeta>,
    pub inicio: Vec<Estante>,
    /// Las fichas de las páginas que faltan (ver `completar`)
    pub siguientes: Siguientes,
}

/// Dónde sigue cada parte de la biblioteca después de la primera página
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Siguientes {
    pub gustadas: Option<String>,
    pub playlists: Option<String>,
    pub albumes: Option<String>,
    pub podcasts: Option<String>,
}

impl Siguientes {
    pub fn falta_algo(&self) -> bool {
        self.gustadas
            .is_some()
            || self
                .playlists
                .is_some()
            || self
                .albumes
                .is_some()
            || self
                .podcasts
                .is_some()
    }
}

/// Lo que faltaba de la biblioteca (las páginas después de la primera)
#[derive(Default)]
pub struct Resto {
    pub gustadas: Vec<Cancion>,
    pub playlists: Vec<Tarjeta>,
    pub albumes: Vec<Tarjeta>,
    pub podcasts: Vec<Tarjeta>,
}

// ---- Pedirla -------------------------------------------------------------------

/// Pide todo a la vez (cinco pedidos en paralelo). Si una parte falla, las demás
/// igual llegan: esa queda vacía y se anota en el registro.
pub fn cargar(sesion: &Sesion) -> Biblioteca {
    let (gustadas, playlists, albumes, podcasts, inicio) = std::thread::scope(|hilos| {
        let gustadas = hilos.spawn(|| {
            playlist(Some(sesion), GUSTADAS).map(|pagina| (pagina.canciones, pagina.siguiente))
        });
        let playlists = hilos.spawn(|| guardadas(sesion, TUS_PLAYLISTS));
        let albumes = hilos.spawn(|| guardadas(sesion, TUS_ALBUMES));
        let podcasts = hilos.spawn(|| {
            sesion::browse_music(sesion, json!({ "browseId": TUS_PODCASTS }))
                .map(|respuesta| leer_guardadas(&respuesta))
        });
        let inicio = hilos.spawn(|| {
            sesion::browse_music(sesion, json!({ "browseId": "FEmusic_home" }))
                .map(|respuesta| leer_inicio(&respuesta))
        });
        (
            gustadas.join(),
            playlists.join(),
            albumes.join(),
            podcasts.join(),
            inicio.join(),
        )
    });

    let (gustadas, siguiente_gustadas) = o_vacio("canciones que te gustan", gustadas);
    let (playlists, siguiente_playlists) = o_vacio("tus playlists", playlists);
    let (albumes, siguiente_albumes) = o_vacio("tus álbumes", albumes);
    let (podcasts, siguiente_podcasts) = o_vacio("tus podcasts", podcasts);
    Biblioteca {
        gustadas,
        playlists,
        albumes,
        podcasts,
        inicio: o_vacio("el inicio", inicio),
        siguientes: Siguientes {
            gustadas: siguiente_gustadas,
            playlists: siguiente_playlists,
            albumes: siguiente_albumes,
            podcasts: siguiente_podcasts,
        },
    }
}

/// Las páginas que faltan de la biblioteca, las tres partes a la vez. Si una página
/// falla, se queda con lo que ya trajo.
pub fn completar(sesion: &Sesion, siguientes: &Siguientes) -> Resto {
    std::thread::scope(|hilos| {
        let gustadas = hilos.spawn(|| {
            siguientes
                .gustadas
                .as_deref()
                .map(|ficha| resto_de_playlist(Some(sesion), ficha))
                .unwrap_or_default()
        });
        let playlists = hilos.spawn(|| {
            siguientes
                .playlists
                .as_deref()
                .map(|ficha| resto_de_guardadas(sesion, ficha))
                .unwrap_or_default()
        });
        let albumes = hilos.spawn(|| {
            siguientes
                .albumes
                .as_deref()
                .map(|ficha| resto_de_guardadas(sesion, ficha))
                .unwrap_or_default()
        });
        let podcasts = hilos.spawn(|| {
            siguientes
                .podcasts
                .as_deref()
                .map(|ficha| resto_de_guardadas(sesion, ficha))
                .unwrap_or_default()
        });
        Resto {
            gustadas: gustadas
                .join()
                .unwrap_or_default(),
            playlists: playlists
                .join()
                .unwrap_or_default(),
            albumes: albumes
                .join()
                .unwrap_or_default(),
            podcasts: podcasts
                .join()
                .unwrap_or_default(),
        }
    })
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

/// Las playlists o álbumes guardados: la primera página y la ficha de la siguiente
fn guardadas(sesion: &Sesion, token: &str) -> anyhow::Result<(Vec<Tarjeta>, Option<String>)> {
    let respuesta = sesion::browse_music(sesion, json!({ "continuation": token }))?;
    Ok(leer_guardadas(&respuesta))
}

/// La primera página de una playlist
pub struct PaginaDePlaylist {
    pub titulo: String,
    /// La carátula de la cabecera, si viene
    pub portada: Option<String>,
    /// Si es tuya (se puede editar): YouTube manda otra cabecera para esas
    pub propia: bool,
    pub canciones: Vec<Cancion>,
    /// La ficha para pedir el resto (ver `resto_de_playlist`), si hay más
    pub siguiente: Option<String>,
}

/// Una playlist: su título y la primera página de canciones (unas 100). El resto se
/// pide con `resto_de_playlist`. Con la sesión puede ser privada (como LM) y se sabe si
/// es tuya; sin ella, se pide como visitante (las públicas, como las de Explorar).
pub fn playlist(sesion: Option<&Sesion>, id: &str) -> anyhow::Result<PaginaDePlaylist> {
    let respuesta = browse_con(sesion, json!({ "browseId": format!("VL{id}") }))?;
    leer_playlist(&respuesta).context("YouTube no mandó las canciones de la playlist")
}

/// Las canciones de una playlist después de la primera página, siguiendo las fichas.
/// Cada página dice cuál es la siguiente, así que van una tras otra.
pub fn resto_de_playlist(sesion: Option<&Sesion>, ficha: &str) -> Vec<Cancion> {
    seguir_paginas(
        sesion,
        ficha,
        "una página de la playlist",
        leer_mas_canciones,
    )
}

/// Las playlists o álbumes guardados después de la primera página
fn resto_de_guardadas(sesion: &Sesion, ficha: &str) -> Vec<Tarjeta> {
    seguir_paginas(
        Some(sesion),
        ficha,
        "una página de la biblioteca",
        leer_mas_tarjetas,
    )
}

/// Pide página tras página desde `ficha`, hasta que no haya más o se llegue al tope.
/// Una página que falla se queda con lo ya traído.
fn seguir_paginas<T>(
    sesion: Option<&Sesion>,
    ficha: &str,
    que: &str,
    leer: impl Fn(&Value) -> (Vec<T>, Option<String>),
) -> Vec<T> {
    let mut todo = Vec::new();
    let mut ficha = Some(ficha.to_owned());
    for _ in 0..TOPE_PAGINAS {
        let Some(esta) = ficha.take() else {
            break;
        };
        let respuesta = match browse_con(sesion, json!({ "continuation": esta })) {
            Ok(respuesta) => respuesta,
            Err(error) => {
                log::warn!("no se pudo traer {que}: {error:#}");
                break;
            }
        };
        let (mas, siguiente) = leer(&respuesta);
        if mas.is_empty() {
            break;
        }
        todo.extend(mas);
        ficha = siguiente;
    }
    todo
}

/// Un `browse` de YouTube Music: con la cuenta si hay sesión, si no como visitante
fn browse_con(sesion: Option<&Sesion>, cuerpo: Value) -> anyhow::Result<Value> {
    match sesion {
        Some(sesion) => sesion::browse_music(sesion, cuerpo),
        None => innertube::browse_web(cuerpo),
    }
}

// ---- El historial --------------------------------------------------------------

/// Un grupo del historial: "Hoy", "Ayer", "Esta semana"… con sus canciones
#[derive(Clone, Debug, PartialEq)]
pub struct GrupoHistorial {
    pub titulo: String,
    pub canciones: Vec<Cancion>,
}

/// Lo último que escuchó la cuenta, lo más nuevo primero. Usa internet: en segundo plano.
pub fn historial(sesion: &Sesion) -> anyhow::Result<Vec<GrupoHistorial>> {
    // El mismo `params` que manda music.youtube.com al abrir el historial
    let respuesta = sesion::browse_music(
        sesion,
        json!({ "browseId": "FEmusic_history", "params": "oggECgIIAQ%3D%3D" }),
    )?;
    Ok(leer_historial(&respuesta))
}

/// Los grupos del historial. Cada canción aparece una sola vez, en la última vez que
/// sonó (YouTube repite las que se escucharon varias veces); un grupo que queda vacío
/// no se muestra.
fn leer_historial(respuesta: &Value) -> Vec<GrupoHistorial> {
    let secciones = &respuesta["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]
        ["content"]["sectionListRenderer"]["contents"];
    let mut vistas = std::collections::HashSet::new();
    secciones
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|seccion| &seccion["musicShelfRenderer"])
        .filter_map(|estante| {
            let canciones: Vec<Cancion> = estante["contents"]
                .as_array()?
                .iter()
                .filter_map(|fila| cancion_de_fila(&fila["musicResponsiveListItemRenderer"]))
                .filter(|cancion| {
                    cancion
                        .video_id()
                        .is_some_and(|video_id| vistas.insert(video_id.to_owned()))
                })
                .collect();
            (!canciones.is_empty()).then(|| GrupoHistorial {
                titulo: texto(&estante["title"]).unwrap_or_else(|| "Antes".into()),
                canciones,
            })
        })
        .collect()
}

// ---- Cambiar la biblioteca -----------------------------------------------------

/// Le pone o le quita el me gusta a una canción (`like/like` o
/// `like/removelike`). Usa internet: en segundo plano.
pub fn me_gusta(sesion: &Sesion, video_id: &str, gusta: bool) -> anyhow::Result<()> {
    let ruta = if gusta {
        "like/like"
    } else {
        "like/removelike"
    };
    sesion::cambiar_music(sesion, ruta, json!({ "target": { "videoId": video_id } }))?;
    Ok(())
}

// ---- Tus playlists ---------------------------------------------------------------

/// Una de tus playlists, en el menú de "Agregar a playlist"
#[derive(Clone, Debug, PartialEq)]
pub struct OpcionPlaylist {
    pub id: String,
    pub titulo: String,
    /// Si la canción ya está ahí
    pub ya_esta: bool,
}

/// Tus playlists (las que puedes editar) y si la canción ya está en cada una.
/// Se le pregunta a youtube.com: la respuesta de YouTube Music trae las playlists,
/// pero no dice en cuáles está la canción.
pub fn playlists_para_agregar(
    sesion: &Sesion,
    video_id: &str,
) -> anyhow::Result<Vec<OpcionPlaylist>> {
    let respuesta = sesion::pedir_youtube(
        sesion,
        "playlist/get_add_to_playlist",
        json!({ "videoIds": [video_id], "excludeWatchLater": true }),
    )?;
    leer_opciones(&respuesta).context("YouTube no mandó tus playlists")
}

/// Crea una playlist privada (con la canción adentro, si se da una) y devuelve su ID
pub fn crear_playlist(
    sesion: &Sesion,
    titulo: &str,
    video_id: Option<&str>,
) -> anyhow::Result<String> {
    let mut cuerpo = json!({
        "title": titulo_permitido(titulo),
        "description": "",
        "privacyStatus": "PRIVATE",
    });
    if let Some(video_id) = video_id {
        cuerpo["videoIds"] = json!([video_id]);
    }
    let respuesta = sesion::cambiar_music(sesion, "playlist/create", cuerpo)?;
    respuesta["playlistId"]
        .as_str()
        .map(str::to_owned)
        .context("YouTube Music no devolvió la playlist nueva")
}

/// Le cambia el nombre a una playlist tuya
pub fn renombrar_playlist(sesion: &Sesion, id: &str, titulo: &str) -> anyhow::Result<()> {
    editar_playlist(
        sesion,
        id,
        json!({ "action": "ACTION_SET_PLAYLIST_NAME", "playlistName": titulo_permitido(titulo) }),
    )
}

/// Borra una playlist tuya. YouTube confirma cuál borró; si no dice que fue esa, falla.
pub fn borrar_playlist(sesion: &Sesion, id: &str) -> anyhow::Result<()> {
    let respuesta = sesion::cambiar_music(sesion, "playlist/delete", json!({ "playlistId": id }))?;
    anyhow::ensure!(
        playlist_borrada(&respuesta) == Some(id),
        "YouTube Music no confirmó que la borró"
    );
    Ok(())
}

/// Agrega una canción al final de una playlist tuya. `Ok(false)`: ya estaba ahí y no
/// se agregó otra vez (YouTube revisa los repetidos y ofrece agregarla igual).
pub fn agregar_a_playlist(sesion: &Sesion, id: &str, video_id: &str) -> anyhow::Result<bool> {
    let respuesta = sesion::pedir_music(
        sesion,
        "browse/edit_playlist",
        json!({
            "playlistId": id,
            "actions": [{
                "action": "ACTION_ADD_VIDEO",
                "addedVideoId": video_id,
                "dedupeOption": "DEDUPE_OPTION_CHECK",
            }],
        }),
    )?;
    if pregunta_por_repetidas(&respuesta) {
        return Ok(false);
    }
    anyhow::ensure!(
        sesion::cambio_aceptado(&respuesta),
        "YouTube Music no aceptó el cambio"
    );
    Ok(true)
}

/// Saca una canción de una playlist tuya. Con su `entrada` sale justo esa (si está
/// repetida, las otras se quedan); sin ella, sale donde esté.
pub fn sacar_de_playlist(
    sesion: &Sesion,
    id: &str,
    video_id: &str,
    entrada: Option<&str>,
) -> anyhow::Result<()> {
    let accion = match entrada {
        Some(entrada) => json!({
            "action": "ACTION_REMOVE_VIDEO",
            "removedVideoId": video_id,
            "setVideoId": entrada,
        }),
        None => json!({ "action": "ACTION_REMOVE_VIDEO_BY_VIDEO_ID", "removedVideoId": video_id }),
    };
    editar_playlist(sesion, id, accion)
}

/// Mueve una canción de una playlist tuya (por su `entrada`) justo antes de otra, o
/// al final si `antes_de` es `None`
pub fn mover_en_playlist(
    sesion: &Sesion,
    id: &str,
    entrada: &str,
    antes_de: Option<&str>,
) -> anyhow::Result<()> {
    editar_playlist(sesion, id, accion_mover(entrada, antes_de))
}

/// Un cambio a una playlist (`browse/edit_playlist`)
fn editar_playlist(sesion: &Sesion, id: &str, accion: Value) -> anyhow::Result<()> {
    sesion::cambiar_music(
        sesion,
        "browse/edit_playlist",
        json!({ "playlistId": id, "actions": [accion] }),
    )?;
    Ok(())
}

fn accion_mover(entrada: &str, antes_de: Option<&str>) -> Value {
    let mut accion = json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": entrada });
    if let Some(siguiente) = antes_de {
        accion["movedSetVideoIdSuccessor"] = siguiente.into();
    }
    accion
}

/// YouTube Music falla con los nombres que tienen `<` o `>`: se sacan
fn titulo_permitido(titulo: &str) -> String {
    titulo
        .chars()
        .filter(|letra| !matches!(letra, '<' | '>'))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Las opciones de "Guardar en playlist", estén donde estén en la respuesta.
/// `None` si no viene ninguna (eso no es una respuesta).
fn leer_opciones(respuesta: &Value) -> Option<Vec<OpcionPlaylist>> {
    fn juntar<'a>(valor: &'a Value, opciones: &mut Vec<&'a Value>) {
        match valor {
            Value::Object(mapa) => match mapa.get("playlistAddToOptionRenderer") {
                Some(opcion) => opciones.push(opcion),
                None => mapa
                    .values()
                    .for_each(|hijo| juntar(hijo, opciones)),
            },
            Value::Array(lista) => lista
                .iter()
                .for_each(|hijo| juntar(hijo, opciones)),
            _ => {}
        }
    }
    let mut encontradas = Vec::new();
    juntar(respuesta, &mut encontradas);
    if encontradas.is_empty() {
        return None;
    }
    Some(
        encontradas
            .into_iter()
            .filter_map(|opcion| {
                let id = opcion["playlistId"].as_str()?;
                Some(OpcionPlaylist {
                    id: id
                        .strip_prefix("VL")
                        .unwrap_or(id)
                        .to_owned(),
                    titulo: texto(&opcion["title"])?,
                    ya_esta: opcion["containsSelectedVideos"].as_str() == Some("ALL"),
                })
            })
            .collect(),
    )
}

/// El ID de la playlist que YouTube dice que borró
fn playlist_borrada(respuesta: &Value) -> Option<&str> {
    respuesta["command"]["commandExecutorCommand"]["commands"]
        .as_array()?
        .iter()
        .find_map(|comando| comando["handlePlaylistDeletionCommand"]["playlistId"].as_str())
}

/// Si YouTube rechazó agregar porque la canción ya estaba, ofreciendo agregarla igual
/// (eso viene como la misma acción con la revisión apagada, en cualquier idioma)
fn pregunta_por_repetidas(respuesta: &Value) -> bool {
    !sesion::cambio_aceptado(respuesta)
        && respuesta["actions"]
            .to_string()
            .contains("DEDUPE_OPTION_SKIP")
}

// ---- Leer las respuestas -------------------------------------------------------

/// Las secciones de una página de una columna (inicio, biblioteca)
pub(crate) fn secciones(respuesta: &Value) -> &[Value] {
    respuesta["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["sectionListRenderer"]["contents"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// Los carruseles del inicio. Los que traen filas de canciones ("Selección rápida")
/// quedan como tarjetas de canción. Los videos se saltan.
pub(crate) fn leer_inicio(respuesta: &Value) -> Vec<Estante> {
    secciones(respuesta)
        .iter()
        .filter_map(|seccion| {
            let carrusel = &seccion["musicCarouselShelfRenderer"];
            let titulo =
                texto(&carrusel["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"])?;
            let elementos = carrusel["contents"].as_array()?;
            let tarjetas: Vec<Tarjeta> = elementos
                .iter()
                .filter_map(|elemento| {
                    tarjeta(&elemento["musicTwoRowItemRenderer"])
                        .or_else(|| tarjeta_de_fila(&elemento["musicResponsiveListItemRenderer"]))
                })
                .collect();
            let de_filas = elementos
                .iter()
                .any(|elemento| !elemento["musicResponsiveListItemRenderer"].is_null());
            let forma = if de_filas {
                Forma::Filas
            } else {
                Forma::Tarjetas
            };
            (!tarjetas.is_empty()).then_some(Estante {
                titulo,
                tarjetas,
                forma,
            })
        })
        .collect()
}

/// Las tarjetas de la primera página de guardadas (viene como continuación de una
/// grilla) y la ficha de la siguiente
fn leer_guardadas(respuesta: &Value) -> (Vec<Tarjeta>, Option<String>) {
    let desde_continuacion =
        respuesta["continuationContents"]["sectionListContinuation"]["contents"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
    let grillas: Vec<&Value> = desde_continuacion
        .iter()
        .chain(secciones(respuesta))
        .map(|seccion| &seccion["gridRenderer"])
        .filter(|grilla| !grilla.is_null())
        .collect();
    let tarjetas = grillas
        .iter()
        .filter_map(|grilla| grilla["items"].as_array())
        .flatten()
        .filter_map(|elemento| tarjeta(&elemento["musicTwoRowItemRenderer"]))
        .collect();
    let siguiente = grillas
        .iter()
        .find_map(|grilla| ficha_de_grilla(grilla));
    (tarjetas, siguiente)
}

// ---- Las fichas de la página siguiente -----------------------------------------
//
// YouTube las manda de dos formas, según la página y la época (se leen las dos):
// - en `continuations[0].nextContinuationData.continuation` del estante o la grilla
// - como un último elemento "cargar más" (`continuationItemRenderer`) entre los demás

/// La ficha que viene en `continuations` de un estante o una grilla
fn ficha_de_continuaciones(contenedor: &Value) -> Option<String> {
    contenedor["continuations"][0]["nextContinuationData"]["continuation"]
        .as_str()
        .map(str::to_owned)
}

/// La ficha de un último elemento "cargar más"
fn ficha_de_elementos(elementos: &[Value]) -> Option<String> {
    elementos
        .iter()
        .find_map(|elemento| {
            elemento["continuationItemRenderer"]["continuationEndpoint"]["continuationCommand"]
                ["token"]
                .as_str()
                .map(str::to_owned)
        })
}

/// La ficha de una grilla, venga como venga
fn ficha_de_grilla(grilla: &Value) -> Option<String> {
    ficha_de_continuaciones(grilla).or_else(|| {
        ficha_de_elementos(
            grilla["items"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
        )
    })
}

/// Una página siguiente de canciones de playlist: las nuevas como elementos agregados
/// (`appendContinuationItemsAction`) o como continuación del estante
fn leer_mas_canciones(respuesta: &Value) -> (Vec<Cancion>, Option<String>) {
    let filas = |elementos: &[Value]| -> Vec<Cancion> {
        elementos
            .iter()
            .filter_map(|fila| cancion_de_fila(&fila["musicResponsiveListItemRenderer"]))
            .collect()
    };
    if let Some(agregados) =
        respuesta["onResponseReceivedActions"][0]["appendContinuationItemsAction"]
            ["continuationItems"]
            .as_array()
    {
        return (filas(agregados), ficha_de_elementos(agregados));
    }
    let continuacion = &respuesta["continuationContents"];
    let estante = if continuacion["musicPlaylistShelfContinuation"].is_null() {
        &continuacion["musicShelfContinuation"]
    } else {
        &continuacion["musicPlaylistShelfContinuation"]
    };
    let elementos = estante["contents"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let siguiente = ficha_de_elementos(elementos).or_else(|| ficha_de_continuaciones(estante));
    (filas(elementos), siguiente)
}

/// Una página siguiente de playlists o álbumes guardados
fn leer_mas_tarjetas(respuesta: &Value) -> (Vec<Tarjeta>, Option<String>) {
    let tarjetas = |elementos: &[Value]| -> Vec<Tarjeta> {
        elementos
            .iter()
            .filter_map(|elemento| tarjeta(&elemento["musicTwoRowItemRenderer"]))
            .collect()
    };
    if let Some(agregados) =
        respuesta["onResponseReceivedActions"][0]["appendContinuationItemsAction"]
            ["continuationItems"]
            .as_array()
    {
        return (tarjetas(agregados), ficha_de_elementos(agregados));
    }
    let grilla = &respuesta["continuationContents"]["gridContinuation"];
    let elementos = grilla["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    (tarjetas(elementos), ficha_de_grilla(grilla))
}

/// Una tarjeta cuadrada (`musicTwoRowItemRenderer`)
pub(crate) fn tarjeta(r: &Value) -> Option<Tarjeta> {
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
            artista_id: id_de_artista(&r["subtitle"]),
            entrada: None,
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
            "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => {
                Destino::Artista(id.to_owned())
            }
            "MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL_PAGE" => Destino::Podcast(id.to_owned()),
            // Lo demás: todavía no tenemos esas páginas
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

/// Una fila de canción del inicio ("Selección rápida"), como tarjeta. Su segunda
/// columna es "Artista • 2638 M reproducciones": eso queda de subtítulo, y de artista
/// solo el nombre (si no, el reproductor mostraba también las reproducciones).
fn tarjeta_de_fila(r: &Value) -> Option<Tarjeta> {
    let mut cancion = cancion_de_fila(r)?;
    let subtitulo = cancion
        .artista
        .clone();
    if let Some((artista, _)) = subtitulo.split_once(" • ") {
        cancion.artista = artista.to_owned();
    }
    Some(Tarjeta {
        titulo: cancion
            .titulo
            .clone(),
        subtitulo,
        portada: cancion
            .portada
            .clone(),
        destino: Destino::Cancion(cancion),
    })
}

/// Una canción en una fila (`musicResponsiveListItemRenderer`) de una playlist o del
/// inicio: título | artista | álbum, y la duración en la columna fija de la derecha
pub(crate) fn cancion_de_fila(r: &Value) -> Option<Cancion> {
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
        artista_id: id_de_artista(columna(1)),
        entrada: r["playlistItemData"]["playlistSetVideoId"]
            .as_str()
            .map(str::to_owned),
        origen: Origen::YouTube(video_id.to_owned()),
    })
}

/// El título y las canciones de una página de playlist (dos columnas: la cabecera a
/// un lado y las canciones al otro)
fn leer_playlist(respuesta: &Value) -> Option<PaginaDePlaylist> {
    let dos_columnas = &respuesta["contents"]["twoColumnBrowseResultsRenderer"];
    let estante = &dos_columnas["secondaryContents"]["sectionListRenderer"]["contents"][0];
    let estante = if estante["musicPlaylistShelfRenderer"].is_null() {
        &estante["musicShelfRenderer"]
    } else {
        &estante["musicPlaylistShelfRenderer"]
    };
    let elementos = estante["contents"].as_array()?;
    let canciones: Vec<Cancion> = elementos
        .iter()
        .filter_map(|fila| cancion_de_fila(&fila["musicResponsiveListItemRenderer"]))
        .collect();
    let siguiente = ficha_de_elementos(elementos).or_else(|| ficha_de_continuaciones(estante));

    // El título está en la cabecera, que según la página viene con uno u otro nombre
    let cabecera =
        &dos_columnas["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"][0];
    let propia = !cabecera["musicEditablePlaylistDetailHeaderRenderer"].is_null();
    let cabecera = [
        &cabecera["musicResponsiveHeaderRenderer"],
        &cabecera["musicEditablePlaylistDetailHeaderRenderer"]["header"]
            ["musicResponsiveHeaderRenderer"],
        &cabecera["musicEditablePlaylistDetailHeaderRenderer"],
    ]
    .into_iter()
    .find(|cabecera| !cabecera["title"].is_null());
    let titulo = cabecera
        .and_then(|cabecera| texto(&cabecera["title"]))
        .unwrap_or_else(|| "Playlist".into());
    let portada = cabecera.and_then(|cabecera| {
        portada(&cabecera["thumbnail"]["musicThumbnailRenderer"])
            .or_else(|| portada(&cabecera["thumbnail"]["croppedSquareThumbnailRenderer"]))
    });

    Some(PaginaDePlaylist {
        titulo,
        portada,
        propia,
        canciones,
        siguiente,
    })
}

/// La portada más grande de un `musicThumbnailRenderer`
pub(crate) fn portada(r: &Value) -> Option<String> {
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
    fn el_historial_viene_por_grupos_sin_repetir() {
        let estante = |titulo: &str, filas: Vec<Value>| {
            json!({ "musicShelfRenderer": {
                "title": { "runs": [{ "text": titulo }] },
                "contents": filas
            } })
        };
        let respuesta = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [
            { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                estante("Hoy", vec![fila_de_cancion("a", "Uno"), fila_de_cancion("b", "Dos")]),
                // "Uno" se escuchó también ayer: queda solo en "Hoy"
                estante("Ayer", vec![fila_de_cancion("a", "Uno"), fila_de_cancion("c", "Tres")]),
                // Un grupo que solo repite queda vacío y no se muestra
                estante("Esta semana", vec![fila_de_cancion("b", "Dos")]),
            ] } } } }
        ] } } });

        let grupos = leer_historial(&respuesta);
        let resumen: Vec<(&str, Vec<&str>)> = grupos
            .iter()
            .map(|grupo| {
                (
                    grupo
                        .titulo
                        .as_str(),
                    grupo
                        .canciones
                        .iter()
                        .map(|cancion| {
                            cancion
                                .titulo
                                .as_str()
                        })
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            resumen,
            vec![
                (
                    "Hoy",
                    vec![
                        "Uno", "Dos"
                    ]
                ),
                ("Ayer", vec!["Tres"]),
            ]
        );
    }

    #[test]
    fn un_historial_vacio_no_tiene_grupos() {
        assert!(leer_historial(&json!({})).is_empty());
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
    fn un_artista_abre_su_pagina() {
        let artista = json!({
            "title": { "runs": [{ "text": "Alguien" }] },
            "navigationEndpoint": { "browseEndpoint": {
                "browseId": "UCx",
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
            } }
        });
        let leida = tarjeta(&artista).unwrap();
        assert_eq!(leida.destino, Destino::Artista("UCx".into()));
        assert_eq!(leida.clave(), "UCx");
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
        assert_eq!(estantes[0].forma, Forma::Tarjetas);
        assert_eq!(estantes[1].titulo, "Selección rápida");
        assert_eq!(estantes[1].forma, Forma::Filas);
        assert!(
            matches!(&estantes[1].tarjetas[0].destino, Destino::Cancion(cancion) if cancion.titulo == "Eight Beat Berserker")
        );
    }

    #[test]
    fn una_fila_del_inicio_separa_el_artista_de_las_reproducciones() {
        let mut fila = fila_de_cancion("N_o44QYm2wE", "Eight Beat Berserker");
        fila["musicResponsiveListItemRenderer"]["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"]
            ["text"]["runs"] = json!([{ "text": "KISIDA KYODAN" }, { "text": " • " }, { "text": "1,2 M reproducciones" }]);
        let tarjeta =
            tarjeta_de_fila(&fila["musicResponsiveListItemRenderer"]).expect("no se leyó");
        assert_eq!(tarjeta.subtitulo, "KISIDA KYODAN • 1,2 M reproducciones");
        assert!(
            matches!(&tarjeta.destino, Destino::Cancion(cancion) if cancion.artista == "KISIDA KYODAN")
        );
    }

    #[test]
    fn las_guardadas_vienen_en_una_grilla() {
        let respuesta = json!({ "continuationContents": { "sectionListContinuation": { "contents": [
            { "gridRenderer": { "items": [ tarjeta_de_playlist(), tarjeta_de_album() ] } }
        ] } } });
        let (tarjetas, siguiente) = leer_guardadas(&respuesta);
        assert_eq!(tarjetas.len(), 2);
        assert_eq!(siguiente, None);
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

        let PaginaDePlaylist {
            titulo,
            portada,
            propia,
            canciones,
            siguiente,
        } = leer_playlist(&respuesta).unwrap();
        assert_eq!(titulo, "Canciones que te gustan");
        assert_eq!(portada, None);
        assert!(!propia);
        assert_eq!(siguiente, None);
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

    #[test]
    fn una_playlist_tuya_se_puede_editar_y_sus_canciones_saben_su_lugar() {
        let mut fila = fila_de_cancion("N_o44QYm2wE", "Eight Beat Berserker");
        fila["musicResponsiveListItemRenderer"]["playlistItemData"] =
            json!({ "videoId": "N_o44QYm2wE", "playlistSetVideoId": "lugar-1" });
        let respuesta = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [ { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                { "musicEditablePlaylistDetailHeaderRenderer": { "header": { "musicResponsiveHeaderRenderer": {
                    "title": { "runs": [{ "text": "Para programar" }] },
                    "thumbnail": { "musicThumbnailRenderer": miniatura("https://mia") }
                } } } }
            ] } } } } ],
            "secondaryContents": { "sectionListRenderer": { "contents": [
                { "musicPlaylistShelfRenderer": { "contents": [ fila ] } }
            ] } }
        } } });

        let pagina = leer_playlist(&respuesta).unwrap();
        assert_eq!(pagina.titulo, "Para programar");
        assert_eq!(
            pagina
                .portada
                .as_deref(),
            Some("https://mia")
        );
        assert!(pagina.propia);
        assert_eq!(
            pagina.canciones[0]
                .entrada
                .as_deref(),
            Some("lugar-1")
        );
    }

    #[test]
    fn las_playlists_para_agregar_dicen_si_ya_esta() {
        let opcion = |id: &str, titulo: &str, tiene: &str| {
            json!({ "playlistAddToOptionRenderer": {
                "playlistId": id,
                "title": { "simpleText": titulo },
                "containsSelectedVideos": tiene
            } })
        };
        let respuesta = json!({ "contents": [ { "addToPlaylistRenderer": { "playlists": [
            opcion("PLuno", "Para programar", "NONE"),
            opcion("VLPLdos", "Rock", "ALL"),
            // Sin título no sirve en el menú
            { "playlistAddToOptionRenderer": { "playlistId": "PLtres" } }
        ] } } ] });

        assert_eq!(
            leer_opciones(&respuesta).unwrap(),
            vec![
                OpcionPlaylist {
                    id: "PLuno".into(),
                    titulo: "Para programar".into(),
                    ya_esta: false,
                },
                OpcionPlaylist {
                    id: "PLdos".into(),
                    titulo: "Rock".into(),
                    ya_esta: true,
                },
            ]
        );
        // Sin ninguna opción no es una respuesta
        assert_eq!(leer_opciones(&json!({})), None);
    }

    #[test]
    fn borrar_se_confirma_con_el_id_de_la_playlist() {
        let respuesta = json!({ "command": { "commandExecutorCommand": { "commands": [
            { "otroComando": {} },
            { "handlePlaylistDeletionCommand": { "playlistId": "PLuno" } }
        ] } } });
        assert_eq!(playlist_borrada(&respuesta), Some("PLuno"));
        assert_eq!(playlist_borrada(&json!({})), None);
    }

    #[test]
    fn agregar_una_repetida_se_reconoce() {
        let repetida = json!({
            "status": "STATUS_FAILED",
            "actions": [{ "confirmDialogEndpoint": { "content": { "confirmButton": {
                "playlistEditEndpoint": { "actions": [{ "dedupeOption": "DEDUPE_OPTION_SKIP" }] }
            } } } }]
        });
        assert!(pregunta_por_repetidas(&repetida));
        assert!(!pregunta_por_repetidas(
            &json!({ "status": "STATUS_SUCCEEDED" })
        ));
        assert!(!pregunta_por_repetidas(
            &json!({ "status": "STATUS_FAILED" })
        ));
    }

    #[test]
    fn mover_antes_de_otra_o_al_final() {
        assert_eq!(
            accion_mover("a", Some("b")),
            json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": "a", "movedSetVideoIdSuccessor": "b" })
        );
        assert_eq!(
            accion_mover("a", None),
            json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": "a" })
        );
    }

    #[test]
    fn los_nombres_pierden_los_signos_que_youtube_no_acepta() {
        assert_eq!(titulo_permitido("  <Mi> playlist  "), "Mi playlist");
    }

    #[test]
    fn la_primera_pagina_de_una_playlist_trae_la_ficha_de_la_siguiente() {
        // Como último elemento "cargar más"
        let respuesta = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "secondaryContents": { "sectionListRenderer": { "contents": [
                { "musicPlaylistShelfRenderer": { "contents": [
                    fila_de_cancion("N_o44QYm2wE", "Eight Beat Berserker"),
                    { "continuationItemRenderer": { "continuationEndpoint": {
                        "continuationCommand": { "token": "PAGINA2" }
                    } } }
                ] } }
            ] } }
        } } });
        let pagina = leer_playlist(&respuesta).unwrap();
        assert_eq!(
            pagina
                .canciones
                .len(),
            1
        );
        assert_eq!(
            pagina
                .siguiente
                .as_deref(),
            Some("PAGINA2")
        );

        // O en las continuaciones del estante (la forma antigua)
        let respuesta = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "secondaryContents": { "sectionListRenderer": { "contents": [
                { "musicPlaylistShelfRenderer": {
                    "contents": [ fila_de_cancion("N_o44QYm2wE", "Eight Beat Berserker") ],
                    "continuations": [ { "nextContinuationData": { "continuation": "VIEJA2" } } ]
                } }
            ] } }
        } } });
        assert_eq!(
            leer_playlist(&respuesta)
                .unwrap()
                .siguiente
                .as_deref(),
            Some("VIEJA2")
        );
    }

    #[test]
    fn las_paginas_siguientes_de_una_playlist() {
        // Agregadas al final, con la ficha de la que sigue
        let respuesta = json!({ "onResponseReceivedActions": [ { "appendContinuationItemsAction": {
            "continuationItems": [
                fila_de_cancion("dW0oA3Yx7Qk", "Losers"),
                { "continuationItemRenderer": { "continuationEndpoint": {
                    "continuationCommand": { "token": "PAGINA3" }
                } } }
            ]
        } } ] });
        let (canciones, siguiente) = leer_mas_canciones(&respuesta);
        assert_eq!(canciones.len(), 1);
        assert_eq!(canciones[0].titulo, "Losers");
        assert_eq!(siguiente.as_deref(), Some("PAGINA3"));

        // Como continuación del estante, y la última (sin ficha)
        let respuesta = json!({ "continuationContents": { "musicPlaylistShelfContinuation": {
            "contents": [ fila_de_cancion("qZ45JnHxWKE", "Yoake no kyoukai") ]
        } } });
        let (canciones, siguiente) = leer_mas_canciones(&respuesta);
        assert_eq!(canciones.len(), 1);
        assert_eq!(siguiente, None);

        // Una respuesta de otra forma no trae nada (y ahí se para)
        let (canciones, siguiente) = leer_mas_canciones(&json!({}));
        assert!(canciones.is_empty());
        assert_eq!(siguiente, None);
    }

    #[test]
    fn las_paginas_siguientes_de_las_guardadas() {
        // La primera trae la ficha en la grilla
        let respuesta = json!({ "continuationContents": { "sectionListContinuation": { "contents": [
            { "gridRenderer": {
                "items": [ tarjeta_de_playlist() ],
                "continuations": [ { "nextContinuationData": { "continuation": "G2" } } ]
            } }
        ] } } });
        let (_, siguiente) = leer_guardadas(&respuesta);
        assert_eq!(siguiente.as_deref(), Some("G2"));

        // Las siguientes, como continuación de la grilla
        let respuesta = json!({ "continuationContents": { "gridContinuation": {
            "items": [ tarjeta_de_album() ],
            "continuations": [ { "nextContinuationData": { "continuation": "G3" } } ]
        } } });
        let (tarjetas, siguiente) = leer_mas_tarjetas(&respuesta);
        assert_eq!(tarjetas.len(), 1);
        assert_eq!(siguiente.as_deref(), Some("G3"));

        // O agregadas, con un "cargar más" al final
        let respuesta = json!({ "onResponseReceivedActions": [ { "appendContinuationItemsAction": {
            "continuationItems": [
                tarjeta_de_playlist(),
                { "continuationItemRenderer": { "continuationEndpoint": {
                    "continuationCommand": { "token": "G4" }
                } } }
            ]
        } } ] });
        let (tarjetas, siguiente) = leer_mas_tarjetas(&respuesta);
        assert_eq!(tarjetas.len(), 1);
        assert_eq!(siguiente.as_deref(), Some("G4"));
    }

    #[test]
    fn falta_algo_si_queda_alguna_ficha() {
        assert!(!Siguientes::default().falta_algo());
        let siguientes = Siguientes {
            albumes: Some("x".into()),
            ..Siguientes::default()
        };
        assert!(siguientes.falta_algo());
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
