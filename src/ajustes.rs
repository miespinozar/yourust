// Las preferencias que se recuerdan al volver a abrir la app: repetir, aleatorio (y si
// es inteligente),
// saltar el silencio del final, la velocidad y el tono, el crossfade, el ecualizador,
// el tema y si la X manda la app a la bandeja. Van en ~/.config/yourust/ajustes.json.
//
// Como en la caché, un archivo que no se entiende (o al que le falta algo) no rompe
// nada: lo que no se pudo leer queda como viene de fábrica.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::carpetas;
use crate::cola::Repetir;
use crate::tema;

/// Dónde se guardan (para probar sin tocar los de verdad: `YOURUST_AJUSTES=<archivo>`)
fn archivo() -> Option<PathBuf> {
    carpetas::archivo_de_config("ajustes.json", "YOURUST_AJUSTES")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ajustes {
    pub repetir: Repetir,
    pub aleatorio: bool,
    /// Con el aleatorio, meter canciones parecidas a la cola (ver app/reproduccion.rs)
    pub aleatorio_inteligente: bool,
    /// Cuando se acaba la cola, seguir con la radio de la última (ver app/reproduccion.rs)
    pub autoplay: bool,
    pub saltar_silencios: bool,
    pub velocidad: f32,
    pub mantener_tono: bool,
    pub semitonos: i32,
    /// Segundos (0: apagado)
    pub crossfade_s: u32,
    /// Las barras del ecualizador, en dB
    pub ecualizador: [f32; 10],
    /// La clave del tema (ver tema.rs)
    pub tema: String,
    /// Un acento propio encima del tema, si se eligió uno
    pub acento_propio: Option<u32>,
    /// Una fuente elegida encima del tema
    pub fuente: Option<String>,
    /// Un efecto de la letra elegido encima del tema (su clave)
    pub efecto_letra: Option<String>,
    /// El zoom, en porcentaje
    pub zoom: u32,
    /// El fondo de la ventana como vidrio (`None`: sólido)
    pub vidrio: Option<tema::Vidrio>,
    /// El fondo de la ventana con Mica, en Windows 11 (va en vez del vidrio)
    pub mica: Option<tema::Mica>,
    /// Claro, oscuro o como el sistema
    pub modo: tema::Modo,
    /// Que la X esconda la ventana en la bandeja en vez de cerrar la app
    pub cerrar_a_la_bandeja: bool,
    /// La barra lateral recogida: solo los íconos (el ☰ la abre y la cierra)
    pub barra_lateral_chica: bool,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self {
            repetir: Repetir::No,
            aleatorio: false,
            aleatorio_inteligente: false,
            autoplay: true,
            saltar_silencios: false,
            velocidad: 1.0,
            mantener_tono: true,
            semitonos: 0,
            crossfade_s: 0,
            ecualizador: [0.0; 10],
            tema: tema::POR_DEFECTO.to_owned(),
            acento_propio: None,
            fuente: None,
            efecto_letra: None,
            zoom: 100,
            vidrio: None,
            mica: None,
            modo: tema::Modo::Oscuro,
            cerrar_a_la_bandeja: true,
            barra_lateral_chica: false,
        }
    }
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
            aleatorio_inteligente: valor["aleatorio_inteligente"]
                .as_bool()
                .unwrap_or(de_fabrica.aleatorio_inteligente),
            autoplay: valor["autoplay"]
                .as_bool()
                .unwrap_or(de_fabrica.autoplay),
            saltar_silencios: valor["saltar_silencios"]
                .as_bool()
                .unwrap_or(de_fabrica.saltar_silencios),
            velocidad: valor["velocidad"]
                .as_f64()
                .map_or(de_fabrica.velocidad, |velocidad| velocidad as f32),
            mantener_tono: valor["mantener_tono"]
                .as_bool()
                .unwrap_or(de_fabrica.mantener_tono),
            semitonos: valor["semitonos"]
                .as_i64()
                .map_or(de_fabrica.semitonos, |semitonos| semitonos as i32),
            crossfade_s: valor["crossfade_s"]
                .as_u64()
                .map_or(de_fabrica.crossfade_s, |segundos| segundos.min(12) as u32),
            ecualizador: leer_ecualizador(&valor["ecualizador"]).unwrap_or(de_fabrica.ecualizador),
            tema: valor["tema"]
                .as_str()
                .map_or(de_fabrica.tema, str::to_owned),
            acento_propio: valor["acento_propio"]
                .as_str()
                .and_then(tema::leer_hex),
            fuente: valor["fuente"]
                .as_str()
                .map(str::to_owned),
            efecto_letra: valor["efecto_letra"]
                .as_str()
                .map(str::to_owned),
            zoom: valor["zoom"]
                .as_u64()
                .map_or(de_fabrica.zoom, |zoom| zoom as u32),
            vidrio: valor["vidrio"]
                .as_str()
                .and_then(tema::Vidrio::desde_clave),
            mica: valor["mica"]
                .as_str()
                .and_then(tema::Mica::desde_clave),
            modo: valor["modo"]
                .as_str()
                .and_then(tema::Modo::desde_clave)
                .unwrap_or(de_fabrica.modo),
            cerrar_a_la_bandeja: valor["cerrar_a_la_bandeja"]
                .as_bool()
                .unwrap_or(de_fabrica.cerrar_a_la_bandeja),
            barra_lateral_chica: valor["barra_lateral_chica"]
                .as_bool()
                .unwrap_or(de_fabrica.barra_lateral_chica),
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
            "aleatorio_inteligente": self.aleatorio_inteligente,
            "autoplay": self.autoplay,
            "saltar_silencios": self.saltar_silencios,
            "velocidad": self.velocidad,
            "mantener_tono": self.mantener_tono,
            "semitonos": self.semitonos,
            "crossfade_s": self.crossfade_s,
            "ecualizador": self.ecualizador,
            "tema": self.tema,
            "acento_propio": self.acento_propio.map(tema::escribir_hex),
            "fuente": self.fuente,
            "efecto_letra": self.efecto_letra,
            "zoom": self.zoom,
            "vidrio": self.vidrio.map(tema::Vidrio::clave),
            "mica": self.mica.map(tema::Mica::clave),
            "modo": self.modo.clave(),
            "cerrar_a_la_bandeja": self.cerrar_a_la_bandeja,
            "barra_lateral_chica": self.barra_lateral_chica,
        })
    }
}

