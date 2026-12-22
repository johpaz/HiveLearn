//! Tipos de la lista de dibujos: cada fotograma el mundo dice qué mallas pintar, con qué material y dónde.
//! Lógica pura (sin GPU). Adaptado de la Oficina 3D de hive-desktop-rune.

use super::camera::{Mat4, Vec3};
use super::mesh::Mesh;
use super::models::{ModelId, Models};
use super::xform::{chain, translate};

fn milli(v: f32) -> u32 {
    (v * 1000.0).round() as u32
}

/// Malla paramétrica; las medidas van en milésimas para poder usarla como clave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Disc {
        r: u32,
        seg: u16,
    },
    Sphere {
        w: u16,
        h: u16,
    },
    Torus {
        r: u32,
        tube: u32,
        radial: u16,
        tubular: u16,
        arc: u32,
    },
    Cylinder {
        rt: u32,
        rb: u32,
        h: u32,
        radial: u16,
        open: bool,
    },
    Cone {
        r: u32,
        h: u32,
        radial: u16,
    },
    Ring {
        inner: u32,
        outer: u32,
        seg: u16,
    },
    Cuboid {
        x: u32,
        y: u32,
        z: u32,
    },
    Capsule {
        r: u32,
        len: u32,
        seg: u16,
    },
    Octa {
        r: u32,
    },
    Ico {
        r: u32,
    },
    /// Cuadrado unidad para sprites.
    Quad,
    /// Malla cargada de un GLB (índice en la lista de modelos).
    Model(u16),
}

impl Shape {
    pub fn sphere(w: u16, h: u16) -> Shape {
        Shape::Sphere { w, h }
    }
    pub fn torus(r: f32, tube: f32, radial: u16, tubular: u16) -> Shape {
        Shape::Torus {
            r: milli(r),
            tube: milli(tube),
            radial,
            tubular,
            arc: milli(std::f32::consts::TAU),
        }
    }
    pub fn cylinder(rt: f32, rb: f32, h: f32, radial: u16) -> Shape {
        Shape::Cylinder {
            rt: milli(rt),
            rb: milli(rb),
            h: milli(h),
            radial,
            open: false,
        }
    }
    pub fn cone(r: f32, h: f32, radial: u16) -> Shape {
        Shape::Cone {
            r: milli(r),
            h: milli(h),
            radial,
        }
    }
    pub fn ring(inner: f32, outer: f32, seg: u16) -> Shape {
        Shape::Ring {
            inner: milli(inner),
            outer: milli(outer),
            seg,
        }
    }

