// La biblioteca de la cuenta (página Biblioteca) y los carruseles del inicio de la
// cuenta (página Inicio). Sin sesión, la Biblioteca invita a entrar.
// Un clic en una canción la hace sonar; en un álbum o playlist, la carga y suena.
//
// Los estantes del inicio van en una sola fila, por páginas, con flechas ‹ › arriba a
// la derecha (no con scroll de lado: un scroll dentro del de la página movería los
// dos). Los de canciones ("Selección rápida") van en columnas de cuatro filas, con
// "Tocar todo". Cuántas caben sale del ancho de los estantes, que se anota al dibujarlos
// (`Yourust::ancho_estantes`).

use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, Pixels, SharedString, canvas, div,
    prelude::*,
};

use crate::app::{EstadoBiblioteca, EstadoCuenta, Yourust};
use crate::biblioteca::{Destino, Estante, Forma, Tarjeta};
use crate::cancion::Cancion;
use crate::iconos::Icono;
use crate::tema;
use crate::vistas::barra_reproductor::formatear_tiempo;
use crate::vistas::comun::mensaje;
use crate::vistas::portada;
use crate::vistas::{agregar, me_gusta, menu_cancion};

/// Tamaño de las tarjetas (como las de la búsqueda)
const TARJETA: f32 = 160.0;

/// Tamaño de la portada de cada canción en la lista
const PORTADA_FILA: f32 = 44.0;

/// Separación entre las tarjetas de un estante (`gap_6`: 1,5 rem)
const SEPARACION_TARJETAS: f32 = 24.0;

/// En un estante de canciones: el ancho mínimo de una columna, la separación entre
/// columnas (`gap_4`: 1 rem), cuántas filas lleva cada una y cuántas columnas como
/// mucho (como YouTube Music)
const COLUMNA_FILAS: f32 = 300.0;
const SEPARACION_COLUMNAS: f32 = 16.0;
const FILAS_POR_COLUMNA: usize = 4;
const COLUMNAS_MAXIMAS: usize = 3;

/// Cuántos caben por página si no se sabe el ancho (el primer cuadro)
const TARJETAS_SIN_ANCHO: usize = 5;

// ---- Página Biblioteca ---------------------------------------------------------

pub fn dibujar(app: &Yourust, cx: &Context<Yourust>) -> impl IntoElement {
    let contenido = div()
        .flex()
        .flex_col()
        .gap_8();

    let cargada = match &app.biblioteca {
        EstadoBiblioteca::Lista(cargada) => cargada,
        EstadoBiblioteca::Cargando => return contenido.child(mensaje("Trayendo tu biblioteca…")),
        EstadoBiblioteca::Nada => {
            let texto = match app.cuenta {
                EstadoCuenta::Revisando | EstadoCuenta::Entrando => "Revisando tu cuenta…",
                _ => {
                    "Entra con tu cuenta de YouTube (arriba a la derecha) para ver tus canciones, playlists y álbumes."
                }
            };
            return contenido.child(mensaje(texto));
        }
    };

    contenido
        // Crear una playlist (se abre la ventanita del nombre) y el historial
        .child(botones_de_arriba(cx))
        .when(
            !cargada
                .playlists
                .is_empty(),
            |contenido| {
                contenido.child(seccion_de_tarjetas(
                    app,
                    "Tus playlists",
                    "playlist",
                    &cargada.playlists,
                    cx,
                ))
            },
        )
        .when(
            !cargada
                .albumes
                .is_empty(),
            |contenido| {
                contenido.child(seccion_de_tarjetas(
                    app,
                    "Tus álbumes",
                    "album",
                    &cargada.albumes,
                    cx,
                ))
            },
        )
        .when(
            !cargada
                .podcasts
                .is_empty(),
            |contenido| {
                contenido.child(seccion_de_tarjetas(
                    app,
                    "Tus podcasts",
                    "podcast",
                    &cargada.podcasts,
                    cx,
                ))
            },
        )
        .child(seccion_gustadas(app, &cargada.gustadas, cx))
}

/// Arriba de todo: "+ Nueva playlist" e "Historial"
fn botones_de_arriba(cx: &Context<Yourust>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .gap_2()
        .child(
            boton_de_arriba("nueva-playlist", Icono::Mas, "Nueva playlist")
                .on_click(cx.listener(|app, _, window, cx| app.abrir_nueva(None, window, cx))),
        )
        .child(
            boton_de_arriba("abrir-historial", Icono::Historial, "Historial")
                .on_click(cx.listener(|app, _, _, cx| app.abrir_historial(cx))),
        )
}

/// Un botón con borde, su ícono y su nombre
fn boton_de_arriba(
    id: &'static str,
    icono: Icono,
    nombre: &'static str,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_4()
        .py_2()
        .rounded(tema::radio_boton())
        .border_1()
        .border_color(tema::borde())
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .child(icono.dibujar(16.0, tema::texto()))
        .child(nombre)
}

