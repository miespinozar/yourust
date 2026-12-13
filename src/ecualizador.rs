// Ecualizador de 10 bandas (de 31 Hz a 16 kHz, una octava entre cada una).
//
// Cada banda es un filtro "peaking" (un biquad, con las fórmulas del Audio EQ Cookbook
// de Robert Bristow-Johnson) que sube o baja esa zona hasta 12 dB. Las bandas vecinas
// se pisan un poco, así que si cada filtro llevara justo lo de su barra, la curva se
// pasaría (todas en +6 darían casi +10). Por eso `ajustar` busca, a partir de las barras,
// cuánto lleva cada filtro para que la curva pase por cada barra.
//
// La interfaz escribe las barras en `AjusteEq` (atómicos: el hilo de la tarjeta nunca
// espera un candado) y cada canción pasa por un `Ecualizador`, que lee el ajuste y se
// desliza de a poco hacia lo nuevo, para que mover una barra no haga clic. Con todo en
// 0 dB, las muestras pasan tal cual.

use std::f64::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use rodio::Source;

/// El centro de cada banda, en Hz
pub const BANDAS: [f32; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// Lo más que sube o baja una barra
pub const MAX_DB: f32 = 12.0;

pub type Ganancias = [f32; 10];

/// Curvas listas, banda por banda
pub const PRESETS: [(&str, Ganancias); 10] = [
    ("Plano", [0.0; 10]),
    (
        "Más graves",
        [
            6.0, 5.0, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
    ),
    (
        "Más agudos",
        [
            0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 2.0, 4.0, 5.0, 6.0,
        ],
    ),
    (
        "Voces",
        [
            -2.0, -2.0, -1.0, 0.0, 2.0, 3.0, 3.0, 2.0, 0.0, -1.0,
        ],
    ),
    (
        "Rock",
        [
            4.0, 3.0, 2.0, 0.0, -1.0, -1.0, 1.0, 2.0, 3.0, 4.0,
        ],
    ),
    (
        "Pop",
        [
            -1.0, 1.0, 2.0, 3.0, 2.0, 0.0, -1.0, -1.0, 1.0, 1.0,
        ],
    ),
    (
        "Electrónica",
        [
            5.0, 4.0, 1.0, 0.0, -2.0, 0.0, 1.0, 2.0, 4.0, 5.0,
        ],
    ),
    (
        "Acústica",
        [
            3.0, 3.0, 2.0, 1.0, 1.0, 1.0, 2.0, 3.0, 2.0, 2.0,
        ],
    ),
    (
        "Clásica",
        [
            3.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, 1.0, 2.0, 3.0,
        ],
    ),
    // Más bajito, el oído pierde primero los graves y los agudos: esto los devuelve
    (
        "De noche",
        [
            5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 4.0,
        ],
    ),
];

/// Qué preset son estas barras, si son uno
pub fn nombre_del_preset(barras: &Ganancias) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|(_, ganancias)| ganancias == barras)
        .map(|(nombre, _)| *nombre)
}

/// El ancho de cada banda (~1.4 octavas). Más angosto, la curva ondula entre barras;
/// más ancho, no puede subir y bajar entre vecinas.
const Q: f64 = 1.0;

/// La frecuencia con que se calcula `ajustar` (las bandas de la tarjeta se calculan
/// con la suya, pero lo que lleva cada filtro casi no cambia entre 44.1 y 48 kHz)
const FRECUENCIA_DE_AJUSTE: f64 = 48_000.0;

// ---- Lo que comparten la interfaz y el audio ---------------------------------------

/// Las barras que se piden y lo que lleva cada filtro para lograrlas
#[derive(Default)]
pub struct AjusteEq {
    /// Lo que se ve en las barras (f32 como bits)
    barras: [AtomicU32; 10],
    /// Lo que lleva cada filtro (ver `ajustar`), f32 como bits
    filtros: [AtomicU32; 10],
    /// Sube con cada cambio, para que cada `Ecualizador` sepa que hay algo nuevo
    version: AtomicU64,
}

