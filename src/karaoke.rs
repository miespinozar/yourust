// Letras palabra por palabra (karaoke de verdad).
//
// LRCLib trae casi siempre los tiempos por línea. Para tenerlos por palabra hay dos
// formatos, y los dos se leen aquí:
// - TTML, el de Apple Music: cada línea es un `<p begin end>` y cada palabra (o sílaba)
//   un `<span begin end>`. Se lee con un lector propio chiquito, sin traer un crate de
//   XML: solo hacen falta esas dos etiquetas, sus tiempos y su texto.
// - LRC "mejorado": "[00:12.00]<00:12.00>Hol<00:12.20>ding <00:12.45>me", donde cada
//   `<tiempo>` dice cuándo empieza lo que sigue.
//
// Vienen de Unison (unison.betterlyrics.org), la base comunitaria de letras de Better
// Lyrics: se le pregunta con un GET simple, sin sesión ni token. No tiene todas las
// canciones, así que si no trae palabras, la letra sale por línea de LRCLib.

use std::time::Duration;

use serde_json::Value;

use crate::cancion::Cancion;
use crate::letras::{Letra, Linea, leer_lrc, leer_texto, limpiar_artista, limpiar_titulo};
use crate::red;

const UNISON: &str = "https://unison.betterlyrics.org/lyrics";

/// Una palabra (o sílaba) de una línea, con cuándo se canta
#[derive(Clone, Debug, PartialEq)]
pub struct Palabra {
    /// Con el espacio que la sigue, si lo hay ("Hol", "ding ")
    pub texto: String,
    pub inicio: Duration,
    pub fin: Duration,
}

/// Cuánto lleva cantado de una línea en `posicion`: hasta qué byte del texto, para
/// pintarlo. Las palabras ya cantadas enteras; la que suena, hasta la letra que va
/// (repartida según el tiempo que lleva).
pub fn cantado_hasta(palabras: &[Palabra], posicion: Duration) -> usize {
    let mut bytes = 0;
    for palabra in palabras {
        if posicion >= palabra.fin {
            bytes += palabra
                .texto
                .len();
            continue;
        }
        if posicion > palabra.inicio {
            let dura = (palabra.fin - palabra.inicio).as_secs_f32();
            let lleva = (posicion - palabra.inicio).as_secs_f32();
            let fraccion = if dura > 0.0 { lleva / dura } else { 1.0 };
            let letras: Vec<(usize, char)> = palabra
                .texto
                .trim_end()
                .char_indices()
                .collect();
            let cuantas = (letras.len() as f32 * fraccion).floor() as usize;
            bytes += letras
                .get(cuantas)
                .map_or(
                    palabra
                        .texto
                        .trim_end()
                        .len(),
                    |(byte, _)| *byte,
                );
        }
        break;
    }
    bytes
}

// ---- TTML ----------------------------------------------------------------------

/// Lee una letra TTML. Las voces de fondo (`ttm:role="x-bg"`) se saltan: se cantan
/// encima de la línea y mezcladas con ella confunden lo que se va pintando.
pub fn leer_ttml(texto: &str) -> Letra {
    let mut lineas = Vec::new();
    let mut resto = texto;
    while let Some(desde) = buscar_etiqueta(resto, "p") {
        resto = &resto[desde..];
        let Some(fin_apertura) = resto.find('>') else {
            break;
        };
        let apertura = &resto[..fin_apertura];
        let Some(cierre) = resto.find("</p>") else {
            break;
        };
        let adentro = &resto[fin_apertura + 1..cierre];
        resto = &resto[cierre + 4..];

        let inicio = atributo(apertura, "begin").and_then(leer_tiempo_ttml);
        let palabras = palabras_de_ttml(adentro);
        let texto = if palabras.is_empty() {
            decodificar(&sin_etiquetas(adentro))
        } else {
            palabras
                .iter()
                .map(|palabra| {
                    palabra
                        .texto
                        .as_str()
                })
                .collect()
        };
        lineas.push(Linea {
            inicio,
            texto: texto
                .trim()
                .to_owned(),
            palabras,
        });
    }
    let sincronizada = lineas
        .iter()
        .any(|linea| {
            linea
                .inicio
                .is_some()
        });
    lineas.sort_by_key(|linea| linea.inicio);
    Letra {
        lineas,
        sincronizada,
    }
}

