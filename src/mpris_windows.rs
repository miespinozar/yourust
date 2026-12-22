// Controles del sistema en Windows: las teclas multimedia del teclado y el cuadrito de
// "ahora suena" (el que sale al subir el volumen, y la pantalla de bloqueo). Windows le
// dice SMTC, y lo hacemos con `souvlaki`. En Linux es MPRIS y va en mpris.rs, con
// nuestro propio código en zbus; por fuera los dos se usan igual (`main.rs` elige uno).
//
// Windows pide SMTC "por ventana". No sirve la de la app, porque se cierra al
// esconderse en la bandeja: se le da una ventana escondida propia, que vive en su hilo
// mientras la app esté abierta (`ventana_para_windows`).
//
// Por dónde va cada cosa:
// - Play, pausa y adelantar van DIRECTO al motor de audio desde el hilo de souvlaki,
//   sin pasar por la ventana (una ventana tapada puede tardar
//   en dibujar y la tecla se sentiría lenta).
// - Siguiente, anterior, mostrar la ventana y salir necesitan la cola o la ventana:
//   se le piden a la app por un canal, y la app los atiende en su vigilante (200 ms).
// - Lo que suena (título, artista, portada, duración) y en qué fase va se le cuenta
//   al sistema desde la app (`actualizar`).
//
// Detalle de souvlaki 0.8: cuando el sistema pregunta la posición, responde el último
// valor que le dimos; por eso se actualiza cada segundo mientras suena.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

use crate::audio::{Audio, Fase};
use crate::cancion::Cancion;
use crate::cola::Repetir;

/// Cuánto salta "adelantar" o "retroceder" del sistema si no dice cuánto
const SALTO: Duration = Duration::from_secs(10);

/// Cada cuánto se le cuenta al sistema por dónde va la canción mientras suena
const CADA_CUANTO_LA_POSICION: Duration = Duration::from_secs(1);

/// Lo que el sistema le pide a la app (lo que necesita la cola o la ventana). Es el
/// mismo de mpris.rs: si se agrega uno allá, va acá también.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pedido {
    Siguiente,
    Anterior,
    /// Play cuando no hay nada sonando: tocar la actual de la cola
    Tocar,
    /// Traer la ventana al frente (o volver a abrirla, si estaba en la bandeja)
    Mostrar,
    /// El clic en el ícono de la bandeja: si la ventana está al frente, la esconde en
    /// la bandeja; si no, la trae
    MostrarOEsconder,
    Salir,
    /// Desde la bandeja o un atajo global (las teclas multimedia van directo al motor)
    PlayPausa,
    // En Windows todavía no los manda nadie (en Linux: la ruedita sobre el ícono de la
    // bandeja y los atajos globales)
    #[allow(dead_code)]
    SubirVolumen,
    #[allow(dead_code)]
    BajarVolumen,
    // Estos dos los manda el widget del panel en Linux; SMTC no sabe de aleatorio ni
    // de repetir. Están para que la app los atienda igual en los dos sistemas.
    /// Prender (`true`) o apagar el aleatorio
    #[allow(dead_code)]
    Aleatorio(bool),
    /// Cómo repetir
    #[allow(dead_code)]
    Repetir(Repetir),
}

pub struct Mpris {
    controles: MediaControls,
    /// Lo último que se le contó al sistema, para no repetirlo
    ultima_cancion: Option<String>,
    ultima_fase: Option<Fase>,
    ultima_posicion: Option<Instant>,
}

