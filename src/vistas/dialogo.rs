// Las ventanitas de las playlists, encima de todo con el resto oscurecido:
// - "Agregar a playlist": tus playlists (con ✓ en las que ya la tienen) y "Nueva playlist"
// - "Nueva playlist" y "Cambiar nombre": la caja del nombre (Enter confirma)
// - "¿Borrar la playlist?"
// Un clic afuera o "Cancelar" la cierra.
//
// Además, las piezas de varias secciones del panel de ajustes (ver vistas/ajustes.rs):
// Reproducción, Temporizador, Ecualizador, General y el zoom de Apariencia. Y los chips
// e interruptores que usan todas.

use std::time::Duration;

use gpui::{
    AnyElement, Context, Focusable, FontWeight, IntoElement, MouseButton, Rgba, Window, div,
    prelude::*, relative,
};

use crate::app::{Dialogo, Yourust};
use crate::biblioteca::OpcionPlaylist;
use crate::cancion::Cancion;
use crate::ecualizador::{PRESETS, nombre_del_preset};
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::ajustes::FilaAjuste;
use crate::vistas::ecualizador as vista_ecualizador;

/// Ancho de la ventanita
const ANCHO: f32 = 420.0;

/// Lo más alta que queda la lista de playlists antes de hacer scroll
const ALTO_LISTA: f32 = 320.0;

/// La ventanita abierta, si hay una. Ocupa toda la ventana (para oscurecer el resto y
/// atajar los clics de afuera), así que va encima de todo.
pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> Option<AnyElement> {
    let dialogo = app
        .dialogo
        .as_ref()?;
    let tarjeta = match dialogo {
        Dialogo::Agregar { cancion, opciones } => agregar(cancion, opciones.as_ref(), cx),
        Dialogo::Nueva { .. } => con_nombre(app, "Nueva playlist", "Crear", cx),
        Dialogo::Renombrar { .. } => con_nombre(app, "Cambiar nombre", "Guardar", cx),
        Dialogo::Borrar { titulo, .. } => borrar(titulo, cx),
    };

    Some(
        div()
            .id("fondo-del-dialogo")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(Rgba {
                a: 0.6,
                ..tema::fondo()
            })
            // Lo de atrás no recibe el mouse mientras está abierta
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| app.cerrar_dialogo(cx)),
            )
            // Si la ventanita es más alta que la ventana, se recorre con la ruedita
            // (con un margen arriba y abajo, para que se vea que sigue)
            .child(
                div()
                    .id("contenido-del-dialogo")
                    .max_h(relative(0.92))
                    .overflow_y_scroll()
                    .child(tarjeta),
            )
            .into_any_element(),
    )
}

/// La tarjeta de la ventanita: un clic adentro no la cierra
pub(crate) fn tarjeta(titulo: &str) -> gpui::Div {
    div()
        .w(tema::z(ANCHO))
        .flex()
        .flex_col()
        .gap_4()
        .p_6()
        .rounded(tema::radio_panel())
        .bg(tema::color_menu())
        .border_1()
        .border_color(tema::borde())
        .shadow_lg()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .child(titulo.to_owned()),
        )
}

// ---- Agregar a playlist ----

fn agregar(
    cancion: &Cancion,
    opciones: Option<&Result<Vec<OpcionPlaylist>, String>>,
    cx: &Context<Yourust>,
) -> AnyElement {
    let lista = div()
        .id("playlists-para-agregar")
        .max_h(tema::z(ALTO_LISTA))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        // "Nueva playlist" siempre primero (crea la playlist con la canción adentro)
        .child(opcion_nueva(cancion, cx));
    let lista = match opciones {
        None => lista.child(nota("Trayendo tus playlists…")),
        Some(Err(error)) => lista.child(nota(&format!("No se pudieron traer: {error}"))),
        Some(Ok(opciones)) => lista.children(
            opciones
                .iter()
                .enumerate()
                .map(|(numero, opcion)| fila_opcion(numero, opcion, cx)),
        ),
    };

    tarjeta("Agregar a playlist")
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .truncate()
                .child(format!("«{}» de {}", cancion.titulo, cancion.artista)),
        )
        .child(lista)
        .child(
            div()
                .flex()
                .justify_end()
                .child(boton_cancelar(cx)),
        )
        .into_any_element()
}

