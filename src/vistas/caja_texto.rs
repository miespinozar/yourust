// Una caja de texto de una línea (la de la búsqueda).
//
// GPUI no trae una lista: esta está adaptada del ejemplo oficial de GPUI
// (examples/input.rs, licencia Apache-2.0). Lo importante es que recibe el texto
// por el "manejador de entrada" del sistema (EntityInputHandler), no tecla por
// tecla: así funcionan los acentos con tecla muerta (´ + a = á), la ñ y los
// métodos de entrada de otros idiomas.
//
// El sistema cuenta las posiciones del texto en UTF-16 y Rust en bytes (UTF-8):
// de ahí las conversiones `a_utf16` / `desde_utf16`.
//
// Teclas: Enter busca (avisa con `Enviado`), Escape borra todo, Ctrl+A/C/X/V,
// flechas, Inicio, Fin, Retroceso y Suprimir. Con el mouse se pone el cursor
// y se selecciona arrastrando.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    Rgba, ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window,
    actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::tema;

actions!(
    caja_texto,
    [
        Borrar,
        Suprimir,
        Izquierda,
        Derecha,
        SeleccionarIzquierda,
        SeleccionarDerecha,
        SeleccionarTodo,
        IrAlInicio,
        IrAlFinal,
        Pegar,
        Cortar,
        Copiar,
        Enviar,
        Limpiar,
    ]
);

/// El nombre con que se registran las teclas de la caja (ver `teclas`)
const CONTEXTO: &str = "CajaTexto";

/// Las teclas de la caja. Se registran una vez al abrir la app (main.rs).
pub fn teclas() -> Vec<KeyBinding> {
    let en_la_caja = Some(CONTEXTO);
    vec![
        KeyBinding::new("backspace", Borrar, en_la_caja),
        KeyBinding::new("delete", Suprimir, en_la_caja),
        KeyBinding::new("left", Izquierda, en_la_caja),
        KeyBinding::new("right", Derecha, en_la_caja),
        KeyBinding::new("shift-left", SeleccionarIzquierda, en_la_caja),
        KeyBinding::new("shift-right", SeleccionarDerecha, en_la_caja),
        KeyBinding::new("ctrl-a", SeleccionarTodo, en_la_caja),
        KeyBinding::new("home", IrAlInicio, en_la_caja),
        KeyBinding::new("end", IrAlFinal, en_la_caja),
        KeyBinding::new("ctrl-v", Pegar, en_la_caja),
        KeyBinding::new("ctrl-x", Cortar, en_la_caja),
        KeyBinding::new("ctrl-c", Copiar, en_la_caja),
        KeyBinding::new("enter", Enviar, en_la_caja),
        KeyBinding::new("escape", Limpiar, en_la_caja),
    ]
}

/// Lo que avisa la caja cuando se aprieta Enter
pub struct Enviado;

pub struct CajaTexto {
    foco: FocusHandle,
    texto: SharedString,
    /// Lo que se muestra en gris cuando está vacía
    sugerencia: SharedString,
    /// La selección (en bytes). Vacía: es solo el cursor.
    seleccion: Range<usize>,
    /// Si el cursor está al principio de la selección (se seleccionó hacia atrás)
    al_reves: bool,
    /// El texto "marcado" mientras se compone un acento o un carácter de otro idioma
    marcado: Option<Range<usize>>,
    /// Cómo quedó dibujada la última vez (para saber dónde cae un clic)
    ultima_linea: Option<ShapedLine>,
    ultimos_limites: Option<Bounds<Pixels>>,
    seleccionando: bool,
}

impl EventEmitter<Enviado> for CajaTexto {}

impl Focusable for CajaTexto {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco
            .clone()
    }
}

impl CajaTexto {
    pub fn new(sugerencia: &str, cx: &mut Context<Self>) -> Self {
        Self {
            foco: cx.focus_handle(),
            texto: SharedString::default(),
            sugerencia: sugerencia
                .to_owned()
                .into(),
            seleccion: 0..0,
            al_reves: false,
            marcado: None,
            ultima_linea: None,
            ultimos_limites: None,
            seleccionando: false,
        }
    }

