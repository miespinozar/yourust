// Qué es una canción para yourust: título, artista y de dónde sale el audio.
// En la etapa 3 las canciones vendrán de YouTube Music; por ahora solo está la de prueba.

#[derive(Clone)]
pub struct Cancion {
    pub titulo: String,
    pub artista: String,
    /// De dónde se baja el audio
    pub url: String,
}

impl Cancion {
    /// Canción de prueba: Gymnopédie No. 1 de Erik Satie, en OGG con FLAC adentro (6.5 MB).
    /// Está en Wikimedia Commons con licencia CC0 (dominio público).
    pub fn prueba() -> Self {
        Self {
            titulo: "Gymnopédie No. 1".into(),
            artista: "Erik Satie · canción de prueba".into(),
            url: "https://upload.wikimedia.org/wikipedia/commons/b/b7/Gymnopedie_No._1..ogg".into(),
        }
    }
}
