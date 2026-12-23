// Barra del reproductor, abajo de todo: canción actual, controles y volumen, y en el
// borde de abajo, de lado a lado, la línea de progreso con los tiempos.
// El tema elige cómo se reparte (ver `tema::Distribucion`): la canción a la izquierda y
// los botones al centro, o los botones a la izquierda y la canción al centro (con una
// cajita detrás, si el tema la pide).
// Lee el estado del motor de audio (audio.rs) cada vez que se dibuja.
//
// El clic derecho en la barra de progreso abre el menú de repetir de A a B (ver
// tramo.rs); el tramo marcado se pinta encima de la barra.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Anchor, Bounds, Context, DragMoveEvent, EmptyView, FontWeight, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Point, ScrollDelta, ScrollEvent, anchored, canvas, deferred, div,
    prelude::*, px, relative,
};

use crate::app::Yourust;
use crate::audio::Fase;
use crate::cola::Repetir;
use crate::iconos::Icono;
use crate::tema::{self, Distribucion};
use crate::vistas::artista::nombre_de_artista;
use crate::vistas::dialogo::texto_de_velocidad;
use crate::vistas::{agregar, me_gusta, portada};

/// Cuántos segundos saltan los botones -5 / +5
const SALTO: i64 = 5;

/// Tamaño de la bolita de las barras (en píxeles)
const BOLITA: f32 = 12.0;

/// Alto de los deslizadores (el progreso y el volumen): más que la barra, para que
/// sea fácil atinarle con el mouse. La fila del progreso mide lo mismo: si no, mide lo
/// que el texto de los tiempos (19 px, por el alto de línea) y la columna no cabe.
const ALTO_DESLIZADOR: f32 = 14.0;

/// Ancho de la canción: a la izquierda, y al centro (que se achica si no cabe)
const ANCHO_CANCION: f32 = 280.0;
const ANCHO_CANCION_AL_CENTRO: f32 = 420.0;

/// Ancho de la caja de los botones cuando van a la izquierda
const ANCHO_BOTONES_A_LA_IZQUIERDA: f32 = 340.0;

/// Lo más baja que puede ser la barra, aunque el tema diga menos: el botón de play
/// (40), el espacio (8) y el progreso (14), con 4 de aire arriba y abajo y el borde.
/// Con menos, el play toca el borde de arriba y la bolita el de abajo.
const ALTO_MINIMO: f32 = 72.0;

/// Las dos barras que se pueden mover con el mouse
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Deslizador {
    Progreso,
    Volumen,
}

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    // Cómo es la barra lo dice el tema: pegada abajo o flotando, con su alto y su color.
    // Nunca más baja que `ALTO_MINIMO`: aquí lleva dos filas (los botones y el progreso).
    let barra = tema::barra_reproductor();
    div()
        // Tamaño y orden: arriba las tres columnas, abajo el progreso
        .h(tema::z(
            barra
                .alto
                .max(ALTO_MINIMO),
        ))
        .flex_none()
        .flex()
        .flex_col()
        .px_4()
        .pb_1()
        // Colores
        .bg(tema::fondo_barra_reproductor())
        .when(!barra.flotante, |barra| {
            barra
                .border_t_1()
                .border_color(tema::borde())
        })
        // Flotando: separada de los bordes (y un poco de la página, arriba), redondeada,
        // con sombra y más relleno a los lados, para que el progreso no toque las curvas
        .when(barra.flotante, |flotante| {
            flotante
                .mx(tema::z(barra.margen[0]))
                .mb(tema::z(barra.margen[1]))
                .mt(tema::z(barra.margen[1] / 2.0))
                .px(tema::z(
                    barra
                        .radio
                        .min(ALTO_MINIMO)
                        / 2.0
                        + 8.0,
                ))
                .rounded(tema::z(barra.radio))
                .border_1()
                .border_color(tema::borde())
                .shadow_lg()
        })
        // Con un ancho máximo (flotando), centrada
        .when_some(
            barra
                .ancho_maximo
                .filter(|_| barra.flotante),
            |barra, ancho| {
                barra
                    .w_full()
                    .max_w(tema::z(ancho))
                    .mx_auto()
            },
        )
        .child(fila_de_arriba(app, barra.distribucion, barra.cajita, cx))
        .child(progreso(app, cx))
        .children(menu_tramo(app, cx))
}

