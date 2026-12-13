// Los temas: todos los colores de la app salen de aquí, y también un poco de su forma.
//
// Cada tema define lo esencial (ver `Base`): su fondo, su texto, su acento, si es claro u
// oscuro, y su estilo: cómo es el fondo de "Ahora suena", qué tan redondas son las
// portadas y tarjetas, y el tamaño y la alineación de la letra. El resto de los colores
// (superficies, bordes, el texto suave, el texto sobre el acento…) sale de mezclar esos
// tres, así cualquier tema queda parejo y uno nuevo se arma en una línea.
//
// Encima del tema se puede poner:
// - un acento propio (cualquier color), o el de la portada que suena (temas "Camaleón")
// - una fuente propia (cualquiera de las instaladas) y otro efecto para la letra
// - el zoom de toda la app (ver `z`)
// - un tema propio desde un archivo (`~/.config/yourust/tema.json`), que pueden escribir
//   herramientas como pywal o wallust con los colores del fondo de pantalla
//
// Los botones de la ventana (azul, amarillo y rojo, los de Nimbo) no cambian con el tema.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{OnceLock, RwLock};

use gpui::{Pixels, Rgba, px, rgb};
use serde_json::Value;

// ---- Cómo es un tema -------------------------------------------------------------

/// El fondo de "Ahora suena" (y del mini reproductor)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FondoAhoraSuena {
    /// Los colores de la portada en un degradado que gira despacio
    Animado,
    /// Los colores de la portada en un degradado quieto
    Degradado,
    /// La portada misma, grande y oscurecida (o aclarada) detrás de todo
    Portada,
    /// El fondo del tema, sin más
    Liso,
}

/// El tamaño de la letra en "Ahora suena"
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TamanoLetra {
    Normal,
    Grande,
    Enorme,
}

/// Cómo se ve la letra de "Ahora suena"
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EfectoLetra {
    /// La que suena en el acento y las demás apagadas, todas del mismo tamaño
    Simple,
    /// Las demás se apagan y se achican de a poco según lo lejos que están de la que
    /// suena, como si se alejaran
    Profundidad,
    /// La que suena más grande y con un halo del acento detrás
    Brillo,
}

impl EfectoLetra {
    pub const TODOS: [EfectoLetra; 3] = [
        EfectoLetra::Simple,
        EfectoLetra::Profundidad,
        EfectoLetra::Brillo,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            EfectoLetra::Simple => "Simple",
            EfectoLetra::Profundidad => "Profundidad",
            EfectoLetra::Brillo => "Brillo",
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            EfectoLetra::Simple => "simple",
            EfectoLetra::Profundidad => "profundidad",
            EfectoLetra::Brillo => "brillo",
        }
    }

    pub fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS
            .into_iter()
            .find(|efecto| efecto.clave() == clave)
    }
}

/// Todos los colores que usa la app (como 0xRRGGBB)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colores {
    pub fondo: u32,
    pub fondo_barras: u32,
    pub superficie: u32,
    pub superficie_hover: u32,
    pub texto: u32,
    pub texto_suave: u32,
    pub borde: u32,
    pub acento: u32,
    pub sobre_acento: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tema {
    /// Cómo se guarda en los ajustes
    pub clave: String,
    pub nombre: String,
    pub claro: bool,
    pub colores: Colores,
    /// El acento sale de la portada que suena (si hay una)
    pub acento_de_portada: bool,
    pub fondo_ahora_suena: FondoAhoraSuena,
    /// Cuánto se redondean portadas y tarjetas, en píxeles (0: cuadradas)
    pub redondeo: f32,
    pub letra: TamanoLetra,
    pub letra_al_centro: bool,
    pub efecto_letra: EfectoLetra,
    /// Su fuente, si trae una (si no está instalada, queda la de siempre)
    pub fuente: Option<String>,
}

/// Lo que define un tema de los que vienen con la app
struct Base {
    clave: &'static str,
    nombre: &'static str,
    claro: bool,
    fondo: u32,
    texto: u32,
    acento: u32,
    acento_de_portada: bool,
    fondo_ahora_suena: FondoAhoraSuena,
    redondeo: f32,
    letra: TamanoLetra,
    letra_al_centro: bool,
    efecto_letra: EfectoLetra,
    fuente: Option<&'static str>,
}

impl Base {
    /// Un tema oscuro con el estilo de siempre: se cambia lo que haga falta
    const fn oscuro(
        clave: &'static str,
        nombre: &'static str,
        fondo: u32,
        texto: u32,
        acento: u32,
    ) -> Self {
        Self {
            clave,
            nombre,
            claro: false,
            fondo,
            texto,
            acento,
            acento_de_portada: false,
            fondo_ahora_suena: FondoAhoraSuena::Animado,
            redondeo: 8.0,
            letra: TamanoLetra::Normal,
            letra_al_centro: false,
            efecto_letra: EfectoLetra::Simple,
            fuente: None,
        }
    }