    pub fn texto(&self) -> String {
        self.texto
            .to_string()
    }

    /// Deja un texto en la caja, todo seleccionado: lo que se escriba lo reemplaza
    pub fn poner_texto(&mut self, texto: &str, cx: &mut Context<Self>) {
        self.texto = texto
            .to_owned()
            .into();
        self.seleccion = 0..self
            .texto
            .len();
        self.al_reves = false;
        self.marcado = None;
        cx.notify();
    }

    // ---- Acciones del teclado ----

    fn izquierda(&mut self, _: &Izquierda, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .seleccion
            .is_empty()
        {
            self.mover_a(self.limite_anterior(self.cursor()), window, cx);
        } else {
            self.mover_a(
                self.seleccion
                    .start,
                window,
                cx,
            )
        }
    }

    fn derecha(&mut self, _: &Derecha, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .seleccion
            .is_empty()
        {
            self.mover_a(
                self.limite_siguiente(
                    self.seleccion
                        .end,
                ),
                window,
                cx,
            );
        } else {
            self.mover_a(
                self.seleccion
                    .end,
                window,
                cx,
            )
        }
    }

    fn seleccionar_izquierda(
        &mut self,
        _: &SeleccionarIzquierda,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seleccionar_hasta(self.limite_anterior(self.cursor()), window, cx);
    }

    fn seleccionar_derecha(
        &mut self,
        _: &SeleccionarDerecha,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seleccionar_hasta(self.limite_siguiente(self.cursor()), window, cx);
    }

    fn seleccionar_todo(
        &mut self,
        _: &SeleccionarTodo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mover_a(0, window, cx);
        self.seleccionar_hasta(
            self.texto
                .len(),
            window,
            cx,
        )
    }

    fn ir_al_inicio(&mut self, _: &IrAlInicio, window: &mut Window, cx: &mut Context<Self>) {
        self.mover_a(0, window, cx);
    }

    fn ir_al_final(&mut self, _: &IrAlFinal, window: &mut Window, cx: &mut Context<Self>) {
        self.mover_a(
            self.texto
                .len(),
            window,
            cx,
        );
    }

