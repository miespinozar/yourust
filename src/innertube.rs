// InnerTube: la API interna de YouTube, la que usan sus propias apps.
// Aquí se usa para cinco cosas: la URL del audio de un video, los datos de un video
// (título, artista), las canciones de un álbum o playlist, buscar, y la radio de
// una canción.
//
// Se le pregunta a /player haciéndose pasar por el cliente de
// visionOS (Apple Vision). Hoy ese cliente recibe URLs sin cifrar que no necesitan
// PO token, así que no hay que descifrar nada. Los datos del cliente son los de
// yt-dlp (yt_dlp/extractor/youtube/_base.py): si YouTube lo cambia, actualizar junto.
//
// Ojo: esto se rompe de vez en cuando, porque YouTube cambia sus clientes. Es parte
// del juego (ver la memoria del proyecto): cuando pase, mirar qué cambió yt-dlp.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, bail};
use serde_json::{Value, json};

use crate::artista::RadioDelArtista;
use crate::biblioteca::{Destino, Tarjeta};
use crate::cancion::{Cancion, Origen};
use crate::stream::{Fuente, Rango, Renovar};
use crate::{cache, red};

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
pub(crate) const AGENTE_WEB: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// Acepta el aviso de cookies de Google, que en Europa tapa la página
const CONSENTIMIENTO: &str = "SOCS=CAISAiAD";

/// El "visitante" se renueva una vez al día
const VISITANTE_DURA: Duration = Duration::from_secs(24 * 3600);

/// Calidades que se buscan, en orden: Opus en WebM (251, ~130-160 kbps) y, si la
/// canción no lo tiene, AAC en MP4 (140, ~128 kbps). Son las de sin Premium.
/// La 139 (HE-AAC) no sirve: necesita SBR, que el AAC de Symphonia no hace.
const ITAGS: &[u64] = &[
    ITAG_OPUS, 140,
];

/// Opus en WebM
const ITAG_OPUS: u64 = 251;

// ---- Lo que sale de aquí -------------------------------------------------------

/// El audio de un video, listo para el streaming
#[derive(Debug)]
pub struct Audio {
    pub url: String,
    pub tamano: u64,
    /// Lo que YouTube dice que dura (el MP4 a veces no lo trae)
    pub duracion: Option<Duration>,
    /// Qué tan fuerte suena, en dB sobre el objetivo de YouTube (−14 LUFS).
    /// Positivo: más fuerte que el promedio. Lo usa la normalización (audio.rs).
    pub sonoridad_db: Option<f32>,
    /// Opus en WebM (si no, AAC en MP4)
    pub opus: bool,
    /// Vino del reproductor web con la sesión (calidad Premium, ver premium.rs)
    pub premium: bool,
}

impl Audio {
    /// googlevideo quiere los rangos como `&range=` en la URL y el mismo
    /// navegador con el que se pidió /player. Si rechaza la URL a mitad de
    /// canción, se le pide una nueva a /player para el mismo video.
    /// Las de Premium (ver premium.rs) se piden con el navegador web y se renuevan por
    /// el mismo camino.
    pub fn fuente(self, video_id: &str) -> Fuente {
        let video_id = video_id.to_owned();
        let (agente, renovar): (&'static str, Renovar) = if self.premium {
            (
                AGENTE_WEB,
                Arc::new(move || crate::premium::audio(&video_id).map(|audio| audio.url)),
            )
        } else {
            (
                AGENTE_VISIONOS,
                Arc::new(move || audio_de(&video_id).map(|audio| audio.url)),
            )
        };
        Fuente {
            url: self.url,
            tamano: Some(self.tamano),
            rango: Rango::Parametro,
            agente,
            renovar: Some(renovar),
        }
    }
}

/// Pregunta a YouTube por el audio del video `video_id`
pub fn audio_de(video_id: &str) -> anyhow::Result<Audio> {
    let agente = red::cliente();
    let visitante = visitante(agente)?;
    let respuesta = reproductor(agente, video_id, &visitante)?;
    elegir_audio(&respuesta)
        .with_context(|| format!("{video_id}: YouTube no mandó audio que sepamos tocar"))
}

/// El título, el artista y la duración de un video suelto (salen del mismo /player)
pub fn cancion(video_id: &str) -> anyhow::Result<Cancion> {
    let agente = red::cliente();
    let visitante = visitante(agente)?;
    let respuesta = reproductor(agente, video_id, &visitante)?;
    Ok(cancion_de_detalles(video_id, &respuesta["videoDetails"]))
}

/// Un álbum o playlist: su nombre y sus canciones
pub struct Lista {
    /// Qué es, si YouTube lo dice: "Álbum", "EP", "Sencillo"…
    pub tipo: Option<String>,
    pub titulo: String,
    pub canciones: Vec<Cancion>,
}

/// Las canciones de un álbum o playlist (`OLAK5uy_…`, `PL…`).
///
/// Se le pregunta a /next como el cliente de Android VR (los lentes Pico): a diferencia
/// de los clientes web, que muestran el videoclip cuando una canción tiene uno, este
/// entrega las canciones del álbum. No necesita sesión ni PO token. Viene del parche
/// "Play albums songs" de Morphe; si cambia, actualizar junto.
pub fn lista(lista_id: &str) -> anyhow::Result<Lista> {
    let cuerpo = json!({
        "context": {
            "client": {
                "clientName": "ANDROID_VR",
                "clientVersion": VR_VERSION,
                "deviceMake": "Pico",
                "deviceModel": "A8110",
                "osName": "Android",
                "osVersion": "10",
                "androidSdkVersion": 29,
                "hl": "es",
                "gl": "CL",
            }
        },
        "playlistId": lista_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });

    let respuesta: Value = red::cliente()
        .post("https://youtubei.googleapis.com/youtubei/v1/next?prettyPrint=false")
        .header("User-Agent", AGENTE_VR)
        .header("X-YouTube-Client-Name", "28")
        .header("X-YouTube-Client-Version", VR_VERSION)
        .send_json(&cuerpo)
        .context("YouTube no respondió a /next")?
        .body_mut()
        .read_json()?;

    leer_lista(&respuesta).context("YouTube no mandó las canciones de la lista")
}

const VR_VERSION: &str = "1.73.21";
const AGENTE_VR: &str =
    "com.google.android.apps.youtube.vr.pico/1.73.21 (Linux; U; Android 10; A8110 Build/QKQ1) gzip";

