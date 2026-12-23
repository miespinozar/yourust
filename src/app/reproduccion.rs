// Cómo sigue la música en la app: aleatorio, repetir, el temporizador para dormir y
// saltar el silencio del final.
//
// - Aleatorio es un modo: mientras está prendido, cada cola nueva se mezcla (la canción
//   elegida queda primera). Al apagarlo vuelve el orden de antes, desde la que suena.
// - El aleatorio inteligente (un ajuste, como en YouTube Music): al mezclar se pide la
//   radio de la que suena, y entre las que vienen se mete una parecida cada tres (ver
//   `Cola::meter_parecidas`). Al apagar el aleatorio, o el inteligente, se van.
// - El botón "Aleatorio" de una playlist, del historial o de la cola: prende el
//   aleatorio y toca la lista revuelta desde una al azar. Queda prendido hasta apagarlo.
// - Aleatorio con repetir todas: al llegar a la última, la cola se revuelve de nuevo
//   (la que suena queda primera), así cada vuelta sale en otro orden.
// - Autoplay (un ajuste, prendido de fábrica, como en YouTube Music): con repetir
//   apagado, cuando empieza la última de la cola se pide la radio de ella y se suma al
//   final (sin las que ya están). Así la cola no se acaba y la siguiente queda lista
//   sin pausa. Una canción suelta ya sigue con su radio, y los podcasts no siguen.
// - Repetir (no / todas / una) lo pregunta la cola cada vez que hace falta saber qué
//   viene después (ver cola.rs).
// - Cada vez que cambia lo que viene después, se le avisa al motor: así la canción que
//   tenía encolada para el gapless se cambia por la nueva (ver `preparar_siguiente`).
// - Repetir de A a B: el tramo marcado en la barra de progreso (ver tramo.rs). Cada vez
//   que la app mira el audio, si llegó al fin del tramo vuelve a su inicio.
// - Repetir, aleatorio y saltar silencios se guardan (ver ajustes.rs).

use std::collections::HashSet;
use std::time::Duration;

use gpui::{Context, Pixels, Point};

use crate::ajustes::Ajustes;
use crate::audio::Fase;
use crate::azar::Azar;
use crate::cancion::Cancion;
use crate::cola::{Cola, Repetir};
use crate::ecualizador::MAX_DB;
use crate::innertube;
use crate::tema;
use crate::tramo::{self, Tramo};

use super::{SeccionAjustes, Yourust, en_segundo_plano, texto_del_error};

impl Yourust {
    /// Pone una cola nueva. Con el aleatorio prendido, se mezcla (la elegida primera) y,
    /// si es inteligente, se piden las parecidas.
    pub(super) fn cambiar_cola(&mut self, cola: Cola, cx: &mut Context<Self>) {
        self.cola = cola;
        self.orden_original = None;
        if self.aleatorio {
            self.orden_original = Some(
                self.cola
                    .mezclar(&mut Azar::del_reloj()),
            );
            self.pedir_parecidas(cx);
        }
    }

    /// Pone una cola nueva y hace sonar la elegida: lo que pasa con cada clic en una
    /// canción de una lista (una playlist, un álbum, el historial, un episodio…)
    pub(super) fn tocar_cola(&mut self, cola: Cola, cx: &mut Context<Self>) {
        self.cambiar_cola(cola, cx);
        self.aviso = None;
        self.tocar_actual();
        self.pedir_portadas(cx);
        cx.notify();
    }

    /// Agrega canciones al final de la cola (el resto de una playlist, la radio). Con el
    /// aleatorio, llegan mezcladas entre ellas y también quedan en el orden de antes.
    pub(super) fn sumar_al_final(&mut self, mut canciones: Vec<Cancion>) {
        // Si alguna ya estaba metida como parecida, ahora es de la lista
        self.cola
            .llegan_de_la_lista(&canciones);
        if let Some(original) = &mut self.orden_original {
            original.extend(
                canciones
                    .iter()
                    .cloned(),
            );
            Azar::del_reloj().barajar(&mut canciones);
        }
        self.cola
            .canciones
            .extend(canciones);
    }

