// Colores de la app, inspirados en el modo oscuro de ytm-rs.
// Todo color nuevo va aquí, así después es fácil armar temas (Teto, claro…).

use gpui::{Rgba, rgb};

// ---- Fuente ------------------------------------------------------------------

/// Fuente de toda la app. Noto Sans viene con KDE; más adelante se puede
/// incluir Inter dentro de la app, como hace ytm-rs.
pub const FUENTE: &str = "Noto Sans";

// ---- Fondos ------------------------------------------------------------------

/// Fondo general de la ventana
pub fn fondo() -> Rgba {
    rgb(0x030303)
}

/// Barra lateral y barra del reproductor
pub fn fondo_barras() -> Rgba {
    rgb(0x0f0f0f)
}

/// Tarjetas, portadas sin imagen y botones
pub fn superficie() -> Rgba {
    rgb(0x212121)
}

/// Superficie al pasar el mouse
pub fn superficie_hover() -> Rgba {
    rgb(0x2e2e2e)
}

// ---- Texto -------------------------------------------------------------------

pub fn texto() -> Rgba {
    rgb(0xffffff)
}

/// Texto secundario: artistas, subtítulos, etc.
pub fn texto_suave() -> Rgba {
    rgb(0xaaaaaa)
}

// ---- Acento y bordes ---------------------------------------------------------

/// Rojo anaranjado de ytm-rs
pub fn acento() -> Rgba {
    rgb(0xff4e45)
}

pub fn borde() -> Rgba {
    rgb(0x272727)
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
