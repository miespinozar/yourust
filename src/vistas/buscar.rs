// La página Buscar: la caja de texto y, abajo, lo que encontró YouTube Music.
// Un clic en una canción la hace sonar; en un álbum, lo carga en la cola y suena.

use gpui::{Context, ElementId, FontWeight, IntoElement, MouseButton, div, prelude::*, relative};

use crate::app::{Busqueda, Yourust};
use crate::audio::Fase;
use crate::biblioteca::Tarjeta;
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::innertube::Album;
use crate::tema;
use crate::vistas::artista::nombre_de_artista;
use crate::vistas::barra_reproductor::formatear_tiempo;
use crate::vistas::biblioteca::dibujar_tarjeta;
use crate::vistas::podcast::fila_episodio;
use crate::vistas::portada;
use crate::vistas::{agregar, me_gusta};

/// Tamaño de la portada de cada canción en la lista
const PORTADA_FILA: f32 = 44.0;

/// Tamaño de las tarjetas de los álbumes
const TARJETA: f32 = 160.0;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_8()
        .child(caja(app, cx))
        .child(resultados(app, cx))
}

/// La caja con la lupa. Un clic en cualquier parte de ella (no solo en el texto)
/// deja el cursor adentro.
fn caja(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("caja-de-busqueda")
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, _, window, cx| app.enfocar_busqueda(window, cx)),
        )
        .cursor_text()
        .max_w(tema::z(640.0))
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py_3()
        .rounded(tema::radio_busqueda())
        .bg(tema::superficie())
        .border_1()
        .border_color(tema::borde())
        .child(Icono::Buscar.dibujar(20.0, tema::texto_suave()))
        .child(
            app.caja
                .clone(),
        )
}

/// Lo de abajo de la caja, según en qué ande la búsqueda
fn resultados(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let contenido = div()
        .flex()
        .flex_col()
        .gap_8();

    match &app.busqueda {
        Busqueda::Nada => contenido.child(mensaje(
            "Escribe y aprieta Enter. También puedes pegar el link de un álbum o una canción de YouTube.",
        )),
        Busqueda::Buscando(texto) => contenido.child(mensaje(&format!("Buscando «{texto}»…"))),
        Busqueda::Error(error) => contenido.child(mensaje(&format!("No se pudo buscar: {error}"))),
        Busqueda::Lista { texto, resultados } => {
            if resultados
                .canciones
                .is_empty()
                && resultados
                    .albumes
                    .is_empty()
                && resultados
                    .artistas
                    .is_empty()
                && resultados
                    .playlists
                    .is_empty()
                && resultados
                    .podcasts
                    .is_empty()
                && resultados
                    .episodios
                    .is_empty()
            {
                return contenido.child(mensaje(&format!("No se encontró nada para «{texto}».")));
            }
            contenido
                // Primero los artistas, como YouTube Music cuando busca un nombre
                .when(
                    !resultados
                        .artistas
                        .is_empty(),
                    |contenido| contenido.child(seccion_artistas(app, &resultados.artistas, cx)),
                )
                .when(
                    !resultados
                        .canciones
                        .is_empty(),
                    |contenido| contenido.child(seccion_canciones(app, &resultados.canciones, cx)),
                )
                .when(
                    !resultados
                        .albumes
                        .is_empty(),
                    |contenido| contenido.child(seccion_albumes(app, &resultados.albumes, cx)),
                )
                .when(
                    !resultados
                        .playlists
                        .is_empty(),
                    |contenido| {
                        contenido.child(seccion_playlists(app, &resultados.playlists, cx))
                    },
                )
                // Al final lo que no es música: podcasts y episodios
                .when(
                    !resultados
                        .podcasts
                        .is_empty(),
                    |contenido| {
                        contenido.child(seccion_podcasts(app, &resultados.podcasts, cx))
                    },
                )
                .when(
                    !resultados
                        .episodios
                        .is_empty(),
                    |contenido| {
                        contenido.child(seccion_episodios(app, &resultados.episodios, cx))
                    },
                )
        }
    }
}

