// El ícono en la bandeja del sistema (el panel de KDE), sin GTK: se habla directo por
// D-Bus con zbus, como lo hacen las apps de KDE.
//
// - StatusNotifierItem (`/StatusNotifierItem`): el ícono, con la canción en su globito.
//   Clic: trae la ventana (o la esconde, si ya estaba al frente). Clic del medio: play / pausa. Ruedita: sube o baja el volumen.
// - Su menú (`/MenuBar`, el protocolo dbusmenu): Reproducir o Pausar, Siguiente,
//   Anterior, Mostrar yourust y Salir.
//
// Todo corre en un hilo propio (zbus es asíncrono: `zbus::block_on`). Lo que se aprieta
// llega a la app como un `Pedido`, por el mismo canal que las teclas multimedia; la app
// le cuenta a la bandeja qué suena por `Bandeja::contar`.
//
// El ícono se pide por su nombre ("yourust"): lo instala `scripts/instalar-icono.sh`.
//
// Al iniciar sesión, yourust puede abrir antes que el panel de KDE: si todavía no hay
// quien muestre el ícono, se reintenta un rato. Mientras el ícono no esté puesto, la
// app no se esconde en la bandeja (no habría cómo volver a abrirla).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use async_channel::{Receiver, Sender as SenderAsincrono, unbounded};
use zbus::object_server::SignalEmitter;
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

use crate::mpris::Pedido;

const RUTA_ICONO: &str = "/StatusNotifierItem";
const RUTA_MENU: &str = "/MenuBar";

/// Cuántas veces se intenta poner el ícono, y cuánto se espera entre una y otra
/// (en total, un minuto: lo que puede tardar el panel al iniciar sesión)
const INTENTOS: u32 = 30;
const ENTRE_INTENTOS: Duration = Duration::from_secs(2);

/// Lo que la app le cuenta a la bandeja
#[derive(Clone, Debug, PartialEq)]
pub enum Cambio {
    Cancion { titulo: String, artista: String },
    Sonando(bool),
}

/// Para contarle cosas a la bandeja (si se pudo poner)
pub struct Bandeja {
    cambios: SenderAsincrono<Cambio>,
    /// Si el ícono ya está en el panel
    puesta: Arc<AtomicBool>,
}

impl Bandeja {
    /// Pone el ícono en su propio hilo. Si no hay bandeja (otro escritorio, sin D-Bus),
    /// queda en el registro y la app sigue igual.
    pub fn iniciar(pedidos: Sender<Pedido>) -> Self {
        let (cambios, recibidos) = unbounded();
        let puesta = Arc::new(AtomicBool::new(false));
        let avisar = puesta.clone();
        let resultado = std::thread::Builder::new()
            .name("bandeja".into())
            .spawn(move || {
                if let Err(error) = zbus::block_on(correr(pedidos, recibidos, &avisar)) {
                    log::warn!("sin ícono en la bandeja: {error}");
                }
                avisar.store(false, Ordering::Relaxed);
            });
        if let Err(error) = resultado {
            log::warn!("no se pudo crear el hilo de la bandeja: {error}");
        }
        Self { cambios, puesta }
    }

    /// Si el ícono está en el panel (y se puede volver a abrir la ventana desde ahí)
    pub fn puesta(&self) -> bool {
        self.puesta
            .load(Ordering::Relaxed)
    }

    pub fn contar(&self, cambio: Cambio) {
        // Solo falla si el hilo de la bandeja terminó (eso ya quedó en el registro)
        let _ = self
            .cambios
            .try_send(cambio);
    }
}

