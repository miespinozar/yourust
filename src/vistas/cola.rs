// La cola en la página de Inicio: arriba la portada y el nombre del álbum
// (como la página de álbum de YouTube Music) con "Aleatorio", abajo sus canciones.
// La que suena queda en rojo; un clic en cualquiera la hace sonar.

use gpui::{Context, FontWeight, IntoElement, div, prelude::*};

use crate::app::Yourust;
use crate::audio::Fase;
use crate::cancion::Cancion;
use crate::cola::Cola;
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::artista::nombre_de_artista;
use crate::vistas::barra_reproductor::formatear_tiempo;
use crate::vistas::comun::boton_aleatorio;
use crate::vistas::portada;
use crate::vistas::{agregar, me_gusta, menu_cancion};

/// Tamaño de la portada grande de la cabecera
const PORTADA: f32 = 160.0;

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let titulo = app
        .cola
        .titulo
        .clone()
        .unwrap_or_else(|| "En cola".into());
    let sonando = matches!(
        app.audio
            .estado
            .fase(),
        Fase::Sonando | Fase::Cargando
    );

    div()
        .flex()
        .flex_col()
        .gap_4()
        // Cabecera: portada, nombre y resumen
        .child(cabecera(app, titulo, cx))
        // Una fila por canción
        .child(
            div()
                .flex()
                .flex_col()
                .children(
                    app.cola
                        .canciones
                        .iter()
                        .enumerate()
                        .map(|(indice, cancion)| {
                            let es_la_actual = indice
                                == app
                                    .cola
                                    .actual;
                            fila(
                                app,
                                indice,
                                cancion,
                                es_la_actual,
                                es_la_actual && sonando,
                                cx,
                            )
                        }),
                ),
        )
}

/// La portada grande (la de la primera canción, que en un álbum es la del álbum),
/// el tipo chiquito ("Álbum"), el nombre en grande, "artista · 10 canciones · 38 min"
/// y "Aleatorio" (si hay más de una)
fn cabecera(app: &Yourust, titulo: String, cx: &Context<Yourust>) -> impl IntoElement {
    let primera = app
        .cola
        .canciones
        .first();
    let imagen = primera.and_then(|cancion| app.portada_de(cancion));
    let artista = primera
        .map(|cancion| {
            cancion
                .artista
                .clone()
        })
        .unwrap_or_default();

    div()
        .flex()
        .flex_row()
        .items_end()
        .gap_6()
        .child(portada::dibujar(imagen, PORTADA, tema::radio_tarjeta()))
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                // "Álbum", "EP"… chiquito, arriba del nombre
                .when_some(
                    app.cola
                        .tipo
                        .clone(),
                    |textos, tipo| {
                        textos.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tema::texto_suave())
                                .child(tipo),
                        )
                    },
                )
                .child(
                    div()
                        .text_3xl()
                        .font_weight(FontWeight::BOLD)
                        .child(titulo),
                )
                .child(
                    div()
                        .text_color(tema::texto_suave())
                        .child(resumen(&artista, &app.cola)),
                )
                .when(
                    app.cola
                        .canciones
                        .len()
                        > 1,
                    |textos| {
                        textos.child(
                            div()
                                .pt_2()
                                .flex()
                                .child(boton_aleatorio(
                                    "aleatorio-cola",
                                    Yourust::revolver_la_cola,
                                    cx,
                                )),
                        )
                    },
                ),
        )
}

/// "artista · 10 canciones · 38 min" (sin las partes que no se saben)
fn resumen(artista: &str, cola: &Cola) -> String {
    let cantidad = cola
        .canciones
        .len();
    let mut partes = Vec::new();

    if !artista.is_empty() {
        partes.push(artista.to_owned());
    }
    partes.push(if cantidad == 1 {
        "1 canción".to_owned()
    } else {
        format!("{cantidad} canciones")
    });

    // La duración total, solo si se sabe la de todas
    let total: Option<u64> = cola
        .canciones
        .iter()
        .map(|cancion| {
            cancion
                .duracion
                .map(|duracion| duracion.as_secs())
        })
        .sum();
    if let Some(segundos) = total {
        let minutos = segundos.div_ceil(60);
        partes.push(if minutos >= 60 {
            format!("{} h {} min", minutos / 60, minutos % 60)
        } else {
            format!("{minutos} min")
        });
    }

    partes.join(" · ")
}

