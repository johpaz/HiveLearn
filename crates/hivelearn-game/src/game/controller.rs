//! Movimiento de la abeja sobre el mundo. Puro: qué se puede pisar, cómo se mueve, qué celda tiene cerca y por
//! dónde va si se le manda a una celda lejana. Port de `game/controller.ts` de la UI web.

use super::layout::{Cell, World};

pub type Vec2 = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    pub from: Vec2,
    pub to: Vec2,
    pub width: f32,
    pub open: bool,
}

/// Se pisan las baldosas (un disco por celda, con margen para cubrir los huecos) y los puentes abiertos.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Walkable {
    pub tiles: Vec<(f32, f32, f32)>,
    /// La cubierta de cada isla (disco inscrito en su hexágono): la abeja puede recorrerla entera.
    pub pads: Vec<(f32, f32, f32)>,
    /// Obstáculos (escenografía, pilones, compuertas): discos que no se atraviesan.
    pub blocks: Vec<(f32, f32, f32)>,
    pub bridges: Vec<Lane>,
}

/// Margen del suelo visual de la isla más allá de su celda más lejana.
const PAD_MARGIN: f32 = 1.1;
pub const MIN_PAD_RADIUS: f32 = 2.6;
pub const TILE_RADIUS: f32 = 1.15;
pub const BRIDGE_WIDTH: f32 = 1.1;
pub const FOCUS_RADIUS: f32 = 1.3;
pub const SPEED: f32 = 5.2;

fn dist(a: Vec2, b: Vec2) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

pub fn pad_radius(world: &World, index: usize) -> f32 {
    let Some(island) = world.islands.iter().find(|i| i.index == index) else {
        return MIN_PAD_RADIUS;
    };
    let far = world
        .cells
        .iter()
        .filter(|c| c.level == index)
        .map(|c| dist((c.x, c.z), (island.x, island.z)))
        .fold(0.0, f32::max);
    (far + PAD_MARGIN).max(MIN_PAD_RADIUS)
}

pub fn build_walkable(world: &World) -> Walkable {
    Walkable {
        tiles: world
            .cells
            .iter()
            .map(|c| (c.x, c.z, TILE_RADIUS))
            .collect(),
        blocks: Vec::new(),
        pads: world
            .islands
            .iter()
            .map(|i| {
                (
                    i.x,
                    i.z,
                    (pad_radius(world, i.index) + super::scenery::APRON) * 0.82,
                )
            })
            .collect(),
        bridges: world
            .bridges
            .iter()
            .map(|b| Lane {
                from: b.from,
                to: b.to,
                width: BRIDGE_WIDTH,
                open: b.open,
            })
            .collect(),
    }
}

fn distance_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dz * dz;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0)
    };
    dist(p, (a.0 + t * dx, a.1 + t * dz))
}

/// ¿Se puede estar aquí? Sobre una baldosa, o en un puente abierto (los cerrados son barreras de energía).
pub fn is_walkable(w: &Walkable, p: Vec2) -> bool {
    w.tiles
        .iter()
        .chain(&w.pads)
        .any(|t| dist(p, (t.0, t.1)) <= t.2)
        || w.bridges
            .iter()
            .any(|b| b.open && distance_to_segment(p, b.from, b.to) <= b.width / 2.0)
}

