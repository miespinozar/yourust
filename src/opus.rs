// Opus en WebM: la itag 251 de YouTube (~130-160 kbps, contra los 128 del AAC).
//
// Symphonia sabe abrir el WebM (la "caja" del audio) pero no trae decodificador de
// Opus, y rodio solo sabe usar lo que trae Symphonia. Así que, igual que ytm-rs,
// Symphonia saca los paquetes del WebM y `rusty-opus` (Rust puro) los decodifica.
//
// A diferencia del AAC en MP4, el WebM de YouTube trae su índice al principio:
// se puede adelantar desde el primer momento, sin el truco del segundo decodificador.
//
// Lo que ytm-rs hace y aquí no (todavía): recortar el silencio del último paquete
// leyendo el `DiscardPadding` del WebM. Son unos milisegundos al final de la canción
// que solo importan para pegar canciones sin pausa (gapless), que no tenemos.

use std::io::{Read, Seek, SeekFrom};
use std::num::NonZero;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, ensure};
use rodio::Source;
use rodio::source::SeekError;
use rusty_opus::OpusDecoder;
use symphonia::core::codecs::CODEC_TYPE_OPUS;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::units::{Time, TimeBase};
use symphonia::default::formats::MkvReader;

use crate::stream::Lector;

/// Opus siempre decodifica a 48 kHz
const FRECUENCIA: u32 = 48_000;

/// El paquete de Opus más largo: 120 ms a 48 kHz, por canal
const MAXIMO_POR_PAQUETE: usize = 5760;

/// Después de un salto, el decodificador necesita unos 80 ms de audio para asentarse
/// (RFC 7845 §4.6): se salta un poco antes y eso se descarta
const PREROLL: Duration = Duration::from_millis(80);

// ---- El lector del streaming, como lo quiere Symphonia -------------------------

/// Symphonia pide saber si se puede adelantar y cuánto mide el archivo
struct Medio {
    lector: Lector,
    largo: u64,
}

impl Read for Medio {
    fn read(&mut self, destino: &mut [u8]) -> std::io::Result<usize> {
        self.lector
            .read(destino)
    }
}

impl Seek for Medio {
    fn seek(&mut self, hacia: SeekFrom) -> std::io::Result<u64> {
        self.lector
            .seek(hacia)
    }
}

impl MediaSource for Medio {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.largo)
    }
}

// ---- El decodificador ----------------------------------------------------------

pub struct Opus {
    /// El que lee el WebM y entrega los paquetes
    webm: Box<dyn FormatReader>,
    pista: u32,
    base_de_tiempo: Option<TimeBase>,
    decodificador: OpusDecoder,
    canales: u16,
    /// Lo último que se decodificó (las muestras de los canales intercaladas)
    muestras: Vec<f32>,
    /// Cuántas de `muestras` ya se entregaron
    entregadas: usize,
    /// Muestras que todavía hay que botar: el "pre-skip" del principio
    /// o lo que sobra antes del punto al que se adelantó
    botar: usize,
    duracion: Option<Duration>,
    /// Ya no quedan paquetes (o se cortó la descarga)
    termino: bool,
}

impl Opus {
    /// Lee la cabecera del WebM y su índice (YouTube pone los dos al principio)
    pub fn new(lector: Lector, duracion: Option<Duration>) -> anyhow::Result<Self> {
        let largo = lector
            .compartido()
            .total;
        let medio = MediaSourceStream::new(Box::new(Medio { lector, largo }), Default::default());
        let webm = MkvReader::try_new(medio, &FormatOptions::default())
            .context("no se pudo abrir el WebM")?;

        let pista = webm
            .tracks()
            .iter()
            .find(|pista| {
                pista
                    .codec_params
                    .codec
                    == CODEC_TYPE_OPUS
            })
            .context("el WebM no trae audio Opus")?;

        // La cabecera de Opus (RFC 7845 §5.1): los canales en el byte 9
        // y el "pre-skip" (muestras a botar al principio) en los bytes 10 y 11
        let cabecera = pista
            .codec_params
            .extra_data
            .as_deref()
            .unwrap_or_default();
        let canales = cabecera
            .get(9)
            .map_or(2, |&canales| u16::from(canales));
        ensure!(
            matches!(canales, 1 | 2),
            "Opus de {canales} canales no está soportado"
        );
        let pre_skip = cabecera
            .get(10..12)
            .map_or(0, |bytes| {
                usize::from(u16::from_le_bytes([
                    bytes[0], bytes[1],
                ]))
            });

        let numero_de_pista = pista.id;
        let base_de_tiempo = pista
            .codec_params
            .time_base;

        Ok(Self {
            webm: Box::new(webm),
            pista: numero_de_pista,
            base_de_tiempo,
            decodificador: nuevo_decodificador(canales)?,
            canales,
            muestras: Vec::new(),
            entregadas: 0,
            botar: pre_skip * usize::from(canales),
            duracion,
            termino: false,
        })
    }

