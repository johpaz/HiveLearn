//! Escenografía de cada isla con modelos de Polyfork. Puro y determinista: la misma isla siempre se viste
//! igual. Las piezas van en un anillo fuera de las celdas, nunca en los pasillos de los puentes (±x), y las
//! altas se quedan al fondo (z negativo) para no tapar las celdas a la cámara, que mira desde +z.

use crate::program::LevelKind;
use crate::render::models::ModelId;
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prop {
    pub model: ModelId,
    pub x: f32,
    pub z: f32,
    /// Giro sobre el eje vertical.
    pub yaw: f32,
    /// Altura con la que se dibuja (el modelo se escala hasta medirla).
    pub height: f32,
}

/// Ancho libre, a cada lado del eje x, que se deja a los puentes.
pub const CORRIDOR: f32 = 1.4;
/// Cuánto más allá del borde de las celdas llega el suelo de la isla.
pub const APRON: f32 = 2.7;

/// Pieza, ángulo en grados (0 = +x, 90 = hacia la cámara, 270 = al fondo), distancia más allá del borde y altura.
type Slot = (ModelId, f32, f32, f32);

const LEARNING_A: &[Slot] = &[
    (ModelId::HabitatDome, 262.0, 1.5, 2.3),
    (ModelId::AntennaMast, 218.0, 1.2, 2.8),
    (ModelId::SolarArray, 318.0, 1.3, 1.0),
    (ModelId::CargoCrate, 62.0, 0.9, 0.55),
    (ModelId::Canister, 80.0, 1.0, 0.6),
    (ModelId::Beacon, 128.0, 0.9, 0.8),
];
const LEARNING_B: &[Slot] = &[
    (ModelId::CommandCenter, 275.0, 1.6, 2.6),
    (ModelId::CommsDish, 225.0, 1.2, 1.5),
    (ModelId::Floodlight, 322.0, 1.1, 2.4),
    (ModelId::Crystal, 110.0, 1.0, 0.7),
    (ModelId::CargoCrate, 55.0, 1.0, 0.55),
    (ModelId::Beacon, 140.0, 0.9, 0.8),
];
const REINFORCEMENT: &[Slot] = &[
    (ModelId::Workbench, 250.0, 1.1, 1.0),
    (ModelId::BatteryBank, 292.0, 1.2, 1.3),
    (ModelId::Floodlight, 215.0, 1.1, 2.6),
    (ModelId::Floodlight, 325.0, 1.1, 2.6),
    (ModelId::Canister, 70.0, 0.9, 0.6),
    (ModelId::CargoCrate, 118.0, 1.0, 0.55),
];
const FINAL: &[Slot] = &[
    (ModelId::StationHub, 270.0, 1.9, 3.0),
    (ModelId::Honeycomb, 222.0, 1.3, 2.4),
    (ModelId::Honeycomb, 318.0, 1.3, 2.4),
    (ModelId::Crystal, 60.0, 0.9, 0.8),
    (ModelId::Crystal, 120.0, 0.9, 0.8),
    (ModelId::Beacon, 90.0, 1.2, 0.8),
];

/// Las piezas de una isla de centro (`cx`, `cz`) cuyas celdas llegan hasta `radius`. En calidad baja, la mitad.
pub fn island_props(
    kind: LevelKind,
    index: usize,
    cx: f32,
    cz: f32,
    radius: f32,
    high: bool,
) -> Vec<Prop> {
    let slots = match kind {
        LevelKind::Final => FINAL,
        LevelKind::Reinforcement => REINFORCEMENT,
        LevelKind::Learning => {
            if index % 2 == 0 {
                LEARNING_A
            } else {
                LEARNING_B
            }
        }
    };
    let take = if high {
        slots.len()
    } else {
        slots.len().div_ceil(2)
    };
    slots
        .iter()
        .take(take)
        .enumerate()
        .map(|(i, (model, degrees, out, height))| {
            let a = degrees.to_radians();
            let r = radius + out;
            // Un giro propio por pieza, estable, para que dos islas iguales no queden calcadas.
            let yaw = -a + PI / 2.0 + ((index * 7 + i * 3) % 5) as f32 * 0.12 - 0.24;
            Prop {
                model: *model,
                x: cx + r * a.cos(),
                z: cz + r * a.sin(),
                yaw,
                height: *height,
            }
        })
        .collect()
}

