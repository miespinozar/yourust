// La página Explorar, como la de YouTube Music:
// - Estrenos: los álbumes y singles nuevos (FEmusic_new_releases_albums). Se destacan
//   hasta 16 de artistas que están sonando (los del ranking del país o los que te
//   gustan); "Ver todos" muestra el resto.
// - Rankings (FEmusic_charts, Chile): las listas de éxitos, las canciones más
//   escuchadas (si YouTube las manda para el país) y los artistas del momento.
// - Ánimos y géneros (FEmusic_moods_and_genres): botones con su rayita de color. Cada
//   uno abre su página de carruseles de playlists (FEmusic_moods_and_genres_category).
//
// Todo es público: sin sesión se pide como cualquier visitante. Con la sesión, los
// estrenos y los ánimos vienen pensados para la cuenta. Las tres cosas se piden a la vez
// (un hilo cada una); si una falla, las otras igual llegan.

use std::collections::HashSet;

use anyhow::Context as _;
use serde_json::{Value, json};

use crate::biblioteca::{self, Estante, Tarjeta};
use crate::cancion::Cancion;
use crate::innertube::{self, id_de_artista, texto};
use crate::sesion::{self, Sesion};

/// Cuántos estrenos se destacan antes de "Ver todos"
const DESTACADOS: usize = 16;

/// Lo más que se muestran de las canciones más escuchadas
const TOPE_CANCIONES: usize = 100;

/// Los rankings de Chile. Este `params` es el que usa music.youtube.com para abrirlos
/// desde Explorar.
const RANKINGS_PARAMS: &str = "sgYPRkVtdXNpY19leHBsb3Jl";
const PAIS: &str = "CL";

// ---- Lo que sale de aquí -------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Explorar {
    /// Los estrenos destacados (hasta 16)
    pub estrenos: Vec<Tarjeta>,
    /// Todos los estrenos, para "Ver todos"
    pub todos_los_estrenos: Vec<Tarjeta>,
    /// Las canciones más escuchadas del país (no todos los países las tienen)
    pub canciones: Vec<Cancion>,
    /// Las listas de éxitos ("Las 20 tendencias en Chile"…)
    pub listas: Vec<Tarjeta>,
    /// Los artistas más escuchados
    pub artistas: Vec<Tarjeta>,
    pub animos: Vec<GrupoDeAnimos>,
}

/// "Estados de ánimo y momentos" o "Géneros"
#[derive(Clone, Debug, PartialEq)]
pub struct GrupoDeAnimos {
    pub titulo: String,
    pub animos: Vec<Animo>,
}

/// Un ánimo o género: su nombre, con qué se pide su página y el color de su rayita
#[derive(Clone, Debug, PartialEq)]
pub struct Animo {
    pub titulo: String,
    pub params: String,
    /// ARGB, como lo manda YouTube
    pub color: u32,
}

/// La página de un ánimo: carruseles de playlists
#[derive(Clone, Debug)]
pub struct PaginaDeAnimo {
    pub titulo: String,
    pub estantes: Vec<Estante>,
}

/// Los rankings, leídos
#[derive(Default)]
struct Rankings {
    canciones: Vec<Cancion>,
    listas: Vec<Tarjeta>,
    artistas: Vec<Tarjeta>,
}

// ---- Pedirlo -------------------------------------------------------------------

/// Todo Explorar, las tres partes a la vez. `preferidos`: los canales de artistas que
/// te gustan, para destacar sus estrenos. Falla solo si no llegó nada.
/// Solo los ánimos y géneros (para los chips de arriba del inicio)
pub fn pedir_animos(sesion: Option<&Sesion>) -> anyhow::Result<Vec<GrupoDeAnimos>> {
    browse(sesion, json!({ "browseId": "FEmusic_moods_and_genres" }))
        .map(|respuesta| leer_animos(&respuesta))
}

