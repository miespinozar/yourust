// Letras de las canciones, sincronizadas cuando se puede (karaoke).
//
// Palabra por palabra, si Unison la tiene (ver karaoke.rs); si no, por línea de LRCLib.
//
// Vienen de LRCLib (lrclib.net), una base de letras abierta que no pide sesión ni token.
// ytm-rs junta muchas fuentes (Better Lyrics, Unison, la pestaña de YouTube Music…);
// varias necesitan un token que se saca resolviendo un captcha de Cloudflare en un
// webview, y aquí no queremos webview. LRCLib es la que ytm-rs usa directo como respaldo,
// y elige igual que aquí: nada instrumental, que dure lo mismo (±3 s), y la
// sincronizada antes que la de puro texto.
//
// Las letras sincronizadas vienen en formato LRC: "[01:02.33] texto de la línea".
//
// Cada letra (y cada canción que no tiene) queda en la caché del disco, así no se le
// vuelve a preguntar a LRCLib cada vez que suena la misma canción.

use std::time::Duration;

use anyhow::Context as _;
use serde_json::{Value, json};

use crate::cancion::Cancion;
use crate::karaoke::{self, Palabra};
use crate::{cache, red};

const BUSCAR: &str = "https://lrclib.net/api/search";

/// Cuánto puede diferir la duración de LRCLib de la de la canción (como ytm-rs)
const TOLERANCIA: Duration = Duration::from_secs(3);

/// Una canción sin letra se vuelve a buscar pasado esto (quizás alguien la subió)
const SIN_LETRA_DURA: u64 = 7 * 24 * 3600;

/// Sube cuando cambia lo que se guarda: las viejas cuentan como que no estaban
/// (la 2 trae las palabras: las de la 1 se vuelven a buscar, por si ahora las hay)
const VERSION: u64 = 2;

/// Si una línea LRC no dice dónde termina su última palabra (es la última línea),
/// se la deja durar esto como mucho
const ULTIMA_PALABRA_DURA: Duration = Duration::from_secs(5);

// ---- La letra ------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Linea {
    /// Cuándo empieza (`None` en una letra sin tiempos)
    pub inicio: Option<Duration>,
    /// Vacía en las pausas instrumentales de una letra sincronizada
    pub texto: String,
    /// Sus palabras con sus tiempos, si la letra viene palabra por palabra
    /// (vacío si viene por línea)
    pub palabras: Vec<Palabra>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Letra {
    pub lineas: Vec<Linea>,
    /// Si trae tiempos (karaoke) o es puro texto
    pub sincronizada: bool,
}

impl Letra {
    /// La línea que se está cantando en `posicion`: la última que ya empezó.
    /// `None` antes de la primera, o si la letra no trae tiempos.
    pub fn linea_actual(&self, posicion: Duration) -> Option<usize> {
        if !self.sincronizada {
            return None;
        }
        let ya_empezaron = self
            .lineas
            .partition_point(|linea| {
                linea
                    .inicio
                    .is_some_and(|inicio| inicio <= posicion)
            });
        ya_empezaron.checked_sub(1)
    }
}

// ---- Leer LRC y texto ----------------------------------------------------------