/// La canción, los botones y el volumen, repartidos como diga el tema
fn fila_de_arriba(
    app: &Yourust,
    distribucion: Distribucion,
    cajita: f32,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let fila = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_between();
    match distribucion {
        Distribucion::CancionALaIzquierda => fila
            .child(cancion_actual(app, false, cajita, cx))
            .child(controles(app, cx))
            .child(volumen(app, cx)),
        Distribucion::CancionAlCentro => fila
            .child(
                div()
                    .w(tema::z(ANCHO_BOTONES_A_LA_IZQUIERDA))
                    .flex_none()
                    .flex()
                    .child(controles(app, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .px_4()
                    .child(cancion_actual(app, true, cajita, cx)),
            )
            .child(volumen(app, cx)),
    }
}

/// Abajo, de lado a lado: el tiempo que va, la barra de progreso y lo que dura
fn progreso(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let estado = &app
        .audio
        .estado;
    let posicion = estado.posicion();
    let duracion = estado.duracion();

    // Cuánto de la barra va lleno (0.0 a 1.0)
    let avance = if duracion.is_zero() {
        0.0
    } else {
        (posicion.as_secs_f32() / duracion.as_secs_f32()).min(1.0)
    };

    div()
        .w_full()
        .h(tema::z(ALTO_DESLIZADOR))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .text_xs()
        .text_color(tema::texto_suave())
        .child(formatear_tiempo(posicion))
        .child(deslizador(
            Deslizador::Progreso,
            avance,
            app.marcas_del_tramo(),
            app.limites_progreso
                .clone(),
            cx,
        ))
        .child(formatear_tiempo(duracion))
}

/// Izquierda: portada chica, título y artista
/// Un clic aquí abre (o cierra) la pantalla "Ahora suena" con la letra.
fn cancion_actual(
    app: &Yourust,
    al_centro: bool,
    cajita: f32,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let portada_actual = app
        .cola
        .actual()
        .and_then(|cancion| app.portada_de(cancion));

    let (titulo, artista, artista_id) = match app
        .cola
        .actual()
    {
        Some(cancion) => (
            cancion
                .titulo
                .clone(),
            cancion
                .artista
                .clone(),
            cancion
                .artista_id
                .clone(),
        ),
        None => (
            "Ninguna canción".into(),
            "Elige algo para escuchar".into(),
            None,
        ),
    };

    // Debajo del título, avisar si está bajando, si falló o si hay un aviso de la app
    let estado = &app
        .audio
        .estado;
    // (solo el nombre del artista lleva a su página; un aviso no)
    let (artista, artista_id) = match estado.fase() {
        Fase::Cargando => ("Cargando…".into(), None),
        Fase::Error => (
            estado
                .error()
                .unwrap_or_else(|| "No se pudo reproducir".into()),
            None,
        ),
        _ => match app
            .aviso
            .clone()
        {
            Some(aviso) => (aviso, None),
            None => (artista, artista_id),
        },
    };

    let corazon = app
        .cola
        .actual()
        .and_then(|cancion| me_gusta::boton(app, "me-gusta-actual", cancion, 18.0, cx));
    let agregar_a_playlist = app
        .cola
        .actual()
        .and_then(|cancion| agregar::boton(app, "agregar-actual", cancion, 18.0, cx));

    div()
        .id("cancion-actual")
        // Al centro es más ancha (hay más lugar), pero se achica si no cabe
        .w(tema::z(if al_centro {
            ANCHO_CANCION_AL_CENTRO
        } else {
            ANCHO_CANCION
        }))
        .when(al_centro, |cancion| cancion.max_w_full())
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .rounded_md()
        // La cajita detrás de la canción, si el tema la pide
        .when(cajita > 0.0, |cancion| {
            cancion
                .px_2()
                .py_1()
                .bg(gpui::Rgba {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: cajita,
                })
        })
        .cursor_pointer()
        .hover(|estilo| estilo.bg(tema::superficie()))
        .on_click(cx.listener(|app, _, _, cx| app.alternar_ahora_suena(cx)))
        // Portada
        .child(portada::dibujar(
            portada_actual,
            48.0,
            tema::radio_miniatura(),
        ))
        // Textos
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(titulo),
                )
                .child(nombre_de_artista("artista-de-abajo", artista, artista_id, cx).text_sm()),
        )
        // Me gusta
        .children(corazon)
        // Agregar a playlist
        .children(agregar_a_playlist)
}

