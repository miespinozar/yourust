// Lo que hace cada opción del menú ⋮ de una canción (ver vistas/menu_cancion.rs).
// Todas cierran el menú.
//
// - Tocar a continuación: queda justo después de la que suena. Con el aleatorio,
//   también en el orden de antes (después de la que suena), para que al apagarlo siga
//   en su lugar.
// - Agregar a la cola: al final (con el aleatorio, también al final del orden de antes).
// - Con la cola vacía, las dos la hacen sonar.
// - Iniciar radio: suena ella y sigue con su radio, como un clic en una canción suelta.

use gpui::{Context, Pixels, Point};

use crate::cancion::Cancion;
use crate::cola::Cola;

use super::Yourust;

impl Yourust {
    /// El ⋮: abre el menú de `cancion` donde se hizo clic
    pub fn abrir_menu_cancion(
        &mut self,
        donde: Point<Pixels>,
        cancion: &Cancion,
        cx: &mut Context<Self>,
    ) {
        self.menu_cancion = Some((donde, cancion.clone()));
        cx.notify();
    }

    pub fn cerrar_menu_cancion(&mut self, cx: &mut Context<Self>) {
        self.menu_cancion = None;
        cx.notify();
    }

    /// Saca la canción del menú y lo cierra
    fn tomar_la_del_menu(&mut self, cx: &mut Context<Self>) -> Option<Cancion> {
        let cancion = self
            .menu_cancion
            .take()
            .map(|(_, cancion)| cancion);
        cx.notify();
        cancion
    }

    /// "Tocar a continuación"
    pub fn tocar_a_continuacion(&mut self, cx: &mut Context<Self>) {
        let Some(cancion) = self.tomar_la_del_menu(cx) else {
            return;
        };
        if self
            .cola
            .canciones
            .is_empty()
        {
            self.tocar_cola(Cola::de_una(cancion), cx);
            return;
        }
        // En el orden de antes del aleatorio: después de la que suena
        if let (Some(original), Some(actual)) = (
            &mut self.orden_original,
            self.cola
                .actual(),
        ) {
            let lugar = original
                .iter()
                .position(|otra| otra == actual)
                .map_or(original.len(), |lugar| lugar + 1);
            original.insert(lugar, cancion.clone());
        }
        let despues = self
            .cola
            .actual
            + 1;
        self.cola
            .canciones
            .insert(despues, cancion);
        self.preparar_siguiente();
        self.pedir_portadas(cx);
    }

    /// "Agregar a la cola": al final
    pub fn agregar_a_la_cola(&mut self, cx: &mut Context<Self>) {
        let Some(cancion) = self.tomar_la_del_menu(cx) else {
            return;
        };
        if self
            .cola
            .canciones
            .is_empty()
        {
            self.tocar_cola(Cola::de_una(cancion), cx);
            return;
        }
        self.sumar_al_final(vec![cancion]);
        // Si la que suena era la última, ahora hay siguiente
        self.preparar_siguiente();
        self.pedir_portadas(cx);
    }

    /// "Iniciar radio": suena ella y después canciones parecidas
    pub fn radio_desde_el_menu(&mut self, cx: &mut Context<Self>) {
        let Some(cancion) = self.tomar_la_del_menu(cx) else {
            return;
        };
        self.tocar_cola(Cola::de_una(cancion), cx);
        self.pedir_radio(cx);
    }

    /// "Ir al artista"
    pub fn artista_desde_el_menu(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self
            .tomar_la_del_menu(cx)
            .and_then(|cancion| cancion.artista_id)
        else {
            return;
        };
        self.abrir_artista(&id, cx);
    }

    /// "Agregar a playlist": la ventanita de siempre
    pub fn playlist_desde_el_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(cancion) = self.tomar_la_del_menu(cx) {
            self.abrir_agregar(&cancion, cx);
        }
    }
}