    const fn claro(
        clave: &'static str,
        nombre: &'static str,
        fondo: u32,
        texto: u32,
        acento: u32,
    ) -> Self {
        Self {
            claro: true,
            ..Self::oscuro(clave, nombre, fondo, texto, acento)
        }
    }

    const fn fondo(self, fondo_ahora_suena: FondoAhoraSuena) -> Self {
        Self {
            fondo_ahora_suena,
            ..self
        }
    }

    const fn redondeo(self, redondeo: f32) -> Self {
        Self { redondeo, ..self }
    }

    const fn letra(self, letra: TamanoLetra, al_centro: bool) -> Self {
        Self {
            letra,
            letra_al_centro: al_centro,
            ..self
        }
    }

    const fn efecto(self, efecto_letra: EfectoLetra) -> Self {
        Self {
            efecto_letra,
            ..self
        }
    }

    const fn fuente(self, fuente: &'static str) -> Self {
        Self {
            fuente: Some(fuente),
            ..self
        }
    }

    const fn acento_de_portada(self) -> Self {
        Self {
            acento_de_portada: true,
            ..self
        }
    }

    fn tema(&self) -> Tema {
        Tema {
            clave: self
                .clave
                .to_owned(),
            nombre: self
                .nombre
                .to_owned(),
            claro: self.claro,
            colores: derivar(self.fondo, self.texto, self.acento),
            acento_de_portada: self.acento_de_portada,
            fondo_ahora_suena: self.fondo_ahora_suena,
            redondeo: self.redondeo,
            letra: self.letra,
            letra_al_centro: self.letra_al_centro,
            efecto_letra: self.efecto_letra,
            fuente: self
                .fuente
                .map(str::to_owned),
        }
    }
}

use EfectoLetra::{Brillo, Profundidad};
use FondoAhoraSuena::{Animado, Degradado, Liso, Portada};
use TamanoLetra::{Enorme, Grande};

/// Los temas que vienen con la app (el primero es el de siempre)
const BASES: [Base; 30] = [
    // ---- Oscuros ----
    Base::oscuro("oscuro", "Oscuro", 0x030303, 0xffffff, 0xff4e45),
    Base::oscuro("medianoche", "Medianoche", 0x000000, 0xffffff, 0xff4e45).fondo(Liso),
    Base::oscuro("teto", "Teto", 0x0e060a, 0xf6e9ee, 0xe0223f),
    Base::oscuro("camaleon", "Camaleón", 0x080808, 0xffffff, 0xff4e45)
        .acento_de_portada()
        .efecto(Profundidad),
    Base::oscuro("escenario", "Escenario", 0x000000, 0xffffff, 0xfacc15)
        .fondo(Portada)
        .letra(Enorme, true)
        .efecto(Brillo),
    Base::oscuro("grafito", "Grafito", 0x18181b, 0xe4e4e7, 0xa1a1aa)
        .fondo(Liso)
        .redondeo(4.0),
    Base::oscuro("oceano", "Océano", 0x06141f, 0xe0f2fe, 0x38bdf8)
        .fondo(Degradado)
        .efecto(Profundidad),
    Base::oscuro("bosque", "Bosque", 0x07140d, 0xe3f5e9, 0x4ade80).fondo(Degradado),
    Base::oscuro("atardecer", "Atardecer", 0x1a0b0b, 0xffe8d6, 0xfb923c),
    Base::oscuro("lavanda", "Lavanda", 0x120e1f, 0xede9fe, 0xa78bfa)
        .fondo(Degradado)
        .redondeo(16.0)
        .efecto(Profundidad),
    Base::oscuro("neon", "Neón", 0x05030a, 0xf5f3ff, 0xff2bd6)
        .redondeo(0.0)
        .letra(Grande, false)
        .efecto(Brillo),
    Base::oscuro("cobre", "Cobre", 0x140d08, 0xf5e6d8, 0xd97706),
    Base::oscuro("menta", "Menta", 0x061413, 0xe6fffa, 0x2dd4bf).redondeo(12.0),
    Base::oscuro("sakura", "Sakura", 0x1a0d12, 0xffe4ec, 0xf472b6)
        .redondeo(16.0)
        .letra(Grande, true)
        .efecto(Profundidad)
        .fuente("Comfortaa"),
    Base::oscuro("vino", "Vino", 0x15060a, 0xf3e4e8, 0xbe123c).fondo(Portada),
    Base::oscuro("cafe", "Café", 0x16110d, 0xefe6dc, 0xc08552)
        .fondo(Portada)
        .redondeo(4.0),
    Base::oscuro("escarcha", "Escarcha", 0x2e3440, 0xeceff4, 0x88c0d0)
        .fondo(Liso)
        .redondeo(6.0),
    Base::oscuro("vampiro", "Vampiro", 0x282a36, 0xf8f8f2, 0xbd93f9).fondo(Degradado),
    Base::oscuro("retro", "Retro", 0x282828, 0xebdbb2, 0xfabd2f)
        .fondo(Liso)
        .redondeo(0.0)
        .fuente("Hack"),
    Base::oscuro("tinta", "Tinta", 0x0b1020, 0xdbe4ff, 0x6366f1),
    Base::oscuro("ambar", "Ámbar", 0x0c0a05, 0xfff7e0, 0xf59e0b)
        .fondo(Portada)
        .letra(Grande, true)
        .efecto(Brillo),
    Base::oscuro("hielo", "Hielo", 0x0a1016, 0xe8f4ff, 0x7dd3fc).redondeo(14.0),
    Base::oscuro("rubi", "Rubí", 0x120508, 0xffe9ec, 0xef4444),
    Base::oscuro("minimal", "Minimal", 0x0a0a0a, 0xfafafa, 0xfafafa)
        .fondo(Liso)
        .redondeo(0.0),
    Base::oscuro("aurora", "Aurora", 0x050b14, 0xe6fbff, 0x34d399)
        .acento_de_portada()
        .letra(Grande, true)
        .efecto(Brillo),
    // ---- Claros ----
    Base::claro("claro", "Claro", 0xffffff, 0x0f0f0f, 0xe3241b),
    Base::claro("papel", "Papel", 0xf6f1e7, 0x2b2520, 0xb45309)
        .fondo(Liso)
        .redondeo(4.0)
        .fuente("Noto Serif"),
    Base::claro("nube", "Nube", 0xf1f5f9, 0x0f172a, 0x2563eb).fondo(Degradado),
    Base::claro("pastel", "Pastel", 0xfdf2f8, 0x3b0a2a, 0xdb2777)
        .redondeo(16.0)
        .fuente("Comfortaa"),
    Base::claro("hoja", "Hoja", 0xf0fdf4, 0x052e16, 0x16a34a).fondo(Degradado),
];