/// Saca el nombre y las canciones de la respuesta de /next
fn leer_lista(respuesta: &Value) -> Option<Lista> {
    let lista = &respuesta["contents"]["singleColumnWatchNextResults"]["playlist"]["playlist"];
    let (tipo, titulo) = separar_tipo(
        lista["title"]
            .as_str()
            .unwrap_or("Lista"),
    );

    let canciones = lista["contents"]
        .as_array()?
        .iter()
        .filter_map(|elemento| {
            let video = &elemento["playlistPanelVideoRenderer"];
            Some(Cancion {
                titulo: texto(&video["title"])?,
                artista: texto(&video["shortBylineText"]).unwrap_or_default(),
                duracion: texto(&video["lengthText"]).and_then(|duracion| leer_duracion(&duracion)),
                album: None,
                portada: None,
                artista_id: id_de_artista(&video["shortBylineText"]),
                entrada: None,
                origen: Origen::YouTube(
                    video["videoId"]
                        .as_str()?
                        .to_owned(),
                ),
            })
        })
        .collect();

    Some(Lista {
        tipo,
        titulo,
        canciones,
    })
}

/// YouTube manda "Álbum: BERSERKERS". Se separa en el tipo ("Álbum") y el nombre,
/// pero solo si lo de antes de ": " es una sola palabra: así una playlist que se
/// llame "Lo mejor del rock: los 80" no pierde su nombre. (Una que se llame
/// "Rock: los 80" sí se separaría; es raro y solo cambia cómo se ve.)
fn separar_tipo(titulo: &str) -> (Option<String>, String) {
    match titulo.split_once(": ") {
        Some((tipo, nombre))
            if !tipo.is_empty()
                && !tipo.contains(char::is_whitespace)
                && !nombre
                    .trim()
                    .is_empty() =>
        {
            (
                Some(tipo.to_owned()),
                nombre
                    .trim()
                    .to_owned(),
            )
        }
        _ => (None, titulo.to_owned()),
    }
}

