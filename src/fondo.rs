// El fondo animado: los colores de la portada, moviéndose despacio.
//
// ytm-rs (backdrop.rs) dibuja la portada borroneada con un shader propio en la GPU.
// Aquí lo hacemos más simple y liviano, con lo que GPUI ya trae: dos degradados
// con los colores dominantes de la portada, que van girando de a poco. No necesita
// shaders ni texturas grandes, y con la NVIDIA de la casa no hay riesgo de parpadeo.
//
// Los colores se sacan una vez por portada, en segundo plano: la imagen se achica a
// 24×24, se juntan los píxeles parecidos y se eligen los más presentes (con un
// empujoncito a los más vivos, para que no ganen siempre el blanco o el negro).
// Después se oscurecen, para que el texto blanco se siga leyendo encima.

use gpui::{Div, Rgba, div, linear_color_stop, linear_gradient, prelude::*};

use crate::tema;

/// Cuántos colores tiene una paleta
const COLORES: usize = 3;

/// Lado de la imagen achicada de donde se sacan los colores
const LADO: u32 = 24;

/// Qué tan distintos tienen que ser dos colores elegidos (distancia en RGB, 0-441)
const DISTINTOS: f32 = 60.0;

/// Qué tan claro puede quedar un color del fondo (luminancia de 0 a 1)
const LUZ_MAXIMA: f32 = 0.22;

/// Cuántos grados gira el degradado por segundo (una vuelta cada 2 minutos)
const GRADOS_POR_SEGUNDO: f32 = 3.0;

// ---- La paleta -----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paleta {
    pub colores: [Rgba; COLORES],
}

impl Paleta {
    /// La de siempre, con los colores de la app (mientras no llega la portada)
    pub fn por_defecto() -> Self {
        Self {
            colores: [
                tema::fondo_barras(),
                tema::superficie(),
                oscurecer(tema::acento()),
            ],
        }
    }

    /// Saca la paleta de los bytes de una portada (JPEG, PNG o WebP).
    /// Decodifica una imagen: se llama en segundo plano.
    pub fn de_imagen(bytes: &[u8]) -> Option<Self> {
        let imagen = image::load_from_memory(bytes).ok()?;
        let chica = image::imageops::thumbnail(&imagen.to_rgb8(), LADO, LADO);
        let pixeles: Vec<[u8; 3]> = chica
            .pixels()
            .map(|pixel| pixel.0)
            .collect();
        let dominantes = colores_dominantes(&pixeles, COLORES);
        let primero = *dominantes.first()?;

        // Si la portada tiene menos colores distintos, se repite el primero
        let mut colores = [rgba(primero); COLORES];
        for (lugar, color) in colores
            .iter_mut()
            .zip(dominantes)
        {
            *lugar = rgba(color);
        }
        Some(Self {
            colores: colores.map(oscurecer),
        })
    }
}

/// Los colores más presentes de una imagen, de más a menos, sin repetir parecidos
pub fn colores_dominantes(pixeles: &[[u8; 3]], cuantos: usize) -> Vec<[u8; 3]> {
    // Juntar los píxeles parecidos: 16 tonos por canal (4 bits)
    let mut grupos: std::collections::HashMap<(u8, u8, u8), (u32, [u32; 3])> = Default::default();
    for &[
        rojo,
        verde,
        azul,
    ] in pixeles
    {
        let grupo = grupos
            .entry((rojo >> 4, verde >> 4, azul >> 4))
            .or_insert((0, [0; 3]));
        grupo.0 += 1;
        grupo.1[0] += u32::from(rojo);
        grupo.1[1] += u32::from(verde);
        grupo.1[2] += u32::from(azul);
    }

    // El color promedio de cada grupo, con su puntaje: cuántos píxeles tiene,
    // un poco más si es vivo (si no, casi siempre ganarían el blanco y el negro)
    let mut candidatos: Vec<([u8; 3], f32)> = grupos
        .values()
        .map(|&(cuantos_pixeles, suma)| {
            let color = suma.map(|canal| (canal / cuantos_pixeles) as u8);
            let puntaje = cuantos_pixeles as f32 * (0.4 + saturacion(color));
            (color, puntaje)
        })
        .collect();
    candidatos.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
    });

    let mut elegidos: Vec<[u8; 3]> = Vec::new();
    for (color, _) in candidatos {
        let es_distinto = elegidos
            .iter()
            .all(|otro| distancia(*otro, color) >= DISTINTOS);
        if es_distinto {
            elegidos.push(color);
        }
        if elegidos.len() == cuantos {
            break;
        }
    }
    elegidos
}

/// Qué tan vivo es un color: 0 gris, 1 puro
fn saturacion(
    [
        rojo,
        verde,
        azul,
    ]: [u8; 3],
) -> f32 {
    let mayor = rojo
        .max(verde)
        .max(azul);
    let menor = rojo
        .min(verde)
        .min(azul);
    if mayor == 0 {
        0.0
    } else {
        f32::from(mayor - menor) / f32::from(mayor)
    }
}

fn distancia(a: [u8; 3], b: [u8; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(&x, y)| (f32::from(x) - f32::from(y)).powi(2))
        .sum::<f32>()
        .sqrt()
}

