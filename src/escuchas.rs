// Que lo que suena en yourust cuente en YouTube: así llega al historial de la cuenta, y
// de ahí a "Escuchar de nuevo", a las recomendaciones y al resumen del año.
//
// Se hace como la web de YouTube Music:
// 1. Cuando una canción empieza a sonar (con sesión), se le pide /player como la web.
//    El audio sale de otro lado (ver innertube.rs y premium.rs): esto es solo por las
//    URLs de estadísticas que trae la respuesta (`playbackTracking`).
// 2. Se avisa a la primera URL: "empezó a sonar".
// 3. Mientras suena, se le cuenta a la segunda cuánto se escuchó, en el mismo horario que
//    la web (a los 10, 20 y 30 segundos, y después cada 40), y un último aviso cuando se
//    cambia de canción. Cada aviso cuenta el tramo escuchado desde el anterior: el tiempo
//    en pausa no cuenta, y adelantar empieza un tramo nuevo.
//
// Una canción que se salta antes de sonar no cuenta. Todo corre en un hilo por canción,
// y si algo falla solo queda en el registro: la música sigue igual. Cada aviso usa la
// sesión de ese momento (Google renueva las cookies seguido); si se salió de la cuenta,
// se deja de contar.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::audio::{Estado, Fase};
use crate::azar::Azar;
use crate::sesion::{self, Sesion};
use crate::solver;

/// Cuánto se espera a que la canción empiece a sonar (si tarda más, no se cuenta)
const ESPERA_A_QUE_SUENE: Duration = Duration::from_secs(120);

/// Cada cuánto se mira por dónde va la canción
const CADA_CUANTO: Duration = Duration::from_secs(1);

/// Un salto de más de esto (o hacia atrás) es que se adelantó: empieza un tramo nuevo
const SALTO: f64 = 5.0;

/// Una canción que está sonando y se está contando. Al soltarla (otra canción, o se
/// salió de la cuenta), su hilo manda el último aviso y termina.
pub struct Escucha {
    vigente: Arc<AtomicBool>,
}

impl Drop for Escucha {
    fn drop(&mut self) {
        self.vigente
            .store(false, Ordering::Relaxed);
    }
}

/// Empieza a contar una canción, si hay sesión
pub fn empezar(video_id: &str, estado: Arc<Estado>) -> Option<Escucha> {
    sesion::actual()?;
    let vigente = Arc::new(AtomicBool::new(true));
    let escucha = Escucha {
        vigente: vigente.clone(),
    };
    let video_id = video_id.to_owned();
    let resultado = std::thread::Builder::new()
        .name("escucha".into())
        .spawn(move || contar(&video_id, &estado, &vigente));
    if let Err(error) = resultado {
        log::warn!("no se pudo crear el hilo de la escucha: {error}");
    }
    Some(escucha)
}

fn contar(video_id: &str, estado: &Estado, vigente: &AtomicBool) {
    // Que de verdad empiece a sonar. Se espera un segundo antes de mirar: recién
    // pedida, la fase todavía puede ser la de la canción anterior.
    let pedida = Instant::now();
    loop {
        std::thread::sleep(CADA_CUANTO);
        if !vigente.load(Ordering::Relaxed) || pedida.elapsed() > ESPERA_A_QUE_SUENE {
            return;
        }
        if estado.fase() == Fase::Sonando {
            break;
        }
    }

    let estadisticas = match avisar_que_empezo(video_id) {
        Ok(estadisticas) => estadisticas,
        Err(error) => {
            log::warn!("no se pudo contar la escucha en YouTube: {error:#}");
            return;
        }
    };
    log::info!("escucha contada en YouTube");
    contar_lo_escuchado(&estadisticas, estado, vigente);
}

/// Pide /player como la web y le avisa a YouTube que empezó a sonar
fn avisar_que_empezo(video_id: &str) -> anyhow::Result<Estadisticas> {
    let sesion = &vigente_o_nada()?;
    let reproductor = solver::reproductor()?;
    let respuesta = sesion::reproductor_web(sesion, video_id, reproductor.sts)?;
    let estadisticas = leer_estadisticas(&respuesta, cpn())?;
    sesion::avisar_music(
        sesion,
        &estadisticas.empezo,
        &[
            ("ver", "2"),
            ("c", "WEB_REMIX"),
            ("cpn", &estadisticas.cpn),
        ],
    )?;
    Ok(estadisticas)
}

