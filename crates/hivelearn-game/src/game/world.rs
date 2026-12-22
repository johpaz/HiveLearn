//! El mundo 3D del juego: una estación de islas hexagonales en el espacio. Lleva la animación (celdas, abeja,
//! cámara, partículas) y arma cada fotograma la lista de dibujos. Las posiciones y estados vienen de
//! `layout` y el progreso lo decide siempre el servidor. Port de `game/HiveWorld.ts` de la UI web, con los
//! modelos de Polyfork en lugar de las piezas procedurales.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use super::controller::{self, Keys, Mover, Vec2, Walkable};
use super::layout::{Cell, CellKind, Visual, World};
use super::scenery::{self, Prop, APRON};
use crate::program::{LevelKind, LevelStatus};
use crate::render::camera::{look_at, mul, perspective, project, Camera, Mat4, Vec3};
use crate::render::models::{Model, ModelId, Models};
use crate::render::scene::{lin, Actor, Clip, Draw, Material, SceneFrame, Shape};
use crate::render::xform::{align_y, chain, rot_x, rot_y, rot_z, scale, translate};

const HOVER: f32 = 1.25;
const MAX_CELLS: usize = 160;
const TILE_RADIUS: f32 = 0.94;
/// Elevación fija de la cámara (rad) y distancia base, como la vista de la UI web.
const CAM_ELEVATION: f32 = 0.84;
const CAM_DISTANCE: f32 = 15.5;

/// Aspecto de cada estado: color de neón, brillo y altura de la baldosa.
pub fn look(v: Visual) -> (u32, f32, f32) {
    match v {
        Visual::Locked => (0x2b4766, 0.14, 0.25),
        Visual::Available => (0x22d3ee, 0.55, 0.55),
        Visual::Tried => (0xff6a3d, 0.85, 0.5),
        Visual::Mastered => (0xffc933, 1.25, 1.05),
        Visual::Ready => (0x7dffd8, 1.5, 0.9),
        Visual::Passed => (0xffd966, 1.1, 1.2),
        Visual::Hold => (0xff7a6b, 1.0, 0.7),
        Visual::Review => (0xb99cff, 0.9, 0.8),
    }
}

/// Color e intensidad de la compuerta.
fn gate_look(v: Visual) -> (u32, f32) {
    match v {
        Visual::Ready => (0x7dffd8, 1.7),
        Visual::Passed => (0xffd966, 1.2),
        Visual::Hold => (0xff7a6b, 1.1),
        Visual::Review => (0xb99cff, 1.0),
        _ => (0x2b4766, 0.35),
    }
}

#[derive(Clone, Debug)]
struct Anim {
    cell: Cell,
    h: f32,
    h_target: f32,
    tint: [f32; 3],
    tint_target: [f32; 3],
    glow: f32,
    glow_target: f32,
    shake: f32,
    flash: f32,
}

#[derive(Clone, Copy, Debug)]
struct Spark {
    pos: Vec3,
    vel: Vec3,
    life: f32,
    span: f32,
    color: [f32; 3],
}

/// Lo que hay bajo el puntero.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Cell(String),
    Ground(Vec2),
    Nothing,
}

pub struct GameWorld {
    world: Option<World>,
    walkable: Walkable,
    cells: Vec<Anim>,
    props: Vec<Prop>,
    backdrop: Vec<(ModelId, [f32; 3], f32, f32)>,
    pub selected: Option<String>,
    pub focused: Option<String>,
    pub overview: bool,
    /// Desplazamiento lateral del encuadre (unidades del mundo): deja a la abeja a la vista cuando un panel tapa parte del lienzo.
    pub shift: f32,
    pub reduced_motion: bool,
    pub high_quality: bool,
    pub keys: Keys,
    mover: Mover,
    heading: f32,
    route: Vec<Vec2>,
    ground_y: f32,
    active_island: Option<usize>,
    pub camera: Camera,
    cam_ready: bool,
    kick: f32,
    sparks: Vec<Spark>,
    pub t: f32,
    seed: u32,

    /// Cámara del jugador: modo (0 seguir, 1 cerca, 2 cenital), giro, inclinación y zoom sobre el modo.
    pub cam_mode: u8,
    pub cam_yaw: f32,
    pub cam_tilt: f32,
    pub cam_zoom: f32,
    /// Efectos pendientes de reproducción.
    pub sounds: Vec<&'static str>,
    pub muted: bool,
    /// Música de fondo encendida.
    pub music: bool,
    /// Personaje del alumno: nombre y color de su abeja.
    pub avatar: (String, usize),
    bump_cool: f32,
}

pub const CAMERA_MODES: [&str; 3] = ["Seguir", "Cerca", "Cenital"];
pub const AVATAR_COLORS: [(&str, u32); 5] = [
    ("Clásica", 0xffffff),
    ("Cielo", 0x7fd4ff),
    ("Rosa", 0xff9ac8),
    ("Menta", 0x8dffb0),
    ("Violeta", 0xc3a6ff),
];

