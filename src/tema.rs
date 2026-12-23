// Los temas: todos los colores de la app salen de aquí, y también buena parte de su forma.
//
// Cada tema es un archivo en `assets/temas/<clave>.json` (metido en el ejecutable):
// "yourust" es el de la casa, "Teto" el de Mati, y "Clásico" y "Ventanitas" (con el
// acento del escritorio). Además, el tema propio, con un archivo (ver `leer_tema_propio`).
// Un tema dice:
// - sus colores: fondo, texto, texto suave, acento (fijo, el de la portada o el del
//   escritorio) y, si quiere, el de los menús. Lo que no dice (superficies, bordes, el
//   texto sobre el acento…) sale de mezclar esos.
// - el fondo de "Ahora suena" y el de las demás páginas (la portada animada, la portada
//   quieta detrás de un velo, un degradado o liso) y cuánta luz dejan pasar
// - las barras: qué tan tapada va la lateral, y la del reproductor (pegada abajo o
//   flotando, con su alto, radio, margen y color)
// - los radios de tarjetas, miniaturas, paneles, la búsqueda, los botones y la portada
//   (o la portada como un disco), el color de la barra de progreso, y la fuente
// - la letra: su fuente, tamaño y peso, cuánto se ve cada línea según lo lejos que está
//   de la que suena (las cantadas y las que vienen), si la que suena brilla, y el tamaño
//   de la que suena y de las demás
// - el título y el artista de "Ahora suena"
//
// Lo que un tema no dice queda como en el de fábrica (ver `Tema::de_fabrica`).
//
// Encima del tema se puede poner un acento propio, una fuente propia, otro efecto para
// la letra y el zoom de toda la app. Y un tema propio desde un archivo
// (`~/.config/yourust/tema.json`), con el mismo formato, que pueden escribir herramientas
// como pywal o wallust con los colores del fondo de pantalla.
//
// Lo que estos temas hacen con desenfoque (vidrio esmerilado, la portada borroneada, la
// letra borroneada por distancia), con sombra o brillo en el texto, o girando (el disco),
// GPUI no lo permite: se hace lo más parecido con opacidad, degradados y sombras de caja.
//
// Los botones de la ventana (azul, amarillo y rojo, los de Nimbo) no cambian con el tema.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{OnceLock, RwLock};

use gpui::{FontWeight, Pixels, Rgba, WindowAppearance, WindowBackgroundAppearance, px, rgb};
use serde_json::Value;

use crate::carpetas;

// ---- Cómo es un tema -------------------------------------------------------------

/// Un fondo (el de "Ahora suena" o el de las páginas)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FondoAhoraSuena {
    /// Los colores de la portada en un degradado que gira despacio
    Animado,
    /// Los colores de la portada en un degradado quieto
    Degradado,
    /// La portada misma, grande, detrás de un velo
    Portada,
    /// El fondo del tema, sin más
    Liso,
}

impl FondoAhoraSuena {
    fn desde_clave(clave: &str) -> Option<Self> {
        match clave {
            "animado" => Some(Self::Animado),
            "degradado" => Some(Self::Degradado),
            "portada" => Some(Self::Portada),
            "liso" => Some(Self::Liso),
            _ => None,
        }
    }
}

/// Un efecto para la letra elegido encima del tema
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
    /// Las ventanitas y los menús
    pub menu: u32,
}

/// De dónde sale el acento
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acento {
    Fijo(u32),
    /// De la portada que suena
    Portada,
    /// El del escritorio (KDE), o el de la portada si no se sabe
    Sistema,
}

/// La barra del reproductor
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarraReproductor {
    /// Qué tan tapada va (0: se ve lo de atrás, 1: tapada)
    pub alfa: f32,
    /// Su color, si no es el de las barras
    pub color: Option<u32>,
    /// Flotando sobre la página (con margen y redondeada) en vez de pegada abajo
    pub flotante: bool,
    pub alto: f32,
    pub radio: f32,
    /// A los lados y abajo
    pub margen: [f32; 2],
    /// Dónde va la canción y dónde los botones
    pub distribucion: Distribucion,
    /// Qué tan marcada va la cajita detrás de la canción (0: sin cajita)
    pub cajita: f32,
    /// Lo más ancha que llega (flotando, centrada), si el tema lo dice
    pub ancho_maximo: Option<f32>,
}

/// Cómo se reparte la barra del reproductor
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Distribucion {
    /// La canción a la izquierda, los botones al centro y el volumen a la derecha
    #[default]
    CancionALaIzquierda,
    /// Los botones a la izquierda, la canción al centro y el volumen a la derecha
    CancionAlCentro,
}

impl Distribucion {
    fn desde_clave(clave: &str) -> Option<Self> {
        match clave {
            "cancion_a_la_izquierda" => Some(Distribucion::CancionALaIzquierda),
            "cancion_al_centro" => Some(Distribucion::CancionAlCentro),
            _ => None,
        }
    }
}

/// El color de la barra de progreso
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progreso {
    Acento,
    Blanco,
    Color(u32),
}

/// Lo redondeado de cada cosa, en píxeles
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radios {
    pub tarjeta: f32,
    pub miniatura: f32,
    pub panel: f32,
    pub busqueda: f32,
    /// `None`: píldora (del todo redondos)
    pub boton: Option<f32>,
    pub portada: f32,
}

/// La letra de "Ahora suena"
#[derive(Clone, Debug, PartialEq)]
pub struct Letra {
    pub fuente: String,
    pub tamano: f32,
    pub peso: FontWeight,
    /// Cuánto se ven las palabras que todavía no se cantan
    pub apagado: f32,
    /// Para las ya cantadas y para las que vienen: `(opacidad, desenfoque)` según lo
    /// lejos que están de la que suena (la última sigue para las demás). Vacío: enteras.
    pub pasadas: Vec<(f32, f32)>,
    pub siguientes: Vec<(f32, f32)>,
    /// Un halo del acento detrás de la que suena
    pub brillo: bool,
    /// El tamaño de la que suena y de las demás, como multiplicadores
    pub escala_activa: f32,
    pub escala_resto: f32,
}