/// Le cuenta a YouTube cuánto se escucha, hasta que se cambia de canción
fn contar_lo_escuchado(estadisticas: &Estadisticas, estado: &Estado, vigente: &AtomicBool) {
    let empezo = Instant::now();
    let mut horario = Horario::new(estadisticas);
    let posicion = || {
        estado
            .posicion()
            .as_secs_f64()
    };
    // El tramo que falta avisar: desde dónde, y hasta dónde va
    let mut desde = posicion();
    let mut hasta = desde;

    loop {
        std::thread::sleep(CADA_CUANTO);
        let se_fue = !vigente.load(Ordering::Relaxed);
        // Ya sonando otra, la posición es de esa: el tramo queda como iba
        if !se_fue {
            let ahora = posicion();
            if ahora < hasta || ahora > hasta + SALTO {
                desde = ahora;
            }
            hasta = ahora;
        }

        let pasaron = empezo
            .elapsed()
            .as_secs();
        if !se_fue && !horario.toca(pasaron) {
            continue;
        }
        if hasta > desde || se_fue {
            let aviso = avisar_lo_escuchado(
                estadisticas,
                Tramo {
                    desde,
                    hasta,
                    pasaron: empezo
                        .elapsed()
                        .as_secs_f64(),
                    ultimo: se_fue,
                },
            );
            if let Err(error) = aviso {
                log::warn!("no se pudo contar lo escuchado en YouTube: {error:#}");
            }
            desde = hasta;
        }
        if se_fue {
            return;
        }
        horario.siguiente();
    }
}

fn avisar_lo_escuchado(estadisticas: &Estadisticas, tramo: Tramo) -> anyhow::Result<()> {
    let Some(url) = &estadisticas.escuchado else {
        return Ok(());
    };
    let sesion = &vigente_o_nada()?;
    let datos = tramo.datos(&estadisticas.cpn);
    let datos: Vec<(&str, &str)> = datos
        .iter()
        .map(|(clave, valor)| (*clave, valor.as_str()))
        .collect();
    sesion::avisar_music(sesion, url, &datos)
}

/// La sesión de ahora (Google la va renovando, así que no sirve guardar una copia)
fn vigente_o_nada() -> anyhow::Result<Sesion> {
    sesion::actual().ok_or_else(|| anyhow::anyhow!("ya no hay sesión"))
}

// ---- Lo que mandó YouTube --------------------------------------------------------

/// Adónde se avisa, y cuándo
#[derive(Debug, PartialEq)]
struct Estadisticas {
    /// "Empezó a sonar" (`videostatsPlaybackUrl`)
    empezo: String,
    /// "Se escuchó de tal a tal segundo" (`videostatsWatchtimeUrl`), si vino
    escuchado: Option<String>,
    /// El número de esta reproducción (el mismo en todos los avisos)
    cpn: String,
    /// Los segundos de los primeros avisos (10, 20, 30)
    primeros: Vec<u64>,
    /// Y después, cada cuántos segundos
    cada: u64,
}

fn leer_estadisticas(respuesta: &Value, cpn: String) -> anyhow::Result<Estadisticas> {
    let estadisticas = &respuesta["playbackTracking"];
    let empezo = estadisticas["videostatsPlaybackUrl"]["baseUrl"]
        .as_str()
        .ok_or_else(|| {
            anyhow::anyhow!(
                "/player no trajo las estadísticas ({})",
                respuesta["playabilityStatus"]["status"]
                    .as_str()
                    .unwrap_or("?")
            )
        })?;
    Ok(Estadisticas {
        empezo: empezo.to_owned(),
        escuchado: estadisticas["videostatsWatchtimeUrl"]["baseUrl"]
            .as_str()
            .map(str::to_owned),
        cpn,
        primeros: estadisticas["videostatsScheduledFlushWalltimeSeconds"]
            .as_array()
            .map(|segundos| {
                segundos
                    .iter()
                    .filter_map(Value::as_u64)
                    .collect()
            })
            .unwrap_or_default(),
        cada: estadisticas["videostatsDefaultFlushIntervalSeconds"]
            .as_u64()
            .filter(|&cada| cada > 0)
            .unwrap_or(40),
    })
}

/// Cuándo toca el próximo aviso: los primeros, y después uno cada tanto
struct Horario {
    primeros: std::vec::IntoIter<u64>,
    cada: u64,
    proximo: u64,
}

impl Horario {
    fn new(estadisticas: &Estadisticas) -> Self {
        let mut primeros = estadisticas
            .primeros
            .clone()
            .into_iter();
        let proximo = primeros
            .next()
            .unwrap_or(estadisticas.cada);
        Self {
            primeros,
            cada: estadisticas.cada,
            proximo,
        }
    }

    /// Si a los `segundos` de empezar ya toca avisar
    fn toca(&self, segundos: u64) -> bool {
        segundos >= self.proximo
    }

    fn siguiente(&mut self) {
        self.proximo = self
            .primeros
            .next()
            .unwrap_or(self.proximo + self.cada);
    }
}

/// Un tramo escuchado, para avisarlo
struct Tramo {
    /// Desde y hasta qué segundo de la canción
    desde: f64,
    hasta: f64,
    /// Segundos desde que empezó a sonar (pausas incluidas)
    pasaron: f64,
    /// El último aviso: se cambió de canción
    ultimo: bool,
}

