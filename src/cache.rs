// La caché: lo que la app guarda en disco solo para ser más rápida.
//
// La regla, igual que en ytm-rs: aquí va solo lo que se puede volver a bajar.
// Borrar la carpeta entera nunca rompe nada; la app lo baja de nuevo.
// Y si un archivo no se entiende (corrupto, de una versión vieja), cuenta como
// que no estaba: nunca es un error.
//
// En Linux queda en ~/.cache/yourust:
//   visitante.json   el VISITOR_DATA de YouTube (ver innertube.rs)
//   portadas/        una miniatura por video (hasta TOPE_PORTADAS)
//   canciones/       el audio de las canciones que ya sonaron enteras (hasta TOPE_CANCIONES)
//   letras/          las letras de LRCLib, y las canciones sin letra (hasta TOPE_LETRAS)
//
// Cuando una carpeta pasa su tope, se borra primero lo que hace más tiempo no se usa.
//
// Para probar sin tocar la caché de verdad: YOURUST_CACHE=/otra/carpeta cargo run
// (como el YTM_DATA_DIR de ytm-rs).

use std::fs::{self, File};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;
use serde_json::{Value, json};

/// Las portadas guardadas: con unos 20 KB cada una, caben miles
pub const PORTADAS: &str = "portadas";
pub const TOPE_PORTADAS: u64 = 64 * 1024 * 1024;

/// Las canciones guardadas: con 4 a 8 MB cada una, unas 50 a 70 canciones.
/// Repetir una de estas no usa internet (ni siquiera le pregunta a YouTube).
pub const CANCIONES: &str = "canciones";
pub const TOPE_CANCIONES: u64 = 300 * 1024 * 1024;

/// Las letras guardadas: unos pocos KB cada una
pub const LETRAS: &str = "letras";
pub const TOPE_LETRAS: u64 = 16 * 1024 * 1024;

/// Sube cuando cambia lo que se guarda de una canción: las viejas cuentan como que no estaban
const VERSION_CANCIONES: u64 = 1;

// ---- La carpeta ----------------------------------------------------------------

/// La carpeta de la caché, o una subcarpeta (se crea si no existe).
/// `None` si el sistema no tiene una.
pub fn carpeta(subcarpeta: &str) -> Option<PathBuf> {
    let base = match std::env::var_os("YOURUST_CACHE") {
        Some(otra) if !otra.is_empty() => PathBuf::from(otra),
        _ => ProjectDirs::from("cl", "mati", "yourust")?
            .cache_dir()
            .to_path_buf(),
    };
    let carpeta = base.join(subcarpeta);
    fs::create_dir_all(&carpeta).ok()?;
    Some(carpeta)
}

/// Si `nombre` sirve de nombre de archivo de la caché: letras, números, `-`, `_` y
/// `.`, sin partir con punto. Los nombres salen de IDs que manda YouTube (un video, una
/// lista, un canal), y uno con `/` o `..` escribiría fuera de la carpeta.
fn nombre_seguro(nombre: &str) -> bool {
    !nombre.is_empty()
        && !nombre.starts_with('.')
        && nombre
            .chars()
            .all(|letra| letra.is_ascii_alphanumeric() || matches!(letra, '-' | '_' | '.'))
}

/// Lee un archivo de texto de la caché. `None` si no está o no se puede leer.
pub fn leer(nombre: &str) -> Option<String> {
    if !nombre_seguro(nombre) {
        return None;
    }
    fs::read_to_string(carpeta("")?.join(nombre)).ok()
}

/// Guarda un archivo de texto en la caché. Si no se puede, solo queda en el
/// registro: la caché nunca es importante.
pub fn guardar(nombre: &str, contenido: &str) {
    guardar_bytes("", nombre, contenido.as_bytes());
}

/// Lee un archivo de una subcarpeta y lo marca como recién usado
/// (para que el tope bote primero los que no se usan)
pub fn leer_bytes(subcarpeta: &str, nombre: &str) -> Option<Vec<u8>> {
    if !nombre_seguro(nombre) {
        return None;
    }
    let ruta = carpeta(subcarpeta)?.join(nombre);
    let bytes = fs::read(&ruta).ok()?;
    if let Ok(archivo) = File::options()
        .write(true)
        .open(&ruta)
    {
        let _ = archivo.set_modified(SystemTime::now());
    }
    Some(bytes)
}