/// El título y el artista de "Ahora suena"
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AhoraSuena {
    pub titulo: f32,
    pub artista: f32,
    pub centrado: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tema {
    /// Cómo se guarda en los ajustes
    pub clave: String,
    pub nombre: String,
    /// Quiénes lo hicieron (los temas de la comunidad)
    pub autores: Vec<String>,
    pub descripcion: String,
    pub claro: bool,
    pub colores: Colores,
    pub acento: Acento,
    pub fondo_ahora_suena: FondoAhoraSuena,
    /// Cuánto se ve la portada detrás de "Ahora suena" (0: nada, 1: entera)
    pub luz_ahora_suena: f32,
    pub fondo_paginas: FondoAhoraSuena,
    pub luz_paginas: f32,
    /// Qué tan tapada va la barra lateral (0: transparente, 1: tapada)
    pub barra_lateral: f32,
    pub barra_reproductor: BarraReproductor,
    pub progreso: Progreso,
    pub radios: Radios,
    /// La portada de "Ahora suena" como un disco (redonda)
    pub portada_disco: bool,
    /// Toda la interfaz en negrita
    pub negrita: bool,
    pub fuente: String,
    pub letra: Letra,
    pub ahora_suena: AhoraSuena,
}

impl Tema {
    /// El tema de fábrica: oscuro y sencillo. Lo que un tema no dice queda así.
    fn de_fabrica() -> Self {
        Tema {
            clave: String::new(),
            nombre: String::new(),
            autores: Vec::new(),
            descripcion: String::new(),
            claro: false,
            colores: derivar(0x030303, 0xffffff, 0xff4e45),
            acento: Acento::Fijo(0xff4e45),
            fondo_ahora_suena: FondoAhoraSuena::Portada,
            luz_ahora_suena: 0.25,
            fondo_paginas: FondoAhoraSuena::Liso,
            luz_paginas: 0.25,
            barra_lateral: 0.0,
            barra_reproductor: BarraReproductor {
                alfa: 1.0,
                color: None,
                flotante: false,
                alto: 72.0,
                radio: 0.0,
                margen: [
                    0.0, 0.0,
                ],
                distribucion: Distribucion::CancionALaIzquierda,
                cajita: 0.0,
                ancho_maximo: None,
            },
            progreso: Progreso::Acento,
            radios: Radios {
                tarjeta: 3.0,
                miniatura: 2.0,
                panel: 8.0,
                busqueda: 8.0,
                boton: None,
                portada: 3.0,
            },
            portada_disco: false,
            negrita: false,
            fuente: "Inter".into(),
            letra: Letra {
                fuente: "Inter".into(),
                tamano: 30.0,
                peso: FontWeight::BOLD,
                apagado: 0.3,
                pasadas: Vec::new(),
                siguientes: Vec::new(),
                brillo: false,
                escala_activa: 1.0,
                escala_resto: 1.0,
            },
            ahora_suena: AhoraSuena {
                titulo: 28.0,
                artista: 17.0,
                centrado: false,
            },
        }
    }

    /// Lee un tema de su JSON. Hacen falta `fondo`, `texto` y `acento`; lo demás que no
    /// venga queda de fábrica. `None` si no se entiende.
    pub fn leer(valor: &Value) -> Option<Self> {
        let fabrica = Self::de_fabrica();
        let color = |valor: &Value| {
            valor
                .as_str()
                .and_then(leer_hex)
        };
        let numero = |valor: &Value, si_no: f32| {
            valor
                .as_f64()
                .map_or(si_no, |numero| numero as f32)
        };
        let texto = |valor: &Value, si_no: &str| {
            valor
                .as_str()
                .unwrap_or(si_no)
                .to_owned()
        };

        let fondo = color(&valor["fondo"])?;
        let letras = color(&valor["texto"])?;
        let acento = match valor["acento"].as_str()? {
            "portada" => Acento::Portada,
            "sistema" => Acento::Sistema,
            hex => Acento::Fijo(leer_hex(hex)?),
        };
        let acento_fijo = match acento {
            Acento::Fijo(color) => color,
            _ => 0xff4e45,
        };
        let mut colores = derivar(fondo, letras, acento_fijo);
        if let Some(suave) = color(&valor["texto_suave"]) {
            colores.texto_suave = suave;
        }
        if let Some(menu) = color(&valor["color_menu"]) {
            colores.menu = menu;
        }
        // Los colores sueltos que un tema propio quiera cambiar
        for (campo, destino) in [
            ("fondo_barras", &mut colores.fondo_barras),
            ("superficie", &mut colores.superficie),
            ("superficie_hover", &mut colores.superficie_hover),
            ("borde", &mut colores.borde),
            ("sobre_acento", &mut colores.sobre_acento),
        ] {
            if let Some(color) = color(&valor[campo]) {
                *destino = color;
            }
        }

        let fondo_de = |campo: &str, si_no| {
            valor[campo]
                .as_str()
                .and_then(FondoAhoraSuena::desde_clave)
                .unwrap_or(si_no)
        };
        let escalera = |valor: &Value| -> Vec<(f32, f32)> {
            valor
                .as_array()
                .map(|pasos| {
                    pasos
                        .iter()
                        .filter_map(|paso| {
                            Some((paso[0].as_f64()? as f32, paso[1].as_f64()? as f32))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let barra = &valor["barra_reproductor"];
        let radios = &valor["radios"];
        let letra = &valor["letra"];
        let ahora = &valor["ahora_suena"];
        let fuente = texto(&valor["fuente"], &fabrica.fuente);
        let margen = |lado: usize| {
            numero(
                &barra["margen"][lado],
                fabrica
                    .barra_reproductor
                    .margen[lado],
            )
        };

        Some(Tema {
            clave: texto(&valor["clave"], PROPIO),
            nombre: texto(&valor["nombre"], "Tema propio"),
            autores: valor["autores"]
                .as_array()
                .map(|autores| {
                    autores
                        .iter()
                        .filter_map(|autor| {
                            autor
                                .as_str()
                                .map(str::to_owned)
                        })
                        .collect()
                })
                .unwrap_or_default(),
            descripcion: texto(&valor["descripcion"], ""),
            claro: valor["claro"]
                .as_bool()
                .unwrap_or(luminancia(fondo) > 0.5),
            colores,
            acento,
            fondo_ahora_suena: fondo_de("fondo_ahora_suena", fabrica.fondo_ahora_suena),
            luz_ahora_suena: numero(&valor["luz_ahora_suena"], fabrica.luz_ahora_suena)
                .clamp(0.0, 1.0),
            fondo_paginas: fondo_de("fondo_paginas", fabrica.fondo_paginas),
            luz_paginas: numero(&valor["luz_paginas"], fabrica.luz_paginas).clamp(0.0, 1.0),
            barra_lateral: numero(&valor["barra_lateral"], fabrica.barra_lateral).clamp(0.0, 1.0),
            barra_reproductor: BarraReproductor {
                alfa: numero(
                    &barra["alfa"],
                    fabrica
                        .barra_reproductor
                        .alfa,
                )
                .clamp(0.0, 1.0),
                color: color(&barra["color"]),
                flotante: barra["flotante"]
                    .as_bool()
                    .unwrap_or(false),
                alto: numero(
                    &barra["alto"],
                    fabrica
                        .barra_reproductor
                        .alto,
                )
                .clamp(48.0, 120.0),
                radio: numero(
                    &barra["radio"],
                    fabrica
                        .barra_reproductor
                        .radio,
                )
                .max(0.0),
                margen: [
                    margen(0),
                    margen(1),
                ],
                distribucion: barra["distribucion"]
                    .as_str()
                    .and_then(Distribucion::desde_clave)
                    .unwrap_or_default(),
                cajita: numero(&barra["cajita"], 0.0).clamp(0.0, 1.0),
                ancho_maximo: barra["ancho_maximo"]
                    .as_f64()
                    .map(|ancho| (ancho as f32).max(600.0)),
            },
            progreso: match valor["progreso"].as_str() {
                Some("blanco") => Progreso::Blanco,
                Some(hex) if hex.starts_with('#') => {
                    leer_hex(hex).map_or(Progreso::Acento, Progreso::Color)
                }
                _ => Progreso::Acento,
            },
            radios: Radios {
                tarjeta: numero(
                    &radios["tarjeta"],
                    fabrica
                        .radios
                        .tarjeta,
                ),
                miniatura: numero(
                    &radios["miniatura"],
                    fabrica
                        .radios
                        .miniatura,
                ),
                panel: numero(
                    &radios["panel"],
                    fabrica
                        .radios
                        .panel,
                ),
                busqueda: numero(
                    &radios["busqueda"],
                    fabrica
                        .radios
                        .busqueda,
                ),
                boton: radios["boton"]
                    .as_f64()
                    .map(|radio| radio as f32),
                portada: numero(
                    &radios["portada"],
                    fabrica
                        .radios
                        .portada,
                ),
            },
            portada_disco: valor["portada_disco"]
                .as_bool()
                .unwrap_or(false),
            negrita: valor["negrita"]
                .as_bool()
                .unwrap_or(false),
            letra: Letra {
                fuente: texto(&letra["fuente"], &fuente),
                tamano: numero(
                    &letra["tamano"],
                    fabrica
                        .letra
                        .tamano,
                )
                .clamp(14.0, 72.0),
                peso: match letra["peso"].as_str() {
                    Some("normal") => FontWeight::NORMAL,
                    Some("medium") => FontWeight::MEDIUM,
                    Some("semibold") => FontWeight::SEMIBOLD,
                    Some("extrabold") => FontWeight::EXTRA_BOLD,
                    Some("black") => FontWeight::BLACK,
                    _ => FontWeight::BOLD,
                },
                apagado: numero(
                    &letra["apagado"],
                    fabrica
                        .letra
                        .apagado,
                )
                .clamp(0.0, 1.0),
                pasadas: escalera(&letra["pasadas"]),
                siguientes: escalera(&letra["siguientes"]),
                brillo: letra["brillo"]
                    .as_bool()
                    .unwrap_or(false),
                escala_activa: numero(&letra["escala_activa"], 1.0).clamp(0.5, 2.0),
                escala_resto: numero(&letra["escala_resto"], 1.0).clamp(0.5, 2.0),
            },
            ahora_suena: AhoraSuena {
                titulo: numero(
                    &ahora["titulo"],
                    fabrica
                        .ahora_suena
                        .titulo,
                ),
                artista: numero(
                    &ahora["artista"],
                    fabrica
                        .ahora_suena
                        .artista,
                ),
                centrado: ahora["centrado"]
                    .as_bool()
                    .unwrap_or(false),
            },
            fuente,
        })
    }

    /// Cuánto se ve una línea de la letra y de qué tamaño, según lo lejos que está de la
    /// que suena (`distancia` negativa: ya cantada; positiva: viene). El desenfoque que
    /// piden algunos temas GPUI no lo tiene: se apaga un poco más en su lugar.
    pub fn linea(&self, distancia: isize) -> (f32, f32) {
        if distancia == 0 {
            return (
                1.0,
                self.letra
                    .escala_activa,
            );
        }
        let (escalera, apagado) = if distancia < 0 {
            // Las cantadas ya tienen sus palabras encendidas
            (
                &self
                    .letra
                    .pasadas,
                1.0,
            )
        } else {
            (
                &self
                    .letra
                    .siguientes,
                self.letra
                    .apagado,
            )
        };
        let lejos = distancia.unsigned_abs() - 1;
        let (opacidad, desenfoque) = escalera
            .get(lejos)
            .or(escalera.last())
            .copied()
            .unwrap_or((1.0, 0.0));
        let por_el_desenfoque = 1.0 / (1.0 + desenfoque.max(0.0) * 0.12);
        (
            (opacidad * apagado * por_el_desenfoque).clamp(0.0, 1.0),
            self.letra
                .escala_resto,
        )
    }
}

/// Los temas que vienen con la app (el primero es el de siempre), cada uno su archivo
const ARCHIVOS: [&str; 4] = [
    include_str!("../assets/temas/yourust.json"),
    include_str!("../assets/temas/teto.json"),
    include_str!("../assets/temas/clasico.json"),
    include_str!("../assets/temas/ventanitas.json"),
];

/// Los temas de la app, leídos una vez
fn de_la_app() -> &'static [Tema] {
    static TEMAS: OnceLock<Vec<Tema>> = OnceLock::new();
    TEMAS.get_or_init(|| {
        ARCHIVOS
            .iter()
            .filter_map(|archivo| {
                let leido = serde_json::from_str(archivo)
                    .ok()
                    .and_then(|valor| Tema::leer(&valor));
                if leido.is_none() {
                    log::warn!("un tema de la app no se entiende");
                }
                leido
            })
            .collect()
    })
}

/// El tema que se usa si el guardado ya no existe
pub const POR_DEFECTO: &str = "yourust";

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
        menu: mezclar(fondo, texto, 0.08),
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
    ACTUAL.get_or_init(|| RwLock::new(de_fabrica()))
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

/// El tema de siempre (el primero de la app)
fn de_fabrica() -> Tema {
    de_la_app()
        .first()
        .cloned()
        .unwrap_or_else(Tema::de_fabrica)
}

/// Todos los temas para elegir: los de la app y, si hay archivo, el propio al final
pub fn temas() -> Vec<Tema> {
    let mut todos: Vec<Tema> = de_la_app().to_vec();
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
        .unwrap_or_else(|_| de_fabrica())
}

/// Pone el tema con esta clave (o el de siempre, si ya no existe)
pub fn poner_tema(clave: &str) {
    let elegido = temas()
        .into_iter()
        .find(|tema| tema.clave == clave)
        .unwrap_or_else(de_fabrica);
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

/// Los colores del tema actual, con el acento que corresponda: el propio si se eligió
/// uno; si no, el del tema (fijo, el de la portada o el del escritorio)
fn colores() -> Colores {
    let (mut colores, claro_del_tema, acento_del_tema) = actual()
        .read()
        .map(|tema| (tema.colores, tema.claro, tema.acento))
        .unwrap_or_else(|_| {
            let tema = de_fabrica();
            (tema.colores, tema.claro, tema.acento)
        });
    // Un tema oscuro en modo claro: sus colores, aclarados (ver `aclarar_colores`)
    if modo_claro() && !claro_del_tema {
        colores = aclarar_colores(colores);
    }
    let claro = claro_del_tema || modo_claro();
    let de_la_portada = || leer(&COLOR_DE_PORTADA).map(|color| acento_desde(color, claro));
    let acento = acento_propio().or_else(|| match acento_del_tema {
        Acento::Fijo(_) => None,
        Acento::Portada => de_la_portada(),
        Acento::Sistema => acento_del_sistema().or_else(de_la_portada),
    });
    if let Some(acento) = acento {
        colores.acento = acento;
        colores.sobre_acento = sobre(acento);
    }
    colores
}

/// El acento del escritorio: el que KDE guarda en `~/.config/kdeglobals`
/// (`AccentColor=r,g,b`). Se lee una vez.
#[cfg(not(windows))]
fn acento_del_sistema() -> Option<u32> {
    static DEL_SISTEMA: OnceLock<Option<u32>> = OnceLock::new();
    *DEL_SISTEMA.get_or_init(|| {
        let carpeta = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|casa| PathBuf::from(casa).join(".config")))?;
        let texto = std::fs::read_to_string(carpeta.join("kdeglobals")).ok()?;
        leer_acento_de_kde(&texto)
    })
}

/// El acento de Windows (Configuración › Personalización › Colores): está en el
/// registro, en `HKEY_CURRENT_USER\Software\Microsoft\Windows\DWM`. Se lee una vez.
#[cfg(windows)]
fn acento_del_sistema() -> Option<u32> {
    static DEL_SISTEMA: OnceLock<Option<u32>> = OnceLock::new();
    *DEL_SISTEMA.get_or_init(|| {
        let valor = windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\DWM")
            .and_then(|clave| clave.get_u32("AccentColor"))
            .ok()?;
        Some(acento_de_windows(valor))
    })
}

/// Windows lo guarda al revés (0xAABBGGRR): 0xffe9ae3d a 0x3daee9
#[cfg_attr(not(windows), allow(dead_code))]
fn acento_de_windows(valor: u32) -> u32 {
    let r = valor & 0xff;
    let g = (valor >> 8) & 0xff;
    let b = (valor >> 16) & 0xff;
    (r << 16) | (g << 8) | b
}

/// `AccentColor=61,174,233` (de la sección [General]) a 0x3daee9
#[cfg_attr(windows, allow(dead_code))]
fn leer_acento_de_kde(texto: &str) -> Option<u32> {
    let valor = texto
        .lines()
        .find_map(|linea| {
            linea
                .trim()
                .strip_prefix("AccentColor=")
        })?;
    let canales: Vec<u32> = valor
        .split(',')
        .map(|canal| {
            canal
                .trim()
                .parse()
                .ok()
        })
        .collect::<Option<_>>()?;
    match canales[..] {
        [
            r,
            g,
            b,
            ..,
        ] => Some((r.min(255) << 16) | (g.min(255) << 8) | b.min(255)),
        _ => None,
    }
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
    carpetas::archivo_de_config("tema.json", "YOURUST_TEMA")
}

/// El tema propio, si hay archivo y se entiende
pub fn tema_propio() -> Option<Tema> {
    let texto = std::fs::read_to_string(archivo_del_tema_propio()?).ok()?;
    leer_tema_propio(&serde_json::from_str(&texto).ok()?)
}

/// Lee un tema propio: el mismo formato de los temas de la app (ver `Tema::leer`), con
/// `fondo`, `texto` y `acento` obligatorios. Siempre queda con la clave del propio.
pub fn leer_tema_propio(valor: &Value) -> Option<Tema> {
    let mut tema = Tema::leer(valor)?;
    tema.clave = PROPIO.to_owned();
    if valor["nombre"].is_null() {
        tema.nombre = "Tema propio".to_owned();
    }
    Some(tema)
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

/// La fuente de siempre (viene con KDE; en Windows, la del sistema), y la de respaldo
/// si la elegida no está
#[cfg(not(windows))]
pub const FUENTE: &str = "Noto Sans";
#[cfg(windows)]
pub const FUENTE: &str = "Segoe UI";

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
        .map(|tema| {
            tema.fuente
                .clone()
        });
    primera_instalada([
        fuente_elegida(),
        del_tema,
    ])
}

/// La fuente de la letra de "Ahora suena": la elegida, o la de la letra del tema
pub fn fuente_letra() -> String {
    let del_tema = actual()
        .read()
        .ok()
        .map(|tema| {
            tema.letra
                .fuente
                .clone()
        });
    primera_instalada([
        fuente_elegida(),
        del_tema,
    ])
}

/// La primera de estas fuentes que esté instalada, o la de siempre
fn primera_instalada(fuentes: [Option<String>; 2]) -> String {
    fuentes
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

/// El efecto de la letra elegido encima del tema, si hay uno (si no, la letra sigue la
/// escalera del tema: ver `linea`)
pub fn efecto_letra() -> Option<EfectoLetra> {
    efecto_elegido()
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

// ---- El vidrio ---------------------------------------------------------------------

/// El fondo de la ventana como vidrio: la app se vuelve translúcida y detrás se ve el
/// escritorio desenfocado. El desenfoque lo hace KWin (GPUI se lo pide con el protocolo
/// ext-background-effect, solo en la forma de la ventana: sin la sombra y con las
/// esquinas redondeadas), y en Windows el efecto acrílico del sistema.
/// Vale para cualquier tema: solo cambia cuánto tapa el fondo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vidrio {
    /// Se ve poco del escritorio
    Poco,
    Medio,
    Mucho,
    /// Casi puro desenfoque, como los paneles de Plasma
    Maximo,
}

impl Vidrio {
    pub const TODOS: [Vidrio; 4] = [
        Vidrio::Poco,
        Vidrio::Medio,
        Vidrio::Mucho,
        Vidrio::Maximo,
    ];

    /// Cómo se llama en Opciones (es la transparencia)
    pub fn nombre(self) -> &'static str {
        match self {
            Vidrio::Poco => "Poca",
            Vidrio::Medio => "Media",
            Vidrio::Mucho => "Mucha",
            Vidrio::Maximo => "Máxima",
        }
    }

    /// Cómo se guarda en los ajustes
    pub fn clave(self) -> &'static str {
        match self {
            Vidrio::Poco => "poco",
            Vidrio::Medio => "medio",
            Vidrio::Mucho => "mucho",
            Vidrio::Maximo => "maximo",
        }
    }

    pub fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS
            .into_iter()
            .find(|vidrio| vidrio.clave() == clave)
    }

    /// Cuánto tapa el fondo de la app (1 sería sólido)
    pub fn opacidad(self) -> f32 {
        match self {
            Vidrio::Poco => 0.82,
            Vidrio::Medio => 0.62,
            Vidrio::Mucho => 0.42,
            Vidrio::Maximo => 0.18,
        }
    }

    fn numero(vidrio: Option<Self>) -> u8 {
        match vidrio {
            None => 0,
            Some(Vidrio::Poco) => 1,
            Some(Vidrio::Medio) => 2,
            Some(Vidrio::Mucho) => 3,
            Some(Vidrio::Maximo) => 4,
        }
    }
}

/// El vidrio puesto (0: sólido; ver `Vidrio::numero`)
static VIDRIO: AtomicU8 = AtomicU8::new(0);

pub fn poner_vidrio(vidrio: Option<Vidrio>) {
    VIDRIO.store(Vidrio::numero(vidrio), Ordering::Relaxed);
}

pub fn vidrio() -> Option<Vidrio> {
    match VIDRIO.load(Ordering::Relaxed) {
        1 => Some(Vidrio::Poco),
        2 => Some(Vidrio::Medio),
        3 => Some(Vidrio::Mucho),
        4 => Some(Vidrio::Maximo),
        _ => None,
    }
}

// ---- Mica (Windows 11) --------------------------------------------------------------

/// El material Mica de Windows 11: el fondo de pantalla, muy desenfocado y teñido, detrás
/// de la ventana (no las ventanas de atrás, como el vidrio). Lo pone Windows; GPUI lo
/// pide desde Windows 11 22H2 (ver `hay_mica`), y en Linux no existe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mica {
    Normal,
    /// Más teñido del fondo de pantalla (el de las ventanas con pestañas)
    Alternativo,
}

impl Mica {
    pub const TODOS: [Mica; 2] = [
        Mica::Normal,
        Mica::Alternativo,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Mica::Normal => "Mica",
            Mica::Alternativo => "Mica alternativo",
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Mica::Normal => "normal",
            Mica::Alternativo => "alternativo",
        }
    }

    pub fn desde_clave(clave: &str) -> Option<Self> {
        Mica::TODOS
            .into_iter()
            .find(|mica| mica.clave() == clave)
    }

    fn numero(mica: Option<Self>) -> u8 {
        match mica {
            None => 0,
            Some(Mica::Normal) => 1,
            Some(Mica::Alternativo) => 2,
        }
    }
}

