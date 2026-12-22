// El panel de ajustes, encima de la app con el resto oscurecido (ver
// app/panel_ajustes.rs):
// - A la izquierda, la caja "Buscar ajustes" y las secciones bajo el nombre de su grupo.
//   La de ahora queda marcada, con una rayita del acento.
// - A la derecha, arriba, la ruta ("Ajustes › Temas") y la ✕; abajo, el título de la
//   sección y sus ajustes en una tarjeta, una fila por ajuste.
// - Con algo escrito en la búsqueda, en vez de una sección se ven las filas de todas que
//   tienen esas palabras (sin importar mayúsculas ni tildes), bajo el nombre de su
//   sección. Un clic en ese nombre va a la sección.
//
// Cada sección arma sus filas (`FilaAjuste`) en su propio archivo: dialogo.rs
// (Reproducción, Temporizador, Ecualizador, General, el zoom) y temas.rs (Temas, la
// letra, la fuente). La de la cuenta está aquí.

use gpui::{
    AnyElement, Context, Focusable, FontWeight, IntoElement, MouseButton, Rgba, SharedString, div,
    prelude::*,
};

use crate::app::{EstadoCuenta, SeccionAjustes, Yourust};
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::dialogo;
use crate::vistas::temas as vista_temas;

/// Lo más grande que llega el panel (en una ventana chica, ocupa casi toda)
const ANCHO_MAXIMO: f32 = 1100.0;
const ALTO_MAXIMO: f32 = 780.0;

/// El margen del panel con los bordes de la ventana
const MARGEN: f32 = 40.0;

/// Ancho de la columna de las secciones
const ANCHO_LISTA: f32 = 240.0;

/// Lo más ancho que va el contenido de una sección (para que no se estire de más)
const ANCHO_CONTENIDO: f32 = 760.0;

/// Alto de la cabecera de la derecha (la ruta y la ✕)
const ALTO_CABECERA: f32 = 56.0;

/// Un ajuste: su título y otras palabras con que se lo puede buscar, y cómo se ve
pub struct FilaAjuste {
    titulo: &'static str,
    palabras: &'static str,
    elemento: AnyElement,
}

impl FilaAjuste {
    pub fn nueva(titulo: &'static str, palabras: &'static str, elemento: impl IntoElement) -> Self {
        Self {
            titulo,
            palabras,
            elemento: elemento.into_any_element(),
        }
    }

    /// Si tiene todas las `palabras` buscadas (en su título, sus palabras o el nombre
    /// de su sección)
    fn coincide(&self, seccion: SeccionAjustes, buscadas: &[String]) -> bool {
        let texto = plegar(&format!(
            "{} {} {}",
            seccion.nombre(),
            self.titulo,
            self.palabras
        ));
        buscadas
            .iter()
            .all(|palabra| texto.contains(palabra.as_str()))
    }
}

/// El panel, si está abierto
pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> Option<AnyElement> {
    let seccion = app.ajustes?;
    let buscado = app
        .caja_ajustes
        .read(cx)
        .texto();
    let buscadas: Vec<String> = plegar(&buscado)
        .split_whitespace()
        .map(str::to_owned)
        .collect();

    Some(
        div()
            .id("fondo-de-ajustes")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .p(tema::z(MARGEN))
            .flex()
            .items_center()
            .justify_center()
            .bg(Rgba {
                a: 0.6,
                ..tema::fondo()
            })
            // Lo de atrás no recibe el mouse mientras está abierto; un clic afuera lo cierra
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| app.cerrar_ajustes(cx)),
            )
            .child(
                div()
                    .id("panel-de-ajustes")
                    .size_full()
                    .max_w(tema::z(ANCHO_MAXIMO))
                    .max_h(tema::z(ALTO_MAXIMO))
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .rounded(tema::radio_panel())
                    .bg(tema::color_menu())
                    .border_1()
                    .border_color(tema::borde())
                    .shadow_lg()
                    // Un clic adentro no lo cierra
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(lista(app, seccion, buscadas.is_empty(), cx))
                    .child(contenido(app, seccion, &buscado, &buscadas, cx)),
            )
            .into_any_element(),
    )
}