/// Las palabras de lo de adentro de un `<p>`: cada `<span begin end>`, y el texto
/// suelto entre ellas (los espacios) pegado a la palabra de antes
fn palabras_de_ttml(adentro: &str) -> Vec<Palabra> {
    let mut palabras: Vec<Palabra> = Vec::new();
    let mut resto = adentro;
    loop {
        let Some(desde) = resto.find('<') else {
            pegar_a_la_ultima(&mut palabras, resto);
            break;
        };
        pegar_a_la_ultima(&mut palabras, &resto[..desde]);
        resto = &resto[desde..];
        let Some(fin_etiqueta) = resto.find('>') else {
            break;
        };
        let etiqueta = &resto[..fin_etiqueta];
        resto = &resto[fin_etiqueta + 1..];

        if !etiqueta.starts_with("<span") {
            continue;
        }
        if atributo(etiqueta, "ttm:role").is_some_and(|rol| rol.starts_with("x-bg")) {
            // La voz de fondo entera, con sus spans de adentro, se salta
            resto = saltar_hasta_cerrar(resto, "span");
            continue;
        }
        let (Some(inicio), Some(fin)) = (
            atributo(etiqueta, "begin").and_then(leer_tiempo_ttml),
            atributo(etiqueta, "end").and_then(leer_tiempo_ttml),
        ) else {
            continue;
        };
        let Some(cierre) = resto.find('<') else {
            break;
        };
        let texto = decodificar(&resto[..cierre]);
        resto = &resto[cierre..];
        if !texto.is_empty() {
            palabras.push(Palabra { texto, inicio, fin });
        }
    }
    palabras
}

/// El texto suelto entre palabras (un espacio) va al final de la palabra de antes
fn pegar_a_la_ultima(palabras: &mut [Palabra], suelto: &str) {
    if let Some(ultima) = palabras.last_mut() {
        let suelto = decodificar(suelto);
        if !suelto.is_empty() && !suelto.contains('\n') {
            ultima
                .texto
                .push_str(&suelto);
        } else if suelto.contains(char::is_whitespace) {
            ultima
                .texto
                .push(' ');
        }
    }
}

/// Dónde empieza la próxima `<nombre ` o `<nombre>`
fn buscar_etiqueta(texto: &str, nombre: &str) -> Option<usize> {
    let abre = format!("<{nombre}");
    let mut desde = 0;
    while let Some(encontrada) = texto[desde..].find(&abre) {
        let en = desde + encontrada;
        let siguiente = texto[en + abre.len()..]
            .chars()
            .next();
        if matches!(siguiente, Some(' ' | '>' | '\n' | '\t')) {
            return Some(en);
        }
        desde = en + abre.len();
    }
    None
}

/// Lo que sigue después de cerrar la etiqueta `nombre` que se acaba de abrir (contando
/// las que se abren adentro)
fn saltar_hasta_cerrar<'a>(texto: &'a str, nombre: &str) -> &'a str {
    let (abre, cierra) = (format!("<{nombre}"), format!("</{nombre}>"));
    let mut nivel = 1;
    let mut resto = texto;
    while nivel > 0 {
        let proxima_apertura = resto.find(&abre);
        let Some(proximo_cierre) = resto.find(&cierra) else {
            return "";
        };
        match proxima_apertura {
            Some(apertura) if apertura < proximo_cierre => {
                nivel += 1;
                resto = &resto[apertura + abre.len()..];
            }
            _ => {
                nivel -= 1;
                resto = &resto[proximo_cierre + cierra.len()..];
            }
        }
    }
    resto
}

