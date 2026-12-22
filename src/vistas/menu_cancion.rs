// El ⋮ de cada fila de canción (el inicio, las listas, la búsqueda, la cola…) y el menú
// que abre: tocar a continuación, agregar a la cola, iniciar radio, ir al artista y
// agregar a playlist (este último solo con la sesión). Se abre donde se hizo clic y se
// cierra al elegir algo o al hacer clic afuera. Lo que hace cada opción está en
// app/menu_cancion.rs.

use gpui::{
    Anchor, Context, ElementId, IntoElement, MouseButton, MouseDownEvent, anchored, deferred, div,
    prelude::*, px,
};

use crate::app::{EstadoBiblioteca, Yourust};
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;

/// El ⋮ para una canción
pub fn boton(
    id: impl Into<ElementId>,
    cancion: &Cancion,
    tamano: f32,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let cancion = cancion.clone();
    div()
        .id(id)
        .flex_none()
        .opacity(0.6)
        .hover(|estilo| estilo.opacity(1.0))
        .cursor_pointer()
        // Se abre al apretar (con dónde se apretó). Que el clic no llegue a la fila de
        // atrás, que haría sonar la canción.
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, evento: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                app.abrir_menu_cancion(evento.position, &cancion, cx);
            }),
        )
        .child(Icono::MasOpciones.dibujar(tamano, tema::texto()))
}

/// El menú, si hay uno abierto: encima de todo
pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> Option<impl IntoElement> {
    let (donde, cancion) = app
        .menu_cancion
        .as_ref()?;
    let con_sesion = matches!(app.biblioteca, EstadoBiblioteca::Lista(_));
    let se_puede_agregar = con_sesion
        && cancion
            .video_id()
            .is_some();
    let tiene_artista = cancion
        .artista_id
        .is_some();

    Some(deferred(
        anchored()
            .position(*donde)
            .anchor(Anchor::TopRight)
            .snap_to_window_with_margin(px(8.0))
            .child(
                div()
                    .id("menu-cancion")
                    .occlude()
                    .min_w(tema::z(220.0))
                    .flex()
                    .flex_col()
                    .p_1()
                    .rounded(tema::radio_panel())
                    .bg(tema::color_menu())
                    .border_1()
                    .border_color(tema::borde())
                    .shadow_lg()
                    .text_sm()
                    .on_mouse_down_out(cx.listener(|app, _, _, cx| app.cerrar_menu_cancion(cx)))
                    .child(opcion(
                        "menu-a-continuacion",
                        Icono::AContinuacion,
                        "Tocar a continuación",
                        cx,
                        Yourust::tocar_a_continuacion,
                    ))
                    .child(opcion(
                        "menu-a-la-cola",
                        Icono::Cola,
                        "Agregar a la cola",
                        cx,
                        Yourust::agregar_a_la_cola,
                    ))
                    .child(opcion(
                        "menu-radio",
                        Icono::Radio,
                        "Iniciar radio",
                        cx,
                        Yourust::radio_desde_el_menu,
                    ))
                    .when(tiene_artista, |menu| {
                        menu.child(opcion(
                            "menu-artista",
                            Icono::Cuenta,
                            "Ir al artista",
                            cx,
                            Yourust::artista_desde_el_menu,
                        ))
                    })
                    .when(se_puede_agregar, |menu| {
                        menu.child(opcion(
                            "menu-playlist",
                            Icono::AgregarAPlaylist,
                            "Agregar a playlist",
                            cx,
                            Yourust::playlist_desde_el_menu,
                        ))
                    }),
            ),
    ))
}

/// Una opción del menú: ícono y texto
fn opcion(
    id: &'static str,
    icono: Icono,
    texto: &'static str,
    cx: &Context<Yourust>,
    al_clic: fn(&mut Yourust, &mut Context<Yourust>),
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded(tema::radio_boton())
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        .child(icono.dibujar(16.0, tema::texto_suave()))
        .child(texto)
}