    /// El botón "Aleatorio" de una cabecera: prende el aleatorio (si estaba apagado) y
    /// toca `cola` revuelta, empezando por una al azar
    pub(super) fn tocar_en_aleatorio(&mut self, mut cola: Cola, cx: &mut Context<Self>) {
        let total = cola
            .canciones
            .len();
        if total == 0 {
            return;
        }
        cola.actual = Azar::del_reloj().menor_que(total);
        if !self.aleatorio {
            self.aleatorio = true;
            self.guardar_ajustes();
        }
        // Con el aleatorio prendido, `cambiar_cola` la revuelve (la elegida primera)
        self.tocar_cola(cola, cx);
    }

    /// El botón "Aleatorio" de la cola (un álbum, una lista): la misma cola, en el
    /// orden de la lista y sin las parecidas, tocada revuelta desde una al azar
    pub fn revolver_la_cola(&mut self, cx: &mut Context<Self>) {
        // Las parecidas solo existen con el aleatorio prendido, y entonces está el orden
        // de antes, que no las tiene
        let canciones = match &self.orden_original {
            Some(original) => original.clone(),
            None => self
                .cola
                .canciones
                .clone(),
        };
        let cola = Cola {
            tipo: self
                .cola
                .tipo
                .clone(),
            titulo: self
                .cola
                .titulo
                .clone(),
            canciones,
            ..Cola::default()
        };
        self.tocar_en_aleatorio(cola, cx);
    }

    /// Con aleatorio y repetir todas, cuando suena la última de la cola: se revuelve de
    /// nuevo (la que suena queda primera), para que la vuelta siguiente salga en otro
    /// orden. Las parecidas se van y se piden otras. `true` si la revolvió.
    pub(super) fn revolver_al_dar_la_vuelta(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.aleatorio
            || self.repetir != Repetir::Todas
            || !self
                .cola
                .va_en_la_ultima()
        {
            return false;
        }
        self.cola
            .sacar_parecidas();
        // El orden de antes (`orden_original`) se queda: es el de la lista
        let _ = self
            .cola
            .mezclar(&mut Azar::del_reloj());
        self.pedir_parecidas(cx);
        self.preparar_siguiente();
        true
    }

    // ---- Autoplay ----

    /// Si suena la última de la cola y toca seguir con su radio, la pide (una vez por
    /// canción). Corre cada vez que la app mira el audio.
    pub(super) fn seguir_con_autoplay(&mut self, cx: &mut Context<Self>) {
        let es_podcast = self
            .cola
            .tipo
            .as_deref()
            == Some("Podcast");
        let toca = self.autoplay
            && self.repetir == Repetir::No
            && !self.parar_al_terminar
            && !es_podcast
            && self
                .cola
                .cancion_suelta()
                .is_none()
            && self
                .cola
                .actual
                + 1
                == self
                    .cola
                    .canciones
                    .len();
        if !toca {
            return;
        }
        let Some(video_id) = self
            .cola
            .actual()
            .and_then(Cancion::video_id)
            .map(str::to_owned)
        else {
            return;
        };
        if self
            .autoplay_pedido
            .as_deref()
            == Some(video_id.as_str())
        {
            return;
        }
        self.autoplay_pedido = Some(video_id.clone());
        log::info!("autoplay: se acaba la cola, pidiendo la radio de {video_id}");

        en_segundo_plano(
            cx,
            {
                let video_id = video_id.clone();
                async move { innertube::radio(&video_id).map_err(texto_del_error) }
            },
            move |app, resultado, cx| app.llego_el_autoplay(&video_id, resultado, cx),
        )
        .detach();
    }

