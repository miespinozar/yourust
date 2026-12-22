// La biblioteca de la cuenta y lo que se toca desde ahí.
//
// - La Biblioteca (y el inicio) llegan en partes: primero lo que se ve arriba y
//   después el resto (ver biblioteca.rs).
// - Un clic en una tarjeta hace lo suyo: una canción suena con su radio, un álbum o
//   una playlist suenan (o se abren), un artista o un podcast abren su página.
// - Una playlist que suena llega por páginas: la primera suena al tiro y el resto se
//   suma a la cola cuando llega.
// - Me gusta: se marca al tiro y, si YouTube no lo acepta, vuelve a como estaba.

use gpui::Context;

use crate::biblioteca::{self, Destino, Tarjeta};
use crate::cancion::Cancion;
use crate::cola::Cola;
use crate::enlace::Enlace;
use crate::sesion::{self};

use super::{EstadoBiblioteca, Pagina, Yourust, en_segundo_plano, texto_del_error};

impl Yourust {
    /// Pide la biblioteca y el inicio de la cuenta, en segundo plano
    pub(super) fn pedir_biblioteca(&mut self, cx: &mut Context<Self>) {
        let Some(actual) = sesion::actual() else {
            self.biblioteca = EstadoBiblioteca::Nada;
            return;
        };
        self.biblioteca = EstadoBiblioteca::Cargando;
        en_segundo_plano(
            cx,
            async move { biblioteca::cargar(&actual) },
            move |app, cargada, cx| {
                // Si mientras tanto salió de la cuenta, esta llegó tarde
                if sesion::actual().is_none() {
                    return;
                }
                log::info!(
                    "biblioteca: {} canciones que te gustan, {} playlists, {} álbumes, \
                     {} carruseles en el inicio",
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
            },
        )
        .detach();
    }

    /// Trae las páginas que faltan de la biblioteca y las agrega
    pub(super) fn completar_biblioteca(
        &mut self,
        siguientes: biblioteca::Siguientes,
        cx: &mut Context<Self>,
    ) {
        let Some(actual) = sesion::actual() else {
            return;
        };
        en_segundo_plano(
            cx,
            async move { biblioteca::completar(&actual, &siguientes) },
            move |app, resto, cx| {
                // Si mientras tanto salió de la cuenta, esto llegó tarde
                let EstadoBiblioteca::Lista(cargada) = &mut app.biblioteca else {
                    return;
                };
                if sesion::actual().is_none() {
                    return;
                }
                log::info!(
                    "biblioteca completa: {} canciones que te gustan, {} playlists \
                     y {} álbumes más",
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
            },
        )
        .detach();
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
                self.tocar_cola(Cola::de_una(cancion.clone()), cx);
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
    pub(super) fn abrir_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        // Sin sesión también: las playlists públicas se piden como visitante
        let actual = sesion::actual();
        self.aviso = Some("Cargando la playlist…".into());
        self.pagina = Pagina::Inicio;
        let id = id.to_owned();
        en_segundo_plano(
            cx,
            async move { biblioteca::playlist(actual.as_ref(), &id).map_err(texto_del_error) },
            move |app, resultado, cx| {
                match resultado {
                    Ok(pagina)
                        if !pagina
                            .canciones
                            .is_empty() =>
                    {
                        app.tocar_cola(
                            Cola {
                                tipo: Some("Playlist".into()),
                                titulo: Some(pagina.titulo),
                                canciones: pagina.canciones,
                                actual: 0,
                                ..Cola::default()
                            },
                            cx,
                        );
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
            },
        )
        .detach();
    }

    /// Trae el resto de la playlist que está en la cola (las páginas después de la
    /// primera) y lo agrega al final, si para entonces la cola sigue siendo esa
    pub(super) fn completar_playlist(&mut self, ficha: String, cx: &mut Context<Self>) {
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

        en_segundo_plano(
            cx,
            async move { biblioteca::resto_de_playlist(actual.as_ref(), &ficha) },
            move |app, resto, cx| {
                if app.sumar_a_la_cola(titulo.as_deref(), primera.as_ref(), resto) {
                    log::info!("playlist: llegó el resto a la cola");
                    app.pedir_portadas(cx);
                    cx.notify();
                }
            },
        )
        .detach();
    }

    /// Agrega el resto de una playlist al final de la cola, si la cola sigue siendo esa
    /// (la reconoce por su título y su primera canción). Si la que suena era la última,
    /// ahora hay siguiente: queda preparada. Devuelve si se agregó.
    pub(super) fn sumar_a_la_cola(
        &mut self,
        titulo: Option<&str>,
        primera: Option<&Cancion>,
        resto: Vec<Cancion>,
    ) -> bool {
        // Con el aleatorio, la cola está revuelta: la primera de la lista es la del
        // orden de antes
        let primera_de_la_cola = match &self.orden_original {
            Some(original) => original.first(),
            None => self
                .cola
                .canciones
                .first(),
        };
        let sigue_siendo_esa = self
            .cola
            .titulo
            .as_deref()
            == titulo
            && primera_de_la_cola == primera;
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
        self.tocar_cola(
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
    }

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
        let cancion = cancion.clone();
        en_segundo_plano(
            cx,
            async move { biblioteca::me_gusta(&actual, &id, gusta).map_err(texto_del_error) },
            move |app, resultado, cx| {
                app.me_gusta_enviando
                    .remove(&video_id);
                if let Err(error) = resultado {
                    log::warn!("no se pudo cambiar el me gusta: {error}");
                    app.anotar_me_gusta(&cancion, gustaba);
                    app.aviso = Some(format!("No se pudo cambiar el me gusta: {error}"));
                }
                cx.notify();
            },
        )
        .detach();
    }

    /// Pone o saca la canción de "Canciones que te gustan" (la nueva queda primera,
    /// como en YouTube Music)
    pub(super) fn anotar_me_gusta(&mut self, cancion: &Cancion, gusta: bool) {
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

    // ---- Los estantes del inicio ----

    /// Las flechas ‹ › de un estante: `paso` páginas para adelante (o para atrás, si es
    /// negativo). La vista no deja pasarse del final.
    pub fn mover_estante(&mut self, titulo: &str, paso: isize, cx: &mut Context<Self>) {
        let pagina = self
            .paginas_de_estantes
            .entry(titulo.to_owned())
            .or_default();
        *pagina = pagina.saturating_add_signed(paso);
        cx.notify();
    }

    /// "Tocar todo" de un estante de canciones: suenan todas, desde la primera
    pub fn tocar_estante(&mut self, titulo: &str, cx: &mut Context<Self>) {
        let EstadoBiblioteca::Lista(cargada) = &self.biblioteca else {
            return;
        };
        let Some(estante) = cargada
            .inicio
            .iter()
            .find(|estante| estante.titulo == titulo)
        else {
            return;
        };
        let canciones: Vec<Cancion> = estante
            .tarjetas
            .iter()
            .filter_map(|tarjeta| match &tarjeta.destino {
                Destino::Cancion(cancion) => Some(cancion.clone()),
                _ => None,
            })
            .collect();
        if canciones.is_empty() {
            return;
        }
        self.tocar_cola(
            Cola {
                tipo: Some("Lista".into()),
                titulo: Some(titulo.to_owned()),
                canciones,
                ..Cola::default()
            },
            cx,
        );
    }
}
