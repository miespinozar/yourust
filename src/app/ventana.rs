// La ventana grande y la bandeja: abrirla, traerla, esconderla y cerrar a la bandeja.
// Y el mini reproductor, que es otra ventana.
//
// En Linux GPUI no sabe esconder una ventana (en Wayland una ventana no puede quedar
// "escondida": o está o no está). Así que esconder es **cerrarla de verdad**: la app
// (la entidad `Yourust`, con el audio, la cola y todo) sigue viva sin ventana y sigue
// sonando. Al volver desde la bandeja se abre una ventana nueva con el mismo tamaño.
// De pasada, mientras está en la bandeja no gasta nada en dibujar.
//
// - La X, Alt+F4 o cerrar desde el panel: si "Cerrar a la bandeja" está prendido y el
//   ícono está en el panel, la app queda en la bandeja; si no, se cierra entera.
// - Clic en el ícono: si la ventana está al frente, la esconde; si no, la trae.
// - "Mostrar yourust" (el menú de la bandeja, Ctrl+Alt+Y, el panel de música): la trae.
// - "Abrir al iniciar sesión": la app parte con `--bandeja`, sin ventana. Si el ícono
//   no aparece en un rato, se abre la ventana igual (si no, no habría cómo llegar a ella).

use std::time::Duration;

use gpui::{
    App, AppContext, Bounds, Context, Entity, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowId, WindowOptions, point, px, size,
};

use crate::inicio_sesion;
use crate::tema;
use crate::vistas::mini::MiniReproductor;

use super::Yourust;

/// Cuánto se espera al ícono de la bandeja al partir escondida (un poco más de lo que
/// la bandeja lo sigue intentando: ver bandeja.rs)
const ESPERA_A_LA_BANDEJA: Duration = Duration::from_secs(65);

/// Tamaño del mini reproductor
const MINI_ANCHO: f32 = 380.0;
const MINI_ALTO: f32 = 132.0;

impl Yourust {
    /// Abre la ventana grande con la app adentro (al partir, o al volver de la bandeja)
    pub fn abrir_ventana(app: Entity<Yourust>, cx: &mut App) {
        let limites = {
            let estado = app.read(cx);
            if estado
                .ventana
                .is_some()
                || estado.abriendo_ventana
            {
                return;
            }
            estado.limites_ventana
        };
        app.update(cx, |app, _| app.abriendo_ventana = true);

        // La primera vez, centrada en la pantalla; después, como quedó la última vez
        let limites = limites.unwrap_or_else(|| {
            WindowBounds::Windowed(Bounds::centered(None, size(px(1200.0), px(780.0)), cx))
        });
        let opciones = WindowOptions {
            window_bounds: Some(limites),
            titlebar: Some(TitlebarOptions {
                title: Some("yourust".into()),
                ..Default::default()
            }),
            // Así KDE agrupa la ventana con el ícono de la app
            app_id: Some("yourust".into()),
            window_min_size: Some(size(px(800.0), px(500.0))),
            // Sin el marco de KDE: yourust dibuja su propia barra y botones.
            // El fondo transparente deja ver la sombra y las esquinas redondeadas (y con
            // el vidrio, además, el escritorio desenfocado: ver `tema::Vidrio`).
            window_decorations: Some(WindowDecorations::Client),
            window_background: tema::fondo_de_la_ventana(),
            ..Default::default()
        };

        // Abrir la ventana es asíncrono: se lanza y queda corriendo sola
        let raiz = app.clone();
        let abrir = cx.open_window(opciones, move |window, cx| {
            raiz.update(cx, |app, cx| app.conectar_ventana(window, cx));
            raiz
        });
        cx.spawn(async move |cx| {
            if let Err(error) = abrir.await {
                log::error!("no se pudo abrir la ventana: {error:#}");
                app.update(cx, |app, _| app.abriendo_ventana = false);
            }
        })
        .detach();
    }

    /// Lo que la app necesita saber de su ventana nueva
    fn conectar_ventana(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ventana = Some(window.window_handle());
        self.abriendo_ventana = false;
        self.ventana_al_frente = true;

        // Al cambiar el tamaño: redibujar, para que el botón de maximizar muestre el
        // ícono correcto (maximizar o restaurar), y anotarlo para reabrirla igual
        cx.observe_window_bounds(window, |app, window, cx| {
            app.limites_ventana = Some(window.window_bounds());
            cx.notify();
        })
        .detach();

        // Si el escritorio pasa a claro u oscuro: para el modo "Como el sistema"
        cx.observe_window_appearance(window, |_, window, cx| {
            tema::poner_sistema_claro(tema::apariencia_clara(window.appearance()));
            cx.refresh_windows();
        })
        .detach();

        // Si la ventana está al frente (las notificaciones son para cuando no)
        cx.observe_window_activation(window, |app, window, _| {
            app.ventana_al_frente = window.is_window_active();
        })
        .detach();
    }

