// Streaming: baja una canción por bloques, con varios pedidos HTTP en paralelo,
// y deja que el decodificador la lea como un archivo mientras va llegando.
//
// Es el mismo diseño que stream.rs de ytm-rs, pero con hilos y Condvar
// (de la biblioteca estándar) en vez de tokio:
// - El archivo se parte en bloques: el primero chico (64 KB) para que suene
//   altiro, y el resto de 256 KB.
// - Unos pocos trabajadores (hilos) piden bloques. Cada uno toma el primer bloque
//   que falte desde donde está leyendo el decodificador: lo que suena (o el punto
//   al que se adelantó) llega primero, y el resto se rellena alrededor.
// - Si el decodificador pide un bloque que todavía no llega, espera.
// - Los archivos grandes (mixes largos) no se guardan enteros, solo una ventana
//   alrededor de donde se lee.
// - Cuando se cierra el lector (otra canción), los trabajadores paran solos.

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use anyhow::{Context as _, ensure};

use crate::red;

// ---- Ajustes (los mismos números que ytm-rs) -----------------------------------

/// Tamaño de cada bloque
const BLOQUE: u64 = 256 * 1024;

/// El primer bloque es más chico: al decodificador le bastan unos cientos de bytes
/// para empezar, y 64 KB ya son varios segundos de audio mientras llega el resto.
const PRIMERO: u64 = 64 * 1024;

/// Cuántos bloques se piden a la vez
const TRABAJADORES: usize = 4;

/// Intentos por bloque antes de rendirse. Cada uno espera un poco más
/// (medio minuto en total): alcanza para aguantar un corte de internet.
const REINTENTOS: u32 = 6;

/// Cuántas veces se pide una URL nueva por canción cuando googlevideo la rechaza
/// (como ytm-rs). Si las nuevas también se rechazan, la canción falla.
const RENOVACIONES: u32 = 2;

/// Una canción preparada (que todavía no suena) baja solo esto: unos 10 s de audio,
/// lo justo para que suene altiro al darle play sin quitarle velocidad a la que suena
const CABEZA: usize = 2;

/// Los archivos más grandes que esto (unos 20 minutos a 256 kbps) no se guardan enteros:
/// solo se mantienen `ADELANTE` bloques hacia adelante (unos 5 minutos) y `ATRAS` hacia
/// atrás de donde se lee. Lo demás se bota, y se vuelve a bajar si se adelanta hasta ahí.
const VENTANA_DESDE: u64 = 40 * 1024 * 1024;
const ADELANTE: usize = 40;
const ATRAS: usize = 8;

// ---- Cuentas de bloques --------------------------------------------------------

/// Primer byte del bloque `bloque`
fn inicio_de(bloque: usize) -> u64 {
    if bloque == 0 {
        0
    } else {
        PRIMERO + (bloque as u64 - 1) * BLOQUE
    }
}

/// En qué bloque cae el byte `byte`
fn bloque_de(byte: u64) -> usize {
    if byte < PRIMERO {
        0
    } else {
        1 + ((byte - PRIMERO) / BLOQUE) as usize
    }
}

/// Cuántos bloques tiene un archivo de `total` bytes
fn cantidad_de_bloques(total: u64) -> usize {
    if total == 0 {
        0
    } else {
        bloque_de(total - 1) + 1
    }
}

// ---- Lo que comparten el lector y los trabajadores -----------------------------

/// Qué le toca hacer a un trabajador
#[derive(Debug, PartialEq, Eq)]
enum Turno {
    /// Bajar este bloque
    Bloque(usize),
    /// Falta algo, pero está fuera de la ventana (o se botó y puede volver
    /// a hacer falta): esperar a que el lector se mueva
    Esperar,
    /// No queda nada para este trabajador: todo llegó o va en camino con otro
    /// (que se encarga de reintentarlo), o la descarga falló o se canceló
    Terminar,
}

/// El estado de la descarga. Siempre se usa con el candado (`Compartido::dentro`).
struct Dentro {
    /// Los bloques que ya llegaron
    bloques: Vec<Option<Arc<[u8]>>>,
    /// Los que algún trabajador está bajando ahora
    en_camino: Vec<bool>,
    /// El último bloque que necesitó el lector: los trabajadores parten de aquí
    quiere: usize,
    /// Cada lector abierto (su número y el último bloque que leyó).
    /// Por ahora hay uno solo por canción, pero así funciona la ventana.
    lectores: Vec<(u64, usize)>,
    /// Se cerró el último lector: parar
    cancelado: bool,
    /// Por qué falló, si falló
    error: Option<String>,
    /// Archivo grande: solo se guarda una ventana (ver `VENTANA_DESDE`)
    con_ventana: bool,
    /// Hasta qué bloque (sin incluirlo) se puede bajar. Una canción preparada
    /// parte en `CABEZA`; al darle play se suelta (ver `Compartido::soltar`).
    limite: usize,
}

