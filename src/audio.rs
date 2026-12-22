// Motor de audio: un hilo propio dueño de la tarjeta de sonido y de un Player de rodio.
//
// La interfaz nunca toca rodio directamente:
// - le manda órdenes al motor por un canal (`Audio::reproducir`, `pausar`, …)
// - lee cómo va (fase, posición, duración) en `Estado`, con números atómicos,
//   así dibujar la barra de progreso nunca espera al audio.
//
// Abrir cada canción (preguntar su tamaño, esperar el primer bloque y preparar
// el decodificador) corre en otro hilo, para que el motor siga respondiendo
// mientras tanto. Los bloques llegan por streaming (ver stream.rs).

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rodio::cpal::StreamError;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

use crate::cache::{self, DatosCancion};
use crate::cancion::Origen;
use crate::ecualizador::{AjusteEq, Ecualizador};
use crate::limitador::{Limitado, SUBIDA_MAXIMA_DB};
use crate::opus::Opus;
use crate::stream::{self, Compartido, Fuente, Lector};
use crate::velocidad::{Tempo, Velocidad};
use crate::{innertube, premium, red, sesion};

/// Cada cuánto el motor revisa la posición si no le llegan órdenes
const PULSO: Duration = Duration::from_millis(100);

/// Una canción preparada hace más de esto se bota: su URL de googlevideo
/// caduca en unas horas y podría no servir al darle play
const PREPARADA_DURA: Duration = Duration::from_secs(3600);

/// Dónde parte la barra de volumen. Con la curva cúbica son unos −13 dB.
const VOLUMEN_INICIAL: f32 = 0.6;

/// El temporizador para dormir baja el volumen durante su último minuto (ver `Dormir`)
const BAJADA_PARA_DORMIR: Duration = Duration::from_secs(60);

/// Más bajo que esto (unos −60 dBFS) es silencio, para saltar el final callado
const NIVEL_SILENCIO: f32 = 0.001;

/// Cuánto silencio seguido en la segunda mitad de una canción cuenta como su final
const SILENCIO_FINAL: Duration = Duration::from_secs(3);

/// Un fundido más corto que esto haría clic (un crossfade al que le queda poco)
const FUNDIDO_MINIMO_MS: u32 = 40;

// ---- Volumen ------------------------------------------------------------------
//
// Dos cosas:
// - Curva cúbica (la de PulseAudio): el oído escucha el volumen en forma logarítmica,
//   así que con una barra lineal casi todo el cambio queda en la puntita de abajo y el
//   resto suena casi igual de fuerte. Elevando al cubo, la mitad de la barra son −18 dB.
// - Normalización: YouTube dice qué tan fuerte suena cada canción comparada con su
//   objetivo (−14 LUFS). Las que vienen más fuertes se bajan y las más bajitas se suben
//   (hasta 6 dB), para que todas suenen parejo. Al subir, los picos se saturarían: por
//   eso la normalización va junto al limitador (ver limitador.rs), y la barra después.

/// Lo que de verdad multiplica al audio para una posición de la barra (0.0 a 1.0)
fn curva(barra: f32) -> f32 {
    barra
        .clamp(0.0, 1.0)
        .powi(3)
}

/// Por cuánto multiplicar una canción según su sonoridad (dB sobre el objetivo de
/// YouTube): las fuertes se bajan y las bajitas se suben, hasta `SUBIDA_MAXIMA_DB`.
/// Sin el dato se deja como está.
fn normalizacion(sonoridad_db: Option<f32>) -> f32 {
    match sonoridad_db {
        Some(db) => {
            let cambio_db = (-db).min(SUBIDA_MAXIMA_DB);
            10f32.powf(cambio_db / 20.0)
        }
        None => 1.0,
    }
}

// ---- Estado compartido con la interfaz ----------------------------------------

/// En qué anda el reproductor
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Fase {
    /// Nada sonando
    Detenido = 0,
    /// Bajando la canción
    Cargando = 1,
    Sonando = 2,
    Pausado = 3,
    /// Algo falló (ver `Estado::error`)
    Error = 4,
}

impl Fase {
    fn desde_u8(valor: u8) -> Self {
        match valor {
            1 => Fase::Cargando,
            2 => Fase::Sonando,
            3 => Fase::Pausado,
            4 => Fase::Error,
            _ => Fase::Detenido,
        }
    }
}

/// Lo que la interfaz puede leer en cualquier momento.
/// Lo escribe el motor; el volumen y la posición también los anota `Audio`
/// apenas se piden, para que la barra se mueva sin esperar al motor.
pub struct Estado {
    fase: AtomicU8,
    posicion_ms: AtomicU64,
    /// 0 si todavía no se sabe
    duracion_ms: AtomicU64,
    /// De qué canción es esa duración (ver `Estado::duracion_de`)
    duracion_de: Mutex<Option<Origen>>,
    /// El volumen es un f32 guardado como bits, porque no existe AtomicF32
    volumen: AtomicU32,
    /// Por qué falló lo último, para mostrarlo
    error: Mutex<Option<String>>,
    /// Cuántas canciones han terminado solas (llegaron al final).
    /// La app lo mira para pasar a la siguiente de la cola.
    terminadas: AtomicU64,
    /// Cuántas veces se pasó sola a la siguiente sin pausa (gapless): la siguiente ya
    /// estaba encolada y empezó a sonar. La app solo avanza la cola, sin pedirla de nuevo.
    encadenadas: AtomicU64,
    /// Qué tan fuerte suena ahora (el pico de los últimos ~100 ms, de 0.0 a 1.0), f32
    /// como bits. Lo anota el `Medidor` desde el hilo de la tarjeta de sonido.
    nivel: Arc<AtomicU32>,
    /// Si se salta el silencio del final de las canciones
    saltar_silencios: AtomicBool,
    /// Cuántos segundos le quedan al temporizador para dormir (`u64::MAX`: apagado)
    dormir_en_s: AtomicU64,
    /// La velocidad y el tono (los lee cada `Tempo` desde el hilo de la tarjeta)
    pub velocidad: Arc<Velocidad>,
    /// El ecualizador (lo lee cada `Ecualizador`, uno por canción)
    pub ecualizador: Arc<AjusteEq>,
    /// Cuántos segundos dura el crossfade (0: apagado, pasa sin pausa)
    crossfade_s: AtomicU32,
}

impl Estado {
    fn nuevo(volumen: f32) -> Self {
        Self {
            fase: AtomicU8::new(Fase::Detenido as u8),
            posicion_ms: AtomicU64::new(0),
            duracion_ms: AtomicU64::new(0),
            duracion_de: Mutex::new(None),
            volumen: AtomicU32::new(volumen.to_bits()),
            error: Mutex::new(None),
            terminadas: AtomicU64::new(0),
            encadenadas: AtomicU64::new(0),
            nivel: Arc::new(AtomicU32::new(0)),
            saltar_silencios: AtomicBool::new(false),
            dormir_en_s: AtomicU64::new(u64::MAX),
            velocidad: Arc::new(Velocidad::default()),
            ecualizador: Arc::new(AjusteEq::default()),
            crossfade_s: AtomicU32::new(0),
        }
    }

    /// Cuánto dura el crossfade (cero: apagado)
    pub fn crossfade(&self) -> Duration {
        Duration::from_secs(
            self.crossfade_s
                .load(Ordering::Relaxed) as u64,
        )
    }

    /// Cuánto le queda al temporizador para dormir, si está puesto
    pub fn dormir_en(&self) -> Option<Duration> {
        match self
            .dormir_en_s
            .load(Ordering::Relaxed)
        {
            u64::MAX => None,
            segundos => Some(Duration::from_secs(segundos)),
        }
    }

    pub fn saltar_silencios(&self) -> bool {
        self.saltar_silencios
            .load(Ordering::Relaxed)
    }

    fn nivel(&self) -> f32 {
        f32::from_bits(
            self.nivel
                .load(Ordering::Relaxed),
        )
    }

    pub fn fase(&self) -> Fase {
        Fase::desde_u8(
            self.fase
                .load(Ordering::Relaxed),
        )
    }

    /// Si hay una canción puesta (sonando o en pausa)
    pub fn hay_cancion(&self) -> bool {
        matches!(self.fase(), Fase::Sonando | Fase::Pausado)
    }

    /// Si se puede saltar a otro punto: hay una canción puesta y ya se sabe cuánto dura
    pub fn se_puede_adelantar(&self) -> bool {
        self.hay_cancion()
            && !self
                .duracion()
                .is_zero()
    }

    pub fn posicion(&self) -> Duration {
        Duration::from_millis(
            self.posicion_ms
                .load(Ordering::Relaxed),
        )
    }

    pub fn duracion(&self) -> Duration {
        Duration::from_millis(
            self.duracion_ms
                .load(Ordering::Relaxed),
        )
    }

    /// Lo que dura la canción de `origen`, si es la que tiene el motor y ya se sabe.
    /// Justo después de pedir otra, `duracion` todavía puede ser la de la anterior:
    /// esta no se confunde.
    pub fn duracion_de(&self, origen: &Origen) -> Option<Duration> {
        let es_esa = self
            .duracion_de
            .lock()
            .is_ok_and(|de| de.as_ref() == Some(origen));
        Some(self.duracion()).filter(|duracion| es_esa && !duracion.is_zero())
    }

    pub fn volumen(&self) -> f32 {
        f32::from_bits(
            self.volumen
                .load(Ordering::Relaxed),
        )
    }

    pub fn error(&self) -> Option<String> {
        self.error
            .lock()
            .ok()
            .and_then(|error| error.clone())
    }

    pub fn encadenadas(&self) -> u64 {
        self.encadenadas
            .load(Ordering::Relaxed)
    }

