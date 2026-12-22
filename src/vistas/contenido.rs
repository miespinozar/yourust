// Contenido de la página actual. En Inicio van los chips de ánimos, la cola y, con
// sesión, los carruseles de la cuenta; en Buscar la búsqueda; en Biblioteca la de la
// cuenta.
// En Explorar, los estrenos, rankings y ánimos de YouTube Music.
// El Inicio sin sesión todavía es de mentira, para ver cómo queda el diseño.

use gpui::{Context, ElementId, FontWeight, IntoElement, div, prelude::*};

use crate::app::{Pagina, Yourust};
use crate::tema;
use crate::vistas::{biblioteca, buscar, cola, explorar, historial};

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("contenido")
        // Ocupa el resto del ancho (y nunca más: sin `min_w_0`, un título largo la
        // ensanchaba más que la ventana) y hace scroll si no cabe
        .flex_1()
        .min_w_0()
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
        // En Inicio, arriba los chips de ánimos (abren su página, como en Explorar)
        .when(
            app.pagina == Pagina::Inicio
                && !app
                    .animos_del_inicio
                    .is_empty(),
            |contenido| contenido.child(chips_de_animos(app, cx)),
        )
        // Después la cola (si hay algo en ella)
        .when(
            app.pagina == Pagina::Inicio
                && !app
                    .cola
                    .canciones
                    .is_empty(),
            |contenido| contenido.child(cola::dibujar(app, cx)),
        )
        // En Buscar, la caja y los resultados
        .when(app.pagina == Pagina::Buscar, |contenido| {
            contenido.child(buscar::dibujar(app, cx))
        })
        // En Biblioteca, la de la cuenta
        .when(app.pagina == Pagina::Biblioteca, |contenido| {
            contenido.child(biblioteca::dibujar(app, cx))
        })
        // Explorar, y la página de un ánimo o género
        .when(app.pagina == Pagina::Explorar, |contenido| {
            contenido.child(explorar::dibujar(app, cx))
        })
        .when(app.pagina == Pagina::Animo, |contenido| {
            contenido.child(explorar::dibujar_animo(app, cx))
        })
        // El historial, que se abre desde la Biblioteca
        .when(app.pagina == Pagina::Historial, |contenido| {
            contenido.child(historial::dibujar(app, cx))
        })
        // En Inicio con sesión, los carruseles de la cuenta en vez de los de mentira
        .when_some(
            (app.pagina == Pagina::Inicio)
                .then(|| biblioteca::estantes_del_inicio(app, cx))
                .flatten(),
            |contenido, estantes| contenido.child(estantes),
        )
        // Secciones de mentira según la página
        .children(match app.pagina {
            Pagina::Inicio if biblioteca::estantes_del_inicio(app, cx).is_none() => vec![
                seccion("Escuchar de nuevo"),
                seccion("Selección rápida"),
                seccion("Tus mixes"),
            ],
            Pagina::Inicio => vec![],
            Pagina::Buscar
            | Pagina::AhoraSuena
            | Pagina::Artista
            | Pagina::Playlist
            | Pagina::Explorar
            | Pagina::Animo
            | Pagina::Historial
            | Pagina::Podcast => vec![],
            Pagina::Biblioteca => vec![],
        })
}

/// Los chips de ánimos de arriba del inicio ("Relajarse", "Energía"…), con un puntito
/// de su color. Bajan de línea si no caben.
fn chips_de_animos(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .children(
            app.animos_del_inicio
                .iter()
                .enumerate()
                .map(|(indice, animo)| {
                    let params = animo
                        .params
                        .clone();
                    div()
                        .id(ElementId::named_usize("chip-animo", indice))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .bg(tema::superficie())
                        .border_1()
                        .border_color(tema::borde())
                        .text_sm()
                        .hover(|estilo| estilo.bg(tema::superficie_hover()))
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, _, _, cx| app.abrir_animo(&params, cx)))
                        .child(
                            div()
                                .size(tema::z(8.0))
                                .rounded_full()
                                .bg(explorar::color_de(animo.color)),
                        )
                        .child(
                            animo
                                .titulo
                                .clone(),
                        )
                }),
        )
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
        .w(tema::z(160.0))
        .flex()
        .flex_col()
        .gap_2()
        // Portada (todavía sin imagen)
        .child(
            div()
                .size(tema::z(160.0))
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