fn rgba(
    [
        rojo,
        verde,
        azul,
    ]: [u8; 3],
) -> Rgba {
    Rgba {
        r: f32::from(rojo) / 255.0,
        g: f32::from(verde) / 255.0,
        b: f32::from(azul) / 255.0,
        a: 1.0,
    }
}

/// Oscurece un color hasta `LUZ_MAXIMA`, para que el texto blanco se lea encima.
/// Los que ya son oscuros quedan igual.
pub fn oscurecer(color: Rgba) -> Rgba {
    let luz = luminancia(color);
    if luz <= LUZ_MAXIMA {
        return color;
    }
    let factor = LUZ_MAXIMA / luz;
    Rgba {
        r: color.r * factor,
        g: color.g * factor,
        b: color.b * factor,
        a: color.a,
    }
}

/// Qué tan claro se ve un color (la fórmula de siempre, que pesa más el verde)
fn luminancia(color: Rgba) -> f32 {
    0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
}

// ---- El movimiento -------------------------------------------------------------

/// El ángulo del degradado (en grados, de 0 a 360) a los `segundos` de empezar
pub fn angulo(segundos: f32) -> f32 {
    (segundos * GRADOS_POR_SEGUNDO).rem_euclid(360.0)
}

/// El fondo: un degradado de los dos primeros colores y, encima, otro del tercero
/// a transparente que gira para el otro lado. `segundos` lo mueve; la vista se
/// redibuja cinco veces por segundo mientras suena (y se queda quieta en pausa).
pub fn dibujar(paleta: &Paleta, segundos: f32) -> Div {
    let [
        primero,
        segundo,
        tercero,
    ] = paleta.colores;
    let transparente = Rgba { a: 0.0, ..tercero };

    div()
        .size_full()
        .bg(linear_gradient(
            angulo(segundos),
            linear_color_stop(primero, 0.0),
            linear_color_stop(segundo, 1.0),
        ))
        .child(
            div()
                .size_full()
                .bg(linear_gradient(
                    angulo(-segundos * 1.7 + 90.0),
                    linear_color_stop(tercero, 0.0),
                    linear_color_stop(transparente, 0.8),
                )),
        )
}

// ---- Pruebas -------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;

    const ROJO: [u8; 3] = [
        200, 30, 30,
    ];
    const AZUL: [u8; 3] = [
        30, 30, 200,
    ];
    const BLANCO: [u8; 3] = [
        250, 250, 250,
    ];

    #[test]
    fn el_color_que_mas_hay_va_primero() {
        let mut pixeles = vec![ROJO; 60];
        pixeles.extend([AZUL; 30]);
        let dominantes = colores_dominantes(&pixeles, 3);
        assert_eq!(
            dominantes,
            vec![
                ROJO, AZUL,
            ]
        );
    }

    #[test]
    fn los_parecidos_cuentan_como_uno() {
        // Dos rojos casi iguales y un azul: salen dos colores, no tres
        let mut pixeles = vec![ROJO; 40];
        pixeles.extend(
            [[
                205, 35, 28,
            ]; 40],
        );
        pixeles.extend([AZUL; 10]);
        assert_eq!(colores_dominantes(&pixeles, 3).len(), 2);
    }

    #[test]
    fn un_color_vivo_le_gana_a_un_poco_mas_de_blanco() {
        // 50 blancos contra 40 rojos: el rojo es más vivo y gana
        let mut pixeles = vec![BLANCO; 50];
        pixeles.extend([ROJO; 40]);
        assert_eq!(colores_dominantes(&pixeles, 1), vec![ROJO]);
    }

    #[test]
    fn sin_pixeles_no_hay_colores() {
        assert!(colores_dominantes(&[], 3).is_empty());
    }

    #[test]
    fn oscurecer_deja_los_colores_bajo_el_limite() {
        let blanco = rgba(BLANCO);
        assert!(luminancia(oscurecer(blanco)) <= LUZ_MAXIMA + 0.001);
        // Uno que ya es oscuro queda igual
        let oscuro = rgba([
            20, 20, 30,
        ]);
        assert_eq!(oscurecer(oscuro), oscuro);
    }

    #[test]
    fn el_angulo_da_la_vuelta() {
        assert_eq!(angulo(0.0), 0.0);
        assert_eq!(angulo(10.0), 30.0);
        // A los 2 minutos vuelve al principio
        assert!(angulo(120.0) < 0.001);
        // Hacia atrás también queda entre 0 y 360
        assert_eq!(angulo(-10.0), 330.0);
    }

    #[test]
    fn una_imagen_de_verdad_da_su_color() {
        // Un PNG rojo de 4×4, armado en memoria
        let mut png = Vec::new();
        let imagen = image::RgbImage::from_pixel(4, 4, image::Rgb(ROJO));
        image::DynamicImage::ImageRgb8(imagen)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();

        let paleta = Paleta::de_imagen(&png).unwrap();
        let color = paleta.colores[0];
        // Sigue siendo rojo (más oscuro)
        assert!(color.r > color.g * 3.0 && color.r > color.b * 3.0);
    }
}