    pub fn terminadas(&self) -> u64 {
        self.terminadas
            .load(Ordering::Relaxed)
    }

    fn poner_fase(&self, fase: Fase) {
        self.fase
            .store(fase as u8, Ordering::Relaxed);
    }

    /// Anota lo que dura la canción que tiene el motor y de cuál es
    /// (`None` y cero: todavía no hay ninguna)
    fn anotar_duracion(&self, origen: Option<Origen>, duracion: Duration) {
        if let Ok(mut de) = self
            .duracion_de
            .lock()
        {
            *de = origen;
        }
        self.duracion_ms
            .store(duracion.as_millis() as u64, Ordering::Relaxed);
    }
}

// ---- Órdenes ------------------------------------------------------------------

enum Orden {
    /// Abrir y tocar esta canción (corta lo que estaba sonando)
    Reproducir(Origen),
    /// Dejar lista esta canción, sin que suene, para que al darle play parta altiro
    /// (la primera de la cola, o la siguiente mientras suena una)
    Preparar(Origen),
    Pausar,
    Seguir,
    /// De 0.0 a 1.0
    Volumen(f32),
    /// Saltar a este punto de la canción
    Adelantar(Duration),
    /// Ya no hay siguiente (o cambió y todavía no se sabe cuál): se anula la encolada
    /// y se bota la preparada
    OlvidarSiguiente,
    /// Pausar dentro de tanto tiempo, bajando el volumen el último minuto (`None`: apagar)
    Dormir(Option<Duration>),
    /// Cambió la velocidad o el tono (ya están en `Estado::velocidad`): rodio tiene que
    /// remuestrear por lo nuevo
    Velocidad,

    // Estas las mandan los hilos que abren canciones, no la interfaz.
    // `generacion` dice de qué "Reproducir" vienen: si mientras tanto se pidió
    // otra canción, la vieja llega tarde y se ignora (y al botarla, su descarga para).
    /// La canción se abrió: ya puede sonar
    Lista {
        generacion: u64,
        /// En una caja, porque la canción abierta es grande y la orden viaja por el canal
        abierta: Box<Abierta>,
    },
    NoSeAbrio {
        generacion: u64,
        error: String,
    },
    /// Llegó el decodificador que sí puede adelantar, ya puesto en `posicion`
    /// (ver `Motor::abrir_buscable`)
    Buscable {
        generacion: u64,
        decodificador: Box<Decoder<Lector>>,
        posicion: Duration,
    },
    NoBuscable {
        generacion: u64,
        error: String,
    },
    /// Una canción preparada quedó lista. `boleto` dice de qué "Preparar" viene:
    /// si mientras tanto se pidió preparar otra, esta llega tarde y se bota.
    Preparada {
        boleto: u64,
        abierta: Box<Abierta>,
    },
    NoSePreparo {
        boleto: u64,
        error: String,
    },
}

// ---- Lo que usa la interfaz ---------------------------------------------------

/// Control del motor. Se puede clonar: todos los clones hablan con el mismo motor.
#[derive(Clone)]
pub struct Audio {
    ordenes: Sender<Orden>,
    pub estado: Arc<Estado>,
}

impl Audio {
    /// Arranca el hilo del motor. La tarjeta de sonido se abre recién
    /// con la primera canción.
    pub fn iniciar() -> Self {
        let (ordenes, recibidas) = channel();
        let estado = Arc::new(Estado::nuevo(VOLUMEN_INICIAL));

        let motor = Motor {
            recibidas,
            buzon: ordenes.clone(),
            estado: estado.clone(),
            salida: None,
            player: None,
            compartido: None,
            generacion: 0,
            adelanto: None,
            buscable: false,
            abriendo_buscable: false,
            esperando_buscable: None,
            desfase: Duration::ZERO,
            normalizacion: 1.0,
            preparada: None,
            preparando: None,
            boleto: 0,
            tocar_al_preparar: false,
            por_guardar: None,
            encolada: None,
            salto_pedido: false,
            dormir: None,
            silencio_desde: None,
            reloj: Arc::new(AtomicU64::new(0)),
            apagar: Arc::new(AtomicU32::new(0)),
            saliendo: Vec::new(),
        };

        thread::Builder::new()
            .name("audio".into())
            .spawn(move || motor.correr())
            .expect("no se pudo crear el hilo de audio");

        Self { ordenes, estado }
    }

    /// Deja lista una canción sin que suene (ver `Orden::Preparar`)
    pub fn preparar(&self, origen: &Origen) {
        self.mandar(Orden::Preparar(origen.clone()));
    }

    pub fn reproducir(&self, origen: &Origen) {
        self.mandar(Orden::Reproducir(origen.clone()));
    }

    pub fn pausar(&self) {
        self.mandar(Orden::Pausar);
    }

    pub fn seguir(&self) {
        self.mandar(Orden::Seguir);
    }

    /// De 0.0 a 1.0
    pub fn volumen(&self, volumen: f32) {
        let volumen = volumen.clamp(0.0, 1.0);
        self.mandar(Orden::Volumen(volumen));
        self.estado
            .volumen
            .store(volumen.to_bits(), Ordering::Relaxed);
    }

    /// Ya no hay canción después de la actual (ver `Orden::OlvidarSiguiente`)
    pub fn olvidar_siguiente(&self) {
        self.mandar(Orden::OlvidarSiguiente);
    }

    /// Pausar dentro de `en`, bajando el volumen el último minuto. `None` lo apaga.
    pub fn dormir(&self, en: Option<Duration>) {
        self.mandar(Orden::Dormir(en));
        let segundos = en.map_or(u64::MAX, |en| en.as_secs());
        self.estado
            .dormir_en_s
            .store(segundos, Ordering::Relaxed);
    }

    /// La velocidad (0.5 a 2), si se mantiene el tono y cuántos semitonos se transpone
    pub fn velocidad(&self, velocidad: f32, mantener_tono: bool, semitonos: i32) {
        let ajuste = &self
            .estado
            .velocidad;
        ajuste.poner_velocidad(velocidad);
        ajuste.poner_mantener_tono(mantener_tono);
        ajuste.poner_semitonos(semitonos);
        self.mandar(Orden::Velocidad);
    }

    /// Cuántos segundos dura el crossfade (0 lo apaga: las canciones se pegan sin pausa)
    pub fn crossfade(&self, segundos: u32) {
        self.estado
            .crossfade_s
            .store(segundos, Ordering::Relaxed);
    }

    /// Si se salta el silencio del final de las canciones (lo mira el motor solo)
    pub fn saltar_silencios(&self, saltar: bool) {
        self.estado
            .saltar_silencios
            .store(saltar, Ordering::Relaxed);
    }

    /// Saltar a este punto. Se anota altiro para que la barra no espere al motor.
    pub fn adelantar(&self, posicion: Duration) {
        self.mandar(Orden::Adelantar(posicion));
        self.estado
            .posicion_ms
            .store(posicion.as_millis() as u64, Ordering::Relaxed);
    }

    fn mandar(&self, orden: Orden) {
        // Solo falla si el hilo del motor murió; eso ya quedó en el registro
        let _ = self
            .ordenes
            .send(orden);
    }
}

// ---- El motor (vive en su propio hilo) ----------------------------------------
//
// Adelantar: el MP4 de YouTube trae su índice repartido por todo el
// archivo, así que un decodificador que pueda adelantar tiene que recorrerlo entero
// antes de sonar. Para que suene altiro, un MP4 parte con uno que no adelanta
// (los OGG, en cambio, adelantan barato y parten pudiendo).
// La primera vez que se adelanta, otro hilo abre un segundo decodificador sobre la
// misma descarga (un lector más) y, cuando está listo, reemplaza al primero.

struct Motor {
    recibidas: Receiver<Orden>,
    /// Para que los hilos que abren canciones le avisen al motor
    buzon: Sender<Orden>,
    estado: Arc<Estado>,
    /// La tarjeta de sonido. Se abre al primer uso y queda abierta.
    salida: Option<MixerDeviceSink>,
    /// La canción actual
    player: Option<Player>,
    /// Su descarga, para enterarse si falla a mitad de canción
    /// y para abrirle un segundo decodificador
    compartido: Option<Arc<Compartido>>,
    /// Sube con cada "Reproducir" (ver `Orden::Lista`)
    generacion: u64,
    /// El último "Adelantar" que llegó y todavía no se aplica.
    /// Al arrastrar la barra llegan decenas por segundo: solo vale el último.
    adelanto: Option<Duration>,
    /// El decodificador que suena ya puede adelantar
    buscable: bool,
    /// Un hilo está abriendo el decodificador que puede adelantar
    abriendo_buscable: bool,
    /// Adónde se quiere llegar mientras ese decodificador no llega
    esperando_buscable: Option<Duration>,
    /// Cuánto se adelantó el decodificador antes de empezar a sonar:
    /// el Player cuenta desde 0, así que la posición real es esto más lo suyo
    desfase: Duration,
    /// Cuánto se baja la canción actual por la normalización (ver `normalizacion`)
    normalizacion: f32,
    /// La canción preparada que está lista: de dónde es, ella y cuándo se preparó
    preparada: Option<(Origen, Abierta, Instant)>,
    /// La que se está preparando ahora, con su boleto
    preparando: Option<(Origen, u64)>,
    /// Sube con cada "Preparar" (ver `Orden::Preparada`)
    boleto: u64,
    /// Le dieron play a la que se está preparando: tocarla apenas llegue
    tocar_al_preparar: bool,
    /// La canción que suena, para guardarla en la caché apenas termine de bajar
    por_guardar: Option<(String, Arc<Compartido>, DatosCancion)>,
    /// La siguiente, ya encolada en el mismo Player detrás de la que suena (gapless)
    encolada: Option<Encolada>,
    /// Se saltó a la encolada porque la app lo pidió ("siguiente"): la app ya avanzó
    /// su cola, así que al empezar no hay que avisarle que avance
    salto_pedido: bool,
    /// El temporizador para dormir, si está puesto
    dormir: Option<Dormir>,
    /// Dónde va la canción que suena, en ms desde donde partió su decodificador (lo
    /// anota su `Tempo`). Reemplaza a `Player::get_pos`, que con otra velocidad no da
    /// el tiempo de la canción.
    reloj: Arc<AtomicU64>,
    /// Desde qué punto de la canción está todo callado (para saltar el final)
    silencio_desde: Option<Duration>,
    /// Prenderlo con unos ms hace que la canción que suena se apague en ese tiempo y
    /// termine (ver `Fundido`): así se va en un crossfade
    apagar: Arc<AtomicU32>,
    /// Las canciones que se están yendo en un crossfade (cada una en su Player), hasta
    /// que terminan de apagarse
    saliendo: Vec<Player>,
}

