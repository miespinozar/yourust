// Atajos de teclado globales (funcionan aunque la ventana no esté al frente), con el
// portal GlobalShortcuts del escritorio (por ashpd, sobre D-Bus). Es lo que funciona en
// Wayland: ahí una app no puede escuchar el teclado de las demás, así que le pide al
// escritorio que le avise. KDE muestra una ventanita para confirmarlos (y cambiarlos)
// la primera vez; después quedan en Preferencias del sistema › Atajos.
//
// Las teclas multimedia ya funcionan por MPRIS (ver mpris.rs): estos son extra, para
// teclados sin esas teclas.

use std::sync::mpsc::Sender;

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;

use crate::mpris::Pedido;

/// Cada atajo: su nombre interno, qué hace (lo que se ve en KDE), la tecla que se
/// propone (con los nombres de la especificación de atajos de XDG) y el pedido
const ATAJOS: [(&str, &str, &str, Pedido); 6] = [
    (
        "play-pausa",
        "Reproducir o pausar",
        "CTRL+ALT+space",
        Pedido::PlayPausa,
    ),
    (
        "siguiente",
        "Siguiente canción",
        "CTRL+ALT+Right",
        Pedido::Siguiente,
    ),
    (
        "anterior",
        "Canción anterior",
        "CTRL+ALT+Left",
        Pedido::Anterior,
    ),
    (
        "subir-volumen",
        "Subir el volumen",
        "CTRL+ALT+Up",
        Pedido::SubirVolumen,
    ),
    (
        "bajar-volumen",
        "Bajar el volumen",
        "CTRL+ALT+Down",
        Pedido::BajarVolumen,
    ),
    ("mostrar", "Mostrar yourust", "CTRL+ALT+y", Pedido::Mostrar),
];

/// Pide los atajos y se queda escuchándolos en su propio hilo. Si el escritorio no
/// tiene el portal, queda en el registro y la app sigue igual.
pub fn iniciar(pedidos: Sender<Pedido>) {
    let resultado = std::thread::Builder::new()
        .name("atajos".into())
        .spawn(move || {
            if let Err(error) = zbus::block_on(escuchar(pedidos)) {
                log::warn!("sin atajos globales: {error}");
            }
        });
    if let Err(error) = resultado {
        log::warn!("no se pudo crear el hilo de los atajos: {error}");
    }
}

async fn escuchar(pedidos: Sender<Pedido>) -> ashpd::Result<()> {
    let portal = GlobalShortcuts::new().await?;
    let sesion = portal
        .create_session(Default::default())
        .await?;
    let nuevos: Vec<NewShortcut> = ATAJOS
        .iter()
        .map(|(id, descripcion, tecla, _)| {
            NewShortcut::new(*id, *descripcion).preferred_trigger(*tecla)
        })
        .collect();
    let respuesta = portal
        .bind_shortcuts(&sesion, &nuevos, None, Default::default())
        .await?
        .response()?;
    log::info!(
        "atajos globales listos: {}",
        respuesta
            .shortcuts()
            .iter()
            .map(|atajo| format!("{} ({})", atajo.description(), atajo.trigger_description()))
            .collect::<Vec<_>>()
            .join(", ")
    );

    let mut apretados = portal
        .receive_activated()
        .await?;
    while let Some(apretado) = apretados
        .next()
        .await
    {
        if let Some(pedido) = pedido_de(apretado.shortcut_id()) {
            // Solo falla si la app se cerró
            if pedidos
                .send(pedido)
                .is_err()
            {
                break;
            }
        }
    }
    Ok(())
}

/// Qué pide el atajo con este nombre
fn pedido_de(id: &str) -> Option<Pedido> {
    ATAJOS
        .iter()
        .find(|(nombre, ..)| *nombre == id)
        .map(|(.., pedido)| *pedido)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_atajo_pide_lo_suyo() {
        assert_eq!(pedido_de("play-pausa"), Some(Pedido::PlayPausa));
        assert_eq!(pedido_de("mostrar"), Some(Pedido::Mostrar));
        assert_eq!(pedido_de("otro"), None);
    }

    #[test]
    fn los_nombres_no_se_repiten() {
        let mut nombres: Vec<&str> = ATAJOS
            .iter()
            .map(|(nombre, ..)| *nombre)
            .collect();
        nombres.sort();
        nombres.dedup();
        assert_eq!(nombres.len(), ATAJOS.len());
    }
}
