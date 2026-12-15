// Dónde guarda sus cosas la app: la configuración (~/.config/yourust), los datos
// (~/.local/share/yourust) y la caché (~/.cache/yourust), según el sistema.

use std::path::PathBuf;

use directories::ProjectDirs;

/// Las carpetas de la app. `None` si el sistema no tiene (sin carpeta personal).
pub fn de_la_app() -> Option<ProjectDirs> {
    ProjectDirs::from("cl", "mati", "yourust")
}

/// Un archivo de la configuración (`ajustes.json`, `tema.json`…). Si la variable de
/// entorno `variable` está puesta, se usa ese archivo: así se prueba sin tocar el de
/// verdad (por ejemplo `YOURUST_AJUSTES=/tmp/a.json cargo run`).
pub fn archivo_de_config(nombre: &str, variable: &str) -> Option<PathBuf> {
    if let Some(otro) = std::env::var_os(variable) {
        return Some(PathBuf::from(otro));
    }
    Some(
        de_la_app()?
            .config_dir()
            .join(nombre),
    )
}
