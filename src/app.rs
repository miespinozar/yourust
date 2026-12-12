// Vista principal: arma la ventana con sus tres partes
// (barra lateral, contenido y reproductor) y guarda en qué página estamos.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Bounds, Context, IntoElement, Pixels, Render, Window, div, prelude::*};

use crate::audio::{Audio, Fase};
use crate::cancion::Cancion;
use crate::iconos::Icono;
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

pub struct Yourust {
    pub pagina: Pagina,
    pub audio: Audio,
    /// La canción del reproductor (la última que se pidió)
    pub cancion: Option<Cancion>,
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

        Self {
            pagina: Pagina::Inicio,
            audio,
            cancion: None,
            limites_progreso: Rc::default(),
            limites_volumen: Rc::default(),
        }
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
            Fase::Detenido | Fase::Error => {
                // Sin canción elegida, suena la de prueba
                let cancion = self
                    .cancion
                    .get_or_insert_with(Cancion::prueba);
                self.audio
                    .reproducir(&cancion.origen);
            }
        }
        cx.notify();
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
    /// y cada vez que cambia de fase (play, pausa, fin, error)
    fn vigilar_audio(audio: &Audio, cx: &mut Context<Self>) {
        let estado = audio
            .estado
            .clone();

        cx.spawn(async move |vista, cx| {
            let mut fase_anterior = estado.fase();
            loop {
                cx.background_executor()
                    .timer(REFRESCO)
                    .await;

                let fase = estado.fase();
                if fase == Fase::Sonando || fase != fase_anterior {
                    // Si la vista ya no existe (se cerró la ventana), terminar
                    if vista
                        .update(cx, |_, cx| cx.notify())
                        .is_err()
                    {
                        break;
                    }
                }
                fase_anterior = fase;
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
                    .child(contenido::dibujar(self)),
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