fn opcion_nueva(cancion: &Cancion, cx: &Context<Yourust>) -> impl IntoElement {
    let cancion = cancion.clone();
    div()
        .id("opcion-nueva-playlist")
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(
            cx.listener(move |app, _, window, cx| {
                app.abrir_nueva(Some(cancion.clone()), window, cx)
            }),
        )
        .child(Icono::Mas.dibujar(18.0, tema::acento()))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Nueva playlist"),
        )
}

/// Una de tus playlists. Si la canción ya está, lo dice (igual se puede apretar: YouTube
/// responde que ya estaba y no la repite).
fn fila_opcion(numero: usize, opcion: &OpcionPlaylist, cx: &Context<Yourust>) -> impl IntoElement {
    let elegida = opcion.clone();
    div()
        .id(("opcion-playlist", numero))
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.agregar_a(&elegida, cx)))
        .child(Icono::Biblioteca.dibujar(18.0, tema::texto_suave()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(
                    opcion
                        .titulo
                        .clone(),
                ),
        )
        .when(opcion.ya_esta, |fila| {
            fila.child(
                div()
                    .text_xs()
                    .text_color(tema::texto_suave())
                    .child("✓ Ya está"),
            )
        })
}

fn nota(texto: &str) -> impl IntoElement {
    div()
        .px_3()
        .py_2()
        .text_sm()
        .text_color(tema::texto_suave())
        .child(texto.to_owned())
}

// ---- Nueva y cambiar nombre ----

fn con_nombre(
    app: &Yourust,
    titulo: &str,
    confirmar: &'static str,
    cx: &Context<Yourust>,
) -> AnyElement {
    tarjeta(titulo)
        // La caja: un clic en cualquier parte de ella deja el cursor adentro
        .child(
            div()
                .id("caja-del-nombre")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, window: &mut Window, cx| {
                        let foco = app
                            .caja_nombre
                            .focus_handle(cx);
                        window.focus(&foco, cx);
                    }),
                )
                .cursor_text()
                .px_4()
                .py_3()
                .rounded_lg()
                .bg(tema::fondo())
                .border_1()
                .border_color(tema::borde())
                .child(
                    app.caja_nombre
                        .clone(),
                ),
        )
        .child(botones(confirmar, tema::acento(), cx))
        .into_any_element()
}

// ---- Borrar ----

fn borrar(titulo: &str, cx: &Context<Yourust>) -> AnyElement {
    tarjeta(&format!("¿Borrar «{titulo}»?"))
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child("Se borra de tu cuenta de YouTube y no se puede deshacer."),
        )
        .child(botones("Borrar", tema::acento(), cx))
        .into_any_element()
}

// ---- Las secciones del panel de ajustes ----

/// Los minutos que se ofrecen para el temporizador
const MINUTOS_PARA_DORMIR: [u64; 4] = [
    15, 30, 45, 60,
];

/// Las filas de la sección Reproducción (ver vistas/ajustes.rs)
pub fn filas_reproduccion(app: &Yourust, cx: &Context<Yourust>) -> Vec<FilaAjuste> {
    let saltar = app
        .audio
        .estado
        .saltar_silencios();
    vec![
        FilaAjuste::nueva(
            "Velocidad y tono",
            "rapidez lento semitonos",
            seccion_velocidad(app, cx),
        ),
        FilaAjuste::nueva(
            "Crossfade",
            "fundido mezclar entre canciones ecualizador",
            seccion_crossfade(app, cx),
        ),
        // El aleatorio inteligente (ver app/reproduccion.rs)
        FilaAjuste::nueva(
            "Aleatorio inteligente",
            "parecidas mezclar",
            fila_interruptor(
                "aleatorio-inteligente",
                "Aleatorio inteligente",
                "Con el aleatorio, cada tres canciones se cuela una parecida a la que sonaba. Al apagar el aleatorio, se van.",
                app.aleatorio_inteligente,
                cx,
                |app, cx| app.alternar_aleatorio_inteligente(cx),
            ),
        ),
        // El autoplay (ver app/reproduccion.rs)
        FilaAjuste::nueva(
            "Autoplay",
            "radio seguir cola",
            fila_interruptor(
                "autoplay",
                "Autoplay",
                "Cuando se acaba la cola (con repetir apagado), sigue con canciones parecidas a la última.",
                app.autoplay,
                cx,
                |app, cx| app.alternar_autoplay(cx),
            ),
        ),
        FilaAjuste::nueva(
            "Saltar el silencio del final",
            "silencios",
            fila_interruptor(
                "saltar-silencios",
                "Saltar el silencio del final",
                "Si una canción termina con varios segundos callada, pasa a la siguiente.",
                saltar,
                cx,
                |app, cx| app.alternar_saltar_silencios(cx),
            ),
        ),
    ]
}

