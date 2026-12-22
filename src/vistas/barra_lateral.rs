// Barra lateral: arriba el ☰ y el logo, después los botones para cambiar de página y,
// abajo de todo, Ajustes. El ☰ la recoge (quedan solo los íconos) o la abre; se
// recuerda entre una vez y otra. La cuenta está en la barra de arriba.
// La cabecera (el ☰ y el logo) también sirve para mover la ventana.

use gpui::{Context, FontWeight, IntoElement, MouseButton, div, prelude::*, px};

use crate::app::{Pagina, Yourust};
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::barra_titulo::zona_de_arrastre;

/// Ancho abierta y recogida
const ANCHO: f32 = 240.0;
const ANCHO_CHICA: f32 = 72.0;

/// Alto de la cabecera: el mismo de la barra de arriba, para que queden parejas
const ALTO_CABECERA: f32 = 56.0;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let chica = app.barra_lateral_chica;

    div()
        // Tamaño y orden
        .w(tema::z(if chica { ANCHO_CHICA } else { ANCHO }))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        // Colores (tan tapada como diga el tema: con la portada detrás, se ve a través)
        .bg(tema::fondo_barra_lateral())
        .border_r_1()
        .border_color(tema::borde())
        // Arriba: el ☰ y el logo
        .child(cabecera(chica, cx))
        // Un botón por página
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .children(
                    Pagina::TODAS
                        .into_iter()
                        .map(|pagina| {
                            // La página de un ánimo es parte de Explorar, y el historial
                            // de la Biblioteca
                            let activa = app.pagina == pagina
                                || (app.pagina == Pagina::Animo && pagina == Pagina::Explorar)
                                || (app.pagina == Pagina::Historial
                                    && pagina == Pagina::Biblioteca);
                            boton_pagina(pagina, activa, chica, cx)
                        }),
                ),
        )
        // Ajustes, pegado abajo
        .child(div().flex_1())
        .child(
            div()
                .p_3()
                .child(boton_ajustes(chica, cx)),
        )
}

/// El ☰ y, con la barra abierta, el logo. Donde no está el ☰, se arrastra la ventana.
fn cabecera(chica: bool, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("cabecera-barra-lateral")
        .h(px(ALTO_CABECERA))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .when(chica, |cabecera| cabecera.justify_center())
        .map(zona_de_arrastre)
        .child(
            div()
                .id("alternar-barra-lateral")
                .size(tema::z(40.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_lg()
                .hover(|estilo| estilo.bg(tema::superficie_hover()))
                .cursor_pointer()
                // Que apretarlo no mueva la ventana
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(cfg!(windows), |boton| boton.occlude())
                .on_click(cx.listener(|app, _, _, cx| app.alternar_barra_lateral(cx)))
                .child(Icono::Menu.dibujar(20.0, tema::texto())),
        )
        .when(!chica, |cabecera| {
            cabecera.child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child("yourust"),
            )
        })
}

/// Botón de una página. El de la página actual queda resaltado. Recogida, solo el ícono.
fn boton_pagina(
    pagina: Pagina,
    activa: bool,
    chica: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let color = if activa {
        tema::texto()
    } else {
        tema::texto_suave()
    };

    fila(chica)
        .id(pagina.nombre())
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
        .when(!chica, |boton| boton.child(pagina.nombre()))
}

/// "Ajustes": abre el panel de ajustes (el mismo del botón del reproductor)
fn boton_ajustes(chica: bool, cx: &Context<Yourust>) -> impl IntoElement {
    fila(chica)
        .id("ajustes")
        .text_color(tema::texto_suave())
        .hover(|estilo| {
            estilo
                .bg(tema::superficie_hover())
                .text_color(tema::texto())
        })
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| app.abrir_opciones(cx)))
        .child(Icono::Ajustes.dibujar(20.0, tema::texto_suave()))
        .when(!chica, |boton| boton.child("Ajustes"))
}

/// Lo común de una fila de la barra: ícono + nombre, o el ícono al centro si está
/// recogida
fn fila(chica: bool) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .py_2()
        .rounded_lg()
        .when(chica, |fila| fila.justify_center())
        .when(!chica, |fila| fila.px_3())
}