pub fn pedir(sesion: Option<&Sesion>, preferidos: &[String]) -> anyhow::Result<Explorar> {
    let (rankings, estrenos, animos) = std::thread::scope(|hilos| {
        // Los rankings son los mismos para todos: siempre sin la cuenta
        let rankings = hilos.spawn(|| {
            innertube::browse_web(json!({
                "browseId": "FEmusic_charts",
                "params": RANKINGS_PARAMS,
                "formData": { "selectedValues": [PAIS] },
            }))
            .map(|respuesta| leer_rankings(&respuesta))
        });
        let estrenos = hilos.spawn(|| {
            browse(sesion, json!({ "browseId": "FEmusic_new_releases_albums" }))
                .map(|respuesta| leer_estrenos(&respuesta))
        });
        let animos = hilos.spawn(|| {
            browse(sesion, json!({ "browseId": "FEmusic_moods_and_genres" }))
                .map(|respuesta| leer_animos(&respuesta))
        });
        (rankings.join(), estrenos.join(), animos.join())
    });

    let rankings = o_nada("los rankings", rankings);
    let estrenos = o_nada("los estrenos", estrenos);
    let animos = o_nada("los ánimos y géneros", animos);
    if rankings.is_none() && estrenos.is_none() && animos.is_none() {
        anyhow::bail!("YouTube Music no respondió");
    }
    let rankings = rankings.unwrap_or_default();
    let estrenos = estrenos.unwrap_or_default();

    // Destacar los de artistas que están sonando o que te gustan
    let sonando: HashSet<&str> = rankings
        .artistas
        .iter()
        .filter_map(|artista| match &artista.destino {
            biblioteca::Destino::Artista(id) => Some(id.as_str()),
            _ => None,
        })
        .chain(
            preferidos
                .iter()
                .map(String::as_str),
        )
        .collect();
    let destacados = destacar(&estrenos, &sonando);

    Ok(Explorar {
        estrenos: destacados,
        todos_los_estrenos: estrenos
            .into_iter()
            .map(|(tarjeta, _)| tarjeta)
            .collect(),
        canciones: rankings.canciones,
        listas: rankings.listas,
        artistas: rankings.artistas,
        animos: animos.unwrap_or_default(),
    })
}

/// La página de un ánimo o género
pub fn pedir_animo(sesion: Option<&Sesion>, params: &str) -> anyhow::Result<PaginaDeAnimo> {
    let respuesta = browse(
        sesion,
        json!({ "browseId": "FEmusic_moods_and_genres_category", "params": params }),
    )?;
    let estantes = biblioteca::leer_inicio(&respuesta);
    anyhow::ensure!(
        !estantes.is_empty(),
        "YouTube Music no mandó playlists para esto"
    );
    Ok(PaginaDeAnimo {
        titulo: texto(&respuesta["header"]["musicHeaderRenderer"]["title"]).unwrap_or_default(),
        estantes,
    })
}

/// Un `browse` de YouTube Music: con la cuenta si hay sesión, si no como visitante
fn browse(sesion: Option<&Sesion>, cuerpo: Value) -> anyhow::Result<Value> {
    match sesion {
        Some(sesion) => sesion::browse_music(sesion, cuerpo),
        None => innertube::browse_web(cuerpo),
    }
    .context("YouTube Music no respondió")
}

/// Lo que llegó, o nada (con un aviso en el registro) si falló
fn o_nada<T>(que: &str, resultado: std::thread::Result<anyhow::Result<T>>) -> Option<T> {
    match resultado {
        Ok(Ok(valor)) => Some(valor),
        Ok(Err(error)) => {
            log::warn!("no se pudieron traer {que}: {error:#}");
            None
        }
        Err(_) => {
            log::warn!("se cayó el pedido de {que}");
            None
        }
    }
}

/// Hasta 16 estrenos de los artistas que están sonando, sin repetir, en el orden en que
/// los manda YouTube. Si ninguno es de esos artistas, los primeros 16.
fn destacar(estrenos: &[(Tarjeta, Option<String>)], sonando: &HashSet<&str>) -> Vec<Tarjeta> {
    let de_los_que_suenan: Vec<Tarjeta> = estrenos
        .iter()
        .filter(|(_, artista)| {
            artista
                .as_deref()
                .is_some_and(|id| sonando.contains(id))
        })
        .take(DESTACADOS)
        .map(|(tarjeta, _)| tarjeta.clone())
        .collect();
    if !de_los_que_suenan.is_empty() {
        return de_los_que_suenan;
    }
    estrenos
        .iter()
        .take(DESTACADOS)
        .map(|(tarjeta, _)| tarjeta.clone())
        .collect()
}

// ---- Leer las respuestas -------------------------------------------------------

/// Los estrenos: una grilla de álbumes y singles, cada uno con el canal de su artista.
/// Un mismo álbum que viene dos veces queda una sola.
fn leer_estrenos(respuesta: &Value) -> Vec<(Tarjeta, Option<String>)> {
    let mut vistos = HashSet::new();
    biblioteca::secciones(respuesta)
        .iter()
        .filter_map(|seccion| seccion["gridRenderer"]["items"].as_array())
        .flatten()
        .filter_map(|elemento| {
            let r = &elemento["musicTwoRowItemRenderer"];
            let tarjeta = biblioteca::tarjeta(r)?;
            Some((tarjeta, id_de_artista(&r["subtitle"])))
        })
        .filter(|(tarjeta, _)| vistos.insert(tarjeta.clave()))
        .collect()
}

