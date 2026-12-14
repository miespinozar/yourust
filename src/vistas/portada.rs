// Una portada cuadrada con las esquinas redondeadas.
// Mientras no llega (o si la canción no tiene), queda el cuadro gris de siempre.

use std::sync::Arc;

use gpui::{Image, IntoElement, ObjectFit, Pixels, StyledImage, div, img, prelude::*};

use crate::tema;

pub fn dibujar(imagen: Option<Arc<Image>>, tamano: f32, radio: Pixels) -> impl IntoElement {
    div()
        .size(tema::z(tamano))
        .flex_none()
        // Esquinas redondeadas: lo que se sale del borde no se dibuja
        // Lo redondeado depende del tema y de dónde va
        .rounded(radio)
        .overflow_hidden()
        .bg(tema::superficie())
        .when_some(imagen, |cuadro, imagen| {
            cuadro.child(
                img(imagen)
                    .size_full()
                    // Recorta el centro: la carátula sin los bordes del cuadro 16:9
                    .object_fit(ObjectFit::Cover),
            )
        })
}