/// Lee una letra LRC. Una línea puede tener varios tiempos ("[00:10.00][01:30.00]coro")
/// y las etiquetas que no son tiempos ("[ar:artista]") se saltan.
pub fn leer_lrc(texto: &str) -> Letra {
    let mut lineas = Vec::new();
    for renglon in texto.lines() {
        let mut resto = renglon.trim();
        let mut tiempos = Vec::new();
        while let Some(sin_corchete) = resto.strip_prefix('[') {
            let Some(cierre) = sin_corchete.find(']') else {
                break;
            };
            match leer_tiempo(&sin_corchete[..cierre]) {
                Some(tiempo) => tiempos.push(tiempo),
                // Una etiqueta como [ar:…] o [length:…]: no es letra
                None if tiempos.is_empty() => {
                    resto = "";
                    break;
                }
                None => break,
            }
            resto = &sin_corchete[cierre + 1..];
        }
        for inicio in tiempos {
            lineas.push(Linea {
                inicio: Some(inicio),
                // Las palabras (si trae `<tiempos>`) se leen abajo, ya en orden
                texto: resto
                    .trim()
                    .to_owned(),
                palabras: Vec::new(),
            });
        }
    }
    lineas.sort_by_key(|linea| linea.inicio);

    // LRC mejorado: cada línea termina donde empieza la siguiente
    let inicios: Vec<Option<Duration>> = lineas
        .iter()
        .map(|linea| linea.inicio)
        .collect();
    for (numero, linea) in lineas
        .iter_mut()
        .enumerate()
    {
        let inicio = linea
            .inicio
            .unwrap_or_default();
        let fin = inicios
            .get(numero + 1)
            .copied()
            .flatten()
            .unwrap_or(inicio + ULTIMA_PALABRA_DURA);
        let Some(palabras) = karaoke::palabras_de_lrc(&linea.texto, fin) else {
            continue;
        };
        linea.texto = palabras
            .iter()
            .map(|palabra| {
                palabra
                    .texto
                    .as_str()
            })
            .collect::<String>()
            .trim()
            .to_owned();
        // Un coro repetido con varios tiempos trae las palabras de una sola vez: en
        // las otras no sirven y la línea queda por línea
        let son_suyas = palabras[0]
            .inicio
            .abs_diff(inicio)
            < Duration::from_secs(2);
        if son_suyas {
            linea.palabras = palabras;
        }
    }
    Letra {
        lineas,
        sincronizada: true,
    }
}

/// "01:02.33" (también "01:02", "01:02:330" o "1:02.3") → 1 min 2,33 s
fn leer_tiempo(texto: &str) -> Option<Duration> {
    let (minutos, resto) = texto.split_once(':')?;
    let minutos: u64 = minutos
        .trim()
        .parse()
        .ok()?;
    // Hay LRC que separan las centésimas con ":" en vez de "."
    let segundos: f64 = resto
        .trim()
        .replacen(':', ".", 1)
        .parse()
        .ok()?;
    if !(0.0..60.0).contains(&segundos) {
        return None;
    }
    Some(Duration::from_secs(minutos * 60) + Duration::from_secs_f64(segundos))
}

/// Una letra sin tiempos: una línea por renglón
pub fn leer_texto(texto: &str) -> Letra {
    Letra {
        lineas: texto
            .lines()
            .map(|renglon| Linea {
                inicio: None,
                texto: renglon
                    .trim()
                    .to_owned(),
                palabras: Vec::new(),
            })
            .collect(),
        sincronizada: false,
    }
}

// ---- Limpiar lo que trae YouTube para buscar -----------------------------------

/// Lo que YouTube agrega a los títulos y no es parte del nombre de la canción
const RELLENOS: &[&str] = &[
    "official",
    "oficial",
    "video",
    "audio",
    "lyric",
    "lyrics",
    "letra",
    "mv",
    "m/v",
    "visualizer",
    "hd",
    "4k",
    "hq",
];

