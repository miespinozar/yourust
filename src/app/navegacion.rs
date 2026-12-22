// Moverse por la app desde la barra de arriba: atrás, adelante y recargar. Además, los
// chips de ánimos de arriba del inicio, la barra lateral recogida y el menú de la
// cuenta.
//
// Atrás y adelante: cada vez que se dibuja, se anota en qué "lugar" se está (la página
// y, si es de algo, de qué: un artista, una playlist…). Si cambió, el lugar de antes va
// a la lista de atrás. Así sirve para cualquier forma de llegar (la barra lateral, una
// tarjeta, un link, "← Volver") sin tener que avisar en cada una. Volver a un lugar es
// abrirlo de nuevo (los artistas salen de la memoria, al tiro).

use gpui::{Context, Window};

use crate::explorar;
use crate::sesion;

use super::{
    Busqueda, EstadoArtista, EstadoExplorar, EstadoPlaylist, EstadoPodcast, Pagina, Yourust,
    en_segundo_plano, texto_del_error,
};

/// Lo más que se recuerda para atrás
const TOPE_ATRAS: usize = 50;

/// Cuántos chips de ánimos van arriba del inicio
const CHIPS_DEL_INICIO: usize = 10;

/// Dónde se está: la página y, si es de algo, de qué
#[derive(Clone, PartialEq, Eq)]
pub enum Lugar {
    /// Inicio, Buscar, Explorar, Biblioteca, Ahora suena o el Historial
    Pagina(Pagina),
    Artista(String),
    Playlist(String),
    Podcast(String),
    /// Un ánimo o género, por sus `params`
    Animo(String),
}

/// Lo que se recuerda para atrás y adelante
#[derive(Default)]
pub struct Navegacion {
    atras: Vec<Lugar>,
    adelante: Vec<Lugar>,
    /// Dónde se estaba la última vez que se dibujó
    visto: Option<Lugar>,
}

impl Yourust {
    // ---- Atrás y adelante ----

    /// Dónde se está ahora
    fn lugar_actual(&self) -> Option<Lugar> {
        match self.pagina {
            Pagina::Artista => match &self.artista {
                EstadoArtista::Cargando(id) => Some(Lugar::Artista(id.clone())),
                EstadoArtista::Listo(artista) => Some(Lugar::Artista(
                    artista
                        .id
                        .clone(),
                )),
                EstadoArtista::Nada | EstadoArtista::Error(_) => None,
            },
            Pagina::Playlist => match &self.playlist {
                EstadoPlaylist::Cargando(id) => Some(Lugar::Playlist(id.clone())),
                EstadoPlaylist::Lista(abierta) => Some(Lugar::Playlist(
                    abierta
                        .id
                        .clone(),
                )),
                EstadoPlaylist::Nada | EstadoPlaylist::Error(_) => None,
            },
            Pagina::Podcast => match &self.podcast {
                EstadoPodcast::Cargando(id) => Some(Lugar::Podcast(id.clone())),
                EstadoPodcast::Listo(podcast) => Some(Lugar::Podcast(
                    podcast
                        .id
                        .clone(),
                )),
                EstadoPodcast::Nada | EstadoPodcast::Error(_) => None,
            },
            Pagina::Animo => self
                .params_del_animo
                .clone()
                .map(Lugar::Animo),
            pagina => Some(Lugar::Pagina(pagina)),
        }
    }

    /// Anota dónde se está (se llama cada vez que se dibuja). Si cambió, el lugar de
    /// antes queda para "atrás" y lo de "adelante" se olvida.
    pub(super) fn anotar_lugar(&mut self) {
        let actual = self.lugar_actual();
        if actual.is_none()
            || actual
                == self
                    .navegacion
                    .visto
        {
            return;
        }
        if let Some(antes) = self
            .navegacion
            .visto
            .take()
        {
            self.navegacion
                .atras
                .push(antes);
            if self
                .navegacion
                .atras
                .len()
                > TOPE_ATRAS
            {
                self.navegacion
                    .atras
                    .remove(0);
            }
            self.navegacion
                .adelante
                .clear();
        }
        self.navegacion
            .visto = actual;
    }

    pub fn se_puede_atras(&self) -> bool {
        !self
            .navegacion
            .atras
            .is_empty()
    }

    pub fn se_puede_adelante(&self) -> bool {
        !self
            .navegacion
            .adelante
            .is_empty()
    }

    /// "←": al lugar de antes
    pub fn atras(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(destino) = self
            .navegacion
            .atras
            .pop()
        else {
            return;
        };
        if let Some(actual) = self
            .navegacion
            .visto
            .take()
        {
            self.navegacion
                .adelante
                .push(actual);
        }
        self.ir_al_lugar(destino, window, cx);
    }

