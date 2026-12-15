// La página de un artista: abrirla, volver y hacer sonar sus canciones más
// escuchadas.

use std::sync::Arc;

use gpui::Context;

use crate::artista::{self};
use crate::cola::Cola;

use super::{EstadoArtista, Pagina, Yourust, en_segundo_plano, texto_del_error};

impl Yourust {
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
    pub(super) fn mostrar_artista(&mut self, id: &str, cx: &mut Context<Self>) {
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
        en_segundo_plano(
            cx,
            {
                let id = id.clone();
                async move { artista::pedir(&id).map_err(texto_del_error) }
            },
            move |app, resultado, cx| {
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
            },
        )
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
        self.tocar_cola(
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
    }
}
