// La página de una playlist: la cabecera con su portada, nombre y cuántas canciones
// tiene, "Reproducir", y sus canciones (un clic suenan todas desde esa).
// Si es tuya, además: cambiarle el nombre, borrarla, sacar canciones (la ✕ de cada
// fila) y moverlas arrastrándolas a otro lugar.
// "← Volver" lleva a donde se estaba.

use gpui::{
    Context, FontWeight, IntoElement, MouseButton, Pixels, Point, Render, Window, div, prelude::*,
};

use crate::app::{EstadoPlaylist, PlaylistAbierta, Yourust};
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::artista::nombre_de_artista;
use crate::vistas::barra_reproductor::formatear_tiempo;
use crate::vistas::{agregar, me_gusta, portada};

/// Tamaño de la portada de la cabecera
const PORTADA: f32 = 180.0;

/// Tamaño de la portada de cada canción en la lista
const PORTADA_FILA: f32 = 44.0;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let pagina = div()
        .id("pagina-playlist")
        // Ocupa el resto del ancho y hace scroll si no cabe
        .flex_1()
        .h_full()
        .min_w_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_6()
        .pb_8()
        .child(volver(cx));

    match &app.playlist {
        EstadoPlaylist::Lista(abierta) => pagina
            .child(cabecera(app, abierta, cx))
            .child(canciones(app, abierta, cx)),
        EstadoPlaylist::Cargando(_) | EstadoPlaylist::Nada => {
            pagina.child(mensaje("Cargando la playlist…"))
        }
        EstadoPlaylist::Error(error) => {
            pagina.child(mensaje(&format!("No se pudo abrir la playlist: {error}")))
        }
    }
}

fn volver(cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("volver-de-la-playlist")
        .px_8()
        .pt_6()
        .text_sm()
        .text_color(tema::texto_suave())
        .hover(|estilo| estilo.text_color(tema::texto()))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| app.volver_de_la_playlist(cx)))
        .child("← Volver")
}

fn mensaje(texto: &str) -> impl IntoElement {
    div()
        .px_8()
        .text_color(tema::texto_suave())
        .child(texto.to_owned())
}

// ---- Cabecera ----

/// Portada, "Playlist", el nombre en grande, cuántas canciones y los botones
fn cabecera(app: &Yourust, abierta: &PlaylistAbierta, cx: &Context<Yourust>) -> impl IntoElement {
    // La portada de la cabecera; si no vino, la de su primera canción
    let imagen = app
        .portadas
        .de(&abierta.id)
        .or_else(|| {
            abierta
                .canciones
                .first()
                .and_then(|cancion| app.portada_de(cancion))
        });
    let cuantas = abierta
        .canciones
        .len();
    let resumen = match (cuantas, abierta.completa) {
        (1, true) => "1 canción".to_owned(),
        (cuantas, true) => format!("{cuantas} canciones"),
        (cuantas, false) => format!("{cuantas} canciones, cargando el resto…"),
    };
    let tipo = if abierta.propia {
        "Tu playlist"
    } else {
        "Playlist"
    };

    div()
        .px_8()
        .flex()
        .flex_row()
        .items_end()
        .gap_6()
        .child(portada::dibujar(imagen, PORTADA, tema::radio_tarjeta()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(tema::texto_suave())
                        .child(tipo),
                )
                .child(
                    div()
                        .text_3xl()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(
                            abierta
                                .titulo
                                .clone(),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(resumen),
                )
                // Botones
                .child(
                    div()
                        .pt_2()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .when(cuantas > 0, |botones| botones.child(boton_reproducir(cx)))
                        .when(abierta.propia, |botones| {
                            botones
                                .child(boton_icono(
                                    "renombrar-playlist",
                                    Icono::Renombrar,
                                    "Cambiar nombre",
                                    cx,
                                    |app, window, cx| app.abrir_renombrar(window, cx),
                                ))
                                .child(boton_icono(
                                    "borrar-playlist",
                                    Icono::Borrar,
                                    "Borrar",
                                    cx,
                                    |app, _, cx| app.pedir_borrar(cx),
                                ))
                        }),
                ),
        )
}

/// "Reproducir": el botón rojo, suenan todas desde la primera
fn boton_reproducir(cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("reproducir-playlist")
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
        .on_click(cx.listener(|app, _, _, cx| app.tocar_de_la_playlist(0, cx)))
        .child(Icono::Play.dibujar(16.0, tema::sobre_acento()))
        .child("Reproducir")
}

/// Un botón con ícono y texto, de borde suave (cambiar nombre, borrar)
fn boton_icono(
    id: &'static str,
    icono: Icono,
    texto: &'static str,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Window, &mut Context<Yourust>) + 'static,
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
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| al_clic(app, window, cx)))
        .child(icono.dibujar(16.0, tema::texto()))
        .child(texto)
}

// ---- Canciones ----

fn canciones(app: &Yourust, abierta: &PlaylistAbierta, cx: &Context<Yourust>) -> impl IntoElement {
    // Mover solo se puede en las tuyas y con todas las canciones ya cargadas
    let se_puede_mover = abierta.propia && abierta.completa;

    div()
        .px_8()
        .flex()
        .flex_col()
        .when(
            abierta
                .canciones
                .is_empty(),
            |lista| lista.child(mensaje("Esta playlist no tiene canciones todavía.")),
        )
        .when(se_puede_mover, |lista| {
            lista.child(
                div()
                    .pb_2()
                    .text_xs()
                    .text_color(tema::texto_suave())
                    .child("Arrastra una canción para cambiarla de lugar."),
            )
        })
        .children(
            abierta
                .canciones
                .iter()
                .enumerate()
                .map(|(indice, cancion)| {
                    fila(app, indice, cancion, abierta.propia, se_puede_mover, cx)
                }),
        )
}

