// Las preferencias que se recuerdan al volver a abrir la app: repetir, aleatorio y
// saltar el silencio del final. Van en ~/.config/yourust/ajustes.json.
//
// Como en la caché, un archivo que no se entiende (o al que le falta algo) no rompe
// nada: lo que no se pudo leer queda como viene de fábrica.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::cola::Repetir;

/// Dónde se guardan (para probar sin tocar los de verdad: `YOURUST_AJUSTES=<archivo>`)
fn archivo() -> Option<PathBuf> {
    if let Some(otro) = std::env::var_os("YOURUST_AJUSTES") {
        return Some(PathBuf::from(otro));
    }
    let carpetas = directories::ProjectDirs::from("cl", "mati", "yourust")?;
    Some(
        carpetas
            .config_dir()
            .join("ajustes.json"),
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ajustes {
    pub repetir: Repetir,
    pub aleatorio: bool,
    pub saltar_silencios: bool,
}

impl Ajustes {
    /// Los guardados, o los de fábrica si no hay (o no se entienden)
    pub fn cargar() -> Self {
        archivo()
            .and_then(|ruta| std::fs::read_to_string(ruta).ok())
            .and_then(|texto| serde_json::from_str::<Value>(&texto).ok())
            .map(|valor| Self::leer(&valor))
            .unwrap_or_default()
    }

    /// Los guarda. Si no se puede, solo queda en el registro: no es grave.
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
            log::warn!("no se pudieron guardar los ajustes: {error}");
        }
    }

    fn leer(valor: &Value) -> Self {
        let de_fabrica = Self::default();
        Self {
            repetir: match valor["repetir"].as_str() {
                Some("todas") => Repetir::Todas,
                Some("una") => Repetir::Una,
                _ => Repetir::No,
            },
            aleatorio: valor["aleatorio"]
                .as_bool()
                .unwrap_or(de_fabrica.aleatorio),
            saltar_silencios: valor["saltar_silencios"]
                .as_bool()
                .unwrap_or(de_fabrica.saltar_silencios),
        }
    }

    fn escribir(&self) -> Value {
        let repetir = match self.repetir {
            Repetir::No => "no",
            Repetir::Todas => "todas",
            Repetir::Una => "una",
        };
        json!({
            "repetir": repetir,
            "aleatorio": self.aleatorio,
            "saltar_silencios": self.saltar_silencios,
        })
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_guardan_y_se_leen_igual() {
        let ajustes = Ajustes {
            repetir: Repetir::Una,
            aleatorio: true,
            saltar_silencios: true,
        };
        assert_eq!(Ajustes::leer(&ajustes.escribir()), ajustes);
    }

    #[test]
    fn lo_que_falta_o_no_se_entiende_queda_de_fabrica() {
        let leidos = Ajustes::leer(&json!({ "repetir": "a veces", "aleatorio": "sí" }));
        assert_eq!(leidos, Ajustes::default());
    }
}