impl AjusteEq {
    pub fn barras(&self) -> Ganancias {
        std::array::from_fn(|banda| f32::from_bits(self.barras[banda].load(Ordering::Relaxed)))
    }

    /// Pone todas las barras (un preset, o lo guardado)
    pub fn poner(&self, barras: Ganancias) {
        let barras = barras.map(|db| db.clamp(-MAX_DB, MAX_DB));
        let filtros = ajustar(&barras, FRECUENCIA_DE_AJUSTE);
        for banda in 0..10 {
            self.barras[banda].store(barras[banda].to_bits(), Ordering::Relaxed);
            self.filtros[banda].store(filtros[banda].to_bits(), Ordering::Relaxed);
        }
        self.version
            .fetch_add(1, Ordering::Release);
    }

    /// Mueve una barra
    pub fn poner_banda(&self, banda: usize, db: f32) {
        let mut barras = self.barras();
        if let Some(barra) = barras.get_mut(banda) {
            // De a medio dB, así es fácil dejarla justo en 0
            *barra = (db * 2.0).round() / 2.0;
            self.poner(barras);
        }
    }

    fn filtros(&self) -> Ganancias {
        std::array::from_fn(|banda| f32::from_bits(self.filtros[banda].load(Ordering::Relaxed)))
    }
}

// ---- Los filtros -------------------------------------------------------------------

