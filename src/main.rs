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

use gpui::{
    App, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowOptions, prelude::*, px, size,
};
use gpui_platform::application;

use crate::app::Yourust;
use crate::iconos::Recursos;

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

            cx.activate(true);
        });
}
