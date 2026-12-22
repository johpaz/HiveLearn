//! Modelos de Polyfork (GLB, color por vértice, sin texturas) convertidos a mallas del renderer.
//!
//! Cada modelo se aplana: la jerarquía de nodos se hornea en los vértices, que quedan centrados en su huella
//! (x, z) y apoyados en y = 0. Lo opaco y lo translúcido (alas) van en mallas separadas. Los esqueletos se
//! ignoran: los personajes se dibujan en su pose de reposo y se animan moviendo el modelo entero.

use super::camera::Mat4;
use super::mesh::{Mesh, Vertex};
use super::scene::Shape;
use super::xform::IDENTITY;

macro_rules! models {
    ($($name:ident => $file:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum ModelId { $($name),+ }
        pub const ALL: &[ModelId] = &[$(ModelId::$name),+];
        impl ModelId {
            pub fn file(self) -> &'static str { match self { $(ModelId::$name => $file),+ } }
            pub fn bytes(self) -> &'static [u8] {
                match self { $(ModelId::$name => include_bytes!(concat!("../../../../assets/models/", $file, ".glb"))),+ }
            }
        }
    };
}

models! {
    Honeybee => "honeybee",
    Queen => "bumblebee-queen",
    WarpGate => "warp-gate",
    StationHub => "station-hub",
    HabitatDome => "habitat-dome",
    CommandCenter => "command-center",
    SolarArray => "solar-array-rack",
    CommsDish => "comms-dish",
    AntennaMast => "antenna-mast",
    Workbench => "field-workbench",
    BatteryBank => "battery-bank",
    Floodlight => "floodlight-mast",
    CargoCrate => "cargo-crate",
    Canister => "supply-canister",
    Beacon => "landing-beacon",
    Crystal => "crystal-cluster",
    Honeycomb => "wild-honeycomb-panel",
    AsteroidLarge => "large-asteroid",
    AsteroidMedium => "medium-asteroid",
    AsteroidSmall => "small-asteroid",
    Satellite => "comm-satellite",
    Shuttle => "cargo-shuttle",
    ScoutShip => "scout-ship",
}

/// Un modelo listo para dibujar: sus mallas y sus medidas (en las unidades del archivo).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
    pub opaque: Option<Shape>,
    /// Parte translúcida y su opacidad.
    pub alpha: Option<(Shape, f32)>,
    /// Ancho (x), alto (y) y fondo (z).
    pub size: [f32; 3],
    /// Desplazamiento que centra el modelo del archivo en su huella y lo apoya en el suelo.
    pub shift: [f32; 3],
}

impl Model {
    /// Escala que deja el modelo con esta altura.
    pub fn scale_for_height(&self, h: f32) -> f32 {
        h / self.size[1].max(1e-4)
    }
    /// Escala que deja la mayor medida horizontal en `w`.
    pub fn scale_for_width(&self, w: f32) -> f32 {
        w / self.size[0].max(self.size[2]).max(1e-4)
    }
}

/// Todos los modelos cargados. `meshes` es la lista que indexa `Shape::Model`.
pub struct Models {
    pub meshes: std::sync::Arc<Vec<Mesh>>,
    list: Vec<Option<Model>>,
}

impl Models {
    /// Carga los modelos incrustados. Uno que no se pueda leer queda ausente y el juego usa su pieza procedural.
    pub fn load() -> Models {
        let mut meshes = Vec::new();
        let mut list = Vec::new();
        for id in ALL {
            let model = parse(id.bytes()).map(|(opaque, alpha, size, shift)| {
                let mut put = |m: Mesh| {
                    meshes.push(m);
                    Shape::Model((meshes.len() - 1) as u16)
                };
                Model {
                    opaque: opaque.map(&mut put),
                    alpha: alpha.map(|(m, a)| (put(m), a)),
                    size,
                    shift,
                }
            });
            if model.is_none() {
                eprintln!(
                    "modelo {}: no se pudo leer; se usa la pieza procedural",
                    id.file()
                );
            }
            list.push(model);
        }
        Models {
            meshes: std::sync::Arc::new(meshes),
            list,
        }
    }

