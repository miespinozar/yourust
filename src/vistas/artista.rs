// La página de un artista: el banner con su nombre, cuánta gente lo escucha, sus
// canciones más escuchadas (un clic suenan todas desde esa, como en YouTube Music) y
// los carruseles de álbumes, singles, playlists y artistas parecidos (las mismas
// tarjetas de la biblioteca: un clic suena, o abre el otro artista).
// "← Volver" lleva al artista de antes o a donde se estaba.

use gpui::{
    Context, Div, ElementId, FontWeight, IntoElement, ObjectFit, Stateful, StyledImage, div, img,
    prelude::*,
};

use crate::app::{EstadoArtista, Yourust};
use crate::artista::Artista;
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::biblioteca::seccion_de_tarjetas;
use crate::vistas::comun::{boton_suave, mensaje, volver};
use crate::vistas::{agregar, me_gusta, menu_cancion, portada};

/// Alto del banner de arriba
const BANNER: f32 = 260.0;

/// Tamaño de la portada de cada canción en la lista
const PORTADA_FILA: f32 = 44.0;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let pagina = div()
        .id("pagina-artista")
        // Ocupa el resto del ancho y hace scroll si no cabe
        .flex_1()
        .h_full()
        .min_w_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_8()
        .pb_8()
        .child(volver(
            "volver-del-artista",
            Yourust::volver_del_artista,
            cx,
        ));

    match &app.artista {
        EstadoArtista::Listo(artista) => pagina
            .child(cabecera(app, artista))
            .when(
                artista
                    .radio
                    .is_some(),
                |pagina| pagina.child(botones(app, artista, cx)),
            )
            .child(
                div()
                    .px_8()
                    .flex()
                    .flex_col()
                    .gap_8()
                    .when(
                        !artista
                            .canciones
                            .is_empty(),
                        |cuerpo| cuerpo.child(canciones(app, artista, cx)),
                    )
                    .children(
                        artista
                            .estantes
                            .iter()
                            .enumerate()
                            .map(|(numero, estante)| {
                                let nombre = format!("artista-estante-{numero}");
                                seccion_de_tarjetas(
                                    app,
                                    &estante.titulo,
                                    &nombre,
                                    &estante.tarjetas,
                                    cx,
                                )
                            }),
                    ),
            ),
        EstadoArtista::Cargando(_) | EstadoArtista::Nada => {
            pagina.child(mensaje("Cargando el artista…").px_8())
        }
        EstadoArtista::Error(error) => {
            pagina.child(mensaje(&format!("No se pudo abrir el artista: {error}")).px_8())
        }
    }
}

/// El nombre de un artista. Si se sabe su canal, se puede apretar (se ilumina al pasar
/// el mouse) y abre su página. Corta el clic ahí: suele estar dentro de una fila o del
/// reproductor, que tienen su propio clic. Se le puede seguir dando estilo afuera.
pub fn nombre_de_artista(
    id: impl Into<ElementId>,
    nombre: String,
    artista_id: Option<String>,
    cx: &Context<Yourust>,
) -> Stateful<Div> {
    div()
        .id(id)
        .truncate()
        .text_color(tema::texto_suave())
        .when_some(artista_id, |texto, artista_id| {
            texto
                .cursor_pointer()
                .hover(|estilo| estilo.text_color(tema::texto()))
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.abrir_artista(&artista_id, cx);
                }))
        })
        .child(nombre)
}

/// El banner con el nombre encima y, abajo, suscriptores y oyentes
fn cabecera(app: &Yourust, artista: &Artista) -> impl IntoElement {
    let banner = app
        .portadas
        .de(&format!("banner-{}", artista.id));

    div()
        .relative()
        .mx_8()
        .h(tema::z(BANNER))
        .rounded_lg()
        .overflow_hidden()
        .bg(tema::superficie())
        // La foto ancha, recortada para llenar el banner
        .when_some(banner, |caja, banner| {
            caja.child(
                img(banner)
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
        })
        // El nombre y el detalle abajo a la izquierda, sobre una franja oscura que
        // asegura que se lean encima de cualquier foto
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .px_6()
                .py_4()
                .bg(gpui::Rgba {
                    a: 0.55,
                    ..tema::fondo()
                })
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_3xl()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(
                            artista
                                .nombre
                                .clone(),
                        ),
                )
                .when(
                    !artista
                        .detalle
                        .is_empty(),
                    |textos| {
                        textos.child(
                            div()
                                .text_sm()
                                .text_color(tema::texto_suave())
                                .child(
                                    artista
                                        .detalle
                                        .clone(),
                                ),
                        )
                    },
                ),
        )
}

/// Debajo del banner: "Radio" (o "Cargando la radio…" mientras llega)
fn botones(app: &Yourust, artista: &Artista, cx: &Context<Yourust>) -> impl IntoElement {
    let pidiendo = app
        .radio_del_artista_pedida
        .as_deref()
        == Some(
            artista
                .id
                .as_str(),
        );
    let texto = if pidiendo {
        "Cargando la radio…"
    } else {
        "Radio"
    };
    div()
        .px_8()
        .flex()
        .flex_row()
        .child(boton_suave(
            "radio-del-artista",
            Icono::Radio,
            texto,
            Yourust::tocar_radio_del_artista,
            cx,
        ))
}

/// "Canciones más escuchadas"
fn canciones(app: &Yourust, artista: &Artista, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child("Canciones más escuchadas"),
        )
        .children(
            artista
                .canciones
                .iter()
                .enumerate()
                .map(|(indice, cancion)| fila(app, indice, cancion, cx)),
        )
}

/// Una canción: número, portada, título y álbum
fn fila(
    app: &Yourust,
    indice: usize,
    cancion: &Cancion,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .id(("cancion-del-artista", indice))
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_cancion_del_artista(indice, cx)))
        .child(
            div()
                .w(tema::z(24.0))
                .flex()
                .justify_end()
                .text_sm()
                .text_color(tema::texto_suave())
                .child((indice + 1).to_string()),
        )
        .child(portada::dibujar(
            app.portada_de(cancion),
            PORTADA_FILA,
            tema::radio_miniatura(),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(
                            cancion
                                .titulo
                                .clone(),
                        ),
                )
                .when_some(
                    cancion
                        .album
                        .clone(),
                    |textos, album| {
                        textos.child(
                            div()
                                .truncate()
                                .text_sm()
                                .text_color(tema::texto_suave())
                                .child(album),
                        )
                    },
                ),
        ) // Me gusta
        .children(me_gusta::boton(
            app,
            ("me-gusta-del-artista", indice),
            cancion,
            16.0,
            cx,
        ))
        .children(agregar::boton(
            app,
            ("agregar-del-artista", indice),
            cancion,
            16.0,
            cx,
        ))
        // Más opciones (tocar a continuación, a la cola, radio…)
        .child(menu_cancion::boton(
            ("menu-del-artista", indice),
            cancion,
            16.0,
            cx,
        ))
}
