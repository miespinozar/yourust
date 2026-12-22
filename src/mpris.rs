// Controles del sistema: las teclas multimedia del teclado y el reproductor del panel
// de KDE (el widget de Plasma, la pantalla de bloqueo, KDE Connect en el celular…).
//
// En Linux eso es MPRIS: la app publica `org.mpris.MediaPlayer2.yourust` en D-Bus y el
// escritorio le pregunta qué suena y le pide cosas. Lo hacemos nosotros con zbus (como
// la bandeja), sin librerías de por medio, para poder contarle todo lo que el widget
// sabe mostrar: el ícono de la app (DesktopEntry), el volumen, aleatorio y repetir, y
// los saltos (la señal Seeked, para que la barrita se mueva al tiro).
//
// Por dónde va cada cosa:
// - Play, pausa, adelantar y el volumen van DIRECTO al motor de audio desde el hilo de
//   D-Bus, sin pasar por la ventana (una ventana tapada puede tardar en dibujar y la
//   tecla se sentiría lenta).
// - Siguiente, anterior, aleatorio, repetir, mostrar la ventana y salir necesitan la
//   cola o la ventana: se le piden a la app por un canal, y la app los atiende en su
//   vigilante (200 ms).
// - Lo que suena (título, artista, portada, duración), la fase, el volumen, aleatorio y
//   repetir se los cuenta la app al hilo de D-Bus (`actualizar`), y ese hilo le avisa
//   al escritorio solo lo que cambió.
// - La posición la lee el escritorio cuando quiere, directo del motor (siempre está al
//   día). Lo que sí hay que avisar son los saltos: `actualizar` nota cuando la posición
//   no va donde debería (alguien adelantó) y manda Seeked.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender as SenderAsincrono, unbounded};
use zbus::object_server::SignalEmitter;
use zbus::{OwnedObjectPath, OwnedVariant, Variant, fdo};

use crate::audio::{Audio, Fase};
use crate::cancion::Cancion;
use crate::cola::Repetir;

/// El nombre con que la app queda en D-Bus
const NOMBRE: &str = "org.mpris.MediaPlayer2.yourust";

/// Dónde viven las dos interfaces (la ruta la fija MPRIS)
const RUTA: &str = "/org/mpris/MediaPlayer2";

/// El `.desktop` de la app, sin la extensión: así el widget muestra nuestro ícono
const ESCRITORIO: &str = "yourust";

/// La "canción" que se informa cuando no suena nada (la fija MPRIS)
const SIN_CANCION: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

/// Cuánto se puede correr la posición de donde se esperaba antes de contarlo como un
/// salto (el vigilante pasa cada 200 ms, y a veces se atrasa un poco)
const TOLERANCIA: Duration = Duration::from_secs(1);

/// Lo que el sistema le pide a la app (lo que necesita la cola o la ventana)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pedido {
    Siguiente,
    Anterior,
    /// Play cuando no hay nada sonando: tocar la actual de la cola
    Tocar,
    /// Traer la ventana al frente (o volver a abrirla, si estaba en la bandeja)
    Mostrar,
    /// El clic en el ícono de la bandeja: si la ventana está al frente, la esconde en
    /// la bandeja; si no, la trae
    MostrarOEsconder,
    Salir,
    /// Desde la bandeja o un atajo global (las teclas multimedia van directo al motor)
    PlayPausa,
    SubirVolumen,
    BajarVolumen,
    /// Prender (`true`) o apagar el aleatorio, desde el widget
    Aleatorio(bool),
    /// Cómo repetir, desde el widget
    Repetir(Repetir),
}

// ---- Lo que usa la app -----------------------------------------------------------

/// Para contarle cosas al hilo de D-Bus (si se pudo registrar)
pub struct Mpris {
    cambios: SenderAsincrono<Cambio>,
    /// Lo último que se le contó, para no repetirlo
    ultima_cancion: Option<String>,
    ultima_fase: Option<Fase>,
    ultimo_volumen: Option<f32>,
    ultimo_aleatorio: Option<bool>,
    ultimo_repetir: Option<Repetir>,
    /// El título y artista de la que suena: si cambia, es otra canción (si solo
    /// cambia la portada, es la misma)
    ultimo_titulo_y_artista: Option<(String, String)>,
    /// Dónde iba la canción la última vez que se miró, y cuándo (para notar saltos)
    ultima_posicion: Option<(Duration, Instant)>,
    /// Cada canción nueva lleva un número propio (MPRIS lo pide para SetPosition)
    numero: u64,
}