/// Centro: botones y barra de progreso
fn controles(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let estado = &app
        .audio
        .estado;

    div()
        .flex_1()
        .max_w(tema::z(560.0))
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        // Botones
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_6()
                // aleatorio / anterior / -5 / play / +5 / siguiente / repetir
                .child(boton_modo(
                    "aleatorio",
                    Icono::Aleatorio,
                    app.aleatorio,
                    cx,
                    |app, cx| app.alternar_aleatorio(cx),
                ))
                .child(boton("anterior", Icono::Anterior, true, cx, |app, cx| {
                    app.anterior(cx)
                }))
                .child(boton_salto(-SALTO, cx))
                .child(boton_play(estado.fase(), cx))
                .child(boton_salto(SALTO, cx))
                .child(boton(
                    "siguiente",
                    Icono::Siguiente,
                    app.cola
                        .hay_siguiente(
                            app.repetir
                                .al_saltar(),
                        ),
                    cx,
                    |app, cx| app.siguiente(cx),
                ))
                .child(boton_modo(
                    "repetir",
                    match app.repetir {
                        Repetir::Una => Icono::RepetirUna,
                        _ => Icono::Repetir,
                    },
                    app.repetir != Repetir::No,
                    cx,
                    |app, cx| app.alternar_repetir(cx),
                )),
        )
}

/// Derecha: volumen. Se mueve con clic, arrastrando o con la ruedita del mouse.
fn volumen(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("zona-volumen")
        .w(tema::z(280.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap_2()
        // Ruedita del mouse: hacia arriba sube, hacia abajo baja
        .on_scroll(cx.listener(|app, evento: &ScrollEvent, _, cx| {
            let pasos = match evento.delta {
                ScrollDelta::Lines(lineas) => lineas.y,
                // Los touchpad mandan píxeles: unos 20 px por paso
                ScrollDelta::Pixels(pixeles) => f32::from(pixeles.y) / 20.0,
            };
            app.girar_volumen(pasos, cx);
        }))
        // Opciones (temporizador, silencios…); con el temporizador puesto, cuánto queda
        .child(boton_opciones(app, cx))
        // Abrir el mini reproductor (una ventanita aparte)
        .child(
            div()
                .id("abrir-mini")
                .mr_3()
                .opacity(0.7)
                .hover(|estilo| estilo.opacity(1.0))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.abrir_mini(cx)))
                .child(Icono::MiniReproductor.dibujar(20.0, tema::texto())),
        )
        .child(Icono::Volumen.dibujar(20.0, tema::texto_suave()))
        .child(
            div()
                .w(tema::z(110.0))
                .flex()
                .child(deslizador(
                    Deslizador::Volumen,
                    app.audio
                        .estado
                        .volumen(),
                    None,
                    app.limites_volumen
                        .clone(),
                    cx,
                )),
        )
}

// ---- Piezas ------------------------------------------------------------------

/// Botón redondo de play, el más destacado.
/// Muestra pausa mientras suena (o mientras baja, porque va a sonar).
fn boton_play(fase: Fase, cx: &Context<Yourust>) -> impl IntoElement {
    let icono = match fase {
        Fase::Sonando | Fase::Cargando => Icono::Pausa,
        _ => Icono::Play,
    };

    div()
        .id("play")
        .size(tema::z(40.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(tema::texto())
        .hover(|estilo| estilo.bg(tema::texto_suave()))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| app.play_pausa(cx)))
        .child(icono.dibujar(18.0, tema::fondo()))
}

/// Botón simple con un ícono (anterior, siguiente…).
/// Se ve un poco apagado y se ilumina al pasar el mouse.
/// Sin `activo` (no hay canción siguiente) queda muy apagado y no responde.
fn boton(
    id: &'static str,
    icono: Icono,
    activo: bool,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .when(activo, |boton| {
            boton
                .opacity(0.7)
                .hover(|estilo| estilo.opacity(1.0))
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        })
        .when(!activo, |boton| boton.opacity(0.25))
        .child(icono.dibujar(22.0, tema::texto()))
}

