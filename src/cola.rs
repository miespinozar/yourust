// La cola: las canciones en orden y cuál está sonando.
// Aquí no se toca el audio; la app le pide la canción y se la pasa al motor.
//
// Qué viene después depende de "repetir" (ver `Repetir`), que guarda la app y se le pasa
// a cada pregunta. La mezcla (aleatorio) reordena las canciones de la cola; el orden de
// antes lo guarda la app para volver a él.
//
// El aleatorio inteligente mete canciones parecidas entre las que vienen (ver
// `meter_parecidas`); la cola recuerda cuáles son para sacarlas al apagar el aleatorio.

use std::collections::{HashMap, HashSet};

use crate::azar::Azar;
use crate::cancion::Cancion;
use crate::enlace::Enlace;
use crate::innertube;

/// Qué pasa al terminar una canción
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Repetir {
    /// Sigue con la siguiente y para después de la última
    #[default]
    No,
    /// Después de la última vuelve a la primera
    Todas,
    /// La misma canción otra vez
    Una,
}

impl Repetir {
    /// El botón va pasando por los tres: no → todas → una → no
    pub fn que_sigue(self) -> Self {
        match self {
            Repetir::No => Repetir::Todas,
            Repetir::Todas => Repetir::Una,
            Repetir::Una => Repetir::No,
        }
    }

    /// Al apretar "siguiente" a mano no se repite la misma: se pasa a la otra (y,
    /// repitiendo una, la cola se recorre como "todas")
    pub fn al_saltar(self) -> Self {
        match self {
            Repetir::Una => Repetir::Todas,
            otro => otro,
        }
    }
}

#[derive(Default)]
pub struct Cola {
    /// Qué es, si vino de un álbum o playlist: "Álbum", "EP"…
    pub tipo: Option<String>,
    /// El nombre del álbum o playlist, si vino de uno
    pub titulo: Option<String>,
    pub canciones: Vec<Cancion>,
    /// La que suena (o la que va a sonar al darle play)
    pub actual: usize,
    /// Las que metió el aleatorio inteligente (por video)
    pub parecidas: HashSet<String>,
}

/// El aleatorio inteligente mete una parecida después de cada tantas canciones
const PARECIDA_CADA: usize = 3;

impl Cola {
    /// Una cola con una sola canción
    pub fn de_una(cancion: Cancion) -> Self {
        Self {
            canciones: vec![cancion],
            ..Self::default()
        }
    }

    /// Pregunta a YouTube qué canciones trae el link. Usa internet:
    /// se llama desde un hilo aparte, nunca desde el dibujo.
    pub fn desde_enlace(enlace: &Enlace) -> anyhow::Result<Self> {
        match enlace {
            Enlace::Video(video_id) => Ok(Self::de_una(innertube::cancion(video_id)?)),
            Enlace::Lista { lista, desde } => {
                let album = innertube::lista(lista)?;
                anyhow::ensure!(
                    !album
                        .canciones
                        .is_empty(),
                    "la lista está vacía"
                );

                // Si el link traía una canción, empezar por ella
                let actual = desde
                    .as_ref()
                    .and_then(|desde| posicion_de(&album.canciones, desde))
                    .unwrap_or(0);

                Ok(Self {
                    tipo: album.tipo,
                    titulo: Some(album.titulo),
                    canciones: album.canciones,
                    actual,
                    ..Self::default()
                })
            }
        }
    }

    pub fn actual(&self) -> Option<&Cancion> {
        self.canciones
            .get(self.actual)
    }

    /// Si la cola es una sola canción de YouTube, suelta (no un álbum ni una radio):
    /// su video. Es la que puede seguir con su radio.
    pub fn cancion_suelta(&self) -> Option<&str> {
        if self
            .canciones
            .len()
            != 1
            || self
                .titulo
                .is_some()
        {
            return None;
        }
        self.canciones[0].video_id()
    }