// ---- La izquierda --------------------------------------------------------------

/// La búsqueda y las secciones por grupo
fn lista(
    app: &Yourust,
    seccion: SeccionAjustes,
    sin_busqueda: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    // Fuente cuelga de Apariencia: la marcada es Apariencia
    let marcada = seccion
        .madre()
        .unwrap_or(seccion);

    div()
        .id("lista-de-ajustes")
        .w(tema::z(ANCHO_LISTA))
        .flex_none()
        .h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        .border_r_1()
        .border_color(tema::borde())
        .child(caja_de_busqueda(app, cx))
        .children(
            SeccionAjustes::GRUPOS
                .iter()
                .map(|(grupo, secciones)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .pt_3()
                        .child(
                            div()
                                .px_3()
                                .pb_1()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tema::texto_suave())
                                .child(*grupo),
                        )
                        .children(
                            secciones
                                .iter()
                                .map(|&otra| {
                                    boton_seccion(otra, sin_busqueda && otra == marcada, cx)
                                }),
                        )
                }),
        )
}

/// "Buscar ajustes": un clic en cualquier parte deja el cursor adentro
fn caja_de_busqueda(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("buscar-ajustes")
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, _, window, cx| {
                let foco = app
                    .caja_ajustes
                    .focus_handle(cx);
                window.focus(&foco, cx);
            }),
        )
        .cursor_text()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(tema::radio_busqueda())
        .bg(tema::superficie())
        .border_1()
        .border_color(tema::borde())
        .text_sm()
        .child(Icono::Buscar.dibujar(16.0, tema::texto_suave()))
        .child(
            app.caja_ajustes
                .clone(),
        )
}

/// Una sección de la lista. La de ahora, marcada con una rayita del acento.
fn boton_seccion(
    seccion: SeccionAjustes,
    marcada: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let color = if marcada {
        tema::texto()
    } else {
        tema::texto_suave()
    };
    div()
        .id(SharedString::from(format!("seccion-{}", seccion.nombre())))
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_lg()
        .text_sm()
        .text_color(color)
        .when(marcada, |boton| {
            boton
                .bg(tema::superficie())
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_2()
                        .bottom_2()
                        .w(tema::z(3.0))
                        .rounded_full()
                        .bg(tema::acento()),
                )
        })
        .hover(|estilo| {
            estilo
                .bg(tema::superficie_hover())
                .text_color(tema::texto())
        })
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| ir_a_la_seccion(app, seccion, cx)))
        .child(
            seccion
                .icono()
                .dibujar(18.0, color),
        )
        .child(seccion.nombre())
}

/// Va a una sección (y deja la búsqueda vacía, para que se vea entera)
fn ir_a_la_seccion(app: &mut Yourust, seccion: SeccionAjustes, cx: &mut Context<Yourust>) {
    app.caja_ajustes
        .update(cx, |caja, cx| caja.poner_texto("", cx));
    app.abrir_ajustes(seccion, cx);
}

// ---- La derecha ----------------------------------------------------------------

/// La ruta con la ✕ y, abajo, la sección (o lo que se encontró)
fn contenido(
    app: &Yourust,
    seccion: SeccionAjustes,
    buscado: &str,
    buscadas: &[String],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let cuerpo = div()
        .w_full()
        .max_w(tema::z(ANCHO_CONTENIDO))
        .mx_auto()
        .flex()
        .flex_col()
        .gap_6()
        .px_8()
        .py_6();
    let cuerpo = if buscadas.is_empty() {
        cuerpo
            .child(titulo_de_seccion(seccion))
            .child(tarjeta(filas_de(seccion, app, cx)))
    } else {
        cuerpo.children(lo_encontrado(app, buscado, buscadas, cx))
    };

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(cabecera(seccion, !buscadas.is_empty(), cx))
        .child(
            div()
                .id("cuerpo-de-ajustes")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(cuerpo),
        )
}