/// El tema que se usa si el guardado ya no existe
pub const POR_DEFECTO: &str = "oscuro";

/// La clave del tema propio (el del archivo)
pub const PROPIO: &str = "propio";

// ---- Mezclar colores ---------------------------------------------------------------

/// Un color entre `a` y `b`: `cuanto` 0 es `a`, 1 es `b`
pub fn mezclar(a: u32, b: u32, cuanto: f32) -> u32 {
    let canal = |color: u32, corrimiento: u32| ((color >> corrimiento) & 0xff) as f32;
    let uno = |corrimiento| {
        let mezcla = canal(a, corrimiento) * (1.0 - cuanto) + canal(b, corrimiento) * cuanto;
        (mezcla
            .round()
            .clamp(0.0, 255.0) as u32)
            << corrimiento
    };
    uno(16) | uno(8) | uno(0)
}

/// Qué tan claro se ve un color (0 negro, 1 blanco)
pub fn luminancia(color: u32) -> f32 {
    let canal = |corrimiento: u32| ((color >> corrimiento) & 0xff) as f32 / 255.0;
    0.2126 * canal(16) + 0.7152 * canal(8) + 0.0722 * canal(0)
}

/// Todos los colores a partir del fondo, el texto y el acento
fn derivar(fondo: u32, texto: u32, acento: u32) -> Colores {
    Colores {
        fondo,
        fondo_barras: mezclar(fondo, texto, 0.04),
        superficie: mezclar(fondo, texto, 0.11),
        superficie_hover: mezclar(fondo, texto, 0.17),
        texto,
        texto_suave: mezclar(texto, fondo, 0.38),
        borde: mezclar(fondo, texto, 0.13),
        acento,
        sobre_acento: sobre(acento),
    }
}

/// El texto que se lee encima de un color: casi negro sobre los claros, blanco si no
fn sobre(color: u32) -> u32 {
    if luminancia(color) > 0.6 {
        0x111111
    } else {
        0xffffff
    }
}

// ---- El tema que se usa --------------------------------------------------------------

fn actual() -> &'static RwLock<Tema> {
    static ACTUAL: OnceLock<RwLock<Tema>> = OnceLock::new();
    ACTUAL.get_or_init(|| RwLock::new(BASES[0].tema()))
}

/// Un acento elegido a mano (0xRRGGBB más 1 << 24 para "hay"; 0: ninguno)
static ACENTO_PROPIO: AtomicU32 = AtomicU32::new(0);