    /// Agrega la radio después de la canción suelta, y la cola pasa a llamarse
    /// "Radio de «canción»"
    pub fn sumar_radio(&mut self, canciones: Vec<Cancion>) {
        let Some(primera) = self
            .canciones
            .first()
        else {
            return;
        };
        self.tipo = Some("Radio".into());
        self.titulo = Some(format!("Radio de «{}»", primera.titulo));
        self.canciones
            .extend(canciones);
    }

    /// La que suena después de la actual cuando termina sola, si hay
    pub fn siguiente(&self, repetir: Repetir) -> Option<&Cancion> {
        match repetir {
            Repetir::Una => self.actual(),
            Repetir::Todas => self
                .canciones
                .get(self.actual + 1)
                .or_else(|| {
                    self.canciones
                        .first()
                }),
            Repetir::No => self
                .canciones
                .get(self.actual + 1),
        }
    }

    pub fn hay_siguiente(&self, repetir: Repetir) -> bool {
        self.siguiente(repetir)
            .is_some()
    }

    pub fn hay_anterior(&self) -> bool {
        self.actual > 0
    }

    /// Pasa a la que sigue según `repetir`. `false` si no hay (la última, sin repetir).
    /// Repitiendo una, la actual se queda donde está.
    pub fn avanzar(&mut self, repetir: Repetir) -> bool {
        let total = self
            .canciones
            .len();
        match repetir {
            _ if total == 0 => false,
            Repetir::Una => true,
            Repetir::Todas => {
                self.actual = (self.actual + 1) % total;
                true
            }
            Repetir::No if self.actual + 1 < total => {
                self.actual += 1;
                true
            }
            Repetir::No => false,
        }
    }

    /// Si suena la última y hay más de una (con una sola no hay vuelta que dar)
    pub fn va_en_la_ultima(&self) -> bool {
        let total = self
            .canciones
            .len();
        total > 1 && self.actual + 1 == total
    }

    /// Vuelve a la anterior. `false` si ya estaba en la primera.
    pub fn retroceder(&mut self) -> bool {
        if self.hay_anterior() {
            self.actual -= 1;
            true
        } else {
            false
        }
    }

    /// Salta a la canción número `indice`. `false` si no existe.
    pub fn ir_a(&mut self, indice: usize) -> bool {
        if indice
            < self
                .canciones
                .len()
        {
            self.actual = indice;
            true
        } else {
            false
        }
    }
}

// ---- Aleatorio -----------------------------------------------------------------

impl Cola {
    /// Mezcla la cola: la actual queda primera y las demás detrás, repartidas para que
    /// las de un mismo artista no salgan seguidas (ver `repartir`). Devuelve el orden de
    /// antes, para `desmezclar`.
    pub fn mezclar(&mut self, azar: &mut Azar) -> Vec<Cancion> {
        let original = self
            .canciones
            .clone();
        if self
            .canciones
            .is_empty()
        {
            return original;
        }
        let actual = self
            .canciones
            .remove(self.actual);
        let mut resto = repartir(std::mem::take(&mut self.canciones), azar);
        // La primera después de la actual, mejor de otro artista
        if let Some(otra) = resto
            .iter()
            .position(|cancion| !mismo_artista(cancion, &actual))
        {
            resto.swap(0, otra);
        }
        self.canciones = std::iter::once(actual)
            .chain(resto)
            .collect();
        self.actual = 0;
        original
    }

    /// Vuelve al orden de antes de mezclar, siguiendo desde la que suena en su lugar.
    /// Si la que suena ya no está en ese orden, se queda mezclada.
    pub fn desmezclar(&mut self, original: Vec<Cancion>) {
        let Some(actual) = self.actual() else {
            self.canciones = original;
            self.actual = 0;
            return;
        };
        if let Some(lugar) = original
            .iter()
            .position(|cancion| cancion == actual)
        {
            self.canciones = original;
            self.actual = lugar;
        }
    }
}

// ---- Aleatorio inteligente -------------------------------------------------------

