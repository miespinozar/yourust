// El ícono junto al reloj de Windows (el área de notificación), con `tray-icon`: la
// misma librería que usa Tauri. Por fuera se usa igual que la bandeja de Linux
// (bandeja.rs): `iniciar`, `puesta` y `contar`.
//
// - El ícono, con la canción en su globito. Clic: trae la ventana (o la esconde, si ya
//   estaba al frente). Clic del medio: play / pausa.
// - Clic derecho: Reproducir o Pausar, Siguiente, Anterior, Mostrar yourust y Salir.
//
// Todo corre en un hilo propio: el ícono es de ese hilo, y el hilo va atendiendo sus
// mensajes de Windows. Lo que se aprieta llega a la app como un `Pedido`, por el mismo
// canal que las teclas multimedia; la app le cuenta a la bandeja qué suena por
// `Bandeja::contar`.
//
// El ícono es el mismo del .exe (lo mete build.rs con el número 1).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::mensajes_windows;
use crate::mpris::Pedido;

/// Cada cuánto se revisa si la app contó algo (mientras, el hilo duerme)
const CADA_CUANTO_MS: u32 = 100;

/// Windows corta el globito del ícono en 127 letras
const LARGO_GLOBITO: usize = 127;

/// Las opciones del menú, por su nombre
const PLAY_PAUSA: &str = "play-pausa";
const SIGUIENTE: &str = "siguiente";
const ANTERIOR: &str = "anterior";
const MOSTRAR: &str = "mostrar";
const SALIR: &str = "salir";

/// Lo que la app le cuenta a la bandeja
#[derive(Clone, Debug, PartialEq)]
pub enum Cambio {
    Cancion { titulo: String, artista: String },
    Sonando(bool),
}

/// Para contarle cosas a la bandeja (si se pudo poner)
pub struct Bandeja {
    cambios: Sender<Cambio>,
    /// Si el ícono ya está junto al reloj
    puesta: Arc<AtomicBool>,
}

impl Bandeja {
    /// Pone el ícono en su propio hilo. Si no se puede, queda en el registro y la app
    /// sigue igual (sin bandeja, la X cierra la app).
    pub fn iniciar(pedidos: Sender<Pedido>) -> Self {
        let (cambios, recibidos) = channel();
        let puesta = Arc::new(AtomicBool::new(false));
        let avisar = puesta.clone();
        let resultado = std::thread::Builder::new()
            .name("bandeja".into())
            .spawn(move || {
                if let Err(error) = correr(&pedidos, &recibidos, &avisar) {
                    log::warn!("sin ícono en la bandeja: {error:#}");
                }
                avisar.store(false, Ordering::Relaxed);
            });
        if let Err(error) = resultado {
            log::warn!("no se pudo crear el hilo de la bandeja: {error}");
        }
        Self { cambios, puesta }
    }

    /// Si el ícono está puesto (y se puede volver a abrir la ventana desde ahí)
    pub fn puesta(&self) -> bool {
        self.puesta
            .load(Ordering::Relaxed)
    }

    pub fn contar(&self, cambio: Cambio) {
        // Solo falla si el hilo de la bandeja terminó (eso ya quedó en el registro)
        let _ = self
            .cambios
            .send(cambio);
    }
}

/// Las opciones del menú que cambian según lo que suena
struct Opciones {
    play_pausa: MenuItem,
}

