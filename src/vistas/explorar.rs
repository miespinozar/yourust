// La página Explorar: estrenos (con "Ver todos"), las canciones más escuchadas (si el
// país las tiene), las listas de éxitos, los artistas del momento y los botones de
// ánimos y géneros. Y la página de un ánimo: sus carruseles de playlists.

use gpui::{Context, ElementId, FontWeight, IntoElement, Rgba, SharedString, div, prelude::*};

use crate::app::{EstadoAnimo, EstadoExplorar, Yourust};
use crate::biblioteca::Tarjeta;
use crate::cancion::Cancion;
use crate::explorar::{Animo, GrupoDeAnimos};
use crate::tema;
use crate::vistas::artista::nombre_de_artista;
use crate::vistas::barra_reproductor::formatear_tiempo;
use crate::vistas::biblioteca::{dibujar_tarjeta, seccion_de_tarjetas};
use crate::vistas::comun::mensaje;
use crate::vistas::{agregar, me_gusta, menu_cancion, portada};

/// Tamaño de la portada de cada canción en la lista
const PORTADA_FILA: f32 = 44.0;

/// Cuántas canciones más escuchadas se muestran (YouTube manda hasta 100)
const CANCIONES_A_LA_VISTA: usize = 20;

/// Ancho de los botones de ánimos y géneros
const ANCHO_ANIMO: f32 = 190.0;

// ---- Explorar ------------------------------------------------------------------

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let contenido = div()
        .flex()
        .flex_col()
        .gap_8();

    let listo = match &app.explorar {
        EstadoExplorar::Listo(listo) => listo,
        EstadoExplorar::Nada | EstadoExplorar::Cargando => {
            return contenido.child(mensaje("Trayendo lo nuevo de YouTube Music…"));
        }
        EstadoExplorar::Error(error) => {
            return contenido.child(mensaje(&format!("No se pudo abrir Explorar: {error}")));
        }
    };

    contenido
        .when(
            !listo
                .todos_los_estrenos
                .is_empty(),
            |contenido| {
                let estrenos = if app.todos_los_estrenos {
                    &listo.todos_los_estrenos
                } else {
                    &listo.estrenos
                };
                let hay_mas = listo
                    .todos_los_estrenos
                    .len()
                    > listo
                        .estrenos
                        .len();
                contenido.child(seccion_estrenos(app, estrenos, hay_mas, cx))
            },
        )
        .when(
            !listo
                .canciones
                .is_empty(),
            |contenido| contenido.child(seccion_canciones(app, &listo.canciones, cx)),
        )
        .when(
            !listo
                .listas
                .is_empty(),
            |contenido| {
                contenido.child(seccion_de_tarjetas(
                    app,
                    "Listas de éxitos",
                    "explorar-lista",
                    &listo.listas,
                    cx,
                ))
            },
        )
        .when(
            !listo
                .artistas
                .is_empty(),
            |contenido| {
                contenido.child(seccion_de_tarjetas(
                    app,
                    "Artistas del momento",
                    "explorar-artista",
                    &listo.artistas,
                    cx,
                ))
            },
        )
        .children(
            listo
                .animos
                .iter()
                .enumerate()
                .map(|(numero, grupo)| seccion_animos(numero, grupo, cx)),
        )
}

/// El título de una sección, con algo a la derecha (o nada)
fn titulo(texto: &str) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(texto.to_owned())),
        )
}

// ---- Estrenos ----

fn seccion_estrenos(
    app: &Yourust,
    estrenos: &[Tarjeta],
    hay_mas: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let texto_del_boton = if app.todos_los_estrenos {
        "Ver menos"
    } else {
        "Ver todos"
    };

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(titulo("Estrenos").when(hay_mas, |titulo| {
            titulo.child(
                div()
                    .id("ver-todos-los-estrenos")
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tema::texto_suave())
                    .hover(|estilo| estilo.text_color(tema::texto()))
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| app.alternar_estrenos(cx)))
                    .child(texto_del_boton),
            )
        }))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_6()
                .children(
                    estrenos
                        .iter()
                        .enumerate()
                        .map(|(indice, tarjeta)| {
                            dibujar_tarjeta(
                                app,
                                ElementId::named_usize("explorar-estreno", indice),
                                tarjeta,
                                cx,
                            )
                        }),
                ),
        )
}

// ---- Canciones más escuchadas ----

fn seccion_canciones(
    app: &Yourust,
    canciones: &[Cancion],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(titulo("Canciones más escuchadas"))
        .children(
            canciones
                .iter()
                .take(CANCIONES_A_LA_VISTA)
                .enumerate()
                .map(|(indice, cancion)| fila_cancion(app, indice, cancion, cx)),
        )
}

