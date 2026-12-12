// Vista principal: arma la ventana con sus tres partes
// (barra lateral, contenido y reproductor) y guarda en qué página estamos
// y qué hay en la cola.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Bounds, Context, Image, IntoElement, Pixels, Render, Window, div, prelude::*};

use crate::audio::{Audio, Fase};
use crate::cache;
use crate::cancion::Cancion;
use crate::cola::Cola;
use crate::enlace::{self, Enlace};
use crate::iconos::Icono;
use crate::innertube;
use crate::portadas::{self, Portadas};
use crate::tema;
use crate::vistas::barra_reproductor::Deslizador;
use crate::vistas::{barra_lateral, barra_reproductor, barra_titulo, contenido, marco};

// ---- Páginas -----------------------------------------------------------------

/// Las páginas a las que se llega desde la barra lateral
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pagina {
    Inicio,
    Explorar,
    Biblioteca,
}

impl Pagina {
    pub const TODAS: [Pagina; 3] = [
        Pagina::Inicio,
        Pagina::Explorar,
        Pagina::Biblioteca,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Pagina::Inicio => "Inicio",
            Pagina::Explorar => "Explorar",
            Pagina::Biblioteca => "Biblioteca",
        }
    }

    pub fn icono(self) -> Icono {
        match self {
            Pagina::Inicio => Icono::Inicio,
            Pagina::Explorar => Icono::Explorar,
            Pagina::Biblioteca => Icono::Biblioteca,
        }
    }
}

// ---- Estado de la app --------------------------------------------------------

/// Cada cuánto se mira el motor de audio para redibujar el reproductor
const REFRESCO: Duration = Duration::from_millis(200);

/// Cuánto sube o baja el volumen cada paso de la ruedita del mouse
const PASO_VOLUMEN: f32 = 0.05;

/// "Anterior" vuelve al inicio de la canción si ya pasó este tiempo;
/// si no, va a la canción de antes (como en casi todos los reproductores)
const REINICIAR_DESDE: Duration = Duration::from_secs(3);

/// Mientras no exista la búsqueda, el link del álbum o canción se pasa así:
/// `YOURUST_VIDEO="https://music.youtube.com/playlist?list=…" cargo run`
const VARIABLE_ENLACE: &str = "YOURUST_VIDEO";

pub struct Yourust {
    pub pagina: Pagina,
    pub audio: Audio,
    /// Las canciones por tocar y cuál suena
    pub cola: Cola,
    /// Un mensaje para mostrar abajo del título (cargando el álbum, un link raro…)
    pub aviso: Option<String>,
    /// Las portadas que ya llegaron (ver portadas.rs)
    pub portadas: Portadas,
    /// Dónde quedó dibujada cada barra en la pantalla, para saber
    /// a qué punto de la barra corresponde un clic (ver `deslizador`)
    pub limites_progreso: Rc<Cell<Bounds<Pixels>>>,
    pub limites_volumen: Rc<Cell<Bounds<Pixels>>>,
}

impl Yourust {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Redibuja al cambiar el tamaño de la ventana, para que el botón
        // de maximizar muestre el ícono correcto (maximizar o restaurar)
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();

        let audio = Audio::iniciar();
        Self::vigilar_audio(&audio, cx);

        let mut app = Self {
            pagina: Pagina::Inicio,
            audio,
            cola: Cola::de_una(Cancion::gymnopedie()),
            aviso: None,
            portadas: Portadas::default(),
            limites_progreso: Rc::default(),
            limites_volumen: Rc::default(),
        };

        // Dejar listo lo de YouTube mientras se mira la app (como ytm-rs):
        // así la primera canción no espera la página de music.youtube.com
        cx.background_spawn(async { innertube::precalentar() })
            .detach();

        // Y si la caché pasó sus topes, botar lo que hace más tiempo no se usa
        cx.background_spawn(async {
            cache::recortar(cache::PORTADAS, cache::TOPE_PORTADAS);
            cache::recortar(cache::CANCIONES, cache::TOPE_CANCIONES);
        })
        .detach();