/// Guarda un archivo en una subcarpeta
pub fn guardar_bytes(subcarpeta: &str, nombre: &str, bytes: &[u8]) {
    if !nombre_seguro(nombre) {
        log::warn!("caché: nombre raro, no se guarda: {nombre:?}");
        return;
    }
    let Some(carpeta) = carpeta(subcarpeta) else {
        return;
    };
    if let Err(error) = fs::write(carpeta.join(nombre), bytes) {
        log::warn!("caché: no se pudo guardar {nombre}: {error}");
    }
}

/// Si la subcarpeta pasa `tope` bytes, borra lo que hace más tiempo no se usa
pub fn recortar(subcarpeta: &str, tope: u64) {
    let Some(carpeta) = carpeta(subcarpeta) else {
        return;
    };
    let Ok(entradas) = fs::read_dir(&carpeta) else {
        return;
    };

    let archivos: Vec<(PathBuf, u64, SystemTime)> = entradas
        .filter_map(Result::ok)
        .filter_map(|entrada| {
            let datos = entrada
                .metadata()
                .ok()?;
            datos
                .is_file()
                .then(|| {
                    let usado = datos
                        .modified()
                        .unwrap_or(UNIX_EPOCH);
                    (entrada.path(), datos.len(), usado)
                })
        })
        .collect();

    let sobran = que_borrar(archivos, tope);
    if !sobran.is_empty() {
        log::info!(
            "caché: {subcarpeta} pasó su tope, se borran {} archivos",
            sobran.len()
        );
    }
    for ruta in sobran {
        let _ = fs::remove_file(ruta);
    }
}

/// Qué archivos borrar para quedar bajo `tope`: los usados hace más tiempo primero
fn que_borrar(mut archivos: Vec<(PathBuf, u64, SystemTime)>, tope: u64) -> Vec<PathBuf> {
    let mut total: u64 = archivos
        .iter()
        .map(|(_, tamano, _)| tamano)
        .sum();
    // Del más viejo al más nuevo
    archivos.sort_by_key(|(_, _, usado)| *usado);

    let mut sobran = Vec::new();
    for (ruta, tamano, _) in archivos {
        if total <= tope {
            break;
        }
        total -= tamano;
        sobran.push(ruta);
    }
    sobran
}

/// Segundos desde 1970: para anotar cuándo se guardó algo
pub fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|desde| desde.as_secs())
        .unwrap_or(0)
}

// ---- Canciones guardadas -------------------------------------------------------

/// Lo que se guarda junto al audio de una canción, para no tener que preguntarle a YouTube
#[derive(Debug, PartialEq)]
pub struct DatosCancion {
    pub duracion: Option<Duration>,
    pub sonoridad_db: Option<f32>,
    /// Si se bajó en calidad Premium. Con Premium, una guardada sin Premium se vuelve a
    /// bajar en la calidad buena. (Las guardadas antes de esto cuentan como sin Premium.)
    pub premium: bool,
}

/// El audio de un video y sus datos, si ya estaba guardado
pub fn cancion(video_id: &str) -> Option<(Vec<u8>, DatosCancion)> {
    let datos =
        leer_datos(&String::from_utf8(leer_bytes(CANCIONES, &format!("{video_id}.json"))?).ok()?)?;
    let audio = leer_bytes(CANCIONES, &format!("{video_id}.audio"))?;
    (!audio.is_empty()).then_some((audio, datos))
}

/// Guarda el audio de un video que sonó entero, y recorta la carpeta si pasó su tope
pub fn guardar_cancion(video_id: &str, audio: &[u8], datos: &DatosCancion) {
    guardar_bytes(CANCIONES, &format!("{video_id}.audio"), audio);
    // Los datos van después: si se corta a medio guardar, sin ellos no cuenta
    guardar_bytes(
        CANCIONES,
        &format!("{video_id}.json"),
        escribir_datos(datos).as_bytes(),
    );
    log::info!("caché: guardada {video_id} ({} KB)", audio.len() / 1024);
    recortar(CANCIONES, TOPE_CANCIONES);
}