/// Una canción: puesto, portada, título y artista, me gusta, agregar y duración
fn fila_cancion(
    app: &Yourust,
    indice: usize,
    cancion: &Cancion,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .id(("cancion-de-explorar", indice))
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_cancion_de_explorar(indice, cx)))
        // Su puesto en el ranking
        .child(
            div()
                .w(tema::z(24.0))
                .flex()
                .justify_end()
                .text_sm()
                .font_weight(FontWeight::BOLD)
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
                .child(
                    nombre_de_artista(
                        ("artista-de-explorar", indice),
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
        .children(me_gusta::boton(
            app,
            ("me-gusta-de-explorar", indice),
            cancion,
            16.0,
            cx,
        ))
        .children(agregar::boton(
            app,
            ("agregar-de-explorar", indice),
            cancion,
            16.0,
            cx,
        ))
        // Más opciones (tocar a continuación, a la cola, radio…)
        .child(menu_cancion::boton(
            ("menu-de-explorar", indice),
            cancion,
            16.0,
            cx,
        ))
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

// ---- Ánimos y géneros ----

/// Un grupo ("Estados de ánimo y momentos", "Géneros"): una grilla de botones
fn seccion_animos(numero: usize, grupo: &GrupoDeAnimos, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(titulo(&grupo.titulo))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .children(
                    grupo
                        .animos
                        .iter()
                        .enumerate()
                        .map(|(indice, animo)| boton_animo(numero, indice, animo, cx)),
                ),
        )
}

/// Un botón con la rayita de color a la izquierda, como en YouTube Music
fn boton_animo(
    grupo: usize,
    indice: usize,
    animo: &Animo,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let params = animo
        .params
        .clone();
    div()
        .id(ElementId::named_usize(format!("animo-{grupo}"), indice))
        .w(tema::z(ANCHO_ANIMO))
        .h(tema::z(48.0))
        .flex()
        .flex_row()
        .items_center()
        .rounded_md()
        .overflow_hidden()
        .bg(tema::superficie())
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.abrir_animo(&params, cx)))
        // La rayita
        .child(
            div()
                .w(tema::z(6.0))
                .h_full()
                .bg(color_de(animo.color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .px_3()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    animo
                        .titulo
                        .clone(),
                ),
        )
}

/// Un color ARGB de YouTube (0xAARRGGBB) para GPUI. Sin color, el acento.
pub fn color_de(argb: u32) -> Rgba {
    if argb == 0 {
        return tema::acento();
    }
    let canal = |corrimiento: u32| ((argb >> corrimiento) & 0xff) as f32 / 255.0;
    Rgba {
        r: canal(16),
        g: canal(8),
        b: canal(0),
        a: canal(24),
    }
}

// ---- La página de un ánimo -----------------------------------------------------

pub fn dibujar_animo(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let contenido = div()
        .flex()
        .flex_col()
        .gap_8()
        .child(
            div()
                .id("volver-del-animo")
                .text_sm()
                .text_color(tema::texto_suave())
                .hover(|estilo| estilo.text_color(tema::texto()))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.volver_del_animo(cx)))
                .child("← Volver"),
        );

    match &app.animo {
        EstadoAnimo::Listo(pagina) => contenido
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child(
                        pagina
                            .titulo
                            .clone(),
                    ),
            )
            .children(
                pagina
                    .estantes
                    .iter()
                    .enumerate()
                    .map(|(numero, estante)| {
                        seccion_de_tarjetas(
                            app,
                            &estante.titulo,
                            &format!("animo-estante-{numero}"),
                            &estante.tarjetas,
                            cx,
                        )
                    }),
            ),
        EstadoAnimo::Cargando(_) | EstadoAnimo::Nada => contenido.child(mensaje("Cargando…")),
        EstadoAnimo::Error(error) => {
            contenido.child(mensaje(&format!("No se pudo abrir: {error}")))
        }
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_colores_de_youtube_vienen_en_argb() {
        // 4288988671 = 0xFFA4C5FF
        let color = color_de(4288988671);
        assert_eq!(color.a, 1.0);
        assert!((color.r - 0xa4 as f32 / 255.0).abs() < 1e-6);
        assert!((color.g - 0xc5 as f32 / 255.0).abs() < 1e-6);
        assert_eq!(color.b, 1.0);
    }

    #[test]
    fn sin_color_queda_el_acento() {
        assert_eq!(color_de(0), tema::acento());
    }
}
