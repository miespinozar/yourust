// "Entrar con Google": la ventanita del inicio de sesión.
//
// La app no usa webview, pero entrar a una cuenta de Google sin uno no se puede:
// Google pide su propia página (contraseña, segundo factor, captcha…). Así que se abre
// la página normal de Google en una ventanita con el navegador del sistema (WebKitGTK
// en Linux, WebView2 en Windows) y, cuando el flujo llega a music.youtube.com,
// se toman las cookies de la sesión y la ventanita se cierra.
//
// La ventanita corre en un PROCESO APARTE (`yourust --entrar <carpeta>`): dos sistemas
// de ventanas (GPUI y tao/GTK) en un mismo proceso se pelean, y al cerrarse el proceso
// se devuelve toda la memoria del navegador.
// El proceso hijo avisa por su salida estándar con una sola línea:
//   "cookie <cabecera Cookie>"   entró
//   "cancelado"                  cerraron la ventana
//   "fallo <motivo>"             algo salió mal

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::window::WindowBuilder;
use wry::{PageLoadEvent, WebContext, WebViewBuilder};

use crate::carpetas;

/// El argumento con que la app se abre a sí misma como ventanita de inicio de sesión
pub const ARGUMENTO: &str = "--entrar";

/// La página de inicio de sesión de Google, que al terminar vuelve a YouTube Music
const INICIO: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";

/// Adónde llega el flujo una vez dentro
const LLEGADA: &str = "https://music.youtube.com/";

/// La cookie que solo tiene una sesión iniciada
const COOKIE_DE_SESION: &str = "SAPISID";

/// La carpeta del navegador de la ventanita (se borra al terminar)
pub fn carpeta_perfil() -> Option<PathBuf> {
    Some(
        carpetas::de_la_app()?
            .data_dir()
            .join("entrar"),
    )
}

/// Cómo terminó
pub enum Resultado {
    /// La cabecera `Cookie` para youtube.com
    Cookies(String),
    Cancelado,
    Fallo(String),
}

// ---- Lo que hace la app (el padre) ---------------------------------------------

/// Abre la ventanita en un proceso aparte y espera a que termine. Se llama desde un
/// hilo en segundo plano: bloquea hasta que se entre o se cierre la ventana.
pub fn abrir(carpeta_perfil: &Path) -> Resultado {
    let ejecutable = match std::env::current_exe() {
        Ok(ejecutable) => ejecutable,
        Err(error) => return Resultado::Fallo(format!("no se encontró el ejecutable: {error}")),
    };

    let mut comando = Command::new(ejecutable);
    comando
        .arg(ARGUMENTO)
        .arg(carpeta_perfil)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // Lo que imprime WebKitGTK puede traer cookies: no va al registro
        .stderr(Stdio::null());
    // Con NVIDIA, WebKitGTK queda en blanco o se cae con su dibujo por DMA-BUF
    if cfg!(target_os = "linux")
        && Path::new("/proc/driver/nvidia/version").exists()
        && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
    {
        comando.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    let salida = match comando.output() {
        Ok(salida) => salida,
        Err(error) => return Resultado::Fallo(format!("no se pudo abrir la ventana: {error}")),
    };
    leer_respuesta(&String::from_utf8_lossy(&salida.stdout))
}

/// Lo que respondió el proceso hijo (su última línea)
fn leer_respuesta(salida: &str) -> Resultado {
    let linea = salida
        .lines()
        .last()
        .unwrap_or_default();
    if let Some(cookies) = linea.strip_prefix("cookie ") {
        Resultado::Cookies(cookies.to_owned())
    } else if let Some(motivo) = linea.strip_prefix("fallo ") {
        Resultado::Fallo(motivo.to_owned())
    } else if linea == "cancelado" {
        Resultado::Cancelado
    } else {
        Resultado::Fallo("la ventana se cerró sin avisar".into())
    }
}

/// Borra la carpeta del navegador de la ventanita, para que el próximo inicio de
/// sesión parta de cero (y no quede una copia de la sesión dando vueltas)
pub fn olvidar(carpeta_perfil: &Path) {
    // Los procesos del navegador pueden tardar un momento en soltar sus archivos
    for intento in 1..=10 {
        match std::fs::remove_dir_all(carpeta_perfil) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) if intento == 10 => {
                log::warn!("no se pudo borrar {}: {error}", carpeta_perfil.display())
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(500)),
        }
    }
}