/// Los rankings: carruseles de listas (tarjetas), de artistas (filas con su canal) y,
/// en algunos países, de canciones (filas con su video). Los videos sueltos se saltan.
fn leer_rankings(respuesta: &Value) -> Rankings {
    let mut rankings = Rankings::default();
    for seccion in biblioteca::secciones(respuesta) {
        let Some(elementos) = seccion["musicCarouselShelfRenderer"]["contents"].as_array() else {
            continue;
        };
        for elemento in elementos {
            if let Some(tarjeta) = biblioteca::tarjeta(&elemento["musicTwoRowItemRenderer"]) {
                if matches!(tarjeta.destino, biblioteca::Destino::Playlist(_)) {
                    rankings
                        .listas
                        .push(tarjeta);
                }
                continue;
            }
            let fila = &elemento["musicResponsiveListItemRenderer"];
            if fila.is_null() {
                continue;
            }
            if es_artista(fila) {
                if let Some(artista) = innertube::leer_artista(fila) {
                    rankings
                        .artistas
                        .push(artista);
                }
            } else if rankings
                .canciones
                .len()
                < TOPE_CANCIONES
                && let Some(cancion) = biblioteca::cancion_de_fila(fila)
            {
                rankings
                    .canciones
                    .push(cancion);
            }
        }
    }
    rankings
}

/// Si una fila es un artista (abre la página de un canal)
fn es_artista(fila: &Value) -> bool {
    matches!(
        fila["navigationEndpoint"]["browseEndpoint"]["browseEndpointContextSupportedConfigs"]
            ["browseEndpointContextMusicConfig"]["pageType"]
            .as_str(),
        Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL")
    )
}