/// El color de la portada que suena, para los temas con acento de portada (igual)
static COLOR_DE_PORTADA: AtomicU32 = AtomicU32::new(0);

const HAY: u32 = 1 << 24;

fn leer(guardado: &AtomicU32) -> Option<u32> {
    let valor = guardado.load(Ordering::Relaxed);
    (valor & HAY != 0).then_some(valor & 0xff_ffff)
}

fn guardar(donde: &AtomicU32, color: Option<u32>) {
    donde.store(
        color.map_or(0, |color| (color & 0xff_ffff) | HAY),
        Ordering::Relaxed,
    );
}

/// Todos los temas para elegir: los de la app y, si hay archivo, el propio al final
pub fn temas() -> Vec<Tema> {
    let mut todos: Vec<Tema> = BASES
        .iter()
        .map(Base::tema)
        .collect();
    if let Some(propio) = tema_propio() {
        todos.push(propio);
    }
    todos
}

/// El tema que se usa ahora
pub fn tema() -> Tema {
    actual()
        .read()
        .map(|tema| tema.clone())
        .unwrap_or_else(|_| BASES[0].tema())
}

/// Pone el tema con esta clave (o el de siempre, si ya no existe)
pub fn poner_tema(clave: &str) {
    let elegido = temas()
        .into_iter()
        .find(|tema| tema.clave == clave)
        .unwrap_or_else(|| BASES[0].tema());
    if let Ok(mut actual) = actual().write() {
        *actual = elegido;
    }
}

/// Un acento propio encima del tema (`None`: el del tema)
pub fn poner_acento_propio(color: Option<u32>) {
    guardar(&ACENTO_PROPIO, color);
}

pub fn acento_propio() -> Option<u32> {
    leer(&ACENTO_PROPIO)
}

/// El color de la portada que suena (lo cuenta la app), para los temas que lo usan
pub fn poner_color_de_portada(color: Option<Rgba>) {
    let color = color.map(|color| {
        let canal = |valor: f32| (valor.clamp(0.0, 1.0) * 255.0).round() as u32;
        (canal(color.r) << 16) | (canal(color.g) << 8) | canal(color.b)
    });
    guardar(&COLOR_DE_PORTADA, color);
}

/// Los colores del tema actual, con el acento que corresponda
fn colores() -> Colores {
    let (mut colores, claro, de_portada) = actual()
        .read()
        .map(|tema| (tema.colores, tema.claro, tema.acento_de_portada))
        .unwrap_or_else(|_| {
            (
                BASES[0]
                    .tema()
                    .colores,
                false,
                false,
            )
        });
    let acento = acento_propio().or_else(|| {
        de_portada
            .then(|| leer(&COLOR_DE_PORTADA))
            .flatten()
            .map(|color| acento_desde(color, claro))
    });
    if let Some(acento) = acento {
        colores.acento = acento;
        colores.sobre_acento = sobre(acento);
    }
    colores
}

/// Un acento que se lea a partir de un color cualquiera (el de una portada, que puede
/// ser casi negro o casi blanco): se lleva a una luz media y se le sube el color
fn acento_desde(color: u32, claro: bool) -> u32 {
    let (tono, saturacion, _) = a_hsl(color);
    let luz = if claro { 0.42 } else { 0.62 };
    de_hsl(tono, saturacion.max(0.55), luz)
}

/// 0xRRGGBB a tono (0..360), saturación y luz (0..1)
fn a_hsl(color: u32) -> (f32, f32, f32) {
    let canal = |corrimiento: u32| ((color >> corrimiento) & 0xff) as f32 / 255.0;
    let (r, g, b) = (canal(16), canal(8), canal(0));
    let mayor = r
        .max(g)
        .max(b);
    let menor = r
        .min(g)
        .min(b);
    let luz = (mayor + menor) / 2.0;
    let diferencia = mayor - menor;
    if diferencia == 0.0 {
        return (0.0, 0.0, luz);
    }
    let saturacion = diferencia / (1.0 - (2.0 * luz - 1.0).abs());
    let tono = if mayor == r {
        60.0 * ((g - b) / diferencia).rem_euclid(6.0)
    } else if mayor == g {
        60.0 * ((b - r) / diferencia + 2.0)
    } else {
        60.0 * ((r - g) / diferencia + 4.0)
    };
    (tono, saturacion, luz)
}