/// El temporizador para dormir: cuándo pausa y en cuánto baja el volumen antes
#[derive(Clone, Copy, Debug)]
struct Dormir {
    a_las: Instant,
    /// `BAJADA_PARA_DORMIR`, o lo que quedaba si era menos (un temporizador corto
    /// parte fuerte igual)
    bajada: Duration,
}

impl Dormir {
    fn new(en: Duration, ahora: Instant) -> Self {
        Self {
            a_las: ahora + en,
            bajada: BAJADA_PARA_DORMIR.min(en),
        }
    }

    /// Cuánto del volumen queda en `ahora`: todo hasta la bajada, y de ahí hasta nada
    /// cuando pausa. Cúbico, como la barra, para que se oiga una bajada pareja.
    fn ganancia(&self, ahora: Instant) -> f32 {
        let quedan = self
            .a_las
            .saturating_duration_since(ahora);
        if quedan >= self.bajada
            || self
                .bajada
                .is_zero()
        {
            return 1.0;
        }
        (quedan.as_secs_f32()
            / self
                .bajada
                .as_secs_f32())
        .powi(3)
    }
}

/// Lo que hay que saber de la canción encolada para cuando empiece a sonar
struct Encolada {
    origen: Origen,
    /// Se prende con la primera muestra que entrega (ver `Avisador`)
    empezo: Arc<AtomicBool>,
    /// Prenderla antes de que empiece la deja sin sonar: cambió lo que viene después
    anulada: Arc<AtomicBool>,
    /// Su reloj (ver `Motor::reloj`): pasa a ser el de la actual cuando empieza
    reloj: Arc<AtomicU64>,
    /// Y su forma de apagarla (ver `Motor::apagar`)
    apagar: Arc<AtomicU32>,
    compartido: Arc<Compartido>,
    duracion: Duration,
    buscable: bool,
    normalizacion: f32,
    por_guardar: Option<(String, Arc<Compartido>, DatosCancion)>,
}