    fn borrar(&mut self, _: &Borrar, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .seleccion
            .is_empty()
        {
            let anterior = self.limite_anterior(self.cursor());
            if self.cursor() == anterior {
                return;
            }
            self.seleccionar_hasta(anterior, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn suprimir(&mut self, _: &Suprimir, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .seleccion
            .is_empty()
        {
            let siguiente = self.limite_siguiente(self.cursor());
            if self.cursor() == siguiente {
                return;
            }
            self.seleccionar_hasta(siguiente, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn pegar(&mut self, _: &Pegar, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pegado) = cx
            .read_from_clipboard()
            .and_then(|portapapeles| portapapeles.text())
        {
            // Es una caja de una línea: los saltos se vuelven espacios
            self.replace_text_in_range(None, &pegado.replace('\n', " "), window, cx);
        }
    }

    fn copiar(&mut self, _: &Copiar, _: &mut Window, cx: &mut Context<Self>) {
        if !self
            .seleccion
            .is_empty()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.texto[self
                    .seleccion
                    .clone()]
                .to_string(),
            ));
        }
    }

    fn cortar(&mut self, _: &Cortar, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .seleccion
            .is_empty()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.texto[self
                    .seleccion
                    .clone()]
                .to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn enviar(&mut self, _: &Enviar, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(Enviado);
    }

    fn limpiar(&mut self, _: &Limpiar, window: &mut Window, cx: &mut Context<Self>) {
        self.texto = SharedString::default();
        self.seleccion = 0..0;
        self.al_reves = false;
        self.marcado = None;
        window.notify_text_input_changed(&self.foco);
        cx.notify();
    }

    // ---- Mouse ----

    fn al_apretar(&mut self, evento: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.seleccionando = true;
        let donde = self.indice_en(evento.position);
        if evento
            .modifiers
            .shift
        {
            self.seleccionar_hasta(donde, window, cx);
        } else {
            self.mover_a(donde, window, cx)
        }
    }

    fn al_soltar(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.seleccionando = false;
    }

    fn al_mover(&mut self, evento: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.seleccionando {
            self.seleccionar_hasta(self.indice_en(evento.position), window, cx);
        }
    }

    // ---- Ayudantes ----

    fn mover_a(&mut self, posicion: usize, window: &Window, cx: &mut Context<Self>) {
        self.seleccion = posicion..posicion;
        self.al_reves = false;
        window.notify_text_selection_changed(&self.foco);
        cx.notify()
    }

    fn cursor(&self) -> usize {
        if self.al_reves {
            self.seleccion
                .start
        } else {
            self.seleccion
                .end
        }
    }

    /// En qué letra cae un punto de la pantalla
    fn indice_en(&self, punto: Point<Pixels>) -> usize {
        if self
            .texto
            .is_empty()
        {
            return 0;
        }
        let (Some(limites), Some(linea)) = (
            self.ultimos_limites
                .as_ref(),
            self.ultima_linea
                .as_ref(),
        ) else {
            return 0;
        };
        if punto.y < limites.top() {
            return 0;
        }
        if punto.y > limites.bottom() {
            return self
                .texto
                .len();
        }
        linea.closest_index_for_x(punto.x - limites.left())
    }

    fn seleccionar_hasta(&mut self, posicion: usize, window: &Window, cx: &mut Context<Self>) {
        if self.al_reves {
            self.seleccion
                .start = posicion
        } else {
            self.seleccion
                .end = posicion
        };
        if self
            .seleccion
            .end
            < self
                .seleccion
                .start
        {
            self.al_reves = !self.al_reves;
            self.seleccion = self
                .seleccion
                .end
                ..self
                    .seleccion
                    .start;
        }
        window.notify_text_selection_changed(&self.foco);
        cx.notify()
    }

    fn desde_utf16(&self, posicion: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for letra in self
            .texto
            .chars()
        {
            if utf16 >= posicion {
                break;
            }
            utf16 += letra.len_utf16();
            utf8 += letra.len_utf8();
        }
        utf8
    }

    fn a_utf16(&self, posicion: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for letra in self
            .texto
            .chars()
        {
            if utf8 >= posicion {
                break;
            }
            utf8 += letra.len_utf8();
            utf16 += letra.len_utf16();
        }
        utf16
    }

    fn rango_a_utf16(&self, rango: &Range<usize>) -> Range<usize> {
        self.a_utf16(rango.start)..self.a_utf16(rango.end)
    }

    fn rango_desde_utf16(&self, rango: &Range<usize>) -> Range<usize> {
        self.desde_utf16(rango.start)..self.desde_utf16(rango.end)
    }

    /// Dónde empieza la letra anterior (una "letra" puede ser varios caracteres: 👍🏽)
    fn limite_anterior(&self, posicion: usize) -> usize {
        self.texto
            .grapheme_indices(true)
            .rev()
            .find_map(|(indice, _)| (indice < posicion).then_some(indice))
            .unwrap_or(0)
    }

    fn limite_siguiente(&self, posicion: usize) -> usize {
        self.texto
            .grapheme_indices(true)
            .find_map(|(indice, _)| (indice > posicion).then_some(indice))
            .unwrap_or(
                self.texto
                    .len(),
            )
    }
}

// ---- Lo que le pide el sistema (para escribir, acentos, métodos de entrada) ----

impl EntityInputHandler for CajaTexto {
    fn text_for_range(
        &mut self,
        rango_utf16: Range<usize>,
        rango_real: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let rango = self.rango_desde_utf16(&rango_utf16);
        rango_real.replace(self.rango_a_utf16(&rango));
        Some(self.texto[rango].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.rango_a_utf16(&self.seleccion),
            reversed: self.al_reves,
        })
    }

    fn set_selected_text_range(
        &mut self,
        rango_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seleccion = self.rango_desde_utf16(&rango_utf16);
        self.al_reves = false;
        window.notify_text_selection_changed(&self.foco);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(
            self.texto
                .encode_utf16()
                .count(),
        )
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marcado
            .as_ref()
            .map(|rango| self.rango_a_utf16(rango))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marcado = None;
        window.notify_text_input_changed(&self.foco);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        rango_utf16: Option<Range<usize>>,
        nuevo: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rango = rango_utf16
            .as_ref()
            .map(|rango| self.rango_desde_utf16(rango))
            .or(self
                .marcado
                .clone())
            .unwrap_or(
                self.seleccion
                    .clone(),
            );

        self.texto =
            (self.texto[0..rango.start].to_owned() + nuevo + &self.texto[rango.end..]).into();
        self.seleccion = rango.start + nuevo.len()..rango.start + nuevo.len();
        self.al_reves = false;
        self.marcado = None;
        window.notify_text_input_changed(&self.foco);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        rango_utf16: Option<Range<usize>>,
        nuevo: &str,
        nueva_seleccion_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rango = rango_utf16
            .as_ref()
            .map(|rango| self.rango_desde_utf16(rango))
            .or(self
                .marcado
                .clone())
            .unwrap_or(
                self.seleccion
                    .clone(),
            );

        self.texto =
            (self.texto[0..rango.start].to_owned() + nuevo + &self.texto[rango.end..]).into();
        self.marcado = (!nuevo.is_empty()).then(|| rango.start..rango.start + nuevo.len());

        let inicio_utf16 = self.a_utf16(rango.start);
        let largo_utf16 = nuevo
            .encode_utf16()
            .count();
        self.seleccion = nueva_seleccion_utf16
            .map(|seleccion| {
                self.rango_desde_utf16(
                    &(inicio_utf16
                        + seleccion
                            .start
                            .min(largo_utf16)
                        ..inicio_utf16
                            + seleccion
                                .end
                                .min(largo_utf16)),
                )
            })
            .unwrap_or_else(|| rango.start + nuevo.len()..rango.start + nuevo.len());
        self.al_reves = false;
        window.notify_text_input_changed(&self.foco);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        rango_utf16: Range<usize>,
        limites: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let linea = self
            .ultima_linea
            .as_ref()?;
        if linea.text != self.texto {
            return None;
        }
        let rango = self.rango_desde_utf16(&rango_utf16);
        Some(Bounds::from_corners(
            point(
                limites.left() + linea.x_for_index(rango.start),
                limites.top(),
            ),
            point(
                limites.left() + linea.x_for_index(rango.end),
                limites.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        rango_utf16: Range<usize>,
        limites: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(rango_utf16, limites, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        punto: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let en_la_linea = self
            .ultimos_limites?
            .localize(&punto)?;
        let linea = self
            .ultima_linea
            .as_ref()?;
        if linea.text != self.texto {
            return None;
        }
        Some(self.a_utf16(linea.closest_index_for_x(en_la_linea.x)))
    }
}

// ---- El dibujo del texto, el cursor y la selección ----------------------------

struct ElementoTexto {
    caja: Entity<CajaTexto>,
}

struct Preparado {
    linea: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    seleccion: Option<PaintQuad>,
}

impl Element for ElementoTexto {
    type RequestLayoutState = ();
    type PrepaintState = Preparado;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut estilo = Style::default();
        estilo
            .size
            .width = relative(1.).into();
        estilo
            .size
            .height = window
            .line_height()
            .into();
        (window.request_layout(estilo, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        limites: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let caja = self
            .caja
            .read(cx);
        let texto = caja
            .texto
            .clone();
        let seleccion = caja
            .seleccion
            .clone();
        let cursor = caja.cursor();
        let estilo = window.text_style();

        // Vacía: la sugerencia en gris
        let (a_mostrar, color) = if texto.is_empty() {
            (
                caja.sugerencia
                    .clone(),
                tema::texto_suave().into(),
            )
        } else {
            (texto, estilo.color)
        };

        let tramo = TextRun {
            len: a_mostrar.len(),
            font: estilo.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // Lo que se está componiendo (un acento a medio escribir) va subrayado
        let tramos = if let Some(marcado) = caja
            .marcado
            .as_ref()
        {
            vec![
                TextRun {
                    len: marcado.start,
                    ..tramo.clone()
                },
                TextRun {
                    len: marcado.end - marcado.start,
                    underline: Some(UnderlineStyle {
                        color: Some(tramo.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..tramo.clone()
                },
                TextRun {
                    len: a_mostrar.len() - marcado.end,
                    ..tramo
                },
            ]
            .into_iter()
            .filter(|tramo| tramo.len > 0)
            .collect()
        } else {
            vec![tramo]
        };

        let tamano_letra = estilo
            .font_size
            .to_pixels(window.rem_size());
        let linea = window
            .text_system()
            .shape_line(a_mostrar, tamano_letra, &tramos, None);

        let x_cursor = linea.x_for_index(cursor);
        let (seleccion, cursor) = if seleccion.is_empty() {
            let cursor = fill(
                Bounds::new(
                    point(limites.left() + x_cursor, limites.top()),
                    size(px(2.), limites.bottom() - limites.top()),
                ),
                tema::acento(),
            );
            (None, Some(cursor))
        } else {
            let color = Rgba {
                a: 0.35,
                ..tema::acento()
            };
            let seleccion = fill(
                Bounds::from_corners(
                    point(
                        limites.left() + linea.x_for_index(seleccion.start),
                        limites.top(),
                    ),
                    point(
                        limites.left() + linea.x_for_index(seleccion.end),
                        limites.bottom(),
                    ),
                ),
                color,
            );
            (Some(seleccion), None)
        };

        Preparado {
            linea: Some(linea),
            cursor,
            seleccion,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        limites: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        preparado: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let foco = self
            .caja
            .read(cx)
            .foco
            .clone();
        // Desde aquí el sistema le manda el texto que se escribe
        window.handle_input(
            &foco,
            ElementInputHandler::new(
                limites,
                self.caja
                    .clone(),
            ),
            cx,
        );

        if let Some(seleccion) = preparado
            .seleccion
            .take()
        {
            window.paint_quad(seleccion)
        }
        let Some(linea) = preparado
            .linea
            .take()
        else {
            return;
        };
        let _ = linea.paint(
            limites.origin,
            window.line_height(),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );

        if foco.is_focused(window)
            && let Some(cursor) = preparado
                .cursor
                .take()
        {
            window.paint_quad(cursor);
        }

        self.caja
            .update(cx, |caja, _cx| {
                caja.ultima_linea = Some(linea);
                caja.ultimos_limites = Some(limites);
            });
    }
}

impl Render for CajaTexto {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .key_context(CONTEXTO)
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::borrar))
            .on_action(cx.listener(Self::suprimir))
            .on_action(cx.listener(Self::izquierda))
            .on_action(cx.listener(Self::derecha))
            .on_action(cx.listener(Self::seleccionar_izquierda))
            .on_action(cx.listener(Self::seleccionar_derecha))
            .on_action(cx.listener(Self::seleccionar_todo))
            .on_action(cx.listener(Self::ir_al_inicio))
            .on_action(cx.listener(Self::ir_al_final))
            .on_action(cx.listener(Self::pegar))
            .on_action(cx.listener(Self::cortar))
            .on_action(cx.listener(Self::copiar))
            .on_action(cx.listener(Self::enviar))
            .on_action(cx.listener(Self::limpiar))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::al_apretar))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::al_soltar))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::al_soltar))
            .on_mouse_move(cx.listener(Self::al_mover))
            .flex_1()
            .min_w_0()
            .child(ElementoTexto { caja: cx.entity() })
    }
}
