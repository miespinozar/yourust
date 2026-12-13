// La pantalla "Ahora suena": la portada grande y la letra de la canción.
// Con letra sincronizada, la línea que se está cantando queda en rojo y centrada,
// las demás apagadas, y un clic en una línea salta a ese punto (como el karaoke de
// ytm-rs, sin la animación palabra por palabra: LRCLib trae tiempos por línea).
// Se abre con un clic en la portada o el título del reproductor de abajo.
// Detrás va el fondo animado con los colores de la portada (ver fondo.rs).

use std::time::Duration;

use gpui::{
    Context, FontWeight, HighlightStyle, IntoElement, ScrollHandle, StyledText, div, point,
    prelude::*, px,
};

use crate::app::{EstadoLetra, Yourust};
use crate::fondo;
use crate::karaoke;
use crate::letras::{Letra, Linea};
use crate::tema::{self, TamanoLetra};
use crate::vistas::artista::nombre_de_artista;
use crate::vistas::{agregar, me_gusta, portada};

/// Tamaño de la portada grande
const PORTADA: f32 = 320.0;

/// Espacio arriba y abajo de la letra, para que la primera y la última línea
/// también puedan quedar al centro
const MARGEN_LETRA: f32 = 220.0;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        // Ocupa el resto del ancho
        .flex_1()
        .h_full()
        .min_w_0()
        .relative()
        // Atrás: el fondo animado, que llena todo
        .child(
            div()
                .absolute()
                .size_full()
                .child(fondo::dibujar_segun_tema(
                    &app.paleta_actual(),
                    app.segundos(),
                    app.cola
                        .actual()
                        .and_then(|cancion| app.portada_de(cancion)),
                )),
        )
        // Adelante: portada a la izquierda, letra a la derecha
        .child(
            div()
                .size_full()
                .relative()
                .flex()
                .flex_row()
                .gap_12()
                .px_12()
                .child(cancion(app, cx))
                .child(letra(app, cx)),
        )
}

/// Izquierda: volver, portada grande, título y artista
fn cancion(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let actual = app
        .cola
        .actual();
    let imagen = actual.and_then(|cancion| app.portada_de(cancion));
    let corazon =
        actual.and_then(|cancion| me_gusta::boton(app, "me-gusta-ahora-suena", cancion, 24.0, cx));
    let agregar_a_playlist =
        actual.and_then(|cancion| agregar::boton(app, "agregar-ahora-suena", cancion, 24.0, cx));
    let (titulo, artista, artista_id) = actual
        .map(|cancion| {
            (
                cancion
                    .titulo
                    .clone(),
                cancion
                    .artista
                    .clone(),
                cancion
                    .artista_id
                    .clone(),
            )
        })
        .unwrap_or_default();

    div()
        .w(px(PORTADA))
        .flex_none()
        .flex()
        .flex_col()
        .justify_center()
        .gap_4()
        // Volver a donde se estaba
        .child(
            div()
                .id("volver")
                .text_sm()
                .text_color(tema::texto_suave())
                .hover(|estilo| estilo.text_color(tema::texto()))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.alternar_ahora_suena(cx)))
                .child("← Volver"),
        )
        .child(portada::dibujar(imagen, PORTADA))
        // Título y me gusta
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_2xl()
                        .font_weight(FontWeight::BOLD)
                        .child(titulo),
                )
                .children(corazon)
                .children(agregar_a_playlist),
        )
        .child(nombre_de_artista(
            "artista-de-ahora-suena",
            artista,
            artista_id,
            cx,
        ))
}

/// Derecha: la letra, o por qué no hay
fn letra(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let contenedor = div()
        .flex_1()
        .h_full()
        .min_w_0()
        .flex()
        .flex_col();

    match app.estado_letra() {
        None => contenedor.child(aviso("Esta canción no tiene letra.")),
        Some(EstadoLetra::Buscando) => contenedor.child(aviso("Buscando la letra…")),
        Some(EstadoLetra::Fallo(error)) => {
            contenedor.child(aviso(&format!("No se pudo buscar la letra: {error}")))
        }
        Some(EstadoLetra::Lista(None)) => {
            contenedor.child(aviso("No encontré la letra de esta canción."))
        }
        Some(EstadoLetra::Lista(Some(letra))) => {
            let posicion = app
                .audio
                .estado
                .posicion();
            let actual = letra.linea_actual(posicion);
            contenedor
                .child(lineas(letra, actual, posicion, &app.scroll_letra, cx))
                .child(
                    div()
                        .py_2()
                        .text_xs()
                        .text_color(tema::texto_suave())
                        .child(if letra.sincronizada {
                            "Letra de LRCLib"
                        } else {
                            "Letra de LRCLib (sin tiempos)"
                        }),
                )
        }
    }
}

fn aviso(texto: &str) -> impl IntoElement {
    div()
        .flex_1()
        .flex()
        .items_center()
        .text_color(tema::texto_suave())
        .child(texto.to_owned())
}

