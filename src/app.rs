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
    AnyWindowHandle, Bounds, Context, Entity, IntoElement, Pixels, Point, Render, ScrollHandle,
    Task, Window, WindowBounds, WindowHandle, div, prelude::*,
};

use crate::ajustes::Ajustes;
use crate::artista::Artista;
#[cfg(target_os = "linux")]
use crate::atajos;
use crate::audio::Audio;
use crate::bandeja::Bandeja;
use crate::biblioteca::Biblioteca;
use crate::cache;
use crate::cancion::Cancion;
use crate::cola::{Cola, Repetir};
use crate::enlace::{self, Enlace};
use crate::escuchas::Escucha;
use crate::explorar::Animo;
use crate::fondo::{self, Paleta};
use crate::iconos::Icono;
use crate::inicio_sesion;
use crate::innertube::{self, Resultados};
use crate::letras::Letra;
use crate::mpris::{Mpris, Pedido};
use crate::portadas::Portadas;
use crate::reanudar::Puntos;
use crate::sesion::{self, Cuenta};
use crate::tema;
use crate::tramo::Tramo;
use crate::vistas::caja_texto::{CajaTexto, Enviado};
use crate::vistas::mini::MiniReproductor;
use crate::vistas::{
    ahora_suena, ajustes as vista_ajustes, artista as vista_artista, barra_lateral,
    barra_reproductor, barra_titulo, contenido, dialogo, marco, menu_cancion as vista_menu_cancion,
    playlist as vista_playlist, podcast as vista_podcast,
};

mod artistas;
mod busqueda;
mod controles;
mod cuenta;
mod explorar;
mod historial;
mod imagenes;
mod letra;
mod menu_cancion;
mod navegacion;
mod panel_ajustes;
mod playlists;
mod podcasts;
mod reproduccion;
mod tu_biblioteca;
mod ventana;

pub use explorar::{EstadoAnimo, EstadoExplorar};
pub use historial::EstadoHistorial;
use navegacion::Navegacion;
pub use panel_ajustes::SeccionAjustes;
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
    /// El artista cuya radio se está pidiendo (su botón dice "Cargando…")
    pub radio_del_artista_pedida: Option<String>,
    /// Si al acabarse la cola sigue con la radio de la última (ver app/reproduccion.rs)
    pub autoplay: bool,
    /// La última canción (por video) cuya radio pidió el autoplay: se pide una vez
    autoplay_pedido: Option<String>,
    /// La cola se acabó y quedó detenida esperando la radio del autoplay: cuando
    /// llegue, sigue sonando
    autoplay_al_llegar: bool,
    /// Repetir de A a B: el tramo marcado, si hay (ver tramo.rs)
    tramo: Option<Tramo>,
    /// El menú del clic derecho en la barra de progreso, si está abierto: dónde se
    /// abrió y qué punto de la canción marcó
    pub menu_tramo: Option<(Point<Pixels>, Duration)>,
    /// El menú ⋮ de una canción, si está abierto: dónde y de cuál (ver
    /// app/menu_cancion.rs)
    pub menu_cancion: Option<(Point<Pixels>, Cancion)>,
    /// El temporizador "al terminar esta canción"
    pub parar_al_terminar: bool,
    /// La caja del nombre en las ventanitas de playlist nueva y renombrar
    pub caja_nombre: Entity<CajaTexto>,
    /// Las letras ya pedidas, por video
    pub letras: HashMap<String, EstadoLetra>,
    /// El scroll de la letra en "Ahora suena", y la línea que se dejó al centro
    pub scroll_letra: ScrollHandle,
    /// Cuánto miden de ancho los estantes del inicio (lo anota la vista al dibujarlos),
    /// para repartirlos en páginas (ver vistas/biblioteca.rs)
    pub ancho_estantes: Rc<Cell<Pixels>>,
    /// En qué página va cada estante del inicio (por su título; los que no están van
    /// en la primera)
    pub paginas_de_estantes: HashMap<String, usize>,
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
    /// La barra lateral recogida (solo íconos)
    pub barra_lateral_chica: bool,
    /// Los ánimos de los chips de arriba del inicio (los primeros de Explorar)
    pub animos_del_inicio: Vec<Animo>,
    /// Los `params` del ánimo abierto (para volver a él con atrás o recargarlo)
    params_del_animo: Option<String>,
    /// Atrás y adelante (ver app/navegacion.rs)
    navegacion: Navegacion,
    /// Si está abierto el menú de la cuenta (arriba a la derecha)
    pub menu_cuenta: bool,
    /// El panel de ajustes, si está abierto: en qué sección (ver app/panel_ajustes.rs)
    pub ajustes: Option<SeccionAjustes>,
    /// La caja para buscar entre los ajustes
    pub caja_ajustes: Entity<CajaTexto>,
    /// Si yourust se abre al iniciar sesión (ver inicio_sesion.rs)
    al_iniciar_sesion: bool,
    /// Las canciones cuyo me gusta se le está mandando a YouTube (por video),
    /// para no mandar otro cambio de la misma antes de que responda
    me_gusta_enviando: HashSet<String>,
}

