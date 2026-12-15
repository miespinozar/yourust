// Vista principal: arma la ventana con sus tres partes
// (barra lateral, contenido y reproductor) y guarda en qué página estamos
// y qué hay en la cola.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, Bounds, Context, Entity, Focusable, Image, IntoElement, Pixels, Point, Render,
    ScrollHandle, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowHandle, WindowOptions, div, point, prelude::*, px, size,
};

use crate::ajustes::Ajustes;
use crate::artista::{self, Artista};
use crate::atajos;
use crate::audio::{Audio, Fase};
use crate::bandeja::{Bandeja, Cambio};
use crate::biblioteca::{self, Biblioteca, Destino, Tarjeta};
use crate::cache;
use crate::cancion::Cancion;
use crate::cola::{Cola, Repetir};
use crate::enlace::{self, Enlace};
use crate::entrar;
use crate::escuchas::{self, Escucha};
use crate::fondo::{self, Paleta};
use crate::iconos::Icono;
use crate::inicio_sesion;
use crate::innertube::{self, Album, Resultados};
use crate::letras::{self, Letra};
use crate::mpris::{Mpris, Pedido};
use crate::notificaciones;
use crate::portadas::{self, Portadas};
use crate::reanudar::Puntos;
use crate::sesion::{self, Cuenta};
use crate::solver;
use crate::tema;
use crate::tramo::Tramo;
use crate::vistas::barra_reproductor::Deslizador;
use crate::vistas::caja_texto::{CajaTexto, Enviado};
use crate::vistas::mini::MiniReproductor;
use crate::vistas::{
    ahora_suena, artista as vista_artista, barra_lateral, barra_reproductor, barra_titulo,
    contenido, dialogo, marco, playlist as vista_playlist, podcast as vista_podcast,
};

mod explorar;
mod historial;
mod playlists;
mod podcasts;
mod reproduccion;
mod ventana;

pub use explorar::{EstadoAnimo, EstadoExplorar};
pub use historial::EstadoHistorial;
pub use playlists::{Dialogo, EstadoPlaylist, PlaylistAbierta};
pub use podcasts::EstadoPodcast;

// ---- Páginas -----------------------------------------------------------------

/// Las páginas a las que se llega desde la barra lateral
/// (y "Ahora suena", que se abre desde el reproductor de abajo)
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pagina {
    Inicio,
    Buscar,
    Explorar,
    Biblioteca,
    AhoraSuena,
    /// La página de un artista (ver `artista`)
    Artista,
    /// La página de una playlist (ver app/playlists.rs)
    Playlist,
    /// La página de un ánimo o género, que se abre desde Explorar
    Animo,
    /// Lo último que escuchó la cuenta, que se abre desde la Biblioteca
    Historial,
    /// La página de un podcast (ver app/podcasts.rs)
    Podcast,
}

impl Pagina {
    pub const TODAS: [Pagina; 4] = [
        Pagina::Inicio,
        Pagina::Buscar,
        Pagina::Explorar,
        Pagina::Biblioteca,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Pagina::Inicio => "Inicio",
            Pagina::Buscar => "Buscar",
            Pagina::Explorar => "Explorar",
            Pagina::Biblioteca => "Biblioteca",
            Pagina::AhoraSuena => "Ahora suena",
            Pagina::Artista => "Artista",
            Pagina::Playlist => "Playlist",
            Pagina::Animo => "Explorar",
            Pagina::Historial => "Historial",
            Pagina::Podcast => "Podcast",
        }
    }

    pub fn icono(self) -> Icono {
        match self {
            Pagina::Inicio => Icono::Inicio,
            Pagina::Buscar => Icono::Buscar,
            Pagina::Explorar => Icono::Explorar,
            Pagina::Biblioteca => Icono::Biblioteca,
            Pagina::AhoraSuena => Icono::Volumen,
            Pagina::Artista => Icono::Explorar,
            Pagina::Playlist => Icono::Biblioteca,
            Pagina::Animo => Icono::Explorar,
            Pagina::Historial => Icono::Historial,
            Pagina::Podcast => Icono::Biblioteca,
        }
    }
}

/// En qué anda la página de artista
pub enum EstadoArtista {
    Nada,
    Cargando(String),
    Listo(Arc<Artista>),
    Error(String),
}

// ---- Estado de la app --------------------------------------------------------

/// Tamaño del mini reproductor
const MINI_ANCHO: f32 = 380.0;
const MINI_ALTO: f32 = 132.0;

/// Cada cuánto se mira el motor de audio para redibujar el reproductor
const REFRESCO: Duration = Duration::from_millis(200);

/// Y mientras "Ahora suena" muestra una letra palabra por palabra, para que la palabra
/// que suena se vea llenándose sin saltos
const REFRESCO_KARAOKE: Duration = Duration::from_millis(50);

/// Cuánto sube o baja el volumen cada paso de la ruedita del mouse
const PASO_VOLUMEN: f32 = 0.05;

/// "Anterior" vuelve al inicio de la canción si ya pasó este tiempo;
/// si no, va a la canción de antes (como en casi todos los reproductores)
const REINICIAR_DESDE: Duration = Duration::from_secs(3);

/// Para abrir la app con un álbum o canción ya cargado (útil al probar):
/// `YOURUST_VIDEO="https://music.youtube.com/playlist?list=…" cargo run`.
/// Lo mismo se puede hacer pegando el link en la búsqueda.
const VARIABLE_ENLACE: &str = "YOURUST_VIDEO";

/// En qué anda la letra de una canción
pub enum EstadoLetra {
    Buscando,
    /// Lo que encontró LRCLib (`None`: la canción no tiene letra ahí)
    Lista(Option<Arc<Letra>>),
    Fallo(String),
}

/// En qué anda la cuenta de YouTube
pub enum EstadoCuenta {
    SinSesion,
    /// La ventanita de Google está abierta
    Entrando,
    /// Ya hay sesión; preguntando el nombre y si tiene Premium
    Revisando,
    Lista(Cuenta),
    Error(String),
    /// Google cerró la sesión (se confirmó dos veces): hay que entrar de nuevo
    SesionCerrada,
}

/// En qué anda la biblioteca de la cuenta (ver biblioteca.rs)
pub enum EstadoBiblioteca {
    /// Sin sesión: no hay biblioteca
    Nada,
    Cargando,
    /// En una caja: es grande, y las otras dos no traen nada
    Lista(Box<Biblioteca>),
}

/// En qué anda la búsqueda
pub enum Busqueda {
    /// Todavía no se busca nada
    Nada,
    /// Esperando a YouTube Music
    Buscando(String),
    /// Lo que encontró
    Lista {
        texto: String,
        resultados: Resultados,
    },
    Error(String),
}

