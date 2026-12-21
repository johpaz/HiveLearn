//! Dimensionado del programa a partir de lo declarado. Determinista y sin modelo: el Arquitecto puede variar
//! ±1 nodo por nivel, nunca salirse de estos límites. Port de `program/sizing.ts` (alumno adulto).

use super::def::{Intent, Sizing, MAX_NODES_PER_LEVEL, MAX_NODES_TOTAL, MIN_NODES_PER_LEVEL};

/// Minutos por nodo para un adulto (la app de escritorio no maneja cuentas de menores).
const MINUTES_PER_NODE: u32 = 10;

pub fn size_program(intent: &Intent) -> Sizing {
    let base = ((intent.minutes as f32 / MINUTES_PER_NODE as f32).round() as i32)
        .clamp(MIN_NODES_PER_LEVEL as i32, 5);
    let levels = match intent.minutes {
        ..=15 => 2,
        16..=30 => 3,
        31..=45 => 4,
        _ => 5,
    };
    let mut per_level = vec![base; levels];
    // Poca energía: cargas más livianas en todos los niveles.
    if intent.energy == "baja" {
        per_level.iter_mut().for_each(|n| *n -= 1);
    }
    // Conocimiento previo: el nivel introductorio pide menos.
    if intent.prior_knowledge != "ninguno" {
        per_level[0] -= 1;
    }
    let mut sizes: Vec<usize> = per_level
        .into_iter()
        .map(|n| n.clamp(MIN_NODES_PER_LEVEL as i32, MAX_NODES_PER_LEVEL as i32) as usize)
        .collect();
    // Tope global de nodos: se recorta desde los últimos niveles.
    let mut total: usize = sizes.iter().sum();
    for size in sizes.iter_mut().rev() {
        if total <= MAX_NODES_TOTAL {
            break;
        }
        let cut = (total - MAX_NODES_TOTAL).min(*size - MIN_NODES_PER_LEVEL);
        *size -= cut;
        total -= cut;
    }
    Sizing {
        levels,
        nodes_per_level: sizes,
        minutes_per_node: MINUTES_PER_NODE,
    }
}

/// Cuántos nodos admite un nivel: lo dimensionado ±1, dentro de los límites globales.
pub fn allowed_nodes(sizing: &Sizing, level: usize) -> (usize, usize) {
    let planned = sizing
        .nodes_per_level
        .get(level.min(sizing.nodes_per_level.len().saturating_sub(1)))
        .copied()
        .unwrap_or(MIN_NODES_PER_LEVEL);
    (
        MIN_NODES_PER_LEVEL.max(planned.saturating_sub(1)),
        MAX_NODES_PER_LEVEL.min(planned + 1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intent(minutes: u32, energy: &str, prior: &str) -> Intent {
        Intent {
            topic: "t".into(),
            goal: "g".into(),
            minutes,
            energy: energy.into(),
            prior_knowledge: prior.into(),
            style: "balanceado".into(),
        }
    }

    #[test]
    fn more_time_means_more_levels_and_nodes() {
        assert_eq!(
            size_program(&intent(15, "media", "ninguno")).nodes_per_level,
            vec![2, 2]
        );
        assert_eq!(
            size_program(&intent(30, "media", "ninguno")).nodes_per_level,
            vec![3, 3, 3]
        );
        assert_eq!(
            size_program(&intent(45, "media", "ninguno")).nodes_per_level,
            vec![5, 5, 5, 5],
            "4,5 redondea a 5 y 20 nodos caben justo"
        );
        let hour = size_program(&intent(60, "media", "ninguno"));
        assert_eq!(hour.levels, 5);
        assert_eq!(
            hour.nodes_per_level.iter().sum::<usize>(),
            MAX_NODES_TOTAL,
            "5×5 se recorta al tope global"
        );
        assert!(
            hour.nodes_per_level[0] >= hour.nodes_per_level[4],
            "el recorte empieza por los últimos niveles"
        );
    }

    #[test]
    fn low_energy_and_prior_knowledge_lighten_the_load() {
        assert_eq!(
            size_program(&intent(30, "baja", "ninguno")).nodes_per_level,
            vec![2, 2, 2]
        );
        assert_eq!(
            size_program(&intent(45, "media", "algo")).nodes_per_level[0],
            4
        );
        assert_eq!(
            size_program(&intent(15, "baja", "bastante")).nodes_per_level,
            vec![2, 2],
            "nunca menos del mínimo"
        );
    }

    #[test]
    fn a_level_accepts_its_planned_size_plus_or_minus_one() {
        let sizing = size_program(&intent(30, "media", "ninguno"));
        assert_eq!(allowed_nodes(&sizing, 0), (2, 4));
        assert_eq!(
            allowed_nodes(&sizing, 9),
            (2, 4),
            "un nivel insertado después usa el último tamaño"
        );
        let big = Sizing {
            levels: 1,
            nodes_per_level: vec![6],
            minutes_per_node: 10,
        };
        assert_eq!(allowed_nodes(&big, 0), (5, 6));
    }
}
