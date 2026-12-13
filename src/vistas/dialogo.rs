// Las ventanitas de las playlists, encima de todo con el resto oscurecido:
// - "Agregar a playlist": tus playlists (con ✓ en las que ya la tienen) y "Nueva playlist"
// - "Nueva playlist" y "Cambiar nombre": la caja del nombre (Enter confirma)
// - "¿Borrar la playlist?"
// Un clic afuera o "Cancelar" la cierra.

use gpui::{
    AnyElement, Context, Focusable, FontWeight, IntoElement, MouseButton, Rgba, Window, div,
    prelude::*, px,
};

use crate::app::{Dialogo, Yourust};
use crate::biblioteca::OpcionPlaylist;
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;

/// Ancho de la ventanita
const ANCHO: f32 = 420.0;

/// Lo más alta que queda la lista de playlists antes de hacer scroll
const ALTO_LISTA: f32 = 320.0;

/// La ventanita abierta, si hay una. Ocupa toda la ventana (para oscurecer el resto y
/// atajar los clics de afuera), así que va encima de todo.
pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> Option<AnyElement> {
    let dialogo = app
        .dialogo
        .as_ref()?;
    let tarjeta = match dialogo {
        Dialogo::Agregar { cancion, opciones } => agregar(cancion, opciones.as_ref(), cx),
        Dialogo::Nueva { .. } => con_nombre(app, "Nueva playlist", "Crear", cx),
        Dialogo::Renombrar { .. } => con_nombre(app, "Cambiar nombre", "Guardar", cx),
        Dialogo::Borrar { titulo, .. } => borrar(titulo, cx),
    };

    Some(
        div()
            .id("fondo-del-dialogo")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(Rgba {
                a: 0.6,
                ..tema::fondo()
            })
            // Lo de atrás no recibe el mouse mientras está abierta
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| app.cerrar_dialogo(cx)),
            )
            .child(tarjeta)
            .into_any_element(),
    )
}

/// La tarjeta de la ventanita: un clic adentro no la cierra
fn tarjeta(titulo: &str) -> gpui::Div {
    div()
        .w(px(ANCHO))
        .flex()
        .flex_col()
        .gap_4()
        .p_6()
        .rounded_xl()
        .bg(tema::superficie())
        .border_1()
        .border_color(tema::borde())
        .shadow_lg()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .child(titulo.to_owned()),
        )
}

// ---- Agregar a playlist ----

fn agregar(
    cancion: &Cancion,
    opciones: Option<&Result<Vec<OpcionPlaylist>, String>>,
    cx: &Context<Yourust>,
) -> AnyElement {
    let lista = div()
        .id("playlists-para-agregar")
        .max_h(px(ALTO_LISTA))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        // "Nueva playlist" siempre primero (crea la playlist con la canción adentro)
        .child(opcion_nueva(cancion, cx));
    let lista = match opciones {
        None => lista.child(nota("Trayendo tus playlists…")),
        Some(Err(error)) => lista.child(nota(&format!("No se pudieron traer: {error}"))),
        Some(Ok(opciones)) => lista.children(
            opciones
                .iter()
                .enumerate()
                .map(|(numero, opcion)| fila_opcion(numero, opcion, cx)),
        ),
    };

    tarjeta("Agregar a playlist")
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .truncate()
                .child(format!("«{}» de {}", cancion.titulo, cancion.artista)),
        )
        .child(lista)
        .child(
            div()
                .flex()
                .justify_end()
                .child(boton_cancelar(cx)),
        )
        .into_any_element()
}

fn opcion_nueva(cancion: &Cancion, cx: &Context<Yourust>) -> impl IntoElement {
    let cancion = cancion.clone();
    div()
        .id("opcion-nueva-playlist")
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(
            cx.listener(move |app, _, window, cx| {
                app.abrir_nueva(Some(cancion.clone()), window, cx)
            }),
        )
        .child(Icono::Mas.dibujar(18.0, tema::acento()))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Nueva playlist"),
        )
}

/// Una de tus playlists. Si la canción ya está, lo dice (igual se puede apretar: YouTube
/// responde que ya estaba y no la repite).
fn fila_opcion(numero: usize, opcion: &OpcionPlaylist, cx: &Context<Yourust>) -> impl IntoElement {
    let elegida = opcion.clone();
    div()
        .id(("opcion-playlist", numero))
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.agregar_a(&elegida, cx)))
        .child(Icono::Biblioteca.dibujar(18.0, tema::texto_suave()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(
                    opcion
                        .titulo
                        .clone(),
                ),
        )
        .when(opcion.ya_esta, |fila| {
            fila.child(
                div()
                    .text_xs()
                    .text_color(tema::texto_suave())
                    .child("✓ Ya está"),
            )
        })
}

fn nota(texto: &str) -> impl IntoElement {
    div()
        .px_3()
        .py_2()
        .text_sm()
        .text_color(tema::texto_suave())
        .child(texto.to_owned())
}

// ---- Nueva y cambiar nombre ----

fn con_nombre(
    app: &Yourust,
    titulo: &str,
    confirmar: &'static str,
    cx: &Context<Yourust>,
) -> AnyElement {
    tarjeta(titulo)
        // La caja: un clic en cualquier parte de ella deja el cursor adentro
        .child(
            div()
                .id("caja-del-nombre")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, window: &mut Window, cx| {
                        let foco = app
                            .caja_nombre
                            .focus_handle(cx);
                        window.focus(&foco, cx);
                    }),
                )
                .cursor_text()
                .px_4()
                .py_3()
                .rounded_lg()
                .bg(tema::fondo())
                .border_1()
                .border_color(tema::borde())
                .child(
                    app.caja_nombre
                        .clone(),
                ),
        )
        .child(botones(confirmar, tema::acento(), cx))
        .into_any_element()
}

// ---- Borrar ----

fn borrar(titulo: &str, cx: &Context<Yourust>) -> AnyElement {
    tarjeta(&format!("¿Borrar «{titulo}»?"))
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child("Se borra de tu cuenta de YouTube y no se puede deshacer."),
        )
        .child(botones("Borrar", tema::acento(), cx))
        .into_any_element()
}

// ---- Botones ----

/// "Cancelar" y el botón que confirma, a la derecha
fn botones(confirmar: &'static str, color: Rgba, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap_3()
        .child(boton_cancelar(cx))
        .child(
            div()
                .id("confirmar-dialogo")
                .px_4()
                .py_2()
                .rounded_full()
                .bg(color)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|estilo| estilo.opacity(0.85))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.confirmar_dialogo(cx)))
                .child(confirmar),
        )
}

fn boton_cancelar(cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("cancelar-dialogo")
        .px_4()
        .py_2()
        .rounded_full()
        .border_1()
        .border_color(tema::borde())
        .text_sm()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| app.cerrar_dialogo(cx)))
        .child("Cancelar")
}
