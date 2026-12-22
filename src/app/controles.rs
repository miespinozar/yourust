// Los controles del reproductor y lo que pasa mientras suena.
//
// - Play/pausa, siguiente, anterior, saltar, volumen, la barra de progreso.
// - Al cambiar de canción: hacerla sonar, contarle la escucha a YouTube (ver
//   escuchas.rs) y dejar preparada la siguiente.
// - La radio: después de una canción suelta vienen parecidas.
// - Vigilar el motor: redibujar mientras suena y seguir cuando una canción termina.
// - El sistema (teclas multimedia, el panel de KDE, ver mpris.rs): atender lo que
//   pide y contarle qué suena.

use std::time::Duration;

use gpui::Context;

use crate::audio::{Audio, Fase};
use crate::bandeja::Cambio;
use crate::cancion::Cancion;
use crate::escuchas::{self};
use crate::innertube::{self};
use crate::mpris::Pedido;
use crate::notificaciones;
use crate::portadas::{self};
use crate::vistas::barra_reproductor::Deslizador;

use super::{Yourust, en_segundo_plano, texto_del_error};

/// Cada cuánto se mira el motor de audio para redibujar el reproductor
const REFRESCO: Duration = Duration::from_millis(200);

/// Y mientras "Ahora suena" muestra una letra palabra por palabra, para que la palabra
/// que suena se vea llenándose sin saltos
const REFRESCO_KARAOKE: Duration = Duration::from_millis(50);

/// Cuánto sube o baja el volumen cada paso de la ruedita del mouse
const PASO_VOLUMEN: f32 = 0.05;

/// "Anterior" vuelve al inicio de la canción si ya pasó este tiempo;
/// si no, va a la canción de antes (como en casi todos los reproductores)
const REINICIAR_DESDE: Duration = Duration::from_secs(3);

