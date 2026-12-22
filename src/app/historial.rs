// La página Historial: lo último que escuchó la cuenta, por grupos ("Hoy", "Ayer"…).
// Se abre desde la Biblioteca y se pide de nuevo cada vez que se abre (así está al
// día con lo que acaba de sonar). Un clic en una canción hace sonar el historial
// entero desde esa.

use gpui::Context;

use crate::biblioteca::{self, GrupoHistorial};
use crate::cola::Cola;
use crate::sesion;

use super::{Pagina, Yourust, en_segundo_plano, texto_del_error};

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

        en_segundo_plano(
            cx,
            async move { biblioteca::historial(&actual).map_err(texto_del_error) },
            move |app, resultado, cx| {
                app.historial = match resultado {
                    Ok(grupos) => EstadoHistorial::Listo(grupos),
                    Err(error) => {
                        log::warn!("no se pudo traer el historial: {error}");
                        EstadoHistorial::Error(error)
                    }
                };
                app.pedir_portadas(cx);
                cx.notify();
            },
        )
        .detach();
    }

    /// Hace sonar el historial desde la canción número `indice` (contando todos los
    /// grupos seguidos)
    pub fn tocar_del_historial(&mut self, indice: usize, cx: &mut Context<Self>) {
        if let Some(cola) = self.cola_del_historial(indice) {
            self.tocar_cola(cola, cx);
        }
    }

    /// "Aleatorio": suena el historial entero revuelto, desde una al azar
    pub fn tocar_historial_en_aleatorio(&mut self, cx: &mut Context<Self>) {
        if let Some(cola) = self.cola_del_historial(0) {
            self.tocar_en_aleatorio(cola, cx);
        }
    }

    /// El historial como cola (todos los grupos seguidos), desde la canción número
    /// `indice`
    fn cola_del_historial(&self, indice: usize) -> Option<Cola> {
        let EstadoHistorial::Listo(grupos) = &self.historial else {
            return None;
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
            return None;
        }
        Some(Cola {
            tipo: Some("Playlist".into()),
            titulo: Some("Historial".into()),
            canciones,
            actual: indice,
            ..Cola::default()
        })
    }
}