/// Los coeficientes de un biquad, ya divididos por a0
#[derive(Clone, Copy, Debug, PartialEq)]
struct Coeficientes {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

const NEUTRO: Coeficientes = Coeficientes {
    b0: 1.0,
    b1: 0.0,
    b2: 0.0,
    a1: 0.0,
    a2: 0.0,
};

/// Cuántas bandas caben a esta frecuencia: una sobre 0.45 de ella se volvería inestable
fn bandas_que_caben(frecuencia: f64) -> usize {
    BANDAS
        .iter()
        .filter(|centro| (**centro as f64) < frecuencia * 0.45)
        .count()
}

/// El filtro peaking de la banda `banda` con `db` (Audio EQ Cookbook). Con 0 dB arriba
/// y abajo se cancelan y deja pasar todo igual.
fn disenar(banda: usize, db: f32, frecuencia: f64) -> Coeficientes {
    if banda >= bandas_que_caben(frecuencia) {
        return NEUTRO;
    }
    let a = 10f64.powf(db as f64 / 40.0);
    let w0 = 2.0 * PI * BANDAS[banda] as f64 / frecuencia;
    let (seno, coseno) = w0.sin_cos();
    // La forma con el ancho en octavas: ensancha las bandas de arriba, que si no
    // quedan apretadas y dejan un hoyo entre 8 y 16 kHz
    let alfa = seno
        * ((2.0 * Q)
            .recip()
            .asinh()
            * w0
            / seno)
            .sinh();
    let a0 = 1.0 + alfa / a;
    Coeficientes {
        b0: (1.0 + alfa * a) / a0,
        b1: -2.0 * coseno / a0,
        b2: (1.0 - alfa * a) / a0,
        a1: -2.0 * coseno / a0,
        a2: (1.0 - alfa / a) / a0,
    }
}

impl Coeficientes {
    /// Cuánto sube o baja (en dB) a `hz`: |H|² con la fórmula que no pierde precisión en
    /// los graves (del mismo cookbook)
    fn db_en(&self, hz: f64, frecuencia: f64) -> f64 {
        let s = (PI * hz / frecuencia).sin();
        let phi = 4.0 * s * s;
        let mitad = |b0: f64, b1: f64, b2: f64| {
            (b0 + b1 + b2).powi(2) - phi * (b0 * b1 + b1 * b2 + 4.0 * b0 * b2) + phi * phi * b0 * b2
        };
        10.0 * (mitad(self.b0, self.b1, self.b2) / mitad(1.0, self.a1, self.a2)).log10()
    }
}

/// La curva de todos los filtros juntos a `hz`, en dB
fn curva_db(filtros: &Ganancias, hz: f64, frecuencia: f64) -> f64 {
    (0..10)
        .map(|banda| disenar(banda, filtros[banda], frecuencia).db_en(hz, frecuencia))
        .sum()
}

/// Cuánto lleva cada filtro para que la curva pase por cada barra. Se parte con las
/// barras y se corrige varias veces: donde la curva se pasa, ese filtro baja; donde no
/// llega, sube (cada vez la mitad de lo que falta, para que no oscile entre vecinas).
pub fn ajustar(barras: &Ganancias, frecuencia: f64) -> Ganancias {
    if barras
        .iter()
        .all(|db| *db == 0.0)
    {
        return [0.0; 10];
    }
    let caben = bandas_que_caben(frecuencia);
    let mut filtros = *barras;
    // Un salto fuerte (−12 entre dos +12) puede pedirle a un filtro bastante más
    let tope = 3.0 * MAX_DB;
    for _ in 0..40 {
        let curva: Vec<f64> = (0..caben)
            .map(|banda| curva_db(&filtros, BANDAS[banda] as f64, frecuencia))
            .collect();
        for banda in 0..caben {
            let falta = barras[banda] as f64 - curva[banda];
            filtros[banda] = (filtros[banda] + (falta * 0.5) as f32).clamp(-tope, tope);
        }
    }
    filtros
}

// ---- En el camino del audio --------------------------------------------------------

/// Cada cuántos cuadros se revisa si cambió el ajuste y se avanza el deslizamiento
const CADA: usize = 64;

/// Cuánto se mueve un filtro en cada paso de `CADA` cuadros: 12 dB en ~20 ms a 48 kHz
const PASO_DB: f32 = 0.8;

/// Una canción pasando por el ecualizador
pub struct Ecualizador<S> {
    adentro: S,
    ajuste: Arc<AjusteEq>,
    frecuencia: f64,
    canales: usize,
    /// La versión del ajuste que se leyó por última vez
    version: u64,
    /// Lo que se quiere llegar a tener en cada filtro, y lo que tiene ahora
    objetivo: Ganancias,
    ahora: Ganancias,
    coeficientes: [Coeficientes; 10],
    /// Lo que recuerda cada filtro (x1, x2, y1, y2) por canal
    memoria: Vec<[[f64; 4]; 10]>,
    /// Todos los filtros en 0: las muestras pasan tal cual
    neutro: bool,
    /// Qué canal toca, y cuántos cuadros van desde la última revisión
    canal: usize,
    cuadros: usize,
}

impl<S: Source> Ecualizador<S> {
    pub fn new(adentro: S, ajuste: Arc<AjusteEq>) -> Self {
        let frecuencia = adentro
            .sample_rate()
            .get() as f64;
        let canales = adentro
            .channels()
            .get() as usize;
        let version = ajuste
            .version
            .load(Ordering::Acquire);
        let objetivo = ajuste.filtros();
        let coeficientes = std::array::from_fn(|banda| disenar(banda, objetivo[banda], frecuencia));
        Self {
            adentro,
            ajuste,
            frecuencia,
            canales,
            version,
            objetivo,
            // Una canción nueva parte ya con el ajuste puesto, sin deslizarse
            ahora: objetivo,
            coeficientes,
            memoria: vec![[[0.0; 4]; 10]; canales.max(1)],
            neutro: objetivo
                .iter()
                .all(|db| *db == 0.0),
            canal: 0,
            cuadros: 0,
        }
    }

    /// Lee si cambió el ajuste y acerca los filtros un paso hacia él
    fn revisar(&mut self) {
        let version = self
            .ajuste
            .version
            .load(Ordering::Acquire);
        if version != self.version {
            self.version = version;
            self.objetivo = self
                .ajuste
                .filtros();
        }
        if self.ahora == self.objetivo {
            return;
        }
        for banda in 0..10 {
            let falta = self.objetivo[banda] - self.ahora[banda];
            self.ahora[banda] += falta.clamp(-PASO_DB, PASO_DB);
            self.coeficientes[banda] = disenar(banda, self.ahora[banda], self.frecuencia);
        }
        self.neutro = self
            .ahora
            .iter()
            .all(|db| *db == 0.0);
    }