async fn correr(
    pedidos: Sender<Pedido>,
    cambios: Receiver<Cambio>,
    puesta: &AtomicBool,
) -> zbus::Result<()> {
    let nombre = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let conexion = zbus::connection::Builder::session()
        .name(nombre.as_str())
        .serve_at(
            RUTA_ICONO,
            Icono {
                pedidos: pedidos.clone(),
                titulo: String::new(),
                artista: String::new(),
            },
        )
        .serve_at(
            RUTA_MENU,
            Menu {
                pedidos,
                sonando: false,
                revision: 1,
            },
        )
        .build()
        .await?;

    // Que el panel sepa que hay un ícono nuevo. Si el panel todavía no abre (recién
    // se inició sesión), se espera un poco y se vuelve a intentar. El hilo se puede
    // dormir: los pedidos de D-Bus los atiende zbus en su propio hilo.
    let mut intento = 1;
    loop {
        let registro = conexion
            .call_method(
                Some("org.kde.StatusNotifierWatcher"),
                "/StatusNotifierWatcher",
                Some("org.kde.StatusNotifierWatcher"),
                "RegisterStatusNotifierItem",
                &(nombre.as_str(),),
            )
            .await;
        match registro {
            Ok(_) => break,
            Err(error) if intento >= INTENTOS => return Err(error),
            Err(error) => {
                log::debug!("la bandeja todavía no está (intento {intento}): {error}");
                intento += 1;
                std::thread::sleep(ENTRE_INTENTOS);
            }
        }
    }
    puesta.store(true, Ordering::Relaxed);
    log::info!("ícono en la bandeja listo");

    let icono = conexion
        .object_server()
        .interface::<_, Icono>(RUTA_ICONO)
        .await?;
    let menu = conexion
        .object_server()
        .interface::<_, Menu>(RUTA_MENU)
        .await?;
    while let Ok(cambio) = cambios
        .recv()
        .await
    {
        match cambio {
            Cambio::Cancion { titulo, artista } => {
                {
                    let mut datos = icono
                        .get_mut()
                        .await;
                    datos.titulo = titulo;
                    datos.artista = artista;
                }
                Icono::new_tool_tip(icono.signal_emitter()).await?;
                Icono::new_title(icono.signal_emitter()).await?;
            }
            Cambio::Sonando(sonando) => {
                let revision = {
                    let mut datos = menu
                        .get_mut()
                        .await;
                    datos.sonando = sonando;
                    datos.revision += 1;
                    datos.revision
                };
                Menu::layout_updated(menu.signal_emitter(), revision, 0).await?;
            }
        }
    }
    Ok(())
}

// ---- El ícono ------------------------------------------------------------------

/// El globito del ícono: el nombre de su ícono, sus imágenes (ninguna: se usa el
/// nombre), el título y el detalle
type Globito = (String, Vec<(i32, i32, Vec<u8>)>, String, String);

struct Icono {
    pedidos: Sender<Pedido>,
    titulo: String,
    artista: String,
}

impl Icono {
    fn pedir(&self, pedido: Pedido) {
        let _ = self
            .pedidos
            .send(pedido);
    }
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Icono {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "yourust"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        if self
            .titulo
            .is_empty()
        {
            "yourust".to_owned()
        } else {
            format!("{} — {}", self.titulo, self.artista)
        }
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        "yourust"
    }

    /// El globito al pasar el mouse: la canción y el artista
    #[zbus(property)]
    fn tool_tip(&self) -> Globito {
        let (titulo, detalle) = if self
            .titulo
            .is_empty()
        {
            ("yourust".to_owned(), String::new())
        } else {
            (
                self.titulo
                    .clone(),
                self.artista
                    .clone(),
            )
        };
        ("yourust".to_owned(), Vec::new(), titulo, detalle)
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(RUTA_MENU).expect("la ruta del menú es válida")
    }

    /// Clic: traer la ventana, o esconderla si ya está al frente
    fn activate(&self, _x: i32, _y: i32) {
        self.pedir(Pedido::MostrarOEsconder);
    }

    /// Clic del medio: play / pausa
    fn secondary_activate(&self, _x: i32, _y: i32) {
        self.pedir(Pedido::PlayPausa);
    }

    /// La ruedita encima del ícono: el volumen
    fn scroll(&self, delta: i32, orientacion: &str) {
        if !orientacion.eq_ignore_ascii_case("vertical") || delta == 0 {
            return;
        }
        self.pedir(if delta > 0 {
            Pedido::SubirVolumen
        } else {
            Pedido::BajarVolumen
        });
    }