impl Dentro {
    fn nuevo(total: u64) -> Self {
        let cantidad = cantidad_de_bloques(total);
        Self {
            bloques: vec![None; cantidad],
            en_camino: vec![false; cantidad],
            quiere: 0,
            lectores: Vec::new(),
            cancelado: false,
            error: None,
            con_ventana: total > VENTANA_DESDE,
            limite: cantidad,
        }
    }

    /// Si el bloque `bloque` debe estar en memoria ahora
    fn en_ventana(&self, bloque: usize) -> bool {
        !self.con_ventana
            || self
                .lectores
                .is_empty()
            || self
                .lectores
                .iter()
                .any(|&(_, leyendo)| bloque + ATRAS >= leyendo && bloque < leyendo + ADELANTE)
    }

    /// Elige el próximo bloque para un trabajador: el primero que falte
    /// desde `quiere` hacia adelante, y después los de antes.
    fn tomar(&mut self) -> Turno {
        if self.cancelado
            || self
                .error
                .is_some()
        {
            return Turno::Terminar;
        }

        let cantidad = self
            .bloques
            .len();
        let desde = self
            .quiere
            .min(cantidad.saturating_sub(1));
        let mut falta_alguno = false;

        for bloque in (desde..cantidad).chain(0..desde) {
            if self.bloques[bloque].is_some() || self.en_camino[bloque] {
                continue;
            }
            falta_alguno = true;
            if bloque < self.limite && self.en_ventana(bloque) {
                self.en_camino[bloque] = true;
                return Turno::Bloque(bloque);
            }
        }

        // Con ventana, los bloques que se botaron pueden hacer falta de nuevo
        if falta_alguno
            || (self.con_ventana
                && !self
                    .lectores
                    .is_empty())
        {
            Turno::Esperar
        } else {
            Turno::Terminar
        }
    }

    /// Guarda un bloque que llegó y, con ventana, bota los que quedaron lejos
    fn guardar(&mut self, bloque: usize, datos: Arc<[u8]>) {
        self.bloques[bloque] = Some(datos);
        self.en_camino[bloque] = false;

        if self.con_ventana
            && !self
                .lectores
                .is_empty()
        {
            for otro in 0..self
                .bloques
                .len()
            {
                if self.bloques[otro].is_some() && !self.en_ventana(otro) {
                    self.bloques[otro] = None;
                }
            }
        }
    }

    /// Un trabajador no alcanzó a bajarlo (se canceló): queda libre para otro
    fn soltar(&mut self, bloque: usize) {
        self.en_camino[bloque] = false;
    }
}

pub struct Compartido {
    dentro: Mutex<Dentro>,
    /// Suena cada vez que algo cambia: llegó un bloque, el lector se movió
    /// o se cerró, o falló. Lo esperan el lector y los trabajadores.
    aviso: Condvar,
    /// Tamaño del archivo en bytes
    pub total: u64,
}

impl Compartido {
    fn nuevo(total: u64) -> Arc<Self> {
        Arc::new(Self {
            dentro: Mutex::new(Dentro::nuevo(total)),
            aviso: Condvar::new(),
            total,
        })
    }

    /// Si ya llegó todo (barato: no copia nada)
    pub fn esta_completo(&self) -> bool {
        self.candado()
            .bloques
            .iter()
            .all(Option::is_some)
    }

    /// El archivo entero, si ya llegó todo (para guardarlo en la caché).
    /// Los archivos grandes con ventana nunca están enteros: esos no se guardan.
    pub fn completo(&self) -> Option<Vec<u8>> {
        let dentro = self.candado();
        let mut archivo = Vec::with_capacity(self.total as usize);
        for bloque in &dentro.bloques {
            archivo.extend_from_slice(bloque.as_ref()?);
        }
        Some(archivo)
    }

    /// La canción preparada empieza a sonar: ya puede bajarse entera
    pub fn soltar(&self) {
        let mut dentro = self.candado();
        dentro.limite = dentro
            .bloques
            .len();
        drop(dentro);
        self.aviso
            .notify_all();
    }

    /// Por qué falló la descarga, si falló
    pub fn error(&self) -> Option<String> {
        self.candado()
            .error
            .clone()
    }

    /// Abre el candado. Si un hilo murió con el candado tomado, sigue igual:
    /// los datos de adentro siguen siendo válidos.
    fn candado(&self) -> MutexGuard<'_, Dentro> {
        self.dentro
            .lock()
            .unwrap_or_else(|envenenado| envenenado.into_inner())
    }

    fn fallar(&self, error: String) {
        log::error!("descarga: {error}");
        self.candado()
            .error = Some(error);
        self.aviso
            .notify_all();
    }
}

// ---- Abrir una canción ---------------------------------------------------------

/// Un lector sobre un archivo que ya está entero en memoria (de la caché):
/// no baja nada ni crea trabajadores
pub fn desde_memoria(archivo: &[u8]) -> Lector {
    let total = archivo.len() as u64;
    let compartido = Compartido::nuevo(total);
    {
        let mut dentro = compartido.candado();
        for bloque in 0..dentro
            .bloques
            .len()
        {
            let desde = inicio_de(bloque) as usize;
            let hasta = inicio_de(bloque + 1).min(total) as usize;
            dentro.bloques[bloque] = Some(archivo[desde..hasta].into());
        }
    }
    Lector::nuevo(compartido)
}

