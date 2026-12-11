// Vista principal: arma la ventana con sus tres partes
// (barra lateral, contenido y reproductor) y guarda en qué página estamos.

use gpui::{Context, IntoElement, Render, Window, div, prelude::*};

use crate::iconos::Icono;
use crate::tema;
use crate::vistas::{barra_lateral, barra_reproductor, barra_titulo, contenido, marco};

// ---- Páginas -----------------------------------------------------------------

/// Las páginas a las que se llega desde la barra lateral
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pagina {
    Inicio,
    Explorar,
    Biblioteca,
}

impl Pagina {
    pub const TODAS: [Pagina; 3] = [
        Pagina::Inicio,
        Pagina::Explorar,
        Pagina::Biblioteca,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Pagina::Inicio => "Inicio",
            Pagina::Explorar => "Explorar",
            Pagina::Biblioteca => "Biblioteca",
        }
    }

    pub fn icono(self) -> Icono {
        match self {
            Pagina::Inicio => Icono::Inicio,
            Pagina::Explorar => Icono::Explorar,
            Pagina::Biblioteca => Icono::Biblioteca,
        }
    }
}

// ---- Estado de la app --------------------------------------------------------

pub struct Yourust {
    pub pagina: Pagina,
}

impl Yourust {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Redibuja al cambiar el tamaño de la ventana, para que el botón
        // de maximizar muestre el ícono correcto (maximizar o restaurar)
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();

        Self {
            pagina: Pagina::Inicio,
        }
    }

    /// Cambia de página y pide redibujar
    pub fn ir_a(&mut self, pagina: Pagina, cx: &mut Context<Self>) {
        self.pagina = pagina;
        cx.notify();
    }
}

// ---- Dibujo ------------------------------------------------------------------

impl Render for Yourust {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = div()
            // Ventana completa, en columna: barra de título, cuerpo y reproductor
            .size_full()
            .flex()
            .flex_col()
            // Colores y fuente
            .bg(tema::fondo())
            .text_color(tema::texto())
            .font_family(tema::FUENTE)
            // Barra de título propia
            .child(barra_titulo::dibujar(window.is_maximized()))
            // Cuerpo: barra lateral + contenido
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .min_h_0()
                    .child(barra_lateral::dibujar(self, cx))
                    .child(contenido::dibujar(self)),
            )
            // Reproductor
            .child(barra_reproductor::dibujar());

        // Esquinas, sombra y bordes para cambiar el tamaño
        marco::envolver(window, app)
    }
}
