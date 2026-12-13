// Contenido de la página actual. En Inicio va la cola de verdad y en Buscar
// la búsqueda;
// lo demás son datos de mentira, para ver cómo queda el diseño
// antes de conectarlo a YouTube Music.

use gpui::{Context, FontWeight, IntoElement, div, prelude::*, px};

use crate::app::{Pagina, Yourust};
use crate::tema;
use crate::vistas::{buscar, cola};

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("contenido")
        // Ocupa el resto del ancho y hace scroll si no cabe
        .flex_1()
        .h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_8()
        .p_8()
        // Título de la página
        .child(
            div()
                .text_3xl()
                .font_weight(FontWeight::BOLD)
                .child(
                    app.pagina
                        .nombre(),
                ),
        )
        // En Inicio, primero la cola
        .when(app.pagina == Pagina::Inicio, |contenido| {
            contenido.child(cola::dibujar(app, cx))
        })
        // En Buscar, la caja y los resultados
        .when(app.pagina == Pagina::Buscar, |contenido| {
            contenido.child(buscar::dibujar(app, cx))
        })
        // Secciones según la página
        .children(match app.pagina {
            Pagina::Inicio => vec![
                seccion("Escuchar de nuevo"),
                seccion("Selección rápida"),
                seccion("Tus mixes"),
            ],
            Pagina::Buscar | Pagina::AhoraSuena => vec![],
            Pagina::Explorar => vec![
                seccion("Nuevos lanzamientos"),
                seccion("Rankings"),
            ],
            Pagina::Biblioteca => {
                vec![
                    seccion("Canciones que te gustan"),
                    seccion("Tus playlists"),
                ]
            }
        })
}

/// Una sección con su título y una fila de tarjetas
fn seccion(titulo: &'static str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_4()
        // Título de la sección
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(titulo),
        )
        // Fila de tarjetas
        .child(
            div()
                .flex()
                .flex_row()
                .gap_4()
                .children((1..=5).map(tarjeta)),
        )
}

/// Tarjeta de un álbum o playlist: portada cuadrada y dos líneas de texto
fn tarjeta(numero: usize) -> impl IntoElement {
    div()
        .w(px(160.0))
        .flex()
        .flex_col()
        .gap_2()
        // Portada (todavía sin imagen)
        .child(
            div()
                .size(px(160.0))
                .rounded_lg()
                .bg(tema::superficie()),
        )
        // Título
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("Álbum de ejemplo {numero}")),
        )
        // Artista
        .child(
            div()
                .truncate()
                .text_sm()
                .text_color(tema::texto_suave())
                .child("Artista"),
        )
}