impl Mpris {
    /// Se registra en el sistema. `None` si no se pudo (sin la ventana escondida, por ejemplo):
    /// la app sigue igual, solo sin teclas multimedia.
    pub fn iniciar(audio: Audio, pedidos: Sender<Pedido>) -> Option<Self> {
        let hwnd = Some(ventana_para_windows()?);
        let configuracion = PlatformConfig {
            display_name: "yourust",
            // Queda como org.mpris.MediaPlayer2.yourust
            dbus_name: "yourust",
            hwnd,
        };
        let mut controles = match MediaControls::new(configuracion) {
            Ok(controles) => controles,
            Err(error) => {
                log::warn!("sin teclas multimedia: {error:?}");
                return None;
            }
        };

        if let Err(error) = controles.attach(move |evento| atender(&audio, &pedidos, evento)) {
            log::warn!("sin teclas multimedia: {error:?}");
            return None;
        }

        log::info!("teclas multimedia listas (SMTC)");
        let mpris = Self {
            controles,
            ultima_cancion: None,
            ultima_fase: None,
            ultima_posicion: None,
        };
        Some(mpris)
    }

    /// Le cuenta al sistema qué suena y en qué va. Se llama seguido (cada 200 ms):
    /// solo manda lo que cambió, y la posición una vez por segundo mientras suena.
    pub fn actualizar(
        &mut self,
        cancion: Option<&Cancion>,
        portada: Option<String>,
        audio: &Audio,
        // SMTC no muestra el aleatorio ni el repetir: van para que se llame igual que
        // en Linux
        _aleatorio: bool,
        _repetir: Repetir,
    ) {
        let estado = &audio.estado;

        // La canción: solo cuando cambia. La duración va en la clave: hay canciones que
        // llegan sin ella y la cola la anota cuando el motor la sabe.
        let duracion = cancion.and_then(|cancion| cancion.duracion);
        let clave = cancion.map(|cancion| {
            format!(
                "{}\u{0}{}\u{0}{:?}",
                cancion.titulo, cancion.artista, duracion
            )
        });
        if clave != self.ultima_cancion {
            let metadatos = MediaMetadata {
                title: cancion.map(|cancion| {
                    cancion
                        .titulo
                        .as_str()
                }),
                artist: cancion.map(|cancion| {
                    cancion
                        .artista
                        .as_str()
                }),
                album: cancion.and_then(|cancion| {
                    cancion
                        .album
                        .as_deref()
                }),
                cover_url: portada.as_deref(),
                duration: duracion,
            };
            if let Err(error) = self
                .controles
                .set_metadata(metadatos)
            {
                log::debug!("mpris: {error:?}");
            }
            self.ultima_cancion = clave;
            // La fase va de nuevo con la canción nueva
            self.ultima_fase = None;
        }

        // La fase y la posición
        let fase = estado.fase();
        let toca_posicion = fase == Fase::Sonando
            && self
                .ultima_posicion
                .is_none_or(|cuando| cuando.elapsed() >= CADA_CUANTO_LA_POSICION);
        if Some(fase) == self.ultima_fase && !toca_posicion {
            return;
        }
        let progreso = Some(MediaPosition(estado.posicion()));
        let reproduccion = match fase {
            Fase::Sonando | Fase::Cargando => MediaPlayback::Playing { progress: progreso },
            Fase::Pausado => MediaPlayback::Paused { progress: progreso },
            Fase::Detenido | Fase::Error => MediaPlayback::Stopped,
        };
        if let Err(error) = self
            .controles
            .set_playback(reproduccion)
        {
            log::debug!("mpris: {error:?}");
        }
        self.ultima_fase = Some(fase);
        self.ultima_posicion = Some(Instant::now());
    }
}

/// La ventana escondida para SMTC, con su propio hilo que atiende sus mensajes hasta
/// que la app se cierre. `None` si no se pudo crear.
fn ventana_para_windows() -> Option<*mut std::ffi::c_void> {
    use crate::mensajes_windows;

    let (avisar, recibir) = std::sync::mpsc::channel();
    let resultado = std::thread::Builder::new()
        .name("ahora-suena".into())
        .spawn(move || {
            let ventana = mensajes_windows::ventana_escondida();
            // Un puntero no se puede mandar entre hilos: va como número
            let _ = avisar.send(ventana.map(|ventana| ventana as usize));
            if ventana.is_none() {
                return;
            }
            while mensajes_windows::atender() {
                mensajes_windows::esperar(u32::MAX);
            }
        });
    if let Err(error) = resultado {
        log::warn!("no se pudo crear el hilo de las teclas multimedia: {error}");
        return None;
    }
    match recibir.recv() {
        Ok(Some(ventana)) => Some(ventana as *mut std::ffi::c_void),
        _ => {
            log::warn!("sin teclas multimedia: no se pudo crear la ventana escondida");
            None
        }
    }
}

