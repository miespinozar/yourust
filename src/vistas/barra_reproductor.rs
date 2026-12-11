// Barra del reproductor, abajo de todo: canción actual, controles y volumen.
// Por ahora es solo diseño; en la etapa 2 se conecta al audio de verdad.

use gpui::{FontWeight, IntoElement, div, prelude::*, px, relative};

use crate::iconos::Icono;
use crate::tema;

pub fn dibujar() -> impl IntoElement {
    div()
        // Tamaño y orden: tres columnas
        .h(px(80.0))
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_4()
        // Colores
        .bg(tema::fondo_barras())
        .border_t_1()
        .border_color(tema::borde())
        .child(cancion_actual())
        .child(controles())
        .child(volumen())
}

/// Izquierda: portada chica, título y artista
fn cancion_actual() -> impl IntoElement {
    div()
        .w(px(280.0))
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        // Portada
        .child(
            div()
                .size(px(48.0))
                .rounded_md()
                .bg(tema::superficie()),
        )
        // Textos
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Ninguna canción"),
                )
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child("Elige algo para escuchar"),
                ),
        )
}

/// Centro: botones y barra de progreso
fn controles() -> impl IntoElement {
    div()
        .flex_1()
        .max_w(px(560.0))
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        // Botones
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_6()
                .child(boton("anterior", Icono::Anterior))
                .child(boton_play())
                .child(boton("siguiente", Icono::Siguiente)),
        )
        // Barra de progreso
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(tema::texto_suave())
                .child("0:00")
                .child(barra(0.0))
                .child("0:00"),
        )
}

/// Derecha: volumen
fn volumen() -> impl IntoElement {
    div()
        .w(px(280.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap_2()
        .child(Icono::Volumen.dibujar(20.0, tema::texto_suave()))
        .child(
            div()
                .w(px(110.0))
                .child(barra(0.7)),
        )
}

// ---- Piezas ------------------------------------------------------------------

/// Botón redondo de play, el más destacado
fn boton_play() -> impl IntoElement {
    div()
        .id("play")
        .size(px(40.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(tema::texto())
        .hover(|estilo| estilo.bg(tema::texto_suave()))
        .cursor_pointer()
        .child(Icono::Play.dibujar(18.0, tema::fondo()))
}

/// Botón simple con un ícono (anterior, siguiente…).
/// Se ve un poco apagado y se ilumina al pasar el mouse.
fn boton(id: &'static str, icono: Icono) -> impl IntoElement {
    div()
        .id(id)
        .opacity(0.7)
        .hover(|estilo| estilo.opacity(1.0))
        .cursor_pointer()
        .child(icono.dibujar(22.0, tema::texto()))
}

/// Barra delgada con la parte llena pintada del color de acento.
/// `lleno` va de 0.0 a 1.0.
fn barra(lleno: f32) -> impl IntoElement {
    div()
        .flex_1()
        .h(px(4.0))
        .rounded_full()
        .bg(tema::superficie_hover())
        .child(
            div()
                .h_full()
                .w(relative(lleno))
                .rounded_full()
                .bg(tema::acento()),
        )
}