/// El valor de `nombre="…"` en una etiqueta
fn atributo<'a>(etiqueta: &'a str, nombre: &str) -> Option<&'a str> {
    let buscado = format!(" {nombre}=\"");
    let desde = etiqueta.find(&buscado)? + buscado.len();
    let largo = etiqueta[desde..].find('"')?;
    Some(&etiqueta[desde..desde + largo])
}

/// Saca las etiquetas y deja el texto
fn sin_etiquetas(texto: &str) -> String {
    let mut limpio = String::new();
    let mut adentro = false;
    for letra in texto.chars() {
        match letra {
            '<' => adentro = true,
            '>' => adentro = false,
            _ if !adentro => limpio.push(letra),
            _ => {}
        }
    }
    limpio
}

/// `&apos;`, `&amp;`, `&#39;`… a su letra
fn decodificar(texto: &str) -> String {
    let mut limpio = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(desde) = resto.find('&') {
        limpio.push_str(&resto[..desde]);
        resto = &resto[desde..];
        let Some(fin) = resto
            .find(';')
            .filter(|fin| *fin <= 10)
        else {
            limpio.push('&');
            resto = &resto[1..];
            continue;
        };
        let entidad = &resto[1..fin];
        let letra = match entidad {
            "amp" => Some('&'),
            "apos" => Some('\''),
            "quot" => Some('"'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "nbsp" => Some(' '),
            _ => entidad
                .strip_prefix("#x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| {
                    entidad
                        .strip_prefix('#')
                        .and_then(|numero| {
                            numero
                                .parse()
                                .ok()
                        })
                })
                .and_then(char::from_u32),
        };
        match letra {
            Some(letra) => {
                limpio.push(letra);
                resto = &resto[fin + 1..];
            }
            None => {
                limpio.push('&');
                resto = &resto[1..];
            }
        }
    }
    limpio.push_str(resto);
    limpio
}

/// "14.465", "2:49.480", "1:02:03.5" o "14.465s" → el tiempo
fn leer_tiempo_ttml(texto: &str) -> Option<Duration> {
    let texto = texto
        .trim()
        .trim_end_matches('s');
    let mut segundos = 0.0;
    for parte in texto.split(':') {
        let valor: f64 = parte
            .parse()
            .ok()?;
        segundos = segundos * 60.0 + valor;
    }
    (segundos >= 0.0).then(|| Duration::from_secs_f64(segundos))
}

// ---- LRC mejorado --------------------------------------------------------------

/// Las palabras de una línea LRC con `<tiempos>` por palabra. Cada palabra termina
/// donde empieza la siguiente; la última, en `fin_de_linea` (o un `<tiempo>` final).
/// `None` si la línea no trae tiempos por palabra.
pub fn palabras_de_lrc(texto: &str, fin_de_linea: Duration) -> Option<Vec<Palabra>> {
    if !texto.contains('<') {
        return None;
    }
    let mut marcas: Vec<(Duration, String)> = Vec::new();
    let mut resto = texto;
    while let Some(desde) = resto.find('<') {
        let Some(fin) = resto[desde..].find('>') else {
            break;
        };
        let tiempo = leer_tiempo_ttml(&resto[desde + 1..desde + fin]);
        resto = &resto[desde + fin + 1..];
        let hasta = resto
            .find('<')
            .unwrap_or(resto.len());
        if let Some(tiempo) = tiempo {
            marcas.push((tiempo, resto[..hasta].to_owned()));
        }
    }
    let mut palabras = Vec::new();
    for (numero, (inicio, texto)) in marcas
        .iter()
        .enumerate()
    {
        if texto
            .trim()
            .is_empty()
        {
            continue;
        }
        let fin = marcas
            .get(numero + 1)
            .map_or(fin_de_linea, |(siguiente, _)| *siguiente);
        palabras.push(Palabra {
            texto: texto.clone(),
            inicio: *inicio,
            fin: fin.max(*inicio),
        });
    }
    (!palabras.is_empty()).then_some(palabras)
}