/// Lo que se arrastra al mover una canción: de dónde sale y su título (para dibujarla
/// pegada al mouse)
#[derive(Clone)]
struct CancionArrastrada {
    indice: usize,
    titulo: String,
    /// Dónde se tomó, dentro de la fila (para que no salte al empezar a arrastrar)
    agarre: Point<Pixels>,
}

impl Render for CancionArrastrada {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(self
                .agarre
                .x)
            .pt(self
                .agarre
                .y)
            .child(
                div()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(tema::superficie_hover())
                    .border_1()
                    .border_color(tema::acento())
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tema::texto())
                    .font_family(tema::fuente())
                    .shadow_md()
                    .child(
                        self.titulo
                            .clone(),
                    ),
            )
    }
}

/// Una canción: número (o el agarre para arrastrar), portada, título y artista,
/// me gusta, agregar, sacar (si es tuya) y duración
fn fila(
    app: &Yourust,
    indice: usize,
    cancion: &Cancion,
    propia: bool,
    se_puede_mover: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let es_la_que_suena = app
        .cola
        .actual()
        .is_some_and(|actual| {
            actual.video_id() == cancion.video_id() && actual.entrada == cancion.entrada
        });
    let color_titulo = if es_la_que_suena {
        tema::acento()
    } else {
        tema::texto()
    };
    let arrastrada = CancionArrastrada {
        indice,
        titulo: cancion
            .titulo
            .clone(),
        agarre: Point::default(),
    };

    div()
        .id(("cancion-de-la-playlist", indice))
        .group("fila-playlist")
        // Tamaño y orden: número | portada | textos | botones | duración
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_de_la_playlist(indice, cx)))
        // Arrastrar para mover (solo en las tuyas, ya completas)
        .when(se_puede_mover, |fila| {
            fila.on_drag(arrastrada, |arrastrada, agarre, _, cx| {
                let mut arrastrada = arrastrada.clone();
                arrastrada.agarre = agarre;
                cx.new(|_| arrastrada)
            })
            // Donde se va a soltar queda marcada con una raya roja arriba
            .drag_over::<CancionArrastrada>(|estilo, _, _, _| {
                estilo
                    .border_t_2()
                    .border_color(tema::acento())
            })
            .on_drop(
                cx.listener(move |app, arrastrada: &CancionArrastrada, _, cx| {
                    app.mover_en_la_playlist(arrastrada.indice, indice, cx);
                }),
            )
        })
        // Número; en las que se pueden mover, el agarre aparece al pasar el mouse
        .child(
            div()
                .relative()
                .w(tema::z(24.0))
                .flex()
                .justify_end()
                .text_sm()
                .text_color(tema::texto_suave())
                .when(!se_puede_mover, |numero| {
                    numero.child((indice + 1).to_string())
                })
                .when(se_puede_mover, |numero| {
                    numero
                        .child(
                            div()
                                .group_hover("fila-playlist", |estilo| estilo.invisible())
                                .child((indice + 1).to_string()),
                        )
                        .child(
                            div()
                                .absolute()
                                .invisible()
                                .group_hover("fila-playlist", |estilo| estilo.visible())
                                .child(Icono::Arrastrar.dibujar(16.0, tema::texto_suave())),
                        )
                }),
        )
        .child(portada::dibujar(
            app.portada_de(cancion),
            PORTADA_FILA,
            tema::radio_miniatura(),
        ))
        // Título y artista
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
                        .text_color(color_titulo)
                        .child(
                            cancion
                                .titulo
                                .clone(),
                        ),
                )
                .child(
                    nombre_de_artista(
                        ("artista-de-la-playlist", indice),
                        cancion
                            .artista
                            .clone(),
                        cancion
                            .artista_id
                            .clone(),
                        cx,
                    )
                    .text_sm(),
                ),
        )
        // Me gusta, agregar a otra playlist y sacar de esta
        .children(me_gusta::boton(
            app,
            ("me-gusta-de-la-playlist", indice),
            cancion,
            16.0,
            cx,
        ))
        .children(agregar::boton(
            app,
            ("agregar-de-la-playlist", indice),
            cancion,
            16.0,
            cx,
        ))
        .when(propia, |fila| fila.child(boton_sacar(indice, cx)))
        // Duración
        .child(
            div()
                .w(tema::z(48.0))
                .flex()
                .justify_end()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    cancion
                        .duracion
                        .map(formatear_tiempo)
                        .unwrap_or_default(),
                ),
        )
}

/// La ✕ para sacar la canción de la playlist
fn boton_sacar(indice: usize, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id(("sacar-de-la-playlist", indice))
        .flex_none()
        .opacity(0.6)
        .hover(|estilo| estilo.opacity(1.0))
        .cursor_pointer()
        // Que el clic no llegue a la fila (que haría sonar la canción)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            app.sacar_de_la_playlist(indice, cx);
        }))
        .child(Icono::Cerrar.dibujar(16.0, tema::texto()))
}