    /// Decodifica el siguiente paquete. `false` si ya no quedan.
    fn rellenar(&mut self) -> bool {
        while !self.termino {
            let paquete = match self
                .webm
                .next_packet()
            {
                Ok(paquete) if paquete.track_id() == self.pista => paquete,
                // Un paquete de otra pista (no debería haber): se salta
                Ok(_) => continue,
                // Se acabó el archivo, o falló la descarga (eso lo avisa el motor)
                Err(_) => {
                    self.termino = true;
                    return false;
                }
            };

            let canales = usize::from(self.canales);
            self.muestras
                .resize(MAXIMO_POR_PAQUETE * canales, 0.0);
            match self
                .decodificador
                .decode(&paquete.data, MAXIMO_POR_PAQUETE, &mut self.muestras)
            {
                Ok(por_canal) => {
                    self.muestras
                        .truncate(por_canal * canales);
                    // Botar lo que corresponda (pre-skip o lo de antes del salto)
                    let botadas = self
                        .botar
                        .min(
                            self.muestras
                                .len(),
                        );
                    self.botar -= botadas;
                    self.entregadas = botadas;
                    if self.entregadas
                        < self
                            .muestras
                            .len()
                    {
                        return true;
                    }
                }
                // Un paquete dañado: se salta en vez de cortar la canción
                Err(error) => log::debug!("opus: paquete dañado: {error:?}"),
            }
        }
        false
    }
}

fn nuevo_decodificador(canales: u16) -> anyhow::Result<OpusDecoder> {
    OpusDecoder::new(FRECUENCIA as i32, usize::from(canales))
        .map_err(|error| anyhow::anyhow!("opus: {error:?}"))
}

impl Iterator for Opus {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.entregadas
            >= self
                .muestras
                .len()
            && !self.rellenar()
        {
            return None;
        }
        self.entregadas += 1;
        Some(self.muestras[self.entregadas - 1])
    }
}

impl Source for Opus {
    /// Un tramo por paquete, como los decodificadores de rodio. Sin un final,
    /// rodio se quedaría con los 48 kHz para lo que venga después.
    fn current_span_len(&self) -> Option<usize> {
        let quedan = self
            .muestras
            .len()
            - self.entregadas;
        Some(quedan.max(usize::from(self.canales)))
    }

    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(self.canales).unwrap_or(NonZero::<u16>::MIN)
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        NonZero::new(FRECUENCIA).unwrap_or(NonZero::<u32>::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        self.duracion
    }

    fn try_seek(&mut self, posicion: Duration) -> Result<(), SeekError> {
        // Saltar un poco antes, para que el decodificador se asiente
        let desde = posicion.saturating_sub(PREROLL);
        let hacia = SeekTo::Time {
            time: Time::from(desde.as_secs_f64()),
            track_id: Some(self.pista),
        };
        let llego = self
            .webm
            .seek(SeekMode::Accurate, hacia)
            .map_err(|error| SeekError::Other(Arc::new(error)))?;

        // El paquete donde cayó empieza en `desde` o antes: botar hasta `posicion`
        let donde = self
            .base_de_tiempo
            .map_or(desde.as_secs_f64(), |base| {
                let tiempo = base.calc_time(llego.actual_ts);
                tiempo.seconds as f64 + tiempo.frac
            });
        let sobra = (posicion.as_secs_f64() - donde).max(0.0);

        // Un decodificador nuevo: nada de antes del salto debe colarse
        if let Ok(decodificador) = nuevo_decodificador(self.canales) {
            self.decodificador = decodificador;
        }
        self.muestras
            .clear();
        self.entregadas = 0;
        self.termino = false;
        self.botar = (sobra * f64::from(FRECUENCIA)) as usize * usize::from(self.canales);
        Ok(())
    }
}
