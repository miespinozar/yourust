// La biblioteca de la cuenta (página Biblioteca) y los carruseles del inicio de la
// cuenta (página Inicio). Sin sesión, la Biblioteca invita a entrar.
// Un clic en una canción la hace sonar; en un álbum o playlist, la carga y suena.

use gpui::{Context, ElementId, FontWeight, IntoElement, SharedString, div, prelude::*};

use crate::app::{EstadoBiblioteca, EstadoCuenta, Yourust};
use crate::biblioteca::{Estante, Tarjeta};
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::barra_reproductor::formatear_tiempo;
use crate::vistas::portada;
use crate::vistas::{agregar, me_gusta};

/// Tamaño de las tarjetas (como las de la búsqueda)
const TARJETA: f32 = 160.0;

/// Tamaño de la portada de cada canción en la lista
const PORTADA_FILA: f32 = 44.0;

// ---- Página Biblioteca ---------------------------------------------------------

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let contenido = div()
        .flex()
        .flex_col()
        .gap_8();

    let cargada = match &app.biblioteca {
        EstadoBiblioteca::Lista(cargada) => cargada,
        EstadoBiblioteca::Cargando => return contenido.child(mensaje("Trayendo tu biblioteca…")),
        EstadoBiblioteca::Nada => {
            let texto = match app.cuenta {
                EstadoCuenta::Revisando | EstadoCuenta::Entrando => "Revisando tu cuenta…",
                _ => {
                    "Entra con tu cuenta de YouTube (abajo a la izquierda) para ver tus canciones, playlists y álbumes."
                }
            };
            return contenido.child(mensaje(texto));
        }
    };

    contenido
        // Crear una playlist (se abre la ventanita del nombre) y el historial
        .child(botones_de_arriba(cx))
        .when(
            !cargada
                .playlists
                .is_empty(),
            |contenido| {
                contenido.child(seccion_de_tarjetas(
                    app,
                    "Tus playlists",
                    "playlist",
                    &cargada.playlists,
                    cx,
                ))
            },
        )
        .when(
            !cargada
                .albumes
                .is_empty(),
            |contenido| {
                contenido.child(seccion_de_tarjetas(
                    app,
                    "Tus álbumes",
                    "album",
                    &cargada.albumes,
                    cx,
                ))
            },
        )
        .when(
            !cargada
                .podcasts
                .is_empty(),
            |contenido| {
                contenido.child(seccion_de_tarjetas(
                    app,
                    "Tus podcasts",
                    "podcast",
                    &cargada.podcasts,
                    cx,
                ))
            },
        )
        .child(seccion_gustadas(app, &cargada.gustadas, cx))
}

/// Arriba de todo: "+ Nueva playlist" e "Historial"
fn botones_de_arriba(cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .gap_2()
        .child(
            boton_de_arriba("nueva-playlist", Icono::Mas, "Nueva playlist")
                .on_click(cx.listener(|app, _, window, cx| app.abrir_nueva(None, window, cx))),
        )
        .child(
            boton_de_arriba("abrir-historial", Icono::Historial, "Historial")
                .on_click(cx.listener(|app, _, _, cx| app.abrir_historial(cx))),
        )
}

/// Un botón con borde, su ícono y su nombre
fn boton_de_arriba(
    id: &'static str,
    icono: Icono,
    nombre: &'static str,
) -> gpui::Stateful<gpui::Div> {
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
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .child(icono.dibujar(16.0, tema::texto()))
        .child(nombre)
}