    /// Llegó la radio que pidió el autoplay: se suma si la cola sigue terminando en esa
    /// canción, sin las que ya están en ella
    fn llego_el_autoplay(
        &mut self,
        video_id: &str,
        resultado: Result<Vec<Cancion>, String>,
        cx: &mut Context<Self>,
    ) {
        let al_llegar = std::mem::take(&mut self.autoplay_al_llegar);
        let sigue_terminando_en_esa = self
            .cola
            .canciones
            .last()
            .and_then(Cancion::video_id)
            == Some(video_id);
        if !sigue_terminando_en_esa || !self.autoplay {
            return;
        }
        let canciones = match resultado {
            Ok(canciones) => canciones,
            Err(error) => {
                log::warn!("autoplay: no se pudo traer la radio de {video_id}: {error}");
                return;
            }
        };
        let ya_estan: HashSet<&str> = self
            .cola
            .canciones
            .iter()
            .filter_map(Cancion::video_id)
            .collect();
        let nuevas: Vec<Cancion> = canciones
            .into_iter()
            .filter(|cancion| {
                cancion
                    .video_id()
                    .is_none_or(|id| !ya_estan.contains(id))
            })
            .collect();
        log::info!("autoplay: {} canciones más", nuevas.len());
        if nuevas.is_empty() {
            return;
        }
        self.sumar_al_final(nuevas);
        // Si la cola ya se había acabado (y nada suena), sigue con la primera que llegó
        let detenido = self
            .audio
            .estado
            .fase()
            == Fase::Detenido;
        if al_llegar
            && detenido
            && self
                .cola
                .avanzar(self.repetir)
        {
            self.tocar_actual();
        } else {
            self.preparar_siguiente();
        }
        self.pedir_portadas(cx);
        cx.notify();
    }

    /// El interruptor del autoplay (en Ajustes › Reproducción)
    pub fn alternar_autoplay(&mut self, cx: &mut Context<Self>) {
        self.autoplay = !self.autoplay;
        self.autoplay_al_llegar = false;
        if self.autoplay {
            // Que vuelva a mirar la que suena, aunque ya se hubiera pedido
            self.autoplay_pedido = None;
        }
        self.guardar_ajustes();
        cx.notify();
    }

    // ---- Los botones ----

    /// El botón de aleatorio
    pub fn alternar_aleatorio(&mut self, cx: &mut Context<Self>) {
        self.aleatorio = !self.aleatorio;
        if self.aleatorio {
            self.orden_original = Some(
                self.cola
                    .mezclar(&mut Azar::del_reloj()),
            );
            self.pedir_parecidas(cx);
        } else {
            self.cola
                .sacar_parecidas();
            if let Some(original) = self
                .orden_original
                .take()
            {
                self.cola
                    .desmezclar(original);
            }
        }
        self.preparar_siguiente();
        self.guardar_ajustes();
        cx.notify();
    }

    /// El interruptor del aleatorio inteligente (en Ajustes › Reproducción)
    pub fn alternar_aleatorio_inteligente(&mut self, cx: &mut Context<Self>) {
        self.aleatorio_inteligente = !self.aleatorio_inteligente;
        if self.aleatorio_inteligente {
            self.pedir_parecidas(cx);
        } else {
            self.parecidas_pedidas = None;
            self.cola
                .sacar_parecidas();
            self.preparar_siguiente();
        }
        self.guardar_ajustes();
        cx.notify();
    }

    /// Con el aleatorio inteligente, pide la radio de la que suena y, cuando llega, mete
    /// las parecidas entre las que vienen. Si mientras tanto cambió la cola o se apagó
    /// el aleatorio, la radio que llega tarde se ignora. Una canción suelta no: esa ya
    /// sigue con su radio entera.
    fn pedir_parecidas(&mut self, cx: &mut Context<Self>) {
        if !self.aleatorio
            || !self.aleatorio_inteligente
            || self
                .cola
                .cancion_suelta()
                .is_some()
        {
            return;
        }
        let Some(video_id) = self
            .cola
            .actual()
            .and_then(Cancion::video_id)
            .map(str::to_owned)
        else {
            return;
        };
        self.parecidas_pedidas = Some(video_id.clone());

        en_segundo_plano(
            cx,
            {
                let video_id = video_id.clone();
                async move { innertube::radio(&video_id).map_err(texto_del_error) }
            },
            move |app, resultado, cx| {
                if app
                    .parecidas_pedidas
                    .as_deref()
                    != Some(video_id.as_str())
                {
                    return;
                }
                app.parecidas_pedidas = None;
                let sigue_igual = app.aleatorio
                    && app.aleatorio_inteligente
                    && app
                        .cola
                        .actual()
                        .and_then(Cancion::video_id)
                        == Some(video_id.as_str());
                if !sigue_igual {
                    return;
                }
                match resultado {
                    Ok(parecidas) => {
                        log::info!(
                            "aleatorio inteligente: {} parecidas a {video_id}",
                            parecidas.len()
                        );
                        app.cola
                            .meter_parecidas(parecidas);
                        app.preparar_siguiente();
                        app.pedir_portadas(cx);
                        cx.notify();
                    }
                    Err(error) => {
                        log::warn!("no se pudieron traer las parecidas a {video_id}: {error}")
                    }
                }
            },
        )
        .detach();
    }

