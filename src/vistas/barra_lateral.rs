// Barra lateral: los botones para cambiar de página.
// (El logo está en la barra de título.)

use gpui::{Context, FontWeight, IntoElement, div, prelude::*, px};

use crate::app::{Pagina, Yourust};
use crate::tema;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        // Tamaño y orden
        .w(px(240.0))
        .h_full()
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        // Colores
        .bg(tema::fondo_barras())
        .border_r_1()
        .border_color(tema::borde())
        // Un botón por página
        .children(
            Pagina::TODAS
                .into_iter()
                .map(|pagina| boton_pagina(pagina, app.pagina == pagina, cx)),
        )
}

/// Botón de una página. El de la página actual queda resaltado.
fn boton_pagina(pagina: Pagina, activa: bool, cx: &Context<Yourust>) -> impl IntoElement {
    let color = if activa {
        tema::texto()
    } else {
        tema::texto_suave()
    };

    div()
        .id(pagina.nombre())
        // Tamaño y orden: ícono + nombre
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_lg()
        // Texto
        .font_weight(if activa {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(color)
        // Fondo: marcado si está activa, y al pasar el mouse
        .when(activa, |boton| boton.bg(tema::superficie()))
        .hover(|estilo| {
            estilo
                .bg(tema::superficie_hover())
                .text_color(tema::texto())
        })
        .cursor_pointer()
        // Al hacer clic, cambia de página
        .on_click(cx.listener(move |app, _, window, cx| app.ir_a(pagina, window, cx)))
        // Contenido
        .child(
            pagina
                .icono()
                .dibujar(20.0, color),
        )
        .child(pagina.nombre())
}