/// Cuánto tapan los fondos con Mica: poco, porque Mica ya es casi opaca
const OPACIDAD_MICA: f32 = 0.3;

/// La Mica puesta (0: ninguna; ver `Mica::numero`)
static MICA: AtomicU8 = AtomicU8::new(0);

pub fn poner_mica(mica: Option<Mica>) {
    MICA.store(Mica::numero(mica), Ordering::Relaxed);
}

/// La Mica puesta, si este Windows la tiene (si no, como si no hubiera)
pub fn mica() -> Option<Mica> {
    if !hay_mica() {
        return None;
    }
    match MICA.load(Ordering::Relaxed) {
        1 => Some(Mica::Normal),
        2 => Some(Mica::Alternativo),
        _ => None,
    }
}

/// Si este sistema tiene Mica: Windows 11 22H2 (build 22621) o más nuevo, que es desde
/// cuando GPUI la pide (en uno más viejo no haría nada y el fondo quedaría transparente)
#[cfg(windows)]
pub fn hay_mica() -> bool {
    static HAY: OnceLock<bool> = OnceLock::new();
    *HAY.get_or_init(|| {
        windows_registry::LOCAL_MACHINE
            .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
            .and_then(|clave| clave.get_string("CurrentBuildNumber"))
            .ok()
            .and_then(|numero| {
                numero
                    .trim()
                    .parse::<u32>()
                    .ok()
            })
            .is_some_and(|numero| numero >= 22621)
    })
}

