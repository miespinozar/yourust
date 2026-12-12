// La caché: lo que la app guarda en disco solo para ser más rápida.
//
// La regla, igual que en ytm-rs: aquí va solo lo que se puede volver a bajar.
// Borrar la carpeta entera nunca rompe nada; la app lo baja de nuevo.
// Y si un archivo no se entiende (corrupto, de una versión vieja), cuenta como
// que no estaba: nunca es un error.
//
// En Linux queda en ~/.cache/yourust.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;

/// La carpeta de la caché (se crea si no existe). `None` si el sistema no tiene una.
pub fn carpeta() -> Option<PathBuf> {
    let carpeta = ProjectDirs::from("cl", "mati", "yourust")?
        .cache_dir()
        .to_path_buf();
    std::fs::create_dir_all(&carpeta).ok()?;
    Some(carpeta)
}

/// Lee un archivo de la caché. `None` si no está o no se puede leer.
pub fn leer(nombre: &str) -> Option<String> {
    std::fs::read_to_string(carpeta()?.join(nombre)).ok()
}

/// Guarda un archivo en la caché. Si no se puede, solo queda en el registro:
/// la caché nunca es importante.
pub fn guardar(nombre: &str, contenido: &str) {
    let Some(carpeta) = carpeta() else { return };
    if let Err(error) = std::fs::write(carpeta.join(nombre), contenido) {
        log::warn!("caché: no se pudo guardar {nombre}: {error}");
    }
}

/// Segundos desde 1970: para anotar cuándo se guardó algo
pub fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|desde| desde.as_secs())
        .unwrap_or(0)
}
