// Seguir donde quedaste: los episodios de podcast (y cualquier cosa larga, como un mix
// de una hora) se retoman donde se dejaron. Se sabe que algo es largo por su duración,
// porque los episodios llegan por muchos lados (la búsqueda, el inicio, una playlist)
// y no siempre vienen marcados. Igual que ytm-rs.
//
// Se guarda en ~/.config/yourust/reanudar.json: el video y el segundo, los más viejos
// primero. No es grave perderlo, así que si no se entiende se parte de cero.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

/// Desde este largo, algo es para volver a él en vez de escucharlo de una vez
pub const LARGO: Duration = Duration::from_secs(20 * 60);

/// Menos que esto no vale la pena retomarlo, y a menos que esto del final se toma
/// como terminado (la próxima vez parte del principio)
const MARGEN: Duration = Duration::from_secs(60);

/// Cuántos se recuerdan; al pasarse, se olvida el que se dejó hace más tiempo
const GUARDADOS: usize = 200;

/// Dónde quedó cada cosa larga, en segundos, la que se dejó hace más tiempo primero
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Puntos(Vec<(String, u64)>);

impl Puntos {
    /// `video_id`, que dura `duracion`, va en `en`. En su primer minuto (se saltó, o
    /// recién parte) no se anota nada: vale donde quedó antes. Cerca del final se
    /// olvida, para que la próxima vez parta del principio.
    pub fn anotar(&mut self, video_id: &str, en: Duration, duracion: Duration) {
        if en < MARGEN {
            return;
        }
        self.olvidar(video_id);
        if duracion >= LARGO && en + MARGEN < duracion {
            self.0
                .push((video_id.to_owned(), en.as_secs()));
            if self
                .0
                .len()
                > GUARDADOS
            {
                self.0
                    .remove(0);
            }
        }
    }

    pub fn olvidar(&mut self, video_id: &str) {
        self.0
            .retain(|(id, _)| id != video_id);
    }

    /// Dónde retomar `video_id`, si quedó a medias
    pub fn en(&self, video_id: &str) -> Option<Duration> {
        self.0
            .iter()
            .find(|(id, _)| id == video_id)
            .map(|&(_, en)| Duration::from_secs(en))
    }

    // ---- En disco ----

    /// Los guardados, o ninguno si no hay (o no se entienden)
    pub fn cargar() -> Self {
        archivo()
            .and_then(|ruta| std::fs::read_to_string(ruta).ok())
            .and_then(|texto| serde_json::from_str::<Value>(&texto).ok())
            .map(|valor| Self::leer(&valor))
            .unwrap_or_default()
    }

    /// Los guarda. Si no se puede, solo queda en el registro.
    pub fn guardar(&self) {
        let Some(ruta) = archivo() else {
            return;
        };
        let resultado = ruta
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                std::fs::write(
                    &ruta,
                    self.escribir()
                        .to_string(),
                )
            });
        if let Err(error) = resultado {
            log::warn!("no se pudo guardar dónde quedaron los episodios: {error}");
        }
    }

    fn leer(valor: &Value) -> Self {
        Self(
            valor
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|par| {
                    Some((
                        par[0]
                            .as_str()?
                            .to_owned(),
                        par[1].as_u64()?,
                    ))
                })
                .collect(),
        )
    }

    fn escribir(&self) -> Value {
        json!(self.0)
    }
}

/// Dónde se guarda (para probar sin tocar el de verdad: `YOURUST_REANUDAR=<archivo>`)
fn archivo() -> Option<PathBuf> {
    if let Some(otro) = std::env::var_os("YOURUST_REANUDAR") {
        return Some(PathBuf::from(otro));
    }
    let carpetas = directories::ProjectDirs::from("cl", "mati", "yourust")?;
    Some(
        carpetas
            .config_dir()
            .join("reanudar.json"),
    )
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    fn min(minutos: u64) -> Duration {
        Duration::from_secs(minutos * 60)
    }

    #[test]
    fn un_episodio_largo_se_retoma_donde_quedo() {
        let mut puntos = Puntos::default();
        puntos.anotar("ep", min(34), min(120));
        assert_eq!(puntos.en("ep"), Some(min(34)));
        // Más adelante: vale el último
        puntos.anotar("ep", min(50), min(120));
        assert_eq!(puntos.en("ep"), Some(min(50)));
    }

    #[test]
    fn una_cancion_corta_no_se_retoma() {
        let mut puntos = Puntos::default();
        puntos.anotar("cancion", min(2), min(4));
        assert_eq!(puntos.en("cancion"), None);
    }

    #[test]
    fn en_el_primer_minuto_vale_donde_quedo_antes() {
        let mut puntos = Puntos::default();
        puntos.anotar("ep", min(34), min(120));
        // Se volvió a abrir y recién parte (o se saltó al principio): no se pierde
        puntos.anotar("ep", Duration::from_secs(10), min(120));
        assert_eq!(puntos.en("ep"), Some(min(34)));
    }

    #[test]
    fn cerca_del_final_se_olvida() {
        let mut puntos = Puntos::default();
        puntos.anotar("ep", min(34), min(120));
        puntos.anotar("ep", min(119) + Duration::from_secs(30), min(120));
        assert_eq!(puntos.en("ep"), None);
    }

    #[test]
    fn se_recuerdan_los_ultimos() {
        let mut puntos = Puntos::default();
        for numero in 0..=GUARDADOS {
            puntos.anotar(&numero.to_string(), min(5), min(60));
        }
        assert_eq!(puntos.en("0"), None, "el más viejo se olvida");
        assert_eq!(puntos.en(&GUARDADOS.to_string()), Some(min(5)));
    }

    #[test]
    fn se_guardan_y_se_leen_igual() {
        let mut puntos = Puntos::default();
        puntos.anotar("uno", min(30), min(90));
        puntos.anotar("dos", min(5), min(25));
        assert_eq!(Puntos::leer(&puntos.escribir()), puntos);
        // Lo que no se entiende no rompe nada
        assert_eq!(Puntos::leer(&json!({ "uno": 3 })), Puntos::default());
        assert_eq!(
            Puntos::leer(&json!([
                [
                    "uno", "tres"
                ],
                [
                    "dos", 300
                ]
            ])),
            Puntos(vec![("dos".into(), 300)])
        );
    }
}