/// "Canciones que te gustan": una fila por canción
fn seccion_gustadas(
    app: &Yourust,
    canciones: &[Cancion],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(titulo_de_seccion("Canciones que te gustan"))
        .when(canciones.is_empty(), |seccion| {
            seccion.child(mensaje("Todavía no le diste me gusta a ninguna canción."))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .children(
                    canciones
                        .iter()
                        .enumerate()
                        .map(|(indice, cancion)| {
                            fila_cancion(app, "gustada", indice, cancion, cx, |app, indice, cx| {
                                app.tocar_gustada(indice, cx)
                            })
                        }),
                ),
        )
}

/// Una canción en una lista (las que te gustan, el historial): portada, título,
/// "artista • álbum", me gusta, agregar a playlist y duración. `clave` distingue sus
/// botones de los de otras listas; un clic en la fila llama a `tocar` con su número.
pub fn fila_cancion(
    app: &Yourust,
    clave: &'static str,
    indice: usize,
    cancion: &Cancion,
    cx: &Context<Yourust>,
    tocar: impl Fn(&mut Yourust, usize, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    let detalle = match &cancion.album {
        Some(album) => format!("{} • {album}", cancion.artista),
        None => cancion
            .artista
            .clone(),
    };

    div()
        .id(ElementId::named_usize(format!("{clave}-cancion"), indice))
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| tocar(app, indice, cx)))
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
                        .child(
                            cancion
                                .titulo
                                .clone(),
                        ),
                )
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(detalle),
                ),
        )
        // Me gusta
        .children(me_gusta::boton(
            app,
            ElementId::named_usize(format!("{clave}-me-gusta"), indice),
            cancion,
            16.0,
            cx,
        ))
        .children(agregar::boton(
            app,
            ElementId::named_usize(format!("{clave}-agregar"), indice),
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

// ---- Inicio de la cuenta -------------------------------------------------------

/// Los carruseles del inicio de la cuenta, si hay sesión y ya llegaron
pub fn estantes_del_inicio(app: &Yourust, cx: &Context<Yourust>) -> Option<impl IntoElement> {
    let EstadoBiblioteca::Lista(cargada) = &app.biblioteca else {
        return None;
    };
    if cargada
        .inicio
        .is_empty()
    {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap_8()
            .children(
                cargada
                    .inicio
                    .iter()
                    .enumerate()
                    .map(|(numero, estante)| dibujar_estante(app, numero, estante, cx)),
            ),
    )
}

fn dibujar_estante(
    app: &Yourust,
    numero: usize,
    estante: &Estante,
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    let nombre = format!("estante-{numero}");
    seccion_de_tarjetas(app, &estante.titulo, &nombre, &estante.tarjetas, cx)
}

// ---- Piezas --------------------------------------------------------------------

/// Un título y sus tarjetas, que bajan de línea si no caben
pub(crate) fn seccion_de_tarjetas(
    app: &Yourust,
    titulo: &str,
    nombre: &str,
    tarjetas: &[Tarjeta],
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(titulo.to_owned())),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_6()
                .children(
                    tarjetas
                        .iter()
                        .enumerate()
                        .map(|(indice, tarjeta)| {
                            dibujar_tarjeta(
                                app,
                                ElementId::named_usize(nombre.to_owned(), indice),
                                tarjeta,
                                cx,
                            )
                        }),
                ),
        )
}

/// Una tarjeta: portada, título y subtítulo. Un clic la hace sonar.
pub(crate) fn dibujar_tarjeta(
    app: &Yourust,
    id: ElementId,
    tarjeta: &Tarjeta,
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    let imagen = app.portada_de_tarjeta(tarjeta);
    let para_el_clic = tarjeta.clone();

    div()
        .id(id)
        .w(tema::z(TARJETA))
        .flex()
        .flex_col()
        .gap_2()
        .cursor_pointer()
        .opacity(0.95)
        .hover(|estilo| estilo.opacity(1.0))
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_tarjeta(&para_el_clic, cx)))
        .child(portada::dibujar(imagen, TARJETA, tema::radio_tarjeta()))
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    tarjeta
                        .titulo
                        .clone(),
                ),
        )
        .child(
            div()
                .truncate()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    tarjeta
                        .subtitulo
                        .clone(),
                ),
        )
}

fn titulo_de_seccion(texto: &'static str) -> impl IntoElement {
    div()
        .text_xl()
        .font_weight(FontWeight::BOLD)
        .child(texto)
}

fn mensaje(texto: &str) -> impl IntoElement {
    div()
        .text_color(tema::texto_suave())
        .child(SharedString::from(texto.to_owned()))
}