#[cfg(not(windows))]
pub fn hay_mica() -> bool {
    false
}

/// Si la ventana deja ver algo detrás (el vidrio o la Mica)
pub fn hay_transparencia() -> bool {
    vidrio().is_some() || mica().is_some()
}

/// Cuánto tapan los fondos (el de la ventana, el de la portada, las barras): 1 sin
/// vidrio ni Mica. En claro tapan bastante más: un vidrio blanco casi transparente
/// sobre un escritorio oscuro queda gris oscuro, y el texto negro no se lee.
pub fn opacidad_del_fondo() -> f32 {
    let opacidad = match (mica(), vidrio()) {
        (Some(_), _) => OPACIDAD_MICA,
        (None, Some(vidrio)) => vidrio.opacidad(),
        (None, None) => return 1.0,
    };
    opacidad_en_el_modo(opacidad, es_claro())
}

/// La opacidad del vidrio según el modo: en claro, de 0.75 para arriba (la máxima
/// transparencia queda en 0.8, como los paneles claros de Plasma)
fn opacidad_en_el_modo(opacidad: f32, claro: bool) -> f32 {
    if claro {
        0.75 + 0.25 * opacidad
    } else {
        opacidad
    }
}

/// Un fondo con el vidrio puesto: igual, pero dejando ver el escritorio
pub fn con_vidrio(color: Rgba) -> Rgba {
    Rgba {
        a: color.a * opacidad_del_fondo(),
        ..color
    }
}