/// Saca del título lo que no es el nombre: "(Official Video)", "[MV]", "【Lyric】"…
/// Lo que va entre paréntesis y no tiene esas palabras se queda ("(Instrumental)" importa).
pub fn limpiar_titulo(titulo: &str) -> String {
    let mut limpio = String::new();
    let mut resto = titulo;
    while let Some(desde) = resto.find([
        '(', '[', '【',
    ]) {
        let abre = resto[desde..]
            .chars()
            .next()
            .unwrap_or('(');
        let cierra = match abre {
            '[' => ']',
            '【' => '】',
            _ => ')',
        };
        let adentro_desde = desde + abre.len_utf8();
        let Some(largo) = resto[adentro_desde..].find(cierra) else {
            break;
        };
        let hasta = adentro_desde + largo + cierra.len_utf8();
        let adentro = resto[adentro_desde..adentro_desde + largo].to_lowercase();
        let es_relleno = RELLENOS
            .iter()
            .any(|relleno| adentro.contains(relleno));

        limpio.push_str(&resto[..desde]);
        if !es_relleno {
            limpio.push_str(&resto[desde..hasta]);
        }
        resto = &resto[hasta..];
    }
    limpio.push_str(resto);
    limpio
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Saca del artista lo que agrega YouTube al nombre del canal:
/// "Artista - Topic", "ArtistaVEVO", "公式" (oficial)
pub fn limpiar_artista(artista: &str) -> String {
    let mut limpio = artista.trim();
    for sobra in [
        " - Topic",
        "VEVO",
        " Official",
        " 公式",
        "公式",
    ] {
        limpio = limpio
            .strip_suffix(sobra)
            .unwrap_or(limpio)
            .trim();
    }
    limpio.to_owned()
}

/// Los títulos con los que probar. YouTube a veces pone el nombre en dos idiomas,
/// "エイトビート･バーサーカー - Eight Beat Berserker": se prueba entero y cada mitad.
fn titulos_a_probar(titulo: &str) -> Vec<String> {
    let limpio = limpiar_titulo(titulo);
    let mut titulos = vec![limpio.clone()];
    for parte in limpio.split(" - ") {
        let parte = parte
            .trim()
            .to_owned();
        if !parte.is_empty() && !titulos.contains(&parte) {
            titulos.push(parte);
        }
    }
    titulos
}

// ---- Buscar en LRCLib -----------------------------------------------------------

/// La letra de una canción de YouTube: de la caché si ya se buscó, si no de LRCLib.
/// `Ok(None)` si no tiene. Usa internet: se llama en segundo plano.
pub fn buscar(cancion: &Cancion) -> anyhow::Result<Option<Letra>> {
    let Some(video_id) = cancion.video_id() else {
        return Ok(None);
    };
    let nombre = format!("{video_id}.json");
    if let Some(guardada) = cache::leer_bytes(cache::LETRAS, &nombre)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|texto| leer_guardada(&texto, cache::ahora()))
    {
        return Ok(guardada);
    }

    let letra = buscar_en_las_dos(cancion)?;
    cache::guardar_bytes(
        cache::LETRAS,
        &nombre,
        escribir_guardada(letra.as_ref(), cache::ahora()).as_bytes(),
    );
    Ok(letra)
}

/// Primero Unison (por si la tiene palabra por palabra), después LRCLib. Si Unison la
/// tiene solo por línea, igual se prefiere la de LRCLib (la búsqueda de LRCLib ya está
/// afinada para lo que manda YouTube); la de Unison queda si LRCLib no tiene.
fn buscar_en_las_dos(cancion: &Cancion) -> anyhow::Result<Option<Letra>> {
    let de_unison = karaoke::buscar_en_unison(cancion).unwrap_or_else(|error| {
        log::warn!("Unison no respondió: {error:#}");
        None
    });
    if let Some(letra) = &de_unison
        && letra
            .lineas
            .iter()
            .any(|linea| {
                !linea
                    .palabras
                    .is_empty()
            })
    {
        log::info!("letra de «{}» palabra por palabra (Unison)", cancion.titulo);
        return Ok(de_unison);
    }
    match buscar_en_lrclib(cancion) {
        Ok(Some(letra)) => Ok(Some(letra)),
        Ok(None) => Ok(de_unison),
        Err(error) if de_unison.is_some() => {
            log::warn!("LRCLib no respondió: {error:#}");
            Ok(de_unison)
        }
        Err(error) => Err(error),
    }
}

/// Prueba con el título limpio y sus mitades, primero con el artista y después sin él
/// (los nombres de canal en japonés no coinciden con los de LRCLib, por ejemplo)
fn buscar_en_lrclib(cancion: &Cancion) -> anyhow::Result<Option<Letra>> {
    let artista = limpiar_artista(&cancion.artista);
    for titulo in titulos_a_probar(&cancion.titulo) {
        for con_artista in [
            true, false,
        ] {
            if con_artista && artista.is_empty() {
                continue;
            }
            let mut pedido = red::cliente()
                .get(BUSCAR)
                .header("User-Agent", red::AGENTE)
                .query("track_name", &titulo);
            if con_artista {
                pedido = pedido.query("artist_name", &artista);
            }
            let respuesta: Value = pedido
                .call()
                .context("LRCLib no respondió")?
                .body_mut()
                .read_json()?;
            let resultados = respuesta
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if let Some(letra) = elegir(resultados, cancion.duracion) {
                log::info!(
                    "letra de «{}» encontrada con «{titulo}»{}",
                    cancion.titulo,
                    if con_artista { " y el artista" } else { "" }
                );
                return Ok(Some(letra));
            }
        }
    }
    log::info!("«{}» no tiene letra en LRCLib", cancion.titulo);
    Ok(None)
}

