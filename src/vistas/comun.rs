// Piezas chicas que se repiten en varias páginas: el texto suave de "Cargando…" o de
// un error, y el "← Volver" de las páginas que se abren encima de otra.

use gpui::{Context, Div, IntoElement, div, prelude::*};

use crate::app::Yourust;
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
