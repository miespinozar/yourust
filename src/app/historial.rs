// La página Historial: lo último que escuchó la cuenta, por grupos ("Hoy", "Ayer"…).
// Se abre desde la Biblioteca y se pide de nuevo cada vez que se abre (así está al
// día con lo que acaba de sonar). Un clic en una canción hace sonar el historial
// entero desde esa.

use gpui::{AppContext, Context};

use crate::biblioteca::{self, GrupoHistorial};
use crate::cola::Cola;
use crate::sesion;

use super::{Pagina, Yourust};

/// En qué anda el historial
pub enum EstadoHistorial {
    Nada,
    Cargando,
    Listo(Vec<GrupoHistorial>),
    Error(String),
}

impl Yourust {
    /// Abre la página y pide el historial
    pub fn abrir_historial(&mut self, cx: &mut Context<Self>) {
        self.pagina = Pagina::Historial;
        let Some(actual) = sesion::actual() else {
            self.historial = EstadoHistorial::Nada;
            cx.notify();
            return;
        };
        // Si ya había uno, se queda a la vista mientras llega el nuevo
        if !matches!(self.historial, EstadoHistorial::Listo(_)) {
            self.historial = EstadoHistorial::Cargando;
        }
        cx.notify();

        let tarea = cx.background_spawn(async move {
            biblioteca::historial(&actual).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |vista, cx| {
            let resultado = tarea.await;
            let _ = vista.update(cx, |app, cx| {
                app.historial = match resultado {
                    Ok(grupos) => EstadoHistorial::Listo(grupos),
                    Err(error) => {
                        log::warn!("no se pudo traer el historial: {error}");
                        EstadoHistorial::Error(error)
                    }
                };
                app.pedir_portadas(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Hace sonar el historial desde la canción número `indice` (contando todos los
    /// grupos seguidos)
    pub fn tocar_del_historial(&mut self, indice: usize, cx: &mut Context<Self>) {
        let EstadoHistorial::Listo(grupos) = &self.historial else {
            return;
        };
        let canciones: Vec<_> = grupos
            .iter()
            .flat_map(|grupo| {
                grupo
                    .canciones
                    .iter()
                    .cloned()
            })
            .collect();
        if indice >= canciones.len() {
            return;
        }
        self.cambiar_cola(
            Cola {
                tipo: Some("Playlist".into()),
                titulo: Some("Historial".into()),
                canciones,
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
}