/// Un botón de modo (aleatorio, repetir): rojo si está prendido, apagado si no
fn boton_modo(
    id: &'static str,
    icono: Icono,
    prendido: bool,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    let color = if prendido {
        tema::acento()
    } else {
        tema::texto()
    };
    div()
        .id(id)
        .when(!prendido, |boton| boton.opacity(0.5))
        .hover(|estilo| estilo.opacity(1.0))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        .child(icono.dibujar(18.0, color))
}

/// El botón de opciones. Con un temporizador puesto se ve la luna y cuánto queda.
fn boton_opciones(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    // Si no está a 1× (o está transpuesto), se ve
    let ajuste = &app
        .audio
        .estado
        .velocidad;
    let velocidad_distinta = (!ajuste.es_normal()).then(|| {
        let mut texto = texto_de_velocidad(ajuste.velocidad());
        if ajuste.semitonos() != 0 {
            texto.push_str(" ♯");
        }
        texto
    });
    let queda = app
        .audio
        .estado
        .dormir_en()
        .map(|en| {
            format!(
                "{} min",
                en.as_secs()
                    .div_ceil(60)
            )
        })
        .or_else(|| {
            app.parar_al_terminar
                .then(|| "al terminar".to_owned())
        });

    div()
        .id("opciones")
        .mr_3()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .opacity(0.7)
        .hover(|estilo| estilo.opacity(1.0))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| app.abrir_opciones(cx)))
        .child(Icono::Opciones.dibujar(20.0, tema::texto()))
        .when_some(velocidad_distinta, |boton, velocidad| {
            boton
                .opacity(1.0)
                .child(
                    div()
                        .text_xs()
                        .text_color(tema::acento())
                        .child(velocidad),
                )
        })
        .when_some(queda, |boton, queda| {
            boton
                .opacity(1.0)
                .child(Icono::Dormir.dibujar(14.0, tema::acento()))
                .child(
                    div()
                        .text_xs()
                        .text_color(tema::acento())
                        .child(queda),
                )
        })
}

/// Botón -5 / +5: la flecha en círculo con el número de segundos al medio.
/// `segundos` negativo retrocede.
fn boton_salto(segundos: i64, cx: &Context<Yourust>) -> impl IntoElement {
    let (id, icono) = if segundos < 0 {
        ("retroceder", Icono::Retroceder)
    } else {
        ("avanzar", Icono::Avanzar)
    };

    div()
        .id(id)
        // El número va encima del ícono, centrado
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .opacity(0.7)
        .hover(|estilo| estilo.opacity(1.0))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.saltar(segundos, cx)))
        .child(icono.dibujar(26.0, tema::texto()))
        .child(
            div()
                .absolute()
                .text_size(tema::z(9.0))
                .font_weight(FontWeight::BOLD)
                .text_color(tema::texto())
                .child(
                    segundos
                        .unsigned_abs()
                        .to_string(),
                ),
        )
}

/// Una barra que se mueve con el mouse: clic para saltar, o arrastrar.
/// `limites` guarda dónde quedó dibujada, porque el clic de GPUI trae la
/// posición del mouse en la ventana, pero no dónde está la barra.
/// `tramo`: el de repetir de A a B, para pintarlo (ver `barra`).
fn deslizador(
    cual: Deslizador,
    lleno: f32,
    tramo: Option<(f32, Option<f32>)>,
    limites: Rc<Cell<Bounds<Pixels>>>,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let id = match cual {
        Deslizador::Progreso => "deslizador-progreso",
        Deslizador::Volumen => "deslizador-volumen",
    };
    let limites_al_dibujar = limites.clone();
    let limites_clic_derecho = limites.clone();

    div()
        .id(id)
        // Más alto que la barra, para que sea fácil atinarle con el mouse
        .flex_1()
        .h(tema::z(ALTO_DESLIZADOR))
        .flex()
        .items_center()
        .relative()
        .cursor_pointer()
        .child(barra(lleno, tramo))
        // Anota dónde quedó dibujada la barra (no pinta nada)
        .child(
            canvas(
                move |bounds, _, _| limites_al_dibujar.set(bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        // Clic: saltar a ese punto
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, evento: &MouseDownEvent, _, cx| {
                let fraccion = fraccion_en(evento.position, limites.get());
                app.mover_deslizador(cual, fraccion, cx);
            }),
        )
        // Clic derecho en el progreso: el menú de repetir de A a B
        .when(cual == Deslizador::Progreso, |barra| {
            let limites = limites_clic_derecho;
            barra.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, evento: &MouseDownEvent, _, cx| {
                    let fraccion = fraccion_en(evento.position, limites.get());
                    app.abrir_menu_tramo(evento.position, fraccion, cx);
                }),
            )
        })
        // Arrastrar: GPUI sigue avisando aunque el mouse salga de la barra.
        // El "fantasma" que acompaña al mouse va vacío.
        .on_drag(cual, |_, _, _, cx| cx.new(|_| EmptyView))
        .on_drag_move(
            cx.listener(move |app, evento: &DragMoveEvent<Deslizador>, _, cx| {
                // Los dos deslizadores reciben el arrastre: solo responde el que se tomó
                if *evento.drag(cx) == cual {
                    let fraccion = fraccion_en(
                        evento
                            .event
                            .position,
                        evento.bounds,
                    );
                    app.mover_deslizador(cual, fraccion, cx);
                }
            }),
        )
}