// ---- Claro u oscuro --------------------------------------------------------------

/// Claro u oscuro, para cualquier tema. Los temas son oscuros: en
/// modo claro sus colores se aclaran (ver `aclarar_colores`), guardando el tono de cada
/// uno. "Sistema" sigue al escritorio: GPUI lo sabe por el portal (`color-scheme`) y
/// avisa cuando cambia (ver `conectar_ventana`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    Sistema,
    Claro,
    Oscuro,
}

impl Modo {
    pub const TODOS: [Modo; 3] = [
        Modo::Sistema,
        Modo::Claro,
        Modo::Oscuro,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Modo::Sistema => "Como el sistema",
            Modo::Claro => "Claro",
            Modo::Oscuro => "Oscuro",
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Modo::Sistema => "sistema",
            Modo::Claro => "claro",
            Modo::Oscuro => "oscuro",
        }
    }

    pub fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS
            .into_iter()
            .find(|modo| modo.clave() == clave)
    }

    fn numero(self) -> u8 {
        match self {
            Modo::Oscuro => 0,
            Modo::Claro => 1,
            Modo::Sistema => 2,
        }
    }
}

/// El modo elegido (0: oscuro, como siempre fue; ver `Modo::numero`)
static MODO: AtomicU8 = AtomicU8::new(0);