/// Una canción: número (o el parlante si suena), título, artista y duración
fn fila(
    app: &Yourust,
    indice: usize,
    cancion: &Cancion,
    es_la_actual: bool,
    suena: bool,
    cx: &Context<Yourust>,
) -> impl IntoElement {
    let color_titulo = if es_la_actual {
        tema::acento()
    } else {
        tema::texto()
    };

    div()
        .id(("cancion-de-la-cola", indice))
        // Tamaño y orden: número | textos | duración
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        // Fondo: marcado si es la actual, y al pasar el mouse
        .when(es_la_actual, |fila| fila.bg(tema::superficie()))
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        // Al hacer clic, suena esta
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_numero(indice, cx)))
        // Número, o el parlante si es la que suena
        .child(
            div()
                .w(tema::z(24.0))
                .flex()
                .justify_end()
                .text_sm()
                .text_color(tema::texto_suave())
                .when(suena, |numero| {
                    numero.child(Icono::Volumen.dibujar(16.0, tema::acento()))
                })
                .when(!suena, |numero| numero.child((indice + 1).to_string())),
        )
        // Título y artista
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
                        .text_color(color_titulo)
                        .child(
                            cancion
                                .titulo
                                .clone(),
                        ),
                )
                .child(
                    nombre_de_artista(
                        ("artista-de-la-cola", indice),
                        cancion
                            .artista
                            .clone(),
                        cancion
                            .artista_id
                            .clone(),
                        cx,
                    )
                    .text_sm(),
                ),
        )
        // La marca de las que metió el aleatorio inteligente
        .when(
            app.cola
                .es_parecida(cancion),
            |fila| fila.child(Icono::Parecida.dibujar(16.0, tema::texto_suave())),
        )
        // Me gusta
        .children(me_gusta::boton(
            app,
            ("me-gusta-de-la-cola", indice),
            cancion,
            16.0,
            cx,
        ))
        .children(agregar::boton(
            app,
            ("agregar-de-la-cola", indice),
            cancion,
            16.0,
            cx,
        ))
        // Más opciones (tocar a continuación, a la cola, radio…)
        .child(menu_cancion::boton(
            ("menu-de-la-cola", indice),
            cancion,
            16.0,
            cx,
        ))
        // Duración
        .child(
            div()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    cancion
                        .duracion
                        .map(formatear_tiempo)
                        .unwrap_or_default(),
                ),
        )
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use std::time::Duration;

    use super::*;
    use crate::cancion::Origen;

    fn cancion(segundos: Option<u64>) -> Cancion {
        Cancion {
            titulo: "x".into(),
            artista: "y".into(),
            duracion: segundos.map(Duration::from_secs),
            album: None,
            portada: None,
            artista_id: None,
            entrada: None,
            origen: Origen::YouTube("x".into()),
        }
    }

    fn cola(canciones: Vec<Cancion>) -> Cola {
        Cola {
            tipo: None,
            titulo: None,
            canciones,
            actual: 0,
            ..Cola::default()
        }
    }

    #[test]
    fn resumen_de_un_album() {
        let cola = cola(vec![
            cancion(Some(206)),
            cancion(Some(240)),
        ]);
        // 446 s son 7 min 26 s: se redondea hacia arriba
        assert_eq!(resumen("Kishida", &cola), "Kishida · 2 canciones · 8 min");
    }

    #[test]
    fn resumen_largo_en_horas() {
        let cola = cola(vec![
            cancion(Some(3600)),
            cancion(Some(1500)),
        ]);
        assert_eq!(resumen("", &cola), "2 canciones · 1 h 25 min");
    }

    #[test]
    fn sin_todas_las_duraciones_no_se_suma() {
        let cola = cola(vec![
            cancion(Some(200)),
            cancion(None),
        ]);
        assert_eq!(resumen("Alguien", &cola), "Alguien · 2 canciones");
    }

    #[test]
    fn una_sola_cancion() {
        let cola = cola(vec![cancion(Some(60))]);
        assert_eq!(resumen("", &cola), "1 canción · 1 min");
    }
}
