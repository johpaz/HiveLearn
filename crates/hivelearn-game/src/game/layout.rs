//! Mundo del juego a partir del estado del programa. Todo aquí es puro: cada nivel es una isla de celdas
//! hexagonales (una por nodo más una compuerta, que es el checkpoint) y las islas se encadenan con puentes.
//! El servidor decide el estado; este módulo lo traduce a coordenadas y estados visuales, y calcula qué
//! cambió entre dos estados para animar la adaptación del plan. Port de `game/layout.ts` de la UI web.

use crate::program::{Decision, LevelKind, LevelStatus, Program};
use std::collections::HashMap;

pub const CELL_SIZE: f32 = 1.0;
/// Separación entre centros de isla: deja sitio al suelo con su escenografía (la UI web usa 10, sin escenografía).
pub const ISLAND_GAP: f32 = 23.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    Node,
    Gate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Visual {
    Locked,
    Available,
    Tried,
    Mastered,
    Ready,
    Passed,
    Hold,
    Review,
}

impl Visual {
    pub fn label(self) -> &'static str {
        match self {
            Visual::Locked => "Bloqueada",
            Visual::Available => "Pendiente",
            Visual::Tried => "Para reforzar",
            Visual::Mastered => "Lograda",
            Visual::Ready => "Lista para abrir",
            Visual::Passed => "Superada",
            Visual::Hold => "A reforzar",
            Visual::Review => "En revisión del docente",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub id: String,
    pub kind: CellKind,
    pub level: usize,
    pub level_kind: LevelKind,
    pub x: f32,
    pub z: f32,
    pub visual: Visual,
    pub title: String,
    /// Nodo real (no marcador de posición de un nivel aún sin detallar).
    pub real: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Island {
    pub index: usize,
    pub kind: LevelKind,
    pub title: String,
    pub status: LevelStatus,
    pub x: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bridge {
    /// Nivel al que lleva el puente.
    pub to_level: usize,
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub open: bool,
    pub reinforcement: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub min_x: f32,
    pub max_x: f32,
    pub min_z: f32,
    pub max_z: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    pub islands: Vec<Island>,
    pub cells: Vec<Cell>,
    pub bridges: Vec<Bridge>,
    pub bounds: Bounds,
}

impl World {
    pub fn cell(&self, id: &str) -> Option<&Cell> {
        self.cells.iter().find(|c| c.id == id)
    }
    /// Isla activa (la del nivel en curso), o la primera.
    pub fn active_island(&self) -> usize {
        self.islands
            .iter()
            .find(|i| i.status == LevelStatus::Active)
            .map_or(0, |i| i.index)
    }
}

const DIRECTIONS: [(i32, i32); 6] = [(1, 0), (1, -1), (0, -1), (-1, 0), (-1, 1), (0, 1)];

/// Posiciones axiales en espiral desde el centro: 0, anillo 1 (6), anillo 2 (12)…
pub fn spiral(count: usize) -> Vec<(i32, i32)> {
    let mut out = vec![(0, 0)];
    let mut ring = 1;
    while out.len() < count {
        let (mut q, mut r) = (DIRECTIONS[4].0 * ring, DIRECTIONS[4].1 * ring);
        for (dq, dr) in DIRECTIONS {
            for _ in 0..ring {
                out.push((q, r));
                q += dq;
                r += dr;
            }
        }
        ring += 1;
    }
    out.truncate(count);
    out
}

pub fn axial_to_world(q: i32, r: i32) -> (f32, f32) {
    (
        CELL_SIZE * 3f32.sqrt() * (q as f32 + r as f32 / 2.0),
        CELL_SIZE * 1.5 * r as f32,
    )
}

/// Centro de cada isla: cadena en x con un zigzag suave para que el mapa no sea una recta.
pub fn island_center(index: usize) -> (f32, f32) {
    (
        index as f32 * ISLAND_GAP,
        if index % 2 == 0 { 0.0 } else { 3.0 },
    )
}

/// La compuerta va en el borde de la isla; los nodos, en casillas alternas para que haya que volar de uno a otro.
const GATE_SLOT: (i32, i32) = (3, 0);
const NODE_SPREAD: i32 = 2;

fn node_visual(state: &Program, status: LevelStatus, id: &str) -> Visual {
    let progress = state.progress.get(id);
    if progress.is_some_and(|p| p.mastered) {
        return Visual::Mastered;
    }
    if status == LevelStatus::Outline {
        return Visual::Locked;
    }
    if progress.is_some_and(|p| p.attempts > 0) {
        Visual::Tried
    } else {
        Visual::Available
    }
}

fn gate_visual(state: &Program, level: &crate::program::Level) -> Visual {
    if let Some(c) = &level.checkpoint {
        return match c.decision {
            Decision::Hold => Visual::Hold,
            Decision::TeacherReview => Visual::Review,
            Decision::Advance => Visual::Passed,
        };
    }
    if level.status == LevelStatus::Outline {
        return Visual::Locked;
    }
    let attempted = level.index == state.current_level
        && state.level_progress.total > 0
        && state.level_progress.attempted == state.level_progress.total;
    if attempted {
        Visual::Ready
    } else {
        Visual::Locked
    }
}

pub fn gate_id(level: usize) -> String {
    format!("gate:{level}")
}

pub fn build_world(state: &Program) -> World {
    let mut world = World::default();
    let mut gates = Vec::new();

    for level in &state.levels {
        let center = island_center(level.index);
        world.islands.push(Island {
            index: level.index,
            kind: level.kind,
            title: level.title.clone(),
            status: level.status,
            x: center.0,
            z: center.1,
        });

        let real = !level.nodes.is_empty();
        let count = if real {
            level.nodes.len()
        } else {
            level.planned_nodes.max(1)
        };
        // El hueco de la compuerta se salta para que ningún nodo caiga encima, cualquiera sea el tamaño del nivel.
        let slots: Vec<(i32, i32)> = spiral(count)
            .into_iter()
            .map(|(q, r)| (q * NODE_SPREAD, r * NODE_SPREAD))
            .collect();
        for (i, (q, r)) in slots.into_iter().enumerate() {
            let node = level.nodes.get(i);
            let p = axial_to_world(q, r);
            world.cells.push(Cell {
                id: node.map_or_else(|| format!("L{}:ghost:{i}", level.index), |n| n.id.clone()),
                kind: CellKind::Node,
                level: level.index,
                level_kind: level.kind,
                x: center.0 + p.0,
                z: center.1 + p.1,
                visual: node.map_or(Visual::Locked, |n| node_visual(state, level.status, &n.id)),
                title: node.map_or_else(String::new, |n| n.title.clone()),
                real: node.is_some(),
            });
        }

        let gate = axial_to_world(GATE_SLOT.0, GATE_SLOT.1);
        let (gx, gz) = (center.0 + gate.0, center.1 + gate.1);
        gates.push((gx, gz));
        world.cells.push(Cell {
            id: gate_id(level.index),
            kind: CellKind::Gate,
            level: level.index,
            level_kind: level.kind,
            x: gx,
            z: gz,
            visual: gate_visual(state, level),
            title: if level.kind == LevelKind::Final {
                "La Reina: evaluación final".into()
            } else {
                format!("Compuerta del nivel {}", level.index + 1)
            },
            real: true,
        });
    }

    for i in 1..state.levels.len() {
        let (target, previous) = (&state.levels[i], &state.levels[i - 1]);
        let to = island_center(i);
        world.bridges.push(Bridge {
            to_level: i,
            from: gates[i - 1],
            to: (to.0 - 1.6, to.1),
            open: previous.status == LevelStatus::Closed
                && previous.checkpoint.as_ref().map(|c| c.decision) != Some(Decision::Hold),
            reinforcement: target.kind == LevelKind::Reinforcement,
        });
    }

    if !world.cells.is_empty() {
        let fold = |f: fn(&Cell) -> f32, pick: fn(f32, f32) -> f32, start: f32| {
            world.cells.iter().map(f).fold(start, pick)
        };
        world.bounds = Bounds {
            min_x: fold(|c| c.x, f32::min, f32::MAX),
            max_x: fold(|c| c.x, f32::max, f32::MIN),
            min_z: fold(|c| c.z, f32::min, f32::MAX),
            max_z: fold(|c| c.z, f32::max, f32::MIN),
        };
    }
    world
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldDiff {
    /// Celdas nuevas: el plan creció (nivel de refuerzo, nodo añadido, nivel materializado).
    pub added: Vec<String>,
    /// Celdas que cambiaron de estado visual.
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    /// Niveles que no existían antes (índices en el mundo nuevo; se emparejan por tipo y título).
    pub new_levels: Vec<usize>,
}

pub fn diff_worlds(previous: Option<&World>, next: &World) -> WorldDiff {
    let Some(previous) = previous else {
        return WorldDiff::default();
    };
    let mut diff = WorldDiff::default();
    for cell in &next.cells {
        match previous.cell(&cell.id) {
            None => {
                if cell.real {
                    diff.added.push(cell.id.clone());
                }
            }
            Some(old) if old.visual != cell.visual => diff.changed.push(cell.id.clone()),
            _ => {}
        }
    }
    for cell in &previous.cells {
        if cell.real && next.cell(&cell.id).is_none() {
            diff.removed.push(cell.id.clone());
        }
    }
    // Un nivel insertado desplaza a los siguientes: se identifican por tipo y título (no por índice) para que lo
    // nuevo sea el refuerzo y no el último nivel. Los repetidos se emparejan de uno en uno.
    let mut known: HashMap<(LevelKind, &str), usize> = HashMap::new();
    for island in &previous.islands {
        *known
            .entry((island.kind, island.title.as_str()))
            .or_default() += 1;
    }
    for island in &next.islands {
        match known.get_mut(&(island.kind, island.title.as_str())) {
            Some(left) if *left > 0 => *left -= 1,
            _ => diff.new_levels.push(island.index),
        }
    }
    diff
}

/// Aviso de lo que el plan cambió entre dos mundos, o `None` si no creció.
pub fn adaptation_notice(diff: &WorldDiff, next: &World) -> Option<String> {
    if !diff.new_levels.is_empty() {
        let parts: Vec<String> = next
            .islands
            .iter()
            .filter(|i| diff.new_levels.contains(&i.index))
            .map(|i| {
                if i.kind == LevelKind::Reinforcement {
                    format!("nuevo refuerzo «{}»", i.title)
                } else {
                    format!("nuevo nivel «{}»", i.title)
                }
            })
            .collect();
        return Some(format!("Tu programa se adaptó: {}.", parts.join(", ")));
    }
    match diff.added.len() {
        0 => None,
        1 => Some("Tu programa se adaptó: se añadió una celda nueva.".into()),
        n => Some(format!(
            "Tu programa se adaptó: se añadieron {n} celdas nuevas."
        )),
    }
}

/// Puntos para la miel (solo visual): el servidor sigue siendo quien acredita.
pub fn honey_of(state: &Program) -> u32 {
    let nodes: u32 = state
        .progress
        .values()
        .filter(|p| p.mastered)
        .map(|p| if p.attempts <= 1 { 15 } else { 10 })
        .sum();
    nodes
        + state
            .levels
            .iter()
            .filter(|l| l.status == LevelStatus::Closed)
            .count() as u32
            * 50
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::fixtures::{node, program};
    use crate::program::{Checkpoint, Level, NodeProgress};

    #[test]
    fn the_spiral_starts_at_the_centre_and_fills_rings_without_repeats() {
        assert_eq!(spiral(1), vec![(0, 0)]);
        let s = spiral(19);
        assert_eq!(s.len(), 19);
        let unique: std::collections::HashSet<_> = s.iter().collect();
        assert_eq!(unique.len(), 19, "sin repetidos");
        let ring = |(q, r): (i32, i32)| (q.abs() + r.abs() + (q + r).abs()) / 2;
        assert!(s[1..7].iter().all(|p| ring(*p) == 1) && s[7..19].iter().all(|p| ring(*p) == 2));
    }

    #[test]
    fn each_level_is_an_island_with_its_nodes_and_one_gate() {
        let w = build_world(&program(false));
        assert_eq!(w.islands.len(), 3);
        assert_eq!(
            w.cells.iter().filter(|c| c.kind == CellKind::Gate).count(),
            3
        );
        assert_eq!(
            w.cells
                .iter()
                .filter(|c| c.level == 0 && c.kind == CellKind::Node && c.real)
                .count(),
            3
        );
        // Un nivel sin detallar muestra marcadores bloqueados, tantos como nodos planeados.
        let ghosts: Vec<_> = w
            .cells
            .iter()
            .filter(|c| c.level == 1 && c.kind == CellKind::Node)
            .collect();
        assert_eq!(ghosts.len(), 2);
        assert!(ghosts.iter().all(|c| !c.real && c.visual == Visual::Locked));
        assert_eq!(w.active_island(), 0);
    }

    #[test]
    fn no_node_ever_lands_on_the_gate_slot() {
        for count in 1..=24 {
            let mut p = program(false);
            p.levels[0].nodes = (0..count).map(|i| node(&format!("n{i}"))).collect();
            let w = build_world(&p);
            let gate = w.cell("gate:0").unwrap();
            assert!(
                w.cells
                    .iter()
                    .filter(|c| c.level == 0 && c.kind == CellKind::Node)
                    .all(|c| (c.x - gate.x).hypot(c.z - gate.z) > 0.5),
                "{count} nodos"
            );
        }
    }

    #[test]
    fn node_visuals_follow_progress_and_level_status() {
        let mut p = program(false);
        p.progress.insert(
            "a".into(),
            NodeProgress {
                attempts: 1,
                mastered: true,
            },
        );
        p.progress.insert(
            "b".into(),
            NodeProgress {
                attempts: 2,
                mastered: false,
            },
        );
        let w = build_world(&p);
        assert_eq!(w.cell("a").unwrap().visual, Visual::Mastered);
        assert_eq!(w.cell("b").unwrap().visual, Visual::Tried);
        assert_eq!(w.cell("c").unwrap().visual, Visual::Available);
    }

    #[test]
    fn the_gate_is_ready_only_when_every_node_was_attempted() {
        let mut p = program(false);
        assert_eq!(
            build_world(&p).cell("gate:0").unwrap().visual,
            Visual::Locked
        );
        p.level_progress.attempted = 3;
        assert_eq!(
            build_world(&p).cell("gate:0").unwrap().visual,
            Visual::Ready
        );
        for (decision, visual) in [
            (Decision::Advance, Visual::Passed),
            (Decision::Hold, Visual::Hold),
            (Decision::TeacherReview, Visual::Review),
        ] {
            p.levels[0].checkpoint = Some(Checkpoint {
                decision,
                reason: String::new(),
            });
            assert_eq!(build_world(&p).cell("gate:0").unwrap().visual, visual);
        }
    }

    #[test]
    fn bridges_open_after_a_passed_level_and_stay_shut_on_hold() {
        assert!(!build_world(&program(false)).bridges[0].open);
        let mut p = program(true);
        let w = build_world(&p);
        assert!(w.bridges[0].open && !w.bridges[1].open);
        assert_eq!(w.active_island(), 1);
        p.levels[0].checkpoint = Some(Checkpoint {
            decision: Decision::Hold,
            reason: String::new(),
        });
        assert!(
            !build_world(&p).bridges[0].open,
            "con refuerzo pendiente el puente no se abre"
        );
    }

    #[test]
    fn the_diff_names_the_inserted_reinforcement_not_the_last_level() {
        let before = program(false);
        let mut after = before.clone();
        after.levels.insert(
            1,
            Level {
                index: 1,
                kind: LevelKind::Reinforcement,
                title: "Refuerzo".into(),
                status: LevelStatus::Active,
                planned_nodes: 2,
                nodes: vec![node("r1"), node("r2")],
                ..Default::default()
            },
        );
        for (i, l) in after.levels.iter_mut().enumerate() {
            l.index = i;
        }
        let (a, b) = (build_world(&before), build_world(&after));
        let diff = diff_worlds(Some(&a), &b);
        assert_eq!(diff.new_levels, vec![1]);
        assert!(diff.added.contains(&"r1".to_string()) && diff.added.contains(&"r2".to_string()));
        assert_eq!(
            adaptation_notice(&diff, &b).unwrap(),
            "Tu programa se adaptó: nuevo refuerzo «Refuerzo»."
        );
        assert_eq!(
            diff_worlds(None, &b),
            WorldDiff::default(),
            "el primer mundo no anuncia nada"
        );
    }

    #[test]
    fn the_diff_reports_cells_that_changed_state() {
        let before = program(false);
        let mut after = before.clone();
        after.progress.insert(
            "a".into(),
            NodeProgress {
                attempts: 1,
                mastered: true,
            },
        );
        let diff = diff_worlds(Some(&build_world(&before)), &build_world(&after));
        assert_eq!(diff.changed, vec!["a".to_string()]);
        assert!(diff.added.is_empty() && diff.new_levels.is_empty());
        assert_eq!(adaptation_notice(&diff, &build_world(&after)), None);
    }

    #[test]
    fn honey_rewards_first_tries_and_closed_levels() {
        let mut p = program(true);
        p.progress.insert(
            "a".into(),
            NodeProgress {
                attempts: 1,
                mastered: true,
            },
        );
        p.progress.insert(
            "b".into(),
            NodeProgress {
                attempts: 3,
                mastered: true,
            },
        );
        p.progress.insert(
            "c".into(),
            NodeProgress {
                attempts: 2,
                mastered: false,
            },
        );
        assert_eq!(honey_of(&p), 15 + 10 + 50);
    }

    #[test]
    fn bounds_cover_every_cell() {
        let w = build_world(&program(false));
        assert!(w.cells.iter().all(|c| c.x >= w.bounds.min_x
            && c.x <= w.bounds.max_x
            && c.z >= w.bounds.min_z
            && c.z <= w.bounds.max_z));
        assert!(w.bounds.max_x > 2.0 * ISLAND_GAP, "tres islas en cadena");
    }
}