/// Cómo se le piden los pedazos al servidor
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rango {
    /// La cabecera HTTP `Range: bytes=a-b` (responde 206). La entiende casi cualquier servidor.
    Cabecera,
    /// `&range=a-b` al final de la URL (responde 200). Es lo que usa googlevideo.
    Parametro,
}

/// Pide una URL nueva para el mismo audio (en YouTube: otra vuelta a /player)
pub type Renovar = Arc<dyn Fn() -> anyhow::Result<String> + Send + Sync>;

/// De dónde sale el audio
pub struct Fuente {
    pub url: String,
    /// El tamaño en bytes, si ya se sabe (YouTube lo dice en /player).
    /// Si no, se pregunta antes de empezar.
    pub tamano: Option<u64>,
    pub rango: Rango,
    /// El User-Agent con el que hay que pedirlo
    pub agente: &'static str,
    /// Cómo conseguir una URL nueva si el servidor rechaza la que hay (403).
    /// Las URLs de googlevideo caducan, y a veces YouTube las rechaza a mitad de canción.
    pub renovar: Option<Renovar>,
}

impl Fuente {
    /// Un archivo en cualquier servidor que acepte la cabecera `Range`
    pub fn directa(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            tamano: None,
            rango: Rango::Cabecera,
            agente: red::AGENTE,
            renovar: None,
        }
    }
}

/// Empieza a bajar `fuente` y devuelve el lector para el decodificador.
/// Los bloques se piden en segundo plano. `preparar`: es una canción que todavía
/// no suena, y baja solo su cabeza (ver `CABEZA`) hasta que se le da play.
pub fn abrir(fuente: Fuente, preparar: bool) -> anyhow::Result<Lector> {
    let total = match fuente.tamano {
        Some(tamano) => tamano,
        None => medir(&fuente)?,
    };
    let compartido = Compartido::nuevo(total);
    if preparar {
        let mut dentro = compartido.candado();
        dentro.limite = CABEZA.min(
            dentro
                .bloques
                .len(),
        );
    }
    let direccion = Arc::new(Direccion {
        url: Mutex::new((fuente.url, 0)),
        renovar: fuente.renovar,
    });
    let rango = fuente.rango;
    let agente = fuente.agente;

    // El lector se crea antes que los trabajadores, así nunca parten sin nadie leyendo
    let lector = Lector::nuevo(compartido.clone());

    for numero in 0..TRABAJADORES {
        let direccion = direccion.clone();
        let compartido = compartido.clone();
        thread::Builder::new()
            .name(format!("bloques-{numero}"))
            .spawn(move || trabajar(agente, &direccion, rango, &compartido))
            .context("no se pudo crear un hilo de descarga")?;
    }

    log::info!(
        "streaming: {} KB en {} bloques",
        total / 1024,
        cantidad_de_bloques(total)
    );
    Ok(lector)
}

/// Pregunta el tamaño del archivo pidiendo solo su primer byte.
/// De paso confirma que el servidor acepta pedidos por rangos.
fn medir(fuente: &Fuente) -> anyhow::Result<u64> {
    let respuesta = red::cliente()
        .get(&fuente.url)
        .header("User-Agent", fuente.agente)
        .header("Range", "bytes=0-0")
        .call()?;
    ensure!(
        respuesta.status() == 206,
        "el servidor no acepta pedidos por rangos ({})",
        respuesta.status()
    );

    // Viene como "bytes 0-0/6502597": el total va después de la barra
    let rango = respuesta
        .headers()
        .get("Content-Range")
        .and_then(|valor| {
            valor
                .to_str()
                .ok()
        })
        .context("el servidor no dijo el tamaño del archivo")?;
    total_de_content_range(rango).context("no se entendió el tamaño del archivo")
}

/// "bytes 0-0/6502597" → 6502597
fn total_de_content_range(valor: &str) -> Option<u64> {
    let (_, total) = valor.rsplit_once('/')?;
    total
        .trim()
        .parse()
        .ok()
}

// ---- La URL, compartida entre los trabajadores ---------------------------------

/// La URL que usan los trabajadores de una canción, con su versión
/// (0 la original, 1 la primera renovada…), como el `UrlSlot` de ytm-rs
struct Direccion {
    url: Mutex<(String, u32)>,
    renovar: Option<Renovar>,
}

impl Direccion {
    /// La URL actual y su versión
    fn actual(&self) -> (String, u32) {
        self.url
            .lock()
            .unwrap_or_else(|envenenado| envenenado.into_inner())
            .clone()
    }

