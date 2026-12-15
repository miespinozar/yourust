// Las playlists en la app: su página (ver vistas/playlist.rs), "Agregar a playlist",
// crear, renombrar y borrar (las ventanitas de vistas/dialogo.rs), y sacar o mover
// canciones de las tuyas.
//
// Los cambios se ven al tiro y se le avisan a YouTube Music en segundo plano. Si
// YouTube no los acepta, se avisa y la playlist se vuelve a pedir tal como quedó allá.

use std::time::Duration;

use gpui::{Context, Focusable, Window, prelude::*};

use crate::biblioteca::{self, Destino, OpcionPlaylist, Tarjeta};
use crate::cancion::Cancion;
use crate::cola::Cola;
use crate::sesion;

use super::{EstadoBiblioteca, Pagina, Yourust};

/// Cuánto se ve un aviso como "Se agregó a «Rock»" antes de irse solo
const AVISO_DURA: Duration = Duration::from_secs(4);

// ---- Estados -------------------------------------------------------------------

/// Una playlist abierta en su página
pub struct PlaylistAbierta {
    pub id: String,
    pub titulo: String,
    /// La carátula de la cabecera, si vino
    pub portada: Option<String>,
    /// Si es tuya: entonces se pueden sacar y mover canciones, renombrarla y borrarla
    pub propia: bool,
    pub canciones: Vec<Cancion>,
    /// Si ya llegaron todas sus páginas. Para mover canciones hace falta tenerlas todas
    /// (si no, "antes de cuál" podría ser una que todavía no llega).
    pub completa: bool,
}

/// En qué anda la página de playlist
pub enum EstadoPlaylist {
    Nada,
    Cargando(String),
    Lista(PlaylistAbierta),
    Error(String),
}

/// Una ventanita encima de todo (ver vistas/dialogo.rs)
pub enum Dialogo {
    /// "Agregar a playlist": tus playlists (cuando llegan) para elegir una
    Agregar {
        cancion: Cancion,
        opciones: Option<Result<Vec<OpcionPlaylist>, String>>,
    },
    /// El nombre de una playlist nueva (con la canción adentro, si viene de "Agregar")
    Nueva { cancion: Option<Cancion> },
    /// El nombre nuevo de una playlist tuya
    Renombrar { id: String },
    /// "¿Borrar la playlist?"
    Borrar { id: String, titulo: String },
    /// Las opciones de reproducción: el temporizador para dormir y saltar silencios
    /// (ver app/reproduccion.rs)
    Opciones,
    /// El ecualizador (se abre desde las opciones)
    Ecualizador,
    /// Los temas y el acento (se abre desde las opciones)
    Temas,
    /// Las fuentes instaladas para elegir (se abre desde los temas)
    Fuentes,
}

impl Yourust {
    // ---- La página ----

