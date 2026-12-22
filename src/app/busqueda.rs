// Buscar: la caja de búsqueda, los resultados y lo que pasa al tocarlos (una canción
// suena con su radio; un álbum suena entero).

use gpui::{Context, Focusable, Window};

use crate::cola::Cola;
use crate::enlace::{self, Enlace};
use crate::innertube::{self};

use super::{Busqueda, Pagina, Yourust, en_segundo_plano, texto_del_error};

impl Yourust {
    /// Deja el cursor en la caja de búsqueda
    pub fn enfocar_busqueda(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let foco = self
            .caja
            .focus_handle(cx);
        window.focus(&foco, cx);
    }

    /// Busca en YouTube Music, en segundo plano. Si lo que se escribió es un link
    /// de YouTube, en vez de buscar se abre ese álbum o canción.
    pub fn buscar(&mut self, texto: &str, cx: &mut Context<Self>) {
        let texto = texto
            .trim()
            .to_owned();
        if texto.is_empty() {
            return;
        }

        // ¿Pegaron un link? (y no es una palabra suelta que parece un ID)
        if texto.contains("youtu")
            && let Some(enlace) = enlace::leer(&texto)
        {
            self.cargar_enlace(enlace, true, cx);
            self.pagina = Pagina::Inicio;
            cx.notify();
            return;
        }

        // La caja está en la barra de arriba: se puede buscar desde cualquier página
        self.pagina = Pagina::Buscar;
        self.busqueda = Busqueda::Buscando(texto.clone());
        cx.notify();

        en_segundo_plano(
            cx,
            {
                let texto = texto.clone();
                async move { innertube::buscar(&texto).map_err(texto_del_error) }
            },
            move |app, resultado, cx| {
                // Si mientras tanto se buscó otra cosa, esta llegó tarde
                let sigue_siendo_esta =
                    matches!(&app.busqueda, Busqueda::Buscando(buscando) if *buscando == texto);
                if !sigue_siendo_esta {
                    return;
                }
                app.busqueda = match resultado {
                    Ok(resultados) => {
                        log::info!(
                            "búsqueda «{texto}»: {} canciones, {} álbumes",
                            resultados
                                .canciones
                                .len(),
                            resultados
                                .albumes
                                .len()
                        );
                        Busqueda::Lista { texto, resultados }
                    }
                    Err(error) => {
                        log::error!("no se pudo buscar: {error}");
                        Busqueda::Error(error)
                    }
                };
                app.pedir_portadas(cx);
                cx.notify();
            },
        )
        .detach();
    }

    /// Clic en una canción de los resultados: suena sola
    pub fn tocar_resultado(&mut self, indice: usize, cx: &mut Context<Self>) {
        let Busqueda::Lista { resultados, .. } = &self.busqueda else {
            return;
        };
        let Some(cancion) = resultados
            .canciones
            .get(indice)
            .cloned()
        else {
            return;
        };
        self.tocar_cola(Cola::de_una(cancion), cx);
        // Después de ella, canciones parecidas (llegan en segundo plano)
        self.pedir_radio(cx);
    }

    /// Clic en un álbum de los resultados: se carga en la cola, suena y se va a Inicio
    pub fn abrir_album(&mut self, indice: usize, cx: &mut Context<Self>) {
        let Busqueda::Lista { resultados, .. } = &self.busqueda else {
            return;
        };
        let Some(album) = resultados
            .albumes
            .get(indice)
        else {
            return;
        };
        let enlace = Enlace::Lista {
            lista: album
                .lista
                .clone(),
            desde: None,
        };
        self.cargar_enlace(enlace, true, cx);
        self.pagina = Pagina::Inicio;
        cx.notify();
    }
}