    /// El botón de repetir: no → todas → una → no
    pub fn alternar_repetir(&mut self, cx: &mut Context<Self>) {
        let repetir = self
            .repetir
            .que_sigue();
        self.poner_repetir(repetir, cx);
    }

    /// Repetir de una forma en particular (desde el widget del panel)
    pub fn poner_repetir(&mut self, repetir: Repetir, cx: &mut Context<Self>) {
        if repetir == self.repetir {
            return;
        }
        self.repetir = repetir;
        self.preparar_siguiente();
        self.guardar_ajustes();
        cx.notify();
    }

    /// Prende o apaga saltar el silencio del final de las canciones
    pub fn alternar_saltar_silencios(&mut self, cx: &mut Context<Self>) {
        let saltar = !self
            .audio
            .estado
            .saltar_silencios();
        self.audio
            .saltar_silencios(saltar);
        self.guardar_ajustes();
        cx.notify();
    }

    /// Abre el panel de ajustes en Reproducción (el botón del reproductor y "Ajustes"
    /// de la barra lateral)
    pub fn abrir_opciones(&mut self, cx: &mut Context<Self>) {
        self.abrir_ajustes(SeccionAjustes::Reproduccion, cx);
    }

    // ---- Repetir de A a B ----

    /// El tramo de la canción que suena, si tiene uno
    pub fn tramo_actual(&self) -> Option<&Tramo> {
        let origen = &self
            .cola
            .actual()?
            .origen;
        self.tramo
            .as_ref()
            .filter(|tramo| &tramo.origen == origen)
    }

    /// Dónde empieza y termina el tramo, de 0.0 a 1.0 de la canción, para pintarlo en
    /// la barra de progreso. Sin fin (solo se marcó el inicio), el fin va vacío.
    pub fn marcas_del_tramo(&self) -> Option<(f32, Option<f32>)> {
        let tramo = self.tramo_actual()?;
        let duracion = self
            .audio
            .estado
            .duracion();
        if duracion.is_zero() {
            return None;
        }
        let fraccion = |en: Duration| (en.as_secs_f32() / duracion.as_secs_f32()).clamp(0.0, 1.0);
        Some((
            fraccion(tramo.desde),
            tramo
                .fin(self.tope_del_tramo())
                .map(fraccion),
        ))
    }

    /// Lo más tarde que puede terminar el tramo en la canción que suena (ver `tramo::tope`)
    fn tope_del_tramo(&self) -> Duration {
        let estado = &self
            .audio
            .estado;
        tramo::tope(
            estado.duracion(),
            estado.crossfade(),
            estado
                .velocidad
                .velocidad(),
        )
    }

    /// Clic derecho en la barra de progreso, en `fraccion` de la canción: abre el menú
    pub fn abrir_menu_tramo(
        &mut self,
        donde: Point<Pixels>,
        fraccion: f32,
        cx: &mut Context<Self>,
    ) {
        let estado = &self
            .audio
            .estado;
        let duracion = estado.duracion();
        if !estado.se_puede_adelantar() {
            return;
        }
        self.menu_tramo = Some((donde, duracion.mul_f32(fraccion)));
        cx.notify();
    }

    pub fn cerrar_menu_tramo(&mut self, cx: &mut Context<Self>) {
        self.menu_tramo = None;
        cx.notify();
    }

    /// El tramo de la que suena para marcarlo: el que tiene, o uno nuevo
    fn tramo_para_marcar(&mut self) -> Option<&mut Tramo> {
        let origen = self
            .cola
            .actual()?
            .origen
            .clone();
        if self
            .tramo_actual()
            .is_none()
        {
            self.tramo = Some(Tramo::de(origen));
        }
        self.tramo
            .as_mut()
    }

    /// "Repetir desde aquí": el tramo empieza donde se hizo clic, y suena desde ahí
    pub fn repetir_desde(&mut self, cx: &mut Context<Self>) {
        let Some((_, en)) = self
            .menu_tramo
            .take()
        else {
            return;
        };
        if let Some(tramo) = self.tramo_para_marcar() {
            tramo.empezar_en(en);
            let desde = tramo.desde;
            self.audio
                .adelantar(desde);
        }
        cx.notify();
    }

