// Limitador de picos: deja que la normalización también SUBA las canciones bajitas.
//
// Al subir una canción, sus picos pasarían del máximo y se saturarían (ese "crack"
// feo). El limitador los mantiene en −1 dB, como el de Spotify y el de ytm-rs
// (src/audio/limiter.rs; esta es la misma idea, escrita a nuestra manera):
// - Mira 2 ms hacia adelante: la salida va con ese retraso, así ya bajó el volumen
//   cuando el pico llega a salir.
// - Después de los picos suelta de a poco, en unos 100 ms.
// - Bajo el techo no cambia nada: a volumen normal, donde la canción subida
//   todavía cabe, nunca actúa.
//
// `Limitado` envuelve lo que suena (una `Pista`): multiplica por la ganancia de la
// normalización y pasa por el limitador. El volumen de la barra va después, en el
// Player, y como nunca pasa de 1 no puede saturar.

use std::collections::VecDeque;
use std::time::Duration;

use rodio::Source;
use rodio::source::SeekError;

/// El techo de los picos: −1 dBFS, dejando espacio para el remuestreo de la tarjeta
const TECHO: f32 = 0.891;

/// Cuánto mira hacia adelante (y cuánto va atrasada la salida)
const MIRADA_MS: u64 = 2;

/// Qué tan rápido suelta cuando ya pasaron los picos
const SOLTAR_MS: f32 = 100.0;

/// Lo más que la normalización sube una canción bajita (como ytm-rs). Más que esto
/// y el limitador estaría aplastándola todo el rato.
pub const SUBIDA_MAXIMA_DB: f32 = 6.0;

// ---- El limitador --------------------------------------------------------------

pub struct Limitador {
    canales: usize,
    /// Los últimos `mirada` cuadros (todas las muestras de un instante, una por canal),
    /// intercalados; el más viejo es el próximo en salir
    retraso: Vec<f32>,
    posicion: usize,
    /// Los picos de los cuadros que están en `retraso`, de mayor a menor desde el más
    /// viejo: el de adelante es el más fuerte que todavía falta por salir
    picos: VecDeque<(u64, f32)>,
    cuadro: u64,
    mirada: u64,
    /// La muestra más fuerte del cuadro que está entrando
    pico_del_cuadro: f32,
    ganancia: f32,
    /// Qué tan rápido baja y qué tan rápido sube la ganancia, por cuadro
    bajar: f32,
    subir: f32,
}

impl Limitador {
    pub fn new(frecuencia: u32, canales: u16) -> Self {
        let canales = usize::from(canales.max(1));
        let mirada = (u64::from(frecuencia) * MIRADA_MS / 1000).max(2);
        // Baja dentro de la mirada: al terminarla, queda menos del 0,3 % del camino
        let bajar = 1.0 - (-6.0 / (mirada - 1) as f32).exp();
        let subir = 1.0 - (-1000.0 / (SOLTAR_MS * frecuencia.max(1) as f32)).exp();
        Self {
            canales,
            retraso: vec![0.0; mirada as usize * canales],
            posicion: 0,
            picos: VecDeque::new(),
            cuadro: 0,
            mirada,
            pico_del_cuadro: 0.0,
            ganancia: 1.0,
            bajar,
            subir,
        }
    }

    /// Entra una muestra (del canal `canal` del cuadro); sale la de hace `MIRADA_MS`
    pub fn procesar(&mut self, muestra: f32, canal: usize) -> f32 {
        let sale = std::mem::replace(&mut self.retraso[self.posicion], muestra);
        self.posicion = (self.posicion + 1)
            % self
                .retraso
                .len();
        self.pico_del_cuadro = self
            .pico_del_cuadro
            .max(muestra.abs());
        if canal + 1 >= self.canales {
            self.terminar_cuadro();
        }
        (sale * self.ganancia).clamp(-1.0, 1.0)
    }

    /// Cuántas muestras quedan adentro por el retraso (hay que sacarlas al final)
    pub fn retenidas(&self) -> usize {
        self.retraso
            .len()
    }