/// Si el escritorio está en claro (lo avisa la ventana: ver `poner_sistema_claro`)
static SISTEMA_CLARO: AtomicBool = AtomicBool::new(false);

pub fn poner_modo(modo: Modo) {
    MODO.store(modo.numero(), Ordering::Relaxed);
}

pub fn modo() -> Modo {
    match MODO.load(Ordering::Relaxed) {
        1 => Modo::Claro,
        2 => Modo::Sistema,
        _ => Modo::Oscuro,
    }
}

/// Lo que dice el escritorio (claro o no), para el modo "Como el sistema"
pub fn poner_sistema_claro(claro: bool) {
    SISTEMA_CLARO.store(claro, Ordering::Relaxed);
}

/// Si lo que dice GPUI del escritorio es claro
pub fn apariencia_clara(apariencia: WindowAppearance) -> bool {
    matches!(
        apariencia,
        WindowAppearance::Light | WindowAppearance::VibrantLight
    )
}

/// Los colores de un tema como se ven con el modo puesto (para las vistas previas)
pub fn colores_con_modo(tema: &Tema) -> Colores {
    if modo_claro() && !tema.claro {
        aclarar_colores(tema.colores)
    } else {
        tema.colores
    }
}

/// Si ahora toca verse claro
fn modo_claro() -> bool {
    match modo() {
        Modo::Claro => true,
        Modo::Oscuro => false,
        Modo::Sistema => SISTEMA_CLARO.load(Ordering::Relaxed),
    }
}

/// Los colores de un tema oscuro, en claro. Cada color se arma desde el tono del fondo
/// oscuro (un tema rojizo queda blanco cálido; uno gris, blanco neutro): el fondo casi
/// blanco, las barras un poco más oscuras, el texto casi negro, y las superficies y
/// bordes, el fondo con un poco de negro. El acento se queda, salvo que sea tan clarito
/// que no se vería sobre blanco.
fn aclarar_colores(oscuro: Colores) -> Colores {
    let (tono, saturacion, _) = a_hsl(oscuro.fondo);
    // Solo un toque del color: más, y el blanco se vería sucio
    let tinte = saturacion.min(0.3);
    let fondo = de_hsl(tono, tinte, 0.965);
    let acento = if luminancia(oscuro.acento) > 0.72 {
        acento_desde(oscuro.acento, true)
    } else {
        oscuro.acento
    };
    Colores {
        fondo,
        fondo_barras: de_hsl(tono, tinte, 0.93),
        superficie: mezclar(fondo, 0x000000, 0.06),
        superficie_hover: mezclar(fondo, 0x000000, 0.11),
        texto: de_hsl(tono, tinte.min(0.15), 0.1),
        texto_suave: de_hsl(tono, tinte.min(0.1), 0.38),
        borde: mezclar(fondo, 0x000000, 0.13),
        acento,
        sobre_acento: sobre(acento),
        menu: de_hsl(tono, tinte, 0.99),
    }
}

/// Cómo pide la ventana su fondo: Mica (en Windows 11), desenfocado con el vidrio (en
/// Windows es el acrílico), o transparente si no (para la sombra y las esquinas
/// redondeadas, que dibuja la app)
pub fn fondo_de_la_ventana() -> WindowBackgroundAppearance {
    match (mica(), vidrio()) {
        (Some(Mica::Normal), _) => WindowBackgroundAppearance::MicaBackdrop,
        (Some(Mica::Alternativo), _) => WindowBackgroundAppearance::MicaAltBackdrop,
        (None, Some(_)) => WindowBackgroundAppearance::Blurred,
        (None, None) => WindowBackgroundAppearance::Transparent,
    }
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
    modo_claro()
        || actual()
            .read()
            .is_ok_and(|tema| tema.claro)
}

/// Lee algo del tema actual (o del de siempre, si no se puede)
fn del_tema<T>(leer: impl Fn(&Tema) -> T) -> T {
    match actual().read() {
        Ok(tema) => leer(&tema),
        Err(_) => leer(&de_fabrica()),
    }
}

pub fn fondo_ahora_suena() -> FondoAhoraSuena {
    del_tema(|tema| tema.fondo_ahora_suena)
}

/// Cuánto se ve la portada detrás de "Ahora suena" (0: nada, 1: entera)
pub fn luz_ahora_suena() -> f32 {
    del_tema(|tema| tema.luz_ahora_suena)
}

/// El fondo de las demás páginas (`Liso`: el color del tema)
pub fn fondo_paginas() -> FondoAhoraSuena {
    del_tema(|tema| tema.fondo_paginas)
}

pub fn luz_paginas() -> f32 {
    del_tema(|tema| tema.luz_paginas)
}

/// Las ventanitas y los menús
pub fn color_menu() -> Rgba {
    rgb(colores().menu)
}

/// La barra lateral: el color de las barras, tan tapado como diga el tema (y el vidrio)
pub fn fondo_barra_lateral() -> Rgba {
    con_vidrio(Rgba {
        a: del_tema(|tema| tema.barra_lateral),
        ..fondo_barras()
    })
}

pub fn barra_reproductor() -> BarraReproductor {
    del_tema(|tema| tema.barra_reproductor)
}

/// El fondo de la barra del reproductor, con su color y tan tapado como diga el tema (y
/// el vidrio)
pub fn fondo_barra_reproductor() -> Rgba {
    let barra = barra_reproductor();
    // El color propio de la barra es para el tema oscuro: en modo claro, el de las barras
    let color = barra
        .color
        .filter(|_| !modo_claro())
        .map_or_else(fondo_barras, rgb);
    con_vidrio(Rgba {
        a: barra.alfa,
        ..color
    })
}

/// El color de lo avanzado en la barra de progreso (y la del volumen)
pub fn color_progreso() -> Rgba {
    match del_tema(|tema| tema.progreso) {
        Progreso::Acento => acento(),
        Progreso::Blanco => texto(),
        Progreso::Color(color) => rgb(color),
    }
}

/// Lo redondeado de cada cosa, con el zoom puesto
pub fn radio_tarjeta() -> Pixels {
    z(del_tema(|tema| {
        tema.radios
            .tarjeta
    }))
}

pub fn radio_miniatura() -> Pixels {
    z(del_tema(|tema| {
        tema.radios
            .miniatura
    }))
}

pub fn radio_panel() -> Pixels {
    z(del_tema(|tema| {
        tema.radios
            .panel
    }))
}

pub fn radio_busqueda() -> Pixels {
    z(del_tema(|tema| {
        tema.radios
            .busqueda
    }))
}

/// Los botones y las opciones (sin radio en el tema: píldora)
pub fn radio_boton() -> Pixels {
    z(del_tema(|tema| {
        tema.radios
            .boton
    })
    .unwrap_or(999.0))
}

