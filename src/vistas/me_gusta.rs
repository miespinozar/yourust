// El corazón de "me gusta": en el reproductor, en "Ahora suena" y en las filas de
// canciones. Solo aparece cuando se sabe si la canción te gusta (con la sesión y la
// lista de "Canciones que te gustan" completa, ver `Yourust::te_gusta`).

use gpui::{Context, ElementId, IntoElement, MouseButton, div, prelude::*};

use crate::app::Yourust;
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;

/// El botón para una canción, o nada si no se sabe si te gusta.
/// Lleno y rojo si te gusta; vacío y más apagado si no.
pub fn boton(
    app: &Yourust,
    id: impl Into<ElementId>,
    cancion: &Cancion,
    tamano: f32,
    cx: &Context<Yourust>,
) -> Option<impl IntoElement> {
    let gusta = app.te_gusta(cancion)?;
    let (icono, color) = if gusta {
        (Icono::MeGustaLleno, tema::acento())
    } else {
        (Icono::MeGusta, tema::texto())
    };
    let cancion = cancion.clone();

    Some(
        div()
            .id(id)
            .flex_none()
            .when(!gusta, |boton| boton.opacity(0.6))
            .hover(|estilo| estilo.opacity(1.0))
            .cursor_pointer()
            // Que el clic no llegue a la fila de atrás (que haría sonar la canción)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.alternar_me_gusta(&cancion, cx);
            }))
            .child(icono.dibujar(tamano, color)),
    )
}
