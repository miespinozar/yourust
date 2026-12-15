// La página Historial: lo último que escuchó la cuenta, por grupos ("Hoy", "Ayer"…),
// con las mismas filas que "Canciones que te gustan". Un clic en una canción hace
// sonar el historial desde esa (ver app/historial.rs).

use gpui::{Context, FontWeight, IntoElement, div, prelude::*};

use crate::app::{EstadoHistorial, Yourust};
use crate::tema;
use crate::vistas::biblioteca::fila_cancion;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let contenido = div()
        .flex()
        .flex_col()
        .gap_8();

    let grupos = match &app.historial {
        EstadoHistorial::Listo(grupos) => grupos,
        EstadoHistorial::Cargando => return contenido.child(mensaje("Trayendo tu historial…")),
        EstadoHistorial::Error(error) => {
            return contenido.child(mensaje(&format!("No se pudo traer el historial: {error}")));
        }
        EstadoHistorial::Nada => {
            return contenido.child(mensaje(
                "Entra con tu cuenta de YouTube (abajo a la izquierda) para ver lo que escuchaste.",
            ));
        }
    };
    if grupos.is_empty() {
        return contenido.child(mensaje(
            "Todavía no hay nada en tu historial. Lo que escuches aparecerá aquí.",
        ));
    }

    // Cada fila lleva su número contando todos los grupos seguidos: así sabe desde
    // dónde sonar
    let mut primero = 0;
    contenido.children(
        grupos
            .iter()
            .map(|grupo| {
                let desde = primero;
                primero += grupo
                    .canciones
                    .len();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child(
                                grupo
                                    .titulo
                                    .clone(),
                            ),
                    )
                    .children(
                        grupo
                            .canciones
                            .iter()
                            .enumerate()
                            .map(|(numero, cancion)| {
                                fila_cancion(
                                    app,
                                    "historial",
                                    desde + numero,
                                    cancion,
                                    cx,
                                    |app, indice, cx| app.tocar_del_historial(indice, cx),
                                )
                            }),
                    )
            })
            .collect::<Vec<_>>(),
    )
}

fn mensaje(texto: &str) -> impl IntoElement {
    div()
        .text_color(tema::texto_suave())
        .child(texto.to_owned())
}
