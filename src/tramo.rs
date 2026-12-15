// Repetir de A a B: un pedazo de la canción que suena, una y otra vez. Se marca con el
// clic derecho en la barra de progreso ("Repetir desde aquí" / "hasta aquí"); es de esa
// canción y se borra cuando suena otra (ver app/reproduccion.rs).
//
// Aquí solo están las cuentas: dónde empieza, dónde termina y cuándo volver. Quien
// vuelve (adelantando el motor al inicio) es la app, cada vez que mira el audio.

use std::time::Duration;

use crate::cancion::Origen;

/// El tramo más corto que se repite: uno más corto sonaría a disco rayado
pub const LARGO_MINIMO: Duration = Duration::from_secs(2);

/// Lo que se deja antes del final, por si la vuelta llega un poquito tarde: así la
/// canción no alcanza a terminar (y a pasar a la siguiente)
const MARGEN_FINAL: Duration = Duration::from_millis(500);

/// Un pedazo de la canción `origen`: desde `desde` (su principio, mientras no se marque
/// otro) hasta `hasta`. Se repite una vez que tiene fin.
#[derive(Clone, Debug, PartialEq)]
pub struct Tramo {
    pub origen: Origen,
    pub desde: Duration,
    pub hasta: Option<Duration>,
}

impl Tramo {
    /// Un tramo nuevo de la canción, sin marcas todavía (de principio a fin)
    pub fn de(origen: Origen) -> Self {
        Self {
            origen,
            desde: Duration::ZERO,
            hasta: None,
        }
    }

    /// Empieza en `en`. Un fin que quedaría antes, o demasiado cerca, se borra.
    pub fn empezar_en(&mut self, en: Duration) {
        self.desde = en;
        if self
            .hasta
            .is_some_and(|hasta| hasta < self.desde + LARGO_MINIMO)
        {
            self.hasta = None;
        }
    }

    /// Termina en `en`. Un inicio que quedaría después, o demasiado cerca, vuelve al
    /// principio de la canción; un fin pegado al principio no es tramo.
    pub fn terminar_en(&mut self, en: Duration) {
        if en < self.desde + LARGO_MINIMO {
            self.desde = Duration::ZERO;
        }
        self.hasta = (en >= LARGO_MINIMO).then_some(en);
    }

    /// Dónde termina de verdad, sin pasarse de `tope` (ver `tope`). `None` si no tiene
    /// fin o si, recortado, queda muy corto para repetirse.
    pub fn fin(&self, tope: Duration) -> Option<Duration> {
        let fin = self
            .hasta?
            .min(tope);
        (fin >= self.desde + LARGO_MINIMO).then_some(fin)
    }

    /// Adónde volver si va en `posicion`: al inicio, una vez que llegó al fin
    pub fn volver_desde(&self, posicion: Duration, tope: Duration) -> Option<Duration> {
        self.fin(tope)
            .filter(|&fin| posicion >= fin)
            .map(|_| self.desde)
    }
}

/// Lo más tarde que puede terminar un tramo en una canción de `duracion`: antes de que
/// empiece el crossfade (que dura `crossfade` de reloj, o sea más canción si va más
/// rápida) y con un margen. Una canción que no alcanza para dos crossfades no se cruza.
pub fn tope(duracion: Duration, crossfade: Duration, velocidad: f32) -> Duration {
    let cruce = crossfade.mul_f32(velocidad.max(0.1));
    let cruce = if duracion > cruce * 2 {
        cruce
    } else {
        Duration::ZERO
    };
    duracion.saturating_sub(cruce + MARGEN_FINAL.mul_f32(velocidad.max(0.1)))
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    fn s(segundos: f32) -> Duration {
        Duration::from_secs_f32(segundos)
    }

    fn tramo() -> Tramo {
        Tramo::de(Origen::YouTube("x".into()))
    }

    /// Una canción de 3 minutos sin crossfade
    const TOPE: Duration = Duration::from_secs(180);

    #[test]
    fn se_repite_cuando_tiene_fin() {
        let mut tramo = tramo();
        tramo.empezar_en(s(30.0));
        assert_eq!(
            tramo.volver_desde(s(200.0), TOPE),
            None,
            "solo inicio: no se repite"
        );
        tramo.terminar_en(s(45.0));
        assert_eq!(tramo.volver_desde(s(44.9), TOPE), None);
        assert_eq!(tramo.volver_desde(s(45.0), TOPE), Some(s(30.0)));
        assert_eq!(tramo.volver_desde(s(50.0), TOPE), Some(s(30.0)));
    }

    #[test]
    fn solo_con_fin_se_repite_desde_el_principio() {
        let mut tramo = tramo();
        tramo.terminar_en(s(20.0));
        assert_eq!(tramo.volver_desde(s(20.0), TOPE), Some(Duration::ZERO));
    }

    #[test]
    fn un_inicio_despues_del_fin_borra_el_fin() {
        let mut tramo = tramo();
        tramo.terminar_en(s(40.0));
        tramo.empezar_en(s(39.0));
        assert_eq!(tramo.hasta, None, "a menos de 2 s del fin");
        tramo.terminar_en(s(60.0));
        tramo.empezar_en(s(70.0));
        assert_eq!(tramo.hasta, None);
        assert_eq!(tramo.desde, s(70.0));
    }

    #[test]
    fn un_fin_antes_del_inicio_lleva_el_inicio_al_principio() {
        let mut tramo = tramo();
        tramo.empezar_en(s(60.0));
        tramo.terminar_en(s(30.0));
        assert_eq!((tramo.desde, tramo.hasta), (Duration::ZERO, Some(s(30.0))));
        // Pegado al principio no es tramo
        tramo.terminar_en(s(1.0));
        assert_eq!(tramo.hasta, None);
    }

    #[test]
    fn el_fin_no_se_mete_en_el_crossfade() {
        let tope = tope(s(180.0), s(6.0), 1.0);
        assert_eq!(tope, s(173.5));
        let mut tramo = tramo();
        tramo.empezar_en(s(150.0));
        tramo.terminar_en(s(179.0));
        assert_eq!(tramo.fin(tope), Some(s(173.5)));
        assert_eq!(tramo.volver_desde(s(173.5), tope), Some(s(150.0)));
        // Recortado queda muy corto: no se repite
        tramo.empezar_en(s(172.0));
        assert_eq!(tramo.fin(tope), None);
    }

    #[test]
    fn el_tope_mira_la_velocidad_y_las_canciones_cortas() {
        // Al doble, 6 s de crossfade son 12 s de canción (y el margen, 1 s)
        assert_eq!(tope(s(180.0), s(6.0), 2.0), s(167.0));
        // Sin crossfade: solo el margen
        assert_eq!(tope(s(180.0), Duration::ZERO, 1.0), s(179.5));
        // Una de 10 s con 6 de crossfade no se cruza
        assert_eq!(tope(s(10.0), s(6.0), 1.0), s(9.5));
    }
}