/// Lo que la app le cuenta al hilo de D-Bus
#[derive(Clone, Debug, PartialEq)]
enum Cambio {
    Cancion(Option<Metadatos>),
    Fase(Fase),
    Volumen,
    Aleatorio(bool),
    Repetir(Repetir),
    /// Alguien movió la posición: va dónde quedó
    Salto(Duration),
}

/// Lo que se cuenta de la canción que suena
#[derive(Clone, Debug, PartialEq)]
struct Metadatos {
    numero: u64,
    titulo: String,
    artista: String,
    album: Option<String>,
    portada: Option<String>,
    duracion: Option<Duration>,
}

impl Mpris {
    /// Se registra en el sistema, en su propio hilo. `None` si no se pudo (sin D-Bus,
    /// o con otro yourust abierto): la app sigue igual, solo sin teclas multimedia.
    pub fn iniciar(audio: Audio, pedidos: Sender<Pedido>) -> Option<Self> {
        let (cambios, recibidos) = unbounded();
        // El hilo avisa si quedó registrado, para saber qué devolver
        let (avisar, esperar) = std::sync::mpsc::channel();
        let resultado = std::thread::Builder::new()
            .name("mpris".into())
            .spawn(move || {
                if let Err(error) = zbus::block_on(correr(audio, pedidos, recibidos, &avisar)) {
                    // Si falló antes de quedar registrado, la app se entera por acá
                    let _ = avisar.send(Err(error.to_string()));
                    log::debug!("mpris: {error}");
                }
            });
        if let Err(error) = resultado {
            log::warn!("no se pudo crear el hilo de las teclas multimedia: {error}");
            return None;
        }

        match esperar.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                log::warn!("sin teclas multimedia: {error}");
                return None;
            }
            Err(_) => {
                log::warn!("sin teclas multimedia: D-Bus no contestó");
                return None;
            }
        }

        log::info!("teclas multimedia listas (MPRIS)");
        let mpris = Self {
            cambios,
            ultima_cancion: None,
            ultima_fase: None,
            ultimo_volumen: None,
            ultimo_aleatorio: None,
            ultimo_repetir: None,
            ultimo_titulo_y_artista: None,
            ultima_posicion: None,
            numero: 0,
        };
        Some(mpris)
    }

    /// Le cuenta al sistema qué suena y cómo va. Se llama seguido (cada 200 ms): solo
    /// manda lo que cambió.
    pub fn actualizar(
        &mut self,
        cancion: Option<&Cancion>,
        portada: Option<String>,
        audio: &Audio,
        aleatorio: bool,
        repetir: Repetir,
    ) {
        let estado = &audio.estado;

        // La canción. La portada va en la clave porque primero llega el link de internet
        // y, cuando ya quedó en la caché, el archivo: hay fondos de pantalla y widgets
        // que solo muestran portadas que son archivos. La duración también: hay canciones
        // que llegan sin ella y la cola la anota cuando el motor la sabe (sin eso, el
        // widget se quedaba en -:-- y sin poder adelantar).
        let duracion = cancion.and_then(|cancion| cancion.duracion);
        let clave = cancion.map(|cancion| {
            format!(
                "{}\u{0}{}\u{0}{}\u{0}{:?}",
                cancion.titulo,
                cancion.artista,
                portada
                    .as_deref()
                    .unwrap_or_default(),
                duracion
            )
        });
        if clave != self.ultima_cancion {
            let titulo_y_artista = cancion.map(|cancion| {
                (
                    cancion
                        .titulo
                        .clone(),
                    cancion
                        .artista
                        .clone(),
                )
            });
            if titulo_y_artista != self.ultimo_titulo_y_artista {
                self.numero += 1;
                self.ultima_posicion = None;
                self.ultimo_titulo_y_artista = titulo_y_artista;
            }
            let metadatos = cancion.map(|cancion| Metadatos {
                numero: self.numero,
                titulo: cancion
                    .titulo
                    .clone(),
                artista: cancion
                    .artista
                    .clone(),
                album: cancion
                    .album
                    .clone(),
                portada: portada.clone(),
                duracion,
            });
            self.contar(Cambio::Cancion(metadatos));
            self.ultima_cancion = clave;
        }

        // La fase
        let fase = estado.fase();
        if Some(fase) != self.ultima_fase {
            self.contar(Cambio::Fase(fase));
            self.ultima_fase = Some(fase);
        }

        // El volumen (el valor lo lee el hilo de D-Bus directo del motor)
        let volumen = estado.volumen();
        if Some(volumen) != self.ultimo_volumen {
            self.contar(Cambio::Volumen);
            self.ultimo_volumen = Some(volumen);
        }

        // Aleatorio y repetir
        if Some(aleatorio) != self.ultimo_aleatorio {
            self.contar(Cambio::Aleatorio(aleatorio));
            self.ultimo_aleatorio = Some(aleatorio);
        }
        if Some(repetir) != self.ultimo_repetir {
            self.contar(Cambio::Repetir(repetir));
            self.ultimo_repetir = Some(repetir);
        }

        // Los saltos: si la posición no va donde debería, alguien la movió
        let posicion = estado.posicion();
        let ahora = Instant::now();
        if let Some((antes, cuando)) = self.ultima_posicion
            && hubo_salto(antes, posicion, ahora - cuando, fase == Fase::Sonando)
        {
            self.contar(Cambio::Salto(posicion));
        }
        self.ultima_posicion = Some((posicion, ahora));
    }

    fn contar(&self, cambio: Cambio) {
        // Solo falla si el hilo de D-Bus terminó (eso ya quedó en el registro)
        let _ = self
            .cambios
            .try_send(cambio);
    }
}

