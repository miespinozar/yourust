// La cola: las canciones en orden y cuál está sonando.
// Aquí no se toca el audio; la app le pide la canción y se la pasa al motor.

use crate::cancion::Cancion;
use crate::enlace::Enlace;
use crate::innertube;

#[derive(Default)]
pub struct Cola {
    /// Qué es, si vino de un álbum o playlist: "Álbum", "EP"…
    pub tipo: Option<String>,
    /// El nombre del álbum o playlist, si vino de uno
    pub titulo: Option<String>,
    pub canciones: Vec<Cancion>,
    /// La que suena (o la que va a sonar al darle play)
    pub actual: usize,
}

impl Cola {
    /// Una cola con una sola canción
    pub fn de_una(cancion: Cancion) -> Self {
        Self {
            tipo: None,
            titulo: None,
            canciones: vec![cancion],
            actual: 0,
        }
    }

    /// Pregunta a YouTube qué canciones trae el link. Usa internet:
    /// se llama desde un hilo aparte, nunca desde el dibujo.
    pub fn desde_enlace(enlace: &Enlace) -> anyhow::Result<Self> {
        match enlace {
            Enlace::Video(video_id) => Ok(Self::de_una(innertube::cancion(video_id)?)),
            Enlace::Lista { lista, desde } => {
                let album = innertube::lista(lista)?;
                anyhow::ensure!(
                    !album
                        .canciones
                        .is_empty(),
                    "la lista está vacía"
                );

                // Si el link traía una canción, empezar por ella
                let actual = desde
                    .as_ref()
                    .and_then(|desde| posicion_de(&album.canciones, desde))
                    .unwrap_or(0);

                Ok(Self {
                    tipo: album.tipo,
                    titulo: Some(album.titulo),
                    canciones: album.canciones,
                    actual,
                })
            }
        }
    }

    pub fn actual(&self) -> Option<&Cancion> {
        self.canciones
            .get(self.actual)
    }

    /// Si la cola es una sola canción de YouTube, suelta (no un álbum ni una radio):
    /// su video. Es la que puede seguir con su radio.
    pub fn cancion_suelta(&self) -> Option<&str> {
        if self
            .canciones
            .len()
            != 1
            || self
                .titulo
                .is_some()
        {
            return None;
        }
        self.canciones[0].video_id()
    }

    /// Agrega la radio después de la canción suelta, y la cola pasa a llamarse
    /// "Radio de «canción»"
    pub fn sumar_radio(&mut self, canciones: Vec<Cancion>) {
        let Some(primera) = self
            .canciones
            .first()
        else {
            return;
        };
        self.tipo = Some("Radio".into());
        self.titulo = Some(format!("Radio de «{}»", primera.titulo));
        self.canciones
            .extend(canciones);
    }

    /// La que viene después de la actual, si hay
    pub fn siguiente(&self) -> Option<&Cancion> {
        self.canciones
            .get(self.actual + 1)
    }

    pub fn hay_siguiente(&self) -> bool {
        self.actual + 1
            < self
                .canciones
                .len()
    }

    pub fn hay_anterior(&self) -> bool {
        self.actual > 0
    }

    /// Pasa a la siguiente. `false` si ya estaba en la última.
    pub fn avanzar(&mut self) -> bool {
        if self.hay_siguiente() {
            self.actual += 1;
            true
        } else {
            false
        }
    }

    /// Vuelve a la anterior. `false` si ya estaba en la primera.
    pub fn retroceder(&mut self) -> bool {
        if self.hay_anterior() {
            self.actual -= 1;
            true
        } else {
            false
        }
    }

    /// Salta a la canción número `indice`. `false` si no existe.
    pub fn ir_a(&mut self, indice: usize) -> bool {
        if indice
            < self
                .canciones
                .len()
        {
            self.actual = indice;
            true
        } else {
            false
        }
    }
}

/// En qué lugar de la lista está el video `video_id`
fn posicion_de(canciones: &[Cancion], video_id: &str) -> Option<usize> {
    canciones.iter().position(|cancion| {
        matches!(&cancion.origen, crate::cancion::Origen::YouTube(id) if id == video_id)
    })
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::cancion::Origen;

    fn cancion(id: &str) -> Cancion {
        Cancion {
            titulo: id.into(),
            artista: "alguien".into(),
            duracion: None,
            album: None,
            portada: None,
            artista_id: None,
            entrada: None,
            origen: Origen::YouTube(id.into()),
        }
    }

    fn cola_de_tres() -> Cola {
        Cola {
            tipo: Some("Álbum".into()),
            titulo: Some("Prueba".into()),
            canciones: vec![
                cancion("uno"),
                cancion("dos"),
                cancion("tres"),
            ],
            actual: 0,
        }
    }

    #[test]
    fn avanza_hasta_la_ultima_y_ahi_se_queda() {
        let mut cola = cola_de_tres();
        assert!(cola.avanzar());
        assert!(cola.avanzar());
        assert!(!cola.avanzar());
        assert_eq!(cola.actual, 2);
    }

    #[test]
    fn retrocede_hasta_la_primera_y_ahi_se_queda() {
        let mut cola = cola_de_tres();
        cola.actual = 1;
        assert!(cola.retroceder());
        assert!(!cola.retroceder());
        assert_eq!(cola.actual, 0);
    }

    #[test]
    fn ir_a_una_que_no_existe_no_hace_nada() {
        let mut cola = cola_de_tres();
        assert!(cola.ir_a(2));
        assert!(!cola.ir_a(3));
        assert_eq!(cola.actual, 2);
    }

    #[test]
    fn encuentra_la_cancion_por_su_id() {
        let cola = cola_de_tres();
        assert_eq!(posicion_de(&cola.canciones, "dos"), Some(1));
        assert_eq!(posicion_de(&cola.canciones, "cuatro"), None);
    }

    #[test]
    fn la_siguiente_es_la_de_despues() {
        let mut cola = cola_de_tres();
        assert_eq!(
            cola.siguiente()
                .map(|c| c
                    .titulo
                    .as_str()),
            Some("dos")
        );
        cola.actual = 2;
        assert!(
            cola.siguiente()
                .is_none()
        );
    }

    #[test]
    fn una_cancion_suelta_sigue_con_su_radio() {
        let mut cola = Cola::de_una(cancion("uno"));
        assert_eq!(cola.cancion_suelta(), Some("uno"));

        cola.sumar_radio(vec![
            cancion("dos"),
            cancion("tres"),
        ]);
        assert_eq!(
            cola.canciones
                .len(),
            3
        );
        assert_eq!(cola.actual, 0);
        assert_eq!(
            cola.tipo
                .as_deref(),
            Some("Radio")
        );
        assert_eq!(
            cola.titulo
                .as_deref(),
            Some("Radio de «uno»")
        );
        // Ya no es suelta: no se le pide otra radio
        assert_eq!(cola.cancion_suelta(), None);
    }

    #[test]
    fn un_album_no_es_una_cancion_suelta() {
        assert_eq!(cola_de_tres().cancion_suelta(), None);
        let mut album_de_una = Cola::de_una(cancion("uno"));
        album_de_una.titulo = Some("Sencillo".into());
        assert_eq!(album_de_una.cancion_suelta(), None);
    }

    #[test]
    fn una_cola_vacia_no_tiene_actual() {
        let cola = Cola::default();
        assert!(
            cola.actual()
                .is_none()
        );
        assert!(!cola.hay_siguiente());
        assert!(!cola.hay_anterior());
    }
}
