// La barra de arriba del contenido, que también es la barra de título de la ventana
// (estilo Nimbo): atrás, adelante y recargar a la izquierda, el buscador al centro, y a
// la derecha la cuenta y los botones de minimizar, maximizar y cerrar.
// Donde no hay un botón, se arrastra para mover la ventana (doble clic: maximizar).
// El logo está arriba de la barra lateral.

use gpui::{
    Anchor, BoxShadow, Context, FontWeight, Hsla, IntoElement, MouseButton, Rgba, SharedString,
    Window, WindowControlArea, anchored, deferred, div, prelude::*, px,
};

use crate::app::{EstadoCuenta, Yourust};
use crate::iconos::Icono;
use crate::tema;

/// Alto de la barra
const ALTO: f32 = 56.0;

/// Lo más ancho que llega el buscador
const ANCHO_BUSCADOR: f32 = 520.0;

pub fn dibujar(app: &Yourust, maximizada: bool, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("barra-titulo")
        // Tamaño y orden: tres partes, el buscador al centro
        .h(px(ALTO))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_4()
        // Colores
        .bg(tema::con_vidrio(tema::fondo_barras()))
        .border_b_1()
        .border_color(tema::borde())
        // Arrastrar para mover la ventana (ver `zona_de_arrastre`)
        .map(zona_de_arrastre)
        // Izquierda: atrás, adelante, recargar. La izquierda y la derecha se reparten
        // parejo lo que sobra, así el buscador queda al centro (ver `buscador`)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(boton_navegar(
                    "atras",
                    Icono::Izquierda,
                    app.se_puede_atras(),
                    cx,
                    |app, window, cx| app.atras(window, cx),
                ))
                .child(boton_navegar(
                    "adelante",
                    Icono::Derecha,
                    app.se_puede_adelante(),
                    cx,
                    |app, window, cx| app.adelante(window, cx),
                ))
                .child(boton_navegar(
                    "recargar",
                    Icono::Recargar,
                    app.se_puede_recargar(),
                    cx,
                    |app, _, cx| app.recargar(cx),
                )),
        )
        // Centro: el buscador
        .child(buscador(app, cx))
        // Derecha: la cuenta y los botones de la ventana. Crece parejo con la izquierda,
        // pero nunca queda más angosta que lo que tiene: si falta lugar, el que se
        // achica es el buscador
        .child(
            div()
                .flex_1()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(cuenta(app, cx))
                .child(div().w(px(8.0)))
                .child(botones_de_la_ventana(maximizada)),
        )
}

/// Lo que hace que un pedazo de la ventana sirva para moverla: arrastrar mueve,
/// doble clic maximiza y el clic derecho abre el menú de la ventana de KDE.
/// También la usa la cabecera de la barra lateral.
pub fn zona_de_arrastre<E: InteractiveElement + FluentBuilder>(elemento: E) -> E {
    elemento
        // En Windows, arrastrar y el doble clic los hace el sistema: solo hay que
        // decirle que esta es la zona para mover (ahí `start_window_move` no hace nada)
        .when(cfg!(windows), |zona| {
            zona.window_control_area(WindowControlArea::Drag)
        })
        .on_mouse_down(MouseButton::Left, |evento, window, _| {
            if evento.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |evento, window, _| {
            window.show_window_menu(evento.position);
        })
}

/// Un botón dentro de una zona de arrastre: apretarlo no mueve la ventana (y en
/// Windows, la zona de arrastre no lo tapa)
fn no_arrastra<E: InteractiveElement + FluentBuilder>(elemento: E) -> E {
    elemento
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .when(cfg!(windows), |boton| boton.occlude())
}

// ---- Izquierda -----------------------------------------------------------------

/// Atrás, adelante o recargar: redondo, apagado si no se puede
fn boton_navegar(
    id: &'static str,
    icono: Icono,
    se_puede: bool,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Window, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    let boton = div()
        .id(id)
        .size(tema::z(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .map(no_arrastra)
        .child(icono.dibujar(18.0, tema::texto()));
    if se_puede {
        boton
            .hover(|estilo| estilo.bg(tema::superficie_hover()))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, window, cx| al_clic(app, window, cx)))
    } else {
        boton.opacity(0.35)
    }
}

// ---- Centro --------------------------------------------------------------------

/// La caja de búsqueda con la lupa. Un clic en cualquier parte de ella (no solo en el
/// texto) deja el cursor adentro. Enter busca y lleva a la página Buscar.
fn buscador(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("caja-de-busqueda")
        .map(no_arrastra)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, _, window, cx| app.enfocar_busqueda(window, cx)),
        )
        .cursor_text()
        // Parte con su ancho y se achica (hasta 200) solo si no cabe; no crece
        .flex_basis(tema::z(ANCHO_BUSCADOR))
        .flex_shrink(1.0)
        .min_w(tema::z(200.0))
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py_2()
        .rounded(tema::radio_busqueda())
        .bg(tema::superficie())
        .border_1()
        .border_color(tema::borde())
        .child(Icono::Buscar.dibujar(18.0, tema::texto_suave()))
        // Recortada: si el buscador queda angosto, el texto (o el de ejemplo) no se sale
        // por encima de la cuenta
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(
                    app.caja
                        .clone(),
                ),
        )
}

// ---- Derecha -------------------------------------------------------------------

