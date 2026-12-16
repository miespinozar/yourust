// Qué es una canción para yourust: título, artista y de dónde sale el audio.

use std::time::Duration;

/// De dónde sale el audio
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origen {
    /// Un archivo en cualquier servidor (la canción de prueba de Wikimedia).
    /// Hoy solo lo usan las pruebas del motor de audio.
    #[cfg_attr(not(test), allow(dead_code))]
    Url(String),
    /// Un video de YouTube, por su ID (lo que va después de `watch?v=`)
    YouTube(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cancion {
    pub titulo: String,
    pub artista: String,
    /// Lo que dura, si se sabe antes de tocarla (para mostrarlo en la cola)
    pub duracion: Option<Duration>,
    /// El álbum, si se sabe (lo trae la búsqueda)
    pub album: Option<String>,
    /// La portada cuadrada, si se sabe (la trae la búsqueda). Si no, se usa
    /// la miniatura del video recortada al centro (ver portadas.rs)
    pub portada: Option<String>,
    /// El canal del artista en YouTube Music ("UC…"), si se sabe: con él se abre su
    /// página (ver artista.rs). Sirve el canal oficial o el del artista: YouTube Music
    /// abre los dos como la página del artista.
    pub artista_id: Option<String>,
    pub origen: Origen,
    /// Su lugar en una playlist (el `setVideoId` de YouTube), si vino de una.
    /// Es lo que se necesita para sacarla o moverla de ahí (una misma canción puede
    /// estar dos veces en una playlist, y cada vez tiene su propio lugar).
    pub entrada: Option<String>,
}

impl Cancion {
    /// El ID del video, si es de YouTube (sirve para su portada)
    pub fn video_id(&self) -> Option<&str> {
        match &self.origen {
            Origen::YouTube(id) => Some(id),
            Origen::Url(_) => None,
        }
    }

    /// Gymnopédie No. 1 de Erik Satie, en OGG con FLAC adentro (6.5 MB).
    /// Está en Wikimedia Commons con licencia CC0 (dominio público).
    /// Solo para las pruebas del motor de audio: la app parte con la cola vacía.
    #[cfg(test)]
    pub fn gymnopedie() -> Self {
        Self {
            titulo: "Gymnopédie No. 1".into(),
            artista: "Erik Satie · canción de prueba".into(),
            duracion: Some(Duration::from_secs(205)),
            album: None,
            portada: None,
            artista_id: None,
            entrada: None,
            origen: Origen::Url(
                "https://upload.wikimedia.org/wikipedia/commons/b/b7/Gymnopedie_No._1..ogg".into(),
            ),
        }
    }
}
