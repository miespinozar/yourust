// yourust: cliente nativo de YouTube Music hecho con GPUI.
// Este archivo solo abre la ventana; la app en sí está en app.rs.

// En Windows, el .exe de la release no abre una consola negra al lado de la ventana
// (en debug sí, para ver el registro)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ajustes;
mod app;
mod artista;
// Los atajos globales usan un portal de Linux: en Windows todavía no hay
#[cfg(target_os = "linux")]
mod atajos;
mod audio;
mod azar;
// La bandeja y abrir al iniciar sesión son distintos en cada sistema, pero por fuera
// se usan igual (las mismas funciones con los mismos nombres)
#[cfg(target_os = "linux")]
mod bandeja;
#[cfg(windows)]
#[path = "bandeja_windows.rs"]
mod bandeja;
mod biblioteca;
mod cache;
mod cancion;
mod carpetas;
mod cola;
mod ecualizador;
mod enlace;
mod entrar;
mod escuchas;
mod explorar;
mod fondo;
mod iconos;
#[cfg(target_os = "linux")]
mod inicio_sesion;
#[cfg(windows)]
#[path = "inicio_sesion_windows.rs"]
mod inicio_sesion;
mod innertube;
mod karaoke;
mod letras;
mod limitador;
// Lo poco de Win32 que usan la bandeja y "ahora suena" en Windows
#[cfg(windows)]
mod mensajes_windows;
// Las teclas multimedia y "ahora suena": MPRIS en Linux, SMTC en Windows (por fuera se
// usan igual)
#[cfg(target_os = "linux")]
mod mpris;
#[cfg(windows)]
#[path = "mpris_windows.rs"]
mod mpris;
mod notificaciones;
mod opus;
mod podcast;
mod portadas;
mod premium;
mod reanudar;
mod red;
mod sesion;
mod solver;
mod stream;
mod tema;
mod tramo;
mod velocidad;
mod vistas;

use std::borrow::Cow;

use gpui::{App, KeyBinding, QuitMode, actions, prelude::*};
use gpui_platform::application;

use crate::ajustes::Ajustes;
use crate::app::Yourust;
use crate::iconos::Recursos;

// El zoom con el teclado: Ctrl+= (o Ctrl++) más grande, Ctrl+- más chico, Ctrl+0 normal.
// Y Esc, que cierra lo que esté abierto encima (un menú, una ventanita, los ajustes).
// Son acciones globales: funcionan esté donde esté el foco.
actions!(
    yourust,
    [
        AcercarZoom,
        AlejarZoom,
        ZoomNormal,
        CerrarLoDeEncima,
    ]
);

/// Pone el zoom, lo guarda en los ajustes y redibuja todas las ventanas
fn cambiar_zoom(porcentaje: u32, cx: &mut App) {
    tema::poner_zoom(porcentaje);
    let mut ajustes = Ajustes::cargar();
    ajustes.zoom = tema::zoom();
    ajustes.guardar();
    cx.refresh_windows();
}

fn main() {
    // `yourust --entrar <carpeta>`: la app se abrió a sí misma como la ventanita de
    // "Entrar con Google" (ver entrar.rs). Hace solo eso y termina.
    let argumentos: Vec<String> = std::env::args().collect();
    if argumentos
        .get(1)
        .map(String::as_str)
        == Some(entrar::ARGUMENTO)
        && let Some(carpeta) = argumentos.get(2)
    {
        entrar::ventanita(carpeta.into());
        return;
    }
    // `yourust --bandeja`: abrir escondida en la bandeja, sin ventana (así se abre al
    // iniciar sesión: ver inicio_sesion.rs)
    let escondida = argumentos
        .iter()
        .any(|argumento| argumento == inicio_sesion::ARGUMENTO);

    // Registro: avisos de todo, y más detalle de GPUI y de yourust.
    // Se puede cambiar con RUST_LOG, por ejemplo: RUST_LOG=debug cargo run
    env_logger::Builder::new()
        .filter_level(log::LevelFilter::Warn)
        .filter_module("gpui", log::LevelFilter::Info)
        .filter_module("yourust", log::LevelFilter::Info)
        .parse_default_env()
        .init();

    // Fallas de mentira para probar a mano (ver stream.rs), si se pidieron
    stream::leer_fallas_simuladas();

    // Los íconos van dentro del ejecutable (ver iconos.rs)
    application()
        .with_assets(Recursos)
        .run(move |cx: &mut App| {
            // Las fuentes abiertas que usan los temas van dentro de la app (Inter, Figtree
            // y DM Sans, con licencia OFL: assets/fuentes). Las que no se pueden repartir
            // (como SF Pro o Segoe UI) se cambian por la más parecida de estas.
            let fuentes: Vec<Cow<'static, [u8]>> = vec![
                Cow::Borrowed(include_bytes!("../assets/fuentes/Inter.ttf")),
                Cow::Borrowed(include_bytes!("../assets/fuentes/Figtree.ttf")),
                Cow::Borrowed(include_bytes!("../assets/fuentes/DMSans.ttf")),
            ];
            if let Err(error) = cx
                .text_system()
                .add_fonts(fuentes)
            {
                log::warn!("no se pudieron cargar las fuentes de los temas: {error:#}");
            }

            // Las fuentes instaladas, para no usar una que no está (ver tema.rs)
            tema::anotar_fuentes(
                cx.text_system()
                    .all_font_names(),
            );

            // La app vive aparte de su ventana: cerrar la ventana no la cierra, porque
            // puede quedar en la bandeja. Se cierra con "Salir" o cuando la ventana se
            // cierra sin bandeja (ver app/ventana.rs).
            cx.set_quit_mode(QuitMode::Explicit);
            let app = cx.new(Yourust::new);

            // Cada vez que se cierra una ventana, la app ve si era la suya. Esto además
            // mantiene viva la app mientras no tenga ventana.
            let vigilada = app.clone();
            cx.on_window_closed(move |cx, id| {
                vigilada.update(cx, |app, cx| app.ventana_cerrada(id, cx));
            })
            .detach();

            // Esc
            cx.bind_keys([KeyBinding::new("escape", CerrarLoDeEncima, None)]);
            let para_esc = app.clone();
            cx.on_action(move |_: &CerrarLoDeEncima, cx| {
                para_esc.update(cx, |app, cx| app.cerrar_lo_de_encima(cx));
            });

            if escondida {
                app.update(cx, |app, cx| app.esperar_la_bandeja(cx));
            } else {
                Yourust::abrir_ventana(app, cx);
            }

            // Las teclas de la caja de texto (borrar, flechas, copiar, pegar, Enter…)
            cx.bind_keys(vistas::caja_texto::teclas());

            // El zoom
            cx.bind_keys([
                KeyBinding::new("ctrl-=", AcercarZoom, None),
                KeyBinding::new("ctrl-+", AcercarZoom, None),
                KeyBinding::new("ctrl--", AlejarZoom, None),
                KeyBinding::new("ctrl-0", ZoomNormal, None),
            ]);
            cx.on_action(|_: &AcercarZoom, cx| cambiar_zoom(tema::zoom_movido(1), cx));
            cx.on_action(|_: &AlejarZoom, cx| cambiar_zoom(tema::zoom_movido(-1), cx));
            cx.on_action(|_: &ZoomNormal, cx| cambiar_zoom(100, cx));

            cx.activate(true);
        });
}