/// El error de un trabajo en segundo plano como texto, con sus causas ("no se pudo X:
/// Y"). Los errores viajan como texto porque `anyhow::Error` no se puede clonar y el
/// texto es lo que se muestra o se anota en el registro.
pub(crate) fn texto_del_error(error: anyhow::Error) -> String {
    format!("{error:#}")
}

/// Hace `trabajo` en segundo plano (pedirle algo a YouTube, leer un archivo) y, cuando
/// termina, le pasa el resultado a `al_llegar` con la app en la mano. Si la ventana ya
/// no existe, el resultado se bota. Devuelve la tarea: se suelta con `.detach()` o se
/// guarda para poder cancelarla (al botarla se cancela).
pub(crate) fn en_segundo_plano<T: Send + 'static>(
    cx: &mut Context<Yourust>,
    trabajo: impl Future<Output = T> + Send + 'static,
    al_llegar: impl FnOnce(&mut Yourust, T, &mut Context<Yourust>) + 'static,
) -> Task<()> {
    let tarea = cx.background_spawn(trabajo);
    cx.spawn(async move |vista, cx| {
        let resultado = tarea.await;
        let _ = vista.update(cx, |app, cx| al_llegar(app, resultado, cx));
    })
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
        tema::poner_vidrio(ajustes.vidrio);
        tema::poner_mica(ajustes.mica);
        tema::poner_modo(ajustes.modo);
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
        // El ícono en la bandeja y los atajos de teclado globales (estos, solo en Linux)
        let bandeja = Bandeja::iniciar(pedidos.clone());
        #[cfg(target_os = "linux")]
        atajos::iniciar(pedidos);
        #[cfg(not(target_os = "linux"))]
        drop(pedidos);
        let pedidos_del_sistema = Some(pedidos_del_sistema);

        // La caja de la búsqueda: al apretar Enter, busca lo que tenga
        let caja = cx.new(|cx| CajaTexto::new("Busca o pega un link de YouTube", cx));
        cx.subscribe(&caja, |app, caja, _: &Enviado, cx| {
            let texto = caja
                .read(cx)
                .texto();
            app.buscar(&texto, cx);
        })
        .detach();

        // La caja para buscar entre los ajustes: cada letra cambia lo que se muestra
        let caja_ajustes = cx.new(|cx| CajaTexto::new("Buscar ajustes", cx));
        cx.observe(&caja_ajustes, |_, _, cx| cx.notify())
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
            // Parte vacía: hasta que se elige algo, la barra dice "Ninguna canción"
            cola: Cola::default(),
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
            radio_del_artista_pedida: None,
            autoplay: ajustes.autoplay,
            autoplay_pedido: None,
            autoplay_al_llegar: false,
            tramo: None,
            menu_tramo: None,
            menu_cancion: None,
            parar_al_terminar: false,
            caja_nombre,
            explorar: EstadoExplorar::Nada,
            todos_los_estrenos: false,
            animo: EstadoAnimo::Nada,
            pagina_antes_del_animo: Pagina::Explorar,
            letras: HashMap::new(),
            scroll_letra: ScrollHandle::new(),
            ancho_estantes: Rc::new(Cell::new(Pixels::ZERO)),
            paginas_de_estantes: HashMap::new(),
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
            barra_lateral_chica: ajustes.barra_lateral_chica,
            animos_del_inicio: Vec::new(),
            params_del_animo: None,
            navegacion: Navegacion::default(),
            menu_cuenta: false,
            ajustes: None,
            caja_ajustes,
            al_iniciar_sesion: inicio_sesion::prendido(),
            me_gusta_enviando: HashSet::new(),
        };

        // Si ya había entrado antes, la sesión está en el llavero
        if sesion::cargar().is_some() {
            app.revisar_cuenta(cx);
        }

        // Dejar listo lo de YouTube mientras se mira la app:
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

        // Los chips de ánimos de arriba del inicio
        app.pedir_animos_del_inicio(cx);

        // Si vino un link, cargar su álbum o canción (si no, la cola queda vacía)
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

        en_segundo_plano(
            cx,
            async move { Cola::desde_enlace(&enlace).map_err(texto_del_error) },
            move |app, resultado, cx| {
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
            },
        )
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
}

