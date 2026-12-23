// El mini reproductor: una ventanita aparte con la portada, la canción, los botones
// y el progreso, para tener yourust a mano sin la ventana grande.
//
// No tiene estado propio: lee y manda todo a la misma app (la entidad `Yourust`),
// así lo que se toca aquí se ve en la ventana grande y al revés. Se redibuja cada
// vez que la app avisa un cambio (cinco veces por segundo mientras suena).
//
// Es una segunda ventana. En Wayland una ventana normal
// no puede pedir "siempre encima": en KDE se activa con clic derecho sobre la
// ventanita → "Mantener por encima de otras" (el mismo menú de la ventana grande).

use gpui::{
    Context, Corners, Entity, FontWeight, IntoElement, MouseButton, Render, Window,
    WindowControlArea, div, prelude::*, relative,
};

use crate::app::Yourust;
use crate::audio::Fase;
use crate::fondo;
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::{marco, portada};

/// Tamaño de la portada en la ventanita
const PORTADA: f32 = 84.0;

pub struct MiniReproductor {
    app: Entity<Yourust>,
}

impl MiniReproductor {
    pub fn new(app: Entity<Yourust>, cx: &mut Context<Self>) -> Self {
        // Cada vez que la app cambia (suena, avanza, otra canción…), redibujar
        cx.observe(&app, |_, _, cx| cx.notify())
            .detach();
        Self { app }
    }

    /// Le manda algo a la app (play, siguiente…) desde un clic en la ventanita
    fn en_la_app(
        &self,
        cx: &mut Context<Self>,
        accion: impl FnOnce(&mut Yourust, &mut Context<Yourust>),
    ) {
        self.app
            .update(cx, accion);
    }
}

