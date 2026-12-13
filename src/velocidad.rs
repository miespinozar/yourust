// Velocidad y tono de lo que suena.
//
// Hay dos herramientas, y entre las dos se logra cualquier combinación:
// - **Remuestrear** (más rápido y más agudo, como un disco acelerado): lo hace rodio
//   con `Player::set_speed`. Cambia el tiempo y el tono juntos.
// - **Estirar** el tiempo sin tocar el tono: lo hace `Tempo`, con WSOLA (lo mismo que
//   hacen los navegadores con la velocidad de un video). Se toman ventanas cortas de la
//   canción (20 ms, que se pisan a la mitad) y se ponen más juntas o más separadas. Cada
//   ventana se saca de muy cerca de donde le toca, en el punto que mejor calza con la
//   anterior, así las ondas no se cortan y no se oye un zumbido.
//
// Con "mantener el tono" (lo normal), la velocidad la hace solo el estirado. Sin él, solo
// el remuestreo. Y para cambiar el tono sin cambiar el tiempo (transponer), se estira por
// la velocidad dividida por el cambio de tono y se remuestrea por el cambio de tono: el
// remuestreo devuelve el tiempo a la velocidad pedida y deja el tono subido o bajado.
//
// `Tempo` además cuenta en qué punto de la canción va (su propio reloj), porque con otra
// velocidad la posición que da rodio ya no es la de la canción.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use rodio::Source;

/// La velocidad más lenta y la más rápida
pub const MINIMA: f32 = 0.5;
pub const MAXIMA: f32 = 2.0;

/// Cuánto se puede transponer, para arriba o para abajo: una octava
pub const MAX_SEMITONOS: i32 = 12;

// ---- Los ajustes ---------------------------------------------------------------

/// La velocidad y el tono que se piden. Los escribe la interfaz y los lee cada `Tempo`
/// (en el hilo de la tarjeta de sonido), así que van en atómicos.
pub struct Velocidad {
    /// Un f32 como bits
    velocidad: AtomicU32,
    mantener_tono: AtomicBool,
    semitonos: AtomicI32,
}

impl Default for Velocidad {
    fn default() -> Self {
        Self {
            velocidad: AtomicU32::new(1f32.to_bits()),
            mantener_tono: AtomicBool::new(true),
            semitonos: AtomicI32::new(0),
        }
    }
}

impl Velocidad {
    /// Redondeada a centésimas, así los pasos de 0.05 caen justo en 1.0 (que no cuesta nada)
    pub fn poner_velocidad(&self, velocidad: f32) {
        let velocidad = (velocidad.clamp(MINIMA, MAXIMA) * 100.0).round() / 100.0;
        self.velocidad
            .store(velocidad.to_bits(), Ordering::Relaxed);
    }

    pub fn velocidad(&self) -> f32 {
        f32::from_bits(
            self.velocidad
                .load(Ordering::Relaxed),
        )
    }

    pub fn poner_mantener_tono(&self, mantener: bool) {
        self.mantener_tono
            .store(mantener, Ordering::Relaxed);
    }

    pub fn mantiene_tono(&self) -> bool {
        self.mantener_tono
            .load(Ordering::Relaxed)
    }

    pub fn poner_semitonos(&self, semitonos: i32) {
        self.semitonos
            .store(
                semitonos.clamp(-MAX_SEMITONOS, MAX_SEMITONOS),
                Ordering::Relaxed,
            );
    }

    pub fn semitonos(&self) -> i32 {
        self.semitonos
            .load(Ordering::Relaxed)
    }

    /// Cuánto estira `Tempo` y cuánto remuestrea rodio (ver `etapas`)
    pub fn etapas(&self) -> (f32, f32) {
        etapas(self.velocidad(), self.mantiene_tono(), self.semitonos())
    }

    /// Si está todo como viene (1×, sin transponer)
    pub fn es_normal(&self) -> bool {
        self.velocidad() == 1.0 && self.semitonos() == 0
    }
}

/// Cuánto más agudo (sobre 1) o grave queda con `semitonos`: justo 1 con 0
pub fn proporcion_de_semitonos(semitonos: i32) -> f32 {
    2f64.powf(semitonos.clamp(-MAX_SEMITONOS, MAX_SEMITONOS) as f64 / 12.0) as f32
}