// ---- El hilo de D-Bus ------------------------------------------------------------

/// Registra la app en D-Bus y después va avisando lo que la app le cuenta. Los pedidos
/// del escritorio los atiende zbus en su propio hilo, mientras este espera cambios.
async fn correr(
    audio: Audio,
    pedidos: Sender<Pedido>,
    cambios: Receiver<Cambio>,
    avisar: &std::sync::mpsc::Sender<Result<(), String>>,
) -> zbus::Result<()> {
    let raiz = Raiz {
        pedidos: pedidos.clone(),
    };
    let reproductor = Reproductor {
        audio,
        pedidos,
        metadatos: None,
        fase: Fase::Detenido,
        aleatorio: false,
        repetir: Repetir::No,
    };
    let conexion = zbus::connection::Builder::session()
        .name(NOMBRE)
        .serve_at(RUTA, raiz)
        .serve_at(RUTA, reproductor)
        .build()
        .await?;
    let _ = avisar.send(Ok(()));

    let reproductor = conexion
        .object_server()
        .interface::<_, Reproductor>(RUTA)
        .await?;
    let emisor = reproductor.signal_emitter();
    while let Ok(cambio) = cambios
        .recv()
        .await
    {
        match cambio {
            Cambio::Cancion(metadatos) => {
                reproductor
                    .get_mut()
                    .await
                    .metadatos = metadatos;
                let datos = reproductor
                    .get()
                    .await;
                datos
                    .metadata_changed(emisor)
                    .await?;
            }
            Cambio::Fase(fase) => {
                reproductor
                    .get_mut()
                    .await
                    .fase = fase;
                let datos = reproductor
                    .get()
                    .await;
                datos
                    .playback_status_changed(emisor)
                    .await?;
            }
            Cambio::Volumen => {
                let datos = reproductor
                    .get()
                    .await;
                datos
                    .volume_changed(emisor)
                    .await?;
            }
            Cambio::Aleatorio(aleatorio) => {
                reproductor
                    .get_mut()
                    .await
                    .aleatorio = aleatorio;
                let datos = reproductor
                    .get()
                    .await;
                datos
                    .shuffle_changed(emisor)
                    .await?;
            }
            Cambio::Repetir(repetir) => {
                reproductor
                    .get_mut()
                    .await
                    .repetir = repetir;
                let datos = reproductor
                    .get()
                    .await;
                datos
                    .loop_status_changed(emisor)
                    .await?;
            }
            Cambio::Salto(posicion) => {
                Reproductor::seeked(emisor, microsegundos(posicion)).await?;
            }
        }
    }
    Ok(())
}