impl Motor {
    fn correr(mut self) {
        loop {
            match self
                .recibidas
                .recv_timeout(PULSO)
            {
                Ok(orden) => {
                    self.atender(orden);
                    // Atender también todo lo que ya esté esperando,
                    // así varios "Adelantar" seguidos se juntan en uno
                    while let Ok(orden) = self
                        .recibidas
                        .try_recv()
                    {
                        self.atender(orden);
                    }
                    self.aplicar_adelanto();
                }
                Err(RecvTimeoutError::Timeout) => {}
                // La interfaz se cerró: terminar
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.revisar_avance();
        }
    }

    fn atender(&mut self, orden: Orden) {
        match orden {
            Orden::Reproducir(origen) => self.empezar(origen),
            Orden::Pausar => {
                for saliendo in &self.saliendo {
                    saliendo.pause();
                }
                if let Some(player) = &self.player {
                    player.pause();
                    self.estado
                        .poner_fase(Fase::Pausado);
                }
            }
            Orden::Seguir => {
                for saliendo in &self.saliendo {
                    saliendo.play();
                }
                if let Some(player) = &self.player {
                    player.play();
                    self.estado
                        .poner_fase(Fase::Sonando);
                }
            }
            Orden::Volumen(volumen) => {
                self.estado
                    .volumen
                    .store(volumen.to_bits(), Ordering::Relaxed);
                let ganancia = self.ganancia();
                for player in self
                    .player
                    .iter()
                    .chain(&self.saliendo)
                {
                    player.set_volume(ganancia);
                }
            }
            Orden::Adelantar(posicion) => self.adelanto = Some(posicion),
            Orden::OlvidarSiguiente => {
                self.anular_encolada();
                self.preparada = None;
                self.preparando = None;
            }
            Orden::Velocidad => {
                let (_, remuestrear) = self
                    .estado
                    .velocidad
                    .etapas();
                if let Some(player) = &self.player {
                    player.set_speed(remuestrear);
                }
            }
            Orden::Dormir(en) => {
                self.dormir = en.map(|en| Dormir::new(en, Instant::now()));
                // Apagado a media bajada: el volumen vuelve altiro
                if let Some(player) = &self.player {
                    player.set_volume(self.ganancia());
                }
            }
            Orden::Lista {
                generacion,
                abierta,
            } => {
                if generacion == self.generacion {
                    self.tocar(*abierta);
                }
            }
            Orden::NoSeAbrio { generacion, error } => {
                if generacion == self.generacion {
                    self.fallar(error);
                }
            }
            Orden::Buscable {
                generacion,
                decodificador,
                posicion,
            } => {
                if generacion == self.generacion {
                    self.cambiar_a_buscable(*decodificador, posicion);
                }
            }
            Orden::NoBuscable { generacion, error } => {
                if generacion == self.generacion {
                    log::warn!("no se pudo preparar el adelanto: {error}");
                    self.abriendo_buscable = false;
                    self.esperando_buscable = None;
                }
            }
            Orden::Preparar(origen) => self.preparar(origen),
            Orden::Preparada { boleto, abierta } => self.llego_preparada(boleto, *abierta),
            Orden::NoSePreparo { boleto, error } => {
                if self
                    .preparando
                    .as_ref()
                    .is_some_and(|(_, esperado)| *esperado == boleto)
                {
                    self.preparando = None;
                    if std::mem::take(&mut self.tocar_al_preparar) {
                        // Le habían dado play: que se vea el error
                        self.fallar(error);
                    } else {
                        log::warn!("no se pudo preparar la canción: {error}");
                    }
                }
            }
        }
    }

    /// Manda a preparar una canción en otro hilo (si no está ya lista o en camino)
    fn preparar(&mut self, origen: Origen) {
        // La siguiente cambió (repetir, aleatorio…): la encolada ya no es la que va
        let ya_encolada = self
            .encolada
            .as_ref()
            .is_some_and(|encolada| encolada.origen == origen);
        if ya_encolada {
            return;
        }
        self.anular_encolada();
        let ya_lista = self
            .preparada
            .as_ref()
            .is_some_and(|(lista, _, _)| *lista == origen);
        let ya_en_camino = self
            .preparando
            .as_ref()
            .is_some_and(|(en_camino, _)| *en_camino == origen);
        if ya_lista || ya_en_camino {
            return;
        }

        // La preparada anterior ya no sirve: al botarla, su descarga para
        self.preparada = None;
        self.tocar_al_preparar = false;
        self.boleto += 1;
        let boleto = self.boleto;
        self.preparando = Some((origen.clone(), boleto));

        // La tarjeta de sonido también se deja abierta de una vez
        self.calentar_salida();

        let buzon = self
            .buzon
            .clone();
        thread::Builder::new()
            .name("preparar-cancion".into())
            .spawn(move || {
                let orden = match abrir_cancion(&origen, true) {
                    Ok(abierta) => Orden::Preparada {
                        boleto,
                        abierta: Box::new(abierta),
                    },
                    Err(error) => Orden::NoSePreparo {
                        boleto,
                        error: format!("{error:#}"),
                    },
                };
                let _ = buzon.send(orden);
            })
            .expect("no se pudo crear el hilo para preparar la canción");
    }

    /// Llegó una canción preparada: queda guardada, o suena si ya le habían dado play
    fn llego_preparada(&mut self, boleto: u64, abierta: Abierta) {
        let Some((origen, esperado)) = self
            .preparando
            .take()
        else {
            return;
        };
        if esperado != boleto {
            // Llegó tarde: se pidió preparar otra. Vuelve a quedar la que se espera.
            self.preparando = Some((origen, esperado));
            return;
        }

        log::info!("canción preparada");
        if std::mem::take(&mut self.tocar_al_preparar) {
            abierta
                .compartido
                .soltar();
            self.tocar(abierta);
        } else {
            self.preparada = Some((origen, abierta, Instant::now()));
            // Si algo está sonando, esta es la siguiente: va encolada detrás
            self.encolar_preparada();
        }
    }

    /// Deja sin sonar la encolada, si todavía no empezó (si ya empezó, ya es la actual)
    fn anular_encolada(&mut self) {
        let Some(encolada) = self
            .encolada
            .take()
        else {
            return;
        };
        if encolada
            .empezo
            .load(Ordering::Relaxed)
        {
            self.encolada = Some(encolada);
            return;
        }
        encolada
            .anulada
            .store(true, Ordering::Relaxed);
        log::info!("la siguiente encolada se anuló: cambió lo que viene después");
    }

    /// Encola la canción preparada en el mismo Player, detrás de la que suena, para que
    /// rodio pase de una a otra sin pausa (gapless).
    /// Solo si algo está sonando (o en pausa): si no, queda preparada para el play.
    fn encolar_preparada(&mut self) {
        // Con crossfade la siguiente no va pegada en el mismo Player: entra en su
        // propio Player cuando a esta le queda poco (ver `revisar_cruce`)
        if !self
            .estado
            .crossfade()
            .is_zero()
        {
            return;
        }
        if !self
            .estado
            .hay_cancion()
            || self
                .encolada
                .is_some()
        {
            return;
        }
        let Some(player) = &self.player else {
            return;
        };
        let Some((origen, abierta, cuando)) = self
            .preparada
            .take()
        else {
            return;
        };
        if cuando.elapsed() >= PREPARADA_DURA {
            // Su URL puede haber caducado: mejor que se abra de nuevo al llegarle el turno
            return;
        }

        let Abierta {
            origen: _,
            decodificador,
            compartido,
            duracion: duracion_de_respaldo,
            buscable,
            sonoridad_db,
            guardar_como,
            premium,
        } = abierta;
        let duracion = decodificador
            .total_duration()
            .or(duracion_de_respaldo)
            .unwrap_or_default();
        let normalizacion = normalizacion(sonoridad_db);
        let por_guardar = guardar_como.map(|video_id| {
            let datos = DatosCancion {
                duracion: duracion_de_respaldo,
                sonoridad_db,
                premium,
            };
            (video_id, compartido.clone(), datos)
        });

        // Tiene que poder bajar entera antes de que le toque (estaba solo con su cabeza)
        compartido.soltar();
        let empezo = Arc::new(AtomicBool::new(false));
        let anulada = Arc::new(AtomicBool::new(false));
        let reloj = Arc::new(AtomicU64::new(0));
        let apagar = Arc::new(AtomicU32::new(0));
        player.append(armar(
            &self.estado,
            Avisador::new(decodificador, empezo.clone(), anulada.clone()),
            normalizacion,
            reloj.clone(),
            0,
            apagar.clone(),
        ));
        log::info!("siguiente encolada sin pausa");

        self.encolada = Some(Encolada {
            origen,
            empezo,
            anulada,
            reloj,
            apagar,
            compartido,
            duracion,
            buscable,
            normalizacion,
            por_guardar,
        });
    }

    /// La encolada empezó a sonar: ahora ella es la canción actual
    fn aplicar_paso(&mut self) {
        let Some(encolada) = self
            .encolada
            .take()
        else {
            return;
        };

        // La anterior: guardarla si alcanzó a bajar entera; si se cortó, que quede anotado
        self.guardar_si_bajo_entera();
        if let Some(error) = self
            .compartido
            .as_ref()
            .and_then(|compartido| compartido.error())
        {
            log::warn!(
                "la canción anterior se cortó antes de terminar: {}",
                red::sin_urls(&error)
            );
        }

        // Lo de la anterior (un adelanto a medio preparar, por ejemplo) ya no sirve
        self.generacion += 1;
        self.adelanto = None;
        self.abriendo_buscable = false;
        self.esperando_buscable = None;
        self.desfase = Duration::ZERO;

        self.compartido = Some(encolada.compartido);
        self.reloj = encolada.reloj;
        self.apagar = encolada.apagar;
        self.por_guardar = encolada.por_guardar;
        self.buscable = encolada.buscable;
        self.normalizacion = encolada.normalizacion;
        self.estado
            .anotar_duracion(Some(encolada.origen), encolada.duracion);
        self.estado
            .posicion_ms
            .store(0, Ordering::Relaxed);

        // Si fue sola (no un "siguiente"), la app tiene que avanzar su cola
        if !std::mem::take(&mut self.salto_pedido) {
            self.estado
                .encadenadas
                .fetch_add(1, Ordering::Relaxed);
        }
        log::info!("pasó a la siguiente sin pausa");

        // Si la que viene después ya estaba lista, va encolada detrás de esta
        self.encolar_preparada();
    }

    /// Abre la tarjeta de sonido por adelantado.
    /// Si falla, no importa aquí: `tocar` lo vuelve a intentar y avisa.
    fn calentar_salida(&mut self) {
        if let Err(error) = self.abrir_salida() {
            log::warn!("no se pudo abrir la tarjeta de sonido todavía: {error:#}");
        }
    }

    /// Corta lo que suena y manda a abrir la canción nueva
    fn empezar(&mut self, origen: Origen) {
        // ¿Es la que ya está encolada detrás? Se salta a ella, sin abrirla de nuevo
        if let Some(encolada) = &self.encolada
            && encolada.origen == origen
            && let Some(player) = &self.player
        {
            log::info!("salto a la canción encolada");
            self.salto_pedido = true;
            player.skip_one();
            return;
        }
        // Cualquier otra: la encolada se pierde con el Player viejo
        self.encolada = None;
        self.cortar_las_que_se_van();

        self.generacion += 1;
        let generacion = self.generacion;
        self.adelanto = None;
        self.buscable = false;
        self.abriendo_buscable = false;
        self.esperando_buscable = None;
        self.desfase = Duration::ZERO;

        if let Some(player) = self
            .player
            .take()
        {
            player.stop();
        }
        // Si la anterior alcanzó a bajar entera, guardarla antes de soltarla
        self.guardar_si_bajo_entera();
        self.por_guardar = None;
        // Soltar la descarga vieja: al cerrarse su lector, sus trabajadores paran
        self.compartido = None;
        self.estado
            .posicion_ms
            .store(0, Ordering::Relaxed);
        self.estado
            .anotar_duracion(None, Duration::ZERO);
        self.estado
            .poner_fase(Fase::Cargando);

        // ¿Ya estaba preparada? Suena altiro. Si la preparada era otra (o muy vieja),
        // igual sale de su lugar: se bota y su descarga para.
        if let Some((preparada, abierta, cuando)) = self
            .preparada
            .take()
            && preparada == origen
            && cuando.elapsed() < PREPARADA_DURA
        {
            log::info!("suena la canción preparada");
            abierta
                .compartido
                .soltar();
            self.tocar(abierta);
            return;
        }

        // ¿Se está preparando? Esperarla en vez de bajarla dos veces
        if self
            .preparando
            .as_ref()
            .is_some_and(|(en_camino, _)| *en_camino == origen)
        {
            self.tocar_al_preparar = true;
            return;
        }
        self.preparando = None;
        self.tocar_al_preparar = false;

        // La tarjeta se abre mientras el audio viene en camino, no después
        self.calentar_salida();

        let buzon = self
            .buzon
            .clone();
        thread::Builder::new()
            .name("abrir-cancion".into())
            .spawn(move || {
                let orden = match abrir_cancion(&origen, false) {
                    Ok(abierta) => Orden::Lista {
                        generacion,
                        abierta: Box::new(abierta),
                    },
                    Err(error) => Orden::NoSeAbrio {
                        generacion,
                        error: format!("{error:#}"),
                    },
                };
                let _ = buzon.send(orden);
            })
            .expect("no se pudo crear el hilo para abrir la canción");
    }

    /// La canción ya está abierta (llegó su primer bloque): hacerla sonar
    fn tocar(&mut self, abierta: Abierta) {
        self.tocar_con(abierta, 0);
    }

    /// Como `tocar`, entrando con un fundido de `entrada_ms` (en un crossfade)
    fn tocar_con(&mut self, abierta: Abierta, entrada_ms: u32) {
        let Abierta {
            origen,
            decodificador,
            compartido,
            duracion: duracion_de_respaldo,
            buscable,
            sonoridad_db,
            guardar_como,
            premium,
        } = abierta;

        // Cuando termine de bajar, guardarla para la próxima vez
        self.por_guardar = guardar_como.map(|video_id| {
            let datos = DatosCancion {
                duracion: duracion_de_respaldo,
                sonoridad_db,
                premium,
            };
            (video_id, compartido.clone(), datos)
        });

        self.normalizacion = normalizacion(sonoridad_db);
        if let Some(db) = sonoridad_db {
            log::info!(
                "sonoridad: {db:+.1} dB sobre el objetivo, se toca al {:.0} %",
                self.normalizacion * 100.0
            );
        }

        if let Err(error) = self.abrir_salida() {
            self.fallar(format!("no se pudo abrir la tarjeta de sonido: {error:#}"));
            return;
        }

        let duracion = decodificador
            .total_duration()
            .or(duracion_de_respaldo)
            .unwrap_or_default();
        self.estado
            .anotar_duracion(Some(origen), duracion);

        let Some(player) = self.nuevo_player_con(decodificador, false, entrada_ms) else {
            return;
        };
        self.player = Some(player);
        self.buscable = buscable;
        log::info!("sonando ({} KB, {:?})", compartido.total / 1024, duracion);
        self.compartido = Some(compartido);
        self.estado
            .poner_fase(Fase::Sonando);

        // Si la siguiente ya estaba lista, va encolada detrás (gapless)
        self.encolar_preparada();
    }

    /// El volumen del Player: la barra con su curva. La normalización no va aquí
    /// sino antes, junto al limitador (ver `nuevo_player`).
    fn ganancia(&self) -> f32 {
        let para_dormir = self
            .dormir
            .map_or(1.0, |dormir| dormir.ganancia(Instant::now()));
        curva(
            self.estado
                .volumen(),
        ) * para_dormir
    }

    /// Un Player nuevo con el volumen actual (y en pausa si se pide)
    fn nuevo_player(&mut self, decodificador: Pista, en_pausa: bool) -> Option<Player> {
        self.nuevo_player_con(decodificador, en_pausa, 0)
    }

    /// Un Player nuevo, con la canción entrando con un fundido de `entrada_ms`
    fn nuevo_player_con(
        &mut self,
        decodificador: Pista,
        en_pausa: bool,
        entrada_ms: u32,
    ) -> Option<Player> {
        let salida = self
            .salida
            .as_ref()?;
        let player = Player::connect_new(salida.mixer());
        player.set_volume(self.ganancia());
        if en_pausa {
            player.pause();
        }
        // La velocidad: rodio remuestrea, y `Tempo` estira y lleva el reloj
        let (_, remuestrear) = self
            .estado
            .velocidad
            .etapas();
        player.set_speed(remuestrear);
        self.reloj = Arc::new(AtomicU64::new(0));
        self.apagar = Arc::new(AtomicU32::new(0));
        // El ecualizador, la normalización y el limitador; el volumen de la barra, después
        player.append(armar(
            &self.estado,
            decodificador,
            self.normalizacion,
            self.reloj
                .clone(),
            entrada_ms,
            self.apagar
                .clone(),
        ));
        Some(player)
    }

    /// Salta al último punto pedido, si hay uno
    fn aplicar_adelanto(&mut self) {
        // Sin Player todavía (la canción se está abriendo), el adelanto espera: se
        // aplica cuando llegue (así una canción puede partir donde quedó, ver
        // reanudar.rs). Una canción nueva lo borra (ver `empezar`).
        let Some(player) = &self.player else {
            return;
        };
        let Some(posicion) = self
            .adelanto
            .take()
        else {
            return;
        };

        if self.buscable {
            match player.try_seek(posicion) {
                // El Player ahora cuenta desde el punto al que saltó
                Ok(()) => self.desfase = Duration::ZERO,
                Err(error) => log::warn!("no se pudo adelantar a {posicion:?}: {error}"),
            }
            return;
        }

        // Todavía no se puede adelantar: anotar adónde y pedir el decodificador que sí
        self.esperando_buscable = Some(posicion);
        if !self.abriendo_buscable {
            self.abrir_buscable(posicion);
        }
    }

    /// Abre, en otro hilo, un decodificador que puede adelantar, sobre la misma descarga
    fn abrir_buscable(&mut self, posicion: Duration) {
        let Some(compartido) = &self.compartido else {
            return;
        };
        self.abriendo_buscable = true;

        let lector = Lector::otro(compartido);
        let generacion = self.generacion;
        let buzon = self
            .buzon
            .clone();
        thread::Builder::new()
            .name("abrir-buscable".into())
            .spawn(move || {
                let resultado = decodificar(lector, true)
                    .map_err(|error| error.to_string())
                    .and_then(|mut decodificador| {
                        decodificador
                            .try_seek(posicion)
                            .map_err(|error| error.to_string())?;
                        Ok(decodificador)
                    });
                let orden = match resultado {
                    Ok(decodificador) => Orden::Buscable {
                        generacion,
                        decodificador: Box::new(decodificador),
                        posicion,
                    },
                    Err(error) => Orden::NoBuscable { generacion, error },
                };
                let _ = buzon.send(orden);
            })
            .expect("no se pudo crear el hilo para preparar el adelanto");
    }

    /// Cambia el decodificador que suena por el que sí puede adelantar
    fn cambiar_a_buscable(&mut self, decodificador: Decoder<Lector>, posicion: Duration) {
        self.abriendo_buscable = false;
        let en_pausa = self
            .estado
            .fase()
            == Fase::Pausado;

        let Some(nuevo) = self.nuevo_player(Pista::Rodio(decodificador), en_pausa) else {
            return;
        };
        // El viejo se detiene y suelta su lector. Si tenía la siguiente encolada, se
        // pierde con él: esa se abrirá de la forma normal cuando le toque.
        if let Some(viejo) = self
            .player
            .replace(nuevo)
        {
            viejo.stop();
        }
        if self
            .encolada
            .take()
            .is_some()
        {
            log::info!("la siguiente ya no va sin pausa (se adelantó un MP4)");
        }
        self.buscable = true;
        self.desfase = posicion;

        // Si mientras tanto se pidió otro punto, ir para allá (ahora sí se puede)
        if let Some(esperado) = self
            .esperando_buscable
            .take()
            && esperado != posicion
        {
            self.adelanto = Some(esperado);
            self.aplicar_adelanto();
        }
    }

    /// Abre la tarjeta de sonido si todavía no está abierta
    fn abrir_salida(&mut self) -> anyhow::Result<()> {
        if self
            .salida
            .is_none()
        {
            let mut salida = DeviceSinkBuilder::from_default_device()?
                .with_error_callback(avisar_error_de_salida)
                .open_sink_or_fallback()?;
            // Sin esto, rodio imprime un aviso al cerrarse la app
            salida.log_on_drop(false);
            self.salida = Some(salida);
        }
        Ok(())
    }

    /// Actualiza la posición y se da cuenta cuando la canción terminó
    fn revisar_avance(&mut self) {
        self.guardar_si_bajo_entera();
        self.revisar_dormir();
        // Las que se iban en un crossfade y ya se apagaron
        self.saliendo
            .retain(|player| !player.empty());

        // ¿Empezó a sonar la encolada? (la de antes terminó y rodio siguió con ella)
        if self
            .encolada
            .as_ref()
            .is_some_and(|encolada| {
                encolada
                    .empezo
                    .load(Ordering::Relaxed)
            })
        {
            self.aplicar_paso();
        }

        let Some(player) = &self.player else { return };

        if player.empty() {
            self.player = None;
            // Si la descarga falló a mitad de canción, el decodificador
            // se detiene ahí: avisar el error en vez de hacer como que terminó
            let error = self
                .compartido
                .take()
                .and_then(|compartido| compartido.error());
            match error {
                Some(error) => self.fallar(error),
                // Terminó: queda detenido y avisa (la app pasa a la siguiente)
                None => {
                    self.estado
                        .poner_fase(Fase::Detenido);
                    self.estado
                        .terminadas
                        .fetch_add(1, Ordering::Relaxed);
                }
            }
            return;
        }

        // Mientras se prepara el adelanto, la barra queda donde se pidió
        if self
            .esperando_buscable
            .is_some()
        {
            return;
        }

        let posicion = self.desfase
            + Duration::from_millis(
                self.reloj
                    .load(Ordering::Relaxed),
            );
        self.estado
            .posicion_ms
            .store(posicion.as_millis() as u64, Ordering::Relaxed);
        self.revisar_silencio(posicion);
        self.revisar_cruce(posicion);
    }

    /// Con crossfade: cuando a la canción le queda lo que dura el crossfade (en tiempo
    /// de verdad, a la velocidad que suena), se empieza a apagar en su Player y la
    /// siguiente (si ya está preparada) entra subiendo en uno nuevo. Para la app es como
    /// el paso sin pausa: avanza su cola.
    fn revisar_cruce(&mut self, posicion: Duration) {
        let cruce = self
            .estado
            .crossfade();
        let duracion = self
            .estado
            .duracion();
        if cruce.is_zero()
            || duracion.is_zero()
            || self
                .estado
                .fase()
                != Fase::Sonando
        {
            return;
        }
        let velocidad = self
            .estado
            .velocidad
            .velocidad()
            .max(0.1);
        let quedan = duracion
            .saturating_sub(posicion)
            .div_f32(velocidad);
        if quedan > cruce {
            return;
        }
        let Some((_, abierta, cuando)) = self
            .preparada
            .take()
        else {
            return;
        };
        if cuando.elapsed() >= PREPARADA_DURA {
            return;
        }
        let ms = (quedan.as_millis() as u32).max(FUNDIDO_MINIMO_MS);
        log::info!("crossfade de {ms} ms hacia la siguiente");

        // La que se va: se apaga en su Player y queda guardada si bajó entera
        self.guardar_si_bajo_entera();
        self.apagar
            .store(ms, Ordering::Relaxed);
        if let Some(vieja) = self
            .player
            .take()
        {
            self.saliendo
                .push(vieja);
        }

        // Lo de la anterior (un adelanto a medio preparar) ya no sirve
        self.generacion += 1;
        self.adelanto = None;
        self.abriendo_buscable = false;
        self.esperando_buscable = None;
        self.desfase = Duration::ZERO;
        self.silencio_desde = None;
        self.estado
            .posicion_ms
            .store(0, Ordering::Relaxed);

        // La que entra
        abierta
            .compartido
            .soltar();
        self.tocar_con(abierta, ms);
        self.estado
            .encadenadas
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Corta en seco las que se iban en un crossfade (se pidió otra canción)
    fn cortar_las_que_se_van(&mut self) {
        for player in self
            .saliendo
            .drain(..)
        {
            player.stop();
        }
    }

    /// El temporizador para dormir: baja el volumen el último minuto y al final pausa
    fn revisar_dormir(&mut self) {
        let Some(dormir) = self.dormir else {
            return;
        };
        let ahora = Instant::now();
        let quedan = dormir
            .a_las
            .saturating_duration_since(ahora);
        self.estado
            .dormir_en_s
            .store(quedan.as_secs(), Ordering::Relaxed);
        if quedan.is_zero() {
            log::info!("temporizador para dormir: a pausar");
            self.dormir = None;
            self.estado
                .dormir_en_s
                .store(u64::MAX, Ordering::Relaxed);
            if let Some(player) = &self.player {
                player.pause();
                self.estado
                    .poner_fase(Fase::Pausado);
            }
        }
        // El volumen sigue la bajada (o vuelve entero, ya en pausa)
        if let Some(player) = &self.player {
            player.set_volume(self.ganancia());
        }
    }

    /// Si se pidió saltar silencios y la segunda mitad de la canción lleva un rato
    /// callada, se pasa a la siguiente como si hubiera terminado. Cuenta el tiempo de la
    /// canción (no el del reloj), así una descarga trabada no cuenta como silencio.
    fn revisar_silencio(&mut self, posicion: Duration) {
        let duracion = self
            .estado
            .duracion();
        let terminar = self
            .estado
            .saltar_silencios()
            && self
                .estado
                .fase()
                == Fase::Sonando
            && final_callado(
                &mut self.silencio_desde,
                self.estado
                    .nivel(),
                posicion,
                duracion,
            );
        if !terminar {
            return;
        }
        self.silencio_desde = None;
        if let Some(player) = &self.player {
            log::info!("silencio desde {posicion:?} hasta el final: se salta");
            // Pasa a la encolada (si hay) o deja el Player vacío: como si terminara
            player.skip_one();
        }
    }

    /// Si la canción que suena ya bajó entera, la guarda en la caché (en otro hilo:
    /// escribir unos MB no debe trabar el motor)
    fn guardar_si_bajo_entera(&mut self) {
        let lista = self
            .por_guardar
            .as_ref()
            .is_some_and(|(_, compartido, _)| compartido.esta_completo());
        if !lista {
            return;
        }
        let Some((video_id, compartido, datos)) = self
            .por_guardar
            .take()
        else {
            return;
        };
        let Some(audio) = compartido.completo() else {
            return;
        };
        let _ = thread::Builder::new()
            .name("guardar-cancion".into())
            .spawn(move || cache::guardar_cancion(&video_id, &audio, &datos));
    }

    fn fallar(&mut self, error: String) {
        // Sin URLs: el error se ve en pantalla y queda en el registro
        let error = red::sin_urls(&error);
        log::error!("audio: {error}");
        if let Ok(mut guardado) = self
            .estado
            .error
            .lock()
        {
            *guardado = Some(error);
        }
        self.estado
            .poner_fase(Fase::Error);
    }
}

/// Errores de la tarjeta de sonido. Por defecto rodio los imprime con eprintln!;
/// así pasan por el registro, como todo lo demás.
fn avisar_error_de_salida(error: StreamError) {
    match error {
        // Un corte de un instante: el audio no llegó a tiempo a la tarjeta.
        // Se ve con RUST_LOG=yourust=debug
        StreamError::BufferUnderrun => log::debug!("audio: se cortó un instante (underrun)"),
        otro => log::warn!("audio: error en la tarjeta de sonido: {otro}"),
    }
}

// ---- Abrir y decodificar ------------------------------------------------------

/// Lo que suena: el decodificador de rodio (AAC, OGG, MP3) o el de Opus.
/// El Player recibe cualquiera de los dos.
pub enum Pista {
    Rodio(Decoder<Lector>),
    Opus(Box<Opus>),
}

impl Iterator for Pista {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        match self {
            Pista::Rodio(decodificador) => decodificador.next(),
            Pista::Opus(decodificador) => decodificador.next(),
        }
    }
}

impl Source for Pista {
    fn current_span_len(&self) -> Option<usize> {
        match self {
            Pista::Rodio(decodificador) => decodificador.current_span_len(),
            Pista::Opus(decodificador) => decodificador.current_span_len(),
        }
    }