/// De los resultados de LRCLib, el mejor: nada instrumental, que dure lo mismo
/// (si se sabe), y la sincronizada antes que la de puro texto
fn elegir(resultados: &[Value], duracion: Option<Duration>) -> Option<Letra> {
    let texto = |resultado: &Value, campo: &str| {
        resultado[campo]
            .as_str()
            .filter(|texto| {
                !texto
                    .trim()
                    .is_empty()
            })
            .map(str::to_owned)
    };
    let diferencia = |resultado: &Value| -> Duration {
        match (duracion, resultado["duration"].as_f64()) {
            (Some(duracion), Some(segundos)) => {
                duracion.abs_diff(Duration::from_secs_f64(segundos.max(0.0)))
            }
            // Sin duración conocida no se puede comparar: cuenta como igual
            _ => Duration::ZERO,
        }
    };

    let mejor = resultados
        .iter()
        .filter(|resultado| resultado["instrumental"] != true)
        .filter(|resultado| {
            texto(resultado, "syncedLyrics").is_some() || texto(resultado, "plainLyrics").is_some()
        })
        .filter(|resultado| diferencia(resultado) <= TOLERANCIA)
        .min_by_key(|resultado| {
            (
                texto(resultado, "syncedLyrics").is_none(),
                diferencia(resultado),
            )
        })?;

    match texto(mejor, "syncedLyrics") {
        Some(lrc) => Some(leer_lrc(&lrc)),
        None => texto(mejor, "plainLyrics").map(|plano| leer_texto(&plano)),
    }
}

// ---- En la caché del disco -----------------------------------------------------