// ---- org.mpris.MediaPlayer2: la app en sí ------------------------------------------

struct Raiz {
    pedidos: Sender<Pedido>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Raiz {
    fn raise(&self) {
        let _ = self
            .pedidos
            .send(Pedido::Mostrar);
    }

    fn quit(&self) {
        let _ = self
            .pedidos
            .send(Pedido::Salir);
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn identity(&self) -> &str {
        "yourust"
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn desktop_entry(&self) -> &str {
        ESCRITORIO
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

// ---- org.mpris.MediaPlayer2.Player: lo que suena -----------------------------------

struct Reproductor {
    audio: Audio,
    pedidos: Sender<Pedido>,
    metadatos: Option<Metadatos>,
    fase: Fase,
    aleatorio: bool,
    repetir: Repetir,
}

impl Reproductor {
    fn pedir(&self, pedido: Pedido) {
        let _ = self
            .pedidos
            .send(pedido);
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Reproductor {
    // ---- Lo que piden ----

    fn next(&self) {
        self.pedir(Pedido::Siguiente);
    }

    fn previous(&self) {
        self.pedir(Pedido::Anterior);
    }

    fn pause(&self) {
        if self
            .audio
            .estado
            .fase()
            == Fase::Sonando
        {
            self.audio
                .pausar();
        }
    }

    fn play_pause(&self) {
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
            Fase::Cargando => {}
            Fase::Detenido | Fase::Error => self.pedir(Pedido::Tocar),
        }
    }

    fn stop(&self) {
        self.pause();
    }

    fn play(&self) {
        match self
            .audio
            .estado
            .fase()
        {
            Fase::Pausado => self
                .audio
                .seguir(),
            Fase::Detenido | Fase::Error => self.pedir(Pedido::Tocar),
            Fase::Sonando | Fase::Cargando => {}
        }
    }

    /// Adelanta (o retrocede, si es negativo) tantos microsegundos
    fn seek(&self, cuanto: i64) {
        let direccion = if cuanto >= 0 {
            Direccion::Adelante
        } else {
            Direccion::Atras
        };
        let cuanto = Duration::from_micros(cuanto.unsigned_abs());
        adelantar(&self.audio, direccion, cuanto);
    }

    /// Va a un punto de la canción. MPRIS manda el número de la canción: si ya cambió
    /// (el pedido llegó tarde), no se hace nada.
    fn set_position(&self, cancion: OwnedObjectPath, posicion: i64) {
        let es_la_que_suena = self
            .metadatos
            .as_ref()
            .is_some_and(|metadatos| cancion.as_str() == ruta_de_cancion(metadatos.numero));
        let estado = &self
            .audio
            .estado;
        if !es_la_que_suena || posicion < 0 || !estado.se_puede_adelantar() {
            return;
        }
        let posicion = Duration::from_micros(posicion.unsigned_abs());
        if posicion > estado.duracion() {
            return;
        }
        self.audio
            .adelantar(posicion);
    }

    fn open_uri(&self, _uri: String) {}

    #[zbus(signal)]
    async fn seeked(emisor: &SignalEmitter<'_>, posicion: i64) -> zbus::Result<()>;

    // ---- Cómo va ----

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        texto_de_fase(self.fase)
    }

    #[zbus(property)]
    fn loop_status(&self) -> &str {
        texto_de_repetir(self.repetir)
    }

    #[zbus(property)]
    fn set_loop_status(&mut self, texto: String) -> fdo::Result<()> {
        let repetir = repetir_de_texto(&texto)
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("LoopStatus desconocido: {texto}")))?;
        self.repetir = repetir;
        self.pedir(Pedido::Repetir(repetir));
        Ok(())
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.aleatorio
    }

    #[zbus(property)]
    fn set_shuffle(&mut self, aleatorio: bool) {
        self.aleatorio = aleatorio;
        self.pedir(Pedido::Aleatorio(aleatorio));
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        diccionario(
            self.metadatos
                .as_ref(),
        )
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        f64::from(
            self.audio
                .estado
                .volumen(),
        )
    }

    #[zbus(property)]
    fn set_volume(&mut self, volumen: f64) {
        self.audio
            .volumen(volumen.clamp(0.0, 1.0) as f32);
    }

    /// Se lee directo del motor; los saltos se avisan con Seeked
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        microsegundos(
            self.audio
                .estado
                .posicion(),
        )
    }

    // La velocidad no se puede cambiar: siempre 1
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn set_rate(&mut self, _velocidad: f64) {}

    #[zbus(property(emits_changed_signal = "const"))]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}

// ---- Ayudantes -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direccion {
    Adelante,
    Atras,
}

/// Adelanta o retrocede `cuanto`, sin pasarse del inicio ni del final
fn adelantar(audio: &Audio, direccion: Direccion, cuanto: Duration) {
    let estado = &audio.estado;
    if !estado.se_puede_adelantar() {
        return;
    }
    let destino = destino(estado.posicion(), estado.duracion(), direccion, cuanto);
    audio.adelantar(destino);
}

fn destino(
    posicion: Duration,
    duracion: Duration,
    direccion: Direccion,
    cuanto: Duration,
) -> Duration {
    match direccion {
        Direccion::Adelante => (posicion + cuanto).min(duracion),
        Direccion::Atras => posicion.saturating_sub(cuanto),
    }
}

/// Si la posición se fue lejos de donde debería estar: sonando avanza sola lo que pasó
/// desde la última vez; en pausa (o cargando) se queda quieta
fn hubo_salto(antes: Duration, ahora: Duration, paso: Duration, sonando: bool) -> bool {
    let esperada = if sonando { antes + paso } else { antes };
    ahora.abs_diff(esperada) > TOLERANCIA
}

fn microsegundos(tiempo: Duration) -> i64 {
    i64::try_from(tiempo.as_micros()).unwrap_or(i64::MAX)
}

fn ruta_de_cancion(numero: u64) -> String {
    format!("/cl/mati/yourust/cancion/{numero}")
}

fn texto_de_fase(fase: Fase) -> &'static str {
    match fase {
        // Mientras carga, para el escritorio ya está sonando (si no, el widget parpadea
        // entre canciones)
        Fase::Sonando | Fase::Cargando => "Playing",
        Fase::Pausado => "Paused",
        Fase::Detenido | Fase::Error => "Stopped",
    }
}

fn texto_de_repetir(repetir: Repetir) -> &'static str {
    match repetir {
        Repetir::No => "None",
        Repetir::Todas => "Playlist",
        Repetir::Una => "Track",
    }
}

fn repetir_de_texto(texto: &str) -> Option<Repetir> {
    match texto {
        "None" => Some(Repetir::No),
        "Playlist" => Some(Repetir::Todas),
        "Track" => Some(Repetir::Una),
        _ => None,
    }
}

/// Los metadatos como los pide MPRIS (los nombres son los de xesam)
fn diccionario(metadatos: Option<&Metadatos>) -> HashMap<String, OwnedVariant> {
    let mut diccionario = HashMap::new();
    let Some(metadatos) = metadatos else {
        diccionario.insert("mpris:trackid".to_owned(), valor(ruta(SIN_CANCION)));
        return diccionario;
    };

    let id = ruta(&ruta_de_cancion(metadatos.numero));
    diccionario.insert("mpris:trackid".to_owned(), valor(id));
    if let Some(duracion) = metadatos.duracion {
        diccionario.insert("mpris:length".to_owned(), valor(microsegundos(duracion)));
    }
    if let Some(portada) = &metadatos.portada {
        diccionario.insert("mpris:artUrl".to_owned(), valor(portada.as_str()));
    }
    diccionario.insert(
        "xesam:title".to_owned(),
        valor(
            metadatos
                .titulo
                .as_str(),
        ),
    );
    diccionario.insert(
        "xesam:artist".to_owned(),
        valor(vec![
            metadatos
                .artista
                .as_str(),
        ]),
    );
    if let Some(album) = &metadatos.album {
        diccionario.insert("xesam:album".to_owned(), valor(album.as_str()));
    }
    diccionario
}

fn ruta(texto: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(texto).expect("las rutas de las canciones son válidas")
}

fn valor<'a>(valor: impl Into<Variant<'a>>) -> OwnedVariant {
    valor
        .into()
        .try_to_owned()
        .expect("un valor simple siempre se puede copiar")
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    const DURACION: Duration = Duration::from_secs(200);
    const SALTO: Duration = Duration::from_secs(10);

    #[test]
    fn adelantar_no_pasa_del_final() {
        let posicion = Duration::from_secs(195);
        assert_eq!(
            destino(posicion, DURACION, Direccion::Adelante, SALTO),
            DURACION
        );
    }

    #[test]
    fn retroceder_no_pasa_del_inicio() {
        let posicion = Duration::from_secs(4);
        assert_eq!(
            destino(posicion, DURACION, Direccion::Atras, SALTO),
            Duration::ZERO
        );
    }

    #[test]
    fn un_salto_normal() {
        let posicion = Duration::from_secs(60);
        assert_eq!(
            destino(
                posicion,
                DURACION,
                Direccion::Adelante,
                Duration::from_secs(5)
            ),
            Duration::from_secs(65)
        );
        assert_eq!(
            destino(posicion, DURACION, Direccion::Atras, SALTO),
            Duration::from_secs(50)
        );
    }

    #[test]
    fn sonando_avanzar_solo_no_es_un_salto() {
        let antes = Duration::from_secs(30);
        let paso = Duration::from_millis(200);
        assert!(!hubo_salto(antes, antes + paso, paso, true));
        // Un vigilante atrasado tampoco
        assert!(!hubo_salto(
            antes,
            antes + paso,
            Duration::from_millis(900),
            true
        ));
    }

    #[test]
    fn adelantar_o_volver_es_un_salto() {
        let antes = Duration::from_secs(30);
        let paso = Duration::from_millis(200);
        assert!(hubo_salto(antes, Duration::from_secs(90), paso, true));
        assert!(hubo_salto(antes, Duration::from_secs(5), paso, true));
        // En pausa la posición no se mueve: si se movió, alguien la movió
        assert!(!hubo_salto(antes, antes, Duration::from_secs(10), false));
        assert!(hubo_salto(antes, Duration::from_secs(60), paso, false));
    }

    #[test]
    fn repetir_ida_y_vuelta() {
        for repetir in [
            Repetir::No,
            Repetir::Todas,
            Repetir::Una,
        ] {
            assert_eq!(repetir_de_texto(texto_de_repetir(repetir)), Some(repetir));
        }
        assert_eq!(repetir_de_texto("Cualquiera"), None);
    }

    #[test]
    fn los_metadatos_de_una_cancion() {
        let metadatos = Metadatos {
            numero: 7,
            titulo: "Kasane".to_owned(),
            artista: "Teto".to_owned(),
            album: None,
            portada: Some("file:///tmp/portada.jpg".to_owned()),
            duracion: Some(Duration::from_secs(3)),
        };
        let diccionario = diccionario(Some(&metadatos));
        let id: OwnedObjectPath = diccionario["mpris:trackid"]
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(id.as_str(), "/cl/mati/yourust/cancion/7");
        let largo: i64 = diccionario["mpris:length"]
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(largo, 3_000_000);
        assert!(diccionario.contains_key("mpris:artUrl"));
        assert!(!diccionario.contains_key("xesam:album"));
    }

    #[test]
    fn sin_cancion_va_la_ruta_de_nada() {
        let diccionario = diccionario(None);
        assert_eq!(diccionario.len(), 1);
        assert!(diccionario.contains_key("mpris:trackid"));
    }
}