/// "Ajustes › Apariencia › Fuente" y la ✕. La sección de la que cuelga se puede apretar.
fn cabecera(seccion: SeccionAjustes, buscando: bool, cx: &Context<Yourust>) -> impl IntoElement {
    let ruta = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .text_sm()
        .child(
            div()
                .text_color(tema::texto_suave())
                .child("Ajustes"),
        )
        .child(separador());
    let ruta = if buscando {
        ruta.child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Búsqueda"),
        )
    } else {
        ruta.when_some(seccion.madre(), |ruta, madre| {
            ruta.child(
                div()
                    .id("ruta-madre")
                    .text_color(tema::texto_suave())
                    .hover(|estilo| estilo.text_color(tema::texto()))
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| app.abrir_ajustes(madre, cx)))
                    .child(madre.nombre()),
            )
            .child(separador())
        })
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(seccion.nombre()),
        )
    };

    div()
        .h(tema::z(ALTO_CABECERA))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .px_6()
        .border_b_1()
        .border_color(tema::borde())
        .child(ruta)
        .child(
            div()
                .id("cerrar-ajustes")
                .size(tema::z(32.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .hover(|estilo| estilo.bg(tema::superficie_hover()))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.cerrar_ajustes(cx)))
                .child(Icono::Cerrar.dibujar(16.0, tema::texto())),
        )
}

fn separador() -> impl IntoElement {
    div()
        .text_color(tema::texto_suave())
        .child("›")
}

/// El título grande de la sección y su explicación
fn titulo_de_seccion(seccion: SeccionAjustes) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .child(seccion.nombre()),
        )
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(seccion.detalle()),
        )
}

/// Las filas de una sección en una tarjeta, con una rayita entre una y otra
fn tarjeta(filas: Vec<FilaAjuste>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .px_5()
        .rounded(tema::radio_panel())
        .bg(tema::superficie())
        .border_1()
        .border_color(tema::borde())
        .children(
            filas
                .into_iter()
                .enumerate()
                .map(|(numero, fila)| {
                    div()
                        .py_4()
                        .when(numero > 0, |fila| {
                            fila.border_t_1()
                                .border_color(tema::borde())
                        })
                        .child(fila.elemento)
                }),
        )
}

/// Las filas de todas las secciones que tienen las palabras buscadas, bajo el nombre
/// de su sección
fn lo_encontrado(
    app: &Yourust,
    buscado: &str,
    buscadas: &[String],
    cx: &Context<Yourust>,
) -> Vec<AnyElement> {
    let encontradas: Vec<AnyElement> = SeccionAjustes::GRUPOS
        .iter()
        .flat_map(|(_, secciones)| secciones.iter())
        .filter_map(|&seccion| {
            let filas: Vec<FilaAjuste> = filas_de(seccion, app, cx)
                .into_iter()
                .filter(|fila| fila.coincide(seccion, buscadas))
                .collect();
            if filas.is_empty() {
                return None;
            }
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .id(SharedString::from(format!("ir-a-{}", seccion.nombre())))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tema::texto_suave())
                            .hover(|estilo| estilo.text_color(tema::texto()))
                            .cursor_pointer()
                            .on_click(
                                cx.listener(move |app, _, _, cx| ir_a_la_seccion(app, seccion, cx)),
                            )
                            .child(
                                seccion
                                    .icono()
                                    .dibujar(16.0, tema::texto_suave()),
                            )
                            .child(seccion.nombre()),
                    )
                    .child(tarjeta(filas))
                    .into_any_element(),
            )
        })
        .collect();
    if encontradas.is_empty() {
        return vec![
            div()
                .text_color(tema::texto_suave())
                .child(format!("No hay ajustes con «{}».", buscado.trim()))
                .into_any_element(),
        ];
    }
    encontradas
}