/// En qué parte de la barra cayó el mouse: 0.0 a la izquierda, 1.0 a la derecha
fn fraccion_en(posicion: Point<Pixels>, limites: Bounds<Pixels>) -> f32 {
    let ancho = f32::from(
        limites
            .size
            .width,
    );
    if ancho <= 0.0 {
        return 0.0;
    }
    let desde_la_izquierda = f32::from(posicion.x - limites.left());
    (desde_la_izquierda / ancho).clamp(0.0, 1.0)
}

/// Barra delgada con la parte llena pintada del color de acento
/// y una bolita en la punta, para ver qué se está agarrando.
/// `lleno` va de 0.0 a 1.0. Con un `tramo` de repetir de A a B (desde y hasta, de 0.0
/// a 1.0), se ve una rayita en cada punta y, si ya tiene fin, el pedazo iluminado.
fn barra(lleno: f32, tramo: Option<(f32, Option<f32>)>) -> impl IntoElement {
    div()
        .flex_1()
        .h(tema::z(4.0))
        .relative()
        .rounded_full()
        .bg(tema::superficie_hover())
        // Parte llena
        .child(
            div()
                .h_full()
                .w(relative(lleno))
                .rounded_full()
                .bg(tema::color_progreso()),
        )
        // El tramo que se repite: iluminado de punta a punta
        .when_some(
            tramo.and_then(|(desde, hasta)| Some((desde, hasta?))),
            |barra, (desde, hasta)| {
                let mut color = tema::color_progreso();
                color.a = 0.35;
                barra.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(relative(desde))
                        .w(relative(hasta - desde))
                        .h_full()
                        .rounded_full()
                        .bg(color),
                )
            },
        )
        // Y una rayita en cada punta
        .when_some(tramo, |barra, (desde, hasta)| {
            barra
                .child(rayita(desde))
                .children(hasta.map(rayita))
        })
        // Bolita roja (el acento): centrada en la punta de la parte llena
        .child(
            div()
                .absolute()
                .left(relative(lleno))
                .top(tema::z(2.0 - BOLITA / 2.0))
                .ml(tema::z(-BOLITA / 2.0))
                .size(tema::z(BOLITA))
                .rounded_full()
                .bg(tema::color_progreso())
                .shadow_sm(),
        )
}

/// La marca de una punta del tramo, en `en` (de 0.0 a 1.0): una rayita parada que
/// sobresale de la barra, con borde oscuro para que se vea encima de la parte llena
fn rayita(en: f32) -> impl IntoElement {
    let alto = 12.0;
    div()
        .absolute()
        .left(relative(en))
        .top(tema::z(2.0 - alto / 2.0))
        .ml(tema::z(-1.5))
        .w(tema::z(3.0))
        .h(tema::z(alto))
        .rounded_sm()
        .bg(tema::color_progreso())
        .border_1()
        .border_color(gpui::rgba(0x00000080))
}