impl Tramo {
    /// Lo que se le suma a la URL, como la web
    fn datos(&self, cpn: &str) -> Vec<(&'static str, String)> {
        let hasta = format!("{:.3}", self.hasta);
        let mut datos = vec![
            ("ver", "2".to_owned()),
            ("c", "WEB_REMIX".to_owned()),
            ("cpn", cpn.to_owned()),
            ("cmt", hasta.clone()),
            ("st", format!("{:.3}", self.desde)),
            ("et", hasta),
            ("rt", format!("{:.3}", self.pasaron)),
            (
                "state",
                if self.ultimo { "paused" } else { "playing" }.to_owned(),
            ),
        ];
        if self.ultimo {
            datos.push(("final", "1".to_owned()));
        }
        datos
    }
}

/// El número de una reproducción ("client playback nonce"): 16 letras del alfabeto
/// que usa la web
fn cpn() -> String {
    const ALFABETO: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut azar = Azar::del_reloj();
    (0..16)
        .map(|_| ALFABETO[azar.menor_que(ALFABETO.len())] as char)
        .collect()
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use serde_json::json;

    use super::*;

    fn respuesta() -> Value {
        json!({
            "playabilityStatus": { "status": "OK" },
            "playbackTracking": {
                "videostatsPlaybackUrl": { "baseUrl": "https://s.youtube.com/api/stats/playback?docid=abc" },
                "videostatsWatchtimeUrl": { "baseUrl": "https://s.youtube.com/api/stats/watchtime?docid=abc" },
                "videostatsScheduledFlushWalltimeSeconds": [10, 20, 30],
                "videostatsDefaultFlushIntervalSeconds": 40,
            }
        })
    }

    #[test]
    fn se_leen_las_estadisticas() {
        let estadisticas = leer_estadisticas(&respuesta(), "cpn".into()).unwrap();
        assert_eq!(
            estadisticas,
            Estadisticas {
                empezo: "https://s.youtube.com/api/stats/playback?docid=abc".into(),
                escuchado: Some("https://s.youtube.com/api/stats/watchtime?docid=abc".into()),
                cpn: "cpn".into(),
                primeros: vec![
                    10, 20, 30
                ],
                cada: 40,
            }
        );
    }

    #[test]
    fn sin_estadisticas_dice_por_que() {
        let error = leer_estadisticas(
            &json!({ "playabilityStatus": { "status": "UNPLAYABLE" } }),
            "cpn".into(),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("UNPLAYABLE")
        );
    }

    #[test]
    fn el_horario_es_como_el_de_la_web() {
        let estadisticas = leer_estadisticas(&respuesta(), "cpn".into()).unwrap();
        let mut horario = Horario::new(&estadisticas);
        let mut avisos = Vec::new();
        for segundo in 0..=150 {
            if horario.toca(segundo) {
                avisos.push(segundo);
                horario.siguiente();
            }
        }
        assert_eq!(
            avisos,
            vec![
                10, 20, 30, 70, 110, 150
            ]
        );
    }

    #[test]
    fn sin_horario_avisa_cada_40() {
        let mut sin_horario = respuesta();
        sin_horario["playbackTracking"]
            .as_object_mut()
            .unwrap()
            .retain(|clave, _| clave.starts_with("videostats") && !clave.contains("Seconds"));
        let estadisticas = leer_estadisticas(&sin_horario, "cpn".into()).unwrap();
        let mut horario = Horario::new(&estadisticas);
        assert!(!horario.toca(39));
        assert!(horario.toca(40));
        horario.siguiente();
        assert!(horario.toca(80));
    }

    #[test]
    fn el_ultimo_aviso_dice_que_termino() {
        let tramo = Tramo {
            desde: 30.0,
            hasta: 42.5,
            pasaron: 50.25,
            ultimo: true,
        };
        let datos = tramo.datos("abc");
        let valor = |clave: &str| {
            datos
                .iter()
                .find(|(cual, _)| *cual == clave)
                .map(|(_, valor)| valor.as_str())
        };
        assert_eq!(valor("st"), Some("30.000"));
        assert_eq!(valor("et"), Some("42.500"));
        assert_eq!(valor("cmt"), Some("42.500"));
        assert_eq!(valor("rt"), Some("50.250"));
        assert_eq!(valor("state"), Some("paused"));
        assert_eq!(valor("final"), Some("1"));

        let mientras = Tramo {
            ultimo: false,
            ..tramo
        };
        let datos = mientras.datos("abc");
        assert!(
            datos
                .iter()
                .all(|(clave, _)| *clave != "final")
        );
    }

    #[test]
    fn el_cpn_tiene_16_letras_de_la_web() {
        let cpn = cpn();
        assert_eq!(
            cpn.chars()
                .count(),
            16
        );
        assert!(
            cpn.chars()
                .all(|letra| letra.is_ascii_alphanumeric() || letra == '-' || letra == '_')
        );
    }
}
