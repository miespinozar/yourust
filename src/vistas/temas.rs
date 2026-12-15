// La ventanita de los temas: una vista previa de cada uno (su fondo, su barra, su
// acento y un "Aa" con su texto) para elegir, los acentos para ponerle uno propio encima,
// el efecto de la letra, la fuente (con su propia lista) y cómo armar un tema propio
// con un archivo.

use gpui::{AnyElement, Context, ElementId, FontWeight, IntoElement, div, prelude::*, rgb};

use crate::app::Yourust;
use crate::tema::{self, EfectoLetra, Modo, Tema, Vidrio};
use crate::vistas::dialogo::{boton_listo, chip, tarjeta};

/// Ancho de la ventanita (más ancha que las otras: es una grilla)
const ANCHO: f32 = 760.0;

/// Lo más alta que queda la lista de fuentes antes de hacer scroll (su ventanita es
/// corta: no hay otro scroll afuera que se mueva junto)
const ALTO_FUENTES: f32 = 420.0;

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
        .w(tema::z(ANCHO))
        // Claro u oscuro, y sólido o vidrio: primero, porque las vistas previas se ven así
        .child(seccion_modo(cx))
        .child(seccion_vidrio(cx))
        // La grilla de vistas previas, entera: la ventanita es la que se recorre. Un
        // scroll adentro de otro no sirve en GPUI: la ruedita mueve los dos a la vez.
        .child(
            div()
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
        // El efecto de la letra
        .child(seccion_efecto(cx))
        // La fuente
        .child(seccion_fuente(cx))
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

/// Claro, oscuro o como el sistema. Vale para cualquier tema.
fn seccion_modo(cx: &Context<Yourust>) -> impl IntoElement {
    let elegido = tema::modo();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Modo"),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .children(
                    Modo::TODOS
                        .iter()
                        .enumerate()
                        .map(|(numero, &modo)| {
                            chip(
                                ElementId::named_usize("modo", numero),
                                modo.nombre()
                                    .to_owned(),
                                elegido == modo,
                                cx,
                                move |app, cx| app.poner_modo(modo, cx),
                            )
                        }),
                ),
        )
}

/// Sólido o vidrio y, con el vidrio, cuánta transparencia. Vale para cualquier tema.
fn seccion_vidrio(cx: &Context<Yourust>) -> impl IntoElement {
    let elegido = tema::vidrio();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Fondo de la ventana"),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(chip(
                    "fondo-solido",
                    "Sólido".into(),
                    elegido.is_none(),
                    cx,
                    |app, cx| app.poner_vidrio(None, cx),
                ))
                .child(chip(
                    "fondo-vidrio",
                    "Vidrio".into(),
                    elegido.is_some(),
                    cx,
                    // Al prenderlo, con transparencia media
                    move |app, cx| app.poner_vidrio(Some(elegido.unwrap_or(Vidrio::Medio)), cx),
                )),
        )
        // La transparencia, solo con el vidrio
        .when(elegido.is_some(), |seccion| {
            seccion.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(tema::texto_suave())
                            .child("Transparencia"),
                    )
                    .children(
                        Vidrio::TODOS
                            .iter()
                            .enumerate()
                            .map(|(numero, &vidrio)| {
                                chip(
                                    ElementId::named_usize("vidrio", numero),
                                    vidrio
                                        .nombre()
                                        .to_owned(),
                                    elegido == Some(vidrio),
                                    cx,
                                    move |app, cx| app.poner_vidrio(Some(vidrio), cx),
                                )
                            }),
                    ),
            )
        })
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    "El vidrio deja ver el escritorio desenfocado detrás de la app. \
                     Necesita el efecto Desenfoque de KDE (Preferencias del sistema › \
                     Gestión de ventanas › Efectos del escritorio).",
                ),
        )
}

fn seccion_efecto(cx: &Context<Yourust>) -> impl IntoElement {
    let elegido = tema::efecto_elegido();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Efecto de la letra"),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(chip(
                    "efecto-del-tema",
                    "El del tema".into(),
                    elegido.is_none(),
                    cx,
                    |app, cx| app.poner_efecto_letra(None, cx),
                ))
                .children(
                    EfectoLetra::TODOS
                        .iter()
                        .enumerate()
                        .map(|(numero, &efecto)| {
                            chip(
                                ElementId::named_usize("efecto", numero),
                                efecto
                                    .nombre()
                                    .to_owned(),
                                elegido == Some(efecto),
                                cx,
                                move |app, cx| app.poner_efecto_letra(Some(efecto), cx),
                            )
                        }),
                ),
        )
}