/// La portada grande de "Ahora suena" (como disco: redonda)
pub fn radio_portada(tamano: f32) -> Pixels {
    if del_tema(|tema| tema.portada_disco) {
        return z(tamano / 2.0);
    }
    z(del_tema(|tema| {
        tema.radios
            .portada
    })
    .min(tamano / 2.0))
}

/// Toda la interfaz en negrita
pub fn negrita() -> bool {
    del_tema(|tema| tema.negrita)
}

/// El tamaño de la letra de "Ahora suena" (sin el zoom) y su peso
pub fn letra_tamano() -> f32 {
    del_tema(|tema| {
        tema.letra
            .tamano
    })
}

pub fn letra_peso() -> gpui::FontWeight {
    del_tema(|tema| {
        tema.letra
            .peso
    })
}

/// Si la línea que suena lleva un halo del acento
pub fn letra_brillo() -> bool {
    del_tema(|tema| {
        tema.letra
            .brillo
    })
}

/// Cuánto se ve una línea de la letra que no suena. En claro, el negro apagado queda
/// gris clarito y se pierde en el blanco: ahí se apaga menos, para que todas se lean
/// (la que suena igual destaca en el acento).
pub fn opacidad_de_linea_apagada(opacidad: f32) -> f32 {
    if es_claro() {
        0.6 + 0.4 * opacidad
    } else {
        opacidad
    }
}

/// Cuánto se ve una línea y de qué tamaño (ver `Tema::linea`)
pub fn linea(distancia: isize) -> (f32, f32) {
    del_tema(|tema| tema.linea(distancia))
}