/// La cuenta: "Entrar" sin sesión; con ella, su nombre, que abre el menú (Premium y
/// "Salir")
fn cuenta(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let contenido = match &app.cuenta {
        EstadoCuenta::SinSesion | EstadoCuenta::SesionCerrada => {
            return boton_entrar("Entrar", cx).into_any_element();
        }
        EstadoCuenta::Error(error) => {
            return div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(nota(format!("No se pudo entrar: {error}")))
                .child(boton_entrar("Intentar de nuevo", cx))
                .into_any_element();
        }
        EstadoCuenta::Entrando => {
            return nota("Termina de entrar en la ventana de Google…".into()).into_any_element();
        }
        EstadoCuenta::Revisando => {
            return nota("Revisando tu cuenta…".into()).into_any_element();
        }
        EstadoCuenta::Lista(cuenta) => cuenta,
    };

    div()
        .relative()
        .flex_none()
        .child(
            div()
                .id("cuenta")
                .map(no_arrastra)
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_full()
                .when(app.menu_cuenta, |chip| chip.bg(tema::superficie()))
                .hover(|estilo| estilo.bg(tema::superficie_hover()))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.alternar_menu_cuenta(cx)))
                .child(Icono::Cuenta.dibujar(22.0, tema::texto()))
                .child(
                    div()
                        .max_w(tema::z(160.0))
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(
                            contenido
                                .nombre
                                .clone(),
                        ),
                ),
        )
        // El menú, colgando del borde de abajo a la derecha del nombre
        .when(app.menu_cuenta, |caja| {
            caja.child(
                div()
                    .absolute()
                    .top_full()
                    .right_0()
                    .child(menu_cuenta(contenido.premium, cx)),
            )
        })
        .into_any_element()
}

/// El menú de la cuenta: si tiene Premium y "Salir". Se cierra al hacer clic afuera.
fn menu_cuenta(premium: bool, cx: &Context<Yourust>) -> impl IntoElement {
    let (plan, color) = if premium {
        ("Premium", tema::acento())
    } else {
        ("Sin Premium", tema::texto_suave())
    };
    deferred(
        anchored()
            .anchor(Anchor::TopRight)
            .snap_to_window_with_margin(px(8.0))
            .child(
                div()
                    .id("menu-cuenta")
                    .occlude()
                    .mt_2()
                    .min_w(tema::z(180.0))
                    .flex()
                    .flex_col()
                    .p_1()
                    .rounded(tema::radio_panel())
                    .bg(tema::color_menu())
                    .border_1()
                    .border_color(tema::borde())
                    .shadow_lg()
                    .text_sm()
                    .on_mouse_down_out(cx.listener(|app, _, _, cx| {
                        app.menu_cuenta = false;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .text_color(color)
                            .child(plan),
                    )
                    .child(
                        div()
                            .id("salir")
                            .px_3()
                            .py_2()
                            .rounded(tema::radio_boton())
                            .hover(|estilo| estilo.bg(tema::superficie_hover()))
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.menu_cuenta = false;
                                app.salir(cx);
                            }))
                            .child("Salir"),
                    ),
            ),
    )
}

/// "Entrar con Google": el botón rojo
fn boton_entrar(texto: &'static str, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("entrar")
        .map(no_arrastra)
        .flex_none()
        .px_4()
        .py_1()
        .rounded_full()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .bg(tema::acento())
        .text_color(tema::sobre_acento())
        .opacity(0.9)
        .hover(|estilo| estilo.opacity(1.0))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| app.entrar(cx)))
        .child(texto)
}

/// Un texto suave en lugar de la cuenta (mientras entra o revisa)
fn nota(texto: String) -> impl IntoElement {
    div()
        .flex_none()
        .max_w(tema::z(220.0))
        .truncate()
        .text_sm()
        .text_color(tema::texto_suave())
        .child(SharedString::from(texto))
}

/// Minimizar, maximizar (o restaurar) y cerrar
fn botones_de_la_ventana(maximizada: bool) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        // Minimizar
        .child(
            boton_ventana(
                "minimizar",
                Icono::Minimizar,
                tema::boton_minimizar(),
                tema::texto(),
            )
            .on_click(|_, window, _| window.minimize_window()),
        )
        // Maximizar o restaurar
        .child(
            boton_ventana(
                "maximizar",
                if maximizada {
                    Icono::Restaurar
                } else {
                    Icono::Maximizar
                },
                tema::boton_maximizar(),
                tema::icono_sobre_amarillo(),
            )
            .on_click(|_, window, _| window.zoom_window()),
        )
        // Cerrar: deja la app en la bandeja (o la cierra, si así se eligió o no hay
        // bandeja: ver app/ventana.rs)
        .child(
            boton_ventana("cerrar", Icono::Cerrar, tema::boton_cerrar(), tema::texto())
                .on_click(|_, window, _| window.remove_window()),
        )
}

/// Botón cuadradito con esquinas redondeadas, como los de Nimbo.
/// Al pasar el mouse se pinta de su color, con un brillito alrededor.
fn boton_ventana(
    id: &'static str,
    icono: Icono,
    color: Rgba,
    color_icono_hover: Rgba,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .group(id)
        // Tamaño
        .w(px(36.0))
        .h(px(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        // Colores normales
        .bg(tema::superficie())
        .border_1()
        .border_color(tema::borde())
        // Al pasar el mouse: color, borde y brillo
        .hover(move |estilo| {
            estilo
                .bg(color)
                .border_color(color)
                .shadow(vec![brillo(color)])
        })
        .cursor_pointer()
        // Que apretar el botón no empiece a arrastrar la ventana
        .map(no_arrastra)
        // Ícono: cambia de color junto con el botón
        .child(
            icono
                .dibujar(15.0, tema::texto_suave())
                .group_hover(id, move |estilo| estilo.text_color(color_icono_hover)),
        )
}

/// Brillito de color alrededor del botón
fn brillo(color: Rgba) -> BoxShadow {
    let mut color = Hsla::from(color);
    color.a = 0.6;

    BoxShadow::new(px(0.0), px(0.0), color).blur_radius(px(14.0))
}
