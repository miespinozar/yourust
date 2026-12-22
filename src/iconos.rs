// Íconos de Lucide (https://lucide.dev, licencia ISC).
// Los SVG están en assets/iconos y quedan metidos dentro del ejecutable,
// así la app no depende de archivos sueltos.
//
// Para agregar uno: bajar el SVG a assets/iconos, sumarlo al enum Icono
// y a la lista ARCHIVOS.

use std::borrow::Cow;

use gpui::{AssetSource, Rgba, SharedString, Svg, prelude::*, px, svg};

// ---- Lista de íconos ---------------------------------------------------------

#[derive(Clone, Copy)]
pub enum Icono {
    // Reproductor
    Play,
    Pausa,
    Anterior,
    Siguiente,
    /// Flecha en círculo hacia atrás (botón -5 s)
    Retroceder,
    /// Flecha en círculo hacia adelante (botón +5 s)
    Avanzar,
    Volumen,
    /// Abrir el mini reproductor
    MiniReproductor,
    /// Aleatorio (mezclar la cola)
    Aleatorio,
    Radio,
    // Las flechas de los estantes del inicio
    Izquierda,
    Derecha,
    // La barra de arriba y la lateral
    Recargar,
    Menu,
    Ajustes,
    Cuenta,
    // El menú ⋮ de las canciones
    MasOpciones,
    AContinuacion,
    Cola,
    // Las secciones del panel de ajustes
    Paleta,
    Pincel,
    /// Una canción que el aleatorio inteligente metió en la cola
    Parecida,
    /// Repetir todas
    Repetir,
    /// Repetir una
    RepetirUna,
    /// Las opciones de reproducción (temporizador, silencios…)
    Opciones,
    /// El temporizador para dormir
    Dormir,
    /// Me gusta (vacío: todavía no; lleno: ya te gusta)
    MeGusta,
    MeGustaLleno,
    // Playlists
    /// Agregar a una playlist
    AgregarAPlaylist,
    /// Cambiarle el nombre a una playlist
    Renombrar,
    /// Borrar una playlist
    Borrar,
    /// Crear (una playlist nueva)
    Mas,
    /// De dónde se toma una canción para moverla
    Arrastrar,
    /// Lo que escuchaste (botón de la Biblioteca)
    Historial,
    // Barra lateral
    Inicio,
    Buscar,
    Explorar,
    Biblioteca,
    // Botones de la ventana
    Minimizar,
    Maximizar,
    Restaurar,
    Cerrar,
}

impl Icono {
    /// Ruta con la que GPUI pide el ícono
    fn ruta(self) -> &'static str {
        match self {
            Icono::Play => "iconos/play.svg",
            Icono::Pausa => "iconos/pause.svg",
            Icono::Anterior => "iconos/skip-back.svg",
            Icono::Siguiente => "iconos/skip-forward.svg",
            Icono::Retroceder => "iconos/rotate-ccw.svg",
            Icono::Avanzar => "iconos/rotate-cw.svg",
            Icono::Volumen => "iconos/volume-2.svg",
            Icono::MiniReproductor => "iconos/picture-in-picture-2.svg",
            Icono::Aleatorio => "iconos/shuffle.svg",
            Icono::Radio => "iconos/radio.svg",
            Icono::Izquierda => "iconos/chevron-left.svg",
            Icono::Derecha => "iconos/chevron-right.svg",
            Icono::Recargar => "iconos/refresh-cw.svg",
            Icono::Menu => "iconos/menu.svg",
            Icono::Ajustes => "iconos/settings.svg",
            Icono::Cuenta => "iconos/circle-user-round.svg",
            Icono::MasOpciones => "iconos/ellipsis-vertical.svg",
            Icono::AContinuacion => "iconos/list-start.svg",
            Icono::Cola => "iconos/list-end.svg",
            Icono::Paleta => "iconos/palette.svg",
            Icono::Pincel => "iconos/paintbrush.svg",
            Icono::Parecida => "iconos/sparkles.svg",
            Icono::Repetir => "iconos/repeat.svg",
            Icono::RepetirUna => "iconos/repeat-1.svg",
            Icono::Opciones => "iconos/sliders-horizontal.svg",
            Icono::Dormir => "iconos/moon.svg",
            Icono::MeGusta => "iconos/heart.svg",
            Icono::MeGustaLleno => "iconos/heart-lleno.svg",
            Icono::AgregarAPlaylist => "iconos/list-plus.svg",
            Icono::Renombrar => "iconos/pencil.svg",
            Icono::Borrar => "iconos/trash-2.svg",
            Icono::Mas => "iconos/plus.svg",
            Icono::Arrastrar => "iconos/grip-vertical.svg",
            Icono::Historial => "iconos/history.svg",
            Icono::Inicio => "iconos/house.svg",
            Icono::Buscar => "iconos/search.svg",
            Icono::Explorar => "iconos/compass.svg",
            Icono::Biblioteca => "iconos/library.svg",
            Icono::Minimizar => "iconos/minus.svg",
            Icono::Maximizar => "iconos/square.svg",
            Icono::Restaurar => "iconos/copy.svg",
            Icono::Cerrar => "iconos/x.svg",
        }
    }

    /// Dibuja el ícono con un tamaño (en píxeles) y un color.
    /// Devuelve el SVG tal cual, para poder seguir dándole estilo (hover, etc.).
    pub fn dibujar(self, tamano: f32, color: Rgba) -> Svg {
        svg()
            .path(self.ruta())
            .size(px(tamano))
            .flex_none()
            .text_color(color)
    }
}

// ---- Archivos metidos en el ejecutable ---------------------------------------