    /// El servidor rechazó la URL `version`. Si nadie la ha renovado todavía, la renueva
    /// (los demás trabajadores esperan en el candado). `true` si hay una URL nueva para
    /// reintentar; `false` si no se puede o ya se renovó `RENOVACIONES` veces.
    fn renovar(&self, version: u32) -> bool {
        let mut url = self
            .url
            .lock()
            .unwrap_or_else(|envenenado| envenenado.into_inner());
        if url.1 != version {
            // Otro trabajador ya la renovó mientras tanto
            return true;
        }
        let Some(renovar) = &self.renovar else {
            return false;
        };
        if version >= RENOVACIONES {
            return false;
        }
        match renovar() {
            Ok(nueva) => {
                log::warn!("el servidor rechazó la URL (403): se pidió una nueva");
                *url = (nueva, version + 1);
                true
            }
            Err(error) => {
                log::warn!(
                    "no se pudo renovar la URL: {}",
                    red::sin_urls(&format!("{error:#}"))
                );
                false
            }
        }
    }
}

// ---- Trabajadores --------------------------------------------------------------

/// Un hilo que baja bloques hasta que no quede nada (o se cancele).
/// `agente`: el User-Agent con el que hay que pedirle al servidor
fn trabajar(agente: &str, direccion: &Direccion, rango: Rango, compartido: &Compartido) {
    loop {
        // Esperar turno
        let bloque = {
            let mut dentro = compartido.candado();
            loop {
                match dentro.tomar() {
                    Turno::Bloque(bloque) => break bloque,
                    Turno::Terminar => return,
                    Turno::Esperar => {
                        // Con tope de 1 s, por si acaso se pierde un aviso
                        dentro = compartido
                            .aviso
                            .wait_timeout(dentro, Duration::from_secs(1))
                            .unwrap_or_else(|envenenado| envenenado.into_inner())
                            .0;
                    }
                }
            }
        };

        let desde = inicio_de(bloque);
        let hasta = (inicio_de(bloque + 1)).min(compartido.total) - 1;

        // Bajarlo, con reintentos
        let mut intento = 0;
        loop {
            let (url, version) = direccion.actual();
            match pedir_o_simular(agente, &url, version, rango, bloque, desde, hasta) {
                Ok(datos) => {
                    compartido
                        .candado()
                        .guardar(bloque, datos);
                    compartido
                        .aviso
                        .notify_all();
                    break;
                }
                // Rechazada (403): con una URL nueva se sigue donde iba, sin gastar intentos
                Err(error) if es_rechazo(&error) && direccion.renovar(version) => {}
                Err(error) if intento < REINTENTOS && !es_rechazo(&error) => {
                    intento += 1;
                    log::warn!(
                        "bloque {bloque}: {} (intento {intento})",
                        red::sin_urls(&format!("{error:#}"))
                    );
                    thread::sleep(Duration::from_millis(400 * u64::from(intento * intento)));

                    // Si mientras tanto se cerró la canción, no seguir
                    let mut dentro = compartido.candado();
                    if dentro.cancelado {
                        dentro.soltar(bloque);
                        return;
                    }
                }
                Err(error) => {
                    // La falla simulada es solo para la primera canción que la pisa
                    FALLA_EN.store(usize::MAX, Ordering::Relaxed);
                    let renovaciones = direccion
                        .actual()
                        .1;
                    let detalle = if es_rechazo(&error) {
                        format!(" (después de {renovaciones} URL nuevas)")
                    } else {
                        String::new()
                    };
                    compartido.fallar(red::sin_urls(&format!(
                        "bloque {bloque}: {error:#}{detalle}"
                    )));
                    return;
                }
            }
        }
    }
}

/// Si el error es un rechazo del servidor (HTTP 403), de verdad o simulado
fn es_rechazo(error: &anyhow::Error) -> bool {
    error.is::<RechazoSimulado>()
        || matches!(
            error.downcast_ref::<ureq::Error>(),
            Some(ureq::Error::StatusCode(403))
        )
}

// ---- Fallas simuladas, para probar a mano --------------------------------------
//
// Como los YTM_STREAM_FAIL y YTM_STREAM_REFUSE de ytm-rs:
//   YOURUST_FALLA_EN=4     desde el bloque 4 la descarga falla, como si se cortara
//                          internet (solo la primera canción; las siguientes andan)
//   YOURUST_403_EN=4       desde el bloque 4 googlevideo "rechaza" la URL, como hace
//                          YouTube a veces: se pide una nueva y se sigue
//   YOURUST_403_SIEMPRE=1  junto con la anterior, rechaza también las URLs nuevas,
//                          para ver cómo se rinde la canción
// El bloque 0 son los primeros 64 KB; cada uno después son 256 KB (unos 15 s a 128 kbps).

static FALLA_EN: AtomicUsize = AtomicUsize::new(usize::MAX);
static RECHAZO_EN: AtomicUsize = AtomicUsize::new(usize::MAX);
static RECHAZO_SIEMPRE: AtomicBool = AtomicBool::new(false);