    pub fn build(&self) -> Mesh {
        let f = |v: u32| v as f32 / 1000.0;
        match *self {
            Shape::Disc { r, seg } => Mesh::disc(f(r), seg as usize),
            Shape::Sphere { w, h } => Mesh::sphere(1.0, w as usize, h as usize),
            Shape::Torus {
                r,
                tube,
                radial,
                tubular,
                arc,
            } => Mesh::torus(f(r), f(tube), radial as usize, tubular as usize, f(arc)),
            Shape::Cylinder {
                rt,
                rb,
                h,
                radial,
                open,
            } => Mesh::cylinder(f(rt), f(rb), f(h), radial as usize, open),
            Shape::Cone { r, h, radial } => Mesh::cone(f(r), f(h), radial as usize),
            Shape::Ring { inner, outer, seg } => Mesh::ring(f(inner), f(outer), seg as usize),
            Shape::Cuboid { x, y, z } => Mesh::cuboid([f(x), f(y), f(z)]),
            Shape::Capsule { r, len, seg } => Mesh::capsule(f(r), f(len), seg as usize),
            Shape::Octa { r } => Mesh::octahedron(f(r)),
            Shape::Ico { r } => Mesh::icosahedron(f(r)),
            Shape::Quad => Mesh::quad(),
            // Las mallas cargadas las aporta el renderer, que tiene la lista de modelos.
            Shape::Model(_) => Mesh::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Material {
    /// Suelo hexagonal: aditivo, sin escribir profundidad.
    Floor,
    /// Iluminado y opaco.
    Solid,
    /// Iluminado y translúcido (alas), de doble cara.
    SolidAlpha,
    /// Sin iluminación y opaco.
    Basic,
    /// Sin iluminación y aditivo.
    BasicAdd,
    Hologram,
    Beam,
    /// Cuadrado que mira a la cámara con un disco suave (partículas): `p0.x` tamaño en píxeles, `p0.y` atenuación.
    Sprite,
    /// Aristas, aditivo.
    WireAdd,
    /// Cúpula del cielo con nebulosa procedural, aditiva.
    Sky,
}

/// Un dibujo: malla, material, transformación y parámetros que cada material interpreta a su manera.
///
/// - `Solid`/`SolidAlpha`: `color.rgb` base, `color.a` opacidad; `p0` = emisivo rgb + intensidad; `p1.x` metal, `p1.y` rugosidad.
/// - `Hologram`: `color.a` opacidad; `p0.x` intensidad, `p0.y` glitch.
/// - `Basic`/`BasicAdd`/`WireAdd`: `color` con su opacidad.
/// - `Beam`: `p0.x` velocidad, `p0.y` intensidad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    pub shape: Shape,
    pub material: Material,
    pub model: Mat4,
    pub color: [f32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
}

/// Animación de un personaje; coincide con los clips que traen los GLB de las abejas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Clip {
    #[default]
    Idle,
    Fly,
    FlyFast,
}

impl Clip {
    /// Posición del clip dentro del GLB.
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Un personaje con esqueleto. `xf` lo coloca apoyado en su origen, como a los demás modelos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Actor {
    pub model: ModelId,
    pub xf: Mat4,
    pub tint: [f32; 3],
    /// Color lineal e intensidad.
    pub emissive: ([f32; 3], f32),
    pub clip: Clip,
}

#[derive(Clone, Debug)]
pub struct SceneFrame {
    pub draws: Vec<Draw>,
    /// Personajes animados. Un renderer sin esqueletos los dibuja con `flatten`.
    pub actors: Vec<Actor>,
    /// Sin movimiento: los personajes se quedan en la primera pose de su clip.
    pub still: bool,
    /// Luz puntual principal: posición, color lineal e intensidad.
    pub key_light: (Vec3, [f32; 3], f32),
    /// Segunda luz puntual opcional: posición, color lineal e intensidad.
    pub fill_light: Option<(Vec3, [f32; 3], f32)>,
    /// Luz ambiente (rgb lineal por intensidad) e intensidad del sol.
    pub ambient: [f32; 3],
    pub sun: f32,
    /// Niebla: distancia a la que empieza y a la que tapa del todo.
    pub fog: (f32, f32),
}

impl Default for SceneFrame {
    fn default() -> Self {
        SceneFrame {
            draws: Vec::new(),
            actors: Vec::new(),
            still: false,
            key_light: ([0.0, 6.0, 0.0], [1.0, 0.8, 0.5], 0.0),
            fill_light: None,
            ambient: [1.5, 1.6, 1.9],
            sun: 3.0,
            fog: (60.0, 170.0),
        }
    }
}

impl SceneFrame {
    /// Convierte los personajes en mallas quietas, para el renderer que no anima esqueletos.
    pub fn flatten(mut self, models: &Models) -> SceneFrame {
        for a in std::mem::take(&mut self.actors) {
            if let Some(m) = models.get(a.model) {
                m.draw(&mut self.draws, a.xf, a.emissive, a.tint);
            }
        }
        self
    }
}

impl super::models::Model {
    /// Añade el modelo a la lista de dibujos: su parte opaca y, si tiene, la translúcida.
    pub fn draw(&self, out: &mut Vec<Draw>, xf: Mat4, emissive: ([f32; 3], f32), tint: [f32; 3]) {
        let color = |a: f32| [tint[0], tint[1], tint[2], a];
        if let Some(shape) = self.opaque {
            out.push(
                Draw::new(shape, Material::Solid, xf, color(1.0))
                    .emissive(emissive.0, emissive.1)
                    .surface(0.1, 0.75),
            );
        }
        if let Some((shape, opacity)) = self.alpha {
            out.push(
                Draw::new(shape, Material::SolidAlpha, xf, color(opacity))
                    .emissive([0.6, 0.8, 1.0], 0.25)
                    .surface(0.0, 0.4),
            );
        }
    }

    /// Transformación del GLB original para que quede donde estaría el modelo ya centrado.
    pub fn place(&self, xf: Mat4) -> Mat4 {
        chain(&[xf, translate(self.shift)])
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Color `0xrrggbb` en sRGB a RGB lineal.
pub fn lin(hex: u32) -> [f32; 3] {
    let c = [
        ((hex >> 16) & 255) as f32 / 255.0,
        ((hex >> 8) & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
    ];
    [
        srgb_to_linear(c[0]),
        srgb_to_linear(c[1]),
        srgb_to_linear(c[2]),
    ]
}

impl Draw {
    pub fn new(shape: Shape, material: Material, model: Mat4, color: [f32; 4]) -> Draw {
        Draw {
            shape,
            material,
            model,
            color,
            p0: [0.0; 4],
            p1: [0.0, 0.7, 0.0, 0.0],
        }
    }
    pub fn emissive(mut self, rgb: [f32; 3], intensity: f32) -> Draw {
        self.p0 = [rgb[0], rgb[1], rgb[2], intensity];
        self
    }
    pub fn surface(mut self, metal: f32, rough: f32) -> Draw {
        self.p1 = [metal, rough, 0.0, 0.0];
        self
    }
    /// Chapa de estación: placas hexagonales arriba y franjas en los costados; el emisivo solo enciende las juntas.
    pub fn plated(mut self) -> Draw {
        self.p1[2] = 1.0;
        self
    }
    pub fn params(mut self, p0: [f32; 4]) -> Draw {
        self.p0 = p0;
        self
    }
}
