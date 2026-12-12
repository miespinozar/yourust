// Qué es una canción para yourust: título, artista y de dónde sale el audio.
// Mientras no exista la búsqueda, la canción de prueba se elige con YOURUST_VIDEO.

/// De dónde sale el audio
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origen {
    /// Un archivo en cualquier servidor (la canción de prueba de Wikimedia)
    Url(String),
    /// Un video de YouTube, por su ID (lo que va después de `watch?v=`)
    YouTube(String),
}

#[derive(Clone)]
pub struct Cancion {
    pub titulo: String,
    pub artista: String,
    pub origen: Origen,
}

impl Cancion {
    /// La canción de prueba. Con `YOURUST_VIDEO=<id> cargo run` suena ese video
    /// de YouTube; si no, la Gymnopédie de Wikimedia.
    pub fn prueba() -> Self {
        match std::env::var("YOURUST_VIDEO") {
            Ok(video)
                if !video
                    .trim()
                    .is_empty() =>
            {
                Self::youtube(video.trim())
            }
            _ => Self::gymnopedie(),
        }
    }

    /// Un video de YouTube del que todavía no sabemos el título
    /// (los títulos llegan con la búsqueda)
    pub fn youtube(video_id: &str) -> Self {
        Self {
            titulo: format!("Video {video_id}"),
            artista: "YouTube · canción de prueba".into(),
            origen: Origen::YouTube(video_id.to_owned()),
        }
    }

    /// Gymnopédie No. 1 de Erik Satie, en OGG con FLAC adentro (6.5 MB).
    /// Está en Wikimedia Commons con licencia CC0 (dominio público).
    pub fn gymnopedie() -> Self {
        Self {
            titulo: "Gymnopédie No. 1".into(),
            artista: "Erik Satie · canción de prueba".into(),
            origen: Origen::Url(
                "https://upload.wikimedia.org/wikipedia/commons/b/b7/Gymnopedie_No._1..ogg".into(),
            ),
        }
    }
}
