// La página de un podcast: la cabecera con su portada, "Podcast", el nombre, quién lo
// hace y la descripción; "Reproducir el último", y los episodios (un clic suenan desde
// ese). Al final, "Ver más episodios" si hay más. "← Volver" lleva a donde se estaba.
//
// Cada episodio muestra su fecha y, si quedó a medias, dónde (ver reanudar.rs).

use std::time::Duration;

use gpui::{Context, ElementId, FontWeight, IntoElement, div, prelude::*};

use crate::app::{EstadoPodcast, Yourust};
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::podcast::Podcast;
use crate::tema;
use crate::vistas::barra_reproductor::formatear_tiempo;
use crate::vistas::portada;

/// Tamaño de la portada de la cabecera
const PORTADA: f32 = 180.0;

/// Tamaño de la portada de cada episodio en la lista
const PORTADA_FILA: f32 = 56.0;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let pagina = div()
        .id("pagina-podcast")
        // Ocupa el resto del ancho y hace scroll si no cabe
        .flex_1()
        .h_full()
        .min_w_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_6()
        .pb_8()
        .child(volver(cx));

    match &app.podcast {
        EstadoPodcast::Listo(abierto) => pagina
            .child(cabecera(app, abierto, cx))
            .child(episodios(app, abierto, cx)),
        EstadoPodcast::Cargando(_) | EstadoPodcast::Nada => {
            pagina.child(mensaje("Cargando el podcast…"))
        }
        EstadoPodcast::Error(error) => {
            pagina.child(mensaje(&format!("No se pudo abrir el podcast: {error}")))
        }
    }
}

fn volver(cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .id("volver-del-podcast")
        .px_8()
        .pt_6()
        .text_sm()
        .text_color(tema::texto_suave())
        .hover(|estilo| estilo.text_color(tema::texto()))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| app.volver_del_podcast(cx)))
        .child("← Volver")
}

fn mensaje(texto: &str) -> impl IntoElement {
    div()
        .px_8()
        .text_color(tema::texto_suave())
        .child(texto.to_owned())
}

// ---- Cabecera ----

/// Portada, "Podcast", el nombre en grande, quién lo hace, la descripción y el botón
fn cabecera(app: &Yourust, abierto: &Podcast, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .px_8()
        .flex()
        .flex_row()
        .items_end()
        .gap_6()
        .child(portada::dibujar(
            app.portadas
                .de(&abierto.id),
            PORTADA,
            tema::radio_tarjeta(),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(tema::texto_suave())
                        .child("Podcast"),
                )
                .child(
                    div()
                        .text_3xl()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(
                            abierto
                                .titulo
                                .clone(),
                        ),
                )
                .children(
                    abierto
                        .autor
                        .clone()
                        .map(|autor| {
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(autor)
                        }),
                )
                // La descripción, en tres líneas como mucho
                .children(
                    abierto
                        .descripcion
                        .clone()
                        .map(|descripcion| {
                            div()
                                .text_sm()
                                .text_color(tema::texto_suave())
                                .line_clamp(3)
                                .child(descripcion)
                        }),
                )
                // El botón: suena el episodio más nuevo
                .when(
                    !abierto
                        .episodios
                        .is_empty(),
                    |cabecera| cabecera.child(boton_reproducir(cx)),
                ),
        )
}

/// "Reproducir el último": el botón rojo, suena el episodio más nuevo (y después los
/// anteriores)
fn boton_reproducir(cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .pt_2()
        .flex()
        .child(
            div()
                .id("reproducir-podcast")
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .rounded(tema::radio_boton())
                .bg(tema::acento())
                .text_color(tema::sobre_acento())
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|estilo| estilo.opacity(0.85))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.tocar_episodio(0, cx)))
                .child(Icono::Play.dibujar(16.0, tema::sobre_acento()))
                .child("Reproducir el último"),
        )
}

// ---- Episodios ----

fn episodios(app: &Yourust, abierto: &Podcast, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .px_8()
        .flex()
        .flex_col()
        .gap_1()
        .when(
            abierto
                .episodios
                .is_empty(),
            |lista| lista.child(mensaje("Este podcast no tiene episodios todavía.")),
        )
        .children(
            abierto
                .episodios
                .iter()
                .enumerate()
                .map(|(indice, episodio)| {
                    // En su propia página el programa sobra: va la fecha
                    let detalle = episodio
                        .album
                        .clone()
                        .unwrap_or_default();
                    fila_episodio(
                        app,
                        "podcast",
                        indice,
                        episodio,
                        detalle,
                        cx,
                        |app, indice, cx| app.tocar_episodio(indice, cx),
                    )
                }),
        )
        // Más episodios
        .when(
            abierto
                .siguiente
                .is_some(),
            |lista| lista.child(boton_mas(app.trayendo_episodios, cx)),
        )
}