/// Las filas de la sección Temporizador: pausar en un rato o al terminar la canción
pub fn filas_temporizador(app: &Yourust, cx: &Context<Yourust>) -> Vec<FilaAjuste> {
    let estado = &app
        .audio
        .estado;
    let cuanto_queda = match (estado.dormir_en(), app.parar_al_terminar) {
        (Some(en), _) => format!(
            "Pausa en {} min (el último minuto baja el volumen)",
            en.as_secs()
                .div_ceil(60)
        ),
        (None, true) => "Para al terminar la canción que suena".to_owned(),
        (None, false) => "Apagado".to_owned(),
    };
    vec![
        FilaAjuste::nueva(
            "Temporizador para dormir",
            "dormir pausa minutos",
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(Icono::Dormir.dibujar(16.0, tema::texto()))
                        .child("Temporizador para dormir"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(cuanto_queda),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .child(chip(
                            "dormir-apagado",
                            "Apagado".into(),
                            !app.hay_temporizador(),
                            cx,
                            |app, cx| app.poner_temporizador(None, cx),
                        ))
                        .children(MINUTOS_PARA_DORMIR.map(|minutos| {
                            let texto = if minutos == 60 {
                                "1 hora".to_owned()
                            } else {
                                format!("{minutos} min")
                            };
                            chip(
                                gpui::ElementId::named_usize("dormir", minutos as usize),
                                texto,
                                false,
                                cx,
                                move |app, cx| {
                                    app.poner_temporizador(
                                        Some(Duration::from_secs(minutos * 60)),
                                        cx,
                                    )
                                },
                            )
                        }))
                        .child(chip(
                            "dormir-al-terminar",
                            "Al terminar esta canción".into(),
                            app.parar_al_terminar,
                            cx,
                            |app, cx| app.parar_al_terminar_esta(cx),
                        )),
                ),
        ),
    ]
}

/// Las filas de la sección General: la bandeja y el inicio de sesión (ver
/// app/ventana.rs)
pub fn filas_general(app: &Yourust, cx: &Context<Yourust>) -> Vec<FilaAjuste> {
    vec![
        FilaAjuste::nueva(
            "Cerrar a la bandeja",
            "ventana x esconder",
            fila_interruptor(
                "cerrar-a-la-bandeja",
                "Cerrar a la bandeja",
                "La X esconde la ventana y la música sigue. Para cerrar yourust: Salir, en el menú del ícono.",
                app.cierra_a_la_bandeja(),
                cx,
                |app, cx| app.alternar_cerrar_a_la_bandeja(cx),
            ),
        ),
        FilaAjuste::nueva(
            "Abrir al iniciar sesión",
            "arranque inicio automático",
            fila_interruptor(
                "al-iniciar-sesion",
                "Abrir al iniciar sesión",
                "yourust parte escondido en la bandeja, listo para sonar.",
                app.abre_al_iniciar_sesion(),
                cx,
                |app, cx| app.alternar_al_iniciar_sesion(cx),
            ),
        ),
    ]
}

/// La fila del zoom, para Apariencia
pub fn fila_zoom(cx: &Context<Yourust>) -> FilaAjuste {
    FilaAjuste::nueva("Zoom", "tamaño grande chico", seccion_zoom(cx))
}