/// Los grupos de ánimos y géneros, cada uno una grilla de botones
fn leer_animos(respuesta: &Value) -> Vec<GrupoDeAnimos> {
    biblioteca::secciones(respuesta)
        .iter()
        .filter_map(|seccion| {
            let grilla = &seccion["gridRenderer"];
            let titulo = texto(&grilla["header"]["gridHeaderRenderer"]["title"])?;
            let animos: Vec<Animo> = grilla["items"]
                .as_array()?
                .iter()
                .filter_map(|elemento| {
                    let boton = &elemento["musicNavigationButtonRenderer"];
                    Some(Animo {
                        titulo: texto(&boton["buttonText"])?,
                        params: boton["clickCommand"]["browseEndpoint"]["params"]
                            .as_str()?
                            .to_owned(),
                        color: boton["solid"]["leftStripeColor"]
                            .as_u64()
                            .unwrap_or(0) as u32,
                    })
                })
                .collect();
            (!animos.is_empty()).then_some(GrupoDeAnimos { titulo, animos })
        })
        .collect()
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::biblioteca::Destino;

    fn pagina(secciones: Vec<Value>) -> Value {
        json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": {
            "content": { "sectionListRenderer": { "contents": secciones } }
        } } ] } } })
    }

    fn album(titulo: &str, lista: &str, artista: &str) -> Value {
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": titulo }] },
            "subtitle": { "runs": [
                { "text": "Álbum" }, { "text": " • " },
                { "text": "Alguien", "navigationEndpoint": { "browseEndpoint": {
                    "browseId": artista,
                    "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
                } } }
            ] },
            "navigationEndpoint": { "browseEndpoint": {
                "browseId": format!("MPREb_{titulo}"),
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } }
            } },
            "thumbnailOverlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": {
                "playNavigationEndpoint": { "watchPlaylistEndpoint": { "playlistId": lista } }
            } } } }
        } })
    }

    fn fila_de_artista(nombre: &str, canal: &str) -> Value {
        json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": nombre }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "30 M de suscriptores" }] } } }
            ],
            "navigationEndpoint": { "browseEndpoint": {
                "browseId": canal,
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
            } }
        } })
    }

    #[test]
    fn los_estrenos_traen_su_artista_y_no_se_repiten() {
        let respuesta = pagina(vec![
            json!({ "gridRenderer": { "items": [
            album("Uno", "OLAKuno", "UCa"),
            album("Dos", "OLAKdos", "UCb"),
            album("Uno", "OLAKuno", "UCa"),
        ] } }),
        ]);
        let estrenos = leer_estrenos(&respuesta);
        assert_eq!(estrenos.len(), 2);
        assert_eq!(
            estrenos[0]
                .0
                .titulo,
            "Uno"
        );
        assert_eq!(
            estrenos[0]
                .0
                .destino,
            Destino::Album("OLAKuno".into())
        );
        assert_eq!(
            estrenos[1]
                .1
                .as_deref(),
            Some("UCb")
        );
    }

    #[test]
    fn se_destacan_los_de_artistas_que_suenan() {
        let tarjeta = |titulo: &str| {
            biblioteca::tarjeta(&album(titulo, titulo, "x")["musicTwoRowItemRenderer"]).unwrap()
        };
        let estrenos = vec![
            (tarjeta("OLAKa"), Some("UCa".to_owned())),
            (tarjeta("OLAKb"), Some("UCb".to_owned())),
            (tarjeta("OLAKc"), None),
        ];
        let sonando = HashSet::from(["UCb"]);
        let destacados = destacar(&estrenos, &sonando);
        assert_eq!(destacados.len(), 1);
        assert_eq!(destacados[0].titulo, "OLAKb");

        // Si ninguno es de los que suenan, quedan los primeros
        let nadie = HashSet::new();
        assert_eq!(destacar(&estrenos, &nadie).len(), 3);
    }

    #[test]
    fn los_rankings_separan_listas_artistas_y_canciones() {
        let lista = json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": "Las 20 tendencias en Chile" }] },
            "subtitle": { "runs": [{ "text": "Lista" }] },
            "navigationEndpoint": { "browseEndpoint": {
                "browseId": "VLOLAKtendencias",
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_PLAYLIST" } }
            } }
        } });
        let cancion = json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Losers" }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "KISIDA KYODAN" }] } } }
            ],
            "playlistItemData": { "videoId": "dW0oA3Yx7Qk" }
        } });
        let respuesta = pagina(vec![
            // El selector de país no trae nada que mostrar
            json!({ "musicShelfRenderer": { "subheaders": [] } }),
            json!({ "musicCarouselShelfRenderer": { "contents": [ lista ] } }),
            json!({ "musicCarouselShelfRenderer": { "contents": [ fila_de_artista("Anuel AA", "UCanuel") ] } }),
            json!({ "musicCarouselShelfRenderer": { "contents": [ cancion ] } }),
        ]);
        let rankings = leer_rankings(&respuesta);
        assert_eq!(
            rankings
                .listas
                .len(),
            1
        );
        assert_eq!(
            rankings.listas[0].destino,
            Destino::Playlist("OLAKtendencias".into())
        );
        assert_eq!(
            rankings
                .artistas
                .len(),
            1
        );
        assert_eq!(
            rankings.artistas[0].destino,
            Destino::Artista("UCanuel".into())
        );
        assert_eq!(
            rankings
                .canciones
                .len(),
            1
        );
        assert_eq!(rankings.canciones[0].titulo, "Losers");
    }

    #[test]
    fn los_animos_vienen_en_grupos_con_su_color() {
        let boton = |titulo: &str, params: &str| {
            json!({ "musicNavigationButtonRenderer": {
                "buttonText": { "runs": [{ "text": titulo }] },
                "solid": { "leftStripeColor": 4288988671_u64 },
                "clickCommand": { "browseEndpoint": { "browseId": "FEmusic_moods_and_genres_category", "params": params } }
            } })
        };
        let respuesta = pagina(vec![
            json!({ "gridRenderer": {
                "header": { "gridHeaderRenderer": { "title": { "runs": [{ "text": "Géneros" }] } } },
                "items": [ boton("Rock", "rock"), { "otroRenderer": {} } ]
            } }),
            // Un grupo sin botones no se muestra
            json!({ "gridRenderer": {
                "header": { "gridHeaderRenderer": { "title": { "runs": [{ "text": "Vacío" }] } } },
                "items": []
            } }),
        ]);
        assert_eq!(
            leer_animos(&respuesta),
            vec![
                GrupoDeAnimos {
                    titulo: "Géneros".into(),
                    animos: vec![
                        Animo {
                            titulo: "Rock".into(),
                            params: "rock".into(),
                            color: 4288988671,
                        }
                    ],
                }
            ]
        );
    }

    #[test]
    #[ignore = "usa internet"]
    fn youtube_music_entrega_explorar_sin_sesion() {
        let explorar = pedir(None, &[]).unwrap();
        assert!(
            !explorar
                .todos_los_estrenos
                .is_empty()
        );
        assert!(
            !explorar
                .listas
                .is_empty()
        );
        assert!(
            !explorar
                .animos
                .is_empty()
        );
        let animo = &explorar.animos[0].animos[0];
        let pagina = pedir_animo(None, &animo.params).unwrap();
        assert!(
            !pagina
                .estantes
                .is_empty()
        );
    }
}