    /// "→": al lugar del que se volvió
    pub fn adelante(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(destino) = self
            .navegacion
            .adelante
            .pop()
        else {
            return;
        };
        if let Some(actual) = self
            .navegacion
            .visto
            .take()
        {
            self.navegacion
                .atras
                .push(actual);
        }
        self.ir_al_lugar(destino, window, cx);
    }

    /// Abre un lugar. Queda anotado como el que se ve, para que `anotar_lugar` no lo
    /// cuente como uno nuevo.
    fn ir_al_lugar(&mut self, lugar: Lugar, window: &mut Window, cx: &mut Context<Self>) {
        match &lugar {
            Lugar::Pagina(Pagina::Historial) => self.abrir_historial(cx),
            Lugar::Pagina(pagina) => self.ir_a(*pagina, window, cx),
            Lugar::Artista(id) => self.abrir_artista(id, cx),
            Lugar::Playlist(id) => self.abrir_pagina_playlist(id, cx),
            Lugar::Podcast(id) => self.abrir_podcast(id, cx),
            Lugar::Animo(params) => self.abrir_animo(params, cx),
        }
        self.navegacion
            .visto = Some(lugar);
        cx.notify();
    }

    // ---- Recargar ----

    /// Si la página de ahora se puede pedir de nuevo
    pub fn se_puede_recargar(&self) -> bool {
        match self.pagina {
            Pagina::AhoraSuena => false,
            Pagina::Buscar => !matches!(self.busqueda, Busqueda::Nada),
            Pagina::Inicio | Pagina::Biblioteca => sesion::actual().is_some(),
            _ => true,
        }
    }

    /// "⟳": pide de nuevo lo que muestra la página
    pub fn recargar(&mut self, cx: &mut Context<Self>) {
        if !self.se_puede_recargar() {
            return;
        }
        match self.pagina {
            Pagina::Inicio | Pagina::Biblioteca => {
                self.pedir_biblioteca(cx);
                self.pedir_animos_del_inicio(cx);
            }
            Pagina::Buscar => {
                let texto = self
                    .caja
                    .read(cx)
                    .texto();
                self.buscar(&texto, cx);
            }
            Pagina::Explorar => {
                self.explorar = EstadoExplorar::Nada;
                self.pedir_explorar_si_falta(cx);
            }
            Pagina::Historial => self.abrir_historial(cx),
            Pagina::Artista => {
                if let EstadoArtista::Listo(artista) = &self.artista {
                    let id = artista
                        .id
                        .clone();
                    self.artistas
                        .remove(&id);
                    self.mostrar_artista(&id, cx);
                }
            }
            Pagina::Playlist => {
                if let EstadoPlaylist::Lista(abierta) = &self.playlist {
                    let id = abierta
                        .id
                        .clone();
                    self.cargar_pagina_playlist(&id, cx);
                }
            }
            Pagina::Podcast => {
                if let EstadoPodcast::Listo(podcast) = &self.podcast {
                    let id = podcast
                        .id
                        .clone();
                    self.abrir_podcast(&id, cx);
                }
            }
            Pagina::Animo => {
                if let Some(params) = self
                    .params_del_animo
                    .clone()
                {
                    self.abrir_animo(&params, cx);
                }
            }
            Pagina::AhoraSuena => {}
        }
        cx.notify();
    }

    // ---- Los chips de ánimos del inicio ----

    /// Pide los ánimos de Explorar (con la cuenta, si hay) para los chips del inicio
    pub(super) fn pedir_animos_del_inicio(&mut self, cx: &mut Context<Self>) {
        let actual = sesion::actual();
        en_segundo_plano(
            cx,
            async move { explorar::pedir_animos(actual.as_ref()).map_err(texto_del_error) },
            move |app, resultado, cx| {
                match resultado {
                    Ok(grupos) => {
                        // El primer grupo es el de los ánimos ("Estados de ánimo y
                        // momentos"); el otro, el de los géneros
                        app.animos_del_inicio = grupos
                            .into_iter()
                            .next()
                            .map(|grupo| grupo.animos)
                            .unwrap_or_default()
                            .into_iter()
                            .take(CHIPS_DEL_INICIO)
                            .collect();
                    }
                    Err(error) => log::warn!("no se pudieron traer los ánimos: {error}"),
                }
                cx.notify();
            },
        )
        .detach();
    }

    // ---- La barra lateral y la cuenta ----

    /// El ☰: recoge la barra lateral (solo íconos) o la abre
    pub fn alternar_barra_lateral(&mut self, cx: &mut Context<Self>) {
        self.barra_lateral_chica = !self.barra_lateral_chica;
        self.guardar_ajustes();
        cx.notify();
    }

    /// Abre o cierra el menú de la cuenta (arriba a la derecha)
    pub fn alternar_menu_cuenta(&mut self, cx: &mut Context<Self>) {
        self.menu_cuenta = !self.menu_cuenta;
        cx.notify();
    }
}