/// Las 10 barras del ecualizador, si están las 10 y son números
fn leer_ecualizador(valor: &Value) -> Option<[f32; 10]> {
    let barras = valor.as_array()?;
    if barras.len() != 10 {
        return None;
    }
    let mut leidas = [0.0; 10];
    for (barra, valor) in leidas
        .iter_mut()
        .zip(barras)
    {
        *barra = valor.as_f64()? as f32;
    }
    Some(leidas)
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
            aleatorio_inteligente: true,
            autoplay: false,
            saltar_silencios: true,
            velocidad: 1.25,
            mantener_tono: false,
            semitonos: -2,
            crossfade_s: 6,
            ecualizador: [
                1.0, 2.0, 3.0, 0.0, -1.5, 0.0, 0.0, 4.0, 5.0, 6.0,
            ],
            tema: "teto".into(),
            acento_propio: Some(0x38bdf8),
            fuente: Some("Hack".into()),
            efecto_letra: Some("brillo".into()),
            zoom: 125,
            vidrio: Some(tema::Vidrio::Medio),
            mica: Some(tema::Mica::Alternativo),
            modo: tema::Modo::Sistema,
            cerrar_a_la_bandeja: false,
            barra_lateral_chica: true,
        };
        assert_eq!(Ajustes::leer(&ajustes.escribir()), ajustes);
    }

    #[test]
    fn lo_que_falta_o_no_se_entiende_queda_de_fabrica() {
        let leidos = Ajustes::leer(&json!({ "repetir": "a veces", "aleatorio": "sí" }));
        assert_eq!(leidos, Ajustes::default());
    }
}