// ---- Lo que hace la ventanita (el hijo) -----------------------------------------

/// El proceso hijo: muestra la ventanita y responde por la salida estándar
pub fn ventanita(carpeta_perfil: PathBuf) {
    match correr(carpeta_perfil) {
        Ok(Resultado::Cookies(cookies)) => println!("cookie {cookies}"),
        Ok(Resultado::Cancelado) => println!("cancelado"),
        Ok(Resultado::Fallo(motivo)) => println!("fallo {motivo}"),
        Err(error) => println!("fallo {error:#}"),
    }
}

fn correr(carpeta_perfil: PathBuf) -> anyhow::Result<Resultado> {
    let mut eventos = EventLoopBuilder::<()>::with_user_event().build();
    let ventana = WindowBuilder::new()
        .with_title("Entrar con Google · yourust")
        .with_inner_size(tao::dpi::LogicalSize::new(480.0, 720.0))
        .build(&eventos)?;

    let aviso = eventos.create_proxy();
    let mut contexto = WebContext::new(Some(carpeta_perfil));
    let constructor = WebViewBuilder::new_with_web_context(&mut contexto)
        .with_url(INICIO)
        // Cada página que termina de cargar en music.youtube.com puede ser la llegada
        .with_on_page_load_handler(move |evento, url| {
            if matches!(evento, PageLoadEvent::Finished) && url.starts_with(LLEGADA) {
                let _ = aviso.send_event(());
            }
        });

    // En Linux la página va dentro de la caja GTK que arma tao
    // (el `build` normal de wry solo sirve con X11)
    #[cfg(target_os = "linux")]
    let pagina = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let caja = ventana
            .default_vbox()
            .ok_or_else(|| anyhow::anyhow!("tao no armó la caja de la ventana"))?;
        constructor.build_gtk(caja)?
    };
    // En Windows, WebView2 se dibuja directo en la ventana
    #[cfg(windows)]
    let pagina = constructor.build(&ventana)?;

    let mut resultado = Resultado::Cancelado;
    eventos.run_return(|evento, _, flujo| {
        *flujo = ControlFlow::Wait;
        match evento {
            Event::UserEvent(()) => match pagina.cookies_for_url(LLEGADA) {
                Ok(cookies) => {
                    // Llegar a music.youtube.com sin sesión también avisa: solo una
                    // sesión iniciada tiene la cookie SAPISID
                    if cookies
                        .iter()
                        .any(|cookie| cookie.name() == COOKIE_DE_SESION)
                    {
                        let cabecera = cookies
                            .iter()
                            .map(|cookie| format!("{}={}", cookie.name(), cookie.value()))
                            .collect::<Vec<_>>()
                            .join("; ");
                        resultado = Resultado::Cookies(cabecera);
                        *flujo = ControlFlow::Exit;
                    }
                }
                Err(error) => {
                    resultado =
                        Resultado::Fallo(format!("no se pudieron leer las cookies: {error}"));
                    *flujo = ControlFlow::Exit;
                }
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flujo = ControlFlow::Exit,
            _ => {}
        }
    });
    drop(pagina);
    Ok(resultado)
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_entiende_lo_que_responde_la_ventanita() {
        assert!(matches!(
            leer_respuesta("ruido de GTK\ncookie SAPISID=abc; SID=def\n"),
            Resultado::Cookies(cookies) if cookies == "SAPISID=abc; SID=def"
        ));
        assert!(matches!(
            leer_respuesta("cancelado\n"),
            Resultado::Cancelado
        ));
        assert!(matches!(
            leer_respuesta("fallo sin internet"),
            Resultado::Fallo(motivo) if motivo == "sin internet"
        ));
        assert!(matches!(leer_respuesta(""), Resultado::Fallo(_)));
    }
}
