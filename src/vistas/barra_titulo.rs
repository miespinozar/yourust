// Barra de título propia, arriba de todo: el logo, una zona para arrastrar
// la ventana y los botones de minimizar, maximizar y cerrar (estilo Nimbo).

use gpui::{
    BoxShadow, FontWeight, Hsla, IntoElement, MouseButton, Rgba, WindowControlArea, div,
    prelude::*, px,
};

use crate::iconos::Icono;
use crate::tema;

pub fn dibujar(maximizada: bool) -> impl IntoElement {
    div()
        .id("barra-titulo")
        // Tamaño y orden: logo a la izquierda, botones a la derecha
        .h(px(48.0))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_3()
        // Colores
        .bg(tema::con_vidrio(tema::fondo_barras()))
        .border_b_1()
        .border_color(tema::borde())
        // En Windows, arrastrar y el doble clic los hace el sistema: solo hay que
        // decirle que esta es la zona para mover (ahí `start_window_move` no hace nada)
        .when(cfg!(windows), |barra| {
            barra.window_control_area(WindowControlArea::Drag)
        })
        // Arrastrar para mover la ventana; doble clic para maximizar
        .on_mouse_down(MouseButton::Left, |evento, window, _| {
            if evento.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        // Clic derecho: el menú de la ventana de KDE
        .on_mouse_down(MouseButton::Right, |evento, window, _| {
            window.show_window_menu(evento.position);
        })
        // Logo
        .child(
            div()
                .px_2()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .child("yourust"),
        )
        // Botones de la ventana
        .child(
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
                // Cerrar: deja la app en la bandeja (o la cierra, si así se eligió o no
                // hay bandeja: ver app/ventana.rs)
                .child(
                    boton_ventana("cerrar", Icono::Cerrar, tema::boton_cerrar(), tema::texto())
                        .on_click(|_, window, _| window.remove_window()),
                ),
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
        // Que apretar el botón no empiece a arrastrar la ventana (en Windows, que la
        // zona de arrastre de la barra no lo tape)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(cfg!(windows), |boton| boton.occlude())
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