/// {"version": 1, "guardado": …, "letra": null} o con la letra
fn escribir_guardada(letra: Option<&Letra>, ahora: u64) -> String {
    let letra = letra.map(|letra| {
        json!({
            "sincronizada": letra.sincronizada,
            "lineas": letra.lineas.iter().map(|linea| json!({
                "ms": linea.inicio.map(|inicio| inicio.as_millis() as u64),
                "texto": linea.texto,
                // [inicio, fin, texto] de cada palabra
                "palabras": linea.palabras.iter().map(|palabra| json!([
                    palabra.inicio.as_millis() as u64,
                    palabra.fin.as_millis() as u64,
                    palabra.texto,
                ])).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    });
    json!({
        "version": VERSION,
        "guardado": ahora,
        "letra": letra,
    })
    .to_string()
}

/// Lo contrario. `None` si no se entiende, es de otra versión, o es un "sin letra"
/// viejo que conviene volver a buscar: en todos esos casos, como si no estuviera.
fn leer_guardada(texto: &str, ahora: u64) -> Option<Option<Letra>> {
    let valor: Value = serde_json::from_str(texto).ok()?;
    if valor["version"].as_u64()? != VERSION {
        return None;
    }
    let letra = &valor["letra"];
    if letra.is_null() {
        let guardado = valor["guardado"].as_u64()?;
        let sigue_valiendo = ahora.saturating_sub(guardado) < SIN_LETRA_DURA;
        return sigue_valiendo.then_some(None);
    }
    let lineas = letra["lineas"]
        .as_array()?
        .iter()
        .map(|linea| {
            Some(Linea {
                inicio: linea["ms"]
                    .as_u64()
                    .map(Duration::from_millis),
                texto: linea["texto"]
                    .as_str()?
                    .to_owned(),
                palabras: leer_palabras_guardadas(&linea["palabras"])?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Some(Letra {
        lineas,
        sincronizada: letra["sincronizada"].as_bool()?,
    }))
}

/// Las palabras guardadas de una línea (`[inicio, fin, texto]` cada una)
fn leer_palabras_guardadas(valor: &Value) -> Option<Vec<Palabra>> {
    let Some(palabras) = valor.as_array() else {
        return Some(Vec::new());
    };
    palabras
        .iter()
        .map(|palabra| {
            Some(Palabra {
                inicio: Duration::from_millis(palabra[0].as_u64()?),
                fin: Duration::from_millis(palabra[1].as_u64()?),
                texto: palabra[2]
                    .as_str()?
                    .to_owned(),
            })
        })
        .collect()
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::cancion::Origen;

    fn segundos(s: f64) -> Option<Duration> {
        Some(Duration::from_secs_f64(s))
    }

    #[test]
    fn lee_una_letra_lrc() {
        let letra = leer_lrc(
            "[ar:Queen]\n[ti:Bohemian Rhapsody]\n[00:01.33] Is this the real life?\n[00:07.27]Caught in a landslide\n\n[00:15.48]",
        );
        assert!(letra.sincronizada);
        assert_eq!(
            letra.lineas,
            vec![
                Linea {
                    inicio: segundos(1.33),
                    texto: "Is this the real life?".into(),
                    palabras: Vec::new(),
                },
                Linea {
                    inicio: segundos(7.27),
                    texto: "Caught in a landslide".into(),
                    palabras: Vec::new(),
                },
                // Una pausa instrumental: línea vacía
                Linea {
                    inicio: segundos(15.48),
                    texto: String::new(),
                    palabras: Vec::new(),
                },
            ]
        );
    }

    #[test]
    fn una_linea_con_varios_tiempos_se_repite_en_orden() {
        let letra = leer_lrc("[00:30.00][00:10.00]coro\n[00:20.00]verso");
        let textos: Vec<&str> = letra
            .lineas
            .iter()
            .map(|linea| {
                linea
                    .texto
                    .as_str()
            })
            .collect();
        assert_eq!(
            textos,
            vec![
                "coro", "verso", "coro",
            ]
        );
    }

    #[test]
    fn los_tiempos_raros_tambien_se_entienden() {
        assert_eq!(leer_tiempo("01:02.33"), segundos(62.33));
        assert_eq!(leer_tiempo("1:02"), segundos(62.0));
        assert_eq!(leer_tiempo("01:02:500"), segundos(62.5));
        assert_eq!(leer_tiempo("ar:Queen"), None);
        assert_eq!(leer_tiempo("00:75.00"), None);
    }

    #[test]
    fn la_linea_actual_es_la_ultima_que_empezo() {
        let letra = leer_lrc("[00:05.00]uno\n[00:10.00]dos\n[00:20.00]tres");
        assert_eq!(letra.linea_actual(Duration::from_secs(2)), None);
        assert_eq!(letra.linea_actual(Duration::from_secs(5)), Some(0));
        assert_eq!(letra.linea_actual(Duration::from_secs(15)), Some(1));
        assert_eq!(letra.linea_actual(Duration::from_secs(300)), Some(2));
    }

    #[test]
    fn una_letra_sin_tiempos_no_tiene_linea_actual() {
        let letra = leer_texto("uno\ndos");
        assert!(!letra.sincronizada);
        assert_eq!(
            letra
                .lineas
                .len(),
            2
        );
        assert_eq!(letra.linea_actual(Duration::from_secs(5)), None);
    }

    #[test]
    fn se_limpian_los_titulos_de_youtube() {
        assert_eq!(limpiar_titulo("Losers (Official Video)"), "Losers");
        assert_eq!(limpiar_titulo("Canción [MV] 【Lyric Video】"), "Canción");
        // Lo que no es relleno se queda
        assert_eq!(
            limpiar_titulo("Reincarnated as a Sword (Instrumental)"),
            "Reincarnated as a Sword (Instrumental)"
        );
        assert_eq!(
            limpiar_titulo("Algo (feat. Otro) (Official Audio)"),
            "Algo (feat. Otro)"
        );
        assert_eq!(
            limpiar_titulo("[MV] Canción (feat. Otro)"),
            "Canción (feat. Otro)"
        );
        assert_eq!(
            limpiar_titulo("Sin cerrar (official"),
            "Sin cerrar (official"
        );
    }

    #[test]
    fn se_prueba_cada_mitad_de_un_titulo_en_dos_idiomas() {
        assert_eq!(
            titulos_a_probar("エイトビート･バーサーカー - Eight Beat Berserker"),
            vec![
                "エイトビート･バーサーカー - Eight Beat Berserker".to_owned(),
                "エイトビート･バーサーカー".to_owned(),
                "Eight Beat Berserker".to_owned(),
            ]
        );
        assert_eq!(titulos_a_probar("Losers"), vec!["Losers".to_owned()]);
    }

    #[test]
    fn se_limpian_los_artistas_de_youtube() {
        assert_eq!(
            limpiar_artista("岸田教団&THE明星ロケッツ 公式"),
            "岸田教団&THE明星ロケッツ"
        );
        assert_eq!(limpiar_artista("Queen - Topic"), "Queen");
        assert_eq!(limpiar_artista("TaylorSwiftVEVO"), "TaylorSwift");
    }

    #[test]
    fn se_elige_la_sincronizada_que_dura_lo_mismo() {
        let resultados = vec![
            // Dura otra cosa: es otra canción con el mismo nombre
            json!({ "duration": 262.0, "syncedLyrics": "[00:01.00]otra" }),
            // Instrumental: no sirve
            json!({ "duration": 230.0, "instrumental": true, "syncedLyrics": "[00:01.00]nada" }),
            // Solo texto
            json!({ "duration": 230.0, "plainLyrics": "texto" }),
            // Esta
            json!({ "duration": 231.5, "syncedLyrics": "[00:01.00]esta" }),
        ];
        let letra = elegir(&resultados, Some(Duration::from_secs(230))).unwrap();
        assert!(letra.sincronizada);
        assert_eq!(letra.lineas[0].texto, "esta");
    }

    #[test]
    fn sin_ninguna_que_dure_lo_mismo_no_hay_letra() {
        let resultados = vec![json!({ "duration": 262.0, "syncedLyrics": "[00:01.00]otra" })];
        assert!(elegir(&resultados, Some(Duration::from_secs(230))).is_none());
    }

    #[test]
    fn la_letra_guardada_vuelve_igual() {
        let letra = leer_lrc("[00:05.00]uno\n[00:10.00]");
        let texto = escribir_guardada(Some(&letra), 1000);
        assert_eq!(leer_guardada(&texto, 1000), Some(Some(letra)));

        let plana = leer_texto("a\nb");
        let texto = escribir_guardada(Some(&plana), 1000);
        assert_eq!(leer_guardada(&texto, 1000), Some(Some(plana)));
    }

    #[test]
    fn un_sin_letra_viejo_se_vuelve_a_buscar() {
        let texto = escribir_guardada(None, 1000);
        // Recién guardado: sigue sin letra, no hay que preguntar
        assert_eq!(leer_guardada(&texto, 1000 + 60), Some(None));
        // Una semana después: como si no estuviera
        assert_eq!(leer_guardada(&texto, 1000 + SIN_LETRA_DURA), None);
    }

    #[test]
    fn lo_guardado_raro_cuenta_como_que_no_estaba() {
        assert_eq!(leer_guardada("", 0), None);
        assert_eq!(leer_guardada("{basura", 0), None);
        assert_eq!(
            leer_guardada(r#"{"version": 999, "guardado": 0, "letra": null}"#, 0),
            None
        );
    }

    /// Usa internet: `cargo test -- --ignored`. Una canción del álbum de Matías, con el
    /// artista como lo manda YouTube (el canal en japonés), que LRCLib no tiene así.
    #[test]
    #[ignore]
    fn lrclib_tiene_reincarnated_as_a_sword() {
        let cancion = Cancion {
            titulo: "Reincarnated as a Sword".into(),
            artista: "岸田教団&THE明星ロケッツ 公式".into(),
            duracion: Some(Duration::from_secs(224)),
            album: None,
            portada: None,
            artista_id: None,
            entrada: None,
            origen: Origen::YouTube("prueba-letra".into()),
        };
        let letra = buscar_en_lrclib(&cancion)
            .expect("LRCLib no respondió")
            .expect("no encontró la letra");
        assert!(letra.sincronizada);
        assert!(
            letra
                .lineas
                .len()
                > 10
        );
    }
}