impl Yourust {
    /// Si la cola es una canción suelta de YouTube, le pide su radio a YouTube Music y,
    /// cuando llega, la agrega después de ella (como "Iniciar radio" en YouTube Music).
    /// La canción no espera: ya está sonando. Si mientras tanto se tocó otra cosa, la
    /// radio que llega tarde se ignora; si falla, la canción sigue sola.
    pub(super) fn pedir_radio(&mut self, cx: &mut Context<Self>) {
        let Some(video_id) = self
            .cola
            .cancion_suelta()
            .map(str::to_owned)
        else {
            return;
        };

        en_segundo_plano(
            cx,
            {
                let video_id = video_id.clone();
                async move { innertube::radio(&video_id).map_err(texto_del_error) }
            },
            move |app, resultado, cx| {
                let sigue_siendo_esa = app
                    .cola
                    .cancion_suelta()
                    == Some(video_id.as_str());
                if !sigue_siendo_esa {
                    return;
                }
                match resultado {
                    Ok(canciones) => {
                        log::info!("radio de {video_id}: {} canciones", canciones.len());
                        // Con el aleatorio, la radio también queda en el orden de antes
                        if let Some(original) = &mut app.orden_original {
                            original.extend(
                                canciones
                                    .iter()
                                    .cloned(),
                            );
                        }
                        app.cola
                            .sumar_radio(canciones);
                        // La siguiente queda preparada para que el cambio sea instantáneo
                        app.preparar_siguiente();
                        app.pedir_portadas(cx);
                        cx.notify();
                    }
                    Err(error) => log::warn!("no se pudo traer la radio de {video_id}: {error}"),
                }
            },
        )
        .detach();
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

    /// Hace sonar la canción actual de la cola desde el principio,
    /// y deja preparada la siguiente para que el cambio sea instantáneo
    pub(super) fn tocar_actual(&mut self) {
        if let Some(cancion) = self
            .cola
            .actual()
        {
            self.audio
                .reproducir(&cancion.origen);
        }
        // Un episodio que quedó a medias sigue desde ahí
        self.retomar_donde_quedo();
        self.contar_escucha();
        self.mandar_siguiente();
    }

    /// Empieza a contarle a YouTube la canción actual (si hay sesión). La anterior, si
    /// se estaba contando, manda su último aviso.
    pub(super) fn contar_escucha(&mut self) {
        self.escucha = self
            .cola
            .actual()
            .and_then(Cancion::video_id)
            .and_then(|video_id| {
                escuchas::empezar(
                    video_id,
                    self.audio
                        .estado
                        .clone(),
                )
            });
    }

    /// El motor pasó sola a la siguiente, sin pausa (ya estaba encolada y sonando):
    /// la cola avanza sin pedirla de nuevo, y se prepara la que viene después
    pub(super) fn avanzo_sin_pausa(&mut self, cx: &mut Context<Self>) {
        if !self
            .cola
            .avanzar(self.repetir)
        {
            return;
        }
        self.retomar_donde_quedo();
        self.contar_escucha();
        self.preparar_siguiente();
        self.pedir_portadas(cx);
        cx.notify();
    }

    /// Deja lista la canción actual sin que suene (al cargar la cola)
    pub(super) fn preparar_actual(&mut self) {
        if let Some(cancion) = self
            .cola
            .actual()
        {
            self.audio
                .preparar(&cancion.origen);
        }
    }

    /// Botón siguiente (lo que pasa cuando una termina sola es `termino_sola`)
    pub fn siguiente(&mut self, cx: &mut Context<Self>) {
        if self
            .cola
            .avanzar(
                self.repetir
                    .al_saltar(),
            )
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
        let hay_cancion = estado.hay_cancion();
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
                if estado.se_puede_adelantar() {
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
        if !estado.se_puede_adelantar() {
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
    pub(super) fn vigilar_audio(audio: &Audio, cx: &mut Context<Self>) {
        let estado = audio
            .estado
            .clone();

        cx.spawn(async move |vista, cx| {
            let mut fase_anterior = estado.fase();
            let mut terminadas_vistas = estado.terminadas();
            let mut encadenadas_vistas = estado.encadenadas();
            let mut espera = REFRESCO;
            loop {
                cx.background_executor()
                    .timer(espera)
                    .await;

                let fase = estado.fase();
                let terminadas = estado.terminadas();
                let termino_una = terminadas != terminadas_vistas;
                let encadenadas = estado.encadenadas();
                let encadeno_una = encadenadas != encadenadas_vistas;

                let cambio_de_fase = fase != fase_anterior;
                let redibujar =
                    fase == Fase::Sonando || cambio_de_fase || termino_una || encadeno_una;

                // Corre siempre (por las teclas multimedia y la bandeja, también sin
                // ventana); redibuja solo si hace falta. Si la app ya no existe, terminar.
                let seguir = vista.update(cx, |app, cx| {
                    if termino_una {
                        app.termino_sola(cx);
                    }
                    // Pasó sola a la siguiente sin pausa: la cola solo avanza
                    if encadeno_una {
                        app.avanzo_sin_pausa(cx);
                    }
                    // La cola (y el sistema) se quedan con lo que dura de verdad
                    if app.anotar_duracion() {
                        cx.notify();
                    }
                    // Aleatorio con repetir todas: cada vuelta, otro orden
                    if app.revolver_al_dar_la_vuelta(cx) {
                        cx.notify();
                    }
                    // Con repetir apagado, que la cola no se acabe
                    app.seguir_con_autoplay(cx);
                    // Reintenta las portadas que fallaron (cada una espera 30 s)
                    if cambio_de_fase {
                        app.pedir_portadas(cx);
                    }
                    // La letra sigue a la canción (si "Ahora suena" está abierta)
                    app.seguir_letra(cx);
                    let hubo_pedidos = app.atender_al_sistema(cx);
                    app.contarle_al_sistema();
                    // Repitiendo de A a B: vuelve al inicio si llegó al fin
                    let hasta_el_fin = app.seguir_tramo();
                    // Anota dónde va un episodio largo (para retomarlo)
                    app.anotar_donde_va();
                    if redibujar || hubo_pedidos {
                        cx.notify();
                    }
                    (app.karaoke_a_la_vista(), hasta_el_fin)
                });
                let Ok((karaoke, hasta_el_fin)) = seguir else {
                    break;
                };
                espera = if karaoke && fase == Fase::Sonando {
                    REFRESCO_KARAOKE
                } else {
                    REFRESCO
                };
                // Con un tramo repitiéndose, mirar de nuevo justo cuando llega a su fin
                if let Some(falta) = hasta_el_fin {
                    espera = espera.min(falta.max(REFRESCO_KARAOKE / 5));
                }
                fase_anterior = fase;
                terminadas_vistas = terminadas;
                encadenadas_vistas = encadenadas;
            }
        })
        .detach();
    }

    /// Atiende lo que pidió el sistema (teclas multimedia, el panel de KDE).
    /// `true` si hubo algo.
    pub(super) fn atender_al_sistema(&mut self, cx: &mut Context<Self>) -> bool {
        let pedidos: Vec<Pedido> = self
            .pedidos_del_sistema
            .as_ref()
            .map(|recibidos| {
                recibidos
                    .try_iter()
                    .collect()
            })
            .unwrap_or_default();

        let hubo = !pedidos.is_empty();
        for pedido in pedidos {
            match pedido {
                Pedido::Siguiente => self.siguiente(cx),
                Pedido::Anterior => self.anterior(cx),
                Pedido::Tocar => self.tocar_actual(),
                Pedido::Mostrar => self.mostrar_ventana(cx),
                Pedido::MostrarOEsconder => self.mostrar_o_esconder(cx),
                Pedido::Salir => cx.quit(),
                Pedido::PlayPausa => self.play_pausa(cx),
                Pedido::SubirVolumen => self.girar_volumen(1.0, cx),
                Pedido::BajarVolumen => self.girar_volumen(-1.0, cx),
                Pedido::Aleatorio(prender) => {
                    if prender != self.aleatorio {
                        self.alternar_aleatorio(cx);
                    }
                }
                Pedido::Repetir(repetir) => self.poner_repetir(repetir, cx),
            }
        }
        hubo
    }

    /// Cuando el motor ya sabe lo que dura la que suena, la cola se queda con eso:
    /// las tarjetas del inicio, por ejemplo, traen canciones sin duración.
    /// `true` si cambió algo.
    pub(super) fn anotar_duracion(&mut self) -> bool {
        let indice = self
            .cola
            .actual;
        let Some(cancion) = self
            .cola
            .canciones
            .get_mut(indice)
        else {
            return false;
        };
        let Some(duracion) = self
            .audio
            .estado
            .duracion_de(&cancion.origen)
        else {
            return false;
        };
        if cancion.duracion == Some(duracion) {
            return false;
        }
        cancion.duracion = Some(duracion);

        // Y el orden de antes del aleatorio, para que no se pierda al apagarlo
        let origen = cancion
            .origen
            .clone();
        if let Some(original) = &mut self.orden_original {
            for otra in original
                .iter_mut()
                .filter(|otra| otra.origen == origen)
            {
                otra.duracion = Some(duracion);
            }
        }
        true
    }

    /// Le cuenta al sistema qué suena (solo manda lo que cambió)
    pub(super) fn contarle_al_sistema(&mut self) {
        let cancion = self
            .cola
            .actual();
        let portada = cancion.and_then(portadas::para_el_sistema);
        if let Some(mpris) = self
            .mpris
            .as_mut()
        {
            mpris.actualizar(
                cancion,
                portada.clone(),
                &self.audio,
                self.aleatorio,
                self.repetir,
            );
        }

        // La bandeja y, si la ventana no está al frente, una notificación
        let fase = self
            .audio
            .estado
            .fase();
        let sonando = fase == Fase::Sonando;
        let clave = cancion.map(|cancion| format!("{}\u{0}{}", cancion.titulo, cancion.artista));
        let (cancion_contada, sonando_contado) = self
            .contado_a_la_bandeja
            .clone();
        if clave.is_some() && clave != cancion_contada && sonando {
            if let Some(cancion) = cancion {
                self.bandeja
                    .contar(Cambio::Cancion {
                        titulo: cancion
                            .titulo
                            .clone(),
                        artista: cancion
                            .artista
                            .clone(),
                    });
                if !self.ventana_al_frente {
                    // Solo un archivo local sirve de ícono: una URL de internet, no
                    let archivo = portada.and_then(|portada| {
                        portada
                            .strip_prefix("file://")
                            .map(str::to_owned)
                    });
                    notificaciones::sonando(
                        cancion
                            .titulo
                            .clone(),
                        cancion
                            .artista
                            .clone(),
                        archivo,
                    );
                }
            }
            self.contado_a_la_bandeja
                .0 = clave;
        }
        if sonando_contado != Some(sonando) {
            self.bandeja
                .contar(Cambio::Sonando(sonando));
            self.contado_a_la_bandeja
                .1 = Some(sonando);
        }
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