/// El menú del clic derecho en la barra de progreso, si está abierto: marcar desde
/// dónde y hasta dónde se repite, o dejar de repetir. Flota encima de todo, abriéndose
/// hacia arriba desde el mouse; un clic afuera lo cierra.
fn menu_tramo(app: &Yourust, cx: &Context<Yourust>) -> Option<impl IntoElement> {
    let (donde, en) = app.menu_tramo?;
    let repitiendo = app
        .tramo_actual()
        .is_some();
    Some(deferred(
        anchored()
            .position(donde)
            .anchor(Anchor::BottomLeft)
            .snap_to_window_with_margin(px(8.0))
            .child(
                div()
                    .id("menu-tramo")
                    .occlude()
                    .min_w(tema::z(200.0))
                    .flex()
                    .flex_col()
                    .p_1()
                    .rounded(tema::radio_panel())
                    .bg(tema::color_menu())
                    .border_1()
                    .border_color(tema::borde())
                    .shadow_lg()
                    .text_sm()
                    .on_mouse_down_out(cx.listener(|app, _, _, cx| app.cerrar_menu_tramo(cx)))
                    // El punto que se marca
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .text_xs()
                            .text_color(tema::texto_suave())
                            .child(format!("En {}", formatear_tiempo(en))),
                    )
                    .child(opcion_del_menu(
                        "repetir-desde",
                        "Repetir desde aquí",
                        cx,
                        |app, cx| app.repetir_desde(cx),
                    ))
                    .child(opcion_del_menu(
                        "repetir-hasta",
                        "Repetir hasta aquí",
                        cx,
                        |app, cx| app.repetir_hasta(cx),
                    ))
                    .when(repitiendo, |menu| {
                        menu.child(opcion_del_menu(
                            "dejar-de-repetir",
                            "Dejar de repetir",
                            cx,
                            |app, cx| app.dejar_de_repetir(cx),
                        ))
                    }),
            ),
    ))
}

/// Una opción del menú del tramo
fn opcion_del_menu(
    id: &'static str,
    texto: &'static str,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(tema::radio_boton())
        .cursor_pointer()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
        .child(Icono::Repetir.dibujar(16.0, tema::texto()))
        .child(texto)
}

/// 0:00, 3:07, 1:02:45…
pub fn formatear_tiempo(tiempo: Duration) -> String {
    let segundos = tiempo.as_secs();
    let horas = segundos / 3600;
    let minutos = (segundos / 60) % 60;
    let segundos = segundos % 60;

    if horas > 0 {
        format!("{horas}:{minutos:02}:{segundos:02}")
    } else {
        format!("{minutos}:{segundos:02}")
    }
}

// ---- Pruebas ------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use gpui::px;

    fn limites_de_prueba() -> Bounds<Pixels> {
        // Barra de 200 px de ancho que empieza en x = 100
        Bounds::new(
            gpui::point(px(100.0), px(50.0)),
            gpui::size(px(200.0), px(14.0)),
        )
    }

    #[test]
    fn clic_al_medio_es_la_mitad() {
        let posicion = gpui::point(px(200.0), px(55.0));
        assert_eq!(fraccion_en(posicion, limites_de_prueba()), 0.5);
    }

    #[test]
    fn fuera_de_la_barra_queda_en_los_extremos() {
        let izquierda = gpui::point(px(10.0), px(55.0));
        let derecha = gpui::point(px(900.0), px(55.0));
        assert_eq!(fraccion_en(izquierda, limites_de_prueba()), 0.0);
        assert_eq!(fraccion_en(derecha, limites_de_prueba()), 1.0);
    }

    #[test]
    fn barra_sin_dibujar_no_divide_por_cero() {
        let posicion = gpui::point(px(10.0), px(10.0));
        assert_eq!(fraccion_en(posicion, Bounds::default()), 0.0);
    }

    #[test]
    fn tiempo_corto() {
        assert_eq!(formatear_tiempo(Duration::ZERO), "0:00");
        assert_eq!(formatear_tiempo(Duration::from_secs(187)), "3:07");
    }

    #[test]
    fn tiempo_con_horas() {
        assert_eq!(formatear_tiempo(Duration::from_secs(3765)), "1:02:45");
    }

    #[test]
    fn los_milisegundos_no_redondean_hacia_arriba() {
        assert_eq!(formatear_tiempo(Duration::from_millis(59_999)), "0:59");
    }
}
