// Los podcasts, solo el audio: la página de un programa (su portada, quién lo hace, la
// descripción y los episodios) y los episodios que trae la búsqueda.
//
// Un programa se pide con `browse` y su ID "MPSP…" (MPSP + la lista de sus episodios)
// como el cliente web de YouTube Music, sin sesión, igual que un artista (ver
// artista.rs). Los episodios llegan de a 20 y los siguientes de a 100, con una ficha
// (`continuation`) para pedir la página que sigue.
//
// Un episodio es un video de YouTube como cualquier canción: suena con el mismo motor
// y se guarda como una `Cancion` con el programa de artista y la fecha de álbum.

use std::time::Duration;

use anyhow::Context as _;
use serde_json::{Value, json};

use crate::biblioteca;
use crate::cancion::{Cancion, Origen};
use crate::innertube::{self, texto};

/// La página de un programa
#[derive(Clone, Debug, PartialEq)]
pub struct Podcast {
    /// "MPSP…": su página
    pub id: String,
    pub titulo: String,
    /// Quién lo hace (el canal)
    pub autor: Option<String>,
    pub descripcion: Option<String>,
    pub portada: Option<String>,
    /// Los episodios, del más nuevo al más viejo
    pub episodios: Vec<Cancion>,
    /// La ficha de los episodios que siguen, si hay más
    pub siguiente: Option<String>,
}

/// Pide la página de un programa. Usa internet: en segundo plano.
pub fn pedir(id: &str) -> anyhow::Result<Podcast> {
    let respuesta = innertube::browse_web(json!({ "browseId": id }))
        .context("YouTube Music no respondió la página del podcast")?;
    leer(id, &respuesta).context("YouTube Music no mandó la página del podcast")
}

/// Los episodios que siguen (de a 100) y la ficha de los próximos. `titulo`: el del
/// programa, que va de artista en cada episodio.
pub fn mas_episodios(ficha: &str, titulo: &str) -> anyhow::Result<(Vec<Cancion>, Option<String>)> {
    let respuesta = innertube::browse_web(json!({ "continuation": ficha }))
        .context("YouTube Music no respondió los episodios que siguen")?;
    let estante = &respuesta["continuationContents"]["musicShelfContinuation"];
    Ok((episodios_de(estante, titulo), ficha_de(estante)))
}

// ---- Leer la respuesta -----------------------------------------------------------

fn leer(id: &str, respuesta: &Value) -> Option<Podcast> {
    let columnas = &respuesta["contents"]["twoColumnBrowseResultsRenderer"];
    let cabecera = &columnas["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"]
        [0]["musicResponsiveHeaderRenderer"];
    let titulo = texto(&cabecera["title"])?;
    let estante =
        &columnas["secondaryContents"]["sectionListRenderer"]["contents"][0]["musicShelfRenderer"];

    Some(Podcast {
        id: id.to_owned(),
        autor: texto(&cabecera["straplineTextOne"]),
        descripcion: texto(
            &cabecera["description"]["musicDescriptionShelfRenderer"]["description"],
        ),
        portada: biblioteca::portada(&cabecera["thumbnail"]["musicThumbnailRenderer"]),
        episodios: episodios_de(estante, &titulo),
        siguiente: ficha_de(estante),
        titulo,
    })
}