    /// "Repetir hasta aquí": el tramo termina donde se hizo clic. Si ya va pasado,
    /// vuelve altiro al inicio.
    pub fn repetir_hasta(&mut self, cx: &mut Context<Self>) {
        let Some((_, en)) = self
            .menu_tramo
            .take()
        else {
            return;
        };
        // Sin pasarse de donde ya no se alcanza a volver (el crossfade, el final)
        let en = en.min(self.tope_del_tramo());
        if let Some(tramo) = self.tramo_para_marcar() {
            tramo.terminar_en(en);
        }
        self.seguir_tramo();
        cx.notify();
    }

    /// "Dejar de repetir"
    pub fn dejar_de_repetir(&mut self, cx: &mut Context<Self>) {
        self.menu_tramo = None;
        self.tramo = None;
        cx.notify();
    }

    /// Si la que suena llegó al fin de su tramo, vuelve al inicio. Devuelve cuánto
    /// falta (de reloj) para el fin, para volver a mirar justo a tiempo. Si suena otra
    /// canción, el tramo era de la anterior y se borra.
    pub(super) fn seguir_tramo(&mut self) -> Option<Duration> {
        if self
            .tramo
            .is_some()
            && self
                .tramo_actual()
                .is_none()
        {
            self.tramo = None;
            self.menu_tramo = None;
        }
        let tramo = self.tramo_actual()?;
        let estado = &self
            .audio
            .estado;
        if estado.fase() != Fase::Sonando {
            return None;
        }
        let tope = self.tope_del_tramo();
        let posicion = estado.posicion();
        if let Some(desde) = tramo.volver_desde(posicion, tope) {
            self.audio
                .adelantar(desde);
            return None;
        }
        let fin = tramo.fin(tope)?;
        let velocidad = estado
            .velocidad
            .velocidad()
            .max(0.1);
        Some(
            fin.saturating_sub(posicion)
                .div_f32(velocidad),
        )
    }

    // ---- El temporizador para dormir ----

    /// Pausa dentro de `en` (bajando el volumen el último minuto). `None` lo apaga, y
    /// también apaga "al terminar esta canción".
    pub fn poner_temporizador(&mut self, en: Option<Duration>, cx: &mut Context<Self>) {
        self.audio
            .dormir(en);
        if self.parar_al_terminar {
            self.parar_al_terminar = false;
            self.preparar_siguiente();
        }
        self.dialogo = None;
        cx.notify();
    }

    /// Para cuando termine la canción que suena (y apaga el temporizador por minutos)
    pub fn parar_al_terminar_esta(&mut self, cx: &mut Context<Self>) {
        self.audio
            .dormir(None);
        self.parar_al_terminar = true;
        self.preparar_siguiente();
        self.dialogo = None;
        cx.notify();
    }

    /// Si hay un temporizador puesto (por minutos o al terminar la canción)
    pub fn hay_temporizador(&self) -> bool {
        self.parar_al_terminar
            || self
                .audio
                .estado
                .dormir_en()
                .is_some()
    }

    // ---- Qué viene después ----

    /// Le avisa al motor cuál va después de la que suena (o que no hay ninguna), para
    /// que la deje lista y encolada. Si no hay nada sonando no hace nada: lo preparado
    /// es la que va a sonar al darle play, y no hay que pisarla.
    pub(super) fn preparar_siguiente(&self) {
        let algo_suena = self
            .audio
            .estado
            .fase()
            != Fase::Detenido;
        if algo_suena {
            self.mandar_siguiente();
        }
    }

    /// Le dice al motor cuál va después, sin mirar si algo suena (justo después de
    /// mandar a tocar una)
    pub(super) fn mandar_siguiente(&self) {
        let siguiente = (!self.parar_al_terminar)
            .then(|| {
                self.cola
                    .siguiente(self.repetir)
            })
            .flatten();
        match siguiente {
            Some(cancion) => self
                .audio
                .preparar(&cancion.origen),
            None => self
                .audio
                .olvidar_siguiente(),
        }
    }