    fn channels(&self) -> rodio::ChannelCount {
        match self {
            Pista::Rodio(decodificador) => decodificador.channels(),
            Pista::Opus(decodificador) => decodificador.channels(),
        }
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        match self {
            Pista::Rodio(decodificador) => decodificador.sample_rate(),
            Pista::Opus(decodificador) => decodificador.sample_rate(),
        }
    }

    fn total_duration(&self) -> Option<Duration> {
        match self {
            Pista::Rodio(decodificador) => decodificador.total_duration(),
            Pista::Opus(decodificador) => decodificador.total_duration(),
        }
    }

    fn try_seek(&mut self, posicion: Duration) -> Result<(), rodio::source::SeekError> {
        match self {
            Pista::Rodio(decodificador) => decodificador.try_seek(posicion),
            Pista::Opus(decodificador) => decodificador.try_seek(posicion),
        }
    }
}

/// Envuelve una fuente y prende `empezo` con la primera muestra que entrega: así el
/// motor sabe cuándo una canción encolada empezó a sonar
pub struct Avisador<S> {
    adentro: S,
    empezo: Arc<AtomicBool>,
    /// Si se prende antes de la primera muestra, la fuente termina sin sonar
    anulada: Arc<AtomicBool>,
    avisado: bool,
}

impl<S> Avisador<S> {
    pub fn new(adentro: S, empezo: Arc<AtomicBool>, anulada: Arc<AtomicBool>) -> Self {
        Self {
            adentro,
            empezo,
            anulada,
            avisado: false,
        }
    }
}

impl<S: Source> Iterator for Avisador<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if !self.avisado {
            // Anulada antes de empezar: termina sin sonar y rodio sigue con lo que venga
            if self
                .anulada
                .load(Ordering::Relaxed)
            {
                return None;
            }
            self.avisado = true;
            self.empezo
                .store(true, Ordering::Relaxed);
        }
        self.adentro
            .next()
    }
}