impl Render for MiniReproductor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Lo que se muestra, leído de la app de una vez
        let app = self
            .app
            .read(cx);
        let cancion = app
            .cola
            .actual();
        let imagen = cancion.and_then(|cancion| app.portada_de(cancion));
        let (titulo, artista) = cancion
            .map(|cancion| {
                (
                    cancion
                        .titulo
                        .clone(),
                    cancion
                        .artista
                        .clone(),
                )
            })
            .unwrap_or_else(|| ("Ninguna canción".into(), String::new()));
        let estado = &app
            .audio
            .estado;
        let fase = estado.fase();
        let duracion = estado.duracion();
        let avance = if duracion.is_zero() {
            0.0
        } else {
            (estado
                .posicion()
                .as_secs_f32()
                / duracion.as_secs_f32())
            .min(1.0)
        };
        let hay_siguiente = app
            .cola
            .hay_siguiente(
                app.repetir
                    .al_saltar(),
            );
        let paleta = app.paleta_actual();
        let segundos = app.segundos();

        // El zoom y la fuente, como en la ventana grande
        window.set_rem_size(tema::rem());
        // Y si el escritorio está en claro (por si la ventana grande está en la bandeja)
        tema::poner_sistema_claro(tema::apariencia_clara(window.appearance()));
        // El vidrio, como en la ventana grande: desenfocado detrás y con sus esquinas
        // (las de `rounded_lg`: medio rem)
        window.set_background_appearance(tema::fondo_de_la_ventana());
        window.set_client_corner_radii(Corners::all(tema::z(8.0)));
        let contenido = div()
            .font_family(tema::fuente())
            .size_full()
            .relative()
            .rounded_lg()
            .overflow_hidden()
            // Con el vidrio (o la Mica), el fondo es solo el de la portada: dos
            // translúcidos juntos taparían más de la cuenta
            .when(!tema::hay_transparencia(), |mini| {
                mini.bg(tema::fondo_barras())
            })
            // El fondo con los colores de la portada (el mismo de "Ahora suena")
            .child(
                div()
                    .absolute()
                    .size_full()
                    .opacity(tema::opacidad_del_fondo())
                    .child(fondo::dibujar_segun_tema(
                        &paleta,
                        segundos,
                        app.cola
                            .actual()
                            .and_then(|cancion| app.portada_de(cancion)),
                    )),
            )
            .child(
                div()
                    .size_full()
                    .relative()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .p_3()
                    // Arrastrar para mover; clic derecho: el menú de la ventana de KDE.
                    // En Windows el arrastre lo hace el sistema (ver barra_titulo.rs).
                    .when(cfg!(windows), |zona| {
                        zona.window_control_area(WindowControlArea::Drag)
                    })
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .on_mouse_down(MouseButton::Right, |evento, window, _| {
                        window.show_window_menu(evento.position)
                    })
                    .child(portada::dibujar(imagen, PORTADA, tema::radio_tarjeta()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            // Título y artista
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(titulo),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(tema::texto_suave())
                                    .child(artista),
                            )
                            // anterior / play / siguiente
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_4()
                                    .child(boton(
                                        "mini-anterior",
                                        Icono::Anterior,
                                        true,
                                        cx,
                                        |app, cx| app.anterior(cx),
                                    ))
                                    .child(boton_play(fase, cx))
                                    .child(boton(
                                        "mini-siguiente",
                                        Icono::Siguiente,
                                        hay_siguiente,
                                        cx,
                                        |app, cx| app.siguiente(cx),
                                    )),
                            )
                            // Progreso (solo para mirar: adelantar se hace en la grande)
                            .child(
                                div()
                                    .h(tema::z(3.0))
                                    .w_full()
                                    .rounded_full()
                                    .bg(tema::superficie_hover())
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(avance))
                                            .rounded_full()
                                            .bg(tema::acento()),
                                    ),
                            ),
                    ),
            )
            // Cerrar, arriba a la derecha
            .child(
                div()
                    .id("mini-cerrar")
                    .absolute()
                    .top_1()
                    .right_1()
                    .p_1()
                    .rounded_md()
                    .opacity(0.6)
                    .hover(|estilo| {
                        estilo
                            .opacity(1.0)
                            .bg(tema::superficie_hover())
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .when(cfg!(windows), |boton| boton.occlude())
                    .on_click(|_, window, _| window.remove_window())
                    .child(Icono::Cerrar.dibujar(14.0, tema::texto())),
            );

        marco::envolver(window, contenido)
    }
}

/// Botón redondo de play/pausa
fn boton_play(fase: Fase, cx: &mut Context<MiniReproductor>) -> impl IntoElement {
    let icono = match fase {
        Fase::Sonando | Fase::Cargando => Icono::Pausa,
        _ => Icono::Play,
    };
    div()
        .id("mini-play")
        .size(tema::z(32.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(tema::texto())
        .hover(|estilo| estilo.bg(tema::texto_suave()))
        .cursor_pointer()
        // Que el clic no empiece a mover la ventana
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(cfg!(windows), |boton| boton.occlude())
        .on_click(cx.listener(|mini, _, _, cx| mini.en_la_app(cx, |app, cx| app.play_pausa(cx))))
        .child(icono.dibujar(14.0, tema::fondo()))
}

/// Anterior o siguiente. Sin `activo`, apagado y sin responder.
fn boton(
    id: &'static str,
    icono: Icono,
    activo: bool,
    cx: &mut Context<MiniReproductor>,
    accion: fn(&mut Yourust, &mut Context<Yourust>),
) -> impl IntoElement {
    div()
        .id(id)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(cfg!(windows), |boton| boton.occlude())
        .when(activo, |boton| {
            boton
                .opacity(0.8)
                .hover(|estilo| estilo.opacity(1.0))
                .cursor_pointer()
                .on_click(cx.listener(move |mini, _, _, cx| mini.en_la_app(cx, accion)))
        })
        .when(!activo, |boton| boton.opacity(0.3))
        .child(icono.dibujar(18.0, tema::texto()))
}