fn escribir_datos(datos: &DatosCancion) -> String {
    json!({
        "version": VERSION_CANCIONES,
        "duracion_ms": datos.duracion.map(|duracion| duracion.as_millis() as u64),
        "sonoridad_db": datos.sonoridad_db,
        "premium": datos.premium,
    })
    .to_string()
}

/// Lo contrario. Si no se entiende o es de otra versión, es como si no estuviera.
fn leer_datos(texto: &str) -> Option<DatosCancion> {
    let valor: Value = serde_json::from_str(texto).ok()?;
    if valor["version"].as_u64()? != VERSION_CANCIONES {
        return None;
    }
    Some(DatosCancion {
        duracion: valor["duracion_ms"]
            .as_u64()
            .map(Duration::from_millis),
        sonoridad_db: valor["sonoridad_db"]
            .as_f64()
            .map(|db| db as f32),
        premium: valor["premium"]
            .as_bool()
            .unwrap_or(false),
    })
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_nombres_que_quedan_dentro_de_la_carpeta() {
        assert!(nombre_seguro("iW3JpwuHEkg.json"));
        assert!(nombre_seguro("banner-UCSDwXTEapUN0qI5mBx9XzTw.jpg"));
        assert!(nombre_seguro("MPSPPLIlZe8cHMkHClGxhYOFqA1E38BJe7VHXq.jpg"));
        assert!(!nombre_seguro("../ajustes.json"));
        assert!(!nombre_seguro("a/b.jpg"));
        assert!(!nombre_seguro("/etc/passwd"));
        assert!(!nombre_seguro(".."));
        assert!(!nombre_seguro(".oculto"));
        assert!(!nombre_seguro(""));
        assert!(!nombre_seguro("con espacio.jpg"));
        // Y la caché no los toca
        assert_eq!(leer_bytes(PORTADAS, "../fuera.jpg"), None);
    }

    fn archivo(nombre: &str, tamano: u64, hace_segundos: u64) -> (PathBuf, u64, SystemTime) {
        let usado = SystemTime::now() - Duration::from_secs(hace_segundos);
        (PathBuf::from(nombre), tamano, usado)
    }

    #[test]
    fn bajo_el_tope_no_se_borra_nada() {
        let archivos = vec![
            archivo("a", 10, 100),
            archivo("b", 10, 50),
        ];
        assert!(que_borrar(archivos, 20).is_empty());
    }

    #[test]
    fn se_borra_primero_lo_que_hace_mas_no_se_usa() {
        let archivos = vec![
            archivo("nueva", 10, 1),
            archivo("vieja", 10, 300),
            archivo("media", 10, 100),
        ];
        // 30 bytes con tope 15: hay que botar dos, las más viejas
        assert_eq!(
            que_borrar(archivos, 15),
            vec![
                PathBuf::from("vieja"),
                PathBuf::from("media"),
            ]
        );
    }

    #[test]
    fn los_datos_de_una_cancion_vuelven_iguales() {
        let datos = DatosCancion {
            duracion: Some(Duration::from_millis(206_000)),
            sonoridad_db: Some(3.5),
            premium: true,
        };
        assert_eq!(leer_datos(&escribir_datos(&datos)), Some(datos));

        let sin_nada = DatosCancion {
            duracion: None,
            sonoridad_db: None,
            premium: false,
        };
        assert_eq!(leer_datos(&escribir_datos(&sin_nada)), Some(sin_nada));
    }

    #[test]
    fn datos_raros_o_de_otra_version_cuentan_como_que_no_estaban() {
        assert_eq!(leer_datos(""), None);
        assert_eq!(leer_datos("{basura"), None);
        assert_eq!(leer_datos(r#"{"duracion_ms": 1000}"#), None);
        assert_eq!(leer_datos(r#"{"version": 999, "duracion_ms": 1000}"#), None);
    }
}