/// Lo que llega del sistema (corre en el hilo de souvlaki, no en el de la ventana)
fn atender(audio: &Audio, pedidos: &Sender<Pedido>, evento: MediaControlEvent) {
    let estado = &audio.estado;
    let pedir = |pedido| {
        let _ = pedidos.send(pedido);
    };

    match evento {
        MediaControlEvent::Toggle => match estado.fase() {
            Fase::Sonando => audio.pausar(),
            Fase::Pausado => audio.seguir(),
            Fase::Cargando => {}
            Fase::Detenido | Fase::Error => pedir(Pedido::Tocar),
        },
        MediaControlEvent::Play => match estado.fase() {
            Fase::Pausado => audio.seguir(),
            Fase::Detenido | Fase::Error => pedir(Pedido::Tocar),
            Fase::Sonando | Fase::Cargando => {}
        },
        MediaControlEvent::Pause | MediaControlEvent::Stop => {
            if estado.fase() == Fase::Sonando {
                audio.pausar();
            }
        }
        MediaControlEvent::Next => pedir(Pedido::Siguiente),
        MediaControlEvent::Previous => pedir(Pedido::Anterior),
        MediaControlEvent::Seek(direccion) => adelantar(audio, direccion, SALTO),
        MediaControlEvent::SeekBy(direccion, cuanto) => adelantar(audio, direccion, cuanto),
        MediaControlEvent::SetPosition(MediaPosition(posicion)) => {
            if estado.se_puede_adelantar() {
                audio.adelantar(posicion.min(estado.duracion()));
            }
        }
        MediaControlEvent::SetVolume(volumen) => audio.volumen(volumen as f32),
        MediaControlEvent::Raise => pedir(Pedido::Mostrar),
        MediaControlEvent::Quit => pedir(Pedido::Salir),
        MediaControlEvent::OpenUri(_) => {}
    }
}

/// Adelanta o retrocede `cuanto`, sin pasarse del inicio ni del final
fn adelantar(audio: &Audio, direccion: SeekDirection, cuanto: Duration) {
    if !audio
        .estado
        .se_puede_adelantar()
    {
        return;
    }
    let estado = &audio.estado;
    let destino = destino(estado.posicion(), estado.duracion(), direccion, cuanto);
    audio.adelantar(destino);
}

fn destino(
    posicion: Duration,
    duracion: Duration,
    direccion: SeekDirection,
    cuanto: Duration,
) -> Duration {
    match direccion {
        SeekDirection::Forward => (posicion + cuanto).min(duracion),
        SeekDirection::Backward => posicion.saturating_sub(cuanto),
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    const DURACION: Duration = Duration::from_secs(200);

    #[test]
    fn adelantar_no_pasa_del_final() {
        let posicion = Duration::from_secs(195);
        assert_eq!(
            destino(posicion, DURACION, SeekDirection::Forward, SALTO),
            DURACION
        );
    }

    #[test]
    fn retroceder_no_pasa_del_inicio() {
        let posicion = Duration::from_secs(4);
        assert_eq!(
            destino(posicion, DURACION, SeekDirection::Backward, SALTO),
            Duration::ZERO
        );
    }

    #[test]
    fn un_salto_normal() {
        let posicion = Duration::from_secs(60);
        assert_eq!(
            destino(
                posicion,
                DURACION,
                SeekDirection::Forward,
                Duration::from_secs(5)
            ),
            Duration::from_secs(65)
        );
        assert_eq!(
            destino(posicion, DURACION, SeekDirection::Backward, SALTO),
            Duration::from_secs(50)
        );
    }
}