/// "Canciones que te gustan": una fila por canción
fn seccion_gustadas(
    app: &Yourust,
    canciones: &[Cancion],
    cx: &Context<Yourust>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(titulo_de_seccion("Canciones que te gustan"))
        .when(canciones.is_empty(), |seccion| {
            seccion.child(mensaje("Todavía no le diste me gusta a ninguna canción."))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .children(
                    canciones
                        .iter()
                        .enumerate()
                        .map(|(indice, cancion)| {
                            fila_cancion(app, "gustada", indice, cancion, cx, |app, indice, cx| {
                                app.tocar_gustada(indice, cx)
                            })
                        }),
                ),
        )
}

/// Una canción en una lista (las que te gustan, el historial): portada, título,
/// "artista • álbum", me gusta, agregar a playlist y duración. `clave` distingue sus
/// botones de los de otras listas; un clic en la fila llama a `tocar` con su número.
pub fn fila_cancion(
    app: &Yourust,
    clave: &'static str,
    indice: usize,
    cancion: &Cancion,
    cx: &Context<Yourust>,
    tocar: impl Fn(&mut Yourust, usize, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    let detalle = match &cancion.album {
        Some(album) => format!("{} • {album}", cancion.artista),
        None => cancion
            .artista
            .clone(),
    };

    div()
        .id(ElementId::named_usize(format!("{clave}-cancion"), indice))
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
            app.portada_de(cancion),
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
                        .child(
                            cancion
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
        // Me gusta
        .children(me_gusta::boton(
            app,
            ElementId::named_usize(format!("{clave}-me-gusta"), indice),
            cancion,
            16.0,
            cx,
        ))
        .children(agregar::boton(
            app,
            ElementId::named_usize(format!("{clave}-agregar"), indice),
            cancion,
            16.0,
            cx,
        ))
        // Más opciones (tocar a continuación, a la cola, radio…)
        .child(menu_cancion::boton(
            ElementId::named_usize(format!("{clave}-menu"), indice),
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

// ---- Inicio de la cuenta -------------------------------------------------------

/// Los carruseles del inicio de la cuenta, si hay sesión y ya llegaron
pub fn estantes_del_inicio(app: &Yourust, cx: &Context<Yourust>) -> Option<impl IntoElement> {
    let EstadoBiblioteca::Lista(cargada) = &app.biblioteca else {
        return None;
    };
    if cargada
        .inicio
        .is_empty()
    {
        return None;
    }
    let ancho = app
        .ancho_estantes
        .clone();
    Some(
        div()
            .relative()
            // Nunca más ancho que la página: si no, lo de adentro lo ensancha, el ancho
            // medido crece, caben más por página y se ensancha más (y se sale por la
            // derecha)
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap_8()
            // Anota cuánto miden de ancho (no pinta nada). Si cambió (se movió el tamaño
            // de la ventana), se dibuja de nuevo con lo que cabe ahora.
            .child(
                canvas(
                    move |limites, window, _| {
                        let medido: Pixels = limites
                            .size
                            .width;
                        if medido != ancho.get() {
                            ancho.set(medido);
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(
                cargada
                    .inicio
                    .iter()
                    .enumerate()
                    .map(|(numero, estante)| dibujar_estante(app, numero, estante, cx)),
            ),
    )
}

/// Un estante del inicio: su cabecera y la página que se está viendo
fn dibujar_estante(
    app: &Yourust,
    numero: usize,
    estante: &Estante,
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    let nombre = format!("estante-{numero}");
    let ancho = ancho_de_los_estantes(app);
    let columnas = columnas_de_filas(ancho);
    let por_pagina = match estante.forma {
        Forma::Tarjetas => ancho.map_or(TARJETAS_SIN_ANCHO, |ancho| {
            cuantos_caben(
                ancho,
                f32::from(tema::z(TARJETA)),
                f32::from(tema::z(SEPARACION_TARJETAS)),
            )
        }),
        Forma::Filas => columnas * FILAS_POR_COLUMNA,
    };
    let total = estante
        .tarjetas
        .len();
    let paginas = total
        .div_ceil(por_pagina)
        .max(1);
    let pagina = app
        .paginas_de_estantes
        .get(&estante.titulo)
        .copied()
        .unwrap_or(0)
        .min(paginas - 1);
    let desde = pagina * por_pagina;
    let a_la_vista = &estante.tarjetas[desde..(desde + por_pagina).min(total)];

    let cuerpo: AnyElement = match estante.forma {
        Forma::Tarjetas => fila_de_tarjetas(app, &nombre, desde, a_la_vista, cx).into_any_element(),
        Forma::Filas => {
            columnas_de_canciones(app, &nombre, desde, a_la_vista, columnas, cx).into_any_element()
        }
    };

    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_4()
        .child(cabecera_de_estante(estante, &nombre, pagina, paginas, cx))
        .child(cuerpo)
}

/// El título y, a la derecha, "Tocar todo" (en los de canciones) y las flechas ‹ ›
/// (si hay más de una página)
fn cabecera_de_estante(
    estante: &Estante,
    nombre: &str,
    pagina: usize,
    paginas: usize,
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    let titulo = estante
        .titulo
        .clone();
    let para_tocar = titulo.clone();
    let para_atras = titulo.clone();
    let para_adelante = titulo.clone();

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(titulo),
        )
        // "Tocar todo"
        .when(estante.forma == Forma::Filas, |cabecera| {
            cabecera.child(
                div()
                    .id(SharedString::from(format!("{nombre}-tocar-todo")))
                    .flex_none()
                    .px_3()
                    .py_1()
                    .rounded(tema::radio_boton())
                    .border_1()
                    .border_color(tema::borde())
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|estilo| estilo.bg(tema::superficie_hover()))
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| app.tocar_estante(&para_tocar, cx)))
                    .child("Tocar todo"),
            )
        })
        // Las flechas
        .when(paginas > 1, |cabecera| {
            cabecera
                .child(flecha(
                    format!("{nombre}-atras"),
                    Icono::Izquierda,
                    pagina > 0,
                    cx,
                    move |app, cx| app.mover_estante(&para_atras, -1, cx),
                ))
                .child(flecha(
                    format!("{nombre}-adelante"),
                    Icono::Derecha,
                    pagina + 1 < paginas,
                    cx,
                    move |app, cx| app.mover_estante(&para_adelante, 1, cx),
                ))
        })
}

/// Una flecha redonda de un estante. Apagada (sin clic) si ya está en la punta.
fn flecha(
    id: String,
    icono: Icono,
    se_puede: bool,
    cx: &Context<Yourust>,
    al_clic: impl Fn(&mut Yourust, &mut Context<Yourust>) + 'static,
) -> impl IntoElement {
    let boton = div()
        .id(SharedString::from(id))
        .flex_none()
        .size(tema::z(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(tema::borde())
        .child(icono.dibujar(18.0, tema::texto()));
    if se_puede {
        boton
            .hover(|estilo| estilo.bg(tema::superficie_hover()))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| al_clic(app, cx)))
    } else {
        boton.opacity(0.35)
    }
}

/// Las tarjetas de la página, en una sola fila
fn fila_de_tarjetas(
    app: &Yourust,
    nombre: &str,
    desde: usize,
    tarjetas: &[Tarjeta],
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_row()
        .gap_6()
        .overflow_hidden()
        .children(
            tarjetas
                .iter()
                .enumerate()
                .map(|(indice, tarjeta)| {
                    dibujar_tarjeta(
                        app,
                        ElementId::named_usize(nombre.to_owned(), desde + indice),
                        tarjeta,
                        cx,
                    )
                }),
        )
}

/// Las canciones de la página, en `columnas` columnas de cuatro filas (de arriba
/// abajo y después a la siguiente columna, como YouTube Music)
fn columnas_de_canciones(
    app: &Yourust,
    nombre: &str,
    desde: usize,
    tarjetas: &[Tarjeta],
    columnas: usize,
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    let mut hechas: Vec<AnyElement> = tarjetas
        .chunks(FILAS_POR_COLUMNA)
        .enumerate()
        .map(|(columna, filas)| {
            // Recortada: si no, un título largo ensancha la columna y la última se sale
            // por la derecha
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap_1()
                .children(
                    filas
                        .iter()
                        .enumerate()
                        .map(|(fila, tarjeta)| {
                            let indice = desde + columna * FILAS_POR_COLUMNA + fila;
                            fila_de_estante(
                                app,
                                ElementId::named_usize(format!("{nombre}-fila"), indice),
                                indice,
                                tarjeta,
                                cx,
                            )
                        }),
                )
                .into_any_element()
        })
        .collect();
    // En la última página, columnas vacías para que las otras no se estiren
    while hechas.len() < columnas {
        hechas.push(
            div()
                .flex_1()
                .min_w_0()
                .into_any_element(),
        );
    }

    div()
        .w_full()
        .flex()
        .flex_row()
        .gap_4()
        .children(hechas)
}

/// Una canción de un estante: portada chica, título, "artista • reproducciones", me
/// gusta y agregar a playlist. Un clic la hace sonar (y sigue con su radio).
fn fila_de_estante(
    app: &Yourust,
    id: ElementId,
    indice: usize,
    tarjeta: &Tarjeta,
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    let imagen = app.portada_de_tarjeta(tarjeta);
    let para_el_clic = tarjeta.clone();
    let cancion = match &tarjeta.destino {
        Destino::Cancion(cancion) => Some(cancion),
        _ => None,
    };

    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_2()
        .py_1()
        .rounded_lg()
        .hover(|estilo| estilo.bg(tema::superficie_hover()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_tarjeta(&para_el_clic, cx)))
        .child(portada::dibujar(
            imagen,
            PORTADA_FILA,
            tema::radio_miniatura(),
        ))
        // Título y "artista • reproducciones"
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
                        .child(
                            tarjeta
                                .titulo
                                .clone(),
                        ),
                )
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(tema::texto_suave())
                        .child(
                            tarjeta
                                .subtitulo
                                .clone(),
                        ),
                ),
        )
        .children(cancion.and_then(|cancion| {
            me_gusta::boton(
                app,
                ElementId::named_usize("estante-me-gusta", indice),
                cancion,
                16.0,
                cx,
            )
        }))
        .children(cancion.and_then(|cancion| {
            agregar::boton(
                app,
                ElementId::named_usize("estante-agregar", indice),
                cancion,
                16.0,
                cx,
            )
        }))
        // Más opciones (tocar a continuación, a la cola, radio…)
        .children(cancion.map(|cancion| {
            menu_cancion::boton(
                ElementId::named_usize("estante-menu", indice),
                cancion,
                16.0,
                cx,
            )
        }))
}

/// Cuánto miden de ancho los estantes (lo anotado al dibujarlos la vez anterior).
/// `None` mientras no se hayan dibujado.
fn ancho_de_los_estantes(app: &Yourust) -> Option<f32> {
    let ancho = f32::from(
        app.ancho_estantes
            .get(),
    );
    (ancho > 0.0).then_some(ancho)
}

/// Cuántas columnas de canciones caben (de una a tres)
fn columnas_de_filas(ancho: Option<f32>) -> usize {
    ancho
        .map_or(COLUMNAS_MAXIMAS, |ancho| {
            cuantos_caben(
                ancho,
                f32::from(tema::z(COLUMNA_FILAS)),
                f32::from(tema::z(SEPARACION_COLUMNAS)),
            )
        })
        .min(COLUMNAS_MAXIMAS)
}

/// Cuántos elementos de `elemento` de ancho, separados por `separacion`, caben en
/// `ancho` (al menos uno)
fn cuantos_caben(ancho: f32, elemento: f32, separacion: f32) -> usize {
    (((ancho + separacion) / (elemento + separacion)).floor() as usize).max(1)
}

// ---- Piezas --------------------------------------------------------------------

/// Un título y sus tarjetas, que bajan de línea si no caben
pub(crate) fn seccion_de_tarjetas(
    app: &Yourust,
    titulo: &str,
    nombre: &str,
    tarjetas: &[Tarjeta],
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(titulo.to_owned())),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_6()
                .children(
                    tarjetas
                        .iter()
                        .enumerate()
                        .map(|(indice, tarjeta)| {
                            dibujar_tarjeta(
                                app,
                                ElementId::named_usize(nombre.to_owned(), indice),
                                tarjeta,
                                cx,
                            )
                        }),
                ),
        )
}

/// Una tarjeta: portada, título y subtítulo. Un clic la hace sonar.
pub(crate) fn dibujar_tarjeta(
    app: &Yourust,
    id: ElementId,
    tarjeta: &Tarjeta,
    cx: &Context<Yourust>,
) -> impl IntoElement + use<> {
    let imagen = app.portada_de_tarjeta(tarjeta);
    let para_el_clic = tarjeta.clone();

    div()
        .id(id)
        .w(tema::z(TARJETA))
        .flex()
        .flex_col()
        .gap_2()
        .cursor_pointer()
        .opacity(0.95)
        .hover(|estilo| estilo.opacity(1.0))
        .on_click(cx.listener(move |app, _, _, cx| app.tocar_tarjeta(&para_el_clic, cx)))
        .child(portada::dibujar(imagen, TARJETA, tema::radio_tarjeta()))
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    tarjeta
                        .titulo
                        .clone(),
                ),
        )
        .child(
            div()
                .truncate()
                .text_sm()
                .text_color(tema::texto_suave())
                .child(
                    tarjeta
                        .subtitulo
                        .clone(),
                ),
        )
}

fn titulo_de_seccion(texto: &'static str) -> impl IntoElement {
    div()
        .text_xl()
        .font_weight(FontWeight::BOLD)
        .child(texto)
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cuantos_caben_cuenta_las_separaciones() {
        // 160 + 24 + 160 + 24 + 160 = 528
        assert_eq!(cuantos_caben(528.0, 160.0, 24.0), 3);
        assert_eq!(cuantos_caben(527.0, 160.0, 24.0), 2);
        // Aunque no quepa ni uno, va uno
        assert_eq!(cuantos_caben(50.0, 160.0, 24.0), 1);
    }
}
