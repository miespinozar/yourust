// Las portadas y los colores del fondo.
//
// - Las portadas se piden de a varias para lo que está en pantalla (la cola, la
//   página abierta), y se guardan en la caché (ver portadas.rs).
// - De la portada que suena se sacan los colores del fondo animado (ver fondo.rs).

use std::sync::Arc;

use gpui::{Context, Image};

use crate::biblioteca::Tarjeta;
use crate::cancion::Cancion;
use crate::fondo::Paleta;
use crate::innertube::Album;
use crate::portadas::{self};

use super::{
    Busqueda, EstadoAnimo, EstadoArtista, EstadoBiblioteca, EstadoExplorar, EstadoHistorial,
    EstadoPlaylist, EstadoPodcast, Yourust, en_segundo_plano,
};

impl Yourust {
    /// La portada de una tarjeta, si ya llegó
    pub fn portada_de_tarjeta(&self, tarjeta: &Tarjeta) -> Option<Arc<Image>> {
        self.portadas
            .de(&tarjeta.clave())
    }

    /// Manda a bajar, en segundo plano, las portadas que falten (o que fallaron
    /// hace más de 30 s): las de la cola y las de los resultados de la búsqueda
    pub(super) fn pedir_portadas(&mut self, cx: &mut Context<Self>) {
        let mut pedidos: Vec<(String, String)> = self
            .cola
            .canciones
            .iter()
            .filter_map(portadas::de_cancion)
            .collect();
        if let Busqueda::Lista { resultados, .. } = &self.busqueda {
            pedidos.extend(
                resultados
                    .canciones
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
            pedidos.extend(
                resultados
                    .albumes
                    .iter()
                    .filter_map(portadas::de_album),
            );
            pedidos.extend(
                resultados
                    .episodios
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
        }

        // Los artistas, las playlists y los podcasts de la búsqueda
        if let Busqueda::Lista { resultados, .. } = &self.busqueda {
            pedidos.extend(
                resultados
                    .artistas
                    .iter()
                    .chain(&resultados.playlists)
                    .chain(&resultados.podcasts)
                    .filter_map(|tarjeta| {
                        let url = tarjeta
                            .portada
                            .as_ref()?;
                        Some(portadas::de_url(&tarjeta.clave(), url))
                    }),
            );
        }

        // La página de un podcast: su portada y la de cada episodio
        if let EstadoPodcast::Listo(abierto) = &self.podcast {
            if let Some(url) = &abierto.portada {
                pedidos.push(portadas::de_url(&abierto.id, url));
            }
            pedidos.extend(
                abierto
                    .episodios
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
        }

        // La página de artista: su banner (ancho, se pide tal cual), sus canciones y
        // sus carruseles
        if let EstadoArtista::Listo(artista) = &self.artista {
            if let Some(banner) = &artista.banner {
                pedidos.push((format!("banner-{}", artista.id), banner.clone()));
            }
            pedidos.extend(
                artista
                    .canciones
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
            pedidos.extend(
                artista
                    .estantes
                    .iter()
                    .flat_map(|estante| &estante.tarjetas)
                    .filter_map(|tarjeta| {
                        let url = tarjeta
                            .portada
                            .as_ref()?;
                        Some(portadas::de_url(&tarjeta.clave(), url))
                    }),
            );
        }

        if let EstadoHistorial::Listo(grupos) = &self.historial {
            pedidos.extend(
                grupos
                    .iter()
                    .flat_map(|grupo| &grupo.canciones)
                    .filter_map(portadas::de_cancion),
            );
        }

        if let EstadoBiblioteca::Lista(cargada) = &self.biblioteca {
            pedidos.extend(
                cargada
                    .gustadas
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
            let tarjetas = cargada
                .playlists
                .iter()
                .chain(&cargada.albumes)
                .chain(&cargada.podcasts)
                .chain(
                    cargada
                        .inicio
                        .iter()
                        .flat_map(|estante| &estante.tarjetas),
                );
            pedidos.extend(tarjetas.filter_map(|tarjeta| {
                let url = tarjeta
                    .portada
                    .as_ref()?;
                Some(portadas::de_url(&tarjeta.clave(), url))
            }));
        }

        // Explorar: los estrenos, las listas, los artistas y las canciones
        if let EstadoExplorar::Listo(listo) = &self.explorar {
            let tarjetas = listo
                .todos_los_estrenos
                .iter()
                .chain(&listo.listas)
                .chain(&listo.artistas);
            pedidos.extend(tarjetas.filter_map(|tarjeta| {
                let url = tarjeta
                    .portada
                    .as_ref()?;
                Some(portadas::de_url(&tarjeta.clave(), url))
            }));
            pedidos.extend(
                listo
                    .canciones
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
        }

        // La página de un ánimo: sus playlists
        if let EstadoAnimo::Listo(pagina) = &self.animo {
            pedidos.extend(
                pagina
                    .estantes
                    .iter()
                    .flat_map(|estante| &estante.tarjetas)
                    .filter_map(|tarjeta| {
                        let url = tarjeta
                            .portada
                            .as_ref()?;
                        Some(portadas::de_url(&tarjeta.clave(), url))
                    }),
            );
        }

        // La playlist abierta: su portada (por su ID) y sus canciones
        if let EstadoPlaylist::Lista(abierta) = &self.playlist {
            if let Some(url) = &abierta.portada {
                pedidos.push(portadas::de_url(&abierta.id, url));
            }
            pedidos.extend(
                abierta
                    .canciones
                    .iter()
                    .filter_map(portadas::de_cancion),
            );
        }

        for (clave, url) in pedidos {
            if !self
                .portadas
                .empezar(&clave)
            {
                continue;
            }
            en_segundo_plano(
                cx,
                {
                    let clave = clave.clone();
                    async move { portadas::bajar(&clave, &url) }
                },
                move |app, resultado, cx| {
                    // Con la portada, sus colores para el fondo animado
                    if let Ok(imagen) = &resultado {
                        app.calcular_paleta(clave.clone(), imagen.clone(), cx);
                    }
                    app.portadas
                        .terminar(&clave, resultado);
                    cx.notify();
                },
            )
            .detach();
        }
    }

    /// Saca los colores de una portada en segundo plano (decodificarla cuesta un poco)
    pub(super) fn calcular_paleta(
        &mut self,
        clave: String,
        imagen: Arc<Image>,
        cx: &mut Context<Self>,
    ) {
        if self
            .paletas
            .contains_key(&clave)
        {
            return;
        }
        en_segundo_plano(
            cx,
            async move { Paleta::de_imagen(&imagen.bytes) },
            move |app, paleta, cx| {
                let Some(paleta) = paleta else {
                    return;
                };
                app.paletas
                    .insert(clave, paleta);
                cx.notify();
            },
        )
        .detach();
    }

    /// Los colores de la canción que suena (los de la app si todavía no llegan)
    /// El color principal de la portada que suena (para los temas con acento de
    /// portada), si ya se sacaron sus colores
    pub(super) fn color_de_portada(&self) -> Option<gpui::Rgba> {
        let video_id = self
            .cola
            .actual()?
            .video_id()?;
        self.paletas
            .get(video_id)
            .map(|paleta| paleta.colores[0])
    }

    pub fn paleta_actual(&self) -> Paleta {
        self.cola
            .actual()
            .and_then(Cancion::video_id)
            .and_then(|video_id| {
                self.paletas
                    .get(video_id)
            })
            .copied()
            .unwrap_or_else(Paleta::por_defecto)
    }

    /// Los segundos desde que abrió la app: el reloj del fondo animado
    pub fn segundos(&self) -> f32 {
        self.inicio
            .elapsed()
            .as_secs_f32()
    }

    /// La portada de una canción, si ya llegó
    pub fn portada_de(&self, cancion: &Cancion) -> Option<Arc<Image>> {
        cancion
            .video_id()
            .and_then(|video_id| {
                self.portadas
                    .de(video_id)
            })
    }

    /// La portada de un álbum de la búsqueda, si ya llegó
    pub fn portada_de_album(&self, album: &Album) -> Option<Arc<Image>> {
        self.portadas
            .de(&album.lista)
    }
}