// ---- Unison ----------------------------------------------------------------------

/// La letra de Unison para una canción, si la tiene. Usa internet: en segundo plano.
pub fn buscar_en_unison(cancion: &Cancion) -> anyhow::Result<Option<Letra>> {
    let (Some(video_id), Some(duracion)) = (cancion.video_id(), cancion.duracion) else {
        return Ok(None);
    };
    let titulo = limpiar_titulo(&cancion.titulo);
    let artista = limpiar_artista(&cancion.artista);
    let mut pedido = red::cliente()
        .get(UNISON)
        .header("User-Agent", red::AGENTE)
        .query("v", video_id)
        .query("song", &titulo)
        .query("artist", &artista)
        .query(
            "duration",
            duracion
                .as_secs()
                .to_string(),
        );
    if let Some(album) = &cancion.album {
        pedido = pedido.query("album", album);
    }
    let mut respuesta = match pedido.call() {
        Ok(respuesta) => respuesta,
        // No la tiene
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let valor: Value = respuesta
        .body_mut()
        .read_json()?;
    Ok(leer_unison(&valor["data"]))
}

/// La letra de una respuesta de Unison, según su formato
fn leer_unison(datos: &Value) -> Option<Letra> {
    let texto = datos["lyrics"]
        .as_str()
        .filter(|texto| {
            !texto
                .trim()
                .is_empty()
        })?;
    let letra = match datos["format"].as_str()? {
        "ttml" => leer_ttml(texto),
        "lrc" => leer_lrc(texto),
        "plain" => leer_texto(texto),
        _ => return None,
    };
    (!letra
        .lineas
        .is_empty())
    .then_some(letra)
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    fn ms(milisegundos: u64) -> Duration {
        Duration::from_millis(milisegundos)
    }

    const TTML: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body dur="2:49.480"><div begin="14.465" end="2:49.480"><p begin="14.465" end="15.701" itunes:key="L1"><span begin="14.465" end="14.667">Hol</span><span begin="14.667" end="14.898">ding</span> <span begin="14.898" end="15.115">me</span> <span begin="15.115" end="15.701">back</span></p><p begin="16.437" end="18.192"><span begin="16.437" end="16.940">Gravity&apos;s</span> <span begin="17.179" end="18.192">holding</span><span ttm:role="x-bg"><span begin="17.5" end="18.0">(ooh)</span></span></p><p begin="1:00.5" end="1:02">Sin palabras</p></div></body></tt>"#;

    #[test]
    fn lee_las_palabras_del_ttml() {
        let letra = leer_ttml(TTML);
        assert!(letra.sincronizada);
        assert_eq!(
            letra
                .lineas
                .len(),
            3
        );
        let primera = &letra.lineas[0];
        assert_eq!(primera.inicio, Some(ms(14_465)));
        assert_eq!(primera.texto, "Holding me back");
        let textos: Vec<&str> = primera
            .palabras
            .iter()
            .map(|palabra| {
                palabra
                    .texto
                    .as_str()
            })
            .collect();
        assert_eq!(
            textos,
            [
                "Hol", "ding ", "me ", "back"
            ]
        );
        assert_eq!(primera.palabras[1].inicio, ms(14_667));
        assert_eq!(primera.palabras[1].fin, ms(14_898));
    }

    #[test]
    fn el_ttml_decodifica_y_salta_las_voces_de_fondo() {
        let letra = leer_ttml(TTML);
        assert_eq!(letra.lineas[1].texto, "Gravity's holding");
        assert_eq!(
            letra.lineas[1]
                .palabras
                .len(),
            2
        );
        // Una línea sin spans queda por línea, con su texto
        assert_eq!(letra.lineas[2].texto, "Sin palabras");
        assert_eq!(letra.lineas[2].inicio, Some(ms(60_500)));
        assert!(
            letra.lineas[2]
                .palabras
                .is_empty()
        );
    }

    #[test]
    fn los_tiempos_del_ttml() {
        assert_eq!(leer_tiempo_ttml("14.465"), Some(ms(14_465)));
        assert_eq!(leer_tiempo_ttml("2:49.480"), Some(ms(169_480)));
        assert_eq!(leer_tiempo_ttml("1:02:03.5"), Some(ms(3_723_500)));
        assert_eq!(leer_tiempo_ttml("3.2s"), Some(ms(3_200)));
        assert_eq!(leer_tiempo_ttml("mañana"), None);
    }

    #[test]
    fn las_entidades_se_decodifican() {
        assert_eq!(
            decodificar("don&apos;t &amp; &#233;l &#xE9; &raro"),
            "don't & él é &raro"
        );
    }

    #[test]
    fn lee_las_palabras_del_lrc_mejorado() {
        let palabras = palabras_de_lrc(
            "<00:12.00>Hol<00:12.20>ding <00:12.45>me<00:13.00>",
            ms(14_000),
        )
        .unwrap();
        assert_eq!(
            palabras,
            vec![
                Palabra {
                    texto: "Hol".into(),
                    inicio: ms(12_000),
                    fin: ms(12_200),
                },
                Palabra {
                    texto: "ding ".into(),
                    inicio: ms(12_200),
                    fin: ms(12_450),
                },
                Palabra {
                    texto: "me".into(),
                    inicio: ms(12_450),
                    fin: ms(13_000),
                },
            ]
        );
        assert_eq!(palabras_de_lrc("sin tiempos", ms(1)), None);
    }

    #[test]
    fn lo_cantado_avanza_palabra_por_palabra_y_letra_por_letra() {
        let palabras = vec![
            Palabra {
                texto: "Hola ".into(),
                inicio: ms(1_000),
                fin: ms(2_000),
            },
            Palabra {
                texto: "mundo".into(),
                inicio: ms(2_000),
                fin: ms(3_000),
            },
        ];
        assert_eq!(cantado_hasta(&palabras, ms(500)), 0);
        // A la mitad de "Hola": "Ho"
        assert_eq!(cantado_hasta(&palabras, ms(1_500)), 2);
        // "Hola " entera y nada de "mundo" todavía
        assert_eq!(cantado_hasta(&palabras, ms(2_000)), 5);
        // Todo
        assert_eq!(cantado_hasta(&palabras, ms(5_000)), 10);
    }

    #[test]
    fn la_respuesta_de_unison_segun_su_formato() {
        let ttml = json!({ "format": "ttml", "lyrics": TTML });
        assert!(
            !leer_unison(&ttml)
                .unwrap()
                .lineas[0]
                .palabras
                .is_empty()
        );
        let lrc = json!({ "format": "lrc", "lyrics": "[00:01.00]hola" });
        assert_eq!(
            leer_unison(&lrc)
                .unwrap()
                .lineas[0]
                .texto,
            "hola"
        );
        assert!(leer_unison(&json!({ "format": "raro", "lyrics": "x" })).is_none());
        assert!(leer_unison(&json!({ "format": "ttml", "lyrics": "  " })).is_none());
    }

    #[test]
    #[ignore = "usa internet"]
    fn unison_tiene_as_it_was_palabra_por_palabra() {
        use crate::cancion::Origen;
        let cancion = Cancion {
            titulo: "As It Was".into(),
            artista: "Harry Styles".into(),
            duracion: Some(Duration::from_secs(167)),
            album: None,
            portada: None,
            artista_id: None,
            entrada: None,
            origen: Origen::YouTube("H5v3kku4y6Q".into()),
        };
        let letra = buscar_en_unison(&cancion)
            .unwrap()
            .expect("Unison no la tiene");
        assert!(
            letra
                .lineas
                .iter()
                .any(|linea| !linea
                    .palabras
                    .is_empty())
        );
    }
}