fn de_hsl(tono: f32, saturacion: f32, luz: f32) -> u32 {
    let croma = (1.0 - (2.0 * luz - 1.0).abs()) * saturacion;
    let x = croma * (1.0 - ((tono / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = luz - croma / 2.0;
    let (r, g, b) = match tono as u32 / 60 {
        0 => (croma, x, 0.0),
        1 => (x, croma, 0.0),
        2 => (0.0, croma, x),
        3 => (0.0, x, croma),
        4 => (x, 0.0, croma),
        _ => (croma, 0.0, x),
    };
    let canal = |valor: f32| {
        (((valor + m) * 255.0)
            .round()
            .clamp(0.0, 255.0)) as u32
    };
    (canal(r) << 16) | (canal(g) << 8) | canal(b)
}

// ---- El tema propio (un archivo) -----------------------------------------------------

/// Dónde va el tema propio (para probar otro: `YOURUST_TEMA=<archivo>`)
pub fn archivo_del_tema_propio() -> Option<PathBuf> {
    if let Some(otro) = std::env::var_os("YOURUST_TEMA") {
        return Some(PathBuf::from(otro));
    }
    let carpetas = directories::ProjectDirs::from("cl", "mati", "yourust")?;
    Some(
        carpetas
            .config_dir()
            .join("tema.json"),
    )
}

/// El tema propio, si hay archivo y se entiende
pub fn tema_propio() -> Option<Tema> {
    let texto = std::fs::read_to_string(archivo_del_tema_propio()?).ok()?;
    leer_tema_propio(&serde_json::from_str(&texto).ok()?)
}

/// Lee un tema propio: hacen falta `fondo`, `texto` y `acento` ("#rrggbb"); lo demás
/// es optativo (`nombre`, `claro`, `fondo_ahora_suena`, `redondeo`, `letra`,
/// `letra_al_centro`, y cualquier color suelto para cambiarlo: `superficie`, `borde`…)
pub fn leer_tema_propio(valor: &Value) -> Option<Tema> {
    let color = |campo: &str| {
        valor[campo]
            .as_str()
            .and_then(leer_hex)
    };
    let (fondo, texto, acento) = (color("fondo")?, color("texto")?, color("acento")?);
    let mut colores = derivar(fondo, texto, acento);
    for (campo, destino) in [
        ("fondo_barras", &mut colores.fondo_barras),
        ("superficie", &mut colores.superficie),
        ("superficie_hover", &mut colores.superficie_hover),
        ("texto_suave", &mut colores.texto_suave),
        ("borde", &mut colores.borde),
        ("sobre_acento", &mut colores.sobre_acento),
    ] {
        if let Some(color) = color(campo) {
            *destino = color;
        }
    }
    let claro = valor["claro"]
        .as_bool()
        .unwrap_or(luminancia(fondo) > 0.5);
    Some(Tema {
        clave: PROPIO.to_owned(),
        nombre: valor["nombre"]
            .as_str()
            .unwrap_or("Tema propio")
            .to_owned(),
        claro,
        colores,
        acento_de_portada: valor["acento_de_portada"]
            .as_bool()
            .unwrap_or(false),
        fondo_ahora_suena: match valor["fondo_ahora_suena"].as_str() {
            Some("degradado") => Degradado,
            Some("portada") => Portada,
            Some("liso") => Liso,
            _ => Animado,
        },
        redondeo: valor["redondeo"]
            .as_f64()
            .map_or(8.0, |redondeo| redondeo.clamp(0.0, 24.0) as f32),
        letra: match valor["letra"].as_str() {
            Some("grande") => Grande,
            Some("enorme") => Enorme,
            _ => TamanoLetra::Normal,
        },
        letra_al_centro: valor["letra_al_centro"]
            .as_bool()
            .unwrap_or(false),
        efecto_letra: valor["efecto_letra"]
            .as_str()
            .and_then(EfectoLetra::desde_clave)
            .unwrap_or(EfectoLetra::Simple),
        fuente: valor["fuente"]
            .as_str()
            .map(str::to_owned),
    })
}

/// "#ff4e45" (o "ff4e45") a 0xff4e45
pub fn leer_hex(texto: &str) -> Option<u32> {
    let hex = texto
        .trim()
        .trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

/// 0xff4e45 a "#ff4e45"
pub fn escribir_hex(color: u32) -> String {
    format!("#{:06x}", color & 0xff_ffff)
}

// ---- Fuente ------------------------------------------------------------------

/// La fuente de siempre (viene con KDE), y la de respaldo si la elegida no está
pub const FUENTE: &str = "Noto Sans";

/// Las fuentes instaladas (las anota la app al abrir, ver `anotar_fuentes`)
fn instaladas() -> &'static RwLock<HashSet<String>> {
    static INSTALADAS: OnceLock<RwLock<HashSet<String>>> = OnceLock::new();
    INSTALADAS.get_or_init(Default::default)
}

/// Anota las fuentes instaladas (de GPUI), para no usar una que no está
pub fn anotar_fuentes(nombres: Vec<String>) {
    if let Ok(mut instaladas) = instaladas().write() {
        *instaladas = nombres
            .into_iter()
            .collect();
    }
}

/// Si una fuente está instalada (sin saber cuáles hay, se cree que sí)
fn esta_instalada(nombre: &str) -> bool {
    instaladas()
        .read()
        .map_or(true, |instaladas| {
            instaladas.is_empty() || instaladas.contains(nombre)
        })
}

/// Las fuentes para elegir: las instaladas, sin las variantes de Noto para cada
/// alfabeto ("Noto Sans Arabic", "Noto Sans CJK JP"…), que solo sirven de respaldo
pub fn fuentes_para_elegir() -> Vec<String> {
    let mut fuentes: Vec<String> = instaladas()
        .read()
        .map(|instaladas| {
            instaladas
                .iter()
                .filter(|nombre| es_para_elegir(nombre))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    fuentes.sort_by_key(|nombre| nombre.to_lowercase());
    fuentes.dedup();
    fuentes
}

fn es_para_elegir(nombre: &str) -> bool {
    const DE_NOTO_QUE_SI: [&str; 6] = [
        "Noto Sans",
        "Noto Serif",
        "Noto Sans Mono",
        "Noto Sans Display",
        "Noto Serif Display",
        "Noto Color Emoji",
    ];
    if nombre.starts_with('.') || nombre == "Noto Color Emoji" {
        return false;
    }
    !nombre.starts_with("Noto ") || DE_NOTO_QUE_SI.contains(&nombre)
}

/// Una fuente elegida a mano, encima del tema
fn fuente_propia() -> &'static RwLock<Option<String>> {
    static PROPIA: OnceLock<RwLock<Option<String>>> = OnceLock::new();
    PROPIA.get_or_init(Default::default)
}

pub fn poner_fuente_propia(nombre: Option<String>) {
    if let Ok(mut propia) = fuente_propia().write() {
        *propia = nombre;
    }
}

pub fn fuente_elegida() -> Option<String> {
    fuente_propia()
        .read()
        .ok()
        .and_then(|propia| propia.clone())
}

/// La fuente de toda la app: la elegida, o la del tema, o la de siempre (la primera de
/// esas que esté instalada)
pub fn fuente() -> String {
    let del_tema = actual()
        .read()
        .ok()
        .and_then(|tema| {
            tema.fuente
                .clone()
        });
    [
        fuente_elegida(),
        del_tema,
    ]
    .into_iter()
    .flatten()
    .find(|nombre| esta_instalada(nombre))
    .unwrap_or_else(|| FUENTE.to_owned())
}

// ---- Efecto de la letra (encima del tema) ----------------------------------------------

/// El efecto elegido a mano (0: el del tema; si no, su lugar en `EfectoLetra::TODOS` + 1)
static EFECTO_PROPIO: AtomicU8 = AtomicU8::new(0);

pub fn poner_efecto_propio(efecto: Option<EfectoLetra>) {
    let numero = efecto
        .and_then(|efecto| {
            EfectoLetra::TODOS
                .iter()
                .position(|otro| *otro == efecto)
        })
        .map_or(0, |lugar| lugar as u8 + 1);
    EFECTO_PROPIO.store(numero, Ordering::Relaxed);
}

pub fn efecto_elegido() -> Option<EfectoLetra> {
    let numero = EFECTO_PROPIO.load(Ordering::Relaxed) as usize;
    numero
        .checked_sub(1)
        .and_then(|lugar| {
            EfectoLetra::TODOS
                .get(lugar)
                .copied()
        })
}

/// El efecto de la letra: el elegido, o el del tema
pub fn efecto_letra() -> EfectoLetra {
    efecto_elegido().unwrap_or_else(|| {
        actual()
            .read()
            .map_or(EfectoLetra::Simple, |tema| tema.efecto_letra)
    })
}

// ---- Zoom ------------------------------------------------------------------------

/// Los pasos del zoom, en porcentaje
pub const ZOOMS: [u32; 7] = [
    80, 90, 100, 110, 125, 140, 150,
];

/// El zoom de toda la app, en porcentaje
static ZOOM: AtomicU32 = AtomicU32::new(100);

pub fn zoom() -> u32 {
    ZOOM.load(Ordering::Relaxed)
}

pub fn poner_zoom(porcentaje: u32) {
    let porcentaje = porcentaje.clamp(ZOOMS[0], ZOOMS[ZOOMS.len() - 1]);
    ZOOM.store(porcentaje, Ordering::Relaxed);
}

/// El paso de zoom siguiente (`pasos` 1: más grande, -1: más chico)
pub fn zoom_movido(pasos: i32) -> u32 {
    let actual = zoom();
    let lugar = ZOOMS
        .iter()
        .position(|paso| *paso >= actual)
        .unwrap_or(ZOOMS.len() - 1) as i32;
    let nuevo = (lugar + pasos).clamp(0, ZOOMS.len() as i32 - 1);
    ZOOMS[nuevo as usize]
}

/// Un tamaño de la interfaz con el zoom puesto: todo lo que se dibuja en las vistas
/// pasa por aquí en vez de `px` (el marco de la ventana y la matemática del mouse no)
pub fn z(pixeles: f32) -> Pixels {
    px(pixeles * zoom() as f32 / 100.0)
}

/// El tamaño de un "rem" con el zoom puesto (los textos y espacios de GPUI van en rems)
pub fn rem() -> Pixels {
    z(16.0)
}

// ---- Lo que usa el resto de la app -----------------------------------------------------

/// Fondo general de la ventana
pub fn fondo() -> Rgba {
    rgb(colores().fondo)
}

/// Barra lateral y barra del reproductor
pub fn fondo_barras() -> Rgba {
    rgb(colores().fondo_barras)
}

/// Tarjetas, portadas sin imagen y botones
pub fn superficie() -> Rgba {
    rgb(colores().superficie)
}

/// Superficie al pasar el mouse
pub fn superficie_hover() -> Rgba {
    rgb(colores().superficie_hover)
}

pub fn texto() -> Rgba {
    rgb(colores().texto)
}

/// Texto secundario: artistas, subtítulos, etc.
pub fn texto_suave() -> Rgba {
    rgb(colores().texto_suave)
}

/// El color que resalta
pub fn acento() -> Rgba {
    rgb(colores().acento)
}

/// El texto (y los íconos) encima del acento
pub fn sobre_acento() -> Rgba {
    rgb(colores().sobre_acento)
}

pub fn borde() -> Rgba {
    rgb(colores().borde)
}

/// Si el tema es claro (texto oscuro sobre fondo claro)
pub fn es_claro() -> bool {
    actual()
        .read()
        .is_ok_and(|tema| tema.claro)
}

pub fn fondo_ahora_suena() -> FondoAhoraSuena {
    actual()
        .read()
        .map_or(Animado, |tema| tema.fondo_ahora_suena)
}

/// Cuánto se redondean portadas y tarjetas
pub fn redondeo() -> f32 {
    actual()
        .read()
        .map_or(8.0, |tema| tema.redondeo)
}

pub fn tamano_letra() -> TamanoLetra {
    actual()
        .read()
        .map_or(TamanoLetra::Normal, |tema| tema.letra)
}

pub fn letra_al_centro() -> bool {
    actual()
        .read()
        .is_ok_and(|tema| tema.letra_al_centro)
}

// ---- Botones de la ventana (los mismos colores de Nimbo) ---------------------

pub fn boton_minimizar() -> Rgba {
    rgb(0x3b82f6)
}

pub fn boton_maximizar() -> Rgba {
    rgb(0xeab308)
}

/// El amarillo necesita un ícono oscuro para que se lea bien
pub fn icono_sobre_amarillo() -> Rgba {
    rgb(0x2b2100)
}

pub fn boton_cerrar() -> Rgba {
    rgb(0xef4444)
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    #[test]
    fn las_claves_no_se_repiten_y_el_primero_es_el_de_siempre() {
        let mut claves: Vec<&str> = BASES
            .iter()
            .map(|base| base.clave)
            .collect();
        assert_eq!(claves[0], POR_DEFECTO);
        claves.sort();
        claves.dedup();
        assert_eq!(claves.len(), BASES.len());
        assert!(!claves.contains(&PROPIO));
    }

    #[test]
    fn en_cada_tema_el_texto_se_lee() {
        for base in &BASES {
            let colores = base
                .tema()
                .colores;
            let contraste = (luminancia(colores.texto) - luminancia(colores.fondo)).abs();
            assert!(contraste > 0.6, "{}: {contraste}", base.nombre);
            // Y los claros son claros, y los oscuros oscuros
            assert_eq!(
                luminancia(colores.fondo) > 0.5,
                base.claro,
                "{}",
                base.nombre
            );
        }
    }

    #[test]
    fn sobre_el_acento_va_el_texto_que_se_lee() {
        assert_eq!(sobre(0xfafafa), 0x111111);
        assert_eq!(sobre(0xff4e45), 0xffffff);
        assert_eq!(sobre(0xfacc15), 0x111111);
    }

    #[test]
    fn mezclar_va_de_un_color_al_otro() {
        assert_eq!(mezclar(0x000000, 0xffffff, 0.0), 0x000000);
        assert_eq!(mezclar(0x000000, 0xffffff, 1.0), 0xffffff);
        assert_eq!(mezclar(0x000000, 0xffffff, 0.5), 0x808080);
    }

    #[test]
    fn el_acento_de_una_portada_casi_negra_igual_se_ve() {
        let acento = acento_desde(0x0a0204, false);
        assert!(luminancia(acento) > 0.2, "{acento:06x}");
        // Uno gris queda gris (sin tono que inventar)
        let (_, saturacion, _) = a_hsl(0x808080);
        assert_eq!(saturacion, 0.0);
    }

    #[test]
    fn hsl_va_y_vuelve() {
        for color in [
            0xff4e45, 0x38bdf8, 0x4ade80, 0xa78bfa,
        ] {
            let (tono, saturacion, luz) = a_hsl(color);
            let vuelta = de_hsl(tono, saturacion, luz);
            let diferencia = |corrimiento: u32| {
                (((color >> corrimiento) & 0xff) as i32 - ((vuelta >> corrimiento) & 0xff) as i32)
                    .abs()
            };
            assert!(
                diferencia(16) <= 1 && diferencia(8) <= 1 && diferencia(0) <= 1,
                "{color:06x} → {vuelta:06x}"
            );
        }
    }

    #[test]
    fn los_colores_hex() {
        assert_eq!(leer_hex("#ff4e45"), Some(0xff4e45));
        assert_eq!(leer_hex("38BDF8"), Some(0x38bdf8));
        assert_eq!(leer_hex("#fff"), None);
        assert_eq!(escribir_hex(0x0a0b0c), "#0a0b0c");
    }

    #[test]
    fn un_tema_propio_con_lo_justo_y_con_extras() {
        let justo = leer_tema_propio(&json!({
            "fondo": "#101010", "texto": "#f0f0f0", "acento": "#00ff88"
        }))
        .unwrap();
        assert_eq!(justo.clave, PROPIO);
        assert!(!justo.claro);
        assert_eq!(
            justo
                .colores
                .acento,
            0x00ff88
        );
        assert_eq!(justo.fondo_ahora_suena, Animado);

        let con_extras = leer_tema_propio(&json!({
            "nombre": "Wal", "fondo": "#fafafa", "texto": "#111111", "acento": "#ff0000",
            "superficie": "#eeeeee", "fondo_ahora_suena": "portada", "letra": "enorme",
            "letra_al_centro": true, "redondeo": 99
        }))
        .unwrap();
        assert_eq!(con_extras.nombre, "Wal");
        assert!(con_extras.claro);
        assert_eq!(
            con_extras
                .colores
                .superficie,
            0xeeeeee
        );
        assert_eq!(con_extras.fondo_ahora_suena, Portada);
        assert_eq!(con_extras.letra, Enorme);
        assert!(con_extras.letra_al_centro);
        assert_eq!(con_extras.redondeo, 24.0);

        // Sin acento no es un tema
        assert!(leer_tema_propio(&json!({ "fondo": "#000000", "texto": "#ffffff" })).is_none());
    }

    #[test]
    fn el_zoom_va_de_paso_en_paso_sin_pasarse() {
        poner_zoom(100);
        assert_eq!(zoom_movido(1), 110);
        assert_eq!(zoom_movido(-1), 90);
        poner_zoom(150);
        assert_eq!(zoom_movido(1), 150);
        poner_zoom(10);
        assert_eq!(zoom(), 80);
        poner_zoom(100);
    }

    #[test]
    fn las_variantes_de_noto_no_se_ofrecen() {
        assert!(es_para_elegir("Noto Sans"));
        assert!(es_para_elegir("Noto Sans Mono"));
        assert!(es_para_elegir("Hack"));
        assert!(!es_para_elegir("Noto Sans Arabic"));
        assert!(!es_para_elegir("Noto Sans CJK JP"));
        assert!(!es_para_elegir("Noto Color Emoji"));
    }

    #[test]
    fn una_fuente_que_no_esta_deja_la_de_siempre() {
        anotar_fuentes(vec![
            "Noto Sans".into(),
            "Hack".into(),
        ]);
        poner_fuente_propia(Some("Una Que No Existe".into()));
        assert_eq!(fuente(), FUENTE);
        poner_fuente_propia(Some("Hack".into()));
        assert_eq!(fuente(), "Hack");
        poner_fuente_propia(None);
    }

    #[test]
    fn los_efectos_se_guardan_y_se_leen_igual() {
        for efecto in EfectoLetra::TODOS {
            assert_eq!(EfectoLetra::desde_clave(efecto.clave()), Some(efecto));
            poner_efecto_propio(Some(efecto));
            assert_eq!(efecto_elegido(), Some(efecto));
        }
        poner_efecto_propio(None);
        assert_eq!(efecto_elegido(), None);
    }
}