/// Lee las variables de las fallas simuladas. Se llama una vez al abrir la app.
pub fn leer_fallas_simuladas() {
    let numero = |nombre: &str| {
        std::env::var(nombre)
            .ok()
            .and_then(|valor| {
                valor
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
    };
    if let Some(bloque) = numero("YOURUST_FALLA_EN") {
        log::warn!("prueba: la primera descarga va a fallar desde el bloque {bloque}");
        FALLA_EN.store(bloque, Ordering::Relaxed);
    }
    if let Some(bloque) = numero("YOURUST_403_EN") {
        log::warn!("prueba: googlevideo va a rechazar la URL desde el bloque {bloque}");
        RECHAZO_EN.store(bloque, Ordering::Relaxed);
    }
    if numero("YOURUST_403_SIEMPRE").is_some_and(|valor| valor != 0) {
        RECHAZO_SIEMPRE.store(true, Ordering::Relaxed);
    }
}

/// Lo que responde googlevideo a un rango que no quiere servir, pero de mentira
#[derive(Debug)]
struct RechazoSimulado;

impl fmt::Display for RechazoSimulado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("http status: 403 (simulado con YOURUST_403_EN)")
    }
}

impl std::error::Error for RechazoSimulado {}

/// Pide el rango, o finge una falla si así lo piden las variables de prueba
fn pedir_o_simular(
    agente: &str,
    url: &str,
    version: u32,
    rango: Rango,
    bloque: usize,
    desde: u64,
    hasta: u64,
) -> anyhow::Result<Arc<[u8]>> {
    if bloque >= FALLA_EN.load(Ordering::Relaxed) {
        anyhow::bail!("se cortó internet (simulado con YOURUST_FALLA_EN)");
    }
    let rechazar = version == 0 || RECHAZO_SIEMPRE.load(Ordering::Relaxed);
    if rechazar && bloque >= RECHAZO_EN.load(Ordering::Relaxed) {
        return Err(anyhow::Error::new(RechazoSimulado));
    }
    pedir_rango(agente, url, rango, desde, hasta)
}

/// Pide los bytes `desde`..=`hasta`
fn pedir_rango(
    agente: &str,
    url: &str,
    rango: Rango,
    desde: u64,
    hasta: u64,
) -> anyhow::Result<Arc<[u8]>> {
    let mut respuesta = match rango {
        Rango::Cabecera => {
            let respuesta = red::cliente()
                .get(url)
                .header("User-Agent", agente)
                .header("Range", format!("bytes={desde}-{hasta}"))
                .call()?;
            ensure!(
                respuesta.status() == 206,
                "el servidor mandó el archivo entero en vez del pedazo"
            );
            respuesta
        }
        Rango::Parametro => red::cliente()
            .get(format!("{url}&range={desde}-{hasta}"))
            .header("User-Agent", agente)
            .call()?,
    };

    let largo = hasta - desde + 1;
    let datos = respuesta
        .body_mut()
        .with_config()
        .limit(largo)
        .read_to_vec()?;
    ensure!(
        datos.len() as u64 == largo,
        "llegó incompleto: {} de {largo} bytes",
        datos.len()
    );
    Ok(datos.into())
}

// ---- Lector --------------------------------------------------------------------

/// Lo que ve el decodificador: un "archivo" que se puede leer y adelantar.
/// Si pide un pedazo que no ha llegado, espera.
pub struct Lector {
    compartido: Arc<Compartido>,
    posicion: u64,
    /// Para distinguirse de otros lectores en `Dentro::lectores`
    numero: u64,
    /// El último bloque que leyó
    bloque: usize,
}

impl Lector {
    /// Un lector más sobre una descarga que ya va. El motor lo usa para abrir un
    /// segundo decodificador (uno que sí puede adelantar) sin bajar todo de nuevo.
    pub fn otro(compartido: &Arc<Compartido>) -> Self {
        Self::nuevo(compartido.clone())
    }

    fn nuevo(compartido: Arc<Compartido>) -> Self {
        static SIGUIENTE: AtomicU64 = AtomicU64::new(0);
        let numero = SIGUIENTE.fetch_add(1, Ordering::Relaxed);

        compartido
            .candado()
            .lectores
            .push((numero, 0));

        Self {
            compartido,
            posicion: 0,
            numero,
            bloque: 0,
        }
    }

    pub fn compartido(&self) -> &Arc<Compartido> {
        &self.compartido
    }

    /// El bloque `bloque`, apenas esté. Error si la descarga falló o se canceló antes.
    fn esperar_bloque(&mut self, bloque: usize) -> io::Result<Arc<[u8]>> {
        let mut dentro = self
            .compartido
            .candado();

        // Avisar a los trabajadores desde dónde se está leyendo
        dentro.quiere = bloque;
        // Una canción preparada baja solo su cabeza, pero si el decodificador
        // necesita algo más para abrirse (por ejemplo el final), se lo deja bajar
        if bloque >= dentro.limite {
            dentro.limite = bloque + 1;
            self.compartido
                .aviso
                .notify_all();
        }
        if bloque != self.bloque {
            self.bloque = bloque;
            let numero = self.numero;
            if let Some(lector) = dentro
                .lectores
                .iter_mut()
                .find(|(otro, _)| *otro == numero)
            {
                lector.1 = bloque;
            }
            // Con ventana, moverse puede destrabar trabajadores que esperaban
            if dentro.con_ventana {
                self.compartido
                    .aviso
                    .notify_all();
            }
        }

        loop {
            if let Some(datos) = &dentro.bloques[bloque] {
                return Ok(datos.clone());
            }
            if let Some(error) = &dentro.error {
                return Err(io::Error::other(error.clone()));
            }
            if dentro.cancelado {
                return Err(io::Error::other("descarga cancelada"));
            }
            dentro = self
                .compartido
                .aviso
                .wait(dentro)
                .unwrap_or_else(|envenenado| envenenado.into_inner());
        }
    }
}