/// El título y el artista de `videoDetails` (en la respuesta de /player)
fn cancion_de_detalles(video_id: &str, detalles: &Value) -> Cancion {
    Cancion {
        titulo: detalles["title"]
            .as_str()
            .unwrap_or(video_id)
            .to_owned(),
        artista: detalles["author"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        duracion: detalles["lengthSeconds"]
            .as_str()
            .and_then(|segundos| {
                segundos
                    .parse()
                    .ok()
            })
            .map(Duration::from_secs),
        album: None,
        portada: None,
        // El canal que subió el video: YouTube Music lo abre como la página del artista
        artista_id: detalles["channelId"]
            .as_str()
            .map(str::to_owned),
        origen: Origen::YouTube(video_id.to_owned()),
        entrada: None,
    }
}

/// El canal del artista en unos `runs` de YouTube ("KISIDA… • álbum • 3:26"): el
/// primero que lleve a una página "UC…" (la de un artista o su canal)
pub(crate) fn id_de_artista(valor: &Value) -> Option<String> {
    valor["runs"]
        .as_array()?
        .iter()
        .filter_map(|parte| parte["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str())
        .find(|id| id.starts_with("UC"))
        .map(str::to_owned)
}

/// Los textos de YouTube vienen como `{"runs": [{"text": "…"}, …]}` o `{"simpleText": "…"}`
pub(crate) fn texto(valor: &Value) -> Option<String> {
    if let Some(simple) = valor["simpleText"].as_str() {
        return Some(simple.to_owned());
    }
    let unido: String = valor["runs"]
        .as_array()?
        .iter()
        .filter_map(|parte| parte["text"].as_str())
        .collect();
    (!unido.is_empty()).then_some(unido)
}

/// "3:26" → 3 min 26 s, "1:02:03" → 1 h 2 min 3 s
pub(crate) fn leer_duracion(texto: &str) -> Option<Duration> {
    let mut segundos = 0;
    for parte in texto.split(':') {
        segundos = segundos * 60
            + parte
                .trim()
                .parse::<u64>()
                .ok()?;
    }
    Some(Duration::from_secs(segundos))
}

// ---- Buscar --------------------------------------------------------------------

/// Un álbum (o EP, o sencillo) que salió en la búsqueda
#[derive(Clone, Debug, PartialEq)]
pub struct Album {
    pub titulo: String,
    /// "Álbum", "EP", "Sencillo"…
    pub tipo: String,
    pub artista: String,
    pub anio: Option<String>,
    /// La lista `OLAK5uy_…` con sus canciones (la que ya sabemos tocar con `lista`)
    pub lista: String,
    pub portada: Option<String>,
}

/// Lo que encontró una búsqueda
#[derive(Default)]
pub struct Resultados {
    pub canciones: Vec<Cancion>,
    pub albumes: Vec<Album>,
    /// Los artistas, como tarjetas que abren su página (ver artista.rs)
    pub artistas: Vec<Tarjeta>,
    /// Las playlists, como tarjetas: primero las de YouTube Music, después las de la
    /// comunidad (las que arma la gente)
    pub playlists: Vec<Tarjeta>,
    /// Los podcasts (programas), como tarjetas que abren su página (ver podcast.rs)
    pub podcasts: Vec<Tarjeta>,
    /// Los episodios de podcast sueltos
    pub episodios: Vec<Cancion>,
}

/// La versión del cliente web de YouTube Music. YouTube acepta versiones de hace meses,
/// así que basta con actualizarla de vez en cuando (la página la trae en
/// "INNERTUBE_CLIENT_VERSION").
const VERSION_WEB: &str = "1.20261006.10.00";

/// Los filtros de búsqueda de YouTube Music (los mismos de la web)
const SOLO_CANCIONES: &str = "EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
const SOLO_ALBUMES: &str = "EgWKAQIYAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
const SOLO_ARTISTAS: &str = "EgWKAQIgAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
/// Las playlists que arma YouTube Music ("Íconos: Rock en Español"…)
const SOLO_PLAYLISTS_DE_YOUTUBE: &str = "EgeKAQQoADgBahIQAxAEEAkQDhAKEAUQERAQEBU%3D";
/// Las playlists de la comunidad (las que arma la gente)
const SOLO_PLAYLISTS_DE_LA_COMUNIDAD: &str = "EgeKAQQoAEABahIQAxAEEAkQDhAKEAUQERAQEBU%3D";

/// Los podcasts (los programas)
const SOLO_PODCASTS: &str = "EgWKAQJQAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
/// Los episodios de podcast
const SOLO_EPISODIOS: &str = "EgWKAQJIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";

/// Cuántas playlists de cada tipo se muestran (llegan unas 20 de cada una)
const PLAYLISTS_POR_TIPO: usize = 10;
/// Cuántos podcasts y cuántos episodios se muestran
const PODCASTS: usize = 10;
const EPISODIOS: usize = 10;

/// Busca en YouTube Music: canciones, álbumes, artistas, playlists, podcasts y
/// episodios, todas las preguntas a la vez
pub fn buscar(texto: &str) -> anyhow::Result<Resultados> {
    let agente = red::cliente();
    let visitante = visitante(agente)?;

    let (canciones, albumes, artistas, de_youtube, de_la_comunidad, podcasts, episodios) =
        std::thread::scope(|hilos| {
            let pedir = |filtro| {
                let visitante = &visitante;
                hilos.spawn(move || pedir_busqueda(agente, visitante, texto, filtro))
            };
            let canciones = pedir(SOLO_CANCIONES);
            let albumes = pedir(SOLO_ALBUMES);
            let artistas = pedir(SOLO_ARTISTAS);
            let de_youtube = pedir(SOLO_PLAYLISTS_DE_YOUTUBE);
            let de_la_comunidad = pedir(SOLO_PLAYLISTS_DE_LA_COMUNIDAD);
            let podcasts = pedir(SOLO_PODCASTS);
            let episodios = pedir(SOLO_EPISODIOS);
            (
                canciones.join(),
                albumes.join(),
                artistas.join(),
                de_youtube.join(),
                de_la_comunidad.join(),
                podcasts.join(),
                episodios.join(),
            )
        });
    let canciones =
        canciones.map_err(|_| anyhow::anyhow!("se cayó la búsqueda de canciones"))??;
    let albumes = albumes.map_err(|_| anyhow::anyhow!("se cayó la búsqueda de álbumes"))??;
    // Si fallan los artistas, la búsqueda sirve igual: quedan vacíos
    let artistas = match artistas {
        Ok(Ok(respuesta)) => filas(&respuesta)
            .filter_map(leer_artista)
            .collect(),
        _ => {
            log::warn!("no se pudieron buscar artistas");
            Vec::new()
        }
    };
    // Las playlists tampoco son imprescindibles: las que fallen quedan vacías
    let mut playlists = opcionales(
        "playlists de YouTube Music",
        de_youtube,
        leer_playlist,
        PLAYLISTS_POR_TIPO,
    );
    playlists.extend(opcionales(
        "playlists de la comunidad",
        de_la_comunidad,
        leer_playlist,
        PLAYLISTS_POR_TIPO,
    ));

    Ok(Resultados {
        canciones: filas(&canciones)
            .filter_map(leer_cancion)
            .collect(),
        albumes: filas(&albumes)
            .filter_map(leer_album)
            .collect(),
        artistas,
        playlists,
        // Tampoco los podcasts: si fallan, la búsqueda sirve igual
        podcasts: opcionales("podcasts", podcasts, leer_podcast, PODCASTS),
        episodios: opcionales(
            "episodios",
            episodios,
            crate::podcast::episodio_de_busqueda,
            EPISODIOS,
        ),
    })
}

/// Lo que trajo una búsqueda que no es imprescindible: hasta `cuantos`, o nada (con un
/// aviso en el registro) si falló
fn opcionales<T>(
    que: &str,
    respuesta: std::thread::Result<anyhow::Result<Value>>,
    leer: impl Fn(&Value) -> Option<T>,
    cuantos: usize,
) -> Vec<T> {
    match respuesta {
        Ok(Ok(respuesta)) => filas(&respuesta)
            .filter_map(leer)
            .take(cuantos)
            .collect(),
        _ => {
            log::warn!("no se pudieron buscar {que}");
            Vec::new()
        }
    }
}

/// Una búsqueda con un filtro, como el cliente web de YouTube Music
fn pedir_busqueda(
    agente: &ureq::Agent,
    visitante: &str,
    texto: &str,
    filtro: &str,
) -> anyhow::Result<Value> {
    let cuerpo = json!({
        "query": texto,
        "params": filtro,
    });
    llamar_web(agente, visitante, "search", cuerpo)
        .context("YouTube Music no respondió a la búsqueda")
}

/// Una página de YouTube Music (`browse`) sin sesión, como su cliente web: la de un
/// artista, por ejemplo (ver artista.rs)
pub(crate) fn browse_web(cuerpo: Value) -> anyhow::Result<Value> {
    let agente = red::cliente();
    let visitante = visitante(agente)?;
    llamar_web(agente, &visitante, "browse", cuerpo)
}

/// Le pregunta algo a YouTube Music como su cliente web (`WEB_REMIX`): a `cuerpo`
/// se le agrega el "contexto" (quién pregunta) y se manda a `/youtubei/v1/{punto}`
fn llamar_web(
    agente: &ureq::Agent,
    visitante: &str,
    punto: &str,
    mut cuerpo: Value,
) -> anyhow::Result<Value> {
    cuerpo["context"] = json!({
        "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": VERSION_WEB,
            "platform": "DESKTOP",
            "visitorData": visitante,
            "hl": "es",
            "gl": "CL",
        }
    });
    let respuesta: Value = agente
        .post(&format!(
            "https://music.youtube.com/youtubei/v1/{punto}?prettyPrint=false"
        ))
        .header("User-Agent", AGENTE_WEB)
        .header("X-Goog-Visitor-Id", visitante)
        .header("Origin", "https://music.youtube.com")
        .send_json(&cuerpo)?
        .body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_json()?;
    Ok(respuesta)
}

/// Las filas de resultados (cada una un `musicResponsiveListItemRenderer`)
fn filas(respuesta: &Value) -> impl Iterator<Item = &Value> {
    respuesta["contents"]["tabbedSearchResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]
        ["contents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|seccion| seccion["musicShelfRenderer"]["contents"].as_array())
        .flatten()
        .map(|fila| &fila["musicResponsiveListItemRenderer"])
        .filter(|fila| !fila.is_null())
}

/// Las columnas de texto de una fila. La segunda viene como "artista • álbum • 3:26"
/// y se devuelve separada en sus partes.
pub(crate) fn columnas(fila: &Value) -> (Option<String>, Vec<String>) {
    let columna = |numero: usize| {
        &fila["flexColumns"][numero]["musicResponsiveListItemFlexColumnRenderer"]["text"]
    };
    let titulo = texto(columna(0));
    let partes = texto(columna(1))
        .map(|detalle| partes(&detalle))
        .unwrap_or_default();
    (titulo, partes)
}

/// Las partes de un detalle como "artista • álbum • 3:26", sin espacios ni partes vacías
pub(crate) fn partes(detalle: &str) -> Vec<String> {
    detalle
        .split(" • ")
        .map(|parte| {
            parte
                .trim()
                .to_owned()
        })
        .filter(|parte| !parte.is_empty())
        .collect()
}

/// La portada más grande que trae una fila
pub(crate) fn portada_de_fila(fila: &Value) -> Option<String> {
    fila["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
        .as_array()?
        .last()?["url"]
        .as_str()
        .map(str::to_owned)
}

/// Una canción de la búsqueda: "artista • álbum • 3:26" (a veces sin álbum)
fn leer_cancion(fila: &Value) -> Option<Cancion> {
    let video_id = fila["playlistItemData"]["videoId"].as_str()?;
    let (titulo, partes) = columnas(fila);
    let duracion = partes
        .last()
        .and_then(|ultima| leer_duracion(ultima));
    let album = (partes.len() >= 3).then(|| partes[1].clone());

    Some(Cancion {
        titulo: titulo?,
        artista: partes
            .first()
            .cloned()
            .unwrap_or_default(),
        duracion,
        album,
        portada: portada_de_fila(fila),
        artista_id: id_de_artista(
            &fila["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"]["text"],
        ),
        origen: Origen::YouTube(video_id.to_owned()),
        entrada: None,
    })
}

/// Un artista de la búsqueda: su nombre, "Artista • 1,11 M usuarios mensuales" y su página
pub(crate) fn leer_artista(fila: &Value) -> Option<Tarjeta> {
    let id = fila["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()?;
    let (nombre, partes) = columnas(fila);
    // "Artista" sobra: ya se sabe que es un artista
    let detalle = partes
        .into_iter()
        .filter(|parte| parte != "Artista")
        .collect::<Vec<_>>()
        .join(" • ");
    Some(Tarjeta {
        titulo: nombre?,
        subtitulo: detalle,
        portada: portada_de_fila(fila),
        destino: Destino::Artista(id.to_owned()),
    })
}

/// Una playlist de la búsqueda: "YouTube Music • 50 canciones" o, de la comunidad,
/// "quien la armó • 9,3 M de visualizaciones". Su página es "VL" + la lista; si no
/// viene, la lista sale del botón de play.
fn leer_playlist(fila: &Value) -> Option<Tarjeta> {
    let id = fila["navigationEndpoint"]["browseEndpoint"]["browseId"]
        .as_str()
        .and_then(|pagina| pagina.strip_prefix("VL"))
        .or_else(|| {
            fila["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]
                ["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchPlaylistEndpoint"]
                ["playlistId"]
                .as_str()
        })?;
    let (titulo, partes) = columnas(fila);
    Some(Tarjeta {
        titulo: titulo?,
        subtitulo: partes.join(" • "),
        portada: portada_de_fila(fila),
        destino: Destino::Playlist(id.to_owned()),
    })
}

/// Un podcast de la búsqueda: el programa y quién lo hace. Abre su página ("MPSP…").
fn leer_podcast(fila: &Value) -> Option<Tarjeta> {
    let id = fila["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()?;
    if !id.starts_with("MPSP") {
        return None;
    }
    let (titulo, partes) = columnas(fila);
    Some(Tarjeta {
        titulo: titulo?,
        subtitulo: partes.join(" • "),
        portada: portada_de_fila(fila),
        destino: Destino::Podcast(id.to_owned()),
    })
}

/// Un álbum de la búsqueda: "Álbum • artista • 2024"
fn leer_album(fila: &Value) -> Option<Album> {
    let lista =
        fila["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]["musicPlayButtonRenderer"]
            ["playNavigationEndpoint"]["watchPlaylistEndpoint"]["playlistId"]
            .as_str()?;
    let (titulo, partes) = columnas(fila);
    let mut partes = partes.into_iter();

    Some(Album {
        titulo: titulo?,
        tipo: partes
            .next()
            .unwrap_or_else(|| "Álbum".into()),
        artista: partes
            .next()
            .unwrap_or_default(),
        anio: partes.next(),
        lista: lista.to_owned(),
        portada: portada_de_fila(fila),
    })
}

// ---- Radio ---------------------------------------------------------------------

/// La radio de una canción: canciones parecidas, como el "Iniciar radio" de YouTube
/// Music. Se le pide a /next la lista `RDAMVM{video}` con los
/// mismos parámetros que usa la web. YouTube entrega unas 50; la primera es la misma
/// canción, que aquí se deja fuera (ya está sonando).
pub fn radio(video_id: &str) -> anyhow::Result<Vec<Cancion>> {
    let agente = red::cliente();
    let visitante = visitante(agente)?;
    let cuerpo = json!({
        "videoId": video_id,
        "playlistId": format!("RDAMVM{video_id}"),
        "params": "wAEB8gECeAE%3D",
        "enablePersistentPlaylistPanel": true,
        "isAudioOnly": true,
        "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
    });
    let respuesta = llamar_web(agente, visitante.as_str(), "next", cuerpo)
        .context("YouTube Music no respondió la radio")?;

    let canciones: Vec<Cancion> = leer_radio(&respuesta)
        .into_iter()
        .filter(|cancion| cancion.video_id() != Some(video_id))
        .collect();
    anyhow::ensure!(!canciones.is_empty(), "la radio llegó vacía");
    Ok(canciones)
}

/// La radio de un artista (el "Mix" de su página): sus canciones mezcladas con otras
/// parecidas. Llegan unas 50.
pub fn radio_de_artista(radio: &RadioDelArtista) -> anyhow::Result<Vec<Cancion>> {
    let agente = red::cliente();
    let visitante = visitante(agente)?;
    let cuerpo = json!({
        "playlistId": radio.lista,
        "params": radio.params,
        "enablePersistentPlaylistPanel": true,
        "isAudioOnly": true,
    });
    let respuesta = llamar_web(agente, visitante.as_str(), "next", cuerpo)
        .context("YouTube Music no respondió la radio del artista")?;
    let canciones = leer_radio(&respuesta);
    anyhow::ensure!(!canciones.is_empty(), "la radio del artista llegó vacía");
    Ok(canciones)
}

/// Las canciones de la radio. Se saltan los videoclips (y aquí también
/// los episodios de podcast) si hay canciones; si solo hay videos, se dejan todos.
fn leer_radio(respuesta: &Value) -> Vec<Cancion> {
    let panel = &respuesta["contents"]["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"]
        ["watchNextTabbedResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["musicQueueRenderer"]
        ["content"]["playlistPanelRenderer"];
    let elementos: Vec<(Cancion, bool)> = panel["contents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|elemento| {
            // A veces viene envuelto (cuando YouTube ofrece la versión video y la canción)
            let envuelto =
                &elemento["playlistPanelVideoWrapperRenderer"]["primaryRenderer"]["playlistPanelVideoRenderer"];
            let video = if envuelto.is_null() {
                &elemento["playlistPanelVideoRenderer"]
            } else {
                envuelto
            };
            Some((cancion_de_panel(video)?, no_es_cancion(video)))
        })
        .collect();

    let hay_canciones = elementos
        .iter()
        .any(|(_, no_es)| !no_es);
    elementos
        .into_iter()
        .filter(|(_, no_es)| !hay_canciones || !no_es)
        .map(|(cancion, _)| cancion)
        .collect()
}

/// Una entrada del panel de la radio: título, "artista • álbum • 2024" y duración
fn cancion_de_panel(video: &Value) -> Option<Cancion> {
    let video_id = video["videoId"].as_str()?;
    let partes = texto(&video["longBylineText"])
        .map(|detalle| partes(&detalle))
        .unwrap_or_default();
    // Solo la carátula cuadrada sirve de portada; la miniatura de un video no
    // (para esa, portadas.rs recorta la del video)
    let portada = video["thumbnail"]["thumbnails"]
        .as_array()
        .and_then(|miniaturas| miniaturas.last())
        .and_then(|miniatura| miniatura["url"].as_str())
        .filter(|url| url.contains("googleusercontent"))
        .map(str::to_owned);

    Some(Cancion {
        titulo: texto(&video["title"])?,
        artista: partes
            .first()
            .cloned()
            .unwrap_or_default(),
        duracion: texto(&video["lengthText"]).and_then(|duracion| leer_duracion(&duracion)),
        album: (partes.len() >= 3).then(|| partes[1].clone()),
        portada,
        artista_id: id_de_artista(&video["longBylineText"]),
        entrada: None,
        origen: Origen::YouTube(video_id.to_owned()),
    })
}

/// Si la entrada es un videoclip o un episodio de podcast, no una canción
fn no_es_cancion(video: &Value) -> bool {
    let tipo = video["navigationEndpoint"]["watchEndpoint"]["watchEndpointMusicSupportedConfigs"]
        ["watchEndpointMusicConfig"]["musicVideoType"]
        .as_str();
    matches!(
        tipo,
        Some(
            "MUSIC_VIDEO_TYPE_OMV"
                | "MUSIC_VIDEO_TYPE_UGC"
                | "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC"
                | "MUSIC_VIDEO_TYPE_PODCAST_EPISODE"
        )
    )
}

// ---- El "visitante" ------------------------------------------------------------

/// El último visitante que se consiguió y cuándo (segundos desde 1970)
static VISITANTE: Mutex<Option<(String, u64)>> = Mutex::new(None);

/// Dónde se guarda en la caché, para que sobreviva a cerrar la app
const ARCHIVO_VISITANTE: &str = "visitante.json";

/// Deja listo el visitante en segundo plano, al abrir la app, para que la primera
/// canción no tenga que esperar la página de music.youtube.com
pub fn precalentar() {
    if let Err(error) = visitante(red::cliente()) {
        log::warn!("no se pudo precalentar YouTube: {error:#}");
    }
}

/// YouTube identifica a quien no tiene sesión con un "visitorData", que viene
/// en la página de music.youtube.com (unos 690 KB). Se guarda un día: primero en
/// memoria y también en la caché del disco, así al reabrir la app ya está.
fn visitante(agente: &ureq::Agent) -> anyhow::Result<String> {
    let mut guardado = VISITANTE
        .lock()
        .unwrap_or_else(|envenenado| envenenado.into_inner());
    let ahora = cache::ahora();

    // 1. En memoria
    if let Some((visitante, cuando)) = guardado.as_ref()
        && sigue_vigente(*cuando, ahora)
    {
        return Ok(visitante.clone());
    }

    // 2. En el disco
    if let Some((visitante, cuando)) =
        cache::leer(ARCHIVO_VISITANTE).and_then(|texto| leer_visitante(&texto))
        && sigue_vigente(cuando, ahora)
    {
        log::info!("visitante de YouTube sacado de la caché");
        *guardado = Some((visitante.clone(), cuando));
        return Ok(visitante);
    }

    // 3. Bajar la página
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

    cache::guardar(ARCHIVO_VISITANTE, &escribir_visitante(&visitante, ahora));
    *guardado = Some((visitante.clone(), ahora));
    Ok(visitante)
}

/// Si algo guardado en `cuando` todavía sirve `ahora` (dura un día)
fn sigue_vigente(cuando: u64, ahora: u64) -> bool {
    ahora.saturating_sub(cuando) < VISITANTE_DURA.as_secs()
}

/// El archivo de la caché: {"visitante": "…", "guardado": 1765500000}
fn escribir_visitante(visitante: &str, cuando: u64) -> String {
    json!({ "visitante": visitante, "guardado": cuando }).to_string()
}

/// Lo contrario. Si el archivo no se entiende, es como si no estuviera.
fn leer_visitante(texto: &str) -> Option<(String, u64)> {
    let valor: Value = serde_json::from_str(texto).ok()?;
    let visitante = valor["visitante"].as_str()?;
    let cuando = valor["guardado"].as_u64()?;
    (!visitante.is_empty()).then(|| (visitante.to_owned(), cuando))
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
                sonoridad_db: sonoridad(respuesta, formato),
                opus: itag == ITAG_OPUS,
                premium: false,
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

/// Qué tan fuerte suena el formato, en dB sobre el objetivo de YouTube.
/// Viene en el formato; si no, se calcula con lo de toda la canción
/// (`playerConfig.audioConfig`).
pub(crate) fn sonoridad(respuesta: &Value, formato: &Value) -> Option<f32> {
    if let Some(db) = formato["loudnessDb"].as_f64() {
        return Some(db as f32);
    }
    let audio = &respuesta["playerConfig"]["audioConfig"];
    let cancion = audio["trackAbsoluteLoudnessLkfs"]
        .as_f64()
        .or_else(|| audio["perceptualLoudnessDb"].as_f64())?;
    let objetivo = audio["loudnessTargetLkfs"]
        .as_f64()
        .unwrap_or(-14.0);
    Some((cancion - objetivo) as f32)
}

/// El formato `itag` en el idioma original. Los videos doblados traen cada itag
/// una vez por idioma; el original es el que viene marcado por defecto.
pub(crate) fn formato_original(formatos: &[Value], itag: u64) -> Option<&Value> {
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
    fn prefiere_opus() {
        let respuesta = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 140, "url": "https://aac", "contentLength": "1" },
                    { "itag": 251, "url": "https://opus", "contentLength": "2" }
                ]
            }
        });
        let audio = elegir_audio(&respuesta).unwrap();
        assert_eq!(audio.url, "https://opus");
        assert!(audio.opus);
    }

    #[test]
    fn sin_opus_elige_la_140_en_el_idioma_original() {
        let respuesta = json!({
            "streamingData": {
                "adaptiveFormats": [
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
        assert!(!audio.opus);
        assert_eq!(audio.tamano, 3456);
        assert_eq!(audio.duracion, Some(Duration::from_secs(187)));
    }

    #[test]
    fn lee_las_canciones_de_un_album() {
        let respuesta = json!({
            "contents": { "singleColumnWatchNextResults": { "playlist": { "playlist": {
                "title": "Álbum: BERSERKERS",
                "contents": [
                    { "playlistPanelVideoRenderer": {
                        "videoId": "N_o44QYm2wE",
                        "title": { "runs": [{ "text": "Eight Beat Berserker" }] },
                        "shortBylineText": { "runs": [{ "text": "岸田教団&THE明星ロケッツ" }] },
                        "lengthText": { "runs": [{ "text": "3:26" }] }
                    } },
                    // Un elemento que no es canción se salta
                    { "automixPreviewVideoRenderer": {} }
                ]
            } } } }
        });

        let lista = leer_lista(&respuesta).unwrap();
        assert_eq!(
            lista
                .tipo
                .as_deref(),
            Some("Álbum")
        );
        assert_eq!(lista.titulo, "BERSERKERS");
        assert_eq!(
            lista
                .canciones
                .len(),
            1
        );

        let cancion = &lista.canciones[0];
        assert_eq!(cancion.titulo, "Eight Beat Berserker");
        assert_eq!(cancion.artista, "岸田教団&THE明星ロケッツ");
        assert_eq!(cancion.duracion, Some(Duration::from_secs(206)));
        assert_eq!(cancion.origen, Origen::YouTube("N_o44QYm2wE".into()));
    }

    #[test]
    fn el_tipo_se_separa_del_nombre() {
        assert_eq!(
            separar_tipo("Álbum: BERSERKERS"),
            (Some("Álbum".into()), "BERSERKERS".into())
        );
        assert_eq!(
            separar_tipo("EP: Algo: con dos puntos"),
            (Some("EP".into()), "Algo: con dos puntos".into())
        );
        // Lo de antes tiene espacios: es parte del nombre
        assert_eq!(
            separar_tipo("Lo mejor del rock: los 80"),
            (None, "Lo mejor del rock: los 80".into())
        );
        assert_eq!(separar_tipo("Sin tipo"), (None, "Sin tipo".into()));
        assert_eq!(separar_tipo("Álbum: "), (None, "Álbum: ".into()));
    }

    #[test]
    fn el_visitante_se_guarda_y_se_lee_igual() {
        let texto = escribir_visitante("Cgt4eXo%3D", 1_765_500_000);
        assert_eq!(
            leer_visitante(&texto),
            Some(("Cgt4eXo%3D".into(), 1_765_500_000))
        );
    }

    #[test]
    fn un_archivo_raro_cuenta_como_que_no_estaba() {
        assert_eq!(leer_visitante(""), None);
        assert_eq!(leer_visitante("{basura"), None);
        assert_eq!(leer_visitante(r#"{"visitante": "", "guardado": 1}"#), None);
        assert_eq!(leer_visitante(r#"{"visitante": "x"}"#), None);
    }

    #[test]
    fn el_visitante_dura_un_dia() {
        let dia = 24 * 3600;
        assert!(sigue_vigente(1000, 1000));
        assert!(sigue_vigente(1000, 1000 + dia - 1));
        assert!(!sigue_vigente(1000, 1000 + dia));
        // Si el reloj anduvo para atrás, no se rompe
        assert!(sigue_vigente(5000, 1000));
    }

    /// Una fila de la búsqueda como las manda YouTube Music (recortada)
    fn fila_de_busqueda(titulo: &str, detalle: &[&str], extra: Value) -> Value {
        let mut fila = json!({
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": titulo }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs":
                    detalle.iter().map(|parte| json!({ "text": parte })).collect::<Vec<_>>()
                } } }
            ],
            "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "https://chica=w60-h60" },
                { "url": "https://grande=w120-h120" }
            ] } } }
        });
        if let (Some(fila), Some(extra)) = (fila.as_object_mut(), extra.as_object()) {
            fila.extend(extra.clone());
        }
        fila
    }

    fn respuesta_con(filas: Vec<Value>) -> Value {
        let contenidos: Vec<Value> = filas
            .into_iter()
            .map(|fila| json!({ "musicResponsiveListItemRenderer": fila }))
            .collect();
        json!({ "contents": { "tabbedSearchResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
            "sectionListRenderer": { "contents": [ { "musicShelfRenderer": { "contents": contenidos } } ] }
        } } } ] } } })
    }

    #[test]
    fn lee_las_canciones_de_la_busqueda() {
        let respuesta = respuesta_con(vec![
            fila_de_busqueda(
                "Eight Beat Berserker",
                &[
                    "KISIDA KYODAN & THE AKEBOSI ROCKETS",
                    " • ",
                    "BERSERKERS",
                    " • ",
                    "3:26",
                ],
                json!({ "playlistItemData": { "videoId": "iW3JpwuHEkg" } }),
            ),
            // Sin álbum: "artista • duración"
            fila_de_busqueda(
                "Suelta",
                &[
                    "Alguien", " • ", "2:53",
                ],
                json!({ "playlistItemData": { "videoId": "I6xPDRJ30Rk" } }),
            ),
            // Sin video: no es una canción, se salta
            fila_de_busqueda("Rara", &["x"], json!({})),
        ]);

        let canciones: Vec<Cancion> = filas(&respuesta)
            .filter_map(leer_cancion)
            .collect();
        assert_eq!(canciones.len(), 2);

        let primera = &canciones[0];
        assert_eq!(primera.titulo, "Eight Beat Berserker");
        assert_eq!(primera.artista, "KISIDA KYODAN & THE AKEBOSI ROCKETS");
        assert_eq!(
            primera
                .album
                .as_deref(),
            Some("BERSERKERS")
        );
        assert_eq!(primera.duracion, Some(Duration::from_secs(206)));
        assert_eq!(
            primera
                .portada
                .as_deref(),
            Some("https://grande=w120-h120")
        );
        assert_eq!(primera.origen, Origen::YouTube("iW3JpwuHEkg".into()));

        assert_eq!(canciones[1].album, None);
        assert_eq!(canciones[1].duracion, Some(Duration::from_secs(173)));
    }

    #[test]
    fn lee_los_albumes_de_la_busqueda() {
        let tocar = json!({ "overlay": { "musicItemThumbnailOverlayRenderer": { "content": {
            "musicPlayButtonRenderer": { "playNavigationEndpoint": { "watchPlaylistEndpoint": {
                "playlistId": "OLAK5uy_ndQHwiHLu5jI33BpuUjKD9u7qupslLm6s"
            } } }
        } } } });
        let respuesta = respuesta_con(vec![
            fila_de_busqueda(
                "BERSERKERS",
                &[
                    "Álbum",
                    " • ",
                    "KISIDA KYODAN & THE AKEBOSI ROCKETS",
                    " • ",
                    "2024",
                ],
                tocar,
            ),
        ]);

        let albumes: Vec<Album> = filas(&respuesta)
            .filter_map(leer_album)
            .collect();
        assert_eq!(
            albumes,
            vec![
                Album {
                    titulo: "BERSERKERS".into(),
                    tipo: "Álbum".into(),
                    artista: "KISIDA KYODAN & THE AKEBOSI ROCKETS".into(),
                    anio: Some("2024".into()),
                    lista: "OLAK5uy_ndQHwiHLu5jI33BpuUjKD9u7qupslLm6s".into(),
                    portada: Some("https://grande=w120-h120".into()),
                }
            ]
        );
    }

    /// Una entrada de la radio como la manda YouTube Music (recortada)
    fn entrada_de_radio(
        video_id: &str,
        titulo: &str,
        detalle: &str,
        tipo: &str,
        portada: &str,
    ) -> Value {
        json!({ "playlistPanelVideoRenderer": {
            "videoId": video_id,
            "title": { "runs": [{ "text": titulo }] },
            "longBylineText": { "runs": [{ "text": detalle }] },
            "lengthText": { "runs": [{ "text": "3:21" }] },
            "thumbnail": { "thumbnails": [{ "url": portada }] },
            "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": {
                "watchEndpointMusicConfig": { "musicVideoType": tipo }
            } } }
        } })
    }

    fn respuesta_de_radio(entradas: Vec<Value>) -> Value {
        json!({ "contents": { "singleColumnMusicWatchNextResultsRenderer": { "tabbedRenderer": {
            "watchNextTabbedResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
                "musicQueueRenderer": { "content": { "playlistPanelRenderer": { "contents": entradas } } }
            } } } ] }
        } } } })
    }

    #[test]
    fn la_radio_trae_canciones_y_salta_los_videos() {
        let respuesta = respuesta_de_radio(vec![
            entrada_de_radio(
                "JadUPM5MCWo",
                "Hikigane",
                "Goodbye Setsuna • Hikigane • 2024",
                "MUSIC_VIDEO_TYPE_ATV",
                "https://yt3.googleusercontent.com/abc=w60-h60",
            ),
            // Un videoclip: se salta porque hay canciones
            entrada_de_radio(
                "6Abf0yik38c",
                "岸田教団&THE",
                "KISIDA KYODAN & THE AKEBOSI ROCKETS • 731 K visualizaciones • 11 K Me gusta",
                "MUSIC_VIDEO_TYPE_OMV",
                "https://i.ytimg.com/vi/6Abf0yik38c/hq720.jpg",
            ),
            // Envuelta (YouTube ofrece video y canción): se lee la canción de adentro
            json!({ "playlistPanelVideoWrapperRenderer": { "primaryRenderer":
                entrada_de_radio("s8K_qHBWh3s", "Brave Freak Out", "LiSA • LiTTLE DEViL PARADE • 2017",
                    "MUSIC_VIDEO_TYPE_ATV", "https://yt3.googleusercontent.com/def=w60-h60")
            } }),
        ]);

        let canciones = leer_radio(&respuesta);
        assert_eq!(canciones.len(), 2);

        let primera = &canciones[0];
        assert_eq!(primera.titulo, "Hikigane");
        assert_eq!(primera.artista, "Goodbye Setsuna");
        assert_eq!(
            primera
                .album
                .as_deref(),
            Some("Hikigane")
        );
        assert_eq!(primera.duracion, Some(Duration::from_secs(201)));
        assert_eq!(
            primera
                .portada
                .as_deref(),
            Some("https://yt3.googleusercontent.com/abc=w60-h60")
        );
        assert_eq!(canciones[1].titulo, "Brave Freak Out");
    }

    #[test]
    fn una_radio_de_puros_videos_los_deja_todos() {
        let respuesta = respuesta_de_radio(vec![
            entrada_de_radio(
                "6Abf0yik38c",
                "Un video",
                "Alguien • 731 K visualizaciones",
                "MUSIC_VIDEO_TYPE_OMV",
                "https://i.ytimg.com/vi/6Abf0yik38c/hq720.jpg",
            ),
        ]);
        let canciones = leer_radio(&respuesta);
        assert_eq!(canciones.len(), 1);
        // La miniatura de un video no sirve de portada cuadrada
        assert_eq!(canciones[0].portada, None);
    }

    #[test]
    fn lee_los_artistas_de_la_busqueda() {
        let artista = json!({
            "navigationEndpoint": { "browseEndpoint": { "browseId": "UCSDwXTEapUN0qI5mBx9XzTw" } },
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "KISIDA KYODAN & THE AKEBOSI ROCKETS" }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                    { "text": "Artista" }, { "text": " • " }, { "text": "1,11 M usuarios mensuales" }
                ] } } }
            ]
        });
        let leido = leer_artista(&artista).unwrap();
        assert_eq!(leido.titulo, "KISIDA KYODAN & THE AKEBOSI ROCKETS");
        assert_eq!(leido.subtitulo, "1,11 M usuarios mensuales");
        assert_eq!(
            leido.destino,
            Destino::Artista("UCSDwXTEapUN0qI5mBx9XzTw".into())
        );
    }

    #[test]
    fn lee_las_playlists_de_la_busqueda() {
        let de_youtube = fila_de_busqueda(
            "Íconos: Rock en Español",
            &[
                "YouTube Music",
                " • ",
                "50 canciones",
            ],
            json!({ "navigationEndpoint": { "browseEndpoint": {
                "browseId": "VLRDCLAK5uy_lSogQlOWorqTv0Laig4R-tTCu1AY27Iv8"
            } } }),
        );
        let leida = leer_playlist(&de_youtube).unwrap();
        assert_eq!(leida.titulo, "Íconos: Rock en Español");
        assert_eq!(leida.subtitulo, "YouTube Music • 50 canciones");
        assert_eq!(
            leida
                .portada
                .as_deref(),
            Some("https://grande=w120-h120")
        );
        assert_eq!(
            leida.destino,
            Destino::Playlist("RDCLAK5uy_lSogQlOWorqTv0Laig4R-tTCu1AY27Iv8".into())
        );

        // Sin página: la lista sale del botón de play
        let de_la_comunidad = fila_de_busqueda(
            "Rock en Español",
            &[
                "Alguien",
                " • ",
                "9,3 M de visualizaciones",
            ],
            json!({ "overlay": { "musicItemThumbnailOverlayRenderer": { "content": {
                "musicPlayButtonRenderer": { "playNavigationEndpoint": {
                    "watchPlaylistEndpoint": { "playlistId": "PLIYb7zHjOlLe9ItO6qstCvmUm9MGjGmw6" }
                } }
            } } } }),
        );
        assert_eq!(
            leer_playlist(&de_la_comunidad)
                .unwrap()
                .destino,
            Destino::Playlist("PLIYb7zHjOlLe9ItO6qstCvmUm9MGjGmw6".into())
        );

        // Sin lista no hay playlist
        assert!(leer_playlist(&fila_de_busqueda("Nada", &[], json!({}))).is_none());
    }

    #[test]
    fn lee_los_podcasts_de_la_busqueda() {
        let podcast = fila_de_busqueda(
            "La Cotorrisa - Episodios",
            &["Slobotzky"],
            json!({ "navigationEndpoint": { "browseEndpoint": {
                "browseId": "MPSPPLIlZe8cHMkHClGxhYOFqA1E38BJe7VHXq"
            } } }),
        );
        let leido = leer_podcast(&podcast).unwrap();
        assert_eq!(leido.titulo, "La Cotorrisa - Episodios");
        assert_eq!(leido.subtitulo, "Slobotzky");
        assert_eq!(
            leido.destino,
            Destino::Podcast("MPSPPLIlZe8cHMkHClGxhYOFqA1E38BJe7VHXq".into())
        );
        // Otra página (un canal, por ejemplo) no es un podcast
        let canal = fila_de_busqueda(
            "Alguien",
            &[],
            json!({ "navigationEndpoint": { "browseEndpoint": { "browseId": "UC123" } } }),
        );
        assert!(leer_podcast(&canal).is_none());
    }

    #[test]
    fn el_artista_de_una_cancion_sale_de_sus_runs() {
        let detalle = json!({ "runs": [
            { "text": "KISIDA", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCSDwXTEapUN0qI5mBx9XzTw" } } },
            { "text": " • " },
            { "text": "BERSERKERS", "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_xkkPWP3dylQ" } } }
        ] });
        assert_eq!(
            id_de_artista(&detalle).as_deref(),
            Some("UCSDwXTEapUN0qI5mBx9XzTw")
        );
        assert_eq!(
            id_de_artista(&json!({ "runs": [{ "text": "sin enlace" }] })),
            None
        );
    }

    #[test]
    fn una_respuesta_vacia_no_trae_nada() {
        assert_eq!(filas(&json!({})).count(), 0);
    }

    #[test]
    fn lee_los_detalles_de_un_video() {
        let detalles = json!({ "title": "Losers", "author": "Alguien", "lengthSeconds": "245" });
        let cancion = cancion_de_detalles("dW0oA3Yx7Qk", &detalles);
        assert_eq!(cancion.titulo, "Losers");
        assert_eq!(cancion.artista, "Alguien");
        assert_eq!(cancion.duracion, Some(Duration::from_secs(245)));
    }

    #[test]
    fn duraciones_de_youtube() {
        assert_eq!(leer_duracion("3:26"), Some(Duration::from_secs(206)));
        assert_eq!(leer_duracion("1:02:03"), Some(Duration::from_secs(3723)));
        assert_eq!(leer_duracion("en vivo"), None);
    }

    #[test]
    fn textos_de_youtube() {
        assert_eq!(texto(&json!({ "simpleText": "hola" })), Some("hola".into()));
        assert_eq!(
            texto(&json!({ "runs": [{ "text": "a" }, { "text": " & b" }] })),
            Some("a & b".into())
        );
        assert_eq!(texto(&json!({})), None);
    }

    #[test]
    fn la_sonoridad_sale_del_formato_o_de_toda_la_cancion() {
        let formato = json!({ "loudnessDb": 3.5 });
        assert_eq!(sonoridad(&json!({}), &formato), Some(3.5));

        // Sin el dato en el formato: -9 LKFS contra el objetivo de -14 = 5 dB más fuerte
        let respuesta = json!({ "playerConfig": { "audioConfig": {
            "trackAbsoluteLoudnessLkfs": -9.0,
            "loudnessTargetLkfs": -14.0
        } } });
        assert_eq!(sonoridad(&respuesta, &json!({})), Some(5.0));

        assert_eq!(sonoridad(&json!({}), &json!({})), None);
    }

    #[test]
    fn sin_opus_ni_aac_no_hay_audio() {
        // La 139 (HE-AAC) y la 18 (video) no sirven
        let respuesta = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 139, "url": "https://he-aac", "contentLength": "1" },
                    { "itag": 18, "url": "https://video", "contentLength": "1" }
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

    /// Usa internet. Buscar el álbum con el que probó Mati lo tiene que encontrar.
    #[test]
    #[ignore]
    fn youtube_music_encuentra_berserkers() {
        let resultados = buscar("BERSERKERS kishida kyodan").expect("no buscó");
        assert!(
            !resultados
                .canciones
                .is_empty(),
            "sin canciones"
        );
        assert!(
            resultados
                .albumes
                .iter()
                .any(|album| album.lista == "OLAK5uy_ndQHwiHLu5jI33BpuUjKD9u7qupslLm6s"),
            "no apareció el álbum"
        );
    }

    /// Usa internet. "la cotorrisa" trae su podcast y sus episodios.
    #[test]
    #[ignore]
    fn youtube_music_encuentra_podcasts() {
        let resultados = buscar("la cotorrisa").expect("no buscó");
        assert!(
            resultados
                .podcasts
                .iter()
                .any(|tarjeta| matches!(&tarjeta.destino, Destino::Podcast(id) if id.starts_with("MPSP"))),
            "sin podcasts"
        );
        assert!(
            resultados
                .episodios
                .iter()
                .all(|episodio| episodio
                    .video_id()
                    .is_some()
                    && !episodio
                        .artista
                        .is_empty()),
            "episodios sin video o sin programa"
        );
        assert!(
            !resultados
                .episodios
                .is_empty(),
            "sin episodios"
        );
    }

    /// Usa internet. "rock en español" trae playlists de YouTube Music y de la comunidad.
    #[test]
    #[ignore]
    fn youtube_music_encuentra_playlists() {
        let resultados = buscar("rock en español").expect("no buscó");
        let listas: Vec<&str> = resultados
            .playlists
            .iter()
            .filter_map(|tarjeta| match &tarjeta.destino {
                Destino::Playlist(id) => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            listas
                .iter()
                .any(|id| id.starts_with("RDCLAK")),
            "sin playlists de YouTube Music: {listas:?}"
        );
        assert!(
            listas
                .iter()
                .any(|id| id.starts_with("PL")),
            "sin playlists de la comunidad: {listas:?}"
        );
    }

    /// Usa internet. La radio de "Eight Beat Berserker" trae canciones, sin repetir la misma.
    #[test]
    #[ignore]
    fn youtube_music_entrega_la_radio_de_una_cancion() {
        let canciones = radio("iW3JpwuHEkg").expect("no llegó la radio");
        assert!(canciones.len() >= 10, "llegaron {}", canciones.len());
        assert!(
            canciones
                .iter()
                .all(|cancion| cancion.video_id() != Some("iW3JpwuHEkg")),
            "se repitió la canción de partida"
        );
    }

    /// Usa internet. BERSERKERS (10 canciones), el álbum con el que probó Mati.
    #[test]
    #[ignore]
    fn youtube_entrega_las_canciones_de_un_album() {
        let album = lista("OLAK5uy_ndQHwiHLu5jI33BpuUjKD9u7qupslLm6s").expect("no llegó");
        assert_eq!(
            album
                .canciones
                .len(),
            10
        );
        assert_eq!(album.canciones[0].titulo, "Eight Beat Berserker");
    }
}