impl Cola {
    /// Mete `parecidas` (la radio de la que suena) entre las que vienen: una después de
    /// cada `PARECIDA_CADA`, sin tocar la siguiente (puede estar cargándose ya) y sin
    /// repetir las que ya están en la cola. Si se acaban las que vienen, no se meten más.
    pub fn meter_parecidas(&mut self, parecidas: Vec<Cancion>) {
        let mut ya_estan: HashSet<String> = self
            .canciones
            .iter()
            .filter_map(Cancion::video_id)
            .map(str::to_owned)
            .collect();
        let mut lugar = self.actual + 1;
        for cancion in parecidas {
            let Some(video_id) = cancion
                .video_id()
                .map(str::to_owned)
            else {
                continue;
            };
            if !ya_estan.insert(video_id.clone()) {
                continue;
            }
            lugar += PARECIDA_CADA;
            if lugar
                > self
                    .canciones
                    .len()
            {
                break;
            }
            self.canciones
                .insert(lugar, cancion);
            self.parecidas
                .insert(video_id);
            lugar += 1;
        }
    }

    /// Si la metió el aleatorio inteligente
    pub fn es_parecida(&self, cancion: &Cancion) -> bool {
        cancion
            .video_id()
            .is_some_and(|video_id| {
                self.parecidas
                    .contains(video_id)
            })
    }

    /// Saca las parecidas que todavía no suenan (se apagó el aleatorio, o el
    /// inteligente). Las que ya sonaron se quedan donde están, como cualquier otra.
    pub fn sacar_parecidas(&mut self) {
        let parecidas = std::mem::take(&mut self.parecidas);
        let actual = self.actual;
        let mut indice = 0;
        self.canciones
            .retain(|cancion| {
                let queda = indice <= actual
                    || !cancion
                        .video_id()
                        .is_some_and(|video_id| parecidas.contains(video_id));
                indice += 1;
                queda
            });
    }

    /// Llegan canciones de la lista misma (el resto de una playlist larga): si alguna
    /// ya estaba metida como parecida y todavía no suena, esa copia se va (la de la
    /// lista es la buena) y deja de ser parecida.
    pub fn llegan_de_la_lista(&mut self, llegan: &[Cancion]) {
        for video_id in llegan
            .iter()
            .filter_map(Cancion::video_id)
        {
            if !self
                .parecidas
                .remove(video_id)
            {
                continue;
            }
            let desde = self.actual + 1;
            if let Some(lugar) = self
                .canciones
                .iter()
                .skip(desde)
                .position(|cancion| cancion.video_id() == Some(video_id))
            {
                self.canciones
                    .remove(desde + lugar);
            }
        }
    }
}

/// Mezcla repartida, como el aleatorio de Spotify: a las canciones de cada artista se
/// les da un lugar parejo a lo largo de la lista (desde un punto al azar y corrido un
/// poquito cada uno), y después todas se ordenan por su lugar. Así un artista con
/// muchas canciones no sale tres veces seguidas, como pasa barajando sin más.
fn repartir(canciones: Vec<Cancion>, azar: &mut Azar) -> Vec<Cancion> {
    let mut por_artista: HashMap<String, Vec<Cancion>> = HashMap::new();
    let mut orden_de_artistas = Vec::new();
    for cancion in canciones {
        let clave = clave_de_artista(&cancion);
        if !por_artista.contains_key(&clave) {
            orden_de_artistas.push(clave.clone());
        }
        por_artista
            .entry(clave)
            .or_default()
            .push(cancion);
    }

    let mut con_lugar: Vec<(f64, Cancion)> = Vec::new();
    for clave in orden_de_artistas {
        let Some(mut suyas) = por_artista.remove(&clave) else {
            continue;
        };
        azar.barajar(&mut suyas);
        let cuantas = suyas.len() as f64;
        let paso = 1.0 / cuantas;
        let desde = azar.fraccion() * paso;
        for (numero, cancion) in suyas
            .into_iter()
            .enumerate()
        {
            // Corrida hasta un 10 % del paso, para que no queden todas en fila
            let corrimiento = (azar.fraccion() - 0.5) * 0.2 * paso;
            con_lugar.push((desde + numero as f64 * paso + corrimiento, cancion));
        }
    }
    con_lugar.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
    });
    con_lugar
        .into_iter()
        .map(|(_, cancion)| cancion)
        .collect()
}