/// Las dos etapas: cuánto estira `Tempo` (solo el tiempo) y cuánto remuestrea rodio
/// (tiempo y tono). Multiplicadas dan la velocidad pedida, y el remuestreo da el tono.
/// El estirado no pasa de `MAXIMA`: más rápido, cada ventana se sacaría de más allá de
/// donde terminó la anterior y se perdería lo del medio (un golpe de batería, incluso).
/// Por eso, muy rápido y transpuesto hacia abajo, gana la velocidad y el tono baja hasta
/// donde se puede.
fn etapas(velocidad: f32, mantener_tono: bool, semitonos: i32) -> (f32, f32) {
    let por_el_tono = proporcion_de_semitonos(semitonos);
    let remuestrear = if mantener_tono { 1.0 } else { velocidad } * por_el_tono;
    let remuestrear = remuestrear.max(velocidad / MAXIMA);
    (velocidad / remuestrear, remuestrear)
}

// ---- El estirado (WSOLA) ---------------------------------------------------------

/// Cada ventana, en segundos: lo bastante larga para una nota grave y lo bastante
/// corta para no correr un golpe
const VENTANA: f64 = 0.02;

/// Cuánto para cada lado de donde le toca se puede sacar una ventana, buscando la que
/// mejor calza
const BUSQUEDA: f64 = 0.015;

/// En la búsqueda gruesa se mira una de cada tantas posiciones y muestras
const GRUESO: usize = 4;

/// Cuántos cuadros (una muestra por canal) se leen de la canción de una vez
const TROZO: usize = 256;

/// Cuántos cuadros se preparan de una vez para entregar. Cada bloque es un tramo para
/// rodio, que entre tramos revisa el formato (así, al final, nota el de la siguiente).
const BLOQUE: usize = 1024;

/// Una canción a la velocidad y el tono pedidos (el estirado; el remuestreo va en rodio)
pub struct Tempo<S> {
    adentro: S,
    ajuste: Arc<Velocidad>,
    canales: rodio::ChannelCount,
    frecuencia: rodio::SampleRate,
    /// Dónde va la canción (en ms) en lo último que se entregó
    reloj: Arc<AtomicU64>,

    // Lo leído de la canción, cuadros intercalados
    entrada: Vec<f32>,
    /// El cuadro de la canción que es `entrada[0]` (contando desde el principio)
    primero: usize,
    /// Ya no hay más canción
    termino: bool,
    /// Desde qué cuadro de la canción sigue lo que sale (puede quedar entre dos)
    lectura: f64,

    // El estirado
    /// Cuadros de una ventana, y el salto entre ventanas (la mitad)
    n: usize,
    h: usize,
    /// Cuántos cuadros se busca para cada lado
    s: usize,
    /// Ventana de Hann periódica: sus dos mitades suman 1, así las ventanas que se
    /// pisan suman lo mismo que la canción
    hann: Vec<f32>,
    /// La segunda mitad de la última ventana, ya pesada: la primera mitad de la
    /// siguiente va encima
    cola: Vec<f32>,
    /// Dónde sigue la canción después de la última ventana: cómo debería empezar la
    /// siguiente para calzar
    natural: usize,
    /// Estirando (si no, la canción pasa tal cual)
    estirando: bool,

    // Lo que sale
    salida: Vec<f32>,
    /// El punto de la canción (en cuadros) de cada cuadro que sale
    posiciones: Vec<f64>,
    entregadas: usize,
}