fn seccion_fuente(cx: &Context<Yourust>) -> impl IntoElement {
    let elegida = tema::fuente_elegida();
    let en_uso = tema::fuente();
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Fuente"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(if elegida.is_some() {
                            format!("{en_uso} (elegida)")
                        } else {
                            format!("{en_uso} (la del tema)")
                        }),
                ),
        )
        .when(elegida.is_some(), |fila| {
            fila.child(chip(
                "fuente-del-tema",
                "La del tema".into(),
                false,
                cx,
                |app, cx| app.poner_fuente(None, cx),
            ))
        })
        .child(chip(
            "elegir-fuente",
            "Elegir ›".into(),
            false,
            cx,
            |app, cx| app.abrir_fuentes(cx),
        ))
}

/// La lista de fuentes instaladas, cada una escrita con ella misma
pub fn dibujar_fuentes(_app: &Yourust, cx: &Context<Yourust>) -> AnyElement {
    let elegida = tema::fuente_elegida();
    let fuentes = tema::fuentes_para_elegir();
    tarjeta("Fuente")
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(format!(
                    "{} fuentes instaladas. Elige una para toda la app (encima del tema).",
                    fuentes.len()
                )),
        )
        .child(
            div()
                .id("lista-de-fuentes")
                .max_h(tema::z(ALTO_FUENTES))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .child(fila_de_fuente(0, None, elegida.is_none(), cx))
                .children(
                    fuentes
                        .into_iter()
                        .enumerate()
                        .map(|(numero, fuente)| {
                            let es_la_elegida = elegida.as_deref() == Some(fuente.as_str());
                            fila_de_fuente(numero + 1, Some(fuente), es_la_elegida, cx)
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .child(
                    div()
                        .id("volver-a-temas")
                        .px_4()
                        .py_2()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .hover(|estilo| estilo.text_color(tema::texto()))
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| app.abrir_temas(cx)))
                        .child("← Temas"),
                )
                .child(boton_listo(cx)),
        )
        .into_any_element()
}

/// Una fuente de la lista (o "la del tema", con `None`), escrita con ella misma
fn fila_de_fuente(
    numero: usize,
    fuente: Option<String>,
    elegida: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let nombre = fuente
        .clone()
        .unwrap_or_else(|| "La del tema".to_owned());
    let para_el_clic = fuente.clone();
    div()
        .id(ElementId::named_usize("fuente", numero))
        .px_3()
        .py_2()
        .rounded_lg()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .when(elegida, |fila| fila.bg(tema::superficie_hover()))
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.poner_fuente(para_el_clic.clone(), cx)))
        .child(
            div()
                .when_some(fuente, |texto, fuente| texto.font_family(fuente))
                .when(elegida, |texto| {
                    texto
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tema::acento())
                })
                .child(nombre),
        )
        .when(elegida, |fila| {
            fila.child(
                div()
                    .text_xs()
                    .text_color(tema::texto_suave())
                    .child("✓"),
            )
        })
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
        "Tema propio: {archivo}, con el mismo formato de los temas de la app (assets/temas en el repo): \"fondo\", \"texto\" y \"acento\" (\"#rrggbb\", \"portada\" o \"sistema\") y, si quieres, los fondos, las barras, los radios, la letra y la fuente. {estado}"
    )
}

/// La vista previa de un tema: un mini "Ahora suena" con sus colores
fn vista_previa(
    numero: usize,
    opcion: Tema,
    elegido: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    // Como se vería con el modo puesto (claro u oscuro)
    let colores = tema::colores_con_modo(&opcion);
    let clave = opcion
        .clave
        .clone();
    let redondeo = opcion
        .radios
        .tarjeta
        .min(12.0);
    // "por a-dogann", para los de la comunidad
    let credito = (!opcion
        .autores
        .is_empty())
    .then(|| {
        format!(
            "por {}",
            opcion
                .autores
                .join(", ")
        )
    });
    let borde = if elegido {
        tema::acento()
    } else {
        tema::borde()
    };

    div()
        .id(ElementId::named_usize("tema", numero))
        .w(tema::z(PREVIA))
        .flex()
        .flex_col()
        .gap_1()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.poner_tema(&clave, cx)))
        .child(
            div()
                .h(tema::z(80.0))
                .rounded(tema::z(redondeo.max(4.0)))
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
                                .size(tema::z(26.0))
                                .rounded(tema::z(redondeo / 2.0))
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
                                        .w(tema::z(48.0))
                                        .h(tema::z(4.0))
                                        .rounded_full()
                                        .bg(rgb(colores.texto_suave)),
                                ),
                        ),
                )
                // La barra del reproductor, con su progreso en el acento
                .child(
                    div()
                        .h(tema::z(16.0))
                        .bg(rgb(colores.fondo_barras))
                        .flex()
                        .items_center()
                        .px_2()
                        .child(
                            div()
                                .w(tema::z(56.0))
                                .h(tema::z(3.0))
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
        .when_some(credito, |vista, credito| {
            vista.child(
                div()
                    .text_xs()
                    .truncate()
                    .text_color(tema::texto_suave())
                    .child(credito),
            )
        })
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
        .size(tema::z(26.0))
        .rounded_full()
        .p(tema::z(3.0))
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