fn mensaje(texto: &str) -> impl IntoElement {
    div()
        .text_color(tema::texto_suave())
        .child(texto.to_owned())
}

fn titulo_de_seccion(texto: &'static str) -> impl IntoElement {
    div()
        .text_xl()
        .font_weight(FontWeight::BOLD)
        .child(texto)
}

// ---- Canciones ----

fn seccion_canciones(
    app: &Yourust,
    canciones: &[Cancion],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    // La que suena ahora, para marcarla si está entre los resultados
    let sonando = app
        .cola
        .actual()
        .and_then(Cancion::video_id)
        .filter(|_| {
            matches!(
                app.audio
                    .estado
                    .fase(),
                Fase::Sonando | Fase::Pausado | Fase::Cargando
            )
        });

    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(titulo_de_seccion("Canciones"))
        .child(
            div()
                .flex()
                .flex_col()
                .children(
                    canciones
                        .iter()
                        .enumerate()
                        .map(|(indice, cancion)| {
                            let es_la_que_suena =
                                sonando.is_some() && cancion.video_id() == sonando;
                            fila_cancion(app, indice, cancion, es_la_que_suena, cx)
                        }),
                ),
        )
}

/// Una canción: portada, título, "artista • álbum" y duración
fn fila_cancion(
    app: &Yourust,
    indice: usize,
    cancion: &Cancion,
    es_la_que_suena: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    // "artista • álbum": el artista se puede apretar (abre su página)
    let detalle = div()
        .min_w_0()
        .flex()
        .flex_row()
        .text_sm()
        .child(
            nombre_de_artista(
                ("artista-del-resultado", indice),
                cancion
                    .artista
                    .clone(),
                cancion
                    .artista_id
                    .clone(),
                cx,
            )
            .flex_shrink_0()
            .max_w(relative(0.6)),
        )
        .when_some(
            cancion
                .album
                .clone(),
            |detalle, album| {
                detalle.child(
                    div()
                        .truncate()
                        .text_color(tema::texto_suave())
                        .child(format!(" • {album}")),
                )
            },
        );
    let color_titulo = if es_la_que_suena {
        tema::acento()
    } else {
        tema::texto()
    };

    div()
        .id(("resultado-cancion", indice))
        // Tamaño y orden: portada | textos | duración
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_resultado(indice, cx)))
        .child(portada::dibujar(
            app.portada_de(cancion),
            PORTADA_FILA,
            tema::radio_miniatura(),
        ))
        // Título y detalle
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
                .child(detalle),
        )
        // Me gusta
        .children(me_gusta::boton(
            app,
            ("me-gusta-resultado", indice),
            cancion,
            16.0,
            cx,
        ))
        .children(agregar::boton(
            app,
            ("agregar-resultado", indice),
            cancion,
            16.0,
            cx,
        ))
        // Duración
        .child(
            div()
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

// ---- Álbumes ----

// ---- Artistas ----

/// Tamaño de la foto redonda de cada artista
const FOTO_ARTISTA: f32 = 140.0;

fn seccion_artistas(
    app: &Yourust,
    artistas: &[Tarjeta],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(titulo_de_seccion("Artistas"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_6()
                .children(
                    artistas
                        .iter()
                        .enumerate()
                        .map(|(indice, artista)| tarjeta_artista(app, indice, artista, cx)),
                ),
        )
}

/// Un artista: su foto redonda (como en YouTube Music), el nombre y "Artista • 1,2 M suscriptores"
fn tarjeta_artista(
    app: &Yourust,
    indice: usize,
    artista: &Tarjeta,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let foto = app
        .portadas
        .de(&artista.clave());
    let al_clic = artista.clone();

    div()
        .id(("resultado-artista", indice))
        .w(tema::z(FOTO_ARTISTA))
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .opacity(0.95)
        .hover(|estilo| estilo.opacity(1.0))
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_tarjeta(&al_clic, cx)))
        // La foto, redonda
        .child(
            div()
                .size(tema::z(FOTO_ARTISTA))
                .rounded_full()
                .overflow_hidden()
                .child(portada::dibujar(
                    foto,
                    FOTO_ARTISTA,
                    tema::z(FOTO_ARTISTA / 2.0),
                )),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    artista
                        .titulo
                        .clone(),
                ),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    artista
                        .subtitulo
                        .clone(),
                ),
        )
}