/// El artista de una canción, para repartir: su canal si se sabe, si no su nombre
fn clave_de_artista(cancion: &Cancion) -> String {
    cancion
        .artista_id
        .clone()
        .unwrap_or_else(|| {
            cancion
                .artista
                .trim()
                .to_lowercase()
        })
}

fn mismo_artista(una: &Cancion, otra: &Cancion) -> bool {
    clave_de_artista(una) == clave_de_artista(otra)
}

/// En qué lugar de la lista está el video `video_id`
fn posicion_de(canciones: &[Cancion], video_id: &str) -> Option<usize> {
    canciones.iter().position(|cancion| {
        matches!(&cancion.origen, crate::cancion::Origen::YouTube(id) if id == video_id)
    })
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::cancion::Origen;

    fn cancion(id: &str) -> Cancion {
        Cancion {
            titulo: id.into(),
            artista: "alguien".into(),
            duracion: None,
            album: None,
            portada: None,
            artista_id: None,
            entrada: None,
            origen: Origen::YouTube(id.into()),
        }
    }

    fn cola_de_tres() -> Cola {
        Cola {
            tipo: Some("Álbum".into()),
            titulo: Some("Prueba".into()),
            canciones: vec![
                cancion("uno"),
                cancion("dos"),
                cancion("tres"),
            ],
            actual: 0,
            ..Cola::default()
        }
    }

    #[test]
    fn avanza_hasta_la_ultima_y_ahi_se_queda() {
        let mut cola = cola_de_tres();
        assert!(cola.avanzar(Repetir::No));
        assert!(cola.avanzar(Repetir::No));
        assert!(!cola.avanzar(Repetir::No));
        assert_eq!(cola.actual, 2);
    }

    #[test]
    fn repitiendo_todas_despues_de_la_ultima_viene_la_primera() {
        let mut cola = cola_de_tres();
        cola.actual = 2;
        assert_eq!(
            cola.siguiente(Repetir::Todas)
                .map(|c| c
                    .titulo
                    .as_str()),
            Some("uno")
        );
        assert!(cola.avanzar(Repetir::Todas));
        assert_eq!(cola.actual, 0);
    }

    #[test]
    fn repitiendo_una_sigue_la_misma() {
        let mut cola = cola_de_tres();
        cola.actual = 1;
        assert_eq!(
            cola.siguiente(Repetir::Una)
                .map(|c| c
                    .titulo
                    .as_str()),
            Some("dos")
        );
        assert!(cola.avanzar(Repetir::Una));
        assert_eq!(cola.actual, 1);
        // Pero "siguiente" a mano pasa a la otra
        assert!(cola.avanzar(Repetir::Una.al_saltar()));
        assert_eq!(cola.actual, 2);
    }

    #[test]
    fn el_boton_de_repetir_pasa_por_los_tres() {
        assert_eq!(Repetir::No.que_sigue(), Repetir::Todas);
        assert_eq!(Repetir::Todas.que_sigue(), Repetir::Una);
        assert_eq!(Repetir::Una.que_sigue(), Repetir::No);
    }

    fn de(artista: &str, id: &str) -> Cancion {
        Cancion {
            artista: artista.into(),
            ..cancion(id)
        }
    }

    fn ids(cola: &Cola) -> Vec<&str> {
        cola.canciones
            .iter()
            .map(|cancion| {
                cancion
                    .titulo
                    .as_str()
            })
            .collect()
    }

    #[test]
    fn va_en_la_ultima_solo_con_mas_de_una() {
        let mut cola = cola_de_tres();
        assert!(!cola.va_en_la_ultima());
        cola.actual = 2;
        assert!(cola.va_en_la_ultima());

        let sola = Cola::de_una(cancion("uno"));
        assert!(!sola.va_en_la_ultima());
        assert!(!Cola::default().va_en_la_ultima());
    }

    #[test]
    fn mezclar_deja_la_actual_primera_y_desmezclar_vuelve_al_orden() {
        let canciones: Vec<Cancion> = (0..30)
            .map(|numero| de(&format!("artista {}", numero % 5), &numero.to_string()))
            .collect();
        let mut cola = Cola {
            canciones: canciones.clone(),
            actual: 7,
            ..Cola::default()
        };
        let original = cola.mezclar(&mut Azar::con_semilla(11));
        assert_eq!(cola.actual, 0);
        assert_eq!(ids(&cola)[0], "7");
        assert_ne!(cola.canciones, canciones);
        let mut todas = ids(&cola);
        todas.sort_by_key(|id| {
            id.parse::<u32>()
                .unwrap()
        });
        let esperadas: Vec<String> = (0..30)
            .map(|numero| numero.to_string())
            .collect();
        assert_eq!(todas, esperadas);

        // Avanza un par y se apaga: vuelve el orden, desde la que suena en su lugar
        cola.avanzar(Repetir::No);
        cola.avanzar(Repetir::No);
        let sonando = cola
            .actual()
            .unwrap()
            .clone();
        cola.desmezclar(original);
        assert_eq!(cola.canciones, canciones);
        assert_eq!(cola.actual(), Some(&sonando));
    }

    #[test]
    fn la_mezcla_reparte_a_los_artistas() {
        // 10 de uno y 10 de otro: barajando sin más salen varias seguidas del mismo;
        // repartidas, casi siempre se van turnando
        let canciones: Vec<Cancion> = (0..20)
            .map(|numero| {
                let artista = if numero < 10 { "a" } else { "b" };
                de(artista, &numero.to_string())
            })
            .collect();
        for semilla in 1..20 {
            let mezcladas = repartir(canciones.clone(), &mut Azar::con_semilla(semilla));
            let mas_seguidas = mezcladas
                .chunk_by(|una, otra| una.artista == otra.artista)
                .map(<[Cancion]>::len)
                .max()
                .unwrap();
            assert!(
                mas_seguidas <= 2,
                "semilla {semilla}: {mas_seguidas} seguidas"
            );
        }
    }

    #[test]
    fn retrocede_hasta_la_primera_y_ahi_se_queda() {
        let mut cola = cola_de_tres();
        cola.actual = 1;
        assert!(cola.retroceder());
        assert!(!cola.retroceder());
        assert_eq!(cola.actual, 0);
    }

    #[test]
    fn ir_a_una_que_no_existe_no_hace_nada() {
        let mut cola = cola_de_tres();
        assert!(cola.ir_a(2));
        assert!(!cola.ir_a(3));
        assert_eq!(cola.actual, 2);
    }

    #[test]
    fn encuentra_la_cancion_por_su_id() {
        let cola = cola_de_tres();
        assert_eq!(posicion_de(&cola.canciones, "dos"), Some(1));
        assert_eq!(posicion_de(&cola.canciones, "cuatro"), None);
    }

    #[test]
    fn la_siguiente_es_la_de_despues() {
        let mut cola = cola_de_tres();
        assert_eq!(
            cola.siguiente(Repetir::No)
                .map(|c| c
                    .titulo
                    .as_str()),
            Some("dos")
        );
        cola.actual = 2;
        assert!(
            cola.siguiente(Repetir::No)
                .is_none()
        );
    }

    #[test]
    fn una_cancion_suelta_sigue_con_su_radio() {
        let mut cola = Cola::de_una(cancion("uno"));
        assert_eq!(cola.cancion_suelta(), Some("uno"));

        cola.sumar_radio(vec![
            cancion("dos"),
            cancion("tres"),
        ]);
        assert_eq!(
            cola.canciones
                .len(),
            3
        );
        assert_eq!(cola.actual, 0);
        assert_eq!(
            cola.tipo
                .as_deref(),
            Some("Radio")
        );
        assert_eq!(
            cola.titulo
                .as_deref(),
            Some("Radio de «uno»")
        );
        // Ya no es suelta: no se le pide otra radio
        assert_eq!(cola.cancion_suelta(), None);
    }

    #[test]
    fn un_album_no_es_una_cancion_suelta() {
        assert_eq!(cola_de_tres().cancion_suelta(), None);
        let mut album_de_una = Cola::de_una(cancion("uno"));
        album_de_una.titulo = Some("Sencillo".into());
        assert_eq!(album_de_una.cancion_suelta(), None);
    }

    fn cola_de(cuantas: usize) -> Cola {
        Cola {
            canciones: (0..cuantas)
                .map(|numero| cancion(&numero.to_string()))
                .collect(),
            ..Cola::default()
        }
    }

    fn radio(ids: &[&str]) -> Vec<Cancion> {
        ids.iter()
            .map(|id| cancion(id))
            .collect()
    }

    #[test]
    fn las_parecidas_entran_cada_tres_sin_tocar_la_siguiente() {
        let mut cola = cola_de(8);
        cola.actual = 1;
        cola.meter_parecidas(radio(&[
            "a", "b", "c", "d",
        ]));
        // Suena la 1; la 2 es la siguiente; después de cada tres viene una parecida.
        // Para la tercera ya no quedan tres de la lista: no entra.
        assert_eq!(
            ids(&cola),
            [
                "0", "1", "2", "3", "4", "a", "5", "6", "7", "b"
            ]
        );
        assert!(cola.es_parecida(&cancion("a")));
        assert!(!cola.es_parecida(&cancion("4")));
    }

    #[test]
    fn no_entran_parecidas_que_ya_estan_en_la_cola() {
        let mut cola = cola_de(8);
        cola.meter_parecidas(radio(&[
            "5", "a", "a", "b",
        ]));
        assert_eq!(
            ids(&cola),
            [
                "0", "1", "2", "3", "a", "4", "5", "6", "b", "7"
            ]
        );
        // La "5" ya era de la lista: no queda marcada como parecida
        assert!(!cola.es_parecida(&cancion("5")));
    }

    #[test]
    fn sacar_las_parecidas_deja_las_que_ya_sonaron() {
        let mut cola = cola_de(8);
        cola.meter_parecidas(radio(&[
            "a", "b",
        ]));
        // Ya sonó la "a" y suena la que le sigue
        cola.actual = 5;
        cola.sacar_parecidas();
        assert_eq!(
            ids(&cola),
            [
                "0", "1", "2", "3", "a", "4", "5", "6", "7"
            ]
        );
        assert_eq!(
            cola.actual()
                .map(|c| c
                    .titulo
                    .as_str()),
            Some("4")
        );
        assert!(!cola.es_parecida(&cancion("a")));
    }

    #[test]
    fn una_parecida_que_llega_con_la_lista_es_de_la_lista() {
        let mut cola = cola_de(8);
        cola.meter_parecidas(radio(&[
            "a", "b",
        ]));
        cola.llegan_de_la_lista(&radio(&[
            "9", "b",
        ]));
        assert_eq!(
            ids(&cola),
            [
                "0", "1", "2", "3", "a", "4", "5", "6", "7"
            ]
        );
        assert!(!cola.es_parecida(&cancion("b")));
        assert!(cola.es_parecida(&cancion("a")));
    }

    #[test]
    fn una_cola_vacia_no_tiene_actual() {
        let cola = Cola::default();
        assert!(
            cola.actual()
                .is_none()
        );
        assert!(!cola.hay_siguiente(Repetir::Todas));
        assert!(!cola.hay_anterior());
    }
}