impl Read for Lector {
    fn read(&mut self, destino: &mut [u8]) -> io::Result<usize> {
        if destino.is_empty()
            || self.posicion
                >= self
                    .compartido
                    .total
        {
            return Ok(0);
        }

        let bloque = bloque_de(self.posicion);
        let datos = self.esperar_bloque(bloque)?;

        // Copiar lo que quepa, sin pasarse del final del bloque
        let desde = (self.posicion - inicio_de(bloque)) as usize;
        let cuanto = destino
            .len()
            .min(datos.len() - desde);
        destino[..cuanto].copy_from_slice(&datos[desde..desde + cuanto]);
        self.posicion += cuanto as u64;
        Ok(cuanto)
    }
}

impl Seek for Lector {
    fn seek(&mut self, hacia: SeekFrom) -> io::Result<u64> {
        let total = self
            .compartido
            .total as i64;
        let nueva = match hacia {
            SeekFrom::Start(posicion) => posicion as i64,
            SeekFrom::End(desde_el_final) => total + desde_el_final,
            SeekFrom::Current(desde_aqui) => self.posicion as i64 + desde_aqui,
        };
        if nueva < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "se pidió ir antes del inicio",
            ));
        }
        self.posicion = nueva as u64;
        Ok(self.posicion)
    }
}

