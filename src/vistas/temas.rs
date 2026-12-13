// La ventanita de los temas: una vista previa de cada uno (su fondo, su barra, su
// acento y un "Aa" con su texto) para elegir, los acentos para ponerle uno propio encima,
// y cómo armar un tema propio con un archivo.

use gpui::{AnyElement, Context, ElementId, FontWeight, IntoElement, div, prelude::*, px, rgb};

use crate::app::Yourust;
use crate::tema::{self, Tema};
use crate::vistas::dialogo::{boton_listo, chip, tarjeta};

/// Ancho de la ventanita (más ancha que las otras: es una grilla)
const ANCHO: f32 = 760.0;

/// Lo más alta que queda la grilla antes de hacer scroll
const ALTO_GRILLA: f32 = 420.0;

/// Ancho de cada vista previa
const PREVIA: f32 = 128.0;

/// Los acentos que se ofrecen para poner encima de cualquier tema
const ACENTOS: [u32; 12] = [
    0xff4e45, 0xf97316, 0xf59e0b, 0xfacc15, 0x84cc16, 0x22c55e, 0x14b8a6, 0x38bdf8, 0x3b82f6,
    0x8b5cf6, 0xd946ef, 0xf472b6,
];

pub fn dibujar(_app: &Yourust, cx: &Context<Yourust>) -> AnyElement {
    let actual = tema::tema();
    let acento_propio = tema::acento_propio();
    let todos = tema::temas();
    let hay_propio = todos
        .iter()
        .any(|otro| otro.clave == tema::PROPIO);

    tarjeta("Temas")
        .w(px(ANCHO))
        // La grilla de vistas previas
        .child(
            div()
                .id("grilla-de-temas")
                .max_h(px(ALTO_GRILLA))
                .overflow_y_scroll()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .children(
                    todos
                        .into_iter()
                        .enumerate()
                        .map(|(numero, opcion)| {
                            let elegido = opcion.clave == actual.clave;
                            vista_previa(numero, opcion, elegido, cx)
                        }),
                ),
        )
        // El acento
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Acento"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(chip(
                            "acento-del-tema",
                            "El del tema".into(),
                            acento_propio.is_none(),
                            cx,
                            |app, cx| app.poner_acento(None, cx),
                        ))
                        .children(
                            ACENTOS
                                .iter()
                                .enumerate()
                                .map(|(numero, &color)| {
                                    punto_de_color(numero, color, acento_propio == Some(color), cx)
                                }),
                        ),
                ),
        )
        // El tema propio
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(explicacion_del_tema_propio(hay_propio)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .child(
                    div()
                        .id("volver-a-opciones-desde-temas")
                        .px_4()
                        .py_2()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .hover(|estilo| estilo.text_color(tema::texto()))
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| app.abrir_opciones(cx)))
                        .child("← Opciones"),
                )
                .child(boton_listo(cx)),
        )
        .into_any_element()
}

/// Cómo armar un tema propio (y si ya hay uno)
fn explicacion_del_tema_propio(hay_propio: bool) -> String {
    let archivo = tema::archivo_del_tema_propio()
        .map(|ruta| {
            ruta.display()
                .to_string()
        })
        .unwrap_or_else(|| "~/.config/yourust/tema.json".into());
    let estado = if hay_propio {
        "Está al final de la lista."
    } else {
        "Cuando exista, aparece al final de la lista."
    };
    format!(
        "Tema propio: {archivo} con \"fondo\", \"texto\" y \"acento\" (\"#rrggbb\"), y si quieres \"claro\", \"fondo_ahora_suena\" (animado, degradado, portada o liso), \"redondeo\", \"letra\" (normal, grande o enorme) y \"letra_al_centro\". {estado}"
    )
}

/// La vista previa de un tema: un mini "Ahora suena" con sus colores
fn vista_previa(
    numero: usize,
    opcion: Tema,
    elegido: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let colores = opcion.colores;
    let clave = opcion
        .clave
        .clone();
    let redondeo = opcion
        .redondeo
        .min(12.0);
    let borde = if elegido {
        tema::acento()
    } else {
        tema::borde()
    };

    div()
        .id(ElementId::named_usize("tema", numero))
        .w(px(PREVIA))
        .flex()
        .flex_col()
        .gap_1()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.poner_tema(&clave, cx)))
        .child(
            div()
                .h(px(80.0))
                .rounded(px(redondeo.max(4.0)))
                .overflow_hidden()
                .border_2()
                .border_color(borde)
                .bg(rgb(colores.fondo))
                .flex()
                .flex_col()
                .justify_between()
                // Una portada y dos renglones de letra
                .child(
                    div()
                        .p_2()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(
                            div()
                                .size(px(26.0))
                                .rounded(px(redondeo / 2.0))
                                .bg(rgb(colores.superficie)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(colores.acento))
                                        .child("Aa"),
                                )
                                .child(
                                    div()
                                        .w(px(48.0))
                                        .h(px(4.0))
                                        .rounded_full()
                                        .bg(rgb(colores.texto_suave)),
                                ),
                        ),
                )
                // La barra del reproductor, con su progreso en el acento
                .child(
                    div()
                        .h(px(16.0))
                        .bg(rgb(colores.fondo_barras))
                        .flex()
                        .items_center()
                        .px_2()
                        .child(
                            div()
                                .w(px(56.0))
                                .h(px(3.0))
                                .rounded_full()
                                .bg(rgb(colores.acento)),
                        ),
                ),
        )
        .child(
            div()
                .text_xs()
                .truncate()
                .when(elegido, |nombre| {
                    nombre
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tema::acento())
                })
                .child(opcion.nombre),
        )
}

/// Un acento para elegir: un círculo de su color (con un anillo si es el elegido)
fn punto_de_color(
    numero: usize,
    color: u32,
    elegido: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .id(ElementId::named_usize("acento", numero))
        .size(px(26.0))
        .rounded_full()
        .p(px(3.0))
        .border_2()
        .border_color(if elegido {
            tema::texto()
        } else {
            gpui::Rgba {
                a: 0.0,
                ..tema::texto()
            }
        })
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.poner_acento(Some(color), cx)))
        .child(
            div()
                .size_full()
                .rounded_full()
                .bg(rgb(color)),
        )
}
