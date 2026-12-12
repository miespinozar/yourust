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

use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rodio::cpal::StreamError;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

use crate::stream::{self, Compartido, Lector};

/// Cada cuánto el motor revisa la posición si no le llegan órdenes
const PULSO: Duration = Duration::from_millis(100);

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
    /// El volumen es un f32 guardado como bits, porque no existe AtomicF32
    volumen: AtomicU32,
    /// Por qué falló lo último, para mostrarlo
    error: Mutex<Option<String>>,
}

impl Estado {
    fn nuevo(volumen: f32) -> Self {
        Self {
            fase: AtomicU8::new(Fase::Detenido as u8),
            posicion_ms: AtomicU64::new(0),
            duracion_ms: AtomicU64::new(0),
            volumen: AtomicU32::new(volumen.to_bits()),
            error: Mutex::new(None),
        }
    }

    pub fn fase(&self) -> Fase {
        Fase::desde_u8(
            self.fase
                .load(Ordering::Relaxed),
        )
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

    pub fn volumen(&self) -> f32 {
        f32::from_bits(
            self.volumen
                .load(Ordering::Relaxed),
        )
    }

    #[allow(dead_code)] // se mostrará en la interfaz junto con los avisos
    pub fn error(&self) -> Option<String> {
        self.error
            .lock()
            .ok()
            .and_then(|error| error.clone())
    }

    fn poner_fase(&self, fase: Fase) {
        self.fase
            .store(fase as u8, Ordering::Relaxed);
    }
}

// ---- Órdenes ------------------------------------------------------------------

enum Orden {
    /// Bajar y tocar esta URL (corta lo que estaba sonando)
    Reproducir(String),
    Pausar,
    Seguir,
    /// De 0.0 a 1.0
    Volumen(f32),
    /// Saltar a este punto de la canción
    Adelantar(Duration),

    // Estas dos las manda el hilo que abre la canción, no la interfaz.
    // `generacion` dice de qué "Reproducir" vienen: si mientras tanto se pidió
    // otra canción, la vieja llega tarde y se ignora (y al botarla, su descarga para).
    Lista {
        generacion: u64,
        /// En una caja, porque el decodificador es grande y la orden viaja por el canal
        decodificador: Box<Decoder<Lector>>,
        compartido: Arc<Compartido>,
    },
    NoSeAbrio {
        generacion: u64,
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
        let estado = Arc::new(Estado::nuevo(0.7));

        let motor = Motor {
            recibidas,
            buzon: ordenes.clone(),
            estado: estado.clone(),
            salida: None,
            player: None,
            compartido: None,
            generacion: 0,
            adelanto: None,
        };

        thread::Builder::new()
            .name("audio".into())
            .spawn(move || motor.correr())
            .expect("no se pudo crear el hilo de audio");

        Self { ordenes, estado }
    }

    pub fn reproducir(&self, url: &str) {
        self.mandar(Orden::Reproducir(url.to_owned()));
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

struct Motor {
    recibidas: Receiver<Orden>,
    /// Para que los hilos de descarga le avisen al motor
    buzon: Sender<Orden>,
    estado: Arc<Estado>,
    /// La tarjeta de sonido. Se abre al primer uso y queda abierta.
    salida: Option<MixerDeviceSink>,
    /// La canción actual
    player: Option<Player>,
    /// Su descarga, para enterarse si falla a mitad de canción
    compartido: Option<Arc<Compartido>>,
    /// Sube con cada "Reproducir" (ver `Orden::Lista`)
    generacion: u64,
    /// El último "Adelantar" que llegó y todavía no se aplica.
    /// Al arrastrar la barra llegan decenas por segundo: solo vale el último.
    adelanto: Option<Duration>,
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
            Orden::Reproducir(url) => self.empezar_descarga(url),
            Orden::Pausar => {
                if let Some(player) = &self.player {
                    player.pause();
                    self.estado
                        .poner_fase(Fase::Pausado);
                }
            }
            Orden::Seguir => {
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
                if let Some(player) = &self.player {
                    player.set_volume(volumen);
                }
            }
            Orden::Adelantar(posicion) => self.adelanto = Some(posicion),
            Orden::Lista {
                generacion,
                decodificador,
                compartido,
            } => {
                if generacion == self.generacion {
                    self.tocar(*decodificador, compartido);
                }
            }
            Orden::NoSeAbrio { generacion, error } => {
                if generacion == self.generacion {
                    self.fallar(error);
                }
            }
        }
    }