const ARCHIVOS: &[(&str, &[u8])] = &[
    (
        "iconos/play.svg",
        include_bytes!("../assets/iconos/play.svg"),
    ),
    (
        "iconos/pause.svg",
        include_bytes!("../assets/iconos/pause.svg"),
    ),
    (
        "iconos/skip-back.svg",
        include_bytes!("../assets/iconos/skip-back.svg"),
    ),
    (
        "iconos/skip-forward.svg",
        include_bytes!("../assets/iconos/skip-forward.svg"),
    ),
    (
        "iconos/sparkles.svg",
        include_bytes!("../assets/iconos/sparkles.svg"),
    ),
    (
        "iconos/rotate-ccw.svg",
        include_bytes!("../assets/iconos/rotate-ccw.svg"),
    ),
    (
        "iconos/rotate-cw.svg",
        include_bytes!("../assets/iconos/rotate-cw.svg"),
    ),
    (
        "iconos/picture-in-picture-2.svg",
        include_bytes!("../assets/iconos/picture-in-picture-2.svg"),
    ),
    (
        "iconos/heart.svg",
        include_bytes!("../assets/iconos/heart.svg"),
    ),
    (
        "iconos/heart-lleno.svg",
        include_bytes!("../assets/iconos/heart-lleno.svg"),
    ),
    (
        "iconos/list-plus.svg",
        include_bytes!("../assets/iconos/list-plus.svg"),
    ),
    (
        "iconos/pencil.svg",
        include_bytes!("../assets/iconos/pencil.svg"),
    ),
    (
        "iconos/trash-2.svg",
        include_bytes!("../assets/iconos/trash-2.svg"),
    ),
    (
        "iconos/plus.svg",
        include_bytes!("../assets/iconos/plus.svg"),
    ),
    (
        "iconos/grip-vertical.svg",
        include_bytes!("../assets/iconos/grip-vertical.svg"),
    ),
    (
        "iconos/shuffle.svg",
        include_bytes!("../assets/iconos/shuffle.svg"),
    ),
    (
        "iconos/radio.svg",
        include_bytes!("../assets/iconos/radio.svg"),
    ),
    (
        "iconos/chevron-left.svg",
        include_bytes!("../assets/iconos/chevron-left.svg"),
    ),
    (
        "iconos/chevron-right.svg",
        include_bytes!("../assets/iconos/chevron-right.svg"),
    ),
    (
        "iconos/refresh-cw.svg",
        include_bytes!("../assets/iconos/refresh-cw.svg"),
    ),
    (
        "iconos/menu.svg",
        include_bytes!("../assets/iconos/menu.svg"),
    ),
    (
        "iconos/settings.svg",
        include_bytes!("../assets/iconos/settings.svg"),
    ),
    (
        "iconos/circle-user-round.svg",
        include_bytes!("../assets/iconos/circle-user-round.svg"),
    ),
    (
        "iconos/ellipsis-vertical.svg",
        include_bytes!("../assets/iconos/ellipsis-vertical.svg"),
    ),
    (
        "iconos/list-start.svg",
        include_bytes!("../assets/iconos/list-start.svg"),
    ),
    (
        "iconos/list-end.svg",
        include_bytes!("../assets/iconos/list-end.svg"),
    ),
    (
        "iconos/palette.svg",
        include_bytes!("../assets/iconos/palette.svg"),
    ),
    (
        "iconos/paintbrush.svg",
        include_bytes!("../assets/iconos/paintbrush.svg"),
    ),
    (
        "iconos/repeat.svg",
        include_bytes!("../assets/iconos/repeat.svg"),
    ),
    (
        "iconos/repeat-1.svg",
        include_bytes!("../assets/iconos/repeat-1.svg"),
    ),
    (
        "iconos/sliders-horizontal.svg",
        include_bytes!("../assets/iconos/sliders-horizontal.svg"),
    ),
    (
        "iconos/moon.svg",
        include_bytes!("../assets/iconos/moon.svg"),
    ),
    (
        "iconos/volume-2.svg",
        include_bytes!("../assets/iconos/volume-2.svg"),
    ),
    (
        "iconos/house.svg",
        include_bytes!("../assets/iconos/house.svg"),
    ),
    (
        "iconos/search.svg",
        include_bytes!("../assets/iconos/search.svg"),
    ),
    (
        "iconos/compass.svg",
        include_bytes!("../assets/iconos/compass.svg"),
    ),
    (
        "iconos/library.svg",
        include_bytes!("../assets/iconos/library.svg"),
    ),
    (
        "iconos/minus.svg",
        include_bytes!("../assets/iconos/minus.svg"),
    ),
    (
        "iconos/square.svg",
        include_bytes!("../assets/iconos/square.svg"),
    ),
    (
        "iconos/copy.svg",
        include_bytes!("../assets/iconos/copy.svg"),
    ),
    ("iconos/x.svg", include_bytes!("../assets/iconos/x.svg")),
];

/// Le entrega a GPUI los archivos que pide por su ruta
pub struct Recursos;

impl AssetSource for Recursos {
    fn load(&self, ruta: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let archivo = ARCHIVOS
            .iter()
            .find(|(nombre, _)| *nombre == ruta)
            .map(|(_, datos)| Cow::Borrowed(*datos));

        Ok(archivo)
    }

    fn list(&self, carpeta: &str) -> anyhow::Result<Vec<SharedString>> {
        let nombres = ARCHIVOS
            .iter()
            .filter(|(nombre, _)| nombre.starts_with(carpeta))
            .map(|(nombre, _)| SharedString::from(*nombre))
            .collect();

        Ok(nombres)
    }
}
