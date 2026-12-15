// Marco de la ventana: como yourust dibuja su propia ventana (sin el marco de KDE),
// aquí van las esquinas redondeadas, la sombra y los bordes invisibles
// para agrandar o achicar la ventana con el mouse.
//
// Basado en el ejemplo window_shadow.rs de GPUI.

use gpui::{
    AnyElement, Bounds, BoxShadow, Corners, CursorStyle, Decorations, HitboxBehavior, Hsla,
    IntoElement, MouseButton, Pixels, Point, ResizeEdge, Size, Tiling, Window, canvas, div, point,
    prelude::*, px, transparent_black,
};

use crate::tema;

/// Ancho del borde invisible para cambiar el tamaño (y de la sombra)
const BORDE_REDIMENSION: Pixels = px(10.0);

/// Radio de las esquinas de la ventana
const REDONDEO: Pixels = px(10.0);

/// Envuelve el contenido de la app con el marco de la ventana
pub fn envolver(window: &mut Window, contenido: impl IntoElement) -> AnyElement {
    // Con el vidrio, KWin desenfoca lo que hay detrás (GPUI no hace nada si no cambió)
    window.set_background_appearance(tema::fondo_de_la_ventana());
    let decoraciones = window.window_decorations();

    // Si KDE dibuja el marco (por ejemplo en X11), no hace falta nada
    let Decorations::Client { tiling } = decoraciones else {
        window.set_client_inset(px(0.0));
        return div()
            .size_full()
            .child(contenido)
            .into_any_element();
    };

    // Le avisa al sistema cuánto espacio es sombra y no ventana
    window.set_client_inset(BORDE_REDIMENSION);

    // Maximizada o en mosaico: sin sombra, sin esquinas y sin bordes
    let suelta = !tiling.is_tiled();

    // Las esquinas de la ventana, para que el desenfoque del vidrio no se salga de ellas
    window.set_client_corner_radii(if suelta {
        Corners::all(REDONDEO)
    } else {
        Corners::default()
    });

    div()
        .id("marco")
        .size_full()
        .bg(transparent_black())
        // Espacio para la sombra y los bordes de redimensión (solo en los lados libres)
        .when(!tiling.top, |marco| marco.pt(BORDE_REDIMENSION))
        .when(!tiling.bottom, |marco| marco.pb(BORDE_REDIMENSION))
        .when(!tiling.left, |marco| marco.pl(BORDE_REDIMENSION))
        .when(!tiling.right, |marco| marco.pr(BORDE_REDIMENSION))
        // Cambia el cursor a flechitas cuando el mouse está en un borde
        .child(cursor_de_bordes(tiling))
        // Redibuja al mover el mouse, para actualizar el cursor
        .on_mouse_move(|_, window, _| window.refresh())
        // Al apretar en un borde, empieza a cambiar el tamaño
        .on_mouse_down(MouseButton::Left, move |evento, window, _| {
            let tamano = window
                .window_bounds()
                .get_bounds()
                .size;

            if let Some(borde) = borde_bajo_el_mouse(evento.position, tamano, tiling) {
                window.start_window_resize(borde);
            }
        })
        // La ventana en sí
        .child(
            div()
                .size_full()
                .overflow_hidden()
                .cursor(CursorStyle::Arrow)
                // Esquinas redondeadas y borde fino
                .when(suelta, |ventana| {
                    ventana
                        .rounded(REDONDEO)
                        .border_1()
                        .border_color(tema::borde())
                        .shadow(vec![sombra()])
                })
                // Que el mouse dentro de la ventana no cambie el cursor de los bordes
                .on_mouse_move(|_, _, cx| cx.stop_propagation())
                .child(contenido),
        )
        .into_any_element()
}

// ---- Piezas ------------------------------------------------------------------

/// Sombra suave alrededor de la ventana
fn sombra() -> BoxShadow {
    let negro = Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: 0.4,
    };

    BoxShadow::new(px(0.0), px(0.0), negro).blur_radius(BORDE_REDIMENSION / 2.0)
}

/// Capa invisible que pone el cursor de redimensión según el borde
fn cursor_de_bordes(tiling: Tiling) -> impl IntoElement {
    canvas(
        // Registra toda la ventana como zona del mouse
        |_, window, _| {
            let tamano = window
                .window_bounds()
                .get_bounds()
                .size;

            window.insert_hitbox(
                Bounds::new(point(px(0.0), px(0.0)), tamano),
                HitboxBehavior::Normal,
            )
        },
        // Elige el cursor según dónde esté el mouse
        move |_, zona, window, _| {
            let tamano = window
                .window_bounds()
                .get_bounds()
                .size;

            let Some(borde) = borde_bajo_el_mouse(window.mouse_position(), tamano, tiling) else {
                return;
            };

            let cursor = match borde {
                ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
                ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
            };

            window.set_cursor_style(cursor, &zona);
        },
    )
    .size_full()
    .absolute()
}

/// En qué borde o esquina está el mouse (o ninguno).
/// Los lados pegados a la pantalla (maximizada o en mosaico) no cuentan.
fn borde_bajo_el_mouse(
    mouse: Point<Pixels>,
    tamano: Size<Pixels>,
    tiling: Tiling,
) -> Option<ResizeEdge> {
    let arriba = !tiling.top && mouse.y < BORDE_REDIMENSION;
    let abajo = !tiling.bottom && mouse.y > tamano.height - BORDE_REDIMENSION;
    let izquierda = !tiling.left && mouse.x < BORDE_REDIMENSION;
    let derecha = !tiling.right && mouse.x > tamano.width - BORDE_REDIMENSION;

    match (arriba, abajo, izquierda, derecha) {
        // Esquinas
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (true, _, _, true) => Some(ResizeEdge::TopRight),
        (_, true, true, _) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        // Lados
        (true, _, _, _) => Some(ResizeEdge::Top),
        (_, true, _, _) => Some(ResizeEdge::Bottom),
        (_, _, true, _) => Some(ResizeEdge::Left),
        (_, _, _, true) => Some(ResizeEdge::Right),
        // Adentro de la ventana
        _ => None,
    }
}