    /// La canción terminó sola (sin una encolada detrás): suena la que sigue según
    /// repetir. Si había que parar al terminar, la cola avanza pero queda detenida.
    pub(super) fn termino_sola(&mut self, cx: &mut Context<Self>) {
        if self.parar_al_terminar {
            self.parar_al_terminar = false;
            log::info!("temporizador: paró al terminar la canción");
            if self
                .cola
                .avanzar(self.repetir)
            {
                self.preparar_actual();
            }
            cx.notify();
            return;
        }
        if self
            .cola
            .avanzar(self.repetir)
        {
            self.tocar_actual();
            cx.notify();
        } else if self.autoplay
            && self
                .autoplay_pedido
                .is_some()
            && self
                .autoplay_pedido
                .as_deref()
                == self
                    .cola
                    .actual()
                    .and_then(Cancion::video_id)
        {
            // Se acabó la cola antes de que llegara la radio del autoplay: sigue cuando
            // llegue
            self.autoplay_al_llegar = true;
        }
    }

    // ---- Guardar ----

    pub(super) fn guardar_ajustes(&self) {
        let velocidad = &self
            .audio
            .estado
            .velocidad;
        Ajustes {
            repetir: self.repetir,
            aleatorio: self.aleatorio,
            aleatorio_inteligente: self.aleatorio_inteligente,
            autoplay: self.autoplay,
            saltar_silencios: self
                .audio
                .estado
                .saltar_silencios(),
            velocidad: velocidad.velocidad(),
            mantener_tono: velocidad.mantiene_tono(),
            semitonos: velocidad.semitonos(),
            crossfade_s: self
                .audio
                .estado
                .crossfade()
                .as_secs() as u32,
            ecualizador: self
                .audio
                .estado
                .ecualizador
                .barras(),
            tema: tema::tema().clave,
            acento_propio: tema::acento_propio(),
            fuente: tema::fuente_elegida(),
            efecto_letra: tema::efecto_elegido().map(|efecto| {
                efecto
                    .clave()
                    .to_owned()
            }),
            zoom: tema::zoom(),
            vidrio: tema::vidrio(),
            mica: tema::mica(),
            modo: tema::modo(),
            cerrar_a_la_bandeja: self.cerrar_a_la_bandeja,
            barra_lateral_chica: self.barra_lateral_chica,
        }
        .guardar();
    }

    /// Cambia el tema de la app (y del mini reproductor, que también se redibuja)
    pub fn poner_tema(&mut self, clave: &str, cx: &mut Context<Self>) {
        tema::poner_tema(clave);
        self.guardar_ajustes();
        cx.refresh_windows();
    }

    /// Un acento propio encima del tema (`None`: vuelve el del tema)
    pub fn poner_acento(&mut self, color: Option<u32>, cx: &mut Context<Self>) {
        tema::poner_acento_propio(color);
        self.guardar_ajustes();
        cx.refresh_windows();
    }

    /// Una fuente encima del tema (`None`: la del tema)
    pub fn poner_fuente(&mut self, fuente: Option<String>, cx: &mut Context<Self>) {
        tema::poner_fuente_propia(fuente);
        self.guardar_ajustes();
        cx.refresh_windows();
    }

    /// Un efecto de la letra encima del tema (`None`: el del tema)
    pub fn poner_efecto_letra(
        &mut self,
        efecto: Option<tema::EfectoLetra>,
        cx: &mut Context<Self>,
    ) {
        tema::poner_efecto_propio(efecto);
        self.guardar_ajustes();
        cx.notify();
    }

    /// El zoom de toda la app
    pub fn poner_zoom(&mut self, porcentaje: u32, cx: &mut Context<Self>) {
        tema::poner_zoom(porcentaje);
        self.guardar_ajustes();
        cx.refresh_windows();
    }

    /// El fondo de la ventana: vidrio (con cuánta transparencia) o sólido (`None`). Las
    /// ventanas se lo piden a KWin al redibujarse (ver `marco::envolver`).
    pub fn poner_vidrio(&mut self, vidrio: Option<tema::Vidrio>, cx: &mut Context<Self>) {
        tema::poner_vidrio(vidrio);
        tema::poner_mica(None);
        self.guardar_ajustes();
        cx.refresh_windows();
    }

    /// El fondo con Mica, en Windows 11 (va en vez del vidrio)
    pub fn poner_mica(&mut self, mica: tema::Mica, cx: &mut Context<Self>) {
        tema::poner_vidrio(None);
        tema::poner_mica(Some(mica));
        self.guardar_ajustes();
        cx.refresh_windows();
    }