/// Los episodios de un estante (el de la página o el de una continuación)
fn episodios_de(estante: &Value, titulo: &str) -> Vec<Cancion> {
    estante["contents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|elemento| episodio(&elemento["musicMultiRowListItemRenderer"], titulo))
        .collect()
}

fn ficha_de(estante: &Value) -> Option<String> {
    estante["continuations"][0]["nextContinuationData"]["continuation"]
        .as_str()
        .map(str::to_owned)
}

/// Un episodio de la página de su programa: el título, "1,5 M de visualizaciones •
/// hace 5 d" (queda la fecha) y la duración aproximada ("2 h 2 min")
fn episodio(r: &Value, programa: &str) -> Option<Cancion> {
    let video_id = r["onTap"]["watchEndpoint"]["videoId"]
        .as_str()
        .or_else(|| {
            r["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]["musicPlayButtonRenderer"]
                ["playNavigationEndpoint"]["watchEndpoint"]["videoId"]
                .as_str()
        })?;
    let fecha = texto(&r["subtitle"]).and_then(|subtitulo| {
        subtitulo
            .split(" • ")
            .last()
            .map(str::to_owned)
    });
    let duracion = texto(&r["playbackProgress"]["musicPlaybackProgressRenderer"]["durationText"])
        .and_then(|duracion| leer_duracion_aproximada(&duracion));

    Some(Cancion {
        titulo: texto(&r["title"])?,
        artista: programa.to_owned(),
        duracion,
        album: fecha,
        portada: biblioteca::portada(&r["thumbnail"]["musicThumbnailRenderer"]),
        artista_id: None,
        origen: Origen::YouTube(video_id.to_owned()),
        entrada: None,
    })
}

/// Un episodio de la búsqueda: "hace 5 d • La Cotorrisa - Episodios" (la fecha y el
/// programa)
pub(crate) fn episodio_de_busqueda(fila: &Value) -> Option<Cancion> {
    let video_id = fila["playlistItemData"]["videoId"].as_str()?;
    let columna = |numero: usize| {
        &fila["flexColumns"][numero]["musicResponsiveListItemFlexColumnRenderer"]["text"]
    };
    let partes: Vec<String> = texto(columna(1))
        .map(|detalle| {
            detalle
                .split(" • ")
                .map(|parte| {
                    parte
                        .trim()
                        .to_owned()
                })
                .filter(|parte| !parte.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let (fecha, programa) = match partes.as_slice() {
        [
            fecha,
            ..,
            programa,
        ] => (Some(fecha.clone()), programa.clone()),
        [programa] => (None, programa.clone()),
        [] => (None, String::new()),
    };

    Some(Cancion {
        titulo: texto(columna(0))?,
        artista: programa,
        duracion: None,
        album: fecha,
        portada: fila["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
            .as_array()
            .and_then(|portadas| portadas.last())
            .and_then(|portada| portada["url"].as_str())
            .map(str::to_owned),
        artista_id: None,
        origen: Origen::YouTube(video_id.to_owned()),
        entrada: None,
    })
}

/// "2 h 2 min", "45 min", "1 h", "30 s": la duración que muestra YouTube Music en los
/// episodios (redondeada; la de verdad la sabe el motor al sonar)
fn leer_duracion_aproximada(texto: &str) -> Option<Duration> {
    let mut segundos = 0;
    let mut algo = false;
    let mut palabras = texto.split_whitespace();
    while let Some(numero) = palabras.next() {
        let Ok(numero) = numero.parse::<u64>() else {
            continue;
        };
        let por = match palabras.next()? {
            "h" => 3600,
            "min" => 60,
            "s" => 1,
            _ => return None,
        };
        segundos += numero * por;
        algo = true;
    }
    algo.then(|| Duration::from_secs(segundos))
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    fn de_minutos(minutos: u64) -> Duration {
        Duration::from_secs(minutos * 60)
    }

    #[test]
    fn lee_la_duracion_de_los_episodios() {
        assert_eq!(
            leer_duracion_aproximada(" • 2 h 2 min"),
            Some(de_minutos(122))
        );
        assert_eq!(leer_duracion_aproximada("45 min"), Some(de_minutos(45)));
        assert_eq!(leer_duracion_aproximada("1 h"), Some(de_minutos(60)));
        assert_eq!(
            leer_duracion_aproximada("30 s"),
            Some(Duration::from_secs(30))
        );
        assert_eq!(leer_duracion_aproximada("Reproducido"), None);
        assert_eq!(leer_duracion_aproximada("3 días"), None);
    }

    /// Una página de programa como la manda YouTube Music (recortada)
    fn pagina() -> Value {
        json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{
                "musicResponsiveHeaderRenderer": {
                    "title": { "runs": [{ "text": "La Cotorrisa - Episodios" }] },
                    "straplineTextOne": { "runs": [{ "text": "Slobotzky" }] },
                    "description": { "musicDescriptionShelfRenderer": {
                        "description": { "runs": [{ "text": "Se ponen a cotorrear." }] }
                    } },
                    "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                        { "url": "https://chica", "width": 60 },
                        { "url": "https://grande", "width": 544 }
                    ] } } }
                }
            }] } } } }],
            "secondaryContents": { "sectionListRenderer": { "contents": [{ "musicShelfRenderer": {
                "contents": [
                    { "musicMultiRowListItemRenderer": {
                        "title": { "runs": [{ "text": "Episodio 403" }] },
                        "subtitle": { "runs": [
                            { "text": "1,5 M de visualizaciones" }, { "text": " • " }, { "text": "hace 5 d" }
                        ] },
                        "onTap": { "watchEndpoint": { "videoId": "Jt9ogOFAcJ0" } },
                        "playbackProgress": { "musicPlaybackProgressRenderer": {
                            "durationText": { "runs": [{ "text": " • " }, { "text": "2 h 2 min" }] }
                        } }
                    } },
                    // Sin video no es episodio
                    { "musicMultiRowListItemRenderer": { "title": { "runs": [{ "text": "Roto" }] } } }
                ],
                "continuations": [{ "nextContinuationData": { "continuation": "ficha" } }]
            } }] } }
        } } })
    }

    #[test]
    fn lee_la_pagina_de_un_podcast() {
        let podcast = leer("MPSPPL1", &pagina()).unwrap();
        assert_eq!(podcast.titulo, "La Cotorrisa - Episodios");
        assert_eq!(
            podcast
                .autor
                .as_deref(),
            Some("Slobotzky")
        );
        assert_eq!(
            podcast
                .descripcion
                .as_deref(),
            Some("Se ponen a cotorrear.")
        );
        assert_eq!(
            podcast
                .siguiente
                .as_deref(),
            Some("ficha")
        );
        assert_eq!(
            podcast
                .episodios
                .len(),
            1
        );
        let episodio = &podcast.episodios[0];
        assert_eq!(episodio.titulo, "Episodio 403");
        assert_eq!(episodio.artista, "La Cotorrisa - Episodios");
        assert_eq!(
            episodio
                .album
                .as_deref(),
            Some("hace 5 d")
        );
        assert_eq!(episodio.duracion, Some(de_minutos(122)));
        assert_eq!(episodio.video_id(), Some("Jt9ogOFAcJ0"));
    }

    #[test]
    fn sin_cabecera_no_hay_pagina() {
        assert!(leer("MPSPPL1", &json!({})).is_none());
    }

    #[test]
    fn lee_un_episodio_de_la_busqueda() {
        let fila = json!({
            "playlistItemData": { "videoId": "Jt9ogOFAcJ0" },
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Episodio 403" }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                    { "text": "hace 5 d" }, { "text": " • " }, { "text": "La Cotorrisa - Episodios" }
                ] } } }
            ]
        });
        let episodio = episodio_de_busqueda(&fila).unwrap();
        assert_eq!(episodio.titulo, "Episodio 403");
        assert_eq!(episodio.artista, "La Cotorrisa - Episodios");
        assert_eq!(
            episodio
                .album
                .as_deref(),
            Some("hace 5 d")
        );
        assert_eq!(episodio.video_id(), Some("Jt9ogOFAcJ0"));
    }

    /// Usa internet. La Cotorrisa trae su página con episodios y la ficha de los que
    /// siguen, y esa ficha trae más.
    #[test]
    #[ignore]
    fn youtube_music_entrega_un_podcast() {
        let podcast = pedir("MPSPPLIlZe8cHMkHClGxhYOFqA1E38BJe7VHXq").expect("no llegó el podcast");
        assert!(
            !podcast
                .titulo
                .is_empty()
        );
        assert!(
            podcast
                .episodios
                .len()
                >= 10,
            "llegaron {}",
            podcast
                .episodios
                .len()
        );
        let ficha = podcast
            .siguiente
            .expect("sin ficha de los que siguen");
        let (mas, _) = mas_episodios(&ficha, &podcast.titulo).expect("no llegaron más");
        assert!(!mas.is_empty(), "la ficha no trajo episodios");
    }
}