/// "Ver más episodios" (o "Trayendo más…" mientras llegan)
fn boton_mas(trayendo: bool, cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .pt_4()
        .flex()
        .child(
            div()
                .id("mas-episodios")
                .px_4()
                .py_2()
                .rounded(tema::radio_boton())
                .border_1()
                .border_color(tema::borde())
                .text_sm()
                .when(!trayendo, |boton| {
                    boton
                        .hover(|estilo| estilo.bg(tema::superficie_hover()))
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| app.mas_episodios(cx)))
                })
                .when(trayendo, |boton| boton.text_color(tema::texto_suave()))
                .child(if trayendo {
                    "Trayendo más episodios…"
                } else {
                    "Ver más episodios"
                }),
        )
}

/// Un episodio en una lista (su página, la búsqueda): portada, título, `detalle` (la
/// fecha, o el programa y la fecha) y, si quedó a medias, dónde; a la derecha la
/// duración. El que suena va en rojo. Un clic llama a `tocar` con su número.
pub fn fila_episodio(
    app: &Yourust,
    clave: &'static str,
    indice: usize,
    episodio: &Cancion,
    detalle: String,
    cx: &Context<Yourust>,
    tocar: impl Fn(&mut Yourust, usize, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    let suena = app
        .cola
        .actual()
        .and_then(Cancion::video_id)
        .is_some_and(|sonando| episodio.video_id() == Some(sonando));
    let detalle = match app.donde_quedo(episodio) {
        Some(en) => unir(&detalle, &format!("Quedaste en {}", formatear_tiempo(en))),
        None => detalle,
    };

    div()
        .id(ElementId::named_usize(format!("{clave}-episodio"), indice))
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| tocar(app, indice, cx)))
        .child(portada::dibujar(
            app.portada_de(episodio),
            PORTADA_FILA,
            tema::radio_miniatura(),
        ))
        // Título y detalle
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(suena, |titulo| titulo.text_color(tema::acento()))
                        .child(
                            episodio
                                .titulo
                                .clone(),
                        ),
                )
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(detalle),
                ),
        )
        // Duración
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(texto_de_duracion(episodio.duracion)),
        )
}

/// "hace 5 d" + "Quedaste en 34:10" → "hace 5 d • Quedaste en 34:10" (sin el punto si
/// falta uno)
fn unir(uno: &str, otro: &str) -> String {
    if uno.is_empty() {
        otro.to_owned()
    } else {
        format!("{uno} • {otro}")
    }
}

/// La duración de un episodio: "2 h 2 min", "45 min" (viene redondeada)
fn texto_de_duracion(duracion: Option<Duration>) -> String {
    let Some(duracion) = duracion else {
        return String::new();
    };
    let minutos = duracion.as_secs() / 60;
    match (minutos / 60, minutos % 60) {
        (0, 0) => formatear_tiempo(duracion),
        (0, minutos) => format!("{minutos} min"),
        (horas, 0) => format!("{horas} h"),
        (horas, minutos) => format!("{horas} h {minutos} min"),
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_duracion_va_en_horas_y_minutos() {
        let minutos = |minutos: u64| Some(Duration::from_secs(minutos * 60));
        assert_eq!(texto_de_duracion(minutos(122)), "2 h 2 min");
        assert_eq!(texto_de_duracion(minutos(45)), "45 min");
        assert_eq!(texto_de_duracion(minutos(60)), "1 h");
        assert_eq!(texto_de_duracion(Some(Duration::from_secs(30))), "0:30");
        assert_eq!(texto_de_duracion(None), "");
    }

    #[test]
    fn el_detalle_se_une_con_un_punto() {
        assert_eq!(
            unir("hace 5 d", "Quedaste en 3:00"),
            "hace 5 d • Quedaste en 3:00"
        );
        assert_eq!(unir("", "Quedaste en 3:00"), "Quedaste en 3:00");
    }
}