/// ¿Se puede pasar de `from` a `to`? El destino debe ser suelo y no entrar en un obstáculo. Quien ya está dentro
/// de uno (llegó en piloto automático) siempre puede salir: solo se impide acercarse más a su centro.
pub fn can_move(w: &Walkable, from: Vec2, to: Vec2) -> bool {
    is_walkable(w, to)
        && w.blocks.iter().all(|b| {
            let centre = (b.0, b.1);
            dist(to, centre) > b.2 || dist(to, centre) >= dist(from, centre)
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mover {
    pub x: f32,
    pub z: f32,
    pub vx: f32,
    pub vz: f32,
}

impl Mover {
    pub fn at(x: f32, z: f32) -> Mover {
        Mover {
            x,
            z,
            vx: 0.0,
            vz: 0.0,
        }
    }
    pub fn pos(&self) -> Vec2 {
        (self.x, self.z)
    }
    pub fn speed(&self) -> f32 {
        self.vx.hypot(self.vz)
    }
}

/// Un paso de movimiento. `input` va de -1 a 1 en cada eje (mundo: +x derecha, +z hacia el jugador). Sin
/// `walkable` no hay colisión (piloto automático). Si el destino no se puede pisar se desliza por un eje, y si
/// no, se frena.
pub fn step_mover(
    m: Mover,
    input: Vec2,
    dt: f32,
    walkable: Option<&Walkable>,
    speed: f32,
    response: f32,
) -> Mover {
    let (mut ix, mut iz) = input;
    let length = ix.hypot(iz);
    if length > 1.0 {
        ix /= length;
        iz /= length;
    }
    let k = 1.0 - (-response * dt).exp();
    let vx = m.vx + (ix * speed - m.vx) * k;
    let vz = m.vz + (iz * speed - m.vz) * k;
    let (nx, nz) = (m.x + vx * dt, m.z + vz * dt);
    let Some(w) = walkable else {
        return Mover {
            x: nx,
            z: nz,
            vx,
            vz,
        };
    };
    let from = (m.x, m.z);
    if can_move(w, from, (nx, nz)) {
        Mover {
            x: nx,
            z: nz,
            vx,
            vz,
        }
    } else if can_move(w, from, (nx, m.z)) {
        Mover {
            x: nx,
            z: m.z,
            vx,
            vz: 0.0,
        }
    } else if can_move(w, from, (m.x, nz)) {
        Mover {
            x: m.x,
            z: nz,
            vx: 0.0,
            vz,
        }
    } else {
        Mover::at(m.x, m.z)
    }
}

/// Celda real más cercana dentro del radio de foco (la primera por orden si hay empate).
pub fn focus_cell(world: &World, p: Vec2, radius: f32) -> Option<&str> {
    let mut best = None;
    let mut best_distance = radius;
    for c in world.cells.iter().filter(|c| c.real) {
        let d = dist((c.x, c.z), p);
        if d < best_distance {
            best_distance = d;
            best = Some(c.id.as_str());
        }
    }
    best
}

/// Isla donde está un punto: la de centro más cercano.
pub fn island_at(world: &World, p: Vec2) -> usize {
    world
        .islands
        .iter()
        .min_by(|a, b| dist((a.x, a.z), p).total_cmp(&dist((b.x, b.z), p)))
        .map_or(0, |i| i.index)
}

/// Ruta hasta un punto de una isla: directa dentro de la isla; entre islas pasa por las compuertas y los
/// puentes. Si hay un puente cerrado en el camino la ruta termina ante él (no se cruza una barrera).
pub fn route_to(world: &World, from: Vec2, goal: Vec2, level: usize) -> Vec<Vec2> {
    let here = island_at(world, from);
    if here == level {
        return vec![goal];
    }
    let mut route = Vec::new();
    let forward = level > here;
    let mut at = here;
    while at != level {
        let wanted = if forward { at + 1 } else { at };
        let Some(bridge) = world
            .bridges
            .iter()
            .find(|b| b.to_level == wanted)
            .filter(|b| b.open)
        else {
            return route;
        };
        if forward {
            route.extend([bridge.from, bridge.to]);
            at += 1;
        } else {
            route.extend([bridge.to, bridge.from]);
            at -= 1;
        }
    }
    route.push(goal);
    route
}

pub fn route_to_cell(world: &World, from: Vec2, target: &Cell) -> Vec<Vec2> {
    route_to(world, from, (target.x, target.z), target.level)
}

/// Teclas de movimiento mantenidas → eje (la cámara no gira, así que arriba es «hacia el fondo»).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    /// Mayúsculas: volar rápido.
    pub sprint: bool,
}

impl Keys {
    pub fn axis(&self) -> Vec2 {
        (
            (self.right as i8 - self.left as i8) as f32,
            (self.down as i8 - self.up as i8) as f32,
        )
    }
    pub fn any(&self) -> bool {
        self.up || self.down || self.left || self.right
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::layout::build_world;
    use crate::program::fixtures::program;

    fn step(m: Mover, input: Vec2, dt: f32, w: Option<&Walkable>) -> Mover {
        step_mover(m, input, dt, w, SPEED, 9.0)
    }

    #[test]
    fn obstacles_stop_the_bee_but_never_trap_it() {
        let mut w = build_walkable(&build_world(&program(false)));
        w.blocks.push((0.0, 3.0, 0.6));
        let mut m = Mover::at(0.0, 1.6);
        for _ in 0..100 {
            m = step(m, (0.0, 1.0), 0.05, Some(&w));
        }
        assert!(m.z < 2.45, "se detiene ante el obstáculo: {}", m.z);
        // Dentro de un obstáculo (llegó en piloto automático) puede salir alejándose del centro.
        let out = step(
            step(Mover::at(0.0, 2.9), (0.0, -1.0), 0.05, Some(&w)),
            (0.0, -1.0),
            0.05,
            Some(&w),
        );
        assert!(out.z < 2.9);
    }

    #[test]
    fn the_island_floor_is_walkable_and_the_void_is_not() {
        let w = build_walkable(&build_world(&program(false)));
        assert!(is_walkable(&w, (0.0, 0.0)));
        assert!(!is_walkable(&w, (0.0, 40.0)));
        assert!(!is_walkable(&w, (-30.0, 0.0)));
    }

    #[test]
    fn a_closed_bridge_is_a_barrier_and_an_open_one_can_be_crossed() {
        let closed = build_walkable(&build_world(&program(false)));
        let open = build_walkable(&build_world(&program(true)));
        let middle = |w: &Walkable| {
            (
                (w.bridges[0].from.0 + w.bridges[0].to.0) / 2.0,
                (w.bridges[0].from.1 + w.bridges[0].to.1) / 2.0,
            )
        };
        assert!(!is_walkable(&closed, middle(&closed)));
        assert!(is_walkable(&open, middle(&open)));
    }

    #[test]
    fn it_accelerates_towards_the_input_and_never_exceeds_top_speed() {
        let w = build_walkable(&build_world(&program(false)));
        let mut m = Mover::at(0.0, 0.0);
        for _ in 0..20 {
            m = step(m, (1.0, 0.0), 0.05, Some(&w));
        }
        assert!(m.x > 0.0);
        assert!(m.speed() <= SPEED + 1e-4);
    }

    #[test]
    fn it_stops_at_the_edge_and_slides_along_the_free_axis() {
        let world = build_world(&program(false));
        let w = build_walkable(&world);
        let mut m = Mover::at(0.0, 0.0);
        for _ in 0..200 {
            m = step(m, (0.0, 1.0), 0.05, Some(&w));
        }
        assert!(is_walkable(&w, m.pos()));
        assert!(
            m.z < world.islands[0].z + w.pads[0].2 + 0.01,
            "no pasa del borde de la cubierta"
        );
        assert!(
            m.z > world.islands[0].z + 4.0,
            "la cubierta entera se recorre, no solo las baldosas"
        );
        let moved = step(Mover::at(0.0, m.z), (1.0, 1.0), 0.05, Some(&w));
        assert!(moved.x > 0.0, "contra el borde sigue pudiendo ir de lado");
    }

    #[test]
    fn the_diagonal_is_not_faster_than_one_axis() {
        let (mut a, mut b) = (Mover::at(0.0, 0.0), Mover::at(0.0, 0.0));
        for _ in 0..30 {
            a = step(a, (1.0, 0.0), 0.05, None);
            b = step(b, (1.0, 1.0), 0.05, None);
        }
        assert!((a.speed() - b.speed()).abs() < 0.05);
    }

    #[test]
    fn without_a_world_there_is_no_collision() {
        assert!(step(Mover::at(0.0, 0.0), (0.0, 1.0), 0.5, None).z > 0.0);
    }

    #[test]
    fn focus_picks_the_nearest_real_cell_within_reach() {
        let world = build_world(&program(false));
        let a = world.cell("a").unwrap();
        assert_eq!(
            focus_cell(&world, (a.x + 0.2, a.z), FOCUS_RADIUS),
            Some("a")
        );
        assert_eq!(focus_cell(&world, (0.0, 30.0), FOCUS_RADIUS), None);
        let ghost = world.cells.iter().find(|c| !c.real).unwrap();
        assert_ne!(
            focus_cell(&world, (ghost.x, ghost.z), FOCUS_RADIUS),
            Some(ghost.id.as_str()),
            "las celdas fantasma no se enfocan"
        );
    }

    #[test]
    fn routes_go_straight_inside_an_island_and_over_the_bridge_between_islands() {
        let world = build_world(&program(true));
        let (from, target) = (world.cell("a").unwrap(), world.cell("d").unwrap());
        assert_eq!(island_at(&world, (from.x, from.z)), 0);
        let route = route_to_cell(&world, (from.x, from.z), target);
        assert_eq!(route.len(), 3);
        assert_eq!(*route.last().unwrap(), (target.x, target.z));
        assert_eq!(
            route_to_cell(&world, (from.x, from.z), world.cell("b").unwrap()).len(),
            1
        );
        // Y de vuelta: el puente se recorre al revés.
        let back = route_to_cell(&world, (target.x, target.z), from);
        assert_eq!(back.len(), 3);
        assert_eq!(back[0], world.bridges[0].to);
    }

    #[test]
    fn a_closed_bridge_cuts_the_route_before_the_barrier() {
        let world = build_world(&program(false));
        let last = world.cells.iter().find(|c| c.level == 2).unwrap();
        assert!(route_to_cell(&world, (0.0, 0.0), last).is_empty());
    }

    #[test]
    fn held_keys_become_an_axis_and_opposites_cancel() {
        assert_eq!(
            Keys {
                up: true,
                ..Default::default()
            }
            .axis(),
            (0.0, -1.0)
        );
        assert_eq!(
            Keys {
                down: true,
                right: true,
                ..Default::default()
            }
            .axis(),
            (1.0, 1.0)
        );
        assert_eq!(
            Keys {
                left: true,
                right: true,
                ..Default::default()
            }
            .axis(),
            (0.0, 0.0)
        );
        assert!(!Keys::default().any());
    }

    #[test]
    fn the_pad_reaches_past_the_farthest_cell_and_has_a_minimum() {
        let world = build_world(&program(false));
        assert!(
            pad_radius(&world, 0) >= 2.0 * 3f32.sqrt() + 1.0,
            "cubre la compuerta"
        );
        assert_eq!(pad_radius(&world, 99), MIN_PAD_RADIUS);
    }
}
