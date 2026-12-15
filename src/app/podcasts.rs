// Los podcasts en la app: la página de un programa y seguir donde quedaste.
//
// - La página se abre desde la búsqueda, la Biblioteca o cualquier tarjeta de un
//   podcast (ver podcast.rs). Trae los primeros episodios; "Ver más episodios" pide
//   los que siguen.
// - Un clic en un episodio hace sonar los episodios del programa desde ese (del más
//   nuevo al más viejo, como vienen). Uno de la búsqueda suena solo.
// - Seguir donde quedaste (ver reanudar.rs): mientras suena algo largo, cada vez que la
//   app mira el audio se anota dónde va (y se guarda cada 15 s, o al pausar). Al volver
//   a sonar, parte desde ahí.

use std::time::{Duration, Instant};

use gpui::{AppContext, Context};

use crate::audio::Fase;
use crate::cancion::Cancion;
use crate::cola::Cola;
use crate::podcast::{self, Podcast};
use crate::reanudar;

use super::{Busqueda, Pagina, Yourust};

/// Cada cuánto se guarda dónde va un episodio mientras suena
const GUARDAR_CADA: Duration = Duration::from_secs(15);

/// Cuánto puede no calzar la duración que dice la cola con la del motor (la de los
/// episodios viene redondeada a minutos). Si no calzan, lo que suena todavía no es la
/// canción de la cola (recién se cambió) y no se anota.
const TOLERANCIA: Duration = Duration::from_secs(90);

/// En qué anda la página de podcast
pub enum EstadoPodcast {
    Nada,
    Cargando(String),
    Listo(Podcast),
    Error(String),
}

impl Yourust {
    // ---- La página ----

