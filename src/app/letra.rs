// "Ahora suena": abrirla y cerrarla, y la letra de la canción que suena.
//
// - La letra se pide al cambiar de canción (ver letras.rs, de LRCLib) y, si hay, la
//   versión palabra por palabra (ver karaoke.rs).
// - Mientras la letra está a la vista, la app se redibuja más seguido para que la
//   línea (o la palabra) marcada vaya al ritmo de la canción.
// - Un clic en una línea salta a ese momento.

use std::sync::Arc;

use gpui::Context;

use crate::cancion::Cancion;
use crate::letras::{self};
use crate::vistas::ahora_suena;

use super::{EstadoLetra, Pagina, Yourust, en_segundo_plano, texto_del_error};

impl Yourust {
    /// Abre "Ahora suena", o vuelve a la página de antes si ya estaba abierta
    pub fn alternar_ahora_suena(&mut self, cx: &mut Context<Self>) {
        if self.pagina == Pagina::AhoraSuena {
            self.pagina = self.pagina_anterior;
        } else {
            self.pagina_anterior = self.pagina;
            self.pagina = Pagina::AhoraSuena;
            // Que la línea actual quede al centro apenas se dibuje
            self.linea_centrada = None;
            self.pedir_letra_actual(cx);
        }
        cx.notify();
    }

    /// Cómo va la letra de la canción actual (`None` si no es de YouTube)
    /// Si "Ahora suena" está mostrando una letra palabra por palabra
    pub(super) fn karaoke_a_la_vista(&self) -> bool {
        self.pagina == Pagina::AhoraSuena
            && matches!(
                self.estado_letra(),
                Some(EstadoLetra::Lista(Some(letra))) if letra
                    .lineas
                    .iter()
                    .any(|linea| !linea.palabras.is_empty())
            )
    }

    pub fn estado_letra(&self) -> Option<&EstadoLetra> {
        let video_id = self
            .cola
            .actual()?
            .video_id()?;
        self.letras
            .get(video_id)
    }

    /// Pide a LRCLib (o a la caché) la letra de la canción actual, si no se pidió ya
    pub(super) fn pedir_letra_actual(&mut self, cx: &mut Context<Self>) {
        let Some(cancion) = self
            .cola
            .actual()
            .cloned()
        else {
            return;
        };
        let Some(video_id) = cancion
            .video_id()
            .map(str::to_owned)
        else {
            return;
        };
        if self
            .letras
            .contains_key(&video_id)
        {
            return;
        }
        self.letras
            .insert(video_id.clone(), EstadoLetra::Buscando);

        en_segundo_plano(
            cx,
            async move { letras::buscar(&cancion).map_err(texto_del_error) },
            move |app, resultado, cx| {
                let estado = match resultado {
                    Ok(letra) => EstadoLetra::Lista(letra.map(Arc::new)),
                    Err(error) => {
                        log::warn!("no se pudo buscar la letra: {error}");
                        EstadoLetra::Fallo(error)
                    }
                };
                app.letras
                    .insert(video_id, estado);
                app.linea_centrada = None;
                cx.notify();
            },
        )
        .detach();
    }

    /// Mientras "Ahora suena" está abierta: pide la letra si cambió la canción y
    /// deja al centro la línea que se está cantando cuando cambia
    pub(super) fn seguir_letra(&mut self, cx: &mut Context<Self>) {
        if self.pagina != Pagina::AhoraSuena {
            return;
        }
        self.pedir_letra_actual(cx);

        let Some(video_id) = self
            .cola
            .actual()
            .and_then(Cancion::video_id)
            .map(str::to_owned)
        else {
            return;
        };
        let Some(EstadoLetra::Lista(Some(letra))) = self
            .letras
            .get(&video_id)
        else {
            return;
        };
        let Some(linea) = letra.linea_actual(
            self.audio
                .estado
                .posicion(),
        ) else {
            return;
        };
        let nueva = Some((video_id, linea));
        if self.linea_centrada != nueva {
            ahora_suena::centrar_linea(&self.scroll_letra, linea);
            self.linea_centrada = nueva;
        }
    }

    /// Clic en una línea de la letra: salta a cuando empieza
    pub fn saltar_a_linea(&mut self, indice: usize, cx: &mut Context<Self>) {
        let inicio = match self.estado_letra() {
            Some(EstadoLetra::Lista(Some(letra))) => letra
                .lineas
                .get(indice)
                .and_then(|linea| linea.inicio),
            _ => None,
        };
        if let Some(inicio) = inicio
            && self
                .audio
                .estado
                .hay_cancion()
        {
            self.audio
                .adelantar(inicio);
            cx.notify();
        }
    }
}
