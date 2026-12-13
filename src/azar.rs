// Números al azar para mezclar la cola, sin traer un crate para eso.
//
// Es xorshift64* (Marsaglia y Vigna): rápido, chico y lo bastante parejo para barajar
// canciones. No sirve para nada de seguridad. La semilla sale del reloj, así que cada
// mezcla es distinta; en las pruebas se le da una fija para que salgan siempre iguales.

use std::time::{SystemTime, UNIX_EPOCH};

pub struct Azar {
    estado: u64,
}

impl Azar {
    /// Con una semilla del reloj (los nanosegundos de ahora)
    pub fn del_reloj() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |desde| desde.as_nanos() as u64);
        Self::con_semilla(nanos)
    }

    /// Con una semilla fija (0 no sirve para xorshift: se cambia por otra)
    pub fn con_semilla(semilla: u64) -> Self {
        Self {
            estado: if semilla == 0 {
                0x9e37_79b9_7f4a_7c15
            } else {
                semilla
            },
        }
    }

    pub fn siguiente(&mut self) -> u64 {
        let mut x = self.estado;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.estado = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// Un número entre 0.0 (incluido) y 1.0 (sin incluir)
    pub fn fraccion(&mut self) -> f64 {
        // Los 53 bits de arriba: los que caben exactos en un f64
        (self.siguiente() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Un número de 0 a `tope - 1` (`tope` mayor que 0)
    pub fn menor_que(&mut self, tope: usize) -> usize {
        (self.fraccion() * tope as f64) as usize
    }

    /// Baraja la lista (Fisher-Yates: cada orden igual de probable)
    pub fn barajar<T>(&mut self, lista: &mut [T]) {
        for i in (1..lista.len()).rev() {
            lista.swap(i, self.menor_que(i + 1));
        }
    }
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_misma_semilla_da_lo_mismo() {
        let mut uno = Azar::con_semilla(42);
        let mut otro = Azar::con_semilla(42);
        for _ in 0..10 {
            assert_eq!(uno.siguiente(), otro.siguiente());
        }
    }

    #[test]
    fn las_fracciones_quedan_entre_cero_y_uno() {
        let mut azar = Azar::con_semilla(7);
        for _ in 0..1000 {
            let fraccion = azar.fraccion();
            assert!((0.0..1.0).contains(&fraccion));
        }
    }

    #[test]
    fn barajar_no_pierde_ni_repite() {
        let mut azar = Azar::con_semilla(3);
        let mut lista: Vec<u32> = (0..50).collect();
        azar.barajar(&mut lista);
        assert_ne!(lista, (0..50).collect::<Vec<_>>());
        lista.sort();
        assert_eq!(lista, (0..50).collect::<Vec<_>>());
    }

    #[test]
    fn la_semilla_cero_igual_sirve() {
        let mut azar = Azar::con_semilla(0);
        assert_ne!(azar.siguiente(), 0);
    }
}
