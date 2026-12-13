// Colores de la app. Todo color va aquí, y sale del tema elegido (ver `Tema`): el
// oscuro de siempre, uno negro puro (Medianoche) y Teto (rojo y vino, como el esquema
// de KDE de Mati). Se cambia en las opciones y se guarda en los ajustes.
//
// Los botones de la ventana (azul, amarillo y rojo, los de Nimbo) no cambian con el tema.

use std::sync::atomic::{AtomicU8, Ordering};

use gpui::{Rgba, rgb};

// ---- Temas -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tema {
    #[default]
    Oscuro,
    /// Negro puro: en pantallas OLED, los píxeles negros van apagados
    Medianoche,
    Teto,
}

impl Tema {
    pub const TODOS: [Tema; 3] = [
        Tema::Oscuro,
        Tema::Medianoche,
        Tema::Teto,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Tema::Oscuro => "Oscuro",
            Tema::Medianoche => "Medianoche",
            Tema::Teto => "Teto",
        }
    }

    /// Cómo se guarda en los ajustes
    pub fn clave(self) -> &'static str {
        match self {
            Tema::Oscuro => "oscuro",
            Tema::Medianoche => "medianoche",
            Tema::Teto => "teto",
        }
    }

    pub fn desde_clave(clave: &str) -> Self {
        Self::TODOS
            .into_iter()
            .find(|tema| tema.clave() == clave)
            .unwrap_or_default()
    }

    fn paleta(self) -> &'static Paleta {
        match self {
            Tema::Oscuro => &OSCURO,
            Tema::Medianoche => &MEDIANOCHE,
            Tema::Teto => &TETO,
        }
    }
}

/// Los colores de un tema
struct Paleta {
    fondo: u32,
    fondo_barras: u32,
    superficie: u32,
    superficie_hover: u32,
    texto: u32,
    texto_suave: u32,
    acento: u32,
    borde: u32,
}

const OSCURO: Paleta = Paleta {
    fondo: 0x030303,
    fondo_barras: 0x0f0f0f,
    superficie: 0x212121,
    superficie_hover: 0x2e2e2e,
    texto: 0xffffff,
    texto_suave: 0xaaaaaa,
    acento: 0xff4e45,
    borde: 0x272727,
};

const MEDIANOCHE: Paleta = Paleta {
    fondo: 0x000000,
    fondo_barras: 0x000000,
    superficie: 0x161616,
    superficie_hover: 0x222222,
    texto: 0xffffff,
    texto_suave: 0x9a9a9a,
    acento: 0xff4e45,
    borde: 0x1c1c1c,
};

/// Del esquema Teto de KDE (`~/.local/share/color-schemes/Teto.colors`)
const TETO: Paleta = Paleta {
    fondo: 0x0e060a,
    fondo_barras: 0x160a0f,
    superficie: 0x220f18,
    superficie_hover: 0x2e1420,
    texto: 0xf6e9ee,
    texto_suave: 0xaa8496,
    acento: 0xe0223f,
    borde: 0x3a1a28,
};

/// El tema que se usa (uno para toda la app)
static ACTUAL: AtomicU8 = AtomicU8::new(0);

pub fn tema() -> Tema {
    Tema::TODOS
        .get(ACTUAL.load(Ordering::Relaxed) as usize)
        .copied()
        .unwrap_or_default()
}

pub fn poner_tema(tema: Tema) {
    let numero = Tema::TODOS
        .iter()
        .position(|otro| *otro == tema)
        .unwrap_or(0);
    ACTUAL.store(numero as u8, Ordering::Relaxed);
}

fn paleta() -> &'static Paleta {
    tema().paleta()
}

// ---- Fuente ------------------------------------------------------------------

/// Fuente de toda la app. Noto Sans viene con KDE; más adelante se puede
/// incluir Inter dentro de la app, como hace ytm-rs.
pub const FUENTE: &str = "Noto Sans";

// ---- Fondos ------------------------------------------------------------------

/// Fondo general de la ventana
pub fn fondo() -> Rgba {
    rgb(paleta().fondo)
}

/// Barra lateral y barra del reproductor
pub fn fondo_barras() -> Rgba {
    rgb(paleta().fondo_barras)
}

/// Tarjetas, portadas sin imagen y botones
pub fn superficie() -> Rgba {
    rgb(paleta().superficie)
}

/// Superficie al pasar el mouse
pub fn superficie_hover() -> Rgba {
    rgb(paleta().superficie_hover)
}

// ---- Texto -------------------------------------------------------------------

pub fn texto() -> Rgba {
    rgb(paleta().texto)
}

/// Texto secundario: artistas, subtítulos, etc.
pub fn texto_suave() -> Rgba {
    rgb(paleta().texto_suave)
}

// ---- Acento y bordes ---------------------------------------------------------

/// El color que resalta (rojo anaranjado en el oscuro)
pub fn acento() -> Rgba {
    rgb(paleta().acento)
}

pub fn borde() -> Rgba {
    rgb(paleta().borde)
}

// ---- Botones de la ventana (los mismos colores de Nimbo) ---------------------

pub fn boton_minimizar() -> Rgba {
    rgb(0x3b82f6)
}

pub fn boton_maximizar() -> Rgba {
    rgb(0xeab308)
}

/// El amarillo necesita un ícono oscuro para que se lea bien
pub fn icono_sobre_amarillo() -> Rgba {
    rgb(0x2b2100)
}

pub fn boton_cerrar() -> Rgba {
    rgb(0xef4444)
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_tema_se_guarda_y_se_lee_igual() {
        for tema in Tema::TODOS {
            assert_eq!(Tema::desde_clave(tema.clave()), tema);
        }
        // Uno que no existe queda en el de siempre
        assert_eq!(Tema::desde_clave("arcoiris"), Tema::Oscuro);
    }
}