pub struct Yourust {
    pub pagina: Pagina,
    pub audio: Audio,
    /// Las canciones por tocar y cuál suena
    pub cola: Cola,
    /// Un mensaje para mostrar abajo del título (cargando el álbum, un link raro…)
    pub aviso: Option<String>,
    /// Las portadas que ya llegaron (ver portadas.rs)
    pub portadas: Portadas,
    /// La caja de texto de la página Buscar
    pub caja: Entity<CajaTexto>,
    /// Las teclas multimedia y el reproductor del panel de KDE (`None` si no hay D-Bus)
    mpris: Option<Mpris>,
    /// Lo que pide el sistema y necesita la cola o la ventana (siguiente, anterior…)
    pedidos_del_sistema: Option<Receiver<Pedido>>,
    /// El ícono de la bandeja (ver bandeja.rs)
    bandeja: Bandeja,
    /// Si la ventana está al frente
    ventana_al_frente: bool,
    /// Lo último que se le contó a la bandeja: la canción (por título y artista) y si
    /// sonaba, para contar solo lo que cambia
    contado_a_la_bandeja: (Option<String>, Option<bool>),
    pub busqueda: Busqueda,
    /// La cuenta de YouTube (ver sesion.rs)
    pub cuenta: EstadoCuenta,
    /// Las canciones que te gustan, tus playlists y álbumes, y el inicio de la cuenta
    pub biblioteca: EstadoBiblioteca,
    /// La página donde se estaba antes de abrir "Ahora suena" (para volver)
    pub pagina_anterior: Pagina,
    /// La página de artista que se ve (ver artista.rs)
    pub artista: EstadoArtista,
    /// Los artistas ya pedidos, para volver a ellos sin esperar
    artistas: HashMap<String, Arc<Artista>>,
    /// Los artistas de antes, para "← Volver" (de un artista a uno parecido y de vuelta)
    artistas_anteriores: Vec<String>,
    /// Dónde se estaba antes de abrir el primer artista
    pagina_antes_del_artista: Pagina,
    /// La página de playlist que se ve (ver app/playlists.rs)
    pub playlist: EstadoPlaylist,
    /// Dónde se estaba antes de abrir la playlist (para "← Volver")
    pagina_antes_de_la_playlist: Pagina,
    /// La página Explorar (ver app/explorar.rs)
    pub explorar: EstadoExplorar,
    /// Si en Explorar se ven todos los estrenos o solo los destacados
    pub todos_los_estrenos: bool,
    /// La página de un ánimo o género
    pub animo: EstadoAnimo,
    /// Dónde se estaba antes de abrir el ánimo (para "← Volver")
    pagina_antes_del_animo: Pagina,
    /// La ventanita abierta encima de todo, si hay una (agregar, nueva, renombrar…)
    pub dialogo: Option<Dialogo>,
    /// Qué pasa al terminar una canción (ver app/reproduccion.rs)
    pub repetir: Repetir,
    /// Si las colas suenan mezcladas
    pub aleatorio: bool,
    /// El orden de la cola antes de mezclarla, para volver a él al apagar el aleatorio
    orden_original: Option<Vec<Cancion>>,
    /// Si el aleatorio mete canciones parecidas a la cola (ver app/reproduccion.rs)
    pub aleatorio_inteligente: bool,
    /// La canción (por video) cuyas parecidas se pidieron: solo esas se meten
    parecidas_pedidas: Option<String>,
    /// Repetir de A a B: el tramo marcado, si hay (ver tramo.rs)
    tramo: Option<Tramo>,
    /// El menú del clic derecho en la barra de progreso, si está abierto: dónde se
    /// abrió y qué punto de la canción marcó
    pub menu_tramo: Option<(Point<Pixels>, Duration)>,
    /// El temporizador "al terminar esta canción"
    pub parar_al_terminar: bool,
    /// La caja del nombre en las ventanitas de playlist nueva y renombrar
    pub caja_nombre: Entity<CajaTexto>,
    /// Las letras ya pedidas, por video
    pub letras: HashMap<String, EstadoLetra>,
    /// El scroll de la letra en "Ahora suena", y la línea que se dejó al centro
    pub scroll_letra: ScrollHandle,
    linea_centrada: Option<(String, usize)>,
    /// Dónde quedó dibujada cada barra en la pantalla, para saber
    /// a qué punto de la barra corresponde un clic (ver `deslizador`)
    pub limites_progreso: Rc<Cell<Bounds<Pixels>>>,
    pub limites_volumen: Rc<Cell<Bounds<Pixels>>>,
    /// Y dónde quedó cada barra del ecualizador
    pub limites_bandas: Rc<[Cell<Bounds<Pixels>>; 10]>,
    /// Los colores de cada portada, para el fondo animado (por la misma clave que la portada)
    paletas: HashMap<String, Paleta>,
    /// Desde cuándo corre la app: el reloj del fondo animado
    inicio: Instant,
    /// La ventana del mini reproductor, si se abrió
    mini: Option<WindowHandle<MiniReproductor>>,
    /// La canción que se le está contando a YouTube (ver escuchas.rs)
    escucha: Option<Escucha>,
    /// La página Historial (ver app/historial.rs)
    pub historial: EstadoHistorial,
    /// La página de un podcast (ver app/podcasts.rs)
    pub podcast: EstadoPodcast,
    /// Dónde se estaba antes de abrir el podcast (para "← Volver")
    pagina_antes_del_podcast: Pagina,
    /// Si se están pidiendo más episodios del podcast (para no pedirlos dos veces)
    pub trayendo_episodios: bool,
    /// Dónde quedó cada episodio largo, para retomarlo (ver reanudar.rs)
    reanudar: Puntos,
    /// Cuándo se guardó eso por última vez, y si cambió desde entonces
    reanudar_guardado: Instant,
    reanudar_sin_guardar: bool,
    /// La ventana grande, si está abierta (cuando la app está en la bandeja, no hay).
    /// Ver app/ventana.rs.
    ventana: Option<AnyWindowHandle>,
    /// Si la ventana grande se está abriendo (para no abrir dos)
    abriendo_ventana: bool,
    /// El tamaño y lugar de la ventana grande, para reabrirla igual desde la bandeja
    limites_ventana: Option<WindowBounds>,
    /// Que la X esconda la ventana en la bandeja en vez de cerrar la app
    cerrar_a_la_bandeja: bool,
    /// Si yourust se abre al iniciar sesión (ver inicio_sesion.rs)
    al_iniciar_sesion: bool,
    /// Las canciones cuyo me gusta se le está mandando a YouTube (por video),
    /// para no mandar otro cambio de la misma antes de que responda
    me_gusta_enviando: HashSet<String>,
}

impl Yourust {
    /// La app, sin ventana todavía: la ventana se abre aparte (ver app/ventana.rs), así
    /// la app sigue viva y sonando aunque la ventana se cierre a la bandeja
    pub fn new(cx: &mut Context<Self>) -> Self {
        let audio = Audio::iniciar();
        // Lo que se dejó puesto la vez anterior (repetir, aleatorio, saltar silencios)
        let ajustes = Ajustes::cargar();
        audio.saltar_silencios(ajustes.saltar_silencios);
        audio.velocidad(ajustes.velocidad, ajustes.mantener_tono, ajustes.semitonos);
        audio.crossfade(ajustes.crossfade_s);
        tema::poner_tema(&ajustes.tema);
        tema::poner_acento_propio(ajustes.acento_propio);
        tema::poner_fuente_propia(ajustes.fuente);
        tema::poner_efecto_propio(
            ajustes
                .efecto_letra
                .as_deref()
                .and_then(tema::EfectoLetra::desde_clave),
        );
        tema::poner_zoom(ajustes.zoom);
        audio
            .estado
            .ecualizador
            .poner(ajustes.ecualizador);
        Self::vigilar_audio(&audio, cx);
        Self::mantener_sesion(cx);

        // Lo que pide el sistema (teclas multimedia, la bandeja, los atajos globales)
        // llega todo por el mismo canal
        let (pedidos, pedidos_del_sistema) = channel();
        // Teclas multimedia y el reproductor del panel (MPRIS)
        let mpris = Mpris::iniciar(audio.clone(), pedidos.clone());
        // El ícono en la bandeja y los atajos de teclado globales
        let bandeja = Bandeja::iniciar(pedidos.clone());
        atajos::iniciar(pedidos);
        let pedidos_del_sistema = Some(pedidos_del_sistema);

        // La caja de la búsqueda: al apretar Enter, busca lo que tenga
        let caja =
            cx.new(|cx| CajaTexto::new("Busca canciones o álbumes, o pega un link de YouTube", cx));
        cx.subscribe(&caja, |app, caja, _: &Enviado, cx| {
            let texto = caja
                .read(cx)
                .texto();
            app.buscar(&texto, cx);
        })
        .detach();

        // La caja del nombre de una playlist: Enter es como apretar "Crear" o "Guardar"
        let caja_nombre = cx.new(|cx| CajaTexto::new("Nombre de la playlist", cx));
        cx.subscribe(&caja_nombre, |app, _, _: &Enviado, cx| {
            app.confirmar_dialogo(cx)
        })
        .detach();

        let mut app = Self {
            pagina: Pagina::Inicio,
            audio,
            cola: Cola::de_una(Cancion::gymnopedie()),
            aviso: None,
            portadas: Portadas::default(),
            caja,
            mpris,
            pedidos_del_sistema,
            bandeja,
            ventana_al_frente: false,
            contado_a_la_bandeja: (None, None),
            busqueda: Busqueda::Nada,
            cuenta: EstadoCuenta::SinSesion,
            biblioteca: EstadoBiblioteca::Nada,
            pagina_anterior: Pagina::Inicio,
            artista: EstadoArtista::Nada,
            artistas: HashMap::new(),
            artistas_anteriores: Vec::new(),
            pagina_antes_del_artista: Pagina::Inicio,
            playlist: EstadoPlaylist::Nada,
            pagina_antes_de_la_playlist: Pagina::Inicio,
            dialogo: None,
            repetir: ajustes.repetir,
            aleatorio: ajustes.aleatorio,
            orden_original: None,
            aleatorio_inteligente: ajustes.aleatorio_inteligente,
            parecidas_pedidas: None,
            tramo: None,
            menu_tramo: None,
            parar_al_terminar: false,
            caja_nombre,
            explorar: EstadoExplorar::Nada,
            todos_los_estrenos: false,
            animo: EstadoAnimo::Nada,
            pagina_antes_del_animo: Pagina::Explorar,
            letras: HashMap::new(),
            scroll_letra: ScrollHandle::new(),
            linea_centrada: None,
            limites_progreso: Rc::default(),
            limites_volumen: Rc::default(),
            limites_bandas: Rc::default(),
            paletas: HashMap::new(),
            inicio: Instant::now(),
            mini: None,
            escucha: None,
            historial: EstadoHistorial::Nada,
            podcast: EstadoPodcast::Nada,
            pagina_antes_del_podcast: Pagina::Inicio,
            trayendo_episodios: false,
            reanudar: Puntos::cargar(),
            reanudar_guardado: Instant::now(),
            reanudar_sin_guardar: false,
            ventana: None,
            abriendo_ventana: false,
            limites_ventana: None,
            cerrar_a_la_bandeja: ajustes.cerrar_a_la_bandeja,
            al_iniciar_sesion: inicio_sesion::prendido(),
            me_gusta_enviando: HashSet::new(),
        };

        // Si ya había entrado antes, la sesión está en el llavero
        if sesion::cargar().is_some() {
            app.revisar_cuenta(cx);
        }

        // Dejar listo lo de YouTube mientras se mira la app (como ytm-rs):
        // así la primera canción no espera la página de music.youtube.com
        cx.background_spawn(async { innertube::precalentar() })
            .detach();

        // Y si la caché pasó sus topes, botar lo que hace más tiempo no se usa
        cx.background_spawn(async {
            cache::recortar(cache::PORTADAS, cache::TOPE_PORTADAS);
            cache::recortar(cache::CANCIONES, cache::TOPE_CANCIONES);
            cache::recortar(cache::LETRAS, cache::TOPE_LETRAS);
        })
        .detach();

        // Si vino un link, cargar su álbum o canción (si no, queda la Gymnopédie)
        if let Ok(texto) = std::env::var(VARIABLE_ENLACE)
            && !texto
                .trim()
                .is_empty()
        {
            match enlace::leer(&texto) {
                Some(enlace) => app.cargar_enlace(enlace, false, cx),
                None => app.aviso = Some(format!("No entendí el link de {VARIABLE_ENLACE}")),
            }
        }
        app
    }

