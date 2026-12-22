// Abrir yourust al iniciar sesión en Windows: un valor en la clave del registro
// `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` (la misma que usa
// Configuración › Aplicaciones › Inicio). Por fuera se usa igual que la versión de
// Linux (inicio_sesion.rs).
//
// Si el valor está, está prendido: no se guarda aparte en los ajustes, así que si se
// apaga desde Configuración o el Administrador de tareas, la app lo ve igual.
//
// Se abre con `--bandeja`: la app parte escondida en la bandeja, sin ventana.

use std::path::Path;

use windows_registry::CURRENT_USER;

/// El argumento con que se abre al iniciar sesión: sin ventana, solo en la bandeja
pub const ARGUMENTO: &str = "--bandeja";

/// Dónde anota Windows lo que se abre al iniciar sesión
const CLAVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// El nombre del valor (para probar sin tocar el de verdad: `YOURUST_AUTOARRANQUE=<nombre>`)
fn nombre() -> String {
    std::env::var("YOURUST_AUTOARRANQUE").unwrap_or_else(|_| "yourust".to_owned())
}

/// Si yourust se abre al iniciar sesión
pub fn prendido() -> bool {
    CURRENT_USER
        .open(CLAVE)
        .and_then(|clave| clave.get_string(nombre()))
        .is_ok()
}

/// Prende o apaga que se abra al iniciar sesión. Apunta a este mismo ejecutable.
pub fn poner(prender: bool) -> std::io::Result<()> {
    let clave = CURRENT_USER
        .create(CLAVE)
        .map_err(std::io::Error::other)?;
    if !prender {
        // Apagarlo cuando ya estaba apagado no es un error
        if !prendido() {
            return Ok(());
        }
        return clave
            .remove_value(nombre())
            .map_err(std::io::Error::other);
    }
    let ejecutable = std::env::current_exe()?;
    clave
        .set_string(nombre(), comando(&ejecutable))
        .map_err(std::io::Error::other)
}

/// Lo que corre Windows: la ruta entre comillas (por si la carpeta tiene espacios,
/// como "Program Files") y el argumento
fn comando(ejecutable: &Path) -> String {
    format!("\"{}\" {ARGUMENTO}", ejecutable.display())
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_comando_abre_en_la_bandeja() {
        assert_eq!(
            comando(Path::new(r"C:\Program Files\yourust\yourust.exe")),
            r#""C:\Program Files\yourust\yourust.exe" --bandeja"#
        );
    }

    #[test]
    fn prender_y_apagar() {
        let nombre = format!("yourust-prueba-{}", std::process::id());
        // SAFETY: es la única prueba que usa esta variable
        unsafe { std::env::set_var("YOURUST_AUTOARRANQUE", &nombre) };

        assert!(!prendido());
        poner(true).unwrap();
        assert!(prendido());
        poner(false).unwrap();
        assert!(!prendido());
        // Apagarlo dos veces no es un error
        poner(false).unwrap();

        unsafe { std::env::remove_var("YOURUST_AUTOARRANQUE") };
    }
}
