// Abrir yourust al iniciar sesión: un acceso directo en ~/.config/autostart (la carpeta
// que leen KDE, GNOME y casi todos los escritorios, según el estándar de freedesktop).
//
// Si el archivo está, está prendido: no se guarda aparte en los ajustes, así que si se
// borra a mano (o desde Preferencias del sistema › Autoarranque) la app lo ve igual.
//
// Se abre con `--bandeja`: la app parte escondida en la bandeja, sin ventana.

use std::path::{Path, PathBuf};

/// El argumento con que se abre al iniciar sesión: sin ventana, solo en la bandeja
pub const ARGUMENTO: &str = "--bandeja";

/// Dónde va el acceso directo (para probar sin tocar el de verdad:
/// `YOURUST_AUTOARRANQUE=<archivo>`)
fn archivo() -> Option<PathBuf> {
    if let Some(otro) = std::env::var_os("YOURUST_AUTOARRANQUE") {
        return Some(PathBuf::from(otro));
    }
    let carpetas = directories::BaseDirs::new()?;
    Some(
        carpetas
            .config_dir()
            .join("autostart")
            .join("yourust.desktop"),
    )
}

/// Si yourust se abre al iniciar sesión
pub fn prendido() -> bool {
    archivo().is_some_and(|ruta| ruta.exists())
}

/// Prende o apaga que se abra al iniciar sesión. Apunta a este mismo ejecutable.
pub fn poner(prender: bool) -> std::io::Result<()> {
    let ruta = archivo()
        .ok_or_else(|| std::io::Error::other("no encontré la carpeta de configuración"))?;
    if !prender {
        return match std::fs::remove_file(&ruta) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            otro => otro,
        };
    }
    let ejecutable = std::env::current_exe()?;
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    std::fs::write(&ruta, acceso_directo(&ejecutable))
}

/// El acceso directo que abre `ejecutable` escondido en la bandeja
fn acceso_directo(ejecutable: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=yourust\n\
         Comment=Abre yourust en la bandeja al iniciar sesión\n\
         Exec={} {ARGUMENTO}\n\
         Icon=yourust\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        entre_comillas(&ejecutable.to_string_lossy())
    )
}

/// La ruta entre comillas, como pide el estándar de los `.desktop` para el `Exec`
/// (así una carpeta con espacios no se corta). Adentro de las comillas, `"`, `` ` ``,
/// `$` y `\` van con un `\` antes, y ese `\` se vuelve a escapar porque el archivo
/// entero también lo lee como texto con escapes.
fn entre_comillas(ruta: &str) -> String {
    let mut escrita = String::from("\"");
    for letra in ruta.chars() {
        match letra {
            '"' | '`' | '$' => {
                escrita.push_str("\\\\");
                escrita.push(letra);
            }
            '\\' => escrita.push_str("\\\\\\\\"),
            _ => escrita.push(letra),
        }
    }
    escrita.push('"');
    escrita
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_acceso_directo_abre_en_la_bandeja() {
        let texto = acceso_directo(Path::new(
            "/home/mati/Proyectos/yourust/target/debug/yourust",
        ));
        assert!(texto.starts_with("[Desktop Entry]\n"));
        assert!(
            texto.contains(
                "\nExec=\"/home/mati/Proyectos/yourust/target/debug/yourust\" --bandeja\n"
            )
        );
    }

    #[test]
    fn las_rutas_raras_van_escapadas() {
        assert_eq!(
            entre_comillas("/mis cosas/yourust"),
            "\"/mis cosas/yourust\""
        );
        assert_eq!(entre_comillas("/a$b"), "\"/a\\\\$b\"");
        assert_eq!(entre_comillas("/a\"b"), "\"/a\\\\\"b\"");
        assert_eq!(entre_comillas("/a\\b"), "\"/a\\\\\\\\b\"");
    }

    #[test]
    fn prender_y_apagar() {
        let carpeta =
            std::env::temp_dir().join(format!("yourust-autoarranque-{}", std::process::id()));
        let ruta = carpeta.join("autostart/yourust.desktop");
        // SAFETY: es la única prueba que usa esta variable
        unsafe { std::env::set_var("YOURUST_AUTOARRANQUE", &ruta) };

        assert!(!prendido());
        poner(true).unwrap();
        assert!(prendido());
        assert!(
            std::fs::read_to_string(&ruta)
                .unwrap()
                .contains(ARGUMENTO)
        );
        poner(false).unwrap();
        assert!(!prendido());
        // Apagarlo dos veces no es un error
        poner(false).unwrap();

        unsafe { std::env::remove_var("YOURUST_AUTOARRANQUE") };
        let _ = std::fs::remove_dir_all(carpeta);
    }
}
