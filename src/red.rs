// Un solo cliente HTTP para toda la app (como ytm-rs).
//
// Hablar con un servidor nuevo tiene tres pasos: preguntar su dirección (DNS),
// conectarse y presentarse con cifrado (TLS). El cliente deja las conexiones
// abiertas un rato, así el siguiente pedido al mismo servidor se los salta.
// Cada pedido manda su propio User-Agent cuando lo necesita (YouTube, googlevideo…).

use std::sync::OnceLock;
use std::time::Duration;

/// Wikimedia pide un User-Agent que diga quiénes somos y dónde encontrarnos;
/// sin el enlace al repo responde 429 (demasiadas solicitudes)
pub const AGENTE: &str = concat!(
    "yourust/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/miespinozar/yourust)"
);

/// Cuánto se espera para conectarse, la pregunta al DNS incluida. Generoso, como en
/// ytm-rs: hay DNS que a veces pierden la pregunta y Linux espera 5 s para repetirla.
/// Con esto, un tropiezo así solo hace esperar; no hace fallar la canción.
const CONECTAR: Duration = Duration::from_secs(15);

/// Una respuesta que no manda nada en este tiempo está muerta
/// (una lenta que sigue mandando está bien, aunque se demore)
const SIN_DATOS: Duration = Duration::from_secs(20);

/// Cuánto queda abierta una conexión sin usar, esperando el siguiente pedido
const ABIERTA_SIN_USO: Duration = Duration::from_secs(30);

/// El cliente de la app. Se crea la primera vez que se pide.
pub fn cliente() -> &'static ureq::Agent {
    static CLIENTE: OnceLock<ureq::Agent> = OnceLock::new();
    CLIENTE.get_or_init(|| {
        ureq::Agent::config_builder()
            .user_agent(AGENTE)
            .timeout_connect(Some(CONECTAR))
            .timeout_per_read(Some(SIN_DATOS))
            .max_idle_age(ABIERTA_SIN_USO)
            // El streaming usa 4 conexiones al mismo googlevideo, y la canción
            // preparada otras tantas: que quepan todas
            .max_idle_connections(32)
            .max_idle_connections_per_host(10)
            .build()
            .into()
    })
}