impl Drop for Lector {
    fn drop(&mut self) {
        let mut dentro = self
            .compartido
            .candado();
        let numero = self.numero;
        dentro
            .lectores
            .retain(|(otro, _)| *otro != numero);
        // Sin lectores, los trabajadores paran apenas terminen lo que están bajando
        if dentro
            .lectores
            .is_empty()
        {
            dentro.cancelado = true;
        }
        drop(dentro);
        self.compartido
            .aviso
            .notify_all();
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    // -- Cuentas de bloques --

    #[test]
    fn los_bloques_empiezan_donde_corresponde() {
        assert_eq!(inicio_de(0), 0);
        assert_eq!(inicio_de(1), PRIMERO);
        assert_eq!(inicio_de(2), PRIMERO + BLOQUE);
    }

    #[test]
    fn cada_byte_cae_en_su_bloque() {
        assert_eq!(bloque_de(0), 0);
        assert_eq!(bloque_de(PRIMERO - 1), 0);
        assert_eq!(bloque_de(PRIMERO), 1);
        assert_eq!(bloque_de(PRIMERO + BLOQUE), 2);
    }

    #[test]
    fn cantidad_de_bloques_cuenta_el_ultimo_incompleto() {
        assert_eq!(cantidad_de_bloques(0), 0);
        assert_eq!(cantidad_de_bloques(1), 1);
        assert_eq!(cantidad_de_bloques(PRIMERO), 1);
        assert_eq!(cantidad_de_bloques(PRIMERO + 1), 2);
        assert_eq!(cantidad_de_bloques(PRIMERO + BLOQUE + 10), 3);
    }

    #[test]
    fn se_entiende_el_content_range() {
        assert_eq!(total_de_content_range("bytes 0-0/6502597"), Some(6502597));
        assert_eq!(total_de_content_range("bytes 0-0/*"), None);
        assert_eq!(total_de_content_range("cualquier cosa"), None);
    }

    // -- A quién le toca --

    #[test]
    fn los_trabajadores_parten_desde_donde_se_lee() {
        let mut dentro = Dentro::nuevo(PRIMERO + BLOQUE * 5);
        dentro.quiere = 3;

        assert_eq!(dentro.tomar(), Turno::Bloque(3));
        assert_eq!(dentro.tomar(), Turno::Bloque(4));
        assert_eq!(dentro.tomar(), Turno::Bloque(5));
        // Después de llegar al final, vuelve a los de antes
        assert_eq!(dentro.tomar(), Turno::Bloque(0));
    }

    #[test]
    fn con_todo_en_camino_el_que_sobra_se_va() {
        // Cada bloque en camino lo termina (o lo reintenta) su trabajador
        let mut dentro = Dentro::nuevo(PRIMERO + 1);
        assert_eq!(dentro.tomar(), Turno::Bloque(0));
        assert_eq!(dentro.tomar(), Turno::Bloque(1));
        assert_eq!(dentro.tomar(), Turno::Terminar);
    }

    #[test]
    fn fuera_de_la_ventana_hay_que_esperar() {
        let mut dentro = Dentro::nuevo(VENTANA_DESDE * 2);
        dentro
            .lectores
            .push((0, 0));
        // Pedir toda la ventana del lector
        for bloque in 0..ADELANTE {
            assert_eq!(dentro.tomar(), Turno::Bloque(bloque));
        }
        // Lo que sigue está lejos: esperar a que el lector avance
        assert_eq!(dentro.tomar(), Turno::Esperar);
    }

    #[test]
    fn con_todo_bajado_se_termina() {
        let mut dentro = Dentro::nuevo(PRIMERO);
        assert_eq!(dentro.tomar(), Turno::Bloque(0));
        dentro.guardar(0, vec![0; PRIMERO as usize].into());
        assert_eq!(dentro.tomar(), Turno::Terminar);
    }

    #[test]
    fn cancelado_se_termina_aunque_falte() {
        let mut dentro = Dentro::nuevo(PRIMERO * 4);
        dentro.cancelado = true;
        assert_eq!(dentro.tomar(), Turno::Terminar);
    }

    // -- Desde la caché --

    #[test]
    fn un_archivo_en_memoria_se_lee_entero_y_vuelve_igual() {
        let archivo = archivo_de_prueba(PRIMERO + BLOQUE * 3 + 77);
        let mut lector = desde_memoria(&archivo);

        let mut leido = Vec::new();
        lector
            .read_to_end(&mut leido)
            .unwrap();
        assert_eq!(leido, archivo);
        assert_eq!(
            lector
                .compartido()
                .completo(),
            Some(archivo)
        );
    }

    #[test]
    fn a_medio_bajar_no_esta_completo() {
        let compartido = Compartido::nuevo(PRIMERO * 3);
        compartido
            .candado()
            .guardar(0, vec![0; PRIMERO as usize].into());
        assert!(
            compartido
                .completo()
                .is_none()
        );
    }

    // -- Canciones preparadas --

    #[test]
    fn una_preparada_baja_solo_la_cabeza() {
        let mut dentro = Dentro::nuevo(PRIMERO + BLOQUE * 10);
        dentro.limite = CABEZA;
        for bloque in 0..CABEZA {
            assert_eq!(dentro.tomar(), Turno::Bloque(bloque));
        }
        // Lo demás espera a que se le dé play
        assert_eq!(dentro.tomar(), Turno::Esperar);
    }

    #[test]
    fn al_soltarla_baja_el_resto() {
        let compartido = Compartido::nuevo(PRIMERO + BLOQUE * 10);
        compartido
            .candado()
            .limite = CABEZA;
        compartido.soltar();
        let mut dentro = compartido.candado();
        dentro.quiere = 5;
        assert_eq!(dentro.tomar(), Turno::Bloque(5));
    }

    #[test]
    fn si_el_decodificador_necesita_mas_se_lo_deja_bajar() {
        let total = PRIMERO + BLOQUE * 10;
        let compartido = Compartido::nuevo(total);
        compartido
            .candado()
            .limite = CABEZA;
        let mut lector = Lector::nuevo(compartido.clone());

        // El decodificador quiere leer el final: el límite sube hasta ahí
        let hilo = {
            let compartido = compartido.clone();
            thread::spawn(move || {
                // Espera a que el lector pida el último bloque y se lo entrega
                loop {
                    let mut dentro = compartido.candado();
                    if dentro.limite > CABEZA {
                        let ultimo = dentro
                            .bloques
                            .len()
                            - 1;
                        assert_eq!(dentro.tomar(), Turno::Bloque(ultimo));
                        let largo = (total - inicio_de(ultimo)) as usize;
                        dentro.guardar(ultimo, vec![7; largo].into());
                        drop(dentro);
                        compartido
                            .aviso
                            .notify_all();
                        return;
                    }
                    drop(dentro);
                    thread::sleep(Duration::from_millis(5));
                }
            })
        };
        lector
            .seek(SeekFrom::End(-1))
            .unwrap();
        let mut byte = [0u8; 1];
        lector
            .read_exact(&mut byte)
            .unwrap();
        hilo.join()
            .unwrap();
        assert_eq!(byte, [7]);
    }

    // -- URL nueva ante un rechazo --

    fn direccion(renovar: Option<Renovar>) -> Direccion {
        Direccion {
            url: Mutex::new(("https://vieja".into(), 0)),
            renovar,
        }
    }

    #[test]
    fn un_rechazo_pide_una_url_nueva() {
        let direccion = direccion(Some(Arc::new(|| Ok("https://nueva".into()))));
        assert!(direccion.renovar(0));
        assert_eq!(direccion.actual(), ("https://nueva".into(), 1));
    }

    #[test]
    fn si_otro_ya_la_renovo_no_se_pide_de_nuevo() {
        let pedidas = Arc::new(AtomicUsize::new(0));
        let contador = pedidas.clone();
        let direccion = direccion(Some(Arc::new(move || {
            contador.fetch_add(1, Ordering::Relaxed);
            Ok("https://nueva".into())
        })));

        // Dos trabajadores tenían la versión 0: solo el primero la renueva
        assert!(direccion.renovar(0));
        assert!(direccion.renovar(0));
        assert_eq!(pedidas.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn despues_de_dos_renovaciones_se_rinde() {
        let direccion = direccion(Some(Arc::new(|| Ok("https://otra".into()))));
        assert!(direccion.renovar(0));
        assert!(direccion.renovar(1));
        assert!(!direccion.renovar(2));
    }

    #[test]
    fn sin_forma_de_renovar_se_rinde_altiro() {
        assert!(!direccion(None).renovar(0));
    }

    #[test]
    fn se_reconocen_los_rechazos() {
        assert!(es_rechazo(&anyhow::Error::new(RechazoSimulado)));
        assert!(es_rechazo(&anyhow::Error::new(ureq::Error::StatusCode(
            403
        ))));
        assert!(!es_rechazo(&anyhow::Error::new(ureq::Error::StatusCode(
            404
        ))));
        assert!(!es_rechazo(&anyhow::anyhow!("otra cosa")));
    }

    // -- Ventana de los archivos grandes --

    #[test]
    fn los_archivos_chicos_no_tienen_ventana() {
        assert!(!Dentro::nuevo(VENTANA_DESDE).con_ventana);
        assert!(Dentro::nuevo(VENTANA_DESDE + 1).con_ventana);
    }

    #[test]
    fn la_ventana_bota_lo_que_quedo_lejos() {
        let mut dentro = Dentro::nuevo(VENTANA_DESDE * 2);
        // Un lector en el bloque 100
        dentro
            .lectores
            .push((0, 100));

        // El bloque 10 queda muy atrás: no se pide y, si estaba, se bota
        assert!(!dentro.en_ventana(10));
        assert!(dentro.en_ventana(100 - ATRAS));
        assert!(dentro.en_ventana(100 + ADELANTE - 1));
        assert!(!dentro.en_ventana(100 + ADELANTE));

        dentro.bloques[10] = Some(vec![1].into());
        dentro.guardar(100, vec![2].into());
        assert!(dentro.bloques[10].is_none());
        assert!(dentro.bloques[100].is_some());
    }

    // -- El lector --

    /// Un archivo de prueba: el byte n vale n % 251
    fn archivo_de_prueba(total: u64) -> Vec<u8> {
        (0..total)
            .map(|n| (n % 251) as u8)
            .collect()
    }

    /// Hace de trabajador: va entregando los bloques de a poco desde otro hilo
    fn entregar_de_a_poco(compartido: Arc<Compartido>, archivo: Vec<u8>) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let total = archivo.len() as u64;
            for bloque in 0..cantidad_de_bloques(total) {
                thread::sleep(Duration::from_millis(5));
                let desde = inicio_de(bloque) as usize;
                let hasta = inicio_de(bloque + 1).min(total) as usize;
                compartido
                    .candado()
                    .guardar(bloque, archivo[desde..hasta].into());
                compartido
                    .aviso
                    .notify_all();
            }
        })
    }