impl<S: Source> Source for Avisador<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.adentro
            .current_span_len()
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.adentro
            .channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.adentro
            .sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.adentro
            .total_duration()
    }

    fn try_seek(&mut self, posicion: Duration) -> Result<(), rodio::source::SeekError> {
        self.adentro
            .try_seek(posicion)
    }
}

/// La cadena por la que pasa cada canción, de adentro hacia afuera: el ecualizador,
/// la normalización con el limitador (después del ecualizador, así lo que este suba no
/// satura), el medidor, la velocidad (`Tempo`, que lleva el reloj de la canción) y el
/// fundido (afuera, para que dure lo pedido aunque la velocidad cambie).
fn armar<S: Source + Send + 'static>(
    estado: &Estado,
    cancion: S,
    normalizacion: f32,
    reloj: Arc<AtomicU64>,
    entrada_ms: u32,
    apagar: Arc<AtomicU32>,
) -> impl Source + Send + 'static {
    Fundido::new(
        Tempo::new(
            Medidor::new(
                Limitado::new(
                    Ecualizador::new(
                        cancion,
                        estado
                            .ecualizador
                            .clone(),
                    ),
                    normalizacion,
                ),
                estado
                    .nivel
                    .clone(),
            ),
            estado
                .velocidad
                .clone(),
            reloj,
        ),
        entrada_ms,
        apagar,
    )
}

/// Sube el volumen desde cero al empezar (en `entrada_ms`) y, cuando `apagar` se prende
/// con unos ms, lo baja hasta cero en ese tiempo y termina. Es el crossfade: la que se va
/// baja mientras la que entra sube. Recto (lineal), muestra por muestra, sin saltos.
pub struct Fundido<S> {
    adentro: S,
    /// Cuántas muestras le quedan a la subida, y cuántas tenía
    subida_quedan: usize,
    subida: usize,
    apagar: Arc<AtomicU32>,
    /// Cuántas muestras le quedan a la bajada (y cuántas tenía), una vez que empezó
    bajada: Option<(usize, usize)>,
}

impl<S: Source> Fundido<S> {
    pub fn new(adentro: S, entrada_ms: u32, apagar: Arc<AtomicU32>) -> Self {
        let subida = muestras_en(&adentro, entrada_ms);
        Self {
            adentro,
            subida_quedan: subida,
            subida,
            apagar,
            bajada: None,
        }
    }
}

/// Cuántas muestras (todos los canales) son `ms` de esta fuente
fn muestras_en<S: Source>(fuente: &S, ms: u32) -> usize {
    let por_segundo = fuente
        .sample_rate()
        .get() as u64
        * fuente
            .channels()
            .get() as u64;
    (por_segundo * ms as u64 / 1000) as usize
}

impl<S: Source> Iterator for Fundido<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self
            .bajada
            .is_none()
        {
            let ms = self
                .apagar
                .load(Ordering::Relaxed);
            if ms > 0 {
                let total = muestras_en(&self.adentro, ms).max(1);
                self.bajada = Some((total, total));
            }
        }
        let mut ganancia = 1.0;
        if self.subida_quedan > 0 {
            ganancia *= 1.0 - self.subida_quedan as f32 / self.subida as f32;
            self.subida_quedan -= 1;
        }
        if let Some((quedan, total)) = &mut self.bajada {
            if *quedan == 0 {
                return None;
            }
            ganancia *= *quedan as f32 / *total as f32;
            *quedan -= 1;
        }
        self.adentro
            .next()
            .map(|muestra| muestra * ganancia)
    }
}

impl<S: Source> Source for Fundido<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.adentro
            .current_span_len()
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.adentro
            .channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.adentro
            .sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.adentro
            .total_duration()
    }

    fn try_seek(&mut self, posicion: Duration) -> Result<(), rodio::source::SeekError> {
        self.adentro
            .try_seek(posicion)
    }
}

/// Mide qué tan fuerte suena: anota el pico de cada tramo de ~100 ms en `nivel`.
/// No cambia el audio.
pub struct Medidor<S> {
    adentro: S,
    nivel: Arc<AtomicU32>,
    pico: f32,
    contadas: usize,
}

impl<S: Source> Medidor<S> {
    pub fn new(adentro: S, nivel: Arc<AtomicU32>) -> Self {
        Self {
            adentro,
            nivel,
            pico: 0.0,
            contadas: 0,
        }
    }

    /// Cuántas muestras son ~100 ms (todos los canales)
    fn tramo(&self) -> usize {
        let por_segundo = self
            .adentro
            .sample_rate()
            .get() as usize
            * self
                .adentro
                .channels()
                .get() as usize;
        (por_segundo / 10).max(1)
    }
}

impl<S: Source> Iterator for Medidor<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let muestra = self
            .adentro
            .next()?;
        self.pico = self
            .pico
            .max(muestra.abs());
        self.contadas += 1;
        if self.contadas >= self.tramo() {
            self.nivel
                .store(
                    self.pico
                        .to_bits(),
                    Ordering::Relaxed,
                );
            self.pico = 0.0;
            self.contadas = 0;
        }
        Some(muestra)
    }
}