    /// Abre la página de un podcast ("MPSP…") y la pide
    pub fn abrir_podcast(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.pagina != Pagina::Podcast {
            self.pagina_antes_del_podcast = self.pagina;
        }
        self.pagina = Pagina::Podcast;
        self.podcast = EstadoPodcast::Cargando(id.to_owned());
        self.trayendo_episodios = false;
        cx.notify();

        let id = id.to_owned();
        let tarea = cx.background_spawn({
            let id = id.clone();
            async move { podcast::pedir(&id).map_err(|error| format!("{error:#}")) }
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                // Si mientras tanto se abrió otro, este llegó tarde
                if !matches!(&app.podcast, EstadoPodcast::Cargando(esperado) if *esperado == id) {
                    return;
                }
                app.podcast = match resultado {
                    Ok(listo) => EstadoPodcast::Listo(listo),
                    Err(error) => {
                        log::warn!("no se pudo traer el podcast: {error}");
                        EstadoPodcast::Error(error)
                    }
                };
                app.pedir_portadas(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// "← Volver": a donde se estaba antes de abrir el podcast
    pub fn volver_del_podcast(&mut self, cx: &mut Context<Self>) {
        self.pagina = self.pagina_antes_del_podcast;
        cx.notify();
    }

    /// "Ver más episodios": pide los que siguen y los suma al final
    pub fn mas_episodios(&mut self, cx: &mut Context<Self>) {
        let EstadoPodcast::Listo(abierto) = &self.podcast else {
            return;
        };
        let Some(ficha) = abierto
            .siguiente
            .clone()
        else {
            return;
        };
        if self.trayendo_episodios {
            return;
        }
        self.trayendo_episodios = true;
        cx.notify();

        let id = abierto
            .id
            .clone();
        let titulo = abierto
            .titulo
            .clone();
        let tarea = cx.background_spawn(async move {
            podcast::mas_episodios(&ficha, &titulo).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                app.trayendo_episodios = false;
                let EstadoPodcast::Listo(abierto) = &mut app.podcast else {
                    return;
                };
                if abierto.id != id {
                    return;
                }
                match resultado {
                    Ok((episodios, siguiente)) => {
                        abierto
                            .episodios
                            .extend(episodios);
                        abierto.siguiente = siguiente;
                    }
                    Err(error) => log::warn!("no se pudieron traer más episodios: {error}"),
                }
                app.pedir_portadas(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Clic en un episodio de la página: suenan los del programa desde ese
    pub fn tocar_episodio(&mut self, indice: usize, cx: &mut Context<Self>) {
        let EstadoPodcast::Listo(abierto) = &self.podcast else {
            return;
        };
        if indice
            >= abierto
                .episodios
                .len()
        {
            return;
        }
        let cola = Cola {
            tipo: Some("Podcast".into()),
            titulo: Some(
                abierto
                    .titulo
                    .clone(),
            ),
            canciones: abierto
                .episodios
                .clone(),
            actual: indice,
            ..Cola::default()
        };
        self.tocar_cola_de_episodios(cola, cx);
    }

    /// Clic en un episodio de la búsqueda: suena ese solo (sin radio: no es música)
    pub fn tocar_episodio_buscado(&mut self, indice: usize, cx: &mut Context<Self>) {
        let Busqueda::Lista { resultados, .. } = &self.busqueda else {
            return;
        };
        let Some(episodio) = resultados
            .episodios
            .get(indice)
            .cloned()
        else {
            return;
        };
        let cola = Cola {
            tipo: Some("Podcast".into()),
            titulo: Some(
                episodio
                    .artista
                    .clone(),
            ),
            canciones: vec![episodio],
            ..Cola::default()
        };
        self.tocar_cola_de_episodios(cola, cx);
    }

    fn tocar_cola_de_episodios(&mut self, cola: Cola, cx: &mut Context<Self>) {
        self.cambiar_cola(cola, cx);
        self.aviso = None;
        self.tocar_actual();
        self.pedir_portadas(cx);
        cx.notify();
    }

    // ---- Seguir donde quedaste ----

    /// Dónde quedó un episodio, si quedó a medias (para mostrarlo en su fila)
    pub fn donde_quedo(&self, cancion: &Cancion) -> Option<Duration> {
        self.reanudar
            .en(cancion.video_id()?)
    }

    /// Si la canción actual quedó a medias, la manda a seguir desde ahí. Se llama justo
    /// después de mandarla a sonar: el motor guarda el salto hasta que la canción abra.
    pub(super) fn retomar_donde_quedo(&self) {
        let Some(cancion) = self
            .cola
            .actual()
        else {
            return;
        };
        if let Some(en) = self.donde_quedo(cancion) {
            log::info!("«{}» sigue donde quedó: {en:?}", cancion.titulo);
            self.audio
                .adelantar(en);
        }
    }

    /// Anota dónde va lo que suena, si es largo, y lo guarda de vez en cuando (cada
    /// `GUARDAR_CADA` sonando, o altiro si se pausó)
    pub(super) fn anotar_donde_va(&mut self) {
        let estado = &self
            .audio
            .estado;
        let fase = estado.fase();
        let duracion = estado.duracion();
        if fase == Fase::Sonando
            && duracion >= reanudar::LARGO
            && let Some(cancion) = self
                .cola
                .actual()
            && let Some(video_id) = cancion.video_id()
            && cancion
                .duracion
                .is_none_or(|segun_la_cola| segun_la_cola.abs_diff(duracion) <= TOLERANCIA)
        {
            let antes = self
                .reanudar
                .en(video_id);
            self.reanudar
                .anotar(video_id, estado.posicion(), duracion);
            if self
                .reanudar
                .en(video_id)
                != antes
            {
                self.reanudar_sin_guardar = true;
            }
        }

        let toca_guardar = fase != Fase::Sonando
            || self
                .reanudar_guardado
                .elapsed()
                >= GUARDAR_CADA;
        if self.reanudar_sin_guardar && toca_guardar {
            self.reanudar
                .guardar();
            self.reanudar_sin_guardar = false;
            self.reanudar_guardado = Instant::now();
        }
    }
}