/// Cuerpos lejanos del fondo: asteroides repartidos alrededor y por debajo del mapa. `span` es su ancho en x.
pub fn backdrop(span: f32, high: bool) -> Vec<(ModelId, [f32; 3], f32, f32)> {
    let count = if high { 14 } else { 6 };
    (0..count)
        .map(|i| {
            // Dispersión estable: parte fraccionaria de un seno, distinta para cada roca y cada magnitud.
            let h = |k: f32| {
                ((i as f32 * 12.9898 + k * 78.233).sin() * 43758.547)
                    .fract()
                    .abs()
            };
            let model = [
                ModelId::AsteroidLarge,
                ModelId::AsteroidMedium,
                ModelId::AsteroidSmall,
                ModelId::AsteroidMedium,
            ][i % 4];
            let x = -22.0 + h(1.0) * (span + 44.0);
            // Detrás de las islas y a los lados, nunca entre la cámara y las celdas.
            let z = -16.0 - h(2.0) * 34.0;
            let y = -10.0 + h(3.0) * 17.0;
            (model, [x, y, z], 1.4 + h(4.0) * 3.6, h(5.0) * 6.28)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [LevelKind; 3] = [
        LevelKind::Learning,
        LevelKind::Reinforcement,
        LevelKind::Final,
    ];

    #[test]
    fn props_stay_outside_the_cells_and_on_the_island_floor() {
        for kind in KINDS {
            for index in 0..4 {
                for p in island_props(kind, index, 10.0, 3.0, 4.5, true) {
                    let d = (p.x - 10.0).hypot(p.z - 3.0);
                    assert!(d > 4.5 + 0.5, "{:?} pisa las celdas ({d})", p.model);
                    assert!(d < 4.5 + APRON, "{:?} se sale del suelo ({d})", p.model);
                }
            }
        }
    }

    #[test]
    fn the_bridge_corridors_stay_clear() {
        for kind in KINDS {
            for index in 0..4 {
                for p in island_props(kind, index, 0.0, 0.0, 4.5, true) {
                    assert!(
                        p.z.abs() > CORRIDOR,
                        "{:?} bloquea el pasillo del puente (z = {})",
                        p.model,
                        p.z
                    );
                }
            }
        }
    }

    #[test]
    fn tall_pieces_stay_at_the_back_so_they_never_hide_the_cells() {
        for kind in KINDS {
            for index in 0..4 {
                for p in island_props(kind, index, 0.0, 0.0, 4.5, true) {
                    if p.height > 1.2 {
                        assert!(
                            p.z < 0.0,
                            "{:?} (alto {}) está delante de las celdas",
                            p.model,
                            p.height
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn it_is_deterministic_and_low_quality_uses_fewer_pieces() {
        let a = island_props(LevelKind::Learning, 2, 20.0, 0.0, 4.0, true);
        assert_eq!(
            a,
            island_props(LevelKind::Learning, 2, 20.0, 0.0, 4.0, true)
        );
        assert!(island_props(LevelKind::Learning, 2, 20.0, 0.0, 4.0, false).len() < a.len());
        assert_ne!(
            island_props(LevelKind::Learning, 1, 0.0, 0.0, 4.0, true)[0].model,
            a[0].model,
            "islas vecinas alternan de conjunto"
        );
    }

    #[test]
    fn the_final_island_gets_the_station_and_the_honeycomb() {
        let props = island_props(LevelKind::Final, 3, 0.0, 0.0, 4.0, true);
        assert!(props.iter().any(|p| p.model == ModelId::StationHub));
        assert_eq!(
            props
                .iter()
                .filter(|p| p.model == ModelId::Honeycomb)
                .count(),
            2
        );
    }

    #[test]
    fn the_backdrop_sits_behind_the_map() {
        let rocks = backdrop(30.0, true);
        assert_eq!(rocks.len(), 14);
        assert!(rocks.iter().all(|(_, p, s, _)| p[2] < -10.0 && *s > 1.0));
        let spread = rocks
            .iter()
            .map(|(_, p, _, _)| p[1])
            .fold(f32::MIN, f32::max)
            - rocks
                .iter()
                .map(|(_, p, _, _)| p[1])
                .fold(f32::MAX, f32::min);
        assert!(spread > 6.0, "repartidas en altura, no en fila ({spread})");
        assert_eq!(backdrop(30.0, false).len(), 6);
        assert_eq!(rocks, backdrop(30.0, true));
    }
}