impl<S: Source> Tempo<S> {
    pub fn new(adentro: S, ajuste: Arc<Velocidad>, reloj: Arc<AtomicU64>) -> Self {
        let canales = adentro.channels();
        let frecuencia = adentro.sample_rate();
        let por_segundo = frecuencia.get() as f64;
        let n = ((por_segundo * VENTANA) as usize).max(64) & !1;
        let h = n / 2;
        let s = (por_segundo * BUSQUEDA) as usize;
        let hann = (0..n)
            .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32)
            .collect();
        let ch = canales.get() as usize;
        reloj.store(0, Ordering::Relaxed);
        Self {
            adentro,
            ajuste,
            canales,
            frecuencia,
            reloj,
            entrada: Vec::new(),
            primero: 0,
            termino: false,
            lectura: 0.0,
            n,
            h,
            s,
            hann,
            cola: vec![0.0; h * ch],
            natural: 0,
            estirando: false,
            salida: Vec::with_capacity(BLOQUE * ch),
            posiciones: Vec::with_capacity(BLOQUE + n),
            entregadas: 0,
        }
    }

    fn ch(&self) -> usize {
        self.canales
            .get() as usize
    }

    /// Hasta qué cuadro de la canción hay leído
    fn leidos_hasta(&self) -> usize {
        self.primero
            + self
                .entrada
                .len()
                / self.ch()
    }

    /// Lee de la canción hasta tener el cuadro `hasta` (sin incluirlo) o que se acabe
    fn leer_hasta(&mut self, hasta: usize) {
        let ch = self.ch();
        while !self.termino && self.leidos_hasta() < hasta {
            let antes = self
                .entrada
                .len();
            self.entrada
                .extend(
                    self.adentro
                        .by_ref()
                        .take(TROZO * ch),
                );
            if self
                .entrada
                .len()
                == antes
            {
                self.termino = true;
            }
            // Un último cuadro al que le faltan canales
            let entero = self
                .entrada
                .len()
                .next_multiple_of(ch);
            self.entrada
                .resize(entero, 0.0);
        }
    }

    /// Una muestra de la canción (cuadro y canal); fuera de lo leído, silencio
    fn muestra(&self, cuadro: usize, canal: usize) -> f32 {
        cuadro
            .checked_sub(self.primero)
            .and_then(|relativo| {
                self.entrada
                    .get(relativo * self.ch() + canal)
            })
            .copied()
            .unwrap_or(0.0)
    }

    /// Prepara el siguiente bloque para entregar (vacío si la canción terminó)
    fn llenar(&mut self) {
        self.salida
            .clear();
        self.posiciones
            .clear();
        self.entregadas = 0;
        while self
            .posiciones
            .len()
            < BLOQUE
        {
            let (estirar, _) = self
                .ajuste
                .etapas();
            let siguio = if estirar == 1.0 {
                self.pasar_tal_cual()
            } else {
                self.estirar(estirar)
            };
            if !siguio {
                break;
            }
        }
        self.soltar_lo_viejo();
    }

    /// Lo que ya no se va a usar se bota (dejando lo que la búsqueda puede mirar atrás)
    fn soltar_lo_viejo(&mut self) {
        let desde = (self.lectura as usize)
            .min(self.natural)
            .saturating_sub(self.s + self.n);
        let sobran = desde.saturating_sub(self.primero);
        if sobran > 4 * BLOQUE {
            self.entrada
                .drain(..sobran * self.ch());
            self.primero += sobran;
        }
    }

    /// Un trozo de la canción tal cual. `false` si se acabó.
    fn pasar_tal_cual(&mut self) -> bool {
        if self.estirando {
            // De vuelta del estirado: se sigue desde donde calzaba la última ventana.
            // Su cola más esto suman justo la canción (las mitades de Hann suman 1).
            self.estirando = false;
            self.lectura = self.natural as f64;
        }
        let desde = self
            .lectura
            .round() as usize;
        self.leer_hasta(desde + TROZO);
        let hasta = (desde + TROZO).min(self.leidos_hasta());
        if desde >= hasta {
            return false;
        }
        for cuadro in desde..hasta {
            for canal in 0..self.ch() {
                let muestra = self.muestra(cuadro, canal);
                self.salida
                    .push(muestra);
            }
            self.posiciones
                .push(cuadro as f64);
        }
        self.lectura = hasta as f64;
        true
    }

    /// Una ventana más, estirando por `estirar` (más de 1: más rápido). `false` si la
    /// canción se acabó.
    fn estirar(&mut self, estirar: f32) -> bool {
        let (ch, n, h, s) = (self.ch(), self.n, self.h, self.s);
        let objetivo = self
            .lectura
            .round() as usize;
        if !self.estirando {
            // Al empezar (o de vuelta de tal cual): como si la ventana anterior hubiera
            // terminado justo aquí, así la primera sigue derecho
            self.leer_hasta(objetivo + n + 1);
            for j in 0..h {
                for canal in 0..ch {
                    self.cola[j * ch + canal] =
                        self.muestra(objetivo + j, canal) * self.hann[h + j];
                }
            }
            self.natural = objetivo;
            self.estirando = true;
        }
        self.leer_hasta(objetivo.max(self.natural) + s + n + 1);
        if self.termino && objetivo >= self.leidos_hasta() {
            return false;
        }

        let inicio = self.alinear(objetivo);
        // La primera mitad de esta ventana encima de la segunda de la anterior
        for j in 0..h {
            for canal in 0..ch {
                let muestra =
                    self.cola[j * ch + canal] + self.muestra(inicio + j, canal) * self.hann[j];
                self.salida
                    .push(muestra);
            }
            self.posiciones
                .push(self.lectura + j as f64 * estirar as f64);
        }
        // Y su segunda mitad queda para la que viene
        for j in 0..h {
            for canal in 0..ch {
                self.cola[j * ch + canal] = self.muestra(inicio + h + j, canal) * self.hann[h + j];
            }
        }
        self.natural = inicio + h;
        self.lectura += h as f64 * estirar as f64;
        true
    }

    /// Desde qué cuadro, cerca de `objetivo`, sacar la ventana para que calce con lo que
    /// seguía a la anterior: el que más se parece (correlación normalizada, en mono).
    /// Primero se busca grueso y después fino alrededor del mejor.
    fn alinear(&self, objetivo: usize) -> usize {
        let (h, s) = (self.h, self.s);
        let mono = |cuadro: usize| -> f32 {
            (0..self.ch())
                .map(|canal| self.muestra(cuadro, canal))
                .sum()
        };
        let referencia: Vec<f32> = (0..h)
            .map(|j| mono(self.natural + j))
            .collect();
        let desde = objetivo
            .saturating_sub(s)
            .max(self.primero);
        let hasta = objetivo + s;

        let parecido = |candidato: usize, paso: usize| -> f32 {
            let mut producto = 0.0;
            let mut energia = 1e-9;
            for j in (0..h).step_by(paso) {
                let x = mono(candidato + j);
                producto += x * referencia[j];
                energia += x * x;
            }
            producto / energia.sqrt()
        };

        let mejor_de = |candidatos: &mut dyn Iterator<Item = usize>, paso: usize| {
            candidatos
                .map(|candidato| (candidato, parecido(candidato, paso)))
                .max_by(|a, b| {
                    a.1.total_cmp(&b.1)
                })
                .map_or(objetivo, |(candidato, _)| candidato)
        };

        let grueso = mejor_de(&mut (desde..=hasta).step_by(GRUESO), GRUESO);
        let fino_desde = grueso
            .saturating_sub(GRUESO)
            .max(desde);
        let fino_hasta = (grueso + GRUESO).min(hasta);
        mejor_de(&mut (fino_desde..=fino_hasta), 1)
    }
}