fn correr(
    pedidos: &Sender<Pedido>,
    cambios: &Receiver<Cambio>,
    puesta: &AtomicBool,
) -> anyhow::Result<()> {
    // El menú del clic derecho
    let play_pausa = MenuItem::with_id(PLAY_PAUSA, "Reproducir", true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &play_pausa,
        &MenuItem::with_id(SIGUIENTE, "Siguiente", true, None),
        &MenuItem::with_id(ANTERIOR, "Anterior", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(MOSTRAR, "Mostrar yourust", true, None),
        &MenuItem::with_id(SALIR, "Salir", true, None),
    ])?;
    let opciones = Opciones { play_pausa };

    // El ícono. El clic izquierdo lo atiende la app (no abre el menú).
    let mut constructor = TrayIconBuilder::new()
        .with_tooltip("yourust")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false);
    match Icon::from_resource(1, None) {
        Ok(icono) => constructor = constructor.with_icon(icono),
        Err(error) => log::warn!("la bandeja queda sin el ícono de yourust: {error}"),
    }
    let icono = constructor.build()?;
    puesta.store(true, Ordering::Relaxed);
    log::info!("ícono en la bandeja listo");

    loop {
        if !mensajes_windows::atender() {
            return Ok(());
        }
        atender_clics(pedidos);
        atender_menu(pedidos);
        // Lo que contó la app. Si la app ya no está, el hilo termina.
        loop {
            match cambios.try_recv() {
                Ok(cambio) => mostrar(&icono, &opciones, cambio),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        mensajes_windows::esperar(CADA_CUANTO_MS);
    }
}

/// Clic izquierdo: mostrar o esconder. Clic del medio: play / pausa.
fn atender_clics(pedidos: &Sender<Pedido>) {
    while let Ok(evento) = TrayIconEvent::receiver().try_recv() {
        let TrayIconEvent::Click {
            button,
            button_state: MouseButtonState::Up,
            ..
        } = evento
        else {
            continue;
        };
        let pedido = match button {
            MouseButton::Left => Pedido::MostrarOEsconder,
            MouseButton::Middle => Pedido::PlayPausa,
            MouseButton::Right => continue,
        };
        let _ = pedidos.send(pedido);
    }
}

/// Lo que se eligió en el menú
fn atender_menu(pedidos: &Sender<Pedido>) {
    while let Ok(evento) = MenuEvent::receiver().try_recv() {
        let pedido = match evento
            .id()
            .as_ref()
        {
            PLAY_PAUSA => Pedido::PlayPausa,
            SIGUIENTE => Pedido::Siguiente,
            ANTERIOR => Pedido::Anterior,
            MOSTRAR => Pedido::Mostrar,
            SALIR => Pedido::Salir,
            _ => continue,
        };
        let _ = pedidos.send(pedido);
    }
}

/// Pone en el ícono lo que contó la app
fn mostrar(icono: &TrayIcon, opciones: &Opciones, cambio: Cambio) {
    match cambio {
        Cambio::Cancion { titulo, artista } => {
            let globito = globito(&titulo, &artista);
            if let Err(error) = icono.set_tooltip(Some(globito)) {
                log::debug!("bandeja: {error}");
            }
        }
        Cambio::Sonando(sonando) => {
            let texto = if sonando { "Pausar" } else { "Reproducir" };
            opciones
                .play_pausa
                .set_text(texto);
        }
    }
}

/// "Canción — Artista", cortado a lo que muestra Windows
fn globito(titulo: &str, artista: &str) -> String {
    let completo = if titulo.is_empty() {
        "yourust".to_owned()
    } else if artista.is_empty() {
        titulo.to_owned()
    } else {
        format!("{titulo} — {artista}")
    };
    if completo
        .chars()
        .count()
        <= LARGO_GLOBITO
    {
        return completo;
    }
    let mut cortado: String = completo
        .chars()
        .take(LARGO_GLOBITO - 1)
        .collect();
    cortado.push('…');
    cortado
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_globito_lleva_cancion_y_artista() {
        assert_eq!(
            globito("Gymnopédie No.1", "Erik Satie"),
            "Gymnopédie No.1 — Erik Satie"
        );
        assert_eq!(globito("Sola", ""), "Sola");
        assert_eq!(globito("", ""), "yourust");
    }

    #[test]
    fn el_globito_no_pasa_del_largo_de_windows() {
        let largo = "a".repeat(300);
        let texto = globito(&largo, "b");
        assert_eq!(
            texto
                .chars()
                .count(),
            LARGO_GLOBITO
        );
        assert!(texto.ends_with('…'));
    }
}
