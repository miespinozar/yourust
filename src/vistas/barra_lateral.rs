// Barra lateral: los botones para cambiar de página y, abajo, la cuenta.
// (El logo está en la barra de título.)

use gpui::{Context, FontWeight, IntoElement, SharedString, div, prelude::*};

use crate::app::{EstadoCuenta, Pagina, Yourust};
use crate::tema;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        // Tamaño y orden
        .w(tema::z(240.0))
        .h_full()
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        // Colores (tan tapada como diga el tema: con la portada detrás, se ve a través)
        .bg(tema::fondo_barra_lateral())
        .border_r_1()
        .border_color(tema::borde())
        // Un botón por página
        .children(
            Pagina::TODAS
                .into_iter()
                .map(|pagina| {
                    // La página de un ánimo es parte de Explorar, y el historial de
                    // la Biblioteca
                    let activa = app.pagina == pagina
                        || (app.pagina == Pagina::Animo && pagina == Pagina::Explorar)
                        || (app.pagina == Pagina::Historial && pagina == Pagina::Biblioteca);
                    boton_pagina(pagina, activa, cx)
                }),
        )
        // La cuenta, pegada abajo
        .child(div().flex_1())
        .child(cuenta(app, cx))
}

/// Abajo: "Entrar con Google", o el nombre de la cuenta, si tiene Premium y "Salir"
fn cuenta(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let caja = div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_lg()
        .bg(tema::superficie());

    match &app.cuenta {
        EstadoCuenta::SinSesion => caja
            .child(nota(
                "Entra para escuchar en calidad Premium y ver tu biblioteca.",
            ))
            .child(boton("entrar", "Entrar con Google", cx, |app, cx| {
                app.entrar(cx)
            })),
        EstadoCuenta::Entrando => caja.child(nota("Termina de entrar en la ventana de Google…")),
        EstadoCuenta::Revisando => caja.child(nota("Revisando tu cuenta…")),
        EstadoCuenta::Lista(cuenta) => caja
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        cuenta
                            .nombre
                            .clone(),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .when(cuenta.premium, |texto| {
                        texto
                            .text_color(tema::acento())
                            .child("Premium")
                    })
                    .when(!cuenta.premium, |texto| {
                        texto
                            .text_color(tema::texto_suave())
                            .child("Sin Premium")
                    }),
            )
            .child(enlace("salir", "Salir", cx, |app, cx| app.salir(cx))),
        EstadoCuenta::SesionCerrada => caja
            .child(nota(
                "Google cerró tu sesión. Entra de nuevo para seguir con tu cuenta.",
            ))
            .child(boton("entrar", "Entrar con Google", cx, |app, cx| {
                app.entrar(cx)
            })),
        EstadoCuenta::Error(error) => caja
            .child(nota(&format!("No se pudo entrar: {error}")))
            .child(boton("entrar", "Intentar de nuevo", cx, |app, cx| {
                app.entrar(cx)
            }))
            .child(enlace("salir", "Salir", cx, |app, cx| app.salir(cx))),
    }
}

fn nota(texto: &str) -> impl IntoElement {
    div()
        .text_sm()
        .text_color(tema::texto_suave())
        .child(SharedString::from(texto.to_owned()))
}

/// Un botón destacado (rojo)
fn boton(
    id: &'static str,
    texto: &'static str,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .flex()
        .justify_center()
        .font_weight(FontWeight::SEMIBOLD)
        .bg(tema::acento())
        .text_color(tema::sobre_acento())
        .opacity(0.9)
        .hover(|estilo| estilo.opacity(1.0))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        .child(texto)
}

/// Un texto que se puede apretar ("Salir")
fn enlace(
    id: &'static str,
    texto: &'static str,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .text_sm()
        .text_color(tema::texto_suave())
        .hover(|estilo| estilo.text_color(tema::texto()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        .child(texto)
}

/// Botón de una página. El de la página actual queda resaltado.
fn boton_pagina(pagina: Pagina, activa: bool, cx: &Context<Yourust>) -> impl IntoElement {
    let color = if activa {
        tema::texto()
    } else {
        tema::texto_suave()
    };

    div()
        .id(pagina.nombre())
        // Tamaño y orden: ícono + nombre
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_lg()
        // Texto
        .font_weight(if activa {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(color)
        // Fondo: marcado si está activa, y al pasar el mouse
        .when(activa, |boton| boton.bg(tema::superficie()))
        .hover(|estilo| {
            estilo
                .bg(tema::superficie_hover())
                .text_color(tema::texto())
        })
        .cursor_pointer()
        // Al hacer clic, cambia de página
        .on_click(cx.listener(move |app, _, window, cx| app.ir_a(pagina, window, cx)))
        // Contenido
        .child(
            pagina
                .icono()
                .dibujar(20.0, color),
        )
        .child(pagina.nombre())
}