/// Las filas de cada sección
fn filas_de(seccion: SeccionAjustes, app: &Yourust, cx: &Context<Yourust>) -> Vec<FilaAjuste> {
    match seccion {
        SeccionAjustes::Reproduccion => dialogo::filas_reproduccion(app, cx),
        SeccionAjustes::Ecualizador => dialogo::filas_ecualizador(app, cx),
        SeccionAjustes::Temporizador => dialogo::filas_temporizador(app, cx),
        SeccionAjustes::Temas => vista_temas::filas(cx),
        SeccionAjustes::Apariencia => std::iter::once(dialogo::fila_zoom(cx))
            .chain(vista_temas::filas_de_apariencia(cx))
            .collect(),
        SeccionAjustes::Fuentes => vec![
            FilaAjuste::nueva(
                "Fuente",
                "letra tipografía",
                vista_temas::dibujar_fuentes(cx),
            ),
        ],
        SeccionAjustes::Cuenta => filas_cuenta(app, cx),
        SeccionAjustes::General => dialogo::filas_general(app, cx),
    }
}

// ---- Cuenta --------------------------------------------------------------------

/// La cuenta: con quién se entró y si tiene Premium, o el botón para entrar
fn filas_cuenta(app: &Yourust, cx: &Context<Yourust>) -> Vec<FilaAjuste> {
    let (titulo, detalle, boton): (String, String, Option<(&'static str, bool)>) =
        match &app.cuenta {
            EstadoCuenta::SinSesion => (
                "Sin iniciar sesión".into(),
                "Entra para escuchar en calidad Premium y ver tu inicio, tu biblioteca y lo que te gusta."
                    .into(),
                Some(("Entrar con Google", true)),
            ),
            EstadoCuenta::SesionCerrada => (
                "Google cerró tu sesión".into(),
                "Entra de nuevo para seguir con tu cuenta.".into(),
                Some(("Entrar con Google", true)),
            ),
            EstadoCuenta::Entrando => (
                "Entrando…".into(),
                "Termina de entrar en la ventana de Google.".into(),
                None,
            ),
            EstadoCuenta::Revisando => ("Revisando tu cuenta…".into(), String::new(), None),
            EstadoCuenta::Error(error) => (
                "No se pudo entrar".into(),
                error.clone(),
                Some(("Intentar de nuevo", true)),
            ),
            EstadoCuenta::Lista(cuenta) => (
                cuenta
                    .nombre
                    .clone(),
                if cuenta.premium {
                    "Con Premium: suena en la mejor calidad.".into()
                } else {
                    "Sin Premium.".into()
                },
                Some(("Salir", false)),
            ),
        };

    let fila = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(titulo),
                )
                .when(!detalle.is_empty(), |textos| {
                    textos.child(
                        div()
                            .text_sm()
                            .text_color(tema::texto_suave())
                            .child(detalle),
                    )
                }),
        )
        .when_some(boton, |fila, (texto, entrar)| {
            fila.child(
                div()
                    .id("boton-de-la-cuenta")
                    .flex_none()
                    .px_4()
                    .py_2()
                    .rounded_full()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .map(|boton| {
                        if entrar {
                            boton
                                .bg(tema::acento())
                                .text_color(tema::sobre_acento())
                        } else {
                            boton
                                .border_1()
                                .border_color(tema::borde())
                        }
                    })
                    .hover(|estilo| estilo.opacity(0.85))
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if entrar {
                            app.entrar(cx);
                        } else {
                            app.salir(cx);
                        }
                    }))
                    .child(texto),
            )
        });
    vec![FilaAjuste::nueva("Cuenta", "sesión google premium entrar salir", fila)]
}

// ---- Buscar --------------------------------------------------------------------

/// En minúsculas y sin tildes, para comparar ("Reproducción" → "reproduccion")
fn plegar(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|letra| match letra {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            otra => otra,
        })
        .collect()
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn plegar_saca_mayusculas_y_tildes() {
        assert_eq!(plegar("Reproducción"), "reproduccion");
        assert_eq!(plegar("Año ÚNICO"), "ano unico");
    }
}
