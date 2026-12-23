// Lo de los temas en el panel de ajustes (ver vistas/ajustes.rs): una vista previa de
// cada uno (su fondo, su barra, su acento y un "Aa" con su texto) para elegir, los
// acentos para ponerle uno propio encima y cómo armar un tema propio con un archivo. Y,
// para la sección Apariencia, el efecto de la letra y la fuente (con su propia lista).

use gpui::{AnyElement, Context, ElementId, FontWeight, IntoElement, div, prelude::*, rgb};

use crate::app::Yourust;
use crate::tema::{self, EfectoLetra, Modo, Tema, Vidrio};
use crate::vistas::ajustes::FilaAjuste;
use crate::vistas::dialogo::chip;

/// Cómo se llama el vidrio: en Windows es el acrílico (el desenfoque de lo de atrás)
#[cfg(windows)]
const NOMBRE_DEL_VIDRIO: &str = "Acrílico";
#[cfg(not(windows))]
const NOMBRE_DEL_VIDRIO: &str = "Vidrio";

/// Qué es cada fondo, debajo de las opciones
#[cfg(windows)]
const EXPLICACION_DEL_FONDO: &str = "El acrílico deja ver desenfocado lo que hay detrás de la \
     app. La Mica (desde Windows 11 22H2) tiñe la ventana con tu fondo de pantalla, como \
     el Explorador y la Configuración; la alternativa lo tiñe más.";
#[cfg(not(windows))]
const EXPLICACION_DEL_FONDO: &str = "El vidrio deja ver el escritorio desenfocado detrás de \
     la app. Necesita el efecto Desenfoque de KDE (Preferencias del sistema › Gestión de \
     ventanas › Efectos del escritorio).";

/// Ancho de cada vista previa
const PREVIA: f32 = 128.0;

/// Los acentos que se ofrecen para poner encima de cualquier tema
const ACENTOS: [u32; 12] = [
    0xff4e45, 0xf97316, 0xf59e0b, 0xfacc15, 0x84cc16, 0x22c55e, 0x14b8a6, 0x38bdf8, 0x3b82f6,
    0x8b5cf6, 0xd946ef, 0xf472b6,
];

/// Las filas de la sección Temas (ver vistas/ajustes.rs): claro u oscuro, sólido o
/// vidrio (primero, porque las vistas previas se ven así), la grilla de temas, el acento
/// y el tema propio
pub fn filas(cx: &Context<Yourust>) -> Vec<FilaAjuste> {
    vec![
        FilaAjuste::nueva("Modo", "claro oscuro sistema", seccion_modo(cx)),
        FilaAjuste::nueva(
            "Vidrio",
            "transparente desenfoque sólido mica acrílico fondo",
            seccion_vidrio(cx),
        ),
        FilaAjuste::nueva("Temas", "tema grilla vista previa", grilla_de_temas(cx)),
        FilaAjuste::nueva("Acento", "color", seccion_acento(cx)),
        FilaAjuste::nueva("Tema propio", "archivo tema.json", seccion_tema_propio()),
    ]
}

/// Las filas de lo que va en Apariencia y viene de aquí: el efecto de la letra y la
/// fuente
pub fn filas_de_apariencia(cx: &Context<Yourust>) -> Vec<FilaAjuste> {
    vec![
        FilaAjuste::nueva(
            "Efecto de la letra",
            "letras karaoke brillo",
            seccion_efecto(cx),
        ),
        FilaAjuste::nueva("Fuente", "letra tipografía", seccion_fuente(cx)),
    ]
}

/// La grilla de vistas previas, entera: el panel es el que se recorre. Un scroll
/// adentro de otro no sirve en GPUI: la ruedita mueve los dos a la vez.
fn grilla_de_temas(cx: &Context<Yourust>) -> impl IntoElement {
    let actual = tema::tema();
    let todos = tema::temas();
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
        )
}

/// El acento: el del tema o uno de los de la lista
fn seccion_acento(cx: &Context<Yourust>) -> impl IntoElement {
    let acento_propio = tema::acento_propio();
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
        )
}

/// El tema propio: el botón para crearlo o editarlo, y qué es
fn seccion_tema_propio() -> impl IntoElement {
    let hay_propio = tema::temas()
        .iter()
        .any(|otro| otro.clave == tema::PROPIO);
    div()
        .text_sm()
        .text_color(tema::texto_suave())
        .child(explicacion_del_tema_propio(hay_propio))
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
    let mica = tema::mica();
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
                    !tema::hay_transparencia(),
                    cx,
                    |app, cx| app.poner_vidrio(None, cx),
                ))
                .child(chip(
                    "fondo-vidrio",
                    NOMBRE_DEL_VIDRIO.into(),
                    elegido.is_some(),
                    cx,
                    // Al prenderlo, con transparencia media
                    move |app, cx| app.poner_vidrio(Some(elegido.unwrap_or(Vidrio::Medio)), cx),
                ))
                // Mica, solo en Windows 11
                .when(tema::hay_mica(), |fila| {
                    fila.children(
                        tema::Mica::TODOS
                            .iter()
                            .enumerate()
                            .map(|(numero, &cual)| {
                                chip(
                                    ElementId::named_usize("fondo-mica", numero),
                                    cual.nombre()
                                        .to_owned(),
                                    mica == Some(cual),
                                    cx,
                                    move |app, cx| app.poner_mica(cual, cx),
                                )
                            }),
                    )
                }),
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
                .child(EXPLICACION_DEL_FONDO),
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
/// La lista de fuentes para elegir (la subpágina de Apariencia › Fuente)
pub fn dibujar_fuentes(cx: &Context<Yourust>) -> AnyElement {
    let elegida = tema::fuente_elegida();
    let fuentes = tema::fuentes_para_elegir();
    div()
        .flex()
        .flex_col()
        .gap_4()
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
