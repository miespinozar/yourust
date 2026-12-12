// La cola en la página de Inicio: el nombre del álbum y sus canciones.
// La que suena queda en rojo; un clic en cualquiera la hace sonar.

use gpui::{Context, FontWeight, IntoElement, div, prelude::*, px};

use crate::app::Yourust;
use crate::audio::Fase;
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::barra_reproductor::formatear_tiempo;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let titulo = app
        .cola
        .titulo
        .clone()
        .unwrap_or_else(|| "En cola".into());
    let sonando = matches!(
        app.audio
            .estado
            .fase(),
        Fase::Sonando | Fase::Cargando
    );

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
        // Una fila por canción
        .child(
            div()
                .flex()
                .flex_col()
                .children(
                    app.cola
                        .canciones
                        .iter()
                        .enumerate()
                        .map(|(indice, cancion)| {
                            let es_la_actual = indice
                                == app
                                    .cola
                                    .actual;
                            fila(indice, cancion, es_la_actual, es_la_actual && sonando, cx)
                        }),
                ),
        )
}

/// Una canción: número (o el parlante si suena), título, artista y duración
fn fila(
    indice: usize,
    cancion: &Cancion,
    es_la_actual: bool,
    suena: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let color_titulo = if es_la_actual {
        tema::acento()
    } else {
        tema::texto()
    };

    div()
        .id(("cancion-de-la-cola", indice))
        // Tamaño y orden: número | textos | duración
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        // Fondo: marcado si es la actual, y al pasar el mouse
        .when(es_la_actual, |fila| fila.bg(tema::superficie()))
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        // Al hacer clic, suena esta
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_numero(indice, cx)))
        // Número, o el parlante si es la que suena
        .child(
            div()
                .w(px(24.0))
                .flex()
                .justify_end()
                .text_sm()
                .text_color(tema::texto_suave())
                .when(suena, |numero| {
                    numero.child(Icono::Volumen.dibujar(16.0, tema::acento()))
                })
                .when(!suena, |numero| numero.child((indice + 1).to_string())),
        )
        // Título y artista
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color_titulo)
                        .child(
                            cancion
                                .titulo
                                .clone(),
                        ),
                )
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(
                            cancion
                                .artista
                                .clone(),
                        ),
                ),
        )
        // Duración
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    cancion
                        .duracion
                        .map(formatear_tiempo)
                        .unwrap_or_default(),
                ),
        )
}
