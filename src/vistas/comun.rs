// Piezas chicas que se repiten en varias páginas: el texto suave de "Cargando…" o de
// un error, el "← Volver" de las páginas que se abren encima de otra, y los botones
// "Reproducir" y "Aleatorio" de las cabeceras (playlist, historial, la cola).

use gpui::{Context, Div, FontWeight, IntoElement, div, prelude::*};

use crate::app::Yourust;
use crate::iconos::Icono;
use crate::tema;

/// Un texto suave en vez del contenido: "Cargando…", "No hay nada", un error. Devuelve
/// un `Div` para que cada página le ponga su margen.
pub fn mensaje(texto: &str) -> Div {
    div()
        .text_color(tema::texto_suave())
        .child(texto.to_owned())
}

/// El "← Volver" de arriba de una página abierta (una playlist, un artista, un
/// podcast): un clic llama a `al_volver`
pub fn volver(
    id: &'static str,
    al_volver: fn(&mut Yourust, &mut Context<Yourust>),
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .id(id)
        .px_8()
        .pt_6()
        .text_sm()
        .text_color(tema::texto_suave())
        .hover(|estilo| estilo.text_color(tema::texto()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_volver(app, cx)))
        .child("← Volver")
}

/// "Reproducir": el botón rojo de una cabecera, suenan todas desde la primera
pub fn boton_reproducir(
    id: &'static str,
    al_clic: fn(&mut Yourust, &mut Context<Yourust>),
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_4()
        .py_2()
        .rounded(tema::radio_boton())
        .bg(tema::acento())
        .text_color(tema::sobre_acento())
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|estilo| estilo.opacity(0.85))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        .child(Icono::Play.dibujar(16.0, tema::sobre_acento()))
        .child("Reproducir")
}

/// "Aleatorio": al lado de "Reproducir", de borde suave. Prende el aleatorio y suenan
/// todas revueltas, desde una al azar
pub fn boton_aleatorio(
    id: &'static str,
    al_clic: fn(&mut Yourust, &mut Context<Yourust>),
    cx: &Context<Yourust>,
) -> impl IntoElement {
    boton_suave(id, Icono::Aleatorio, "Aleatorio", al_clic, cx)
}

/// Un botón de borde suave con ícono y texto, como "Aleatorio" o "Radio"
pub fn boton_suave(
    id: &'static str,
    icono: Icono,
    texto: &'static str,
    al_clic: fn(&mut Yourust, &mut Context<Yourust>),
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_4()
        .py_2()
        .rounded(tema::radio_boton())
        .border_1()
        .border_color(tema::borde())
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        .child(icono.dibujar(16.0, tema::texto()))
        .child(texto)
}