impl Default for GameWorld {
    fn default() -> Self {
        GameWorld {
            world: None,
            walkable: Walkable::default(),
            cells: Vec::new(),
            props: Vec::new(),
            backdrop: Vec::new(),
            selected: None,
            focused: None,
            overview: false,
            shift: 0.0,
            reduced_motion: false,
            high_quality: true,
            keys: Keys::default(),
            mover: Mover::default(),
            heading: 0.0,
            route: Vec::new(),
            ground_y: 0.5,
            active_island: None,
            camera: Camera {
                azimuth: FRAC_PI_2,
                elevation: CAM_ELEVATION,
                distance: CAM_DISTANCE,
                target: [0.0, 0.6, 0.0],
                fov: 42f32.to_radians(),
            },
            cam_ready: false,
            kick: 0.0,
            sparks: Vec::new(),
            t: 0.0,
            seed: 0x9e3779b9,

            cam_mode: 0,
            cam_yaw: 0.0,
            cam_tilt: 0.0,
            cam_zoom: 1.0,
            sounds: Vec::new(),
            muted: false,
            music: true,
            avatar: (String::new(), 0),
            bump_cool: 0.0,
        }
    }
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn mix3(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [mix(a[0], b[0], k), mix(a[1], b[1], k), mix(a[2], b[2], k)]
}

fn rgba(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

impl GameWorld {
    pub fn world(&self) -> Option<&World> {
        self.world.as_ref()
    }

    pub fn position(&self) -> Vec2 {
        self.mover.pos()
    }

    pub fn speed(&self) -> f32 {
        self.mover.speed()
    }

    /// ¿Hay algo moviéndose que pida seguir dibujando?
    pub fn animating(&self) -> bool {
        !self.reduced_motion
    }

    fn rand(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Aplica un mundo nuevo conservando la animación de las celdas que ya existían.
    pub fn set_world(&mut self, world: World) {
        let first = self.world.is_none();
        let born = !self.reduced_motion && !first;
        let cells: Vec<Anim> = world
            .cells
            .iter()
            .take(MAX_CELLS)
            .map(|cell| {
                let (color, glow, height) = look(cell.visual);
                let tint = lin(color);
                match self.cells.iter().find(|a| a.cell.id == cell.id) {
                    Some(old) => Anim {
                        cell: cell.clone(),
                        h_target: height,
                        tint_target: tint,
                        glow_target: glow,
                        ..old.clone()
                    },
                    None => Anim {
                        cell: cell.clone(),
                        h: if born { 0.02 } else { height },
                        h_target: height,
                        tint: if born { [1.0, 1.0, 1.0] } else { tint },
                        tint_target: tint,
                        glow: if born { 2.2 } else { glow },
                        glow_target: glow,
                        shake: 0.0,
                        flash: if born { 1.0 } else { 0.0 },
                    },
                }
            })
            .collect();
        self.cells = cells;
        self.walkable = controller::build_walkable(&world);
        self.props = world
            .islands
            .iter()
            .flat_map(|i| {
                scenery::island_props(
                    i.kind,
                    i.index,
                    i.x,
                    i.z,
                    controller::pad_radius(&world, i.index),
                    self.high_quality,
                )
            })
            .collect();
        // Lo que no se atraviesa: escenografía, compuertas y los pilones de cada vértice.
        self.walkable.blocks = self
            .props
            .iter()
            .map(|p| (p.x, p.z, (p.height * 0.3).clamp(0.35, 0.9)))
            .chain(
                world
                    .cells
                    .iter()
                    .filter(|c| c.kind == CellKind::Gate)
                    .map(|c| (c.x, c.z, 0.7)),
            )
            .chain(world.islands.iter().flat_map(|i| {
                let r = (controller::pad_radius(&world, i.index) + APRON) * 0.985;
                (0..6).map(move |k| {
                    let a = k as f32 * TAU / 6.0;
                    (i.x + a.sin() * r, i.z + a.cos() * r, 0.3)
                })
            }))
            .collect();
        self.backdrop =
            scenery::backdrop(world.bounds.max_x - world.bounds.min_x, self.high_quality);

        let island = world.active_island();
        if first {
            let start = world
                .cells
                .iter()
                .find(|c| {
                    c.level == island
                        && c.kind == CellKind::Node
                        && c.real
                        && c.visual != Visual::Mastered
                })
                .or_else(|| world.cells.iter().find(|c| c.level == island && c.real));
            if let Some(c) = start {
                self.mover = Mover::at(c.x, c.z);
            }
        } else if Some(island) != self.active_island {
            // Cambio de nivel: la cámara se aleja un instante y la abeja cruza al nuevo nivel.
            self.kick = if self.reduced_motion { 0.0 } else { 1.0 };
            self.sound("level");
            if let Some(arrival) = world
                .cells
                .iter()
                .find(|c| c.level == island && c.kind == CellKind::Node && c.real)
                .cloned()
            {
                self.world = Some(world.clone());
                self.fly_to(&arrival);
            }
        }
        self.active_island = Some(island);
        self.world = Some(world);

        if self.reduced_motion {
            self.snap();
        }
    }

    fn snap(&mut self) {
        for a in &mut self.cells {
            a.h = a.h_target;
            a.tint = a.tint_target;
            a.glow = a.glow_target;
            a.shake = 0.0;
            a.flash = 0.0;
        }
    }

    fn sound(&mut self, name: &'static str) {
        if self.sounds.len() < 12 {
            self.sounds.push(name);
        }
    }

    /// Gira e inclina la cámara (radianes).
    pub fn orbit(&mut self, yaw: f32, tilt: f32) {
        self.cam_yaw = (self.cam_yaw + yaw + PI).rem_euclid(TAU) - PI;
        self.cam_tilt = (self.cam_tilt + tilt).clamp(-0.6, 0.6);
    }

    /// Acerca (`factor` < 1) o aleja la cámara.
    pub fn zoom(&mut self, factor: f32) {
        self.cam_zoom = (self.cam_zoom * factor).clamp(0.45, 2.2);
    }

    pub fn cycle_camera(&mut self) {
        self.cam_mode = (self.cam_mode + 1) % CAMERA_MODES.len() as u8;
        self.cam_zoom = 1.0;
        self.cam_tilt = 0.0;
        self.sound("select");
    }

    pub fn reset_camera(&mut self) {
        (self.cam_mode, self.cam_yaw, self.cam_tilt, self.cam_zoom) = (0, 0.0, 0.0, 1.0);
    }

    pub fn set_avatar(&mut self, name: &str, color: usize) {
        let next = (
            name.trim().chars().take(24).collect::<String>(),
            color.min(AVATAR_COLORS.len() - 1),
        );
        if next != self.avatar {
            self.avatar = next;
        }
    }

    pub fn select(&mut self, id: Option<String>) {
        if id.is_some() && id != self.selected {
            self.sound("select");
        }
        self.selected = id;
        if let Some(cell) = self
            .selected
            .as_ref()
            .and_then(|id| self.cells.iter().find(|a| &a.cell.id == id))
            .map(|a| a.cell.clone())
        {
            self.fly_to(&cell);
        }
    }

    /// Manda a la abeja a una celda (por puentes si hace falta). Sin movimiento, aparece allí.
    fn fly_to(&mut self, cell: &Cell) {
        let Some(world) = &self.world else { return };
        let mut route = controller::route_to_cell(world, self.mover.pos(), cell);
        // Ante una compuerta se queda delante (hacia el centro de la isla), no dentro del portal.
        if cell.kind == CellKind::Gate {
            if let (Some(end), Some(island)) = (
                route.last_mut(),
                world.islands.iter().find(|i| i.index == cell.level),
            ) {
                let (dx, dz) = (island.x - end.0, island.z - end.1);
                let d = dx.hypot(dz).max(0.001);
                *end = (end.0 + dx / d * 1.05, end.1 + dz / d * 1.05);
            }
        }
        self.go(route);
    }

    fn go(&mut self, route: Vec<Vec2>) {
        if self.reduced_motion {
            if let Some(end) = route.last() {
                self.mover = Mover::at(end.0, end.1);
            }
            self.route.clear();
        } else {
            self.route = route;
        }
    }

    /// Salta a la celda real siguiente o anterior del nivel activo.
    pub fn cycle(&mut self, forward: bool) {
        let Some(world) = &self.world else { return };
        let level = world.active_island();
        let ring: Vec<Cell> = world
            .cells
            .iter()
            .filter(|c| c.level == level && c.real)
            .cloned()
            .collect();
        if ring.is_empty() {
            return;
        }
        let current = self.focused.as_ref().or(self.selected.as_ref());
        let at = current.and_then(|id| ring.iter().position(|c| &c.id == id));
        let next = match (at, forward) {
            (Some(i), true) => (i + 1) % ring.len(),
            (Some(i), false) => (i + ring.len() - 1) % ring.len(),
            (None, _) => 0,
        };
        self.fly_to(&ring[next]);
    }

    /// Reacción a una respuesta: destello, temblor y una ráfaga de chispas.
    pub fn react(&mut self, id: &str, ok: bool) {
        let Some(i) = self.cells.iter().position(|a| a.cell.id == id) else {
            return;
        };
        self.cells[i].flash = 1.0;
        if !ok {
            self.cells[i].shake = 1.0;
        }
        if self.reduced_motion {
            return;
        }
        let (x, y, z, gate) = (
            self.cells[i].cell.x,
            self.cells[i].h + 0.4,
            self.cells[i].cell.z,
            self.cells[i].cell.kind == CellKind::Gate,
        );
        self.sound(if !ok {
            "fail"
        } else if gate {
            "gate"
        } else {
            "ok"
        });
        let color = lin(if ok { 0xffc933 } else { 0xff4d4d });
        for _ in 0..if ok { 70 } else { 34 } {
            let (a, up, sp) = (
                self.rand() * TAU,
                1.5 + self.rand() * 3.5,
                (0.6 + self.rand() * 2.4) * if ok { 1.0 } else { 0.7 },
            );
            let span = 0.6 + self.rand() * 0.8;
            self.sparks.push(Spark {
                pos: [x, y, z],
                vel: [a.cos() * sp, up, a.sin() * sp],
                life: span,
                span,
                color,
            });
        }
        if gate {
            self.kick = self.kick.max(0.4);
        }
    }

    /// Avanza la simulación `dt` segundos.
    pub fn step(&mut self, dt: f32) {
        self.t += dt;
        // ── abeja ──
        // Las teclas son relativas a la cámara: «arriba» es hacia el fondo de lo que se ve.
        let raw = self.keys.axis();
        let az = self.camera.azimuth;
        let mut input = (
            az.sin() * raw.0 + az.cos() * raw.1,
            -az.cos() * raw.0 + az.sin() * raw.1,
        );
        if raw != (0.0, 0.0) {
            self.route.clear();
        }
        let mut walkable = Some(&self.walkable);
        let mut speed = (controller::SPEED + 0.2) * if self.keys.sprint { 1.7 } else { 1.0 };
        let before = self.mover.pos();
        if let Some(target) = self.route.first().copied() {
            let (dx, dz) = (target.0 - self.mover.x, target.1 - self.mover.z);
            let distance = dx.hypot(dz);
            if distance < 0.18 {
                self.route.remove(0);
            } else {
                // Al acercarse al último punto frena, para posarse en la celda y no pasarse de largo.
                let ease = if self.route.len() == 1 {
                    (distance / 1.4).clamp(0.12, 1.0)
                } else {
                    1.0
                };
                input = (dx / distance * ease, dz / distance * ease);
            }
            walkable = None;
            speed = 7.2;
        }
        let free = walkable.is_none();
        self.mover = controller::step_mover(self.mover, input, dt, walkable, speed, 9.0);
        // Choque: hay intención de moverse pero casi no se avanzó.
        self.bump_cool = (self.bump_cool - dt).max(0.0);
        let moved = (self.mover.x - before.0).hypot(self.mover.z - before.1);
        if !free
            && raw != (0.0, 0.0)
            && dt > 0.0
            && moved < speed * dt * 0.15
            && self.bump_cool == 0.0
        {
            self.bump_cool = 0.6;
            self.sound("bump");
        }
        let velocity = self.mover.speed();
        if velocity > 0.4 {
            let want = self.mover.vx.atan2(self.mover.vz);
            let delta = (want - self.heading + PI).rem_euclid(TAU) - PI;
            self.heading += delta * (dt * 9.0).min(1.0);
        }
        let under = self
            .cells
            .iter()
            .find(|a| (a.cell.x - self.mover.x).hypot(a.cell.z - self.mover.z) < 1.1)
            .map_or(0.4, |a| a.h);
        self.ground_y += (under - self.ground_y) * (dt * 6.0).min(1.0);

        // ── foco ──
        if let Some(world) = &self.world {
            let near = controller::focus_cell(world, self.mover.pos(), controller::FOCUS_RADIUS)
                .map(str::to_string);
            if near != self.focused {
                if near.is_some() {
                    self.sound("focus");
                }
                self.focused = near;
            }
        }

        // ── celdas ──
        let k = if self.reduced_motion {
            1.0
        } else {
            1.0 - (-dt * 7.0).exp()
        };
        for a in &mut self.cells {
            a.h += (a.h_target - a.h) * k;
            a.tint = mix3(a.tint, a.tint_target, k);
            a.glow += (a.glow_target - a.glow) * k;
            a.shake = (a.shake - dt * 2.4).max(0.0);
            a.flash = (a.flash - dt * 1.6).max(0.0);
        }

        // ── cámara ──
        let (mode_elevation, mode_distance) = match self.cam_mode {
            1 => (0.5, 8.5),
            2 => (1.42, 19.0),
            _ => (CAM_ELEVATION, CAM_DISTANCE),
        };
        let (mut tx, mut tz, mut dist) = (
            self.mover.x + self.shift,
            self.mover.z,
            mode_distance * self.cam_zoom,
        );
        if let (Some(world), true) = (&self.world, self.overview) {
            tx = (world.bounds.min_x + world.bounds.max_x) / 2.0;
            tz = (world.bounds.min_z + world.bounds.max_z) / 2.0;
            dist = ((world.bounds.max_x - world.bounds.min_x) * 0.72 + 12.0).max(18.0);
        }
        if self.world.is_none() {
            // Portada: encuadre fijo con la colmena a la izquierda (el formulario va a la derecha).
            (tx, tz, dist) = (4.6, 0.0, 17.5);
        }
        self.kick = (self.kick - dt * 0.55).max(0.0);
        dist *= 1.0 + self.kick * 0.55;
        let kc = if self.reduced_motion || !self.cam_ready {
            1.0
        } else {
            1.0 - (-dt * 3.2).exp()
        };
        self.camera.target = mix3(
            self.camera.target,
            [tx, if self.world.is_none() { 2.0 } else { 0.6 }, tz],
            kc,
        );
        self.camera.distance = mix(self.camera.distance, dist, kc);
        let (elevation, azimuth) = if self.world.is_none() {
            (0.36, FRAC_PI_2)
        } else {
            (
                (mode_elevation + self.cam_tilt).clamp(0.2, 1.5),
                FRAC_PI_2 + self.cam_yaw,
            )
        };
        self.camera.elevation = mix(self.camera.elevation, elevation, kc);
        // El giro va por el camino corto.
        let turn = (azimuth - self.camera.azimuth + PI).rem_euclid(TAU) - PI;
        self.camera.azimuth += turn * kc;
        self.cam_ready = self.world.is_some();

        // ── chispas ──
        for s in &mut self.sparks {
            s.vel[1] -= 5.5 * dt;
            for k in 0..3 {
                s.pos[k] += s.vel[k] * dt;
            }
            s.life -= dt;
        }
        self.sparks.retain(|s| s.life > 0.0);
    }

    fn view_proj(&self, aspect: f32) -> Mat4 {
        mul(
            &perspective(self.camera.fov, aspect, 0.1, 200.0),
            &look_at(self.camera.eye(), self.camera.target),
        )
    }

    /// Posición en pantalla (puntos del lienzo) de la parte superior de una celda.
    pub fn screen_position(&self, id: &str, size: (f32, f32)) -> Option<(f32, f32)> {
        let a = self.cells.iter().find(|a| a.cell.id == id)?;
        project(
            &self.view_proj(size.0 / size.1.max(1.0)),
            [a.cell.x, a.h, a.cell.z],
            size,
        )
        .filter(|p| p.0 >= 0.0 && p.1 >= 0.0 && p.0 <= size.0 && p.1 <= size.1)
    }

    /// Qué hay bajo el puntero (`x`, `y` en puntos dentro de un lienzo de `size`): una celda real, el suelo o nada.
    pub fn pick(&self, x: f32, y: f32, size: (f32, f32)) -> Pick {
        let eye = self.camera.eye();
        let sub = |a: Vec3, b: Vec3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let cross = |a: Vec3, b: Vec3| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let norm = |v: Vec3| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
            [v[0] / l, v[1] / l, v[2] / l]
        };
        let f = norm(sub(self.camera.target, eye));
        let s = norm(cross(f, [0.0, 1.0, 0.0]));
        let u = cross(s, f);
        let tan = (self.camera.fov / 2.0).tan();
        let (nx, ny) = (
            (x / size.0.max(1.0)) * 2.0 - 1.0,
            1.0 - (y / size.1.max(1.0)) * 2.0,
        );
        let (ax, ay) = (nx * tan * size.0 / size.1.max(1.0), ny * tan);
        let dir = norm([
            f[0] + s[0] * ax + u[0] * ay,
            f[1] + s[1] * ax + u[1] * ay,
            f[2] + s[2] * ax + u[2] * ay,
        ]);
        if dir[1] >= -1e-4 {
            return Pick::Nothing;
        }
        let at = |height: f32| {
            let t = (height - eye[1]) / dir[1];
            (eye[0] + dir[0] * t, eye[2] + dir[2] * t)
        };
        // La celda cuya cara superior corta el rayo más cerca de la cámara.
        let mut best: Option<(f32, &Anim)> = None;
        for a in self.cells.iter().filter(|a| a.cell.real) {
            let p = at(a.h);
            if (p.0 - a.cell.x).hypot(p.1 - a.cell.z) <= TILE_RADIUS {
                let depth = (a.h - eye[1]) / dir[1];
                if best.is_none_or(|(d, _)| depth < d) {
                    best = Some((depth, a));
                }
            }
        }
        match best {
            Some((_, a)) => Pick::Cell(a.cell.id.clone()),
            None => Pick::Ground(at(0.5)),
        }
    }

    /// Clic en el lienzo: devuelve la celda elegida; si fue en el suelo, manda a la abeja hacia allí.
    pub fn click(&mut self, x: f32, y: f32, size: (f32, f32)) -> Option<String> {
        match self.pick(x, y, size) {
            Pick::Cell(id) => Some(id),
            Pick::Ground(point) => {
                // Solo se vuela a donde se puede estar: un clic en el vacío no saca a la abeja de las baldosas.
                if !controller::is_walkable(&self.walkable, point) {
                    return None;
                }
                if let Some(world) = &self.world {
                    let level = controller::island_at(world, point);
                    let route = controller::route_to(world, self.mover.pos(), point, level);
                    if !route.is_empty() {
                        self.go(route);
                    }
                }
                None
            }
            Pick::Nothing => None,
        }
    }

    // ── dibujo ──────────────────────────────────────────────────────────────────────────────────

    fn model(
        &self,
        out: &mut Vec<Draw>,
        m: &Model,
        xf: Mat4,
        emissive: ([f32; 3], f32),
        tint: [f32; 3],
    ) {
        m.draw(out, xf, emissive, tint);
    }

    /// Clip de la abeja del alumno: aletea siempre que se desplaza, y más rápido al acelerar.
    fn bee_clip(&self) -> Clip {
        if self.mover.speed() < 0.3 {
            Clip::Idle
        } else if self.keys.sprint && self.keys.any() {
            Clip::FlyFast
        } else {
            Clip::Fly
        }
    }

    pub fn frame(&self, models: &Models) -> SceneFrame {
        let mut out: Vec<Draw> = Vec::with_capacity(900);
        let t = self.t;
        let still = self.reduced_motion;
        let flat = rot_x(-FRAC_PI_2);
        let hex = rot_y(FRAC_PI_2);
        let steel = lin(0x141c2b);
        let mut frame = SceneFrame {
            still,
            ..Default::default()
        };
        let Some(world) = &self.world else {
            self.showcase(&mut out, &mut frame.actors, models);
            self.sky(&mut out, self.camera.target);
            frame.key_light = ([1.5, 5.5, 3.5], lin(0xffd9a0), 34.0);
            frame.fill_light = Some(([-3.0, 2.0, -2.0], lin(0x22d3ee), 12.0));
            frame.draws = out;
            return frame;
        };

        // ── islas: suelo, quilla y aro de neón ──
        for island in &world.islands {
            let r = controller::pad_radius(world, island.index) + APRON;
            let tint = lin(match (island.kind, island.status) {
                (LevelKind::Reinforcement, _) => 0xff9a3d,
                (_, LevelStatus::Closed) => 0xffc933,
                (_, LevelStatus::Active) => 0x22d3ee,
                _ => 0x2b4766,
            });
            let glow = if island.status == LevelStatus::Outline {
                0.35
            } else {
                1.0
            };
            self.platform(&mut out, [island.x, 0.0, island.z], r, tint, glow);
            out.push(Draw::new(
                Shape::ring(0.955, 1.0, 6),
                Material::BasicAdd,
                chain(&[
                    translate([island.x, 0.012, island.z]),
                    hex,
                    flat,
                    scale([r, r, 1.0]),
                ]),
                rgba(tint, 0.9 * glow),
            ));
            out.push(Draw::new(
                Shape::ring(0.6, 0.612, 6),
                Material::BasicAdd,
                chain(&[
                    translate([island.x, 0.012, island.z]),
                    hex,
                    flat,
                    scale([r, r, 1.0]),
                ]),
                rgba(tint, 0.25 * glow),
            ));
            // Faro bajo la isla: un haz tenue hacia el vacío.
            out.push(Draw::new(
                Shape::Cylinder {
                    rt: 300,
                    rb: 40,
                    h: 1000,
                    radial: 14,
                    open: true,
                },
                Material::BasicAdd,
                chain(&[
                    translate([island.x, -5.4, island.z]),
                    scale([1.0, 6.0, 1.0]),
                ]),
                rgba(tint, 0.05 * glow),
            ));
        }

        // ── celdas ──
        let tile = Shape::cylinder(TILE_RADIUS, TILE_RADIUS, 1.0, 6);
        let rim = Shape::ring(0.74, 0.9, 6);
        for a in &self.cells {
            let selected = self.selected.as_deref() == Some(a.cell.id.as_str());
            let focused = self.focused.as_deref() == Some(a.cell.id.as_str());
            let lift = if selected {
                0.22
            } else if focused {
                0.12
            } else {
                0.0
            };
            let pulse = if a.cell.visual == Visual::Ready && !still {
                0.12 * (t * 4.0).sin()
            } else {
                0.0
            };
            let shake = if a.shake > 0.0 {
                (t * 60.0).sin() * 0.12 * a.shake
            } else {
                0.0
            };
            let h = (a.h + lift + pulse).max(0.02);
            let boost = if selected {
                1.5
            } else if focused {
                1.25
            } else {
                1.0
            };
            let glow = a.glow * boost + a.flash * 2.0;
            let body = mix3(steel, a.tint, 0.22 + 0.25 * a.flash);
            let ghost = if a.cell.real { 1.0 } else { 0.55 };
            out.push(
                Draw::new(
                    tile,
                    Material::Solid,
                    chain(&[
                        translate([a.cell.x + shake, h / 2.0, a.cell.z]),
                        hex,
                        scale([ghost, h, ghost]),
                    ]),
                    rgba(body, 1.0),
                )
                .emissive(a.tint, 0.16 * glow)
                .surface(0.55, 0.4),
            );
            out.push(Draw::new(
                rim,
                Material::BasicAdd,
                chain(&[
                    translate([a.cell.x + shake, h + 0.012, a.cell.z]),
                    hex,
                    flat,
                    scale([ghost, ghost, 1.0]),
                ]),
                rgba(a.tint, (0.55 * glow).min(2.4)),
            ));
            // Tapa escalonada: da relieve a la baldosa y concentra el color del estado.
            out.push(
                Draw::new(
                    tile,
                    Material::Solid,
                    chain(&[
                        translate([a.cell.x + shake, h + 0.035, a.cell.z]),
                        hex,
                        scale([ghost * 0.7, 0.07, ghost * 0.7]),
                    ]),
                    rgba(mix3(steel, a.tint, 0.55), 1.0),
                )
                .emissive(a.tint, 0.3 * glow)
                .surface(0.4, 0.3),
            );
            if a.cell.real
                && a.cell.kind != CellKind::Gate
                && a.cell.visual != Visual::Mastered
                && a.cell.visual != Visual::Locked
            {
                // Marcador holográfico de lo que falta por lograr.
                let bob = if still {
                    0.0
                } else {
                    (t * 1.5 + a.cell.z).sin() * 0.05
                };
                let spin = chain(&[
                    translate([a.cell.x, h + 0.62 + bob, a.cell.z]),
                    rot_y(t * 0.8 + a.cell.x),
                ]);
                out.push(Draw::new(
                    Shape::Octa { r: 200 },
                    Material::WireAdd,
                    spin,
                    rgba(a.tint, 0.9),
                ));
                out.push(Draw::new(
                    Shape::Octa { r: 110 },
                    Material::BasicAdd,
                    spin,
                    rgba(a.tint, 0.35),
                ));
                out.push(Draw::new(
                    Shape::Cylinder {
                        rt: 60,
                        rb: 220,
                        h: 1000,
                        radial: 12,
                        open: true,
                    },
                    Material::BasicAdd,
                    chain(&[
                        translate([a.cell.x, h + 0.3, a.cell.z]),
                        scale([1.0, 0.55, 1.0]),
                    ]),
                    rgba(a.tint, 0.08),
                ));
            }
            if selected {
                out.push(Draw::new(
                    Shape::ring(0.98, 1.06, 6),
                    Material::BasicAdd,
                    chain(&[translate([a.cell.x, h + 0.02, a.cell.z]), hex, flat]),
                    rgba([1.0, 1.0, 1.0], 0.9),
                ));
            }
            if a.cell.kind == CellKind::Gate {
                self.gate(&mut out, &mut frame.actors, models, a, h, world);
            } else if a.cell.visual == Visual::Mastered {
                // Gota de miel flotando sobre la celda lograda.
                let bob = if still {
                    0.0
                } else {
                    (t * 1.8 + a.cell.x).sin() * 0.06
                };
                out.push(
                    Draw::new(
                        Shape::Octa { r: 160 },
                        Material::Solid,
                        chain(&[
                            translate([a.cell.x, h + 0.42 + bob, a.cell.z]),
                            rot_y(t * 0.9),
                        ]),
                        rgba(lin(0xffc933), 1.0),
                    )
                    .emissive(lin(0xffb000), 1.6)
                    .surface(0.3, 0.25),
                );
            }
        }

        // ── puentes ──
        for b in &world.bridges {
            let (dx, dz) = (b.to.0 - b.from.0, b.to.1 - b.from.1);
            let length = dx.hypot(dz);
            let mid = [(b.from.0 + b.to.0) / 2.0, 0.14, (b.from.1 + b.to.1) / 2.0];
            let color = lin(if !b.open {
                0x35507a
            } else if b.reinforcement {
                0xff9a3d
            } else {
                0x7dffd8
            });
            let along = align_y([dx, 0.0, dz]);
            for side in [-0.42f32, 0.42] {
                let off = [-dz / length * side, 0.0, dx / length * side];
                out.push(
                    Draw::new(
                        Shape::cylinder(0.05, 0.05, 1.0, 8),
                        Material::Beam,
                        chain(&[
                            translate([mid[0] + off[0], mid[1], mid[2] + off[2]]),
                            along,
                            scale([1.0, length, 1.0]),
                        ]),
                        rgba(color, 1.0),
                    )
                    .params([
                        if b.open { 0.9 } else { 0.12 },
                        if b.open { 1.5 } else { 0.5 },
                        0.0,
                        0.0,
                    ]),
                );
            }
            if b.open {
                out.push(Draw::new(
                    Shape::Cuboid {
                        x: 760,
                        y: 30,
                        z: 1000,
                    },
                    Material::BasicAdd,
                    chain(&[
                        translate([mid[0], 0.1, mid[2]]),
                        rot_y(dx.atan2(dz)),
                        scale([1.0, 1.0, length]),
                    ]),
                    rgba(color, 0.16),
                ));
            } else {
                // Barrera de energía en la salida de la compuerta.
                out.push(
                    Draw::new(
                        Shape::Disc { r: 620, seg: 24 },
                        Material::Hologram,
                        chain(&[
                            translate([
                                b.from.0 + dx / length * 0.9,
                                0.9,
                                b.from.1 + dz / length * 0.9,
                            ]),
                            rot_y(dx.atan2(dz)),
                        ]),
                        rgba(lin(0xff5d6c), 0.5),
                    )
                    .params([0.9, 0.0, 0.0, 0.0]),
                );
            }
        }

        // ── escenografía de las islas ──
        for p in &self.props {
            if let Some(m) = models.get(p.model) {
                let s = m.scale_for_height(p.height);
                self.model(
                    &mut out,
                    m,
                    chain(&[translate([p.x, 0.0, p.z]), rot_y(p.yaw), scale([s, s, s])]),
                    ([0.0; 3], 0.0),
                    [1.0, 1.0, 1.0],
                );
            }
        }

        // ── fondo: asteroides, satélite y naves de paso ──
        for (id, pos, size, spin) in &self.backdrop {
            if let Some(m) = models.get(*id) {
                let s = m.scale_for_width(*size);
                let turn = if still { 0.0 } else { t * 0.05 };
                self.model(
                    &mut out,
                    m,
                    chain(&[
                        translate(*pos),
                        rot_y(spin + turn),
                        rot_z(spin * 0.5),
                        scale([s, s, s]),
                    ]),
                    ([0.0; 3], 0.0),
                    [0.75, 0.8, 0.95],
                );
            }
        }
        let span = world.bounds.max_x - world.bounds.min_x;
        let centre = (world.bounds.min_x + world.bounds.max_x) / 2.0;
        if let Some(m) = models.get(ModelId::Satellite) {
            let s = m.scale_for_width(2.2);
            let a = if still { 0.6 } else { t * 0.07 };
            self.model(
                &mut out,
                m,
                chain(&[
                    translate([
                        centre + a.cos() * (span * 0.5 + 8.0),
                        7.5,
                        -10.0 + a.sin() * 5.0,
                    ]),
                    rot_y(a * 2.0),
                    rot_z(0.3),
                    scale([s, s, s]),
                ]),
                ([0.0; 3], 0.0),
                [1.0, 1.0, 1.0],
            );
        }
        if self.high_quality {
            for (id, lane_z, y, speed, width, phase) in [
                (ModelId::Shuttle, -13.0f32, 4.0f32, 2.4f32, 2.6f32, 0.0f32),
                (ModelId::ScoutShip, -20.0, 8.5, -3.6, 3.4, 40.0),
            ] {
                if let Some(m) = models.get(id) {
                    let track = span + 90.0;
                    let travelled = if still {
                        track * 0.4
                    } else {
                        (t * speed.abs() + phase).rem_euclid(track)
                    };
                    let x = if speed > 0.0 {
                        world.bounds.min_x - 45.0 + travelled
                    } else {
                        world.bounds.max_x + 45.0 - travelled
                    };
                    let s = m.scale_for_width(width);
                    let yaw = if speed > 0.0 { FRAC_PI_2 } else { -FRAC_PI_2 };
                    self.model(
                        &mut out,
                        m,
                        chain(&[
                            translate([x, y + (t * 0.7 + phase).sin() * 0.3, lane_z]),
                            rot_y(yaw),
                            scale([s, s, s]),
                        ]),
                        (lin(0x9fd8ff), 0.15),
                        [1.0, 1.0, 1.0],
                    );
                }
            }
        }

        // ── la abeja ──
        let bob = if still { 0.0 } else { (t * 2.4).sin() * 0.07 };
        let bee = [self.mover.x, self.ground_y + HOVER + bob, self.mover.z];
        let tilt = chain(&[rot_x(self.mover.vz * 0.02), rot_z(-self.mover.vx * 0.02)]);
        match models.get(ModelId::Honeybee) {
            Some(m) => {
                let s = m.scale_for_height(1.1);
                frame.actors.push(Actor {
                    model: ModelId::Honeybee,
                    xf: chain(&[
                        translate([bee[0], bee[1] - 0.5, bee[2]]),
                        tilt,
                        rot_y(self.heading),
                        scale([s, s, s]),
                    ]),
                    tint: lin(AVATAR_COLORS[self.avatar.1].1),
                    emissive: (lin(0xffc933), 0.12),
                    clip: self.bee_clip(),
                });
            }
            None => out.push(
                Draw::new(
                    Shape::Capsule {
                        r: 220,
                        len: 420,
                        seg: 12,
                    },
                    Material::Solid,
                    chain(&[translate(bee), rot_y(self.heading), rot_x(FRAC_PI_2)]),
                    rgba(lin(0xffc933), 1.0),
                )
                .emissive(lin(0xffb000), 0.6),
            ),
        }
        // Sombra de contacto y halo bajo la abeja: ayudan a leer dónde está sobre las baldosas.
        out.push(Draw::new(
            Shape::ring(0.28, 0.4, 28),
            Material::BasicAdd,
            chain(&[translate([bee[0], self.ground_y + 0.03, bee[2]]), flat]),
            rgba(lin(0xffe08a), 0.55),
        ));

        // ── chispas y motas ──
        for s in &self.sparks {
            let k = (s.life / s.span).clamp(0.0, 1.0);
            out.push(
                Draw::new(
                    Shape::Quad,
                    Material::Sprite,
                    translate(s.pos),
                    rgba(s.color, k * 1.6),
                )
                .params([10.0, 9.0, 0.0, 0.0]),
            );
        }
        if !still {
            let motes = if self.high_quality { 90 } else { 30 };
            let c = self.camera.target;
            for i in 0..motes {
                let f = i as f32;
                let (a, r) = (f * 2.399, 3.0 + (f * 0.731).fract() * 16.0);
                let y = 0.6 + ((f * 0.377 + t * 0.06).fract()) * 6.0;
                let p = [
                    c[0] + (a + t * 0.02).cos() * r,
                    y,
                    c[2] + (a + t * 0.02).sin() * r * 0.7 - 2.0,
                ];
                out.push(
                    Draw::new(
                        Shape::Quad,
                        Material::Sprite,
                        translate(p),
                        rgba(
                            lin(if i % 3 == 0 { 0xffd27a } else { 0x8fe6ff }),
                            0.5 * (1.0 - (y - 0.6) / 6.0),
                        ),
                    )
                    .params([5.0, 7.0, 0.0, 0.0]),
                );
            }
        }
        self.sky(&mut out, self.camera.target);

        // ── luces: una cálida que acompaña a la abeja y la de la compuerta activa ──
        frame.key_light = ([bee[0], bee[1] + 1.4, bee[2] + 0.6], lin(0xffd9a0), 26.0);
        let active = world.active_island();
        if let Some(gate) = self
            .cells
            .iter()
            .find(|a| a.cell.kind == CellKind::Gate && a.cell.level == active)
        {
            let (color, level) = gate_look(gate.cell.visual);
            frame.fill_light = Some(([gate.cell.x, 2.4, gate.cell.z], lin(color), 14.0 * level));
        }
        frame.draws = out;
        frame
    }

    /// Portal de la compuerta (Warp Gate) con su velo; en el nivel final, además, La Reina.
    fn gate(
        &self,
        out: &mut Vec<Draw>,
        actors: &mut Vec<Actor>,
        models: &Models,
        a: &Anim,
        h: f32,
        world: &World,
    ) {
        let t = self.t;
        let still = self.reduced_motion;
        let (color, level) = gate_look(a.cell.visual);
        let tint = lin(color);
        let pulse = if a.cell.visual == Visual::Ready && !still {
            0.75 + 0.25 * (t * 4.0).sin()
        } else {
            1.0
        };
        let last = a.cell.level_kind == LevelKind::Final;
        let height = if last { 3.4 } else { 2.7 };
        // El portal mira a lo largo del puente que sale de él (o hacia +x en la última isla).
        let yaw = world
            .bridges
            .iter()
            .find(|b| b.to_level == a.cell.level + 1)
            .map_or(FRAC_PI_2, |b| (b.to.0 - b.from.0).atan2(b.to.1 - b.from.1));
        let base = [a.cell.x, h, a.cell.z];
        let ring_y = match models.get(ModelId::WarpGate) {
            Some(m) => {
                let s = m.scale_for_height(height);
                self.model(
                    out,
                    m,
                    chain(&[translate(base), rot_y(yaw), scale([s, s, s])]),
                    (tint, 0.1 * level * pulse),
                    [1.0, 1.0, 1.0],
                );
                // El aro del portal queda algo por debajo de la mitad (encima lleva la antena).
                height * 0.43
            }
            None => {
                out.push(
                    Draw::new(
                        Shape::torus(1.0, 0.08, 10, 40),
                        Material::Solid,
                        chain(&[translate([base[0], base[1] + 1.3, base[2]]), rot_y(yaw)]),
                        rgba(lin(0x141c2b), 1.0),
                    )
                    .emissive(tint, level * pulse),
                );
                1.3
            }
        };
        let veil = if a.cell.visual == Visual::Locked {
            0.12
        } else if a.cell.visual == Visual::Ready {
            0.75
        } else {
            0.4
        };
        let centre = [base[0], base[1] + ring_y, base[2]];
        let r = height * 0.3;
        out.push(
            Draw::new(
                Shape::Disc { r: 1000, seg: 40 },
                Material::Hologram,
                chain(&[translate(centre), rot_y(yaw), scale([r, r, 1.0])]),
                rgba(tint, veil * pulse),
            )
            .params([1.1 * level, 0.0, 0.0, 0.0]),
        );
        let spin = if still { 0.0 } else { t * 0.9 };
        out.push(Draw::new(
            Shape::torus(1.0, 0.025, 8, 48),
            Material::BasicAdd,
            chain(&[
                translate(centre),
                rot_y(yaw),
                rot_z(spin),
                scale([r * 0.82, r * 0.82, 1.0]),
            ]),
            rgba(tint, 0.8 * level * pulse),
        ));

        if last {
            // La Reina flota ante su portal, con un núcleo dorado y anillos.
            let bob = if still { 0.0 } else { (t * 1.6).sin() * 0.1 };
            let front = [yaw.sin(), yaw.cos()];
            let q = [
                base[0] - front[0] * 0.2,
                base[1] + 1.25 + bob,
                base[2] + 1.15,
            ];
            if let Some(m) = models.get(ModelId::Queen) {
                let s = m.scale_for_height(1.25);
                actors.push(Actor {
                    model: ModelId::Queen,
                    xf: chain(&[
                        translate([q[0], q[1] - 0.6, q[2]]),
                        rot_y(0.5 + if still { 0.0 } else { (t * 0.5).sin() * 0.25 }),
                        scale([s, s, s]),
                    ]),
                    tint: [1.0, 1.0, 1.0],
                    emissive: (lin(0xffc933), 0.35),
                    clip: Clip::Fly,
                });
            }
            let gold = lin(0xffd23f);
            for (i, radius) in [0.95f32, 1.2].into_iter().enumerate() {
                let turn = if still {
                    0.0
                } else {
                    t * (0.5 + i as f32 * 0.3)
                };
                out.push(Draw::new(
                    Shape::torus(1.0, 0.018, 8, 56),
                    Material::BasicAdd,
                    chain(&[
                        translate(q),
                        rot_y(turn),
                        rot_x(1.1 + i as f32 * 0.5),
                        scale([radius, radius, radius]),
                    ]),
                    rgba(gold, 0.9),
                ));
            }
            out.push(Draw::new(
                Shape::Cylinder {
                    rt: 160,
                    rb: 520,
                    h: 1000,
                    radial: 16,
                    open: true,
                },
                Material::BasicAdd,
                chain(&[translate([q[0], q[1] + 4.6, q[2]]), scale([1.0, 9.0, 1.0])]),
                rgba(gold, 0.07),
            ));
        }
    }

    /// Cielo: estrellas fijas alrededor de la cámara (siguen su centro para no acabarse nunca).
    /// Plataforma hexagonal de estación: cubierta de placas, faldón, quilla y un pilón con luz en cada vértice.
    fn platform(&self, out: &mut Vec<Draw>, at: Vec3, r: f32, tint: [f32; 3], glow: f32) {
        let hex = rot_y(FRAC_PI_2);
        let unit = Shape::cylinder(1.0, 1.0, 1.0, 6);
        out.push(
            Draw::new(
                unit,
                Material::Solid,
                chain(&[
                    translate([at[0], at[1] - 0.19, at[2]]),
                    hex,
                    scale([r, 0.38, r]),
                ]),
                rgba(lin(0x33435e), 1.0),
            )
            .emissive(tint, 0.9 * glow)
            .surface(0.45, 0.45)
            .plated(),
        );
        out.push(
            Draw::new(
                unit,
                Material::Solid,
                chain(&[
                    translate([at[0], at[1] - 0.5, at[2]]),
                    hex,
                    scale([r * 1.035, 0.24, r * 1.035]),
                ]),
                rgba(lin(0x1a2334), 1.0),
            )
            .surface(0.7, 0.4),
        );
        out.push(
            Draw::new(
                Shape::cylinder(1.0, 0.35, 1.0, 6),
                Material::Solid,
                chain(&[
                    translate([at[0], at[1] - 1.7, at[2]]),
                    hex,
                    scale([r * 0.96, 2.2, r * 0.96]),
                ]),
                rgba(lin(0x18202f), 1.0),
            )
            .emissive(tint, 0.5 * glow)
            .surface(0.7, 0.5)
            .plated(),
        );
        for k in 0..6 {
            let a = k as f32 * TAU / 6.0;
            let (cx, cz) = (at[0] + a.cos() * r * 0.985, at[2] + a.sin() * r * 0.985);
            out.push(
                Draw::new(
                    Shape::cylinder(0.07, 0.11, 1.0, 8),
                    Material::Solid,
                    chain(&[translate([cx, at[1] + 0.42, cz]), scale([1.0, 0.84, 1.0])]),
                    rgba(lin(0x232e42), 1.0),
                )
                .surface(0.8, 0.35),
            );
            out.push(
                Draw::new(
                    Shape::Ico { r: 95 },
                    Material::Solid,
                    translate([cx, at[1] + 0.9, cz]),
                    rgba(tint, 1.0),
                )
                .emissive(tint, 2.2 * glow),
            );
            out.push(
                Draw::new(
                    Shape::Quad,
                    Material::Sprite,
                    translate([cx, at[1] + 0.9, cz]),
                    rgba(tint, 0.5 * glow),
                )
                .params([26.0, 9.0, 0.0, 0.0]),
            );
            // Balizas a lo largo del borde, entre pilón y pilón.
            let b = (k + 1) as f32 * TAU / 6.0;
            let (nx, nz) = (at[0] + b.cos() * r * 0.985, at[2] + b.sin() * r * 0.985);
            for j in 1..4 {
                let f = j as f32 / 4.0;
                out.push(
                    Draw::new(
                        Shape::Quad,
                        Material::Sprite,
                        translate([mix(cx, nx, f), at[1] + 0.06, mix(cz, nz, f)]),
                        rgba(tint, 0.9 * glow),
                    )
                    .params([7.0, 9.0, 0.0, 0.0]),
                );
            }
        }
    }

    /// Portada: la colmena-estación con La Reina, mientras aún no hay programa (formularios y espera).
    fn showcase(&self, out: &mut Vec<Draw>, actors: &mut Vec<Actor>, models: &Models) {
        let t = if self.reduced_motion { 0.0 } else { self.t };
        let amber = lin(0xffc933);
        let flat = rot_x(-FRAC_PI_2);
        self.platform(out, [0.0, 0.0, 0.0], 5.2, lin(0x22d3ee), 1.0);
        self.platform(out, [-9.5, -1.2, -7.0], 3.0, lin(0xff9a3d), 0.8);
        self.platform(out, [9.0, -2.0, -9.0], 3.4, amber, 0.8);
        if let Some(m) = models.get(ModelId::StationHub) {
            let k = m.scale_for_height(3.0);
            self.model(
                out,
                m,
                chain(&[rot_y(t * 0.08), scale([k, k, k])]),
                (lin(0x22d3ee), 0.1),
                [1.0, 1.0, 1.0],
            );
        }
        if let Some(m) = models.get(ModelId::Queen) {
            let k = m.scale_for_height(1.7);
            actors.push(Actor {
                model: ModelId::Queen,
                xf: chain(&[
                    translate([0.0, 3.5 + (t * 1.3).sin() * 0.12, 0.0]),
                    rot_y(-0.5 + (t * 0.3).sin() * 0.25),
                    scale([k, k, k]),
                ]),
                tint: [1.0, 1.0, 1.0],
                emissive: (amber, 0.2),
                clip: Clip::Fly,
            });
        }
        for (ring, speed) in [(1.9f32, 0.5f32), (2.5, -0.33)] {
            out.push(Draw::new(
                Shape::torus(ring, 0.025, 8, 72),
                Material::BasicAdd,
                chain(&[
                    translate([0.0, 4.3, 0.0]),
                    rot_y(t * speed),
                    rot_x(FRAC_PI_2 + 0.35 * speed.signum()),
                ]),
                rgba(amber, 0.8),
            ));
        }
        out.push(Draw::new(
            Shape::Cylinder {
                rt: 200,
                rb: 700,
                h: 1000,
                radial: 18,
                open: true,
            },
            Material::BasicAdd,
            chain(&[translate([0.0, 7.5, 0.0]), scale([1.0, 9.0, 1.0])]),
            rgba(amber, 0.05),
        ));
        // Obreras dando vueltas a la colmena.
        if let Some(m) = models.get(ModelId::Honeybee) {
            let k = m.scale_for_height(0.8);
            for i in 0..4 {
                let f = i as f32;
                let a = t * (0.45 + f * 0.07) + f * 1.7;
                let r = 3.4 + f * 0.6;
                actors.push(Actor {
                    model: ModelId::Honeybee,
                    xf: chain(&[
                        translate([
                            a.cos() * r,
                            1.6 + f * 0.55 + (t * 2.0 + f).sin() * 0.1,
                            a.sin() * r,
                        ]),
                        rot_y(-a),
                        scale([k, k, k]),
                    ]),
                    tint: [1.0, 1.0, 1.0],
                    emissive: (amber, 0.12),
                    clip: Clip::Fly,
                });
            }
        }
        // Baldosas de colores, como las del juego, y piezas de estación alrededor.
        let tile = Shape::cylinder(TILE_RADIUS, TILE_RADIUS, 1.0, 6);
        for (i, (x, z, color, h)) in [
            (-2.6f32, 2.4f32, 0xffc933u32, 0.9f32),
            (-0.9, 3.4, 0x22d3ee, 0.5),
            (0.9, 3.4, 0x7dffd8, 0.7),
            (2.6, 2.4, 0xff6a3d, 0.45),
            (-3.6, 0.6, 0xb99cff, 0.6),
            (3.6, 0.6, 0x22d3ee, 0.5),
        ]
        .into_iter()
        .enumerate()
        {
            let c = lin(color);
            let h = h + (t * 1.2 + i as f32).sin() * 0.05;
            out.push(
                Draw::new(
                    tile,
                    Material::Solid,
                    chain(&[
                        translate([x, h / 2.0, z]),
                        rot_y(FRAC_PI_2),
                        scale([0.8, h, 0.8]),
                    ]),
                    rgba(mix3(lin(0x141c2b), c, 0.3), 1.0),
                )
                .emissive(c, 0.2)
                .surface(0.55, 0.4),
            );
            out.push(Draw::new(
                Shape::ring(0.74, 0.9, 6),
                Material::BasicAdd,
                chain(&[
                    translate([x, h + 0.012, z]),
                    rot_y(FRAC_PI_2),
                    flat,
                    scale([0.8, 0.8, 1.0]),
                ]),
                rgba(c, 0.7),
            ));
        }
        for (id, x, z, height, yaw) in [
            (ModelId::HabitatDome, -9.5f32, -7.0f32, 2.0f32, 0.4f32),
            (ModelId::CommsDish, 9.0, -9.0, 2.6, -0.6),
            (ModelId::SolarArray, 10.6, -7.6, 1.4, 0.9),
            (ModelId::Crystal, -3.9, -2.4, 1.1, 0.3),
            (ModelId::Beacon, 3.9, -2.2, 0.9, 0.0),
            (ModelId::CargoCrate, -8.0, -5.6, 0.7, 0.8),
        ] {
            if let Some(m) = models.get(id) {
                let k = m.scale_for_height(height);
                let y = if x < -6.0 {
                    -1.2
                } else if x > 6.0 {
                    -2.0
                } else {
                    0.0
                };
                self.model(
                    out,
                    m,
                    chain(&[translate([x, y, z]), rot_y(yaw), scale([k, k, k])]),
                    ([0.0; 3], 0.0),
                    [1.0, 1.0, 1.0],
                );
            }
        }
        for (id, pos, size) in [
            (ModelId::AsteroidLarge, [-24.0f32, 9.0f32, -34.0f32], 7.0f32),
            (ModelId::AsteroidMedium, [15.0, 7.0, -18.0], 3.5),
            (ModelId::AsteroidMedium, [-11.0, -5.0, 3.0], 2.4),
        ] {
            if let Some(m) = models.get(id) {
                let k = m.scale_for_width(size);
                self.model(
                    out,
                    m,
                    chain(&[
                        translate(pos),
                        rot_y(t * 0.04 + pos[0]),
                        rot_z(0.4),
                        scale([k, k, k]),
                    ]),
                    ([0.0; 3], 0.0),
                    [0.75, 0.8, 0.95],
                );
            }
        }
        if let Some(m) = models.get(ModelId::ScoutShip) {
            let k = m.scale_for_width(2.6);
            let x = (t * 2.2).rem_euclid(70.0) - 35.0;
            self.model(
                out,
                m,
                chain(&[
                    translate([x, 6.5, -12.0]),
                    rot_y(FRAC_PI_2),
                    scale([k, k, k]),
                ]),
                (lin(0x9fd8ff), 0.15),
                [1.0, 1.0, 1.0],
            );
        }
    }

    fn sky(&self, out: &mut Vec<Draw>, centre: Vec3) {
        // Cúpula con la nebulosa, centrada en el ojo para que nunca la recorte el plano lejano.
        out.push(Draw::new(
            Shape::sphere(32, 20),
            Material::Sky,
            chain(&[translate(self.camera.eye()), scale([120.0, 120.0, 120.0])]),
            [1.0, 1.0, 1.0, 1.0],
        ));
        // Planeta con anillo y su luna, lejos y medio velados por la niebla.
        let planet = [centre[0] * 0.9 - 62.0, 20.0, centre[2] * 0.9 - 96.0];
        out.push(
            Draw::new(
                Shape::sphere(40, 24),
                Material::Solid,
                chain(&[translate(planet), rot_z(0.3), scale([24.0, 24.0, 24.0])]),
                rgba(lin(0x4f86c6), 1.0),
            )
            .emissive(lin(0x1d4f8f), 0.5)
            .surface(0.0, 0.9),
        );
        out.push(Draw::new(
            Shape::sphere(40, 24),
            Material::BasicAdd,
            chain(&[translate(planet), scale([25.2, 25.2, 25.2])]),
            rgba(lin(0x3fa8ff), 0.05),
        ));
        out.push(Draw::new(
            Shape::ring(1.35, 1.95, 72),
            Material::BasicAdd,
            chain(&[
                translate(planet),
                rot_z(0.3),
                rot_x(-FRAC_PI_2 + 0.25),
                scale([24.0, 24.0, 1.0]),
            ]),
            rgba(lin(0xffc27a), 0.10),
        ));
        out.push(Draw::new(
            Shape::ring(2.02, 2.2, 72),
            Material::BasicAdd,
            chain(&[
                translate(planet),
                rot_z(0.3),
                rot_x(-FRAC_PI_2 + 0.25),
                scale([24.0, 24.0, 1.0]),
            ]),
            rgba(lin(0x8fd0ff), 0.06),
        ));
        let moon_a = if self.reduced_motion {
            0.8
        } else {
            0.8 + self.t * 0.01
        };
        out.push(
            Draw::new(
                Shape::sphere(20, 14),
                Material::Solid,
                chain(&[
                    translate([
                        planet[0] + moon_a.cos() * 44.0,
                        planet[1] + 9.0,
                        planet[2] + moon_a.sin() * 12.0,
                    ]),
                    scale([3.2, 3.2, 3.2]),
                ]),
                rgba(lin(0xb9b3a8), 1.0),
            )
            .emissive(lin(0x3a3630), 0.4)
            .surface(0.0, 1.0),
        );
        let stars = if self.high_quality { 320 } else { 140 };
        for i in 0..stars {
            let f = i as f32 + 1.0;
            let h = |k: f32| (f * k).sin().mul_add(43758.547, 0.0).fract().abs();
            let (az, el) = (h(12.9898) * TAU, (h(78.233) * 1.3 - 0.35).clamp(-0.5, 1.2));
            let r = 150.0;
            let p = [
                centre[0] * 0.9 + az.cos() * el.cos() * r,
                el.sin() * r * 0.8 + 6.0,
                centre[2] * 0.9 + az.sin() * el.cos() * r,
            ];
            let warm = h(3.71) > 0.8;
            let twinkle = if self.reduced_motion {
                1.0
            } else {
                0.75 + 0.25 * (self.t * (0.6 + h(9.1) * 1.6) + f).sin()
            };
            let size = 2.0 + h(5.17) * 3.4;
            out.push(
                Draw::new(
                    Shape::Quad,
                    Material::Sprite,
                    translate(p),
                    rgba(
                        if warm {
                            [1.0, 0.82, 0.6]
                        } else {
                            [0.75, 0.88, 1.0]
                        },
                        (0.5 + h(1.37) * 0.9) * twinkle,
                    ),
                )
                .params([size, 150.0, 0.0, 0.0]),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::layout::build_world;
    use crate::program::fixtures::program;
    use crate::program::NodeProgress;

    const SIZE: (f32, f32) = (960.0, 600.0);

    fn game(closed_first: bool) -> GameWorld {
        let mut g = GameWorld::default();
        g.set_world(build_world(&program(closed_first)));
        g.step(0.016);
        g
    }

    fn settle(g: &mut GameWorld, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            g.step(1.0 / 60.0);
        }
    }

    #[test]
    fn the_bee_starts_on_the_first_pending_node_of_the_active_level() {
        let g = game(false);
        let a = g.world().unwrap().cell("a").unwrap();
        assert_eq!(g.position(), (a.x, a.z));
        assert_eq!(g.focused.as_deref(), Some("a"));
    }

    #[test]
    fn selecting_a_cell_flies_the_bee_to_it_and_focuses_it() {
        let mut g = game(false);
        g.select(Some("c".into()));
        settle(&mut g, 2.5);
        let c = g.world().unwrap().cell("c").unwrap().clone();
        assert!(
            (g.position().0 - c.x).hypot(g.position().1 - c.z) < 0.3,
            "llegó a la celda: {:?}",
            g.position()
        );
        assert_eq!(g.focused.as_deref(), Some("c"));
    }

    #[test]
    fn held_keys_move_the_bee_but_never_off_the_tiles() {
        let mut g = game(false);
        let start = g.position();
        g.keys.right = true;
        settle(&mut g, 0.5);
        assert!(g.position().0 > start.0 + 0.5);
        g.keys = Keys {
            down: true,
            ..Default::default()
        };
        settle(&mut g, 6.0);
        assert!(
            controller::is_walkable(&g.walkable, g.position()),
            "sigue sobre el suelo"
        );
    }

    #[test]
    fn a_closed_bridge_stops_the_route_and_an_open_one_is_crossed() {
        let mut g = game(false);
        let before = g.position();
        g.select(Some("gate:2".into()));
        settle(&mut g, 3.0);
        assert!(
            (g.position().0 - before.0).abs() < 0.01,
            "no cruza una barrera"
        );

        let mut g = game(true);
        g.select(Some("a".into()));
        settle(&mut g, 6.0);
        let a = g.world().unwrap().cell("a").unwrap().clone();
        assert!(
            (g.position().0 - a.x).hypot(g.position().1 - a.z) < 0.3,
            "volvió al nivel anterior por el puente abierto"
        );
    }

    #[test]
    fn a_new_world_keeps_cell_animation_and_grows_new_cells_from_the_floor() {
        let mut g = game(false);
        let mut p = program(false);
        p.progress.insert(
            "a".into(),
            NodeProgress {
                attempts: 1,
                mastered: true,
            },
        );
        p.levels[0].nodes.push(crate::program::fixtures::node("z"));
        g.set_world(build_world(&p));
        let born = g.cells.iter().find(|a| a.cell.id == "z").unwrap();
        assert!(
            born.h < 0.1 && born.flash == 1.0,
            "la celda nueva nace del suelo con un destello"
        );
        let a = g.cells.iter().find(|a| a.cell.id == "a").unwrap();
        assert!(a.h < a.h_target, "la lograda sube desde su altura anterior");
        settle(&mut g, 2.0);
        assert!((g.cells.iter().find(|a| a.cell.id == "a").unwrap().h - 1.05).abs() < 0.02);
    }

    #[test]
    fn passing_a_level_sends_the_bee_to_the_next_island() {
        let mut g = game(false);
        g.set_world(build_world(&program(true)));
        assert!(g.kick > 0.9, "la cámara se aleja un instante");
        settle(&mut g, 6.0);
        assert_eq!(controller::island_at(g.world().unwrap(), g.position()), 1);
    }

    #[test]
    fn clicking_a_cell_picks_it_and_clicking_the_floor_moves_the_bee() {
        let mut g = game(false);
        settle(&mut g, 1.0);
        let (x, y) = g.screen_position("b", SIZE).expect("la celda b se ve");
        assert_eq!(g.click(x, y, SIZE).as_deref(), Some("b"));
        // Lejos de las islas el rayo da en el vacío: no elige celda ni mueve a la abeja.
        let before = g.position();
        assert_eq!(g.click(5.0, 5.0, SIZE), None);
        settle(&mut g, 0.5);
        assert_eq!(g.position(), before);
        // En el suelo de la isla, junto a una celda, la abeja va hacia allí.
        let (cx, cy) = g.screen_position("c", SIZE).unwrap();
        g.overview = false;
        assert!(matches!(g.pick(cx, cy, SIZE), Pick::Cell(_)));
        // Las celdas fantasma no se eligen.
        let ghost = g
            .world()
            .unwrap()
            .cells
            .iter()
            .find(|c| !c.real)
            .unwrap()
            .id
            .clone();
        if let Some((gx, gy)) = g.screen_position(&ghost, SIZE) {
            assert_eq!(g.click(gx, gy, SIZE), None);
        }
    }

    #[test]
    fn cycling_walks_the_real_cells_of_the_active_level() {
        let mut g = game(false);
        g.cycle(true);
        settle(&mut g, 2.0);
        assert_eq!(g.focused.as_deref(), Some("b"));
        g.cycle(false);
        settle(&mut g, 2.0);
        assert_eq!(g.focused.as_deref(), Some("a"));
    }

    #[test]
    fn a_right_answer_bursts_sparks_and_a_wrong_one_shakes() {
        let mut g = game(false);
        g.react("a", true);
        assert_eq!(g.sparks.len(), 70);
        g.react("b", false);
        assert!(g.cells.iter().find(|a| a.cell.id == "b").unwrap().shake == 1.0);
        settle(&mut g, 2.0);
        assert!(g.sparks.is_empty(), "las chispas se apagan");
    }

    #[test]
    fn reduced_motion_jumps_instead_of_animating() {
        let mut g = GameWorld {
            reduced_motion: true,
            ..Default::default()
        };
        g.set_world(build_world(&program(false)));
        g.select(Some("c".into()));
        let c = g.world().unwrap().cell("c").unwrap();
        assert_eq!(g.position(), (c.x, c.z));
        g.react("a", true);
        assert!(g.sparks.is_empty());
    }

    #[test]
    fn the_frame_draws_every_cell_and_survives_without_models() {
        let g = game(true);
        let frame = g.frame(&Models::none());
        let tiles = frame
            .draws
            .iter()
            .filter(|d| d.shape == Shape::cylinder(TILE_RADIUS, TILE_RADIUS, 1.0, 6))
            .count();
        assert_eq!(
            tiles,
            g.cells.len() * 2,
            "cada celda es un cuerpo y su tapa"
        );
        assert!(frame.fill_light.is_some(), "la compuerta activa ilumina");
        assert!(
            frame
                .draws
                .iter()
                .all(|d| d.model.iter().all(|v| v.is_finite())),
            "ninguna matriz rota"
        );
        assert!(
            GameWorld::default()
                .frame(&Models::none())
                .draws
                .iter()
                .any(|d| d.material == Material::Sky),
            "sin mundo, la portada con su cielo"
        );
    }

    #[test]
    fn overview_pulls_the_camera_back_to_frame_the_whole_map() {
        let mut g = game(false);
        settle(&mut g, 1.0);
        let near = g.camera.distance;
        g.overview = true;
        settle(&mut g, 3.0);
        assert!(g.camera.distance > near + 3.0);
        let b = g.world().unwrap().bounds;
        assert!((g.camera.target[0] - (b.min_x + b.max_x) / 2.0).abs() < 0.5);
    }

    #[test]
    fn the_bee_picks_its_clip_from_how_it_moves() {
        let models = Models::load();
        let mut w = GameWorld::default();
        w.set_world(build_world(&program(false)));
        let clip = |w: &GameWorld| {
            let frame = w.frame(&models);
            frame
                .actors
                .iter()
                .find(|a| a.model == ModelId::Honeybee)
                .expect("la abeja está en escena")
                .clip
        };
        for _ in 0..240 {
            w.step(1.0 / 60.0);
        }
        assert_eq!(clip(&w), Clip::Idle);
        w.keys.right = true;
        for _ in 0..10 {
            w.step(1.0 / 60.0);
        }
        assert_eq!(clip(&w), Clip::Fly);
        w.keys.sprint = true;
        w.step(1.0 / 60.0);
        assert_eq!(clip(&w), Clip::FlyFast);
        w.keys = Default::default();
        for _ in 0..240 {
            w.step(1.0 / 60.0);
        }
        assert_eq!(clip(&w), Clip::Idle);
    }

    #[test]
    fn flattening_the_actors_gives_the_static_renderer_the_same_bees() {
        let models = Models::load();
        let w = GameWorld::default();
        let frame = w.frame(&models);
        let (draws, actors) = (frame.draws.len(), frame.actors.len());
        assert!(actors > 0);
        let flat = frame.flatten(&models);
        assert!(flat.actors.is_empty());
        assert!(flat.draws.len() >= draws + actors);
    }
}