    #[zbus(signal)]
    async fn new_tool_tip(emisor: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_title(emisor: &SignalEmitter<'_>) -> zbus::Result<()>;
}

// ---- El menú (dbusmenu) ---------------------------------------------------------

/// Las opciones del menú, por su número
const PLAY_PAUSA: i32 = 1;
const SIGUIENTE: i32 = 2;
const ANTERIOR: i32 = 3;
const SEPARADOR: i32 = 4;
const MOSTRAR: i32 = 5;
const SALIR: i32 = 6;

struct Menu {
    pedidos: Sender<Pedido>,
    /// Para que la primera opción diga "Pausar" o "Reproducir"
    sonando: bool,
    /// Sube cada vez que cambia el menú
    revision: u32,
}

type Propiedades = HashMap<String, OwnedVariant>;

fn valor<'a>(valor: impl Into<Variant<'a>>) -> OwnedVariant {
    valor
        .into()
        .try_to_owned()
        .expect("un valor simple siempre se puede copiar")
}

impl Menu {
    /// Las opciones, en orden: su número y sus propiedades
    fn opciones(&self) -> Vec<(i32, Propiedades)> {
        let opcion = |etiqueta: &str, icono: &str| {
            HashMap::from([
                ("label".to_owned(), valor(etiqueta)),
                ("icon-name".to_owned(), valor(icono)),
            ])
        };
        let play_pausa = if self.sonando {
            opcion("Pausar", "media-playback-pause")
        } else {
            opcion("Reproducir", "media-playback-start")
        };
        vec![
            (PLAY_PAUSA, play_pausa),
            (SIGUIENTE, opcion("Siguiente", "media-skip-forward")),
            (ANTERIOR, opcion("Anterior", "media-skip-backward")),
            (
                SEPARADOR,
                HashMap::from([("type".to_owned(), valor("separator"))]),
            ),
            (MOSTRAR, opcion("Mostrar yourust", "yourust")),
            (SALIR, opcion("Salir", "application-exit")),
        ]
    }

    /// Lo que hace cada opción
    fn elegir(&self, numero: i32) {
        let pedido = match numero {
            PLAY_PAUSA => Pedido::PlayPausa,
            SIGUIENTE => Pedido::Siguiente,
            ANTERIOR => Pedido::Anterior,
            MOSTRAR => Pedido::Mostrar,
            SALIR => Pedido::Salir,
            _ => return,
        };
        let _ = self
            .pedidos
            .send(pedido);
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    /// El menú entero: la raíz (0) con las opciones adentro
    fn get_layout(
        &self,
        _padre: i32,
        _profundidad: i32,
        _propiedades: Vec<String>,
    ) -> (u32, (i32, Propiedades, Vec<OwnedVariant>)) {
        let hijos = self
            .opciones()
            .into_iter()
            .map(|(numero, propiedades)| valor((numero, propiedades, Vec::<OwnedVariant>::new())))
            .collect();
        let raiz = HashMap::from([("children-display".to_owned(), valor("submenu"))]);
        (self.revision, (0, raiz, hijos))
    }

    fn get_group_properties(
        &self,
        numeros: Vec<i32>,
        _propiedades: Vec<String>,
    ) -> Vec<(i32, Propiedades)> {
        self.opciones()
            .into_iter()
            .filter(|(numero, _)| numeros.is_empty() || numeros.contains(numero))
            .collect()
    }

    fn event(&self, numero: i32, evento: &str, _datos: OwnedVariant, _hora: u32) {
        if evento == "clicked" {
            self.elegir(numero);
        }
    }

    fn event_group(&self, eventos: Vec<(i32, String, OwnedVariant, u32)>) -> Vec<i32> {
        for (numero, evento, _, _) in &eventos {
            if evento == "clicked" {
                self.elegir(*numero);
            }
        }
        Vec::new()
    }

    fn about_to_show(&self, _numero: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _numeros: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(signal)]
    async fn layout_updated(
        emisor: &SignalEmitter<'_>,
        revision: u32,
        padre: i32,
    ) -> zbus::Result<()>;
}
