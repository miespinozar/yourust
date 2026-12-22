// Notificación del escritorio cuando empieza otra canción y la ventana no está al
// frente: título, artista y portada (por notify-rust, sobre D-Bus). Cada una reemplaza
// a la anterior, así no se apilan. Se mandan desde otro hilo: un servicio de
// notificaciones lento nunca traba la ventana.
//
// Solo en Linux. En Windows un aviso así necesita que la app esté instalada con su
// propio nombre (si no, sale como "Windows PowerShell"), y la canción ya se ve en el
// cuadrito de "ahora suena" de Windows (ver mpris_windows.rs): ahí `sonando` no hace nada.

#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(target_os = "linux")]
use notify_rust::{Notification, Timeout};

/// En Windows no se avisa: ver arriba
#[cfg(not(target_os = "linux"))]
pub fn sonando(_titulo: String, _artista: String, _portada: Option<String>) {}

/// El número de la última notificación, para reemplazarla (0: ninguna todavía)
#[cfg(target_os = "linux")]
static ULTIMA: AtomicU32 = AtomicU32::new(0);

/// Cuánto se ve
#[cfg(target_os = "linux")]
const DURA_MS: u32 = 5000;

/// Avisa que suena otra canción. `portada`: la ruta del archivo en la caché, si ya está.
#[cfg(target_os = "linux")]
pub fn sonando(titulo: String, artista: String, portada: Option<String>) {
    let resultado = std::thread::Builder::new()
        .name("notificacion".into())
        .spawn(move || {
            let mut notificacion = Notification::new();
            notificacion
                .appname("yourust")
                .summary(&titulo)
                .body(&artista)
                .icon(
                    portada
                        .as_deref()
                        .unwrap_or("yourust"),
                )
                .timeout(Timeout::Milliseconds(DURA_MS));
            let anterior = ULTIMA.load(Ordering::Relaxed);
            if anterior != 0 {
                notificacion.id(anterior);
            }
            match notificacion.show() {
                Ok(mostrada) => ULTIMA.store(mostrada.id(), Ordering::Relaxed),
                Err(error) => log::warn!("no se pudo mostrar la notificación: {error}"),
            }
        });
    if let Err(error) = resultado {
        log::warn!("no se pudo crear el hilo de la notificación: {error}");
    }
}
