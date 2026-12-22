// El panel de ajustes: grande, encima de la app, con las secciones agrupadas a la
// izquierda (Escucha, Aspecto, Cuentas, Aplicación) y la de ahora a la derecha. Arriba
// de las secciones, una caja para buscar entre todos los ajustes (ver
// vistas/ajustes.rs). Se cierra con la ✕, con Esc o con un clic afuera.

use gpui::Context;

use crate::iconos::Icono;

use super::Yourust;

/// Una sección del panel de ajustes
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SeccionAjustes {
    Reproduccion,
    Ecualizador,
    Temporizador,
    Temas,
    Apariencia,
    /// La lista de fuentes: se abre desde Apariencia (no está en la lista de la
    /// izquierda)
    Fuentes,
    Cuenta,
    General,
}

impl SeccionAjustes {
    /// Las secciones bajo el nombre de su grupo, como van a la izquierda
    pub const GRUPOS: [(&'static str, &'static [SeccionAjustes]); 4] = [
        (
            "Escucha",
            &[
                SeccionAjustes::Reproduccion,
                SeccionAjustes::Ecualizador,
                SeccionAjustes::Temporizador,
            ],
        ),
        (
            "Aspecto",
            &[
                SeccionAjustes::Temas,
                SeccionAjustes::Apariencia,
            ],
        ),
        ("Cuentas", &[SeccionAjustes::Cuenta]),
        ("Aplicación", &[SeccionAjustes::General]),
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            SeccionAjustes::Reproduccion => "Reproducción",
            SeccionAjustes::Ecualizador => "Ecualizador",
            SeccionAjustes::Temporizador => "Temporizador",
            SeccionAjustes::Temas => "Temas",
            SeccionAjustes::Apariencia => "Apariencia",
            SeccionAjustes::Fuentes => "Fuente",
            SeccionAjustes::Cuenta => "Cuenta",
            SeccionAjustes::General => "General",
        }
    }

    pub fn icono(self) -> Icono {
        match self {
            SeccionAjustes::Reproduccion => Icono::Play,
            SeccionAjustes::Ecualizador => Icono::Opciones,
            SeccionAjustes::Temporizador => Icono::Dormir,
            SeccionAjustes::Temas => Icono::Paleta,
            SeccionAjustes::Apariencia | SeccionAjustes::Fuentes => Icono::Pincel,
            SeccionAjustes::Cuenta => Icono::Cuenta,
            SeccionAjustes::General => Icono::Ajustes,
        }
    }

    /// Una explicación corta, debajo del título de la sección
    pub fn detalle(self) -> &'static str {
        match self {
            SeccionAjustes::Reproduccion => "Cómo suena y cómo sigue la música.",
            SeccionAjustes::Ecualizador => "Bajos, medios y agudos, con presets o a mano.",
            SeccionAjustes::Temporizador => "Para dormirse escuchando música.",
            SeccionAjustes::Temas => {
                "Cada tema cambia los colores, el fondo, la letra y la barra del reproductor."
            }
            SeccionAjustes::Apariencia => "El tamaño de todo, la letra y la fuente.",
            SeccionAjustes::Fuentes => "La fuente de toda la app, encima de la del tema.",
            SeccionAjustes::Cuenta => "Tu cuenta de YouTube Music.",
            SeccionAjustes::General => "La ventana y el inicio de sesión.",
        }
    }

    /// La sección de la que cuelga (para la ruta de arriba y la lista de la izquierda)
    pub fn madre(self) -> Option<SeccionAjustes> {
        match self {
            SeccionAjustes::Fuentes => Some(SeccionAjustes::Apariencia),
            _ => None,
        }
    }
}

impl Yourust {
    /// Abre el panel en una sección (o cambia a ella, si ya está abierto)
    pub fn abrir_ajustes(&mut self, seccion: SeccionAjustes, cx: &mut Context<Self>) {
        self.ajustes = Some(seccion);
        self.menu_cuenta = false;
        cx.notify();
    }

    /// Cierra el panel (y deja la búsqueda vacía para la próxima vez)
    pub fn cerrar_ajustes(&mut self, cx: &mut Context<Self>) {
        self.ajustes = None;
        self.caja_ajustes
            .update(cx, |caja, cx| caja.poner_texto("", cx));
        cx.notify();
    }

    /// Esc: cierra lo que esté abierto encima, de a uno (un menú, la ventanita de las
    /// playlists o el panel de ajustes)
    pub fn cerrar_lo_de_encima(&mut self, cx: &mut Context<Self>) {
        if self
            .menu_cancion
            .is_some()
        {
            self.cerrar_menu_cancion(cx);
        } else if self.menu_cuenta {
            self.menu_cuenta = false;
            cx.notify();
        } else if self
            .dialogo
            .is_some()
        {
            self.cerrar_dialogo(cx);
        } else if self
            .ajustes
            .is_some()
        {
            self.cerrar_ajustes(cx);
        }
    }
}