// ---- Dibujo ------------------------------------------------------------------

impl Render for Yourust {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Los temas con acento de portada lo sacan de la canción que suena
        tema::poner_color_de_portada(self.color_de_portada());
        // Si el escritorio está en claro (para el modo "Como el sistema")
        tema::poner_sistema_claro(tema::apariencia_clara(window.appearance()));
        // El zoom: los textos y espacios de GPUI van en rems
        window.set_rem_size(tema::rem());
        // Para atrás y adelante: dónde se está ahora
        self.anotar_lugar();

        // El fondo de toda la app, si el tema pide la portada detrás de las páginas. Con
        // el vidrio, deja ver el escritorio.
        let fondo_de_paginas = (tema::fondo_paginas() != tema::FondoAhoraSuena::Liso).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .opacity(tema::opacidad_del_fondo())
                .child(fondo::dibujar_paginas(
                    &self.paleta_actual(),
                    self.segundos(),
                    self.cola
                        .actual()
                        .and_then(|cancion| self.portada_de(cancion)),
                ))
        });

        let app = div()
            // Ventana completa, en columna: el cuerpo y, abajo, el reproductor. El cuerpo
            // es la barra lateral a todo lo alto y, a su derecha, la barra de arriba
            // (que es también la de título) y la página.
            .size_full()
            .flex()
            .flex_col()
            // Colores y fuente. Con el vidrio (o la Mica) y un fondo de páginas, ese es
            // el fondo: dos translúcidos uno encima del otro taparían más de la cuenta.
            .bg(if fondo_de_paginas.is_some() && tema::hay_transparencia() {
                gpui::transparent_black().into()
            } else {
                tema::con_vidrio(tema::fondo())
            })
            .text_color(tema::texto())
            .font_family(tema::fuente())
            .when(tema::negrita(), |app| {
                app.font_weight(gpui::FontWeight::SEMIBOLD)
            })
            // Atrás de todo, el fondo de las páginas (si el tema pide uno)
            .children(fondo_de_paginas)
            // Cuerpo: barra lateral + barra de arriba y página
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .min_h_0()
                    .child(barra_lateral::dibujar(self, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(barra_titulo::dibujar(self, window.is_maximized(), cx))
                            .child(self.dibujar_pagina(cx)),
                    ),
            )
            // Reproductor
            .child(barra_reproductor::dibujar(self, cx))
            // El menú ⋮ de una canción y la ventanita de las playlists, encima de todo
            // (si hay uno abierto)
            .relative()
            .children(vista_ajustes::dibujar(self, cx))
            .children(vista_menu_cancion::dibujar(self, cx))
            .children(dialogo::dibujar(self, cx));

        // Esquinas, sombra y bordes para cambiar el tamaño
        marco::envolver(window, app)
    }
}

impl Yourust {
    /// La página que se está viendo, debajo de la barra de arriba
    fn dibujar_pagina(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_row()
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
            )
    }
}