    /// Después de adelantar: lo que estaba en el retraso ya no corresponde
    pub fn vaciar(&mut self) {
        self.retraso
            .fill(0.0);
        self.posicion = 0;
        self.picos
            .clear();
        self.pico_del_cuadro = 0.0;
    }

    fn terminar_cuadro(&mut self) {
        let pico = std::mem::take(&mut self.pico_del_cuadro);
        // Los picos más chicos que este, de antes, ya no importan: este sale después
        while self
            .picos
            .back()
            .is_some_and(|&(_, otro)| otro <= pico)
        {
            self.picos
                .pop_back();
        }
        self.picos
            .push_back((self.cuadro, pico));
        // Los que ya salieron del retraso, fuera
        while self
            .picos
            .front()
            .is_some_and(|&(cuadro, _)| cuadro + self.mirada <= self.cuadro)
        {
            self.picos
                .pop_front();
        }
        self.cuadro += 1;

        let el_mas_fuerte = self
            .picos
            .front()
            .map_or(0.0, |&(_, pico)| pico);
        let quiere = if el_mas_fuerte > TECHO {
            TECHO / el_mas_fuerte
        } else {
            1.0
        };
        let rapidez = if quiere < self.ganancia {
            self.bajar
        } else {
            self.subir
        };
        self.ganancia += (quiere - self.ganancia) * rapidez;
    }
}

// ---- Lo que suena, normalizado y limitado --------------------------------------

/// Envuelve una fuente de audio: la multiplica por `ganancia` y la pasa por el limitador
pub struct Limitado<S> {
    adentro: S,
    ganancia: f32,
    limitador: Limitador,
    canales: usize,
    /// En qué canal va la próxima muestra
    canal: usize,
    /// Cuando `adentro` se acaba, todavía quedan muestras en el retraso
    por_sacar: Option<usize>,
}

impl<S: Source> Limitado<S> {
    pub fn new(adentro: S, ganancia: f32) -> Self {
        let canales = adentro
            .channels()
            .get();
        let frecuencia = adentro
            .sample_rate()
            .get();
        Self {
            adentro,
            ganancia,
            limitador: Limitador::new(frecuencia, canales),
            canales: usize::from(canales),
            canal: 0,
            por_sacar: None,
        }
    }

    fn siguiente_canal(&mut self) -> usize {
        let canal = self.canal;
        self.canal = (self.canal + 1) % self.canales;
        canal
    }
}

impl<S: Source> Iterator for Limitado<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        // Mientras hay audio: entra una muestra, sale la de hace 2 ms
        if self
            .por_sacar
            .is_none()
        {
            match self
                .adentro
                .next()
            {
                Some(muestra) => {
                    let canal = self.siguiente_canal();
                    return Some(
                        self.limitador
                            .procesar(muestra * self.ganancia, canal),
                    );
                }
                None => {
                    self.por_sacar = Some(
                        self.limitador
                            .retenidas(),
                    );
                }
            }
        }

        // Se acabó: sacar lo que quedó en el retraso (entrando silencio)
        let quedan = self
            .por_sacar
            .as_mut()?;
        if *quedan == 0 {
            return None;
        }
        *quedan -= 1;
        let canal = self.siguiente_canal();
        Some(
            self.limitador
                .procesar(0.0, canal),
        )
    }
}

impl<S: Source> Source for Limitado<S> {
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