impl<S: Source> Source for Medidor<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.adentro
            .current_span_len()
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.adentro
            .channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.adentro
            .sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.adentro
            .total_duration()
    }

    fn try_seek(&mut self, posicion: Duration) -> Result<(), rodio::source::SeekError> {
        self.adentro
            .try_seek(posicion)
    }
}

/// Si la canción lleva `SILENCIO_FINAL` callada en su segunda mitad (un comienzo suave
/// o una pausa al medio no son el final). `desde` guarda dónde empezó lo callado.
fn final_callado(
    desde: &mut Option<Duration>,
    nivel: f32,
    posicion: Duration,
    duracion: Duration,
) -> bool {
    let en_la_primera_mitad = duracion.is_zero() || posicion * 2 < duracion;
    if nivel >= NIVEL_SILENCIO || en_la_primera_mitad {
        *desde = None;
        return false;
    }
    // Si se volvió atrás (adelantar), lo callado parte de nuevo
    let inicio = *desde.get_or_insert(posicion);
    if posicion < inicio {
        *desde = Some(posicion);
        return false;
    }
    posicion - inicio >= SILENCIO_FINAL
}

/// Todo archivo WebM (Matroska) empieza con estos 4 bytes
const INICIO_WEBM: [u8; 4] = [
    0x1A, 0x45, 0xDF, 0xA3,
];

/// Una canción lista para sonar
struct Abierta {
    /// De qué canción es
    origen: Origen,
    decodificador: Pista,
    compartido: Arc<Compartido>,
    /// Lo que dice YouTube que dura, por si el archivo no lo trae
    duracion: Option<Duration>,
    /// Si el decodificador ya puede adelantar (ver el comentario del motor)
    buscable: bool,
    /// Qué tan fuerte suena, según YouTube (para la normalización)
    sonoridad_db: Option<f32>,
    /// El video con el que guardarla en la caché cuando termine de bajar
    /// (`None` si vino de la caché o no es de YouTube)
    guardar_como: Option<String>,
    /// Si viene en calidad Premium (para anotarlo al guardarla)
    premium: bool,
}

/// Averigua de dónde sale el audio, empieza el streaming y prepara el decodificador.
/// Corre en su propio hilo: espera a YouTube (si es de YouTube) y al primer bloque.
/// `preparar`: es para dejarla lista sin que suene (baja solo su cabeza).
fn abrir_cancion(origen: &Origen, preparar: bool) -> anyhow::Result<Abierta> {
    // ¿Ya sonó entera antes? Sale del disco, sin preguntarle nada a YouTube
    // (con Premium, una guardada sin Premium se salta: se baja de nuevo en la calidad buena)
    if let Origen::YouTube(video_id) = origen
        && let Some((audio, datos)) = cache::cancion(video_id)
        && (datos.premium || !sesion::tiene_premium())
    {
        log::info!("{video_id} sale de la caché, sin internet");
        let opus = audio.starts_with(&INICIO_WEBM);
        let lector = stream::desde_memoria(&audio);
        let compartido = lector
            .compartido()
            .clone();
        // Está entera, así que hasta el MP4 parte pudiendo adelantar
        let decodificador = abrir_pista(lector, opus, true, datos.duracion)?;
        return Ok(Abierta {
            origen: origen.clone(),
            decodificador,
            compartido,
            duracion: datos.duracion,
            buscable: true,
            sonoridad_db: datos.sonoridad_db,
            guardar_como: None,
            premium: datos.premium,
        });
    }

    // Un MP4 parte sin adelantar (ver el comentario del motor);
    // el WebM/Opus y el OGG adelantan barato y parten pudiendo.
    let (fuente, duracion, opus, sonoridad_db, premium) = match origen {
        Origen::Url(url) => (Fuente::directa(url), None, false, None, false),
        Origen::YouTube(video_id) => {
            let audio = audio_de_youtube(video_id)?;
            let duracion = audio.duracion;
            let sonoridad_db = audio.sonoridad_db;
            let opus = audio.opus;
            let premium = audio.premium;
            (
                audio.fuente(video_id),
                duracion,
                opus,
                sonoridad_db,
                premium,
            )
        }
    };
    let buscable = match origen {
        Origen::Url(_) => true,
        Origen::YouTube(_) => opus,
    };

    let lector = stream::abrir(fuente, preparar)?;
    let compartido = lector
        .compartido()
        .clone();
    let decodificador = abrir_pista(lector, opus, buscable, duracion)?;

    let guardar_como = match origen {
        Origen::YouTube(video_id) => Some(video_id.clone()),
        Origen::Url(_) => None,
    };
    Ok(Abierta {
        origen: origen.clone(),
        decodificador,
        compartido,
        duracion,
        buscable,
        sonoridad_db,
        guardar_como,
        premium,
    })
}

/// El audio de un video de YouTube: con Premium, en calidad Premium (ver premium.rs);
/// si eso falla, o sin Premium, por el camino de siempre (el cliente visionOS)
fn audio_de_youtube(video_id: &str) -> anyhow::Result<innertube::Audio> {
    if sesion::tiene_premium() {
        match premium::audio(video_id) {
            Ok(audio) => return Ok(audio),
            Err(error) => {
                log::warn!("{video_id}: sin calidad Premium esta vez ({error:#}); va la normal")
            }
        }
    }
    innertube::audio_de(video_id)
}

/// El decodificador que corresponde: el de Opus para un WebM, o el de rodio para lo demás
fn abrir_pista(
    lector: Lector,
    opus: bool,
    buscable: bool,
    duracion: Option<Duration>,
) -> anyhow::Result<Pista> {
    if opus {
        return Ok(Pista::Opus(Box::new(Opus::new(lector, duracion)?)));
    }
    let decodificador = decodificar(lector, buscable)
        .map_err(|error| anyhow::anyhow!("no se pudo leer el audio: {error}"))?;
    Ok(Pista::Rodio(decodificador))
}

/// Prepara el decodificador de Symphonia (vía rodio) sobre un lector del streaming.
/// `buscable`: si se va a poder adelantar. Para un MP4 eso significa recorrer
/// el archivo entero antes de sonar.
fn decodificar(
    lector: Lector,
    buscable: bool,
) -> Result<Decoder<Lector>, rodio::decoder::DecoderError> {
    let largo = lector
        .compartido()
        .total;
    Decoder::builder()
        .with_data(lector)
        .with_byte_len(largo)
        .with_seekable(buscable)
        .build()
}

