// Las 10 barras verticales del ecualizador. Cada una se mueve con un clic o arrastrando
// (como las del reproductor, pero de arriba abajo): arriba +12 dB, al medio 0, abajo −12.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, Context, DragMoveEvent, EmptyView, FontWeight, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Point, canvas, div, prelude::*,
};

use crate::app::Yourust;
use crate::ecualizador::{BANDAS, MAX_DB};
use crate::tema;

/// Alto de cada barra
const ALTO: f32 = 140.0;

/// Lo que se arrastra: qué barra se tomó
#[derive(Clone, Copy, PartialEq, Eq)]
struct Banda(usize);

/// Las 10 barras en fila, con su frecuencia abajo y sus dB arriba
pub fn barras(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let valores = app
        .audio
        .estado
        .ecualizador
        .barras();
    div()
        .flex()
        .flex_row()
        .justify_between()
        .gap_1()
        .children((0..10).map(|banda| {
            columna(
                banda,
                valores[banda],
                app.limites_bandas
                    .clone(),
                cx,
            )
        }))
}

/// "31", "1k", "16k"
fn nombre_de_banda(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{}k", (hz / 1000.0) as u32)
    } else {
        format!("{}", hz as u32)
    }
}

fn columna(
    banda: usize,
    db: f32,
    limites: Rc<[Cell<Bounds<Pixels>>; 10]>,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let valor = if db > 0.0 {
        format!("+{db}")
    } else {
        format!("{db}")
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(tema::texto_suave())
                .child(valor),
        )
        .child(deslizador(banda, db, limites, cx))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(nombre_de_banda(BANDAS[banda])),
        )
}

/// La barra de una banda: la línea del medio (0 dB), lo lleno desde el medio hasta el
/// valor y una bolita donde está
fn deslizador(
    banda: usize,
    db: f32,
    limites: Rc<[Cell<Bounds<Pixels>>; 10]>,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    // Dónde queda la bolita, desde arriba (0.0) hasta abajo (1.0)
    let desde_arriba = (1.0 - (db / MAX_DB + 1.0) / 2.0).clamp(0.0, 1.0);
    let alto_lleno = (0.5 - desde_arriba).abs() * ALTO;
    let arriba_del_lleno = desde_arriba.min(0.5) * ALTO;
    let limites_al_dibujar = limites.clone();

    div()
        .id(("banda-del-ecualizador", banda))
        // Más ancha que la línea, para atinarle fácil
        .w(tema::z(28.0))
        .h(tema::z(ALTO))
        .relative()
        .flex()
        .justify_center()
        .cursor_pointer()
        // La línea de fondo
        .child(
            div()
                .w(tema::z(4.0))
                .h_full()
                .rounded_full()
                .bg(tema::borde()),
        )
        // Lo lleno, desde 0 dB hasta el valor
        .child(
            div()
                .absolute()
                .top(tema::z(arriba_del_lleno))
                .w(tema::z(4.0))
                .h(tema::z(alto_lleno))
                .rounded_full()
                .bg(tema::acento()),
        )
        // La marca del 0
        .child(
            div()
                .absolute()
                .top(tema::z(ALTO / 2.0 - 0.5))
                .w(tema::z(12.0))
                .h(tema::z(1.0))
                .bg(tema::texto_suave()),
        )
        // La bolita
        .child(
            div()
                .absolute()
                .top(tema::z(desde_arriba * ALTO - 6.0))
                .size(tema::z(12.0))
                .rounded_full()
                .bg(tema::texto()),
        )
        // Anota dónde quedó dibujada (no pinta nada)
        .child(
            canvas(
                move |bounds, _, _| limites_al_dibujar[banda].set(bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, evento: &MouseDownEvent, _, cx| {
                let fraccion = fraccion_en(evento.position, limites[banda].get());
                app.mover_banda(banda, fraccion, cx);
            }),
        )
        // Arrastrar: GPUI sigue avisando aunque el mouse salga de la barra
        .on_drag(Banda(banda), |_, _, _, cx| cx.new(|_| EmptyView))
        .on_drag_move(
            cx.listener(move |app, evento: &DragMoveEvent<Banda>, _, cx| {
                // Todas las barras reciben el arrastre: responde la que se tomó
                if *evento.drag(cx) == Banda(banda) {
                    let fraccion = fraccion_en(
                        evento
                            .event
                            .position,
                        evento.bounds,
                    );
                    app.mover_banda(banda, fraccion, cx);
                }
            }),
        )
}

/// En qué parte de la barra cayó el mouse: 0.0 abajo, 1.0 arriba
fn fraccion_en(posicion: Point<Pixels>, limites: Bounds<Pixels>) -> f32 {
    let alto = f32::from(
        limites
            .size
            .height,
    );
    if alto <= 0.0 {
        return 0.5;
    }
    let desde_abajo = f32::from(limites.bottom() - posicion.y);
    (desde_abajo / alto).clamp(0.0, 1.0)
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use gpui::px;
    use gpui::{point, size};

    #[test]
    fn los_nombres_de_las_bandas() {
        assert_eq!(nombre_de_banda(31.25), "31");
        assert_eq!(nombre_de_banda(1000.0), "1k");
        assert_eq!(nombre_de_banda(16000.0), "16k");
    }

    #[test]
    fn arriba_es_uno_y_abajo_cero() {
        let limites = Bounds::new(point(px(0.0), px(100.0)), size(px(28.0), px(140.0)));
        assert_eq!(fraccion_en(point(px(10.0), px(100.0)), limites), 1.0);
        assert_eq!(fraccion_en(point(px(10.0), px(240.0)), limites), 0.0);
        assert_eq!(fraccion_en(point(px(10.0), px(170.0)), limites), 0.5);
    }
}