    /// Sin modelos (pruebas de lógica).
    pub fn none() -> Models {
        Models {
            meshes: Default::default(),
            list: Vec::new(),
        }
    }

    pub fn get(&self, id: ModelId) -> Option<&Model> {
        self.list.get(ALL.iter().position(|m| *m == id)?)?.as_ref()
    }
}

fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    super::camera::mul(a, b)
}

fn xf_point(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    super::xform::apply(m, p)
}

fn xf_dir(m: &Mat4, d: [f32; 3]) -> [f32; 3] {
    let v = [
        m[0] * d[0] + m[4] * d[1] + m[8] * d[2],
        m[1] * d[0] + m[5] * d[1] + m[9] * d[2],
        m[2] * d[0] + m[6] * d[1] + m[10] * d[2],
    ];
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-9 {
        [0.0, 1.0, 0.0]
    } else {
        [v[0] / l, v[1] / l, v[2] / l]
    }
}

type Parsed = (Option<Mesh>, Option<(Mesh, f32)>, [f32; 3], [f32; 3]);

/// Lee un GLB y devuelve la malla opaca, la translúcida (con su opacidad), el tamaño y el desplazamiento aplicado.
pub fn parse(bytes: &[u8]) -> Option<Parsed> {
    let gltf = gltf::Gltf::from_slice(bytes).ok()?;
    let blob = gltf.blob.as_deref()?;
    let mut opaque = Mesh::default();
    let mut alpha = Mesh::default();
    let mut alpha_value = 1.0f32;

    let scene = gltf.default_scene().or_else(|| gltf.scenes().next())?;
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, IDENTITY)).collect();
    while let Some((node, parent)) = stack.pop() {
        let local: Mat4 = {
            let m = node.transform().matrix();
            let mut out = [0.0; 16];
            for c in 0..4 {
                for r in 0..4 {
                    out[c * 4 + r] = m[c][r];
                }
            }
            out
        };
        let world = mat_mul(&parent, &local);
        // Una malla con esqueleto ya está en el espacio del modelo: su nodo no la mueve.
        let placed = if node.skin().is_some() {
            IDENTITY
        } else {
            world
        };
        if let Some(mesh) = node.mesh() {
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let reader = prim.reader(|b| (b.index() == 0).then_some(blob));
                let Some(positions) = reader.read_positions() else {
                    continue;
                };
                let positions: Vec<[f32; 3]> = positions.collect();
                let normals: Vec<[f32; 3]> = reader
                    .read_normals()
                    .map(|n| n.collect())
                    .unwrap_or_default();
                let colors: Vec<[f32; 4]> = reader
                    .read_colors(0)
                    .map(|c| c.into_rgba_f32().collect())
                    .unwrap_or_default();
                let indices: Vec<u32> = reader
                    .read_indices()
                    .map(|i| i.into_u32().collect())
                    .unwrap_or_else(|| (0..positions.len() as u32).collect());

                let material = prim.material();
                let base = material.pbr_metallic_roughness().base_color_factor();
                let e = material.emissive_factor();
                let glow = e[0].max(e[1]).max(e[2]) * 3.0;
                let translucent = material.alpha_mode() == gltf::material::AlphaMode::Blend;
                let target = if translucent {
                    alpha_value = base[3];
                    &mut alpha
                } else {
                    &mut opaque
                };
                let first = target.verts.len() as u32;
                for (i, p) in positions.iter().enumerate() {
                    let n = normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
                    let c = colors.get(i).copied().unwrap_or([1.0; 4]);
                    target.verts.push(Vertex {
                        pos: xf_point(&placed, *p),
                        nrm: xf_dir(&placed, n),
                    });
                    target
                        .cols
                        .push([c[0] * base[0], c[1] * base[1], c[2] * base[2], glow]);
                }
                target.idx.extend(indices.iter().map(|i| first + i));
            }
        }
        stack.extend(node.children().map(|c| (c, world)));
    }

    // Medidas del conjunto, y recolocación: centrado en su huella y apoyado en el suelo.
    let all = || opaque.verts.iter().chain(alpha.verts.iter());
    if all().next().is_none() {
        return None;
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in all() {
        for k in 0..3 {
            min[k] = min[k].min(v.pos[k]);
            max[k] = max[k].max(v.pos[k]);
        }
    }
    let shift = [-(min[0] + max[0]) / 2.0, -min[1], -(min[2] + max[2]) / 2.0];
    for v in opaque.verts.iter_mut().chain(alpha.verts.iter_mut()) {
        for k in 0..3 {
            v.pos[k] += shift[k];
        }
    }
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    Some((
        (!opaque.verts.is_empty()).then_some(opaque),
        (!alpha.verts.is_empty()).then_some((alpha, alpha_value)),
        size,
        shift,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_model_loads_grounded_and_centred() {
        let models = Models::load();
        for id in ALL {
            let m = models
                .get(*id)
                .unwrap_or_else(|| panic!("{} no cargó", id.file()));
            assert!(m.opaque.is_some(), "{} tiene parte opaca", id.file());
            assert!(
                m.size.iter().all(|s| *s > 0.05 && *s < 40.0),
                "{}: tamaño razonable {:?}",
                id.file(),
                m.size
            );
            let Some(Shape::Model(i)) = m.opaque else {
                unreachable!()
            };
            let mesh = &models.meshes[i as usize];
            assert_eq!(
                mesh.verts.len(),
                mesh.cols.len(),
                "{}: un color por vértice",
                id.file()
            );
            assert_eq!(mesh.idx.len() % 3, 0);
            assert!(
                mesh.idx.iter().all(|i| (*i as usize) < mesh.verts.len()),
                "{}: índices válidos",
                id.file()
            );
            let min_y = mesh.verts.iter().map(|v| v.pos[1]).fold(f32::MAX, f32::min);
            assert!(
                min_y > -0.001,
                "{}: nada bajo el suelo ({min_y})",
                id.file()
            );
        }
    }

    #[test]
    fn the_bee_keeps_its_wings_as_a_translucent_part() {
        let models = Models::load();
        let bee = models.get(ModelId::Honeybee).unwrap();
        let (_, opacity) = bee.alpha.expect("alas translúcidas");
        assert!(
            opacity > 0.2 && opacity < 0.9,
            "opacidad de las alas: {opacity}"
        );
    }

    #[test]
    fn scaling_helpers_hit_the_requested_measure() {
        let m = Model {
            opaque: None,
            alpha: None,
            size: [2.0, 4.0, 1.0],
            shift: [0.0; 3],
        };
        assert_eq!(m.scale_for_height(1.0), 0.25);
        assert_eq!(m.scale_for_width(1.0), 0.5);
    }

    #[test]
    fn garbage_is_rejected_without_panicking() {
        assert!(parse(b"no es un glb").is_none());
    }

    /// La escena animada pide los clips por posición: si alguien vuelve a exportar las abejas, el orden importa.
    #[test]
    fn the_bees_bring_their_clips_in_the_expected_order() {
        use crate::render::scene::Clip;
        for id in [ModelId::Honeybee, ModelId::Queen] {
            let gltf = gltf::Gltf::from_slice(id.bytes()).unwrap();
            let names: Vec<_> = gltf.animations().filter_map(|a| a.name()).collect();
            for (clip, name) in [
                (Clip::Idle, "Idle"),
                (Clip::Fly, "Fly"),
                (Clip::FlyFast, "Fly fast"),
            ] {
                assert_eq!(names.get(clip.index()), Some(&name), "{}", id.file());
            }
        }
    }
}