/// Las líneas, en una columna con scroll. Cada línea es un hijo directo del
/// contenedor: así el `ScrollHandle` sabe dónde quedó cada una (para centrarla).
fn lineas(
    letra: &Letra,
    actual: Option<usize>,
    posicion: Duration,
    scroll: &ScrollHandle,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .id("letra")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .gap_3()
        .pt(px(MARGEN_LETRA))
        .pb(px(MARGEN_LETRA))
        .children(
            letra
                .lineas
                .iter()
                .enumerate()
                .map(|(indice, linea)| {
                    let es_la_actual = Some(indice) == actual;
                    // La actual en rojo; sin tiempos, todas normales; con tiempos, las demás apagadas
                    let color = if es_la_actual {
                        tema::acento()
                    } else if letra.sincronizada {
                        tema::texto_suave()
                    } else {
                        tema::texto()
                    };
                    let apagada = letra.sincronizada && !es_la_actual;
                    // Las pausas instrumentales vienen vacías
                    let texto = if linea
                        .texto
                        .is_empty()
                    {
                        "♪".to_owned()
                    } else {
                        linea
                            .texto
                            .clone()
                    };
                    // Palabra por palabra: la actual se va pintando a medida que se canta
                    let karaoke = (es_la_actual
                        && !linea
                            .palabras
                            .is_empty())
                    .then(|| texto_cantado(linea, posicion));

                    div()
                        .id(("linea", indice))
                        // El tamaño y la alineación dependen del tema
                        .text_size(px(tamano_de_letra()))
                        .when(tema::letra_al_centro(), |linea| linea.text_center())
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .when(apagada, |linea| linea.opacity(0.6))
                        // Un clic en una línea con tiempo salta ahí
                        .when(
                            linea
                                .inicio
                                .is_some(),
                            |linea| {
                                linea
                                    .cursor_pointer()
                                    .hover(|estilo| estilo.opacity(1.0))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.saltar_a_linea(indice, cx)
                                    }))
                            },
                        )
                        .when_some(karaoke, |linea, cantado| linea.child(cantado))
                        .when(
                            !es_la_actual
                                || linea
                                    .palabras
                                    .is_empty(),
                            |linea| linea.child(texto),
                        )
                }),
        )
}

/// La línea que suena, palabra por palabra: lo ya cantado en rojo, la palabra que suena
/// pintándose letra por letra, y lo que falta en blanco apagado. Es un solo texto (con
/// colores por tramo), así se corta en varias filas igual que las demás líneas.
fn texto_cantado(linea: &Linea, posicion: Duration) -> StyledText {
    let texto: String = linea
        .palabras
        .iter()
        .map(|palabra| {
            palabra
                .texto
                .as_str()
        })
        .collect();
    let cantado = karaoke::cantado_hasta(&linea.palabras, posicion).min(texto.len());
    let estilo = |color: gpui::Rgba| HighlightStyle {
        color: Some(color.into()),
        ..HighlightStyle::default()
    };
    let mut tramos = Vec::new();
    if cantado > 0 {
        tramos.push((0..cantado, estilo(tema::acento())));
    }
    if cantado < texto.len() {
        tramos.push((
            cantado..texto.len(),
            estilo(gpui::Rgba {
                a: 0.55,
                ..tema::texto()
            }),
        ));
    }
    StyledText::new(texto).with_highlights(tramos)
}

/// El tamaño de la letra, según el tema
fn tamano_de_letra() -> f32 {
    match tema::tamano_letra() {
        TamanoLetra::Normal => 24.0,
        TamanoLetra::Grande => 30.0,
        TamanoLetra::Enorme => 38.0,
    }
}

// ---- Centrar la línea actual ---------------------------------------------------

/// Deja la línea `indice` al centro de la columna de la letra.
/// GPUI anota dónde quedó cada línea como si no hubiera scroll; con eso se calcula
/// cuánto desplazar.
pub fn centrar_linea(scroll: &ScrollHandle, indice: usize) {
    let Some(linea) = scroll.bounds_for_item(indice) else {
        return;
    };
    let vista = scroll.bounds();
    let desplazamiento = desplazamiento_para_centrar(
        f32::from(linea.top() - vista.top()),
        f32::from(
            linea
                .size
                .height,
        ),
        f32::from(
            vista
                .size
                .height,
        ),
        f32::from(
            scroll
                .max_offset()
                .y,
        ),
    );
    scroll.set_offset(point(px(0.0), px(desplazamiento)));
}

/// Cuánto desplazar (hacia arriba, negativo, como lo cuenta GPUI) para que una línea
/// que empieza en `arriba` (medido desde el borde de arriba, sin scroll) y mide `alto`
/// quede al centro de una vista de `alto_vista`, sin pasarse de `maximo`
fn desplazamiento_para_centrar(arriba: f32, alto: f32, alto_vista: f32, maximo: f32) -> f32 {
    let centro_de_la_linea = arriba + alto / 2.0;
    let queremos = centro_de_la_linea - alto_vista / 2.0;
    -queremos.clamp(0.0, maximo.max(0.0))
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_linea_del_medio_queda_al_centro() {
        // Línea en 1000 px que mide 40: su centro (1020) va al centro de 600 (300)
        assert_eq!(
            desplazamiento_para_centrar(1000.0, 40.0, 600.0, 5000.0),
            -720.0
        );
    }

    #[test]
    fn las_primeras_lineas_no_desplazan_hacia_abajo() {
        assert_eq!(desplazamiento_para_centrar(100.0, 40.0, 600.0, 5000.0), 0.0);
    }

    #[test]
    fn las_ultimas_lineas_no_se_pasan_del_final() {
        assert_eq!(
            desplazamiento_para_centrar(5500.0, 40.0, 600.0, 5000.0),
            -5000.0
        );
        // Sin nada que desplazar
        assert_eq!(desplazamiento_para_centrar(500.0, 40.0, 600.0, 0.0), 0.0);
    }
}
