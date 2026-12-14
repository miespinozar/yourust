// yourust: cliente nativo de YouTube Music hecho con GPUI.
// Este archivo solo abre la ventana; la app en sí está en app.rs.

mod ajustes;
mod app;
mod artista;
mod atajos;
mod audio;
mod azar;
mod bandeja;
mod biblioteca;
mod cache;
mod cancion;
mod cola;
mod ecualizador;
mod enlace;
mod entrar;
mod explorar;
mod fondo;
mod iconos;
mod innertube;
mod karaoke;
mod letras;
mod limitador;
mod mpris;
mod notificaciones;
mod opus;
mod portadas;
mod premium;
mod red;
mod sesion;
mod solver;
mod stream;
mod tema;
mod velocidad;
mod vistas;

use std::borrow::Cow;

use gpui::{
    App, Bounds, KeyBinding, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, actions, prelude::*, px, size,
};
use gpui_platform::application;

use crate::ajustes::Ajustes;
use crate::app::Yourust;
use crate::iconos::Recursos;

// El zoom con el teclado: Ctrl+= (o Ctrl++) más grande, Ctrl+- más chico, Ctrl+0 normal.
// Son acciones globales: funcionan esté donde esté el foco.
actions!(
    yourust,
    [
        AcercarZoom,
        AlejarZoom,
        ZoomNormal,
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
        .run(|cx: &mut App| {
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

            // Tamaño inicial de la ventana, centrada en la pantalla
            let tamano = Bounds::centered(None, size(px(1200.0), px(780.0)), cx);

            let opciones = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(tamano)),
                titlebar: Some(TitlebarOptions {
                    title: Some("yourust".into()),
                    ..Default::default()
                }),
                // Así KDE agrupa la ventana con el ícono de la app
                app_id: Some("yourust".into()),
                window_min_size: Some(size(px(800.0), px(500.0))),
                // Sin el marco de KDE: yourust dibuja su propia barra y botones.
                // El fondo transparente deja ver la sombra y las esquinas redondeadas.
                window_decorations: Some(WindowDecorations::Client),
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            };

            // Abrir la ventana es asíncrono: se lanza y queda corriendo sola
            cx.open_window(opciones, |window, cx| cx.new(|cx| Yourust::new(window, cx)))
                .detach_and_log_err(cx);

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