    /// Corta lo que suena y manda a abrir la canción nueva
    fn empezar_descarga(&mut self, url: String) {
        self.generacion += 1;
        let generacion = self.generacion;
        self.adelanto = None;

        if let Some(player) = self
            .player
            .take()
        {
            player.stop();
        }
        // Soltar la descarga vieja: al cerrarse su lector, sus trabajadores paran
        self.compartido = None;
        self.estado
            .posicion_ms
            .store(0, Ordering::Relaxed);
        self.estado
            .duracion_ms
            .store(0, Ordering::Relaxed);
        self.estado
            .poner_fase(Fase::Cargando);

        let buzon = self
            .buzon
            .clone();
        thread::Builder::new()
            .name("abrir-cancion".into())
            .spawn(move || {
                let orden = match abrir_cancion(&url) {
                    Ok((decodificador, compartido)) => Orden::Lista {
                        generacion,
                        decodificador: Box::new(decodificador),
                        compartido,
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
    fn tocar(&mut self, decodificador: Decoder<Lector>, compartido: Arc<Compartido>) {
        if let Err(error) = self.abrir_salida() {
            self.fallar(format!("no se pudo abrir la tarjeta de sonido: {error:#}"));
            return;
        }
        let Some(salida) = &self.salida else { return };

        let duracion = decodificador
            .total_duration()
            .unwrap_or_default();
        self.estado
            .duracion_ms
            .store(duracion.as_millis() as u64, Ordering::Relaxed);

        let player = Player::connect_new(salida.mixer());
        player.set_volume(
            self.estado
                .volumen(),
        );
        player.append(decodificador);

        self.player = Some(player);
        log::info!("sonando ({} KB, {:?})", compartido.total / 1024, duracion);
        self.compartido = Some(compartido);
        self.estado
            .poner_fase(Fase::Sonando);
    }

    /// Salta al último punto pedido, si hay uno
    fn aplicar_adelanto(&mut self) {
        let Some(posicion) = self
            .adelanto
            .take()
        else {
            return;
        };
        let Some(player) = &self.player else {
            return;
        };

        if let Err(error) = player.try_seek(posicion) {
            log::warn!("no se pudo adelantar a {posicion:?}: {error}");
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
                // Terminó: queda detenido al final (la cola llega más adelante)
                None => self
                    .estado
                    .poner_fase(Fase::Detenido),
            }
            return;
        }

        self.estado
            .posicion_ms
            .store(
                player
                    .get_pos()
                    .as_millis() as u64,
                Ordering::Relaxed,
            );
    }

    fn fallar(&mut self, error: String) {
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

/// Empieza el streaming de `url` y prepara su decodificador.
/// Corre en su propio hilo: espera a que llegue el primer bloque.
fn abrir_cancion(url: &str) -> anyhow::Result<(Decoder<Lector>, Arc<Compartido>)> {
    let lector = stream::abrir(url)?;
    let compartido = lector
        .compartido()
        .clone();
    let decodificador = decodificar(lector)
        .map_err(|error| anyhow::anyhow!("no se pudo leer el audio: {error}"))?;
    Ok((decodificador, compartido))
}

/// Prepara el decodificador de Symphonia (vía rodio) sobre el lector del streaming.
/// Con el largo y "seekable", rodio sabe la duración y se puede adelantar.
fn decodificar(lector: Lector) -> Result<Decoder<Lector>, rodio::decoder::DecoderError> {
    let largo = lector
        .compartido()
        .total;
    Decoder::builder()
        .with_data(lector)
        .with_byte_len(largo)
        .with_seekable(true)
        .build()
}

// ---- Pruebas ------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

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

    /// Usa internet, así que no corre con `cargo test` a secas.
    /// Para correrla: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn la_cancion_de_prueba_se_abre_por_streaming() {
        let cancion = crate::cancion::Cancion::prueba();
        let (decodificador, _) = abrir_cancion(&cancion.url).expect("no se abrió");

        // Gymnopédie No. 1 dura un poco más de 3 minutos
        let duracion = decodificador
            .total_duration()
            .expect("sin duración");
        assert!(duracion > Duration::from_secs(120), "duró {duracion:?}");
    }

    #[test]
    fn el_volumen_se_guarda_sin_perder_decimales() {
        let estado = Estado::nuevo(0.35);
        assert_eq!(estado.volumen(), 0.35);
    }
}