    /// Se cerró una ventana (cualquiera: también el mini reproductor). Si fue la
    /// grande, la app queda en la bandeja o, si no se puede, se cierra.
    pub fn ventana_cerrada(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if self
            .ventana
            .map(|ventana| ventana.window_id())
            != Some(id)
        {
            return;
        }
        self.ventana = None;
        self.ventana_al_frente = false;
        if self.cerrar_a_la_bandeja
            && self
                .bandeja
                .puesta()
        {
            log::info!("la ventana se cerró: yourust sigue en la bandeja");
        } else {
            cx.quit();
        }
    }

    /// Trae la ventana al frente, o la vuelve a abrir si estaba en la bandeja
    pub(super) fn mostrar_ventana(&mut self, cx: &mut Context<Self>) {
        if let Some(ventana) = self.ventana
            && ventana
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        {
            return;
        }
        // Se abre después de esta actualización: abrirla lee la app, que ahora está ocupada
        let app = cx.entity();
        cx.defer(move |cx| Yourust::abrir_ventana(app, cx));
    }

    /// El clic en el ícono de la bandeja: esconde la ventana si está al frente; si no,
    /// la trae
    pub(super) fn mostrar_o_esconder(&mut self, cx: &mut Context<Self>) {
        match self.ventana {
            Some(ventana) if self.ventana_al_frente => {
                // Se cierra después de esta actualización: al cerrarse, GPUI le avisa a
                // la app al tiro (ver `ventana_cerrada`), y ahora está ocupada
                cx.defer(move |cx| {
                    let _ = ventana.update(cx, |_, window, _| window.remove_window());
                });
            }
            _ => self.mostrar_ventana(cx),
        }
    }

    /// Al partir escondida (`--bandeja`): si el ícono no aparece, abrir la ventana igual
    pub fn esperar_la_bandeja(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |vista, cx| {
            let mut esperado = Duration::ZERO;
            while esperado < ESPERA_A_LA_BANDEJA {
                cx.background_executor()
                    .timer(Duration::from_secs(1))
                    .await;
                esperado += Duration::from_secs(1);
                let Ok(puesta) = vista.update(cx, |app, _| {
                    app.bandeja
                        .puesta()
                }) else {
                    return;
                };
                if puesta {
                    return;
                }
            }
            log::warn!("el ícono de la bandeja no apareció: se abre la ventana");
            let _ = vista.update(cx, |app, cx| app.mostrar_ventana(cx));
        })
        .detach();
    }

    // ---- Las opciones ----

    pub fn cierra_a_la_bandeja(&self) -> bool {
        self.cerrar_a_la_bandeja
    }

    pub fn abre_al_iniciar_sesion(&self) -> bool {
        self.al_iniciar_sesion
    }

    /// Prende o apaga que la X deje la app en la bandeja
    pub fn alternar_cerrar_a_la_bandeja(&mut self, cx: &mut Context<Self>) {
        self.cerrar_a_la_bandeja = !self.cerrar_a_la_bandeja;
        self.guardar_ajustes();
        cx.notify();
    }

    /// Prende o apaga que yourust se abra (en la bandeja) al iniciar sesión
    pub fn alternar_al_iniciar_sesion(&mut self, cx: &mut Context<Self>) {
        let prender = !self.al_iniciar_sesion;
        match inicio_sesion::poner(prender) {
            Ok(()) => self.al_iniciar_sesion = prender,
            Err(error) => {
                log::warn!("no se pudo cambiar el inicio de sesión: {error}");
                self.aviso = Some(format!("No se pudo cambiar el inicio de sesión: {error}"));
            }
        }
        cx.notify();
    }

    /// Abre la ventanita del mini reproductor, o la trae al frente si ya está abierta
    pub fn abrir_mini(&mut self, cx: &mut Context<Self>) {
        if let Some(mini) = &self.mini
            && mini
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        {
            return;
        }

        let app = cx.entity();
        // Abajo a la derecha de la pantalla (KDE la acomoda si no cabe)
        let tamano = size(px(MINI_ANCHO), px(MINI_ALTO));
        let opciones = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(80.0), px(80.0)),
                tamano,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("yourust · mini".into()),
                ..Default::default()
            }),
            app_id: Some("yourust".into()),
            window_min_size: Some(tamano),
            is_resizable: false,
            // Sin el marco de KDE, igual que la ventana principal
            window_decorations: Some(WindowDecorations::Client),
            window_background: tema::fondo_de_la_ventana(),
            ..Default::default()
        };
        let abrir = cx.open_window(opciones, move |_, cx| {
            cx.new(|cx| MiniReproductor::new(app, cx))
        });
        cx.spawn(async move |vista, cx| match abrir.await {
            Ok(ventana) => {
                let _ = vista.update(cx, |app, _| app.mini = Some(ventana));
            }
            Err(error) => log::error!("no se pudo abrir el mini reproductor: {error:#}"),
        })
        .detach();
    }
}