// ---- Pruebas ------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_duracion_es_de_su_cancion() {
        let estado = Estado::nuevo(1.0);
        let una = Origen::YouTube("una".into());
        let otra = Origen::YouTube("otra".into());
        assert_eq!(estado.duracion_de(&una), None);

        estado.anotar_duracion(Some(una.clone()), Duration::from_secs(200));
        assert_eq!(estado.duracion_de(&una), Some(Duration::from_secs(200)));
        // Recién pedida otra, la duración de la anterior no es de ella
        assert_eq!(estado.duracion_de(&otra), None);

        // Todavía cargando: nadie sabe cuánto dura
        estado.anotar_duracion(None, Duration::ZERO);
        assert_eq!(estado.duracion_de(&una), None);
    }

    #[test]
    fn la_fase_vuelve_igual_desde_u8() {
        for fase in [
            Fase::Detenido,
            Fase::Cargando,
            Fase::Sonando,
            Fase::Pausado,
            Fase::Error,
        ] {
            assert_eq!(Fase::desde_u8(fase as u8), fase);
        }
    }

    #[test]
    fn un_numero_raro_queda_detenido() {
        assert_eq!(Fase::desde_u8(200), Fase::Detenido);
    }

    /// Usan internet, así que no corren con `cargo test` a secas.
    /// Para correrlas: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn la_gymnopedie_se_abre_por_streaming() {
        let cancion = crate::cancion::Cancion::gymnopedie();
        let abierta = abrir_cancion(&cancion.origen, false).expect("no se abrió");

        // Gymnopédie No. 1 dura un poco más de 3 minutos
        let duracion = abierta
            .decodificador
            .total_duration()
            .expect("sin duración");
        assert!(duracion > Duration::from_secs(120), "duró {duracion:?}");
    }

    #[test]
    #[ignore]
    fn un_video_de_youtube_se_abre_y_se_puede_adelantar() {
        let abierta =
            abrir_cancion(&Origen::YouTube("jNQXAC9IVRw".into()), false).expect("no se abrió");
        let duracion = abierta
            .duracion
            .expect("YouTube no dijo la duración");
        assert!(duracion > Duration::from_secs(10), "duró {duracion:?}");

        // Opus adelanta de una; un MP4 necesita el segundo decodificador
        let mut pista = if abierta.buscable {
            abierta.decodificador
        } else {
            let segundo = decodificar(Lector::otro(&abierta.compartido), true)
                .expect("no se abrió el buscable");
            Pista::Rodio(segundo)
        };
        pista
            .try_seek(Duration::from_secs(10))
            .expect("no adelantó");
        assert!(
            pista
                .next()
                .is_some(),
            "no sonó después de adelantar"
        );
    }

    /// Usa internet. Revisa que de verdad llegue Opus y que suene: que el decodificador
    /// entregue muestras que no sean puro silencio.
    #[test]
    #[ignore]
    fn youtube_suena_en_opus() {
        let abierta =
            abrir_cancion(&Origen::YouTube("jNQXAC9IVRw".into()), false).expect("no se abrió");
        let Pista::Opus(mut opus) = abierta.decodificador else {
            panic!("no llegó Opus");
        };
        assert_eq!(
            opus.sample_rate()
                .get(),
            48_000
        );

        // Un segundo de audio (48 000 por canal)
        let canales = usize::from(
            opus.channels()
                .get(),
        );
        let muestras: Vec<f32> = opus
            .by_ref()
            .take(48_000 * canales)
            .collect();
        assert_eq!(
            muestras.len(),
            48_000 * canales,
            "se cortó antes de un segundo"
        );
        let suena = muestras
            .iter()
            .any(|muestra| muestra.abs() > 0.01);
        assert!(suena, "puro silencio");
    }

    #[test]
    #[ignore]
    fn una_cancion_que_bajo_entera_vuelve_desde_la_cache() {
        let origen = Origen::YouTube("jNQXAC9IVRw".into());
        let abierta = abrir_cancion(&origen, false).expect("no se abrió");

        // Esperar a que baje entera (es un video de 19 s, pesa poco)
        let compartido = abierta
            .compartido
            .clone();
        for _ in 0..200 {
            if compartido.esta_completo() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let audio = compartido
            .completo()
            .expect("no bajó entera");
        let datos = DatosCancion {
            duracion: abierta.duracion,
            sonoridad_db: abierta.sonoridad_db,
            premium: abierta.premium,
        };
        cache::guardar_cancion("jNQXAC9IVRw", &audio, &datos);

        // La segunda vez sale del disco: ya puede adelantar y no se vuelve a guardar
        let otra_vez = abrir_cancion(&origen, false).expect("no se abrió desde la caché");
        let vino_de_la_cache = otra_vez.buscable
            && otra_vez
                .guardar_como
                .is_none();
        let misma_duracion = otra_vez.duracion == abierta.duracion;

        // Borrarla, para que las otras pruebas con internet sigan probando la red
        if let Some(carpeta) = cache::carpeta(cache::CANCIONES) {
            let _ = std::fs::remove_file(carpeta.join("jNQXAC9IVRw.audio"));
            let _ = std::fs::remove_file(carpeta.join("jNQXAC9IVRw.json"));
        }
        assert!(vino_de_la_cache);
        assert!(misma_duracion);
    }

    /// Una fuente de prueba: `cuantas` muestras de 0.5, en estéreo a 48 kHz
    struct Muestras {
        quedan: usize,
    }

    impl Iterator for Muestras {
        type Item = f32;

        fn next(&mut self) -> Option<f32> {
            if self.quedan == 0 {
                return None;
            }
            self.quedan -= 1;
            Some(0.5)
        }
    }

    impl Source for Muestras {
        fn current_span_len(&self) -> Option<usize> {
            None
        }

        fn channels(&self) -> rodio::ChannelCount {
            std::num::NonZero::new(2).unwrap()
        }

        fn sample_rate(&self) -> rodio::SampleRate {
            std::num::NonZero::new(48_000).unwrap()
        }

        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    #[test]
    fn el_avisador_avisa_con_la_primera_muestra() {
        let empezo = Arc::new(AtomicBool::new(false));
        let mut avisador = Avisador::new(
            Muestras { quedan: 3 },
            empezo.clone(),
            Arc::new(AtomicBool::new(false)),
        );

        // Encolada pero sin sonar todavía: no avisa
        assert!(!empezo.load(Ordering::Relaxed));

        // Con la primera muestra, avisa; y no cambia nada de lo que suena
        assert_eq!(avisador.next(), Some(0.5));
        assert!(empezo.load(Ordering::Relaxed));
        assert_eq!(
            avisador
                .by_ref()
                .count(),
            2
        );
    }

    #[test]
    fn una_encolada_anulada_termina_sin_sonar() {
        let empezo = Arc::new(AtomicBool::new(false));
        let anulada = Arc::new(AtomicBool::new(true));
        let mut avisador = Avisador::new(Muestras { quedan: 3 }, empezo.clone(), anulada);
        assert_eq!(avisador.next(), None);
        assert!(!empezo.load(Ordering::Relaxed));
    }

    #[test]
    fn anularla_despues_de_empezar_ya_no_la_corta() {
        let anulada = Arc::new(AtomicBool::new(false));
        let mut avisador = Avisador::new(
            Muestras { quedan: 3 },
            Arc::new(AtomicBool::new(false)),
            anulada.clone(),
        );
        assert_eq!(avisador.next(), Some(0.5));
        anulada.store(true, Ordering::Relaxed);
        assert_eq!(avisador.next(), Some(0.5));
    }

    #[test]
    fn el_medidor_anota_el_pico_sin_cambiar_el_audio() {
        let nivel = Arc::new(AtomicU32::new(0));
        // 48 kHz en estéreo: 9600 muestras son 100 ms
        let mut medidor = Medidor::new(Muestras { quedan: 9600 }, nivel.clone());
        assert!(medidor.all(|muestra| muestra == 0.5));
        assert_eq!(f32::from_bits(nivel.load(Ordering::Relaxed)), 0.5);
    }

    #[test]
    fn el_fundido_sube_al_empezar() {
        // 48 kHz en estéreo: 10 ms son 960 muestras
        let fundido = Fundido::new(Muestras { quedan: 2000 }, 10, Arc::new(AtomicU32::new(0)));
        let muestras: Vec<f32> = fundido.collect();
        assert_eq!(muestras.len(), 2000);
        assert_eq!(muestras[0], 0.0);
        assert!((muestras[480] - 0.25).abs() < 0.01);
        assert_eq!(muestras[1999], 0.5);
    }

    #[test]
    fn al_apagarse_baja_y_termina() {
        let apagar = Arc::new(AtomicU32::new(0));
        let mut fundido = Fundido::new(Muestras { quedan: 100_000 }, 0, apagar.clone());
        assert_eq!(fundido.next(), Some(0.5));
        apagar.store(10, Ordering::Relaxed);
        let resto: Vec<f32> = fundido.collect();
        // Termina a los 10 ms aunque la canción seguía, bajando de a poco
        assert_eq!(resto.len(), 960);
        assert!(resto[0] > 0.49);
        assert!(resto[959] < 0.01);
        assert!(
            resto
                .windows(2)
                .all(|par| par[1] <= par[0])
        );
    }

    #[test]
    fn el_temporizador_baja_el_ultimo_minuto() {
        let ahora = Instant::now();
        let dormir = Dormir::new(Duration::from_secs(15 * 60), ahora);
        // Lejos del final, entero
        assert_eq!(dormir.ganancia(ahora), 1.0);
        // A la mitad de la bajada, (1/2)³
        let a_la_mitad = ahora + Duration::from_secs(15 * 60 - 30);
        assert!((dormir.ganancia(a_la_mitad) - 0.125).abs() < 0.01);
        // Al final, nada
        assert_eq!(dormir.ganancia(ahora + Duration::from_secs(15 * 60)), 0.0);
    }

    #[test]
    fn un_temporizador_corto_parte_fuerte() {
        let ahora = Instant::now();
        let corto = Dormir::new(Duration::from_secs(10), ahora);
        assert_eq!(corto.ganancia(ahora), 1.0);
        assert!(corto.ganancia(ahora + Duration::from_secs(5)) < 1.0);
    }

    #[test]
    fn el_final_callado_se_reconoce_despues_de_3_segundos() {
        let duracion = Duration::from_secs(200);
        let mut desde = None;
        let en = |segundos| Duration::from_secs(segundos);
        // En la primera mitad, el silencio no cuenta
        assert!(!final_callado(&mut desde, 0.0, en(50), duracion));
        assert_eq!(desde, None);
        // En la segunda mitad, recién a los 3 segundos callada
        assert!(!final_callado(&mut desde, 0.0, en(180), duracion));
        assert!(!final_callado(&mut desde, 0.0, en(182), duracion));
        assert!(final_callado(&mut desde, 0.0, en(183), duracion));
        // Si vuelve a sonar, parte de nuevo
        assert!(!final_callado(&mut desde, 0.2, en(184), duracion));
        assert_eq!(desde, None);
        // Sin duración no se sabe dónde está la mitad: no se salta nada
        assert!(!final_callado(&mut None, 0.0, en(500), Duration::ZERO));
    }

    #[test]
    fn el_avisador_no_cambia_como_suena() {
        let avisador = Avisador::new(
            Muestras { quedan: 0 },
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        assert_eq!(
            avisador
                .channels()
                .get(),
            2
        );
        assert_eq!(
            avisador
                .sample_rate()
                .get(),
            48_000
        );
    }

    #[test]
    fn la_curva_reparte_el_volumen_como_el_oido() {
        assert_eq!(curva(0.0), 0.0);
        assert_eq!(curva(1.0), 1.0);
        // La mitad de la barra: 1/8 de amplitud, unos −18 dB
        assert_eq!(curva(0.5), 0.125);
        // Fuera de rango queda en los bordes
        assert_eq!(curva(1.5), 1.0);
        assert_eq!(curva(-1.0), 0.0);
    }

    #[test]
    fn la_normalizacion_baja_las_fuertes() {
        // 6 dB más fuerte que el objetivo: a la mitad, más o menos
        assert!((normalizacion(Some(6.0)) - 0.501).abs() < 0.001);
        assert_eq!(normalizacion(None), 1.0);
        assert_eq!(normalizacion(Some(0.0)), 1.0);
    }

    #[test]
    fn la_normalizacion_sube_las_bajitas_hasta_6_db() {
        // 4 dB más bajita: sube 4 dB (unas 1,58 veces)
        assert!((normalizacion(Some(-4.0)) - 1.585).abs() < 0.001);
        // 10 dB más bajita: sube solo 6 dB (el doble, más o menos)
        assert!((normalizacion(Some(-10.0)) - 1.995).abs() < 0.001);
    }

    #[test]
    fn el_volumen_se_guarda_sin_perder_decimales() {
        let estado = Estado::nuevo(0.35);
        assert_eq!(estado.volumen(), 0.35);
    }
}