// ---- Álbumes ----

fn seccion_albumes(app: &Yourust, albumes: &[Album], cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(titulo_de_seccion("Álbumes"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_6()
                .children(
                    albumes
                        .iter()
                        .enumerate()
                        .map(|(indice, album)| tarjeta_album(app, indice, album, cx)),
                ),
        )
}

// ---- Playlists ----

/// Las playlists: las de YouTube Music primero y después las de la comunidad. Un clic
/// abre su página (con la sesión) o la hace sonar (sin la sesión), como en la Biblioteca.
fn seccion_playlists(
    app: &Yourust,
    playlists: &[Tarjeta],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(titulo_de_seccion("Playlists"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_6()
                .children(
                    playlists
                        .iter()
                        .enumerate()
                        .map(|(indice, playlist)| {
                            dibujar_tarjeta(
                                app,
                                ElementId::named_usize("resultado-playlist", indice),
                                playlist,
                                cx,
                            )
                        }),
                ),
        )
}

// ---- Podcasts ----

/// Los podcasts (programas): un clic abre su página con los episodios
fn seccion_podcasts(
    app: &Yourust,
    podcasts: &[Tarjeta],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(titulo_de_seccion("Podcasts"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_6()
                .children(
                    podcasts
                        .iter()
                        .enumerate()
                        .map(|(indice, podcast)| {
                            dibujar_tarjeta(
                                app,
                                ElementId::named_usize("resultado-podcast", indice),
                                podcast,
                                cx,
                            )
                        }),
                ),
        )
}

/// Los episodios sueltos: "programa • fecha"; un clic hace sonar ese
fn seccion_episodios(
    app: &Yourust,
    episodios: &[Cancion],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(titulo_de_seccion("Episodios"))
        .children(
            episodios
                .iter()
                .enumerate()
                .map(|(indice, episodio)| {
                    let detalle = match &episodio.album {
                        Some(fecha) => format!("{} • {fecha}", episodio.artista),
                        None => episodio
                            .artista
                            .clone(),
                    };
                    fila_episodio(
                        app,
                        "buscado",
                        indice,
                        episodio,
                        detalle,
                        cx,
                        |app, indice, cx| app.tocar_episodio_buscado(indice, cx),
                    )
                }),
        )
}

/// Un álbum: portada, título y "Álbum • 2024" / artista
fn tarjeta_album(
    app: &Yourust,
    indice: usize,
    album: &Album,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let tipo_y_anio = match &album.anio {
        Some(anio) => format!("{} • {anio}", album.tipo),
        None => album
            .tipo
            .clone(),
    };

    div()
        .id(("resultado-album", indice))
        .w(tema::z(TARJETA))
        .flex()
        .flex_col()
        .gap_2()
        .rounded_lg()
        .cursor_pointer()
        .opacity(0.95)
        .hover(|estilo| estilo.opacity(1.0))
        .on_click(cx.listener(move |app, _, _, cx| app.abrir_album(indice, cx)))
        .child(portada::dibujar(
            app.portada_de_album(album),
            TARJETA,
            tema::radio_tarjeta(),
        ))
        // Título
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    album
                        .titulo
                        .clone(),
                ),
        )
        // Artista
        .child(
            div()
                .truncate()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    album
                        .artista
                        .clone(),
                ),
        )
        // Tipo y año
        .child(
            div()
                .truncate()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(tipo_y_anio),
        )
}