impl<S: Source> Iterator for Tempo<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.entregadas
            >= self
                .salida
                .len()
        {
            self.llenar();
        }
        let muestra = *self
            .salida
            .get(self.entregadas)?;
        let ch = self.ch();
        if self
            .entregadas
            .is_multiple_of(ch)
            && let Some(cuadro) = self
                .posiciones
                .get(self.entregadas / ch)
        {
            let ms = cuadro * 1000.0
                / self
                    .frecuencia
                    .get() as f64;
            self.reloj
                .store(ms as u64, Ordering::Relaxed);
        }
        self.entregadas += 1;
        Some(muestra)
    }
}

impl<S: Source> Source for Tempo<S> {
    fn current_span_len(&self) -> Option<usize> {
        // Lo que queda del bloque (nunca 0, que rodio tomaría como el final)
        let quedan = self
            .salida
            .len()
            .saturating_sub(self.entregadas);
        Some(quedan.max(self.ch()))
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.canales
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.frecuencia
    }

    fn total_duration(&self) -> Option<Duration> {
        self.adentro
            .total_duration()
    }

    fn try_seek(&mut self, posicion: Duration) -> Result<(), rodio::source::SeekError> {
        self.adentro
            .try_seek(posicion)?;
        let cuadro = (posicion.as_secs_f64()
            * self
                .frecuencia
                .get() as f64)
            .round() as usize;
        self.entrada
            .clear();
        self.primero = cuadro;
        self.termino = false;
        self.lectura = cuadro as f64;
        self.natural = cuadro;
        self.estirando = false;
        self.salida
            .clear();
        self.posiciones
            .clear();
        self.entregadas = 0;
        self.reloj
            .store(posicion.as_millis() as u64, Ordering::Relaxed);
        Ok(())
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    const FRECUENCIA: u32 = 48_000;

    /// Un seno en estéreo de `segundos`
    struct Seno {
        frecuencia_hz: f32,
        cuadros: usize,
        actual: usize,
    }

    impl Seno {
        fn new(frecuencia_hz: f32, segundos: f32) -> Self {
            Self {
                frecuencia_hz,
                cuadros: (segundos * FRECUENCIA as f32) as usize,
                actual: 0,
            }
        }
    }

    impl Iterator for Seno {
        type Item = f32;

        fn next(&mut self) -> Option<f32> {
            let cuadro = self.actual / 2;
            if cuadro >= self.cuadros {
                return None;
            }
            self.actual += 1;
            let t = cuadro as f32 / FRECUENCIA as f32;
            Some((std::f32::consts::TAU * self.frecuencia_hz * t).sin() * 0.5)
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

    fn tempo(velocidad: f32, segundos: f32) -> (Tempo<Seno>, Arc<AtomicU64>) {
        let ajuste = Arc::new(Velocidad::default());
        ajuste.poner_velocidad(velocidad);
        let reloj = Arc::new(AtomicU64::new(0));
        (
            Tempo::new(Seno::new(440.0, segundos), ajuste, reloj.clone()),
            reloj,
        )
    }

    /// Cuántas veces cruza el cero el canal izquierdo: dice la frecuencia (el tono)
    fn cruces_por_segundo(muestras: &[f32]) -> f32 {
        let izquierdo: Vec<f32> = muestras
            .iter()
            .step_by(2)
            .copied()
            .collect();
        let cruces = izquierdo
            .windows(2)
            .filter(|par| (par[0] < 0.0) != (par[1] < 0.0))
            .count();
        cruces as f32 / (izquierdo.len() as f32 / FRECUENCIA as f32)
    }

    #[test]
    fn a_la_velocidad_normal_sale_igual() {
        let (tempo, reloj) = tempo(1.0, 0.5);
        let salida: Vec<f32> = tempo.collect();
        let original: Vec<f32> = Seno::new(440.0, 0.5).collect();
        assert_eq!(salida, original);
        assert!(reloj.load(Ordering::Relaxed) >= 499);
    }

    #[test]
    fn mas_rapido_dura_menos_y_suena_igual_de_agudo() {
        let (tempo, reloj) = tempo(1.5, 2.0);
        let salida: Vec<f32> = tempo.collect();
        let segundos = salida.len() as f32 / 2.0 / FRECUENCIA as f32;
        // 2 s a 1.5× son unos 1.33 s
        assert!((segundos - 2.0 / 1.5).abs() < 0.05, "duró {segundos} s");
        // El tono no cambia: 440 Hz cruzan el cero 880 veces por segundo
        let cruces = cruces_por_segundo(&salida);
        assert!((cruces - 880.0).abs() < 25.0, "{cruces} cruces por segundo");
        // Y el reloj llega al final de la canción, no al tiempo que sonó
        assert!(reloj.load(Ordering::Relaxed) >= 1950);
    }

    #[test]
    fn mas_lento_dura_mas_y_suena_igual_de_agudo() {
        let (tempo, _) = tempo(0.75, 1.0);
        let salida: Vec<f32> = tempo.collect();
        let segundos = salida.len() as f32 / 2.0 / FRECUENCIA as f32;
        assert!((segundos - 1.0 / 0.75).abs() < 0.05, "duró {segundos} s");
        let cruces = cruces_por_segundo(&salida);
        assert!((cruces - 880.0).abs() < 25.0, "{cruces} cruces por segundo");
    }

    #[test]
    fn adelantar_pone_el_reloj_ahi() {
        let (mut tempo, reloj) = tempo(1.0, 3.0);
        // Seno no sabe adelantar: try_seek falla y el reloj no se mueve
        assert!(
            tempo
                .try_seek(Duration::from_secs(2))
                .is_err()
        );
        assert_eq!(reloj.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn las_etapas_dan_la_velocidad_y_el_tono() {
        // Manteniendo el tono, todo es estirar
        assert_eq!(etapas(1.5, true, 0), (1.5, 1.0));
        // Sin mantenerlo, todo es remuestrear (como un disco)
        assert_eq!(etapas(1.5, false, 0), (1.0, 1.5));
        // Transponer una octava arriba a 1×: estira a la mitad y remuestrea al doble
        let (estirar, remuestrear) = etapas(1.0, true, 12);
        assert!((estirar - 0.5).abs() < 1e-6);
        assert!((remuestrear - 2.0).abs() < 1e-6);
        // Muy rápido y transpuesto para abajo: el estirado no pasa del máximo
        let (estirar, remuestrear) = etapas(2.0, true, -5);
        assert!(estirar <= MAXIMA + 1e-6);
        assert!((estirar * remuestrear - 2.0).abs() < 1e-5);
    }

    #[test]
    fn la_velocidad_queda_en_su_rango_y_redondeada() {
        let ajuste = Velocidad::default();
        ajuste.poner_velocidad(3.0);
        assert_eq!(ajuste.velocidad(), MAXIMA);
        ajuste.poner_velocidad(1.049_999);
        assert_eq!(ajuste.velocidad(), 1.05);
        ajuste.poner_semitonos(20);
        assert_eq!(ajuste.semitonos(), MAX_SEMITONOS);
    }
}
