// El botón de "Agregar a playlist" (al lado del corazón): abre la ventanita con tus
// playlists para elegir una (ver vistas/dialogo.rs). Solo aparece con la sesión, en
// canciones de YouTube.

use gpui::{Context, ElementId, IntoElement, MouseButton, div, prelude::*};

use crate::app::{EstadoBiblioteca, Yourust};
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;

/// El botón para una canción, o nada si no se puede agregar
pub fn boton(
    app: &Yourust,
    id: impl Into<ElementId>,
    cancion: &Cancion,
    tamano: f32,
    cx: &Context<Yourust>,
) -> Option<impl IntoElement> {
    let con_sesion = matches!(app.biblioteca, EstadoBiblioteca::Lista(_));
    if !con_sesion
        || cancion
            .video_id()
            .is_none()
    {
        return None;
    }
    let cancion = cancion.clone();

    Some(
        div()
            .id(id)
            .flex_none()
            .opacity(0.6)
            .hover(|estilo| estilo.opacity(1.0))
            .cursor_pointer()
            // Que el clic no llegue a la fila de atrás (que haría sonar la canción)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.abrir_agregar(&cancion, cx);
            }))
            .child(Icono::AgregarAPlaylist.dibujar(tamano, tema::texto())),
    )
}