/// El título y el artista de "Ahora suena"
pub fn ahora_suena() -> AhoraSuena {
    del_tema(|tema| tema.ahora_suena)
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

    /// El contraste entre dos colores, como lo mide WCAG (1 a 21)
    fn contraste(a: u32, b: u32) -> f32 {
        let relativa = |color: u32| {
            let canal = |corrimiento: u32| {
                let valor = ((color >> corrimiento) & 0xff) as f32 / 255.0;
                if valor <= 0.03928 {
                    valor / 12.92
                } else {
                    ((valor + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * canal(16) + 0.7152 * canal(8) + 0.0722 * canal(0)
        };
        let (uno, otro) = (relativa(a), relativa(b));
        (uno.max(otro) + 0.05) / (uno.min(otro) + 0.05)
    }

    #[test]
    fn en_modo_claro_todos_los_temas_se_leen() {
        for tema in de_la_app() {
            let claro = aclarar_colores(tema.colores);
            let nombre = &tema.clave;
            assert!(
                luminancia(claro.fondo) > 0.85,
                "{nombre}: el fondo no es claro"
            );
            assert!(
                contraste(claro.texto, claro.fondo) >= 7.0,
                "{nombre}: el texto no se lee"
            );
            assert!(
                contraste(claro.texto_suave, claro.fondo) >= 4.5,
                "{nombre}: el texto suave no se lee"
            );
            assert!(
                contraste(claro.texto, claro.fondo_barras) >= 7.0,
                "{nombre}: el texto no se lee en las barras"
            );
            assert!(
                luminancia(claro.acento) <= 0.72,
                "{nombre}: el acento se pierde en el blanco"
            );
        }
    }

    #[test]
    fn el_modo_se_guarda_igual() {
        for modo in Modo::TODOS {
            assert_eq!(Modo::desde_clave(modo.clave()), Some(modo));
        }
        assert_eq!(Modo::desde_clave("otro"), None);
    }

    #[test]
    fn el_vidrio_se_guarda_y_tapa_menos_mientras_mas_transparente() {
        for vidrio in Vidrio::TODOS {
            assert_eq!(Vidrio::desde_clave(vidrio.clave()), Some(vidrio));
        }
        assert_eq!(Vidrio::desde_clave("otro"), None);
        let opacidades = Vidrio::TODOS.map(Vidrio::opacidad);
        assert!(opacidades.is_sorted_by(|a, b| a > b), "{opacidades:?}");
        assert!(
            opacidades
                .iter()
                .all(|opacidad| (0.0..1.0).contains(opacidad))
        );
    }

    #[test]
    fn todos_los_temas_de_la_app_se_leen_y_el_primero_es_el_de_siempre() {
        let temas = de_la_app();
        assert_eq!(temas.len(), ARCHIVOS.len());
        assert_eq!(temas[0].clave, POR_DEFECTO);
        let mut claves: Vec<&str> = temas
            .iter()
            .map(|tema| {
                tema.clave
                    .as_str()
            })
            .collect();
        claves.sort();
        claves.dedup();
        assert_eq!(claves.len(), temas.len());
        assert!(!claves.contains(&PROPIO));
    }

    #[test]
    fn en_cada_tema_el_texto_se_lee() {
        for tema in de_la_app() {
            let colores = tema.colores;
            let contraste = (luminancia(colores.texto) - luminancia(colores.fondo)).abs();
            assert!(contraste > 0.6, "{}: {contraste}", tema.nombre);
            assert!(
                !tema
                    .nombre
                    .is_empty()
                    && !tema
                        .descripcion
                        .is_empty(),
                "{}",
                tema.clave
            );
        }
    }

    #[test]
    fn la_barra_del_reproductor_trae_su_distribucion() {
        let busca = |clave: &str| {
            de_la_app()
                .iter()
                .find(|tema| tema.clave == clave)
                .unwrap()
                .barra_reproductor
        };
        // Un tema propio con los botones a la izquierda, la canción al centro en su
        // cajita y flotando con un ancho máximo
        let al_centro = leer_tema_propio(&json!({
            "fondo": "#000000", "texto": "#ffffff", "acento": "#00ff88",
            "barra_reproductor": {
                "flotante": true, "distribucion": "cancion_al_centro", "cajita": 0.1,
                "ancho_maximo": 1200
            }
        }))
        .unwrap()
        .barra_reproductor;
        assert_eq!(al_centro.distribucion, Distribucion::CancionAlCentro);
        assert_eq!(al_centro.cajita, 0.1);
        assert_eq!(al_centro.ancho_maximo, Some(1200.0));
        // Lo de siempre: la canción a la izquierda, sin cajita ni tope
        let siempre = busca("yourust");
        assert_eq!(siempre.distribucion, Distribucion::CancionALaIzquierda);
        assert_eq!(siempre.cajita, 0.0);
        assert_eq!(siempre.ancho_maximo, None);

        // En un tema propio, lo que no se entiende queda como siempre
        let raro = leer_tema_propio(&json!({
            "fondo": "#000000", "texto": "#ffffff", "acento": "#00ff88",
            "barra_reproductor": { "distribucion": "arriba", "cajita": 5, "ancho_maximo": 10 }
        }))
        .unwrap()
        .barra_reproductor;
        assert_eq!(raro.distribucion, Distribucion::CancionALaIzquierda);
        assert_eq!(raro.cajita, 1.0);
        assert_eq!(raro.ancho_maximo, Some(600.0));
    }

    #[test]
    fn los_temas_traen_lo_suyo() {
        let busca = |clave: &str| {
            de_la_app()
                .iter()
                .find(|tema| tema.clave == clave)
                .unwrap()
        };
        // El acento del escritorio y el de la portada
        assert_eq!(busca("ventanitas").acento, Acento::Sistema);
        assert_eq!(busca("yourust").acento, Acento::Portada);
        // Teto: la barra flotando como píldora, con la canción al centro
        let teto = busca("teto").barra_reproductor;
        assert!(teto.flotante);
        assert_eq!(teto.distribucion, Distribucion::CancionAlCentro);
        assert_eq!(teto.ancho_maximo, Some(1200.0));
        // Los de la app son de la casa: sin autores
        assert!(
            de_la_app()
                .iter()
                .all(|tema| tema
                    .autores
                    .is_empty())
        );
    }

    #[test]
    fn en_claro_el_vidrio_tapa_lo_suficiente_para_leer() {
        // En oscuro, tal cual
        assert_eq!(opacidad_en_el_modo(Vidrio::Maximo.opacidad(), false), 0.18);
        // En claro, aun con la máxima transparencia y un escritorio negro detrás, en
        // cada tema se leen el texto (4,5:1) y el texto suave (3:1)
        for tema in de_la_app() {
            let claro = aclarar_colores(tema.colores);
            for vidrio in Vidrio::TODOS {
                let opacidad = opacidad_en_el_modo(vidrio.opacidad(), true);
                let fondo = mezclar(0x000000, claro.fondo, opacidad);
                let nombre = format!("{} con {}", tema.clave, vidrio.nombre());
                assert!(contraste(claro.texto, fondo) >= 4.5, "{nombre}: el texto");
                assert!(
                    contraste(claro.texto_suave, fondo) >= 3.0,
                    "{nombre}: el texto suave"
                );
            }
        }
    }

    #[test]
    fn la_mica_se_guarda_por_su_clave_y_en_linux_no_hay() {
        for mica in Mica::TODOS {
            assert_eq!(Mica::desde_clave(mica.clave()), Some(mica));
        }
        assert_eq!(Mica::desde_clave("otra"), None);
        // En Linux no existe: aunque se pida, la ventana queda como sin Mica
        #[cfg(not(windows))]
        {
            poner_mica(Some(Mica::Normal));
            assert_eq!(mica(), None);
            poner_mica(None);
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
        assert_eq!(justo.nombre, "Tema propio");
        assert!(!justo.claro);
        assert_eq!(
            justo
                .colores
                .acento,
            0x00ff88
        );
        // Lo que no dice queda de fábrica
        assert_eq!(
            justo
                .letra
                .tamano,
            30.0
        );
        assert!(
            !justo
                .barra_reproductor
                .flotante
        );

        let con_extras = leer_tema_propio(&json!({
            "nombre": "Wal", "fondo": "#fafafa", "texto": "#111111", "acento": "portada",
            "superficie": "#eeeeee", "fondo_ahora_suena": "animado", "fondo_paginas": "degradado",
            "barra_reproductor": { "flotante": true, "radio": 30, "alto": 500 },
            "radios": { "boton": 4 },
            "letra": { "tamano": 99, "peso": "semibold", "siguientes": [[0.5, 2], [0.25, 4]] }
        }))
        .unwrap();
        assert_eq!(con_extras.nombre, "Wal");
        assert!(con_extras.claro);
        assert_eq!(con_extras.acento, Acento::Portada);
        assert_eq!(
            con_extras
                .colores
                .superficie,
            0xeeeeee
        );
        assert_eq!(con_extras.fondo_ahora_suena, FondoAhoraSuena::Animado);
        assert_eq!(con_extras.fondo_paginas, FondoAhoraSuena::Degradado);
        assert!(
            con_extras
                .barra_reproductor
                .flotante
        );
        assert_eq!(
            con_extras
                .barra_reproductor
                .alto,
            120.0
        );
        assert_eq!(
            con_extras
                .radios
                .boton,
            Some(4.0)
        );
        assert_eq!(
            con_extras
                .letra
                .tamano,
            72.0
        );
        assert_eq!(
            con_extras
                .letra
                .peso,
            FontWeight::SEMIBOLD
        );
        assert_eq!(
            con_extras
                .letra
                .siguientes,
            [
                (0.5, 2.0),
                (0.25, 4.0)
            ]
        );

        // Sin acento no es un tema
        assert!(leer_tema_propio(&json!({ "fondo": "#000000", "texto": "#ffffff" })).is_none());
    }

    #[test]
    fn cada_linea_se_ve_segun_su_escalera() {
        let tema = leer_tema_propio(&json!({
            "fondo": "#000000", "texto": "#ffffff", "acento": "#ff0000",
            "letra": {
                "apagado": 0.5,
                "pasadas": [[0.0, 0.0]],
                "siguientes": [[1.0, 0.0], [0.5, 0.0]],
                "escala_activa": 1.2, "escala_resto": 0.9
            }
        }))
        .unwrap();
        // La que suena, entera y más grande
        assert_eq!(tema.linea(0), (1.0, 1.2));
        // Las cantadas desaparecen
        assert_eq!(
            tema.linea(-1)
                .0,
            0.0
        );
        assert_eq!(
            tema.linea(-5)
                .0,
            0.0
        );
        // Las que vienen: su escalera por el apagado, y la última sigue
        assert_eq!(tema.linea(1), (0.5, 0.9));
        assert_eq!(
            tema.linea(2)
                .0,
            0.25
        );
        assert_eq!(
            tema.linea(9)
                .0,
            0.25
        );
        // Con desenfoque se apaga un poco más (no hay desenfoque de verdad)
        let borroso = leer_tema_propio(&json!({
            "fondo": "#000000", "texto": "#ffffff", "acento": "#ff0000",
            "letra": { "apagado": 1.0, "siguientes": [[1.0, 5.0]] }
        }))
        .unwrap();
        assert!(
            borroso
                .linea(1)
                .0
                < 1.0
        );
    }

    #[test]
    fn el_acento_de_kde() {
        let kdeglobals = "[General]\nAccentColor=61,174,233\nColorScheme=Teto\n";
        assert_eq!(leer_acento_de_kde(kdeglobals), Some(0x3daee9));
        // Windows lo guarda al revés, con la opacidad adelante
        assert_eq!(acento_de_windows(0xffe9ae3d), 0x3daee9);
        assert_eq!(leer_acento_de_kde("[General]\nColorScheme=Teto\n"), None);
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