/// El zoom de toda la app (también con Ctrl+= / Ctrl+- / Ctrl+0)
pub(crate) fn seccion_zoom(cx: &Context<Yourust>) -> impl IntoElement {
    let actual = tema::zoom();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Zoom"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(tema::texto_suave())
                        .child("Ctrl+= / Ctrl+- / Ctrl+0"),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .children(tema::ZOOMS.map(|porcentaje| {
                    chip(
                        gpui::ElementId::named_usize("zoom", porcentaje as usize),
                        format!("{porcentaje} %"),
                        porcentaje == actual,
                        cx,
                        move |app, cx| app.poner_zoom(porcentaje, cx),
                    )
                })),
        )
}

/// Los segundos de crossfade que se ofrecen (0: apagado)
const SEGUNDOS_DE_CROSSFADE: [u32; 5] = [
    0, 3, 6, 9, 12,
];

fn seccion_crossfade(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let estado = &app
        .audio
        .estado;
    let actual = estado
        .crossfade()
        .as_secs() as u32;
    let barras = estado
        .ecualizador
        .barras();
    let curva = match nombre_del_preset(&barras) {
        Some(nombre) => nombre.to_owned(),
        None => "Personalizado".to_owned(),
    };

    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Crossfade"),
        )
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    "La canción que termina se va apagando mientras la siguiente sube. Apagado, pasan pegadas sin pausa.",
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .children(
                    SEGUNDOS_DE_CROSSFADE.map(|segundos| {
                        let texto = if segundos == 0 {
                            "Apagado".to_owned()
                        } else {
                            format!("{segundos} s")
                        };
                        chip(
                            gpui::ElementId::named_usize("crossfade", segundos as usize),
                            texto,
                            actual == segundos,
                            cx,
                            move |app, cx| app.poner_crossfade(segundos, cx),
                        )
                    }),
                ),
        )
        // El ecualizador, en su propia ventanita
        .child(
            div()
                .id("abrir-ecualizador")
                .mt_2()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(tema::borde())
                .hover(|estilo| estilo.bg(tema::superficie_hover()))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.abrir_ecualizador(cx)))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Ecualizador"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(format!("{curva} ›")),
                ),
        )
}

// ---- Ecualizador ----

/// Las filas de la sección Ecualizador: los presets y las barras
pub fn filas_ecualizador(app: &Yourust, cx: &Context<Yourust>) -> Vec<FilaAjuste> {
    let barras = app
        .audio
        .estado
        .ecualizador
        .barras();
    let elegido = nombre_del_preset(&barras);
    vec![
        FilaAjuste::nueva(
            "Presets",
            "ecualizador bajos agudos",
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .children(
                    PRESETS
                        .iter()
                        .enumerate()
                        .map(|(numero, (nombre, curva))| {
                            let curva = *curva;
                            chip(
                                gpui::ElementId::named_usize("preset", numero),
                                (*nombre).to_owned(),
                                elegido == Some(*nombre),
                                cx,
                                move |app, cx| app.poner_ecualizador(curva, cx),
                            )
                        }),
                ),
        ),
        FilaAjuste::nueva(
            "Bandas",
            "ecualizador barras db",
            vista_ecualizador::barras(app, cx),
        ),
    ]
}

/// Las velocidades que se ofrecen de una (con − y + se afina de a 0.05)
const VELOCIDADES: [f32; 6] = [
    0.5, 0.75, 1.0, 1.25, 1.5, 2.0,
];

/// "1.25×" (sin ceros de más)
pub fn texto_de_velocidad(velocidad: f32) -> String {
    let texto = format!("{velocidad:.2}");
    let texto = texto
        .trim_end_matches('0')
        .trim_end_matches('.');
    format!("{texto}×")
}