    #[test]
    fn el_lector_espera_y_lee_todo_en_orden() {
        let total = PRIMERO + BLOQUE * 2 + 123;
        let archivo = archivo_de_prueba(total);
        let compartido = Compartido::nuevo(total);
        let mut lector = Lector::nuevo(compartido.clone());

        let entrega = entregar_de_a_poco(compartido, archivo.clone());
        let mut leido = Vec::new();
        lector
            .read_to_end(&mut leido)
            .unwrap();
        entrega
            .join()
            .unwrap();

        assert_eq!(leido, archivo);
    }

    #[test]
    fn el_lector_puede_adelantar() {
        let total = PRIMERO + BLOQUE * 2;
        let archivo = archivo_de_prueba(total);
        let compartido = Compartido::nuevo(total);
        let mut lector = Lector::nuevo(compartido.clone());
        entregar_de_a_poco(compartido, archivo.clone())
            .join()
            .unwrap();

        // Saltar a la mitad del segundo bloque
        let destino = PRIMERO + BLOQUE + BLOQUE / 2;
        lector
            .seek(SeekFrom::Start(destino))
            .unwrap();
        let mut cuatro = [0u8; 4];
        lector
            .read_exact(&mut cuatro)
            .unwrap();
        assert_eq!(cuatro, archivo[destino as usize..destino as usize + 4]);
    }

    #[test]
    fn si_la_descarga_falla_el_lector_se_entera() {
        let compartido = Compartido::nuevo(PRIMERO * 2);
        let mut lector = Lector::nuevo(compartido.clone());
        compartido.fallar("se cortó internet".into());

        let mut algo = [0u8; 8];
        let error = lector
            .read(&mut algo)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("se cortó internet")
        );
    }

    #[test]
    fn cerrar_el_lector_cancela_la_descarga() {
        let compartido = Compartido::nuevo(PRIMERO * 4);
        let lector = Lector::nuevo(compartido.clone());
        drop(lector);

        assert!(
            compartido
                .candado()
                .cancelado
        );
        assert_eq!(
            compartido
                .candado()
                .tomar(),
            Turno::Terminar
        );
    }
}