    /// Pregunta a YouTube qué trae el link, en segundo plano, y lo deja en la cola.
    /// `tocar`: que empiece a sonar apenas llegue (si no, solo queda preparada).
    fn cargar_enlace(&mut self, enlace: Enlace, tocar: bool, cx: &mut Context<Self>) {
        self.aviso = Some("Cargando el link…".into());

        let tarea = cx.background_spawn(async move {
            Cola::desde_enlace(&enlace).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                match resultado {
                    Ok(cola) => {
                        log::info!(
                            "cola: {} canciones de {}",
                            cola.canciones
                                .len(),
                            cola.titulo
                                .as_deref()
                                .unwrap_or("un video")
                        );
                        app.cambiar_cola(cola, cx);
                        app.aviso = None;
                        app.pedir_portadas(cx);
                        if tocar {
                            app.tocar_actual();
                        } else {
                            // Dejar lista la primera, para que al darle play suene altiro
                            app.preparar_actual();
                        }
                        // Un link de una sola canción sigue con su radio
                        app.pedir_radio(cx);
                    }
                    Err(error) => {
                        log::error!("no se pudo cargar el link: {error}");
                        app.aviso = Some(format!("No se pudo cargar el link: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Cambia de página y pide redibujar. En Buscar, el cursor queda en la caja.
    pub fn ir_a(&mut self, pagina: Pagina, window: &mut Window, cx: &mut Context<Self>) {
        self.pagina = pagina;
        if pagina == Pagina::Buscar {
            self.enfocar_busqueda(window, cx);
        }
        if pagina == Pagina::Explorar {
            self.pedir_explorar_si_falta(cx);
        }
        cx.notify();
    }

    // ---- Ahora suena ----

    /// Abre "Ahora suena", o vuelve a la página de antes si ya estaba abierta
    pub fn alternar_ahora_suena(&mut self, cx: &mut Context<Self>) {
        if self.pagina == Pagina::AhoraSuena {
            self.pagina = self.pagina_anterior;
        } else {
            self.pagina_anterior = self.pagina;
            self.pagina = Pagina::AhoraSuena;
            // Que la línea actual quede al centro apenas se dibuje
            self.linea_centrada = None;
            self.pedir_letra_actual(cx);
        }
        cx.notify();
    }

    /// Cómo va la letra de la canción actual (`None` si no es de YouTube)
    /// Si "Ahora suena" está mostrando una letra palabra por palabra
    fn karaoke_a_la_vista(&self) -> bool {
        self.pagina == Pagina::AhoraSuena
            && matches!(
                self.estado_letra(),
                Some(EstadoLetra::Lista(Some(letra))) if letra
                    .lineas
                    .iter()
                    .any(|linea| !linea.palabras.is_empty())
            )
    }

    pub fn estado_letra(&self) -> Option<&EstadoLetra> {
        let video_id = self
            .cola
            .actual()?
            .video_id()?;
        self.letras
            .get(video_id)
    }

    /// Pide a LRCLib (o a la caché) la letra de la canción actual, si no se pidió ya
    fn pedir_letra_actual(&mut self, cx: &mut Context<Self>) {
        let Some(cancion) = self
            .cola
            .actual()
            .cloned()
        else {
            return;
        };
        let Some(video_id) = cancion
            .video_id()
            .map(str::to_owned)
        else {
            return;
        };
        if self
            .letras
            .contains_key(&video_id)
        {
            return;
        }
        self.letras
            .insert(video_id.clone(), EstadoLetra::Buscando);

        let tarea = cx.background_spawn(async move {
            letras::buscar(&cancion).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                let estado = match resultado {
                    Ok(letra) => EstadoLetra::Lista(letra.map(Arc::new)),
                    Err(error) => {
                        log::warn!("no se pudo buscar la letra: {error}");
                        EstadoLetra::Fallo(error)
                    }
                };
                app.letras
                    .insert(video_id, estado);
                app.linea_centrada = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// Mientras "Ahora suena" está abierta: pide la letra si cambió la canción y
    /// deja al centro la línea que se está cantando cuando cambia
    fn seguir_letra(&mut self, cx: &mut Context<Self>) {
        if self.pagina != Pagina::AhoraSuena {
            return;
        }
        self.pedir_letra_actual(cx);

        let Some(video_id) = self
            .cola
            .actual()
            .and_then(Cancion::video_id)
            .map(str::to_owned)
        else {
            return;
        };
        let Some(EstadoLetra::Lista(Some(letra))) = self
            .letras
            .get(&video_id)
        else {
            return;
        };
        let Some(linea) = letra.linea_actual(
            self.audio
                .estado
                .posicion(),
        ) else {
            return;
        };
        let nueva = Some((video_id, linea));
        if self.linea_centrada != nueva {
            ahora_suena::centrar_linea(&self.scroll_letra, linea);
            self.linea_centrada = nueva;
        }
    }

    /// Clic en una línea de la letra: salta a cuando empieza
    pub fn saltar_a_linea(&mut self, indice: usize, cx: &mut Context<Self>) {
        let inicio = match self.estado_letra() {
            Some(EstadoLetra::Lista(Some(letra))) => letra
                .lineas
                .get(indice)
                .and_then(|linea| linea.inicio),
            _ => None,
        };
        let hay_cancion = matches!(
            self.audio
                .estado
                .fase(),
            Fase::Sonando | Fase::Pausado
        );
        if let Some(inicio) = inicio
            && hay_cancion
        {
            self.audio
                .adelantar(inicio);
            cx.notify();
        }
    }

    // ---- La cuenta ----

    /// "Entrar con Google": abre la ventanita (en otro proceso) y espera
    pub fn entrar(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.cuenta,
            EstadoCuenta::Entrando | EstadoCuenta::Revisando
        ) {
            return;
        }
        self.cuenta = EstadoCuenta::Entrando;
        cx.notify();

        let tarea = cx.background_spawn(async move {
            let carpeta =
                entrar::carpeta_perfil().ok_or_else(|| "no hay carpeta de datos".to_owned())?;
            let resultado = entrar::abrir(&carpeta);
            // La copia del navegador no se guarda: la sesión queda solo en el llavero
            entrar::olvidar(&carpeta);
            match resultado {
                entrar::Resultado::Cookies(cookies) => sesion::iniciar(&cookies)
                    .map(|_| true)
                    .map_err(|error| format!("{error:#}")),
                entrar::Resultado::Cancelado => Ok(false),
                entrar::Resultado::Fallo(motivo) => Err(motivo),
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                match resultado {
                    Ok(true) => app.revisar_cuenta(cx),
                    Ok(false) => app.cuenta = EstadoCuenta::SinSesion,
                    Err(error) => {
                        log::warn!("no se pudo entrar: {error}");
                        app.cuenta = EstadoCuenta::Error(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Pregunta el nombre de la cuenta y si tiene Premium
    fn revisar_cuenta(&mut self, cx: &mut Context<Self>) {
        let Some(actual) = sesion::actual() else {
            self.cuenta = EstadoCuenta::SinSesion;
            return;
        };
        self.cuenta = EstadoCuenta::Revisando;
        let tarea = cx.background_spawn(async move {
            sesion::cuenta(&actual).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                app.cuenta = match resultado {
                    Ok(cuenta) => {
                        log::info!("cuenta lista (Premium: {})", cuenta.premium);
                        // Con Premium, dejar preparado el reproductor de YouTube (unos
                        // segundos la primera vez), así la primera canción no espera
                        if cuenta.premium {
                            cx.background_spawn(async {
                                if let Err(error) = solver::reproductor() {
                                    log::warn!("no se pudo preparar el solver: {error:#}");
                                }
                            })
                            .detach();
                        }
                        // Con la cuenta lista, su biblioteca y su inicio
                        app.pedir_biblioteca(cx);
                        EstadoCuenta::Lista(cuenta)
                    }
                    Err(error) => {
                        log::warn!("no se pudo revisar la cuenta: {error}");
                        EstadoCuenta::Error(error)
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Cada 10 minutos le pide cookies nuevas a Google, como una pestaña de YouTube
    /// abierta (ver `sesion::mantener`). Si Google cerró la sesión, avisa que hay que
    /// entrar de nuevo.
    fn mantener_sesion(cx: &mut Context<Self>) {
        cx.spawn(async move |vista, cx| {
            loop {
                cx.background_executor()
                    .timer(sesion::RENOVAR_CADA)
                    .await;
                let resultado = cx
                    .background_executor()
                    .spawn(async { sesion::mantener() })
                    .await;
                let seguir = vista.update(cx, |app, cx| match resultado {
                    sesion::Mantenimiento::Bien => {}
                    sesion::Mantenimiento::Fallo(error) => {
                        log::info!("no se pudieron renovar las cookies: {error}");
                    }
                    sesion::Mantenimiento::Cerrada => {
                        log::warn!("Google cerró la sesión");
                        sesion::salir();
                        app.cuenta = EstadoCuenta::SesionCerrada;
                        app.biblioteca = EstadoBiblioteca::Nada;
                        app.cerrar_playlists();
                        cx.notify();
                    }
                });
                // Si la ventana se cerró, terminar
                if seguir.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Cerrar sesión: se borra del llavero
    pub fn salir(&mut self, cx: &mut Context<Self>) {
        sesion::salir();
        self.cuenta = EstadoCuenta::SinSesion;
        // Lo que suena ya no se cuenta en esa cuenta, y su historial no se muestra
        self.escucha = None;
        self.historial = EstadoHistorial::Nada;
        // La biblioteca era de esa cuenta: se vacía
        self.biblioteca = EstadoBiblioteca::Nada;
        self.cerrar_playlists();
        cx.notify();
    }

    // ---- La biblioteca ----

    /// Pide la biblioteca y el inicio de la cuenta, en segundo plano
    fn pedir_biblioteca(&mut self, cx: &mut Context<Self>) {
        let Some(actual) = sesion::actual() else {
            self.biblioteca = EstadoBiblioteca::Nada;
            return;
        };
        self.biblioteca = EstadoBiblioteca::Cargando;
        let tarea = cx.background_spawn(async move { biblioteca::cargar(&actual) });
        cx.spawn(async move |vista, cx| {
            let cargada = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                // Si mientras tanto salió de la cuenta, esta llegó tarde
                if sesion::actual().is_none() {
                    return;
                }
                log::info!(
                    "biblioteca: {} canciones que te gustan, {} playlists, {} álbumes, {} carruseles en el inicio",
                    cargada
                        .gustadas
                        .len(),
                    cargada
                        .playlists
                        .len(),
                    cargada
                        .albumes
                        .len(),
                    cargada
                        .inicio
                        .len()
                );
                let siguientes = cargada
                    .siguientes
                    .clone();
                app.biblioteca = EstadoBiblioteca::Lista(Box::new(cargada));
                app.pedir_portadas(cx);
                // La primera página de cada cosa ya se ve; el resto llega después
                if siguientes.falta_algo() {
                    app.completar_biblioteca(siguientes, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Trae las páginas que faltan de la biblioteca y las agrega
    fn completar_biblioteca(&mut self, siguientes: biblioteca::Siguientes, cx: &mut Context<Self>) {
        let Some(actual) = sesion::actual() else {
            return;
        };
        let tarea = cx.background_spawn(async move { biblioteca::completar(&actual, &siguientes) });
        cx.spawn(async move |vista, cx| {
            let resto = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                // Si mientras tanto salió de la cuenta, esto llegó tarde
                let EstadoBiblioteca::Lista(cargada) = &mut app.biblioteca else {
                    return;
                };
                if sesion::actual().is_none() {
                    return;
                }
                log::info!(
                    "biblioteca completa: {} canciones que te gustan, {} playlists y {} álbumes más",
                    resto
                        .gustadas
                        .len(),
                    resto
                        .playlists
                        .len(),
                    resto
                        .albumes
                        .len()
                );
                cargada
                    .gustadas
                    .extend(resto.gustadas);
                cargada
                    .playlists
                    .extend(resto.playlists);
                cargada
                    .albumes
                    .extend(resto.albumes);
                cargada
                    .podcasts
                    .extend(resto.podcasts);
                cargada.siguientes = biblioteca::Siguientes::default();
                app.pedir_portadas(cx);
                cx.notify();
            });
        })
        .detach();
    }

    // ---- Artistas ----

    /// Abre la página de un artista. Si ya se estaba en uno, queda para "← Volver".
    pub fn abrir_artista(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.pagina == Pagina::Artista {
            if let EstadoArtista::Listo(actual) = &self.artista
                && actual.id != id
            {
                self.artistas_anteriores
                    .push(
                        actual
                            .id
                            .clone(),
                    );
            }
        } else {
            self.pagina_antes_del_artista = self.pagina;
            self.artistas_anteriores
                .clear();
        }
        self.pagina = Pagina::Artista;
        self.mostrar_artista(id, cx);
    }

    /// "← Volver": al artista de antes, o a la página donde se estaba
    pub fn volver_del_artista(&mut self, cx: &mut Context<Self>) {
        match self
            .artistas_anteriores
            .pop()
        {
            Some(anterior) => self.mostrar_artista(&anterior, cx),
            None => {
                self.pagina = self.pagina_antes_del_artista;
                self.artista = EstadoArtista::Nada;
            }
        }
        cx.notify();
    }

    /// Muestra un artista: al tiro si ya se pidió, si no lo pide en segundo plano
    fn mostrar_artista(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(listo) = self
            .artistas
            .get(id)
        {
            self.artista = EstadoArtista::Listo(listo.clone());
            cx.notify();
            return;
        }
        self.artista = EstadoArtista::Cargando(id.to_owned());
        cx.notify();

        let id = id.to_owned();
        let tarea = cx.background_spawn({
            let id = id.clone();
            async move { artista::pedir(&id).map_err(|error| format!("{error:#}")) }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                let sigue_siendo_este =
                    matches!(&app.artista, EstadoArtista::Cargando(esperado) if *esperado == id);
                match resultado {
                    Ok(listo) => {
                        let listo = Arc::new(listo);
                        app.artistas
                            .insert(id, listo.clone());
                        if sigue_siendo_este {
                            app.artista = EstadoArtista::Listo(listo);
                            app.pedir_portadas(cx);
                        }
                    }
                    Err(error) => {
                        log::warn!("no se pudo traer el artista: {error}");
                        if sigue_siendo_este {
                            app.artista = EstadoArtista::Error(error);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Clic en una de las canciones más escuchadas: suenan todas desde esa
    /// (como en YouTube Music)
    pub fn tocar_cancion_del_artista(&mut self, indice: usize, cx: &mut Context<Self>) {
        let EstadoArtista::Listo(artista) = &self.artista else {
            return;
        };
        if indice
            >= artista
                .canciones
                .len()
        {
            return;
        }
        self.cambiar_cola(
            Cola {
                tipo: Some("Artista".into()),
                titulo: Some(format!("Lo más escuchado de {}", artista.nombre)),
                canciones: artista
                    .canciones
                    .clone(),
                actual: indice,
                ..Cola::default()
            },
            cx,
        );
        self.aviso = None;
        self.tocar_actual();
        self.pedir_portadas(cx);
        cx.notify();
    }

    /// Clic en una tarjeta de la biblioteca, del inicio o de un artista
    pub fn tocar_tarjeta(&mut self, tarjeta: &Tarjeta, cx: &mut Context<Self>) {
        match &tarjeta.destino {
            Destino::Artista(id) => {
                let id = id.clone();
                self.abrir_artista(&id, cx);
                return;
            }
            Destino::Cancion(cancion) => {
                self.cambiar_cola(Cola::de_una(cancion.clone()), cx);
                self.aviso = None;
                self.tocar_actual();
                self.pedir_portadas(cx);
                // Una canción suelta sigue con su radio
                self.pedir_radio(cx);
            }
            Destino::Album(lista) => {
                let enlace = Enlace::Lista {
                    lista: lista.clone(),
                    desde: None,
                };
                self.cargar_enlace(enlace, true, cx);
                self.pagina = Pagina::Inicio;
            }
            // Sin sesión, una playlist pública se pide como un álbum
            Destino::Playlist(id) if sesion::actual().is_none() => {
                let enlace = Enlace::Lista {
                    lista: id.clone(),
                    desde: None,
                };
                self.cargar_enlace(enlace, true, cx);
                self.pagina = Pagina::Inicio;
            }
            Destino::Playlist(id) => {
                let id = id.clone();
                self.abrir_pagina_playlist(&id, cx);
                return;
            }
            Destino::Podcast(id) => {
                let id = id.clone();
                self.abrir_podcast(&id, cx);
                return;
            }
        }
        cx.notify();
    }

    /// Carga una playlist con la sesión (puede ser privada), la deja en la cola y suena
    fn abrir_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        // Sin sesión también: las playlists públicas se piden como visitante
        let actual = sesion::actual();
        self.aviso = Some("Cargando la playlist…".into());
        self.pagina = Pagina::Inicio;
        let id = id.to_owned();
        let tarea = cx.background_spawn(async move {
            biblioteca::playlist(actual.as_ref(), &id).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                match resultado {
                    Ok(pagina)
                        if !pagina
                            .canciones
                            .is_empty() =>
                    {
                        app.cambiar_cola(
                            Cola {
                                tipo: Some("Playlist".into()),
                                titulo: Some(pagina.titulo),
                                canciones: pagina.canciones,
                                actual: 0,
                                ..Cola::default()
                            },
                            cx,
                        );
                        app.aviso = None;
                        app.tocar_actual();
                        app.pedir_portadas(cx);
                        // La primera página ya suena; el resto llega después
                        if let Some(ficha) = pagina.siguiente {
                            app.completar_playlist(ficha, cx);
                        }
                    }
                    Ok(_) => app.aviso = Some("La playlist está vacía".into()),
                    Err(error) => {
                        log::warn!("no se pudo cargar la playlist: {error}");
                        app.aviso = Some(format!("No se pudo cargar la playlist: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Trae el resto de la playlist que está en la cola (las páginas después de la
    /// primera) y lo agrega al final, si para entonces la cola sigue siendo esa
    fn completar_playlist(&mut self, ficha: String, cx: &mut Context<Self>) {
        // Sin sesión también: las playlists públicas se piden como visitante
        let actual = sesion::actual();
        // Para reconocer la cola cuando lleguen: su título y su primera canción
        let titulo = self
            .cola
            .titulo
            .clone();
        let primera = self
            .cola
            .canciones
            .first()
            .cloned();

        let tarea =
            cx.background_spawn(
                async move { biblioteca::resto_de_playlist(actual.as_ref(), &ficha) },
            );
        cx.spawn(async move |vista, cx| {
            let resto = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                if app.sumar_a_la_cola(titulo.as_deref(), primera.as_ref(), resto) {
                    log::info!("playlist: llegó el resto a la cola");
                    app.pedir_portadas(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Agrega el resto de una playlist al final de la cola, si la cola sigue siendo esa
    /// (la reconoce por su título y su primera canción). Si la que suena era la última,
    /// ahora hay siguiente: queda preparada. Devuelve si se agregó.
    fn sumar_a_la_cola(
        &mut self,
        titulo: Option<&str>,
        primera: Option<&Cancion>,
        resto: Vec<Cancion>,
    ) -> bool {
        let sigue_siendo_esa = self
            .cola
            .titulo
            .as_deref()
            == titulo
            && self
                .cola
                .canciones
                .first()
                == primera;
        if !sigue_siendo_esa || resto.is_empty() {
            return false;
        }
        self.sumar_al_final(resto);
        // Si la que suena era la última, ahora hay siguiente: queda preparada (si no
        // cambió, el motor ya la tiene y no hace nada)
        self.preparar_siguiente();
        true
    }

    /// Clic en una de las canciones que te gustan: suenan todas, desde esa
    pub fn tocar_gustada(&mut self, indice: usize, cx: &mut Context<Self>) {
        let EstadoBiblioteca::Lista(cargada) = &self.biblioteca else {
            return;
        };
        if indice
            >= cargada
                .gustadas
                .len()
        {
            return;
        }
        self.cambiar_cola(
            Cola {
                tipo: Some("Playlist".into()),
                titulo: Some("Canciones que te gustan".into()),
                canciones: cargada
                    .gustadas
                    .clone(),
                actual: indice,
                ..Cola::default()
            },
            cx,
        );
        self.aviso = None;
        self.tocar_actual();
        self.pedir_portadas(cx);
        cx.notify();
    }

    // ---- Me gusta ----

    /// Si a la cuenta le gusta la canción. `None` si no se sabe: sin sesión, si no es
    /// de YouTube, o mientras llegan las páginas de "Canciones que te gustan".
    pub fn te_gusta(&self, cancion: &Cancion) -> Option<bool> {
        let EstadoBiblioteca::Lista(cargada) = &self.biblioteca else {
            return None;
        };
        if cargada
            .siguientes
            .gustadas
            .is_some()
        {
            return None;
        }
        let video_id = cancion.video_id()?;
        Some(
            cargada
                .gustadas
                .iter()
                .any(|gustada| gustada.video_id() == Some(video_id)),
        )
    }

    /// Clic en el corazón: le pone o le quita el me gusta. Se ve al tiro y se le
    /// avisa a YouTube en segundo plano; si YouTube no lo acepta, se deshace.
    pub fn alternar_me_gusta(&mut self, cancion: &Cancion, cx: &mut Context<Self>) {
        let Some(gustaba) = self.te_gusta(cancion) else {
            return;
        };
        let (Some(video_id), Some(actual)) = (
            cancion
                .video_id()
                .map(str::to_owned),
            sesion::actual(),
        ) else {
            return;
        };
        // Un clic mientras el anterior todavía va en camino no hace nada
        if !self
            .me_gusta_enviando
            .insert(video_id.clone())
        {
            return;
        }

        let gusta = !gustaba;
        self.anotar_me_gusta(cancion, gusta);
        cx.notify();

        let id = video_id.clone();
        let tarea = cx.background_spawn(async move {
            biblioteca::me_gusta(&actual, &id, gusta).map_err(|error| format!("{error:#}"))
        });
        let cancion = cancion.clone();
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                app.me_gusta_enviando
                    .remove(&video_id);
                if let Err(error) = resultado {
                    log::warn!("no se pudo cambiar el me gusta: {error}");
                    app.anotar_me_gusta(&cancion, gustaba);
                    app.aviso = Some(format!("No se pudo cambiar el me gusta: {error}"));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Pone o saca la canción de "Canciones que te gustan" (la nueva queda primera,
    /// como en YouTube Music)
    fn anotar_me_gusta(&mut self, cancion: &Cancion, gusta: bool) {
        let EstadoBiblioteca::Lista(cargada) = &mut self.biblioteca else {
            return;
        };
        let video_id = cancion.video_id();
        cargada
            .gustadas
            .retain(|gustada| gustada.video_id() != video_id);
        if gusta {
            cargada
                .gustadas
                .insert(0, cancion.clone());
        }
    }

    /// La portada de una tarjeta, si ya llegó
    pub fn portada_de_tarjeta(&self, tarjeta: &Tarjeta) -> Option<Arc<Image>> {
        self.portadas
            .de(&tarjeta.clave())
    }

    // ---- Buscar ----

    /// Deja el cursor en la caja de búsqueda
    pub fn enfocar_busqueda(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let foco = self
            .caja
            .focus_handle(cx);
        window.focus(&foco, cx);
    }

    /// Busca en YouTube Music, en segundo plano. Si lo que se escribió es un link
    /// de YouTube, en vez de buscar se abre ese álbum o canción.
    pub fn buscar(&mut self, texto: &str, cx: &mut Context<Self>) {
        let texto = texto
            .trim()
            .to_owned();
        if texto.is_empty() {
            return;
        }

        // ¿Pegaron un link? (y no es una palabra suelta que parece un ID)
        if texto.contains("youtu")
            && let Some(enlace) = enlace::leer(&texto)
        {
            self.cargar_enlace(enlace, true, cx);
            self.pagina = Pagina::Inicio;
            cx.notify();
            return;
        }

        self.busqueda = Busqueda::Buscando(texto.clone());
        cx.notify();

        let tarea = cx.background_spawn({
            let texto = texto.clone();
            async move { innertube::buscar(&texto).map_err(|error| format!("{error:#}")) }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                // Si mientras tanto se buscó otra cosa, esta llegó tarde
                let sigue_siendo_esta =
                    matches!(&app.busqueda, Busqueda::Buscando(buscando) if *buscando == texto);
                if !sigue_siendo_esta {
                    return;
                }
                app.busqueda = match resultado {
                    Ok(resultados) => {
                        log::info!(
                            "búsqueda «{texto}»: {} canciones, {} álbumes",
                            resultados
                                .canciones
                                .len(),
                            resultados
                                .albumes
                                .len()
                        );
                        Busqueda::Lista { texto, resultados }
                    }
                    Err(error) => {
                        log::error!("no se pudo buscar: {error}");
                        Busqueda::Error(error)
                    }
                };
                app.pedir_portadas(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Clic en una canción de los resultados: suena sola
    pub fn tocar_resultado(&mut self, indice: usize, cx: &mut Context<Self>) {
        let Busqueda::Lista { resultados, .. } = &self.busqueda else {
            return;
        };
        let Some(cancion) = resultados
            .canciones
            .get(indice)
            .cloned()
        else {
            return;
        };
        self.cambiar_cola(Cola::de_una(cancion), cx);
        self.aviso = None;
        self.tocar_actual();
        self.pedir_portadas(cx);
        // Después de ella, canciones parecidas (llegan en segundo plano)
        self.pedir_radio(cx);
        cx.notify();
    }

    /// Si la cola es una canción suelta de YouTube, le pide su radio a YouTube Music y,
    /// cuando llega, la agrega después de ella (como "Iniciar radio" en YouTube Music).
    /// La canción no espera: ya está sonando. Si mientras tanto se tocó otra cosa, la
    /// radio que llega tarde se ignora; si falla, la canción sigue sola.
    fn pedir_radio(&mut self, cx: &mut Context<Self>) {
        let Some(video_id) = self
            .cola
            .cancion_suelta()
            .map(str::to_owned)
        else {
            return;
        };

        let tarea = cx.background_spawn({
            let video_id = video_id.clone();
            async move { innertube::radio(&video_id).map_err(|error| format!("{error:#}")) }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                let sigue_siendo_esa = app
                    .cola
                    .cancion_suelta()
                    == Some(video_id.as_str());
                if !sigue_siendo_esa {
                    return;
                }
                match resultado {
                    Ok(canciones) => {
                        log::info!("radio de {video_id}: {} canciones", canciones.len());
                        // Con el aleatorio, la radio también queda en el orden de antes
                        if let Some(original) = &mut app.orden_original {
                            original.extend(
                                canciones
                                    .iter()
                                    .cloned(),
                            );
                        }
                        app.cola
                            .sumar_radio(canciones);
                        // La siguiente queda preparada para que el cambio sea instantáneo
                        app.preparar_siguiente();
                        app.pedir_portadas(cx);
                        cx.notify();
                    }
                    Err(error) => log::warn!("no se pudo traer la radio de {video_id}: {error}"),
                }
            });
        })
        .detach();
    }

    /// Clic en un álbum de los resultados: se carga en la cola, suena y se va a Inicio
    pub fn abrir_album(&mut self, indice: usize, cx: &mut Context<Self>) {
        let Busqueda::Lista { resultados, .. } = &self.busqueda else {
            return;
        };
        let Some(album) = resultados
            .albumes
            .get(indice)
        else {
            return;
        };
        let enlace = Enlace::Lista {
            lista: album
                .lista
                .clone(),
            desde: None,
        };
        self.cargar_enlace(enlace, true, cx);
        self.pagina = Pagina::Inicio;
        cx.notify();
    }

    /// Botón de play: según en qué ande el reproductor, pausa, sigue o empieza
    pub fn play_pausa(&mut self, cx: &mut Context<Self>) {
        match self
            .audio
            .estado
            .fase()
        {
            Fase::Sonando => self
                .audio
                .pausar(),
            Fase::Pausado => self
                .audio
                .seguir(),
            // Mientras baja, no hacer nada (un segundo clic la bajaría de nuevo)
            Fase::Cargando => {}
            Fase::Detenido | Fase::Error => self.tocar_actual(),
        }
        cx.notify();
    }

    /// Manda a bajar, en segundo plano, las portadas que falten (o que fallaron
    /// hace más de 30 s): las de la cola y las de los resultados de la búsqueda
    fn pedir_portadas(&mut self, cx: &mut Context<Self>) {
        let mut pedidos: Vec<(String, String)> = self
            .cola
            .canciones
            .iter()
            .filter_map(portadas::de_cancion)
            .collect();
        if let Busqueda::Lista { resultados, .. } = &self.busqueda {
            pedidos.extend(
                resultados
                    .canciones
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
            pedidos.extend(
                resultados
                    .albumes
                    .iter()
                    .filter_map(portadas::de_album),
            );
            pedidos.extend(
                resultados
                    .episodios
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
        }

        // Los artistas, las playlists y los podcasts de la búsqueda
        if let Busqueda::Lista { resultados, .. } = &self.busqueda {
            pedidos.extend(
                resultados
                    .artistas
                    .iter()
                    .chain(&resultados.playlists)
                    .chain(&resultados.podcasts)
                    .filter_map(|tarjeta| {
                        let url = tarjeta
                            .portada
                            .as_ref()?;
                        Some(portadas::de_url(&tarjeta.clave(), url))
                    }),
            );
        }

        // La página de un podcast: su portada y la de cada episodio
        if let EstadoPodcast::Listo(abierto) = &self.podcast {
            if let Some(url) = &abierto.portada {
                pedidos.push(portadas::de_url(&abierto.id, url));
            }
            pedidos.extend(
                abierto
                    .episodios
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
        }

        // La página de artista: su banner (ancho, se pide tal cual), sus canciones y
        // sus carruseles
        if let EstadoArtista::Listo(artista) = &self.artista {
            if let Some(banner) = &artista.banner {
                pedidos.push((format!("banner-{}", artista.id), banner.clone()));
            }
            pedidos.extend(
                artista
                    .canciones
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
            pedidos.extend(
                artista
                    .estantes
                    .iter()
                    .flat_map(|estante| &estante.tarjetas)
                    .filter_map(|tarjeta| {
                        let url = tarjeta
                            .portada
                            .as_ref()?;
                        Some(portadas::de_url(&tarjeta.clave(), url))
                    }),
            );
        }

        if let EstadoHistorial::Listo(grupos) = &self.historial {
            pedidos.extend(
                grupos
                    .iter()
                    .flat_map(|grupo| &grupo.canciones)
                    .filter_map(portadas::de_cancion),
            );
        }

        if let EstadoBiblioteca::Lista(cargada) = &self.biblioteca {
            pedidos.extend(
                cargada
                    .gustadas
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
            let tarjetas = cargada
                .playlists
                .iter()
                .chain(&cargada.albumes)
                .chain(&cargada.podcasts)
                .chain(
                    cargada
                        .inicio
                        .iter()
                        .flat_map(|estante| &estante.tarjetas),
                );
            pedidos.extend(tarjetas.filter_map(|tarjeta| {
                let url = tarjeta
                    .portada
                    .as_ref()?;
                Some(portadas::de_url(&tarjeta.clave(), url))
            }));
        }

        // Explorar: los estrenos, las listas, los artistas y las canciones
        if let EstadoExplorar::Listo(listo) = &self.explorar {
            let tarjetas = listo
                .todos_los_estrenos
                .iter()
                .chain(&listo.listas)
                .chain(&listo.artistas);
            pedidos.extend(tarjetas.filter_map(|tarjeta| {
                let url = tarjeta
                    .portada
                    .as_ref()?;
                Some(portadas::de_url(&tarjeta.clave(), url))
            }));
            pedidos.extend(
                listo
                    .canciones
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
        }

        // La página de un ánimo: sus playlists
        if let EstadoAnimo::Listo(pagina) = &self.animo {
            pedidos.extend(
                pagina
                    .estantes
                    .iter()
                    .flat_map(|estante| &estante.tarjetas)
                    .filter_map(|tarjeta| {
                        let url = tarjeta
                            .portada
                            .as_ref()?;
                        Some(portadas::de_url(&tarjeta.clave(), url))
                    }),
            );
        }

        // La playlist abierta: su portada (por su ID) y sus canciones
        if let EstadoPlaylist::Lista(abierta) = &self.playlist {
            if let Some(url) = &abierta.portada {
                pedidos.push(portadas::de_url(&abierta.id, url));
            }
            pedidos.extend(
                abierta
                    .canciones
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
        }

        for (clave, url) in pedidos {
            if !self
                .portadas
                .empezar(&clave)
            {
                continue;
            }
            let tarea = cx.background_spawn({
                let clave = clave.clone();
                async move { portadas::bajar(&clave, &url) }
            });
            cx.spawn(async move |vista, cx| {
                let resultado = tarea.await;
                let _ = vista.update(cx, |app, cx| {
                    // Con la portada, sus colores para el fondo animado
                    if let Ok(imagen) = &resultado {
                        app.calcular_paleta(clave.clone(), imagen.clone(), cx);
                    }
                    app.portadas
                        .terminar(&clave, resultado);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // ---- Fondo animado ----

    /// Saca los colores de una portada en segundo plano (decodificarla cuesta un poco)
    fn calcular_paleta(&mut self, clave: String, imagen: Arc<Image>, cx: &mut Context<Self>) {
        if self
            .paletas
            .contains_key(&clave)
        {
            return;
        }
        let tarea = cx.background_spawn(async move { Paleta::de_imagen(&imagen.bytes) });
        cx.spawn(async move |vista, cx| {
            let Some(paleta) = tarea.await else {
                return;
            };
            let _ = vista.update(cx, |app, cx| {
                app.paletas
                    .insert(clave, paleta);
                cx.notify();
            });
        })
        .detach();
    }

    /// Los colores de la canción que suena (los de la app si todavía no llegan)
    /// El color principal de la portada que suena (para los temas con acento de
    /// portada), si ya se sacaron sus colores
    fn color_de_portada(&self) -> Option<gpui::Rgba> {
        let video_id = self
            .cola
            .actual()?
            .video_id()?;
        self.paletas
            .get(video_id)
            .map(|paleta| paleta.colores[0])
    }

    pub fn paleta_actual(&self) -> Paleta {
        self.cola
            .actual()
            .and_then(Cancion::video_id)
            .and_then(|video_id| {
                self.paletas
                    .get(video_id)
            })
            .copied()
            .unwrap_or_else(Paleta::por_defecto)
    }

    /// Los segundos desde que abrió la app: el reloj del fondo animado
    pub fn segundos(&self) -> f32 {
        self.inicio
            .elapsed()
            .as_secs_f32()
    }

    // ---- Mini reproductor ----

    /// Abre la ventanita del mini reproductor, o la trae al frente si ya está abierta
    pub fn abrir_mini(&mut self, cx: &mut Context<Self>) {
        if let Some(mini) = &self.mini
            && mini
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        {
            return;
        }

        let app = cx.entity();
        // Abajo a la derecha de la pantalla (KDE la acomoda si no cabe)
        let tamano = size(px(MINI_ANCHO), px(MINI_ALTO));
        let opciones = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(80.0), px(80.0)),
                tamano,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("yourust · mini".into()),
                ..Default::default()
            }),
            app_id: Some("yourust".into()),
            window_min_size: Some(tamano),
            is_resizable: false,
            // Sin el marco de KDE, igual que la ventana principal
            window_decorations: Some(WindowDecorations::Client),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let abrir = cx.open_window(opciones, move |_, cx| {
            cx.new(|cx| MiniReproductor::new(app, cx))
        });
        cx.spawn(async move |vista, cx| match abrir.await {
            Ok(ventana) => {
                let _ = vista.update(cx, |app, _| app.mini = Some(ventana));
            }
            Err(error) => log::error!("no se pudo abrir el mini reproductor: {error:#}"),
        })
        .detach();
    }

    /// La portada de una canción, si ya llegó
    pub fn portada_de(&self, cancion: &Cancion) -> Option<Arc<Image>> {
        cancion
            .video_id()
            .and_then(|video_id| {
                self.portadas
                    .de(video_id)
            })
    }

    /// La portada de un álbum de la búsqueda, si ya llegó
    pub fn portada_de_album(&self, album: &Album) -> Option<Arc<Image>> {
        self.portadas
            .de(&album.lista)
    }

    /// Hace sonar la canción actual de la cola desde el principio,
    /// y deja preparada la siguiente para que el cambio sea instantáneo
    fn tocar_actual(&mut self) {
        if let Some(cancion) = self
            .cola
            .actual()
        {
            self.audio
                .reproducir(&cancion.origen);
        }
        // Un episodio que quedó a medias sigue desde ahí
        self.retomar_donde_quedo();
        self.contar_escucha();
        self.mandar_siguiente();
    }

    /// Empieza a contarle a YouTube la canción actual (si hay sesión). La anterior, si
    /// se estaba contando, manda su último aviso.
    fn contar_escucha(&mut self) {
        self.escucha = self
            .cola
            .actual()
            .and_then(Cancion::video_id)
            .and_then(|video_id| {
                escuchas::empezar(
                    video_id,
                    self.audio
                        .estado
                        .clone(),
                )
            });
    }

    /// El motor pasó sola a la siguiente, sin pausa (ya estaba encolada y sonando):
    /// la cola avanza sin pedirla de nuevo, y se prepara la que viene después
    fn avanzo_sin_pausa(&mut self, cx: &mut Context<Self>) {
        if !self
            .cola
            .avanzar(self.repetir)
        {
            return;
        }
        self.retomar_donde_quedo();
        self.contar_escucha();
        self.preparar_siguiente();
        self.pedir_portadas(cx);
        cx.notify();
    }

    /// Deja lista la canción actual sin que suene (al cargar la cola)
    fn preparar_actual(&mut self) {
        if let Some(cancion) = self
            .cola
            .actual()
        {
            self.audio
                .preparar(&cancion.origen);
        }
    }

    /// Botón siguiente (lo que pasa cuando una termina sola es `termino_sola`)
    pub fn siguiente(&mut self, cx: &mut Context<Self>) {
        if self
            .cola
            .avanzar(
                self.repetir
                    .al_saltar(),
            )
        {
            self.tocar_actual();
            cx.notify();
        }
    }

    /// Botón anterior: al inicio de la canción si ya va avanzada, si no a la de antes
    pub fn anterior(&mut self, cx: &mut Context<Self>) {
        let estado = &self
            .audio
            .estado;
        let hay_cancion = matches!(estado.fase(), Fase::Sonando | Fase::Pausado);
        let va_avanzada = estado.posicion() > REINICIAR_DESDE;

        if hay_cancion
            && (va_avanzada
                || !self
                    .cola
                    .hay_anterior())
        {
            self.audio
                .adelantar(Duration::ZERO);
        } else if self
            .cola
            .retroceder()
        {
            self.tocar_actual();
        }
        cx.notify();
    }

    /// Clic en una canción de la cola
    pub fn tocar_numero(&mut self, indice: usize, cx: &mut Context<Self>) {
        if self
            .cola
            .ir_a(indice)
        {
            self.tocar_actual();
            cx.notify();
        }
    }

    /// Clic o arrastre en una barra. `fraccion` va de 0.0 (izquierda) a 1.0 (derecha).
    pub fn mover_deslizador(&mut self, cual: Deslizador, fraccion: f32, cx: &mut Context<Self>) {
        match cual {
            Deslizador::Volumen => self
                .audio
                .volumen(fraccion),
            Deslizador::Progreso => {
                let estado = &self
                    .audio
                    .estado;
                let duracion = estado.duracion();
                // Solo con una canción sonando o en pausa (y con duración conocida)
                let hay_cancion = matches!(estado.fase(), Fase::Sonando | Fase::Pausado);
                if hay_cancion && !duracion.is_zero() {
                    self.audio
                        .adelantar(duracion.mul_f32(fraccion));
                }
            }
        }
        cx.notify();
    }

    /// Botones -5 / +5: salta esa cantidad de segundos (negativo = hacia atrás)
    pub fn saltar(&mut self, segundos: i64, cx: &mut Context<Self>) {
        let estado = &self
            .audio
            .estado;
        let duracion = estado.duracion();
        let hay_cancion = matches!(estado.fase(), Fase::Sonando | Fase::Pausado);
        if !hay_cancion || duracion.is_zero() {
            return;
        }

        let destino = destino_salto(estado.posicion(), duracion, segundos);
        self.audio
            .adelantar(destino);
        cx.notify();
    }

    /// Ruedita del mouse sobre el volumen: `pasos` positivo sube, negativo baja
    pub fn girar_volumen(&mut self, pasos: f32, cx: &mut Context<Self>) {
        let volumen = self
            .audio
            .estado
            .volumen()
            + pasos * PASO_VOLUMEN;
        self.audio
            .volumen(volumen);
        cx.notify();
    }

    /// Redibuja el reproductor mientras suena (para la barra de progreso)
    /// y cada vez que cambia de fase (play, pausa, fin, error).
    /// Cuando una canción termina sola, pasa a la siguiente.
    fn vigilar_audio(audio: &Audio, cx: &mut Context<Self>) {
        let estado = audio
            .estado
            .clone();

        cx.spawn(async move |vista, cx| {
            let mut fase_anterior = estado.fase();
            let mut terminadas_vistas = estado.terminadas();
            let mut encadenadas_vistas = estado.encadenadas();
            let mut espera = REFRESCO;
            loop {
                cx.background_executor()
                    .timer(espera)
                    .await;

                let fase = estado.fase();
                let terminadas = estado.terminadas();
                let termino_una = terminadas != terminadas_vistas;
                let encadenadas = estado.encadenadas();
                let encadeno_una = encadenadas != encadenadas_vistas;

                let cambio_de_fase = fase != fase_anterior;
                let redibujar =
                    fase == Fase::Sonando || cambio_de_fase || termino_una || encadeno_una;

                // Corre siempre (por las teclas multimedia y la bandeja, también sin
                // ventana); redibuja solo si hace falta. Si la app ya no existe, terminar.
                let seguir = vista.update(cx, |app, cx| {
                    if termino_una {
                        app.termino_sola(cx);
                    }
                    // Pasó sola a la siguiente sin pausa: la cola solo avanza
                    if encadeno_una {
                        app.avanzo_sin_pausa(cx);
                    }
                    // Reintenta las portadas que fallaron (cada una espera 30 s)
                    if cambio_de_fase {
                        app.pedir_portadas(cx);
                    }
                    // La letra sigue a la canción (si "Ahora suena" está abierta)
                    app.seguir_letra(cx);
                    let hubo_pedidos = app.atender_al_sistema(cx);
                    app.contarle_al_sistema();
                    // Repitiendo de A a B: vuelve al inicio si llegó al fin
                    let hasta_el_fin = app.seguir_tramo();
                    // Anota dónde va un episodio largo (para retomarlo)
                    app.anotar_donde_va();
                    if redibujar || hubo_pedidos {
                        cx.notify();
                    }
                    (app.karaoke_a_la_vista(), hasta_el_fin)
                });
                let Ok((karaoke, hasta_el_fin)) = seguir else {
                    break;
                };
                espera = if karaoke && fase == Fase::Sonando {
                    REFRESCO_KARAOKE
                } else {
                    REFRESCO
                };
                // Con un tramo repitiéndose, mirar de nuevo justo cuando llega a su fin
                if let Some(falta) = hasta_el_fin {
                    espera = espera.min(falta.max(REFRESCO_KARAOKE / 5));
                }
                fase_anterior = fase;
                terminadas_vistas = terminadas;
                encadenadas_vistas = encadenadas;
            }
        })
        .detach();
    }
}

impl Yourust {
    /// Atiende lo que pidió el sistema (teclas multimedia, el panel de KDE).
    /// `true` si hubo algo.
    fn atender_al_sistema(&mut self, cx: &mut Context<Self>) -> bool {
        let pedidos: Vec<Pedido> = self
            .pedidos_del_sistema
            .as_ref()
            .map(|recibidos| {
                recibidos
                    .try_iter()
                    .collect()
            })
            .unwrap_or_default();

        let hubo = !pedidos.is_empty();
        for pedido in pedidos {
            match pedido {
                Pedido::Siguiente => self.siguiente(cx),
                Pedido::Anterior => self.anterior(cx),
                Pedido::Tocar => self.tocar_actual(),
                Pedido::Mostrar => self.mostrar_ventana(cx),
                Pedido::MostrarOEsconder => self.mostrar_o_esconder(cx),
                Pedido::Salir => cx.quit(),
                Pedido::PlayPausa => self.play_pausa(cx),
                Pedido::SubirVolumen => self.girar_volumen(1.0, cx),
                Pedido::BajarVolumen => self.girar_volumen(-1.0, cx),
            }
        }
        hubo
    }

    /// Le cuenta al sistema qué suena (solo manda lo que cambió)
    fn contarle_al_sistema(&mut self) {
        let cancion = self
            .cola
            .actual();
        let portada = cancion.and_then(portadas::para_el_sistema);
        if let Some(mpris) = self
            .mpris
            .as_mut()
        {
            mpris.actualizar(cancion, portada.clone(), &self.audio);
        }

        // La bandeja y, si la ventana no está al frente, una notificación
        let fase = self
            .audio
            .estado
            .fase();
        let sonando = fase == Fase::Sonando;
        let clave = cancion.map(|cancion| format!("{}\u{0}{}", cancion.titulo, cancion.artista));
        let (cancion_contada, sonando_contado) = self
            .contado_a_la_bandeja
            .clone();
        if clave.is_some() && clave != cancion_contada && sonando {
            if let Some(cancion) = cancion {
                self.bandeja
                    .contar(Cambio::Cancion {
                        titulo: cancion
                            .titulo
                            .clone(),
                        artista: cancion
                            .artista
                            .clone(),
                    });
                if !self.ventana_al_frente {
                    // Solo un archivo local sirve de ícono: una URL de internet, no
                    let archivo = portada.and_then(|portada| {
                        portada
                            .strip_prefix("file://")
                            .map(str::to_owned)
                    });
                    notificaciones::sonando(
                        cancion
                            .titulo
                            .clone(),
                        cancion
                            .artista
                            .clone(),
                        archivo,
                    );
                }
            }
            self.contado_a_la_bandeja
                .0 = clave;
        }
        if sonando_contado != Some(sonando) {
            self.bandeja
                .contar(Cambio::Sonando(sonando));
            self.contado_a_la_bandeja
                .1 = Some(sonando);
        }
    }
}

/// Adónde llega un salto de `segundos` (negativo = atrás) sin pasarse
/// del inicio ni del final de la canción
fn destino_salto(posicion: Duration, duracion: Duration, segundos: i64) -> Duration {
    let salto = Duration::from_secs(segundos.unsigned_abs());
    if segundos < 0 {
        posicion.saturating_sub(salto)
    } else {
        (posicion + salto).min(duracion)
    }
}

// ---- Dibujo ------------------------------------------------------------------

impl Render for Yourust {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Los temas con acento de portada lo sacan de la canción que suena
        tema::poner_color_de_portada(self.color_de_portada());
        // El zoom: los textos y espacios de GPUI van en rems
        window.set_rem_size(tema::rem());

        // El fondo de toda la app, si el tema pide la portada detrás de las páginas
        let fondo_de_paginas = (tema::fondo_paginas() != tema::FondoAhoraSuena::Liso).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(fondo::dibujar_paginas(
                    &self.paleta_actual(),
                    self.segundos(),
                    self.cola
                        .actual()
                        .and_then(|cancion| self.portada_de(cancion)),
                ))
        });

        let app = div()
            // Ventana completa, en columna: barra de título, cuerpo y reproductor
            .size_full()
            .flex()
            .flex_col()
            // Colores y fuente
            .bg(tema::fondo())
            .text_color(tema::texto())
            .font_family(tema::fuente())
            .when(tema::negrita(), |app| {
                app.font_weight(gpui::FontWeight::SEMIBOLD)
            })
            // Atrás de todo, el fondo de las páginas (si el tema pide uno)
            .children(fondo_de_paginas)
            // Barra de título propia
            .child(barra_titulo::dibujar(window.is_maximized()))
            // Cuerpo: barra lateral + contenido
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .min_h_0()
                    .child(barra_lateral::dibujar(self, cx))
                    // "Ahora suena" ocupa el lugar de la página
                    .when(self.pagina == Pagina::AhoraSuena, |cuerpo| {
                        cuerpo.child(ahora_suena::dibujar(self, cx))
                    })
                    // La página de artista también ocupa el lugar de la página
                    .when(self.pagina == Pagina::Artista, |cuerpo| {
                        cuerpo.child(vista_artista::dibujar(self, cx))
                    })
                    // Y la de una playlist
                    .when(self.pagina == Pagina::Playlist, |cuerpo| {
                        cuerpo.child(vista_playlist::dibujar(self, cx))
                    })
                    // Y la de un podcast
                    .when(self.pagina == Pagina::Podcast, |cuerpo| {
                        cuerpo.child(vista_podcast::dibujar(self, cx))
                    })
                    .when(
                        self.pagina != Pagina::AhoraSuena
                            && self.pagina != Pagina::Artista
                            && self.pagina != Pagina::Playlist
                            && self.pagina != Pagina::Podcast,
                        |cuerpo| cuerpo.child(contenido::dibujar(self, cx)),
                    ),
            )
            // Reproductor
            .child(barra_reproductor::dibujar(self, cx))
            // La ventanita de las playlists, encima de todo (si hay una abierta)
            .relative()
            .children(dialogo::dibujar(self, cx));

        // Esquinas, sombra y bordes para cambiar el tamaño
        marco::envolver(window, app)
    }
}

// ---- Pruebas ------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    const DURACION: Duration = Duration::from_secs(200);

    #[test]
    fn salto_normal() {
        let posicion = Duration::from_secs(60);
        assert_eq!(
            destino_salto(posicion, DURACION, 5),
            Duration::from_secs(65)
        );
        assert_eq!(
            destino_salto(posicion, DURACION, -5),
            Duration::from_secs(55)
        );
    }

    #[test]
    fn hacia_atras_no_pasa_del_inicio() {
        let posicion = Duration::from_secs(2);
        assert_eq!(destino_salto(posicion, DURACION, -5), Duration::ZERO);
    }

    #[test]
    fn hacia_adelante_no_pasa_del_final() {
        let posicion = Duration::from_secs(198);
        assert_eq!(destino_salto(posicion, DURACION, 5), DURACION);
    }
}