    fn filtrar(&mut self, muestra: f32) -> f32 {
        let memoria = &mut self.memoria[self.canal];
        let mut x = muestra as f64;
        for (banda, c) in self
            .coeficientes
            .iter()
            .enumerate()
        {
            let [
                x1,
                x2,
                y1,
                y2,
            ] = memoria[banda];
            let y = c.b0 * x + c.b1 * x1 + c.b2 * x2 - c.a1 * y1 - c.a2 * y2;
            memoria[banda] = [
                x, x1, y, y1,
            ];
            x = y;
        }
        x as f32
    }
}

impl<S: Source> Iterator for Ecualizador<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let muestra = self
            .adentro
            .next()?;
        if self.canal == 0 {
            self.cuadros += 1;
            if self.cuadros >= CADA {
                self.cuadros = 0;
                self.revisar();
            }
        }
        let salida = if self.neutro {
            // Igual se deja la memoria al día, para entrar sin un salto si se prende
            self.filtrar(muestra);
            muestra
        } else {
            self.filtrar(muestra)
        };
        self.canal = (self.canal + 1) % self.canales;
        Some(salida)
    }
}

impl<S: Source> Source for Ecualizador<S> {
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
            .try_seek(posicion)?;
        // Lo de antes del salto ya no tiene que ver: los filtros parten de cero
        self.memoria
            .fill([[0.0; 4]; 10]);
        self.canal = 0;
        Ok(())
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn en_cero_un_filtro_deja_todo_igual() {
        let plano = disenar(5, 0.0, 48_000.0);
        for hz in [
            50.0, 1000.0, 10_000.0,
        ] {
            assert!(
                plano
                    .db_en(hz, 48_000.0)
                    .abs()
                    < 1e-9
            );
        }
    }

    #[test]
    fn un_filtro_sube_su_banda() {
        let filtro = disenar(5, 6.0, 48_000.0);
        assert!((filtro.db_en(1000.0, 48_000.0) - 6.0).abs() < 0.01);
        // Lejos de su banda casi no hace nada
        assert!(
            filtro
                .db_en(31.25, 48_000.0)
                .abs()
                < 0.5
        );
    }

    #[test]
    fn la_curva_pasa_por_las_barras() {
        for (nombre, barras) in PRESETS {
            let filtros = ajustar(&barras, 48_000.0);
            for banda in 0..10 {
                let curva = curva_db(&filtros, BANDAS[banda] as f64, 48_000.0);
                assert!(
                    (curva - barras[banda] as f64).abs() < 0.5,
                    "{nombre}, banda {banda}: {curva:.2} en vez de {}",
                    barras[banda]
                );
            }
        }
    }

    #[test]
    fn sin_ajustar_todas_en_6_se_pasarian() {
        let todas = [6.0; 10];
        let curva = curva_db(&todas, 1000.0, 48_000.0);
        assert!(curva > 8.0, "{curva}");
        let ajustadas = ajustar(&todas, 48_000.0);
        assert!((curva_db(&ajustadas, 1000.0, 48_000.0) - 6.0).abs() < 0.5);
    }

    #[test]
    fn a_frecuencias_bajas_no_se_usan_las_bandas_que_no_caben() {
        // A 22.05 kHz, 16 kHz pasa de 0.45 de la frecuencia: queda neutra
        assert_eq!(bandas_que_caben(22_050.0), 9);
        assert_eq!(disenar(9, 6.0, 22_050.0), NEUTRO);
    }

    #[test]
    fn los_presets_se_reconocen() {
        assert_eq!(nombre_del_preset(&[0.0; 10]), Some("Plano"));
        assert_eq!(nombre_del_preset(&[1.0; 10]), None);
    }

    #[test]
    fn las_barras_quedan_en_su_rango_y_de_a_medio_db() {
        let ajuste = AjusteEq::default();
        ajuste.poner_banda(3, 20.0);
        assert_eq!(ajuste.barras()[3], MAX_DB);
        ajuste.poner_banda(3, 2.3);
        assert_eq!(ajuste.barras()[3], 2.5);
    }
}