        // Si vino un link, cargar su álbum o canción (si no, queda la Gymnopédie)
        if let Ok(texto) = std::env::var(VARIABLE_ENLACE)
            && !texto
                .trim()
                .is_empty()
        {
            match enlace::leer(&texto) {
                Some(enlace) => app.cargar_enlace(enlace, cx),
                None => app.aviso = Some(format!("No entendí el link de {VARIABLE_ENLACE}")),
            }
        }
        app
    }

    /// Pregunta a YouTube qué trae el link, en segundo plano, y lo deja en la cola
    fn cargar_enlace(&mut self, enlace: Enlace, cx: &mut Context<Self>) {
        self.aviso = Some("Cargando el link…".into());

        let tarea = cx.background_spawn(async move {
            Cola::desde_enlace(&enlace).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                match resultado {
                    Ok(cola) => {
                        log::info!(
                            "cola: {} canciones de {}",
                            cola.canciones
                                .len(),
                            cola.titulo
                                .as_deref()
                                .unwrap_or("un video")
                        );
                        app.cola = cola;
                        app.aviso = None;
                        app.pedir_portadas(cx);
                        // Dejar lista la primera, para que al darle play suene altiro
                        app.preparar_actual();
                    }
                    Err(error) => {
                        log::error!("no se pudo cargar el link: {error}");
                        app.aviso = Some(format!("No se pudo cargar el link: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Cambia de página y pide redibujar
    pub fn ir_a(&mut self, pagina: Pagina, cx: &mut Context<Self>) {
        self.pagina = pagina;
        cx.notify();
    }

    /// Botón de play: según en qué ande el reproductor, pausa, sigue o empieza
    pub fn play_pausa(&mut self, cx: &mut Context<Self>) {
        match self
            .audio
            .estado
            .fase()
        {
            Fase::Sonando => self
                .audio
                .pausar(),
            Fase::Pausado => self
                .audio
                .seguir(),
            // Mientras baja, no hacer nada (un segundo clic la bajaría de nuevo)
            Fase::Cargando => {}
            Fase::Detenido | Fase::Error => self.tocar_actual(),
        }
        cx.notify();
    }

    /// Manda a bajar, en segundo plano, las portadas de la cola que falten
    /// (o que fallaron hace más de 30 s)
    fn pedir_portadas(&mut self, cx: &mut Context<Self>) {
        let faltan: Vec<String> = self
            .cola
            .canciones
            .iter()
            .filter_map(|cancion| cancion.video_id())
            .filter(|video_id| {
                self.portadas
                    .empezar(video_id)
            })
            .map(str::to_owned)
            .collect();

        for video_id in faltan {
            let tarea = cx.background_spawn({
                let video_id = video_id.clone();
                async move { portadas::bajar(&video_id) }
            });
            cx.spawn(async move |vista, cx| {
                let resultado = tarea.await;
                let _ = vista.update(cx, |app, cx| {
                    app.portadas
                        .terminar(&video_id, resultado);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// La portada de una canción, si ya llegó
    pub fn portada_de(&self, cancion: &Cancion) -> Option<Arc<Image>> {
        cancion
            .video_id()
            .and_then(|video_id| {
                self.portadas
                    .de(video_id)
            })
    }

    /// Hace sonar la canción actual de la cola desde el principio,
    /// y deja preparada la siguiente para que el cambio sea instantáneo
    fn tocar_actual(&mut self) {
        if let Some(cancion) = self
            .cola
            .actual()
        {
            self.audio
                .reproducir(&cancion.origen);
        }
        if let Some(siguiente) = self
            .cola
            .siguiente()
        {
            self.audio
                .preparar(&siguiente.origen);
        }
    }

    /// Deja lista la canción actual sin que suene (al cargar la cola)
    fn preparar_actual(&mut self) {
        if let Some(cancion) = self
            .cola
            .actual()
        {
            self.audio
                .preparar(&cancion.origen);
        }
    }

    /// Botón siguiente (y lo que pasa cuando una canción termina sola)
    pub fn siguiente(&mut self, cx: &mut Context<Self>) {
        if self
            .cola
            .avanzar()
        {
            self.tocar_actual();
            cx.notify();
        }
    }

    /// Botón anterior: al inicio de la canción si ya va avanzada, si no a la de antes
    pub fn anterior(&mut self, cx: &mut Context<Self>) {
        let estado = &self
            .audio
            .estado;
        let hay_cancion = matches!(estado.fase(), Fase::Sonando | Fase::Pausado);
        let va_avanzada = estado.posicion() > REINICIAR_DESDE;

        if hay_cancion
            && (va_avanzada
                || !self
                    .cola
                    .hay_anterior())
        {
            self.audio
                .adelantar(Duration::ZERO);
        } else if self
            .cola
            .retroceder()
        {
            self.tocar_actual();
        }
        cx.notify();
    }

    /// Clic en una canción de la cola
    pub fn tocar_numero(&mut self, indice: usize, cx: &mut Context<Self>) {
        if self
            .cola
            .ir_a(indice)
        {
            self.tocar_actual();
            cx.notify();
        }
    }

    /// Clic o arrastre en una barra. `fraccion` va de 0.0 (izquierda) a 1.0 (derecha).
    pub fn mover_deslizador(&mut self, cual: Deslizador, fraccion: f32, cx: &mut Context<Self>) {
        match cual {
            Deslizador::Volumen => self
                .audio
                .volumen(fraccion),
            Deslizador::Progreso => {
                let estado = &self
                    .audio
                    .estado;
                let duracion = estado.duracion();
                // Solo con una canción sonando o en pausa (y con duración conocida)
                let hay_cancion = matches!(estado.fase(), Fase::Sonando | Fase::Pausado);
                if hay_cancion && !duracion.is_zero() {
                    self.audio
                        .adelantar(duracion.mul_f32(fraccion));
                }
            }
        }
        cx.notify();
    }

    /// Botones -5 / +5: salta esa cantidad de segundos (negativo = hacia atrás)
    pub fn saltar(&mut self, segundos: i64, cx: &mut Context<Self>) {
        let estado = &self
            .audio
            .estado;
        let duracion = estado.duracion();
        let hay_cancion = matches!(estado.fase(), Fase::Sonando | Fase::Pausado);
        if !hay_cancion || duracion.is_zero() {
            return;
        }

        let destino = destino_salto(estado.posicion(), duracion, segundos);
        self.audio
            .adelantar(destino);
        cx.notify();
    }

    /// Ruedita del mouse sobre el volumen: `pasos` positivo sube, negativo baja
    pub fn girar_volumen(&mut self, pasos: f32, cx: &mut Context<Self>) {
        let volumen = self
            .audio
            .estado
            .volumen()
            + pasos * PASO_VOLUMEN;
        self.audio
            .volumen(volumen);
        cx.notify();
    }

    /// Redibuja el reproductor mientras suena (para la barra de progreso)
    /// y cada vez que cambia de fase (play, pausa, fin, error).
    /// Cuando una canción termina sola, pasa a la siguiente.
    fn vigilar_audio(audio: &Audio, cx: &mut Context<Self>) {
        let estado = audio
            .estado
            .clone();

        cx.spawn(async move |vista, cx| {
            let mut fase_anterior = estado.fase();
            let mut terminadas_vistas = estado.terminadas();
            loop {
                cx.background_executor()
                    .timer(REFRESCO)
                    .await;

                let fase = estado.fase();
                let terminadas = estado.terminadas();
                let termino_una = terminadas != terminadas_vistas;

                if fase == Fase::Sonando || fase != fase_anterior || termino_una {
                    // Si la vista ya no existe (se cerró la ventana), terminar
                    let cambio_de_fase = fase != fase_anterior;
                    let seguir = vista.update(cx, |app, cx| {
                        if termino_una {
                            app.siguiente(cx);
                        }
                        // Reintenta las portadas que fallaron (cada una espera 30 s)
                        if cambio_de_fase {
                            app.pedir_portadas(cx);
                        }
                        cx.notify();
                    });
                    if seguir.is_err() {
                        break;
                    }
                }
                fase_anterior = fase;
                terminadas_vistas = terminadas;
            }
        })
        .detach();
    }
}

/// Adónde llega un salto de `segundos` (negativo = atrás) sin pasarse
/// del inicio ni del final de la canción
fn destino_salto(posicion: Duration, duracion: Duration, segundos: i64) -> Duration {
    let salto = Duration::from_secs(segundos.unsigned_abs());
    if segundos < 0 {
        posicion.saturating_sub(salto)
    } else {
        (posicion + salto).min(duracion)
    }
}

// ---- Dibujo ------------------------------------------------------------------

impl Render for Yourust {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = div()
            // Ventana completa, en columna: barra de título, cuerpo y reproductor
            .size_full()
            .flex()
            .flex_col()
            // Colores y fuente
            .bg(tema::fondo())
            .text_color(tema::texto())
            .font_family(tema::FUENTE)
            // Barra de título propia
            .child(barra_titulo::dibujar(window.is_maximized()))
            // Cuerpo: barra lateral + contenido
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .min_h_0()
                    .child(barra_lateral::dibujar(self, cx))
                    .child(contenido::dibujar(self, cx)),
            )
            // Reproductor
            .child(barra_reproductor::dibujar(self, cx));

        // Esquinas, sombra y bordes para cambiar el tamaño
        marco::envolver(window, app)
    }
}

// ---- Pruebas ------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    const DURACION: Duration = Duration::from_secs(200);

    #[test]
    fn salto_normal() {
        let posicion = Duration::from_secs(60);
        assert_eq!(
            destino_salto(posicion, DURACION, 5),
            Duration::from_secs(65)
        );
        assert_eq!(
            destino_salto(posicion, DURACION, -5),
            Duration::from_secs(55)
        );
    }

    #[test]
    fn hacia_atras_no_pasa_del_inicio() {
        let posicion = Duration::from_secs(2);
        assert_eq!(destino_salto(posicion, DURACION, -5), Duration::ZERO);
    }

    #[test]
    fn hacia_adelante_no_pasa_del_final() {
        let posicion = Duration::from_secs(198);
        assert_eq!(destino_salto(posicion, DURACION, 5), DURACION);
    }
}
