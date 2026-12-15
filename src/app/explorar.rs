// Explorar en la app: se pide la primera vez que se abre la página (ver explorar.rs) y
// queda guardado. Un ánimo o género abre su propia página de playlists.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{Context, prelude::*};

use crate::cola::Cola;
use crate::explorar::{self, Explorar, PaginaDeAnimo};
use crate::sesion;

use super::{EstadoBiblioteca, Pagina, Yourust};

/// En qué anda la página Explorar
pub enum EstadoExplorar {
    Nada,
    Cargando,
    Listo(Arc<Explorar>),
    Error(String),
}

/// En qué anda la página de un ánimo o género
pub enum EstadoAnimo {
    Nada,
    Cargando(String),
    Listo(Arc<PaginaDeAnimo>),
    Error(String),
}

impl Yourust {
    /// Pide Explorar si todavía no se pidió (o si la vez anterior falló)
    pub(super) fn pedir_explorar_si_falta(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.explorar,
            EstadoExplorar::Cargando | EstadoExplorar::Listo(_)
        ) {
            return;
        }
        self.explorar = EstadoExplorar::Cargando;
        cx.notify();

        let actual = sesion::actual();
        let preferidos = self.artistas_que_te_gustan();
        let tarea = cx.background_spawn(async move {
            explorar::pedir(actual.as_ref(), &preferidos).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                match resultado {
                    Ok(listo) => {
                        log::info!(
                            "explorar: {} estrenos ({} destacados), {} listas, {} artistas, {} grupos de ánimos",
                            listo
                                .todos_los_estrenos
                                .len(),
                            listo
                                .estrenos
                                .len(),
                            listo
                                .listas
                                .len(),
                            listo
                                .artistas
                                .len(),
                            listo
                                .animos
                                .len()
                        );
                        app.explorar = EstadoExplorar::Listo(Arc::new(listo));
                        app.pedir_portadas(cx);
                    }
                    Err(error) => {
                        log::warn!("no se pudo traer Explorar: {error}");
                        app.explorar = EstadoExplorar::Error(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Los canales de los artistas de "Canciones que te gustan", para destacar sus
    /// estrenos (sin repetir)
    fn artistas_que_te_gustan(&self) -> Vec<String> {
        let EstadoBiblioteca::Lista(cargada) = &self.biblioteca else {
            return Vec::new();
        };
        let mut vistos = HashSet::new();
        cargada
            .gustadas
            .iter()
            .filter_map(|cancion| {
                cancion
                    .artista_id
                    .clone()
            })
            .filter(|id| vistos.insert(id.clone()))
            .collect()
    }

    /// "Ver todos" / "Ver menos" de los estrenos
    pub fn alternar_estrenos(&mut self, cx: &mut Context<Self>) {
        self.todos_los_estrenos = !self.todos_los_estrenos;
        cx.notify();
    }

    /// Clic en una de las canciones más escuchadas: suenan todas desde esa
    pub fn tocar_cancion_de_explorar(&mut self, indice: usize, cx: &mut Context<Self>) {
        let EstadoExplorar::Listo(listo) = &self.explorar else {
            return;
        };
        if indice
            >= listo
                .canciones
                .len()
        {
            return;
        }
        self.cambiar_cola(
            Cola {
                tipo: Some("Lista".into()),
                titulo: Some("Canciones más escuchadas".into()),
                canciones: listo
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

    // ---- Ánimos y géneros ----

    /// Abre la página de un ánimo o género
    pub fn abrir_animo(&mut self, params: &str, cx: &mut Context<Self>) {
        if self.pagina != Pagina::Animo {
            self.pagina_antes_del_animo = self.pagina;
        }
        self.pagina = Pagina::Animo;
        self.animo = EstadoAnimo::Cargando(params.to_owned());
        cx.notify();

        let params = params.to_owned();
        let actual = sesion::actual();
        let tarea = cx.background_spawn({
            let params = params.clone();
            async move {
                explorar::pedir_animo(actual.as_ref(), &params)
                    .map_err(|error| format!("{error:#}"))
            }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                // Si mientras tanto se abrió otro, este llegó tarde
                if !matches!(&app.animo, EstadoAnimo::Cargando(esperado) if *esperado == params) {
                    return;
                }
                match resultado {
                    Ok(pagina) => {
                        app.animo = EstadoAnimo::Listo(Arc::new(pagina));
                        app.pedir_portadas(cx);
                    }
                    Err(error) => {
                        log::warn!("no se pudo abrir el ánimo: {error}");
                        app.animo = EstadoAnimo::Error(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "← Volver": a donde se estaba (casi siempre Explorar)
    pub fn volver_del_animo(&mut self, cx: &mut Context<Self>) {
        self.pagina = self.pagina_antes_del_animo;
        cx.notify();
    }
}