fn seccion_velocidad(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let ajuste = &app
        .audio
        .estado
        .velocidad;
    let velocidad = ajuste.velocidad();
    let mantener = ajuste.mantiene_tono();
    let semitonos = ajuste.semitonos();
    let tono = match semitonos {
        0 => "Original".to_owned(),
        1 => "+1 semitono".to_owned(),
        -1 => "−1 semitono".to_owned(),
        arriba if arriba > 0 => format!("+{arriba} semitonos"),
        abajo => format!("−{} semitonos", -abajo),
    };

    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("Velocidad: {}", texto_de_velocidad(velocidad))),
                )
                .when(!ajuste.es_normal(), |fila| {
                    fila.child(chip(
                        "velocidad-normal",
                        "Volver a lo normal".into(),
                        false,
                        cx,
                        |app, cx| app.velocidad_normal(cx),
                    ))
                }),
        )
        // − / las de siempre / +
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(chip(
                    "velocidad-menos",
                    "−".into(),
                    false,
                    cx,
                    |app, cx| app.mover_velocidad(-1, cx),
                ))
                .children(
                    VELOCIDADES
                        .iter()
                        .enumerate()
                        .map(|(numero, &opcion)| {
                            chip(
                                gpui::ElementId::named_usize("velocidad", numero),
                                texto_de_velocidad(opcion),
                                (velocidad - opcion).abs() < 0.001,
                                cx,
                                move |app, cx| app.poner_velocidad(opcion, cx),
                            )
                        }),
                )
                .child(chip(
                    "velocidad-mas",
                    "+".into(),
                    false,
                    cx,
                    |app, cx| app.mover_velocidad(1, cx),
                )),
        )
        // Mantener el tono
        .child(
            div()
                .id("mantener-tono")
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.alternar_mantener_tono(cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child("Mantener el tono")
                        .child(
                            div()
                                .text_sm()
                                .text_color(tema::texto_suave())
                                .child(
                                    "Sin esto, más rápido suena más agudo, como un disco acelerado.",
                                ),
                        ),
                )
                .child(interruptor(mantener)),
        )
        // Transponer
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .child(format!("Tono: {tono}")),
                )
                .child(chip(
                    "tono-menos",
                    "−".into(),
                    false,
                    cx,
                    |app, cx| app.mover_tono(-1, cx),
                ))
                .child(chip(
                    "tono-mas",
                    "+".into(),
                    false,
                    cx,
                    |app, cx| app.mover_tono(1, cx),
                )),
        )
}

/// Una opción para elegir; la elegida queda roja
pub(crate) fn chip(
    id: impl Into<gpui::ElementId>,
    texto: String,
    elegido: bool,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .px_3()
        .py_1()
        .rounded(tema::radio_boton())
        .text_sm()
        .border_1()
        .when(elegido, |chip| {
            chip.bg(tema::acento())
                .border_color(tema::acento())
                .text_color(tema::sobre_acento())
        })
        .when(!elegido, |chip| {
            chip.border_color(tema::borde())
                .hover(|estilo| estilo.bg(tema::superficie_hover()))
        })
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        .child(texto)
}

/// Un interruptor de prendido / apagado
/// Una opción que se prende o apaga: su nombre, una explicación chiquita abajo y el
/// interruptor a la derecha. Un clic en cualquier parte de la fila la cambia.
fn fila_interruptor(
    id: &'static str,
    titulo: &'static str,
    detalle: &'static str,
    prendido: bool,
    cx: &Context<Yourust>,
    al_cambiar: impl Fn(&mut Yourust, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_cambiar(app, cx)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(titulo),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(detalle),
                ),
        )
        .child(interruptor(prendido))
}

fn interruptor(prendido: bool) -> impl IntoElement {
    let fondo = if prendido {
        tema::acento()
    } else {
        tema::borde()
    };
    div()
        .flex_none()
        .w(tema::z(40.0))
        .h(tema::z(22.0))
        .p(tema::z(3.0))
        .rounded_full()
        .bg(fondo)
        .flex()
        .when(prendido, |interruptor| interruptor.justify_end())
        .child(
            div()
                .size(tema::z(16.0))
                .rounded_full()
                .bg(tema::texto()),
        )
}

// ---- Botones ----

/// "Cancelar" y el botón que confirma, a la derecha
fn botones(confirmar: &'static str, color: Rgba, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap_3()
        .child(boton_cancelar(cx))
        .child(
            div()
                .id("confirmar-dialogo")
                .px_4()
                .py_2()
                .rounded(tema::radio_boton())
                .bg(color)
                .text_color(tema::sobre_acento())
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|estilo| estilo.opacity(0.85))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.confirmar_dialogo(cx)))
                .child(confirmar),
        )
}

fn boton_cancelar(cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("cancelar-dialogo")
        .px_4()
        .py_2()
        .rounded(tema::radio_boton())
        .border_1()
        .border_color(tema::borde())
        .text_sm()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| app.cerrar_dialogo(cx)))
        .child("Cancelar")
}