    fn try_seek(&mut self, posicion: Duration) -> Result<(), SeekError> {
        self.adentro
            .try_seek(posicion)?;
        self.limitador
            .vaciar();
        self.canal = 0;
        self.por_sacar = None;
        Ok(())
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    const FRECUENCIA: u32 = 48_000;

    /// Pasa cuadros estéreo de `onda(i)` por el limitador y devuelve lo que sale
    fn pasar(limitador: &mut Limitador, cuadros: usize, onda: impl Fn(usize) -> f32) -> Vec<f32> {
        (0..cuadros)
            .flat_map(|i| {
                [
                    onda(i),
                    onda(i),
                ]
            })
            .enumerate()
            .map(|(n, muestra)| limitador.procesar(muestra, n % 2))
            .collect()
    }

    /// Un La (440 Hz) de la amplitud pedida
    fn seno(i: usize, amplitud: f32) -> f32 {
        amplitud * (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / FRECUENCIA as f32).sin()
    }

    fn el_pico(muestras: &[f32]) -> f32 {
        muestras
            .iter()
            .fold(0.0, |pico, muestra| pico.max(muestra.abs()))
    }

    #[test]
    fn bajo_el_techo_solo_atrasa() {
        let mut limitador = Limitador::new(FRECUENCIA, 2);
        let sale = pasar(&mut limitador, 4_800, |i| seno(i, 0.8));
        let atraso = 96; // 2 ms a 48 kHz
        for i in 0..4_800 - atraso {
            assert_eq!(sale[(i + atraso) * 2], seno(i, 0.8));
        }
    }

    #[test]
    fn una_cancion_subida_no_pasa_del_techo() {
        let mut limitador = Limitador::new(FRECUENCIA, 2);
        // Una canción al máximo subida 6 dB, y un golpe que sale del silencio
        // (sin más aviso que la mirada hacia adelante)
        let sale = pasar(&mut limitador, 48_000, |i| {
            if i < 24_000 {
                seno(i, 2.0)
            } else if i == 30_000 {
                2.0
            } else {
                0.0
            }
        });
        let pico = el_pico(&sale);
        assert!(pico <= TECHO * 1.01, "pico {pico}");
        // Bajada, no cortada: la parte fuerte sigue saliendo cerca del techo
        assert!(el_pico(&sale[20_000 * 2..21_000 * 2]) > TECHO * 0.95);
    }

    #[test]
    fn suelta_despues_de_los_picos() {
        let mut limitador = Limitador::new(FRECUENCIA, 2);
        pasar(&mut limitador, 4_800, |i| seno(i, 2.0));
        // Medio segundo después, una parte bajita vuelve a salir entera
        let sale = pasar(&mut limitador, 24_000, |i| seno(i, 0.5));
        assert!(el_pico(&sale[20_000 * 2..]) > 0.49);
    }

    /// Una fuente de prueba: `cuadros` cuadros estéreo de un seno
    struct Seno {
        amplitud: f32,
        cuadros: usize,
        n: usize,
    }

    impl Iterator for Seno {
        type Item = f32;

        fn next(&mut self) -> Option<f32> {
            if self.n >= self.cuadros * 2 {
                return None;
            }
            let muestra = seno(self.n / 2, self.amplitud);
            self.n += 1;
            Some(muestra)
        }
    }

    impl Source for Seno {
        fn current_span_len(&self) -> Option<usize> {
            None
        }

        fn channels(&self) -> rodio::ChannelCount {
            std::num::NonZero::new(2).unwrap()
        }

        fn sample_rate(&self) -> rodio::SampleRate {
            std::num::NonZero::new(FRECUENCIA).unwrap()
        }

        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    #[test]
    fn limitado_no_pierde_muestras_al_final() {
        let fuente = Seno {
            amplitud: 0.5,
            cuadros: 1_000,
            n: 0,
        };
        let sale: Vec<f32> = Limitado::new(fuente, 1.0).collect();
        // Lo que entró más lo que se sacó del retraso al final (2 ms de silencio)
        assert_eq!(sale.len(), 1_000 * 2 + 96 * 2);
    }

    #[test]
    fn limitado_sube_y_no_satura() {
        let fuente = Seno {
            amplitud: 0.9,
            cuadros: 24_000,
            n: 0,
        };
        // Subida 6 dB (el doble): sin limitador llegaría a 1,8
        let sale: Vec<f32> = Limitado::new(fuente, 2.0).collect();
        assert!(el_pico(&sale) <= TECHO * 1.01);
    }
}