    /// Abre la página de una playlist. Los mixes (RD…) suenan directo, como en
    /// YouTube Music: no tienen una página que mostrar.
    pub fn abrir_pagina_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        if id.starts_with("RD") && !id.starts_with("RDCLAK") {
            self.abrir_playlist(id, cx);
            return;
        }
        if self.pagina != Pagina::Playlist {
            self.pagina_antes_de_la_playlist = self.pagina;
        }
        self.pagina = Pagina::Playlist;
        self.cargar_pagina_playlist(id, cx);
    }

    /// "← Volver": a donde se estaba antes de abrir la playlist
    pub fn volver_de_la_playlist(&mut self, cx: &mut Context<Self>) {
        self.pagina = self.pagina_antes_de_la_playlist;
        cx.notify();
    }

    /// Pide la playlist (la primera página se ve altiro, el resto llega después)
    fn cargar_pagina_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        // Sin sesión también: las playlists públicas se piden como visitante
        let actual = sesion::actual();
        self.playlist = EstadoPlaylist::Cargando(id.to_owned());
        cx.notify();

        let id = id.to_owned();
        let tarea = cx.background_spawn({
            let id = id.clone();
            async move {
                biblioteca::playlist(actual.as_ref(), &id).map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                // Si mientras tanto se abrió otra, esta llegó tarde
                if !matches!(&app.playlist, EstadoPlaylist::Cargando(esperada) if *esperada == id) {
                    return;
                }
                match resultado {
                    Ok(pagina) => {
                        let siguiente = pagina.siguiente;
                        app.playlist = EstadoPlaylist::Lista(PlaylistAbierta {
                            id: id.clone(),
                            titulo: pagina.titulo,
                            portada: pagina.portada,
                            propia: pagina.propia,
                            canciones: pagina.canciones,
                            completa: siguiente.is_none(),
                        });
                        app.pedir_portadas(cx);
                        if let Some(ficha) = siguiente {
                            app.completar_pagina_playlist(id, ficha, cx);
                        }
                    }
                    Err(error) => {
                        log::warn!("no se pudo traer la playlist: {error}");
                        app.playlist = EstadoPlaylist::Error(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Trae el resto de la playlist abierta y lo agrega, si para entonces sigue abierta
    fn completar_pagina_playlist(&mut self, id: String, ficha: String, cx: &mut Context<Self>) {
        // Sin sesión también: las playlists públicas se piden como visitante
        let actual = sesion::actual();
        let tarea =
            cx.background_spawn(
                async move { biblioteca::resto_de_playlist(actual.as_ref(), &ficha) },
            );
        cx.spawn(async move |vista, cx| {
            let resto = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                let EstadoPlaylist::Lista(abierta) = &mut app.playlist else {
                    return;
                };
                if abierta.id != id {
                    return;
                }
                log::info!("playlist: {} canciones más", resto.len());
                // Si ya se le dio play, el resto también va a la cola
                let titulo = abierta
                    .titulo
                    .clone();
                let primera = abierta
                    .canciones
                    .first()
                    .cloned();
                abierta
                    .canciones
                    .extend(
                        resto
                            .iter()
                            .cloned(),
                    );
                abierta.completa = true;
                app.sumar_a_la_cola(Some(&titulo), primera.as_ref(), resto);
                app.pedir_portadas(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Clic en una canción de la página, o en "Reproducir" (`indice` 0): suenan todas
    /// desde esa
    pub fn tocar_de_la_playlist(&mut self, indice: usize, cx: &mut Context<Self>) {
        let EstadoPlaylist::Lista(abierta) = &self.playlist else {
            return;
        };
        if indice
            >= abierta
                .canciones
                .len()
        {
            return;
        }
        self.cambiar_cola(
            Cola {
                tipo: Some("Playlist".into()),
                titulo: Some(
                    abierta
                        .titulo
                        .clone(),
                ),
                canciones: abierta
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

    // ---- Sacar y mover canciones de una playlist tuya ----

    /// Saca una canción de la playlist abierta (si es tuya)
    pub fn sacar_de_la_playlist(&mut self, indice: usize, cx: &mut Context<Self>) {
        let EstadoPlaylist::Lista(abierta) = &mut self.playlist else {
            return;
        };
        if !abierta.propia
            || indice
                >= abierta
                    .canciones
                    .len()
        {
            return;
        }
        let (Some(actual), Some(video_id)) = (
            sesion::actual(),
            abierta.canciones[indice]
                .video_id()
                .map(str::to_owned),
        ) else {
            return;
        };
        let cancion = abierta
            .canciones
            .remove(indice);
        let id = abierta
            .id
            .clone();
        cx.notify();

        let entrada = cancion
            .entrada
            .clone();
        let tarea = cx.background_spawn({
            let id = id.clone();
            async move {
                biblioteca::sacar_de_playlist(&actual, &id, &video_id, entrada.as_deref())
                    .map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| match resultado {
                Ok(()) => app.avisar_un_rato(format!("Se sacó «{}»", cancion.titulo), cx),
                Err(error) => app.cambio_fallido(&id, "No se pudo sacar la canción", &error, cx),
            });
        })
        .detach();
    }

    /// Arrastrar y soltar: la canción `desde` queda en el lugar `hasta` de la playlist
    /// abierta (si es tuya y ya llegó entera)
    pub fn mover_en_la_playlist(&mut self, desde: usize, hasta: usize, cx: &mut Context<Self>) {
        let EstadoPlaylist::Lista(abierta) = &mut self.playlist else {
            return;
        };
        let total = abierta
            .canciones
            .len();
        if !abierta.propia
            || !abierta.completa
            || desde == hasta
            || desde >= total
            || hasta >= total
        {
            return;
        }
        let Some(actual) = sesion::actual() else {
            return;
        };
        let Some(entrada) = abierta.canciones[desde]
            .entrada
            .clone()
        else {
            self.avisar_un_rato("Esta canción no se puede mover".into(), cx);
            return;
        };

        let cancion = abierta
            .canciones
            .remove(desde);
        abierta
            .canciones
            .insert(hasta, cancion);
        // YouTube la deja "antes de" la que queda después de ella (o al final)
        let antes_de = abierta
            .canciones
            .get(hasta + 1)
            .and_then(|siguiente| {
                siguiente
                    .entrada
                    .clone()
            });
        let id = abierta
            .id
            .clone();
        cx.notify();

        let tarea = cx.background_spawn({
            let id = id.clone();
            async move {
                biblioteca::mover_en_playlist(&actual, &id, &entrada, antes_de.as_deref())
                    .map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                if let Err(error) = resultado {
                    app.cambio_fallido(&id, "No se pudo mover la canción", &error, cx);
                }
            });
        })
        .detach();
    }

    /// Un cambio que YouTube no aceptó: se avisa y, si esa playlist sigue abierta, se
    /// vuelve a pedir para mostrarla como quedó de verdad
    fn cambio_fallido(&mut self, id: &str, que: &str, error: &str, cx: &mut Context<Self>) {
        log::warn!("{que}: {error}");
        self.avisar_un_rato(format!("{que}: {error}"), cx);
        if matches!(&self.playlist, EstadoPlaylist::Lista(abierta) if abierta.id == id) {
            self.cargar_pagina_playlist(id, cx);
        }
    }

    // ---- Agregar a playlist ----

    /// Abre "Agregar a playlist" para una canción y pide tus playlists
    pub fn abrir_agregar(&mut self, cancion: &Cancion, cx: &mut Context<Self>) {
        let (Some(actual), Some(video_id)) = (
            sesion::actual(),
            cancion
                .video_id()
                .map(str::to_owned),
        ) else {
            return;
        };
        self.dialogo = Some(Dialogo::Agregar {
            cancion: cancion.clone(),
            opciones: None,
        });
        cx.notify();

        let tarea = cx.background_spawn({
            let video_id = video_id.clone();
            async move {
                biblioteca::playlists_para_agregar(&actual, &video_id)
                    .map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                // Si mientras tanto se cerró o es de otra canción, llegó tarde
                let Some(Dialogo::Agregar { cancion, opciones }) = &mut app.dialogo else {
                    return;
                };
                if cancion.video_id() != Some(video_id.as_str()) {
                    return;
                }
                if let Err(error) = &resultado {
                    log::warn!("no se pudieron traer tus playlists: {error}");
                }
                *opciones = Some(resultado);
                cx.notify();
            });
        })
        .detach();
    }

    /// Elegiste una playlist en "Agregar a playlist"
    pub fn agregar_a(&mut self, opcion: &OpcionPlaylist, cx: &mut Context<Self>) {
        let Some(Dialogo::Agregar { cancion, .. }) = self
            .dialogo
            .take()
        else {
            return;
        };
        cx.notify();
        let (Some(actual), Some(video_id)) = (
            sesion::actual(),
            cancion
                .video_id()
                .map(str::to_owned),
        ) else {
            return;
        };
        let OpcionPlaylist { id, titulo, .. } = opcion.clone();

        let tarea = cx.background_spawn({
            let id = id.clone();
            async move {
                biblioteca::agregar_a_playlist(&actual, &id, &video_id)
                    .map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                match resultado {
                    Ok(true) => app.avisar_un_rato(format!("Se agregó a «{titulo}»"), cx),
                    Ok(false) => app.avisar_un_rato(format!("Ya estaba en «{titulo}»"), cx),
                    Err(error) => {
                        log::warn!("no se pudo agregar a la playlist: {error}");
                        app.avisar_un_rato(format!("No se pudo agregar: {error}"), cx);
                    }
                }
                // Si esa playlist está abierta, se pide de nuevo para que aparezca
                if matches!(&app.playlist, EstadoPlaylist::Lista(abierta) if abierta.id == id) {
                    app.cargar_pagina_playlist(&id, cx);
                }
            });
        })
        .detach();
    }

    // ---- Crear, renombrar y borrar ----

    /// Abre la ventanita para el nombre de una playlist nueva. Con `cancion` (desde
    /// "Agregar a playlist"), la playlist se crea con ella adentro.
    pub fn abrir_nueva(
        &mut self,
        cancion: Option<Cancion>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dialogo = Some(Dialogo::Nueva { cancion });
        self.preparar_caja_nombre("", window, cx);
    }

    /// Abre la ventanita para cambiarle el nombre a la playlist abierta
    pub fn abrir_renombrar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let EstadoPlaylist::Lista(abierta) = &self.playlist else {
            return;
        };
        let titulo = abierta
            .titulo
            .clone();
        self.dialogo = Some(Dialogo::Renombrar {
            id: abierta
                .id
                .clone(),
        });
        self.preparar_caja_nombre(&titulo, window, cx);
    }

    /// Pregunta si de verdad borrar la playlist abierta
    pub fn pedir_borrar(&mut self, cx: &mut Context<Self>) {
        let EstadoPlaylist::Lista(abierta) = &self.playlist else {
            return;
        };
        self.dialogo = Some(Dialogo::Borrar {
            id: abierta
                .id
                .clone(),
            titulo: abierta
                .titulo
                .clone(),
        });
        cx.notify();
    }

    pub fn cerrar_dialogo(&mut self, cx: &mut Context<Self>) {
        self.dialogo = None;
        cx.notify();
    }

    /// La caja del nombre con un texto (todo seleccionado) y el cursor ahí
    fn preparar_caja_nombre(&mut self, texto: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.caja_nombre
            .update(cx, |caja, cx| caja.poner_texto(texto, cx));
        let foco = self
            .caja_nombre
            .focus_handle(cx);
        window.focus(&foco, cx);
        cx.notify();
    }

    /// "Crear", "Guardar" o "Borrar" en la ventanita (o Enter en la caja del nombre)
    pub fn confirmar_dialogo(&mut self, cx: &mut Context<Self>) {
        let nombre = self
            .caja_nombre
            .read(cx)
            .texto()
            .trim()
            .to_owned();
        match self
            .dialogo
            .take()
        {
            Some(Dialogo::Nueva { cancion }) => {
                if nombre.is_empty() {
                    // Sin nombre no se crea: la ventanita sigue abierta
                    self.dialogo = Some(Dialogo::Nueva { cancion });
                    return;
                }
                self.crear(nombre, cancion, cx);
            }
            Some(Dialogo::Renombrar { id }) => {
                if nombre.is_empty() {
                    self.dialogo = Some(Dialogo::Renombrar { id });
                    return;
                }
                self.renombrar(id, nombre, cx);
            }
            Some(Dialogo::Borrar { id, titulo }) => self.borrar(id, titulo, cx),
            // "Agregar" se confirma eligiendo una playlist (ver `agregar_a`)
            otro => self.dialogo = otro,
        }
        cx.notify();
    }

    fn crear(&mut self, nombre: String, cancion: Option<Cancion>, cx: &mut Context<Self>) {
        let Some(actual) = sesion::actual() else {
            return;
        };
        let video_id = cancion
            .as_ref()
            .and_then(Cancion::video_id)
            .map(str::to_owned);
        let tarea = cx.background_spawn({
            let nombre = nombre.clone();
            async move {
                biblioteca::crear_playlist(&actual, &nombre, video_id.as_deref())
                    .map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| match resultado {
                Ok(id) => {
                    log::info!("playlist nueva: {id}");
                    // Queda primera en "Tus playlists", como en YouTube Music
                    if let EstadoBiblioteca::Lista(cargada) = &mut app.biblioteca {
                        cargada
                            .playlists
                            .insert(
                                0,
                                Tarjeta {
                                    titulo: nombre.clone(),
                                    subtitulo: "Playlist".into(),
                                    portada: None,
                                    destino: Destino::Playlist(id.clone()),
                                },
                            );
                    }
                    if cancion.is_some() {
                        app.avisar_un_rato(format!("Se creó «{nombre}» con la canción"), cx);
                    } else {
                        app.abrir_pagina_playlist(&id, cx);
                    }
                }
                Err(error) => {
                    log::warn!("no se pudo crear la playlist: {error}");
                    app.avisar_un_rato(format!("No se pudo crear la playlist: {error}"), cx);
                }
            });
        })
        .detach();
    }

    fn renombrar(&mut self, id: String, nombre: String, cx: &mut Context<Self>) {
        let Some(actual) = sesion::actual() else {
            return;
        };
        self.anotar_nombre(&id, &nombre);
        let tarea = cx.background_spawn({
            let id = id.clone();
            async move {
                biblioteca::renombrar_playlist(&actual, &id, &nombre)
                    .map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                if let Err(error) = resultado {
                    // La biblioteca se queda con el nombre nuevo hasta que se vuelva a
                    // pedir; la página abierta se pide de nuevo con el de verdad
                    app.cambio_fallido(&id, "No se pudo cambiar el nombre", &error, cx);
                }
            });
        })
        .detach();
    }

    /// El nombre nuevo en la página abierta y en "Tus playlists"
    fn anotar_nombre(&mut self, id: &str, nombre: &str) {
        if let EstadoPlaylist::Lista(abierta) = &mut self.playlist
            && abierta.id == id
        {
            abierta.titulo = nombre.to_owned();
        }
        if let EstadoBiblioteca::Lista(cargada) = &mut self.biblioteca {
            for tarjeta in &mut cargada.playlists {
                if tarjeta.destino == Destino::Playlist(id.to_owned()) {
                    tarjeta.titulo = nombre.to_owned();
                }
            }
        }
    }

    fn borrar(&mut self, id: String, titulo: String, cx: &mut Context<Self>) {
        let Some(actual) = sesion::actual() else {
            return;
        };
        let tarea = cx.background_spawn({
            let id = id.clone();
            async move {
                biblioteca::borrar_playlist(&actual, &id).map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                match resultado {
                    Ok(()) => {
                        if let EstadoBiblioteca::Lista(cargada) = &mut app.biblioteca {
                            cargada
                                .playlists
                                .retain(|tarjeta| {
                                    tarjeta.destino != Destino::Playlist(id.clone())
                                });
                        }
                        // Si se estaba viendo, se vuelve a donde se estaba
                        if matches!(&app.playlist, EstadoPlaylist::Lista(abierta) if abierta.id == id)
                        {
                            app.playlist = EstadoPlaylist::Nada;
                            if app.pagina == Pagina::Playlist {
                                app.pagina = app.pagina_antes_de_la_playlist;
                            }
                        }
                        app.avisar_un_rato(format!("Se borró «{titulo}»"), cx);
                    }
                    Err(error) => {
                        log::warn!("no se pudo borrar la playlist: {error}");
                        app.avisar_un_rato(format!("No se pudo borrar la playlist: {error}"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Al salir de la cuenta: la playlist abierta y la ventanita eran de esa cuenta
    pub(super) fn cerrar_playlists(&mut self) {
        self.playlist = EstadoPlaylist::Nada;
        self.dialogo = None;
        if self.pagina == Pagina::Playlist {
            self.pagina = self.pagina_antes_de_la_playlist;
        }
    }

    // ---- Avisos ----

    /// Muestra un aviso abajo del título (en el reproductor) y lo saca solo después de
    /// unos segundos, si para entonces sigue siendo ese
    pub fn avisar_un_rato(&mut self, texto: String, cx: &mut Context<Self>) {
        self.aviso = Some(texto.clone());
        cx.notify();
        let espera = cx
            .background_executor()
            .timer(AVISO_DURA);
        cx.spawn(async move |vista, cx| {
            espera.await;
            let _ = vista.update(cx, |app, cx| {
                if app
                    .aviso
                    .as_deref()
                    == Some(texto.as_str())
                {
                    app.aviso = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