    /// Claro, oscuro o como el sistema, para cualquier tema
    pub fn poner_modo(&mut self, modo: tema::Modo, cx: &mut Context<Self>) {
        tema::poner_modo(modo);
        self.guardar_ajustes();
        cx.refresh_windows();
    }

    /// Abre la lista de fuentes
    pub fn abrir_fuentes(&mut self, cx: &mut Context<Self>) {
        self.abrir_ajustes(SeccionAjustes::Fuentes, cx);
    }

    // ---- Crossfade y ecualizador ----

    /// Cuántos segundos dura el crossfade (0 lo apaga). Con él apagado, la siguiente
    /// vuelve a ir pegada sin pausa: se le pide al motor que la encole.
    pub fn poner_crossfade(&mut self, segundos: u32, cx: &mut Context<Self>) {
        self.audio
            .crossfade(segundos);
        self.preparar_siguiente();
        self.guardar_ajustes();
        cx.notify();
    }

    /// Abre el panel de ajustes en el ecualizador
    pub fn abrir_ecualizador(&mut self, cx: &mut Context<Self>) {
        self.abrir_ajustes(SeccionAjustes::Ecualizador, cx);
    }

    /// Pone un preset del ecualizador
    pub fn poner_ecualizador(&mut self, barras: [f32; 10], cx: &mut Context<Self>) {
        self.audio
            .estado
            .ecualizador
            .poner(barras);
        self.guardar_ajustes();
        cx.notify();
    }

    /// Mueve una barra del ecualizador (`fraccion`: 0 abajo, −12 dB; 1 arriba, +12 dB)
    pub fn mover_banda(&mut self, banda: usize, fraccion: f32, cx: &mut Context<Self>) {
        let db = (fraccion * 2.0 - 1.0) * MAX_DB;
        self.audio
            .estado
            .ecualizador
            .poner_banda(banda, db);
        self.guardar_ajustes();
        cx.notify();
    }

    // ---- Velocidad y tono (ver velocidad.rs) ----

    /// Pone la velocidad (0.5× a 2×)
    pub fn poner_velocidad(&mut self, nueva: f32, cx: &mut Context<Self>) {
        let ajuste = &self
            .audio
            .estado
            .velocidad;
        let (mantener, semitonos) = (ajuste.mantiene_tono(), ajuste.semitonos());
        self.audio
            .velocidad(nueva, mantener, semitonos);
        self.guardar_ajustes();
        cx.notify();
    }

    /// Sube o baja la velocidad un paso (0.05)
    pub fn mover_velocidad(&mut self, pasos: i32, cx: &mut Context<Self>) {
        let actual = self
            .audio
            .estado
            .velocidad
            .velocidad();
        self.poner_velocidad(actual + pasos as f32 * 0.05, cx);
    }

    /// Prende o apaga "mantener el tono" (sin él, más rápido es más agudo, como un disco)
    pub fn alternar_mantener_tono(&mut self, cx: &mut Context<Self>) {
        let ajuste = &self
            .audio
            .estado
            .velocidad;
        let (velocidad, mantener, semitonos) = (
            ajuste.velocidad(),
            ajuste.mantiene_tono(),
            ajuste.semitonos(),
        );
        self.audio
            .velocidad(velocidad, !mantener, semitonos);
        self.guardar_ajustes();
        cx.notify();
    }

    /// Sube o baja el tono `cuanto` semitonos (transponer, sin cambiar la velocidad)
    pub fn mover_tono(&mut self, cuanto: i32, cx: &mut Context<Self>) {
        let ajuste = &self
            .audio
            .estado
            .velocidad;
        let (velocidad, mantener, semitonos) = (
            ajuste.velocidad(),
            ajuste.mantiene_tono(),
            ajuste.semitonos(),
        );
        self.audio
            .velocidad(velocidad, mantener, semitonos + cuanto);
        self.guardar_ajustes();
        cx.notify();
    }

    /// Velocidad 1× y sin transponer
    pub fn velocidad_normal(&mut self, cx: &mut Context<Self>) {
        let mantener = self
            .audio
            .estado
            .velocidad
            .mantiene_tono();
        self.audio
            .velocidad(1.0, mantener, 0);
        self.guardar_ajustes();
        cx.notify();
    }
}
