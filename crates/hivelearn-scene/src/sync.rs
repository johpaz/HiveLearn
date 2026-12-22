//! Refleja la lista de dibujos en entidades de Bevy. Cada forma con cada material tiene su grupo de entidades, que
//! se reutilizan de un fotograma a otro; las que sobran se retiran.

use std::collections::HashMap;

use crate::piece::{opaque, Item, Piece, KINDS};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use hivelearn_render::render::mesh::Mesh as Geometry;
use hivelearn_render::render::scene::{Draw, Material as Kind, Shape};

/// Piezas que caben al empezar; el juego ronda las 900 y el búfer crece si hace falta.
const START: usize = 2048;

struct Slot {
    entity: Entity,
    tag: u32,
}

pub struct Pieces {
    models: std::sync::Arc<Vec<Geometry>>,
    meshes: HashMap<(Shape, bool), Option<Handle<Mesh>>>,
    materials: HashMap<Kind, Handle<Piece>>,
    buffer: Handle<ShaderBuffer>,
    items: Vec<Item>,
    free: Vec<u32>,
    pools: HashMap<(Shape, Kind), Vec<Slot>>,
    used: HashMap<(Shape, Kind), usize>,
}

/// Transformación de Bevy equivalente a una matriz por columnas.
pub fn place(m: &[f32; 16]) -> Transform {
    Transform::from_matrix(Mat4::from_cols_array(m))
}

fn convert(g: &Geometry, wire: bool) -> Mesh {
    let (topology, indices) = if wire {
        (PrimitiveTopology::LineList, g.wire_indices())
    } else {
        (PrimitiveTopology::TriangleList, g.idx.clone())
    };
    let pos: Vec<[f32; 3]> = g.verts.iter().map(|v| v.pos).collect();
    let nrm: Vec<[f32; 3]> = g.verts.iter().map(|v| v.nrm).collect();
    // Color del vértice; en alfa, cuánto brilla por sí mismo.
    let col: Vec<[f32; 4]> = (0..pos.len())
        .map(|i| g.cols.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 0.0]))
        .collect();
    Mesh::new(topology, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(indices))
}

impl Pieces {
    pub fn new(world: &mut World, models: std::sync::Arc<Vec<Geometry>>) -> Pieces {
        let items = vec![Item::default(); START];
        let buffer = world
            .resource_mut::<Assets<ShaderBuffer>>()
            .add(ShaderBuffer::new(
                bytemuck::cast_slice(&items),
                RenderAssetUsages::default(),
            ));
        let mut assets = world.resource_mut::<Assets<Piece>>();
        let materials = KINDS
            .into_iter()
            .map(|kind| {
                let items = buffer.clone();
                (kind, assets.add(Piece { kind, items }))
            })
            .collect();
        Pieces {
            models,
            meshes: HashMap::new(),
            materials,
            buffer,
            free: (1..START as u32).rev().collect(),
            items,
            pools: HashMap::new(),
            used: HashMap::new(),
        }
    }

    fn mesh(&mut self, world: &mut World, shape: Shape, wire: bool) -> Option<Handle<Mesh>> {
        if let Some(m) = self.meshes.get(&(shape, wire)) {
            return m.clone();
        }
        let mesh = match shape {
            Shape::Model(i) => self.models.get(i as usize).map(|g| convert(g, wire)),
            _ => Some(convert(&shape.build(), wire)),
        };
        let handle = mesh.map(|m| world.resource_mut::<Assets<Mesh>>().add(m));
        self.meshes.insert((shape, wire), handle.clone());
        handle
    }

    fn tag(&mut self, world: &mut World) -> u32 {
        if self.free.is_empty() {
            let old = self.items.len();
            self.items.resize(old * 2, Item::default());
            self.free.extend((old as u32..old as u32 * 2).rev());
            // El búfer de la GPU cambia de tamaño y hay que volver a enlazarlo en los materiales.
            let mut assets = world.resource_mut::<Assets<Piece>>();
            for handle in self.materials.values() {
                if let Some(mut m) = assets.get_mut(handle) {
                    m.items = self.buffer.clone();
                }
            }
        }
        self.free.pop().expect("hay posiciones libres")
    }

    /// Deja la escena igual que `draws`. `now` son los datos del fotograma (posición 0 del búfer).
    pub fn sync(&mut self, world: &mut World, draws: &[Draw], now: Item) {
        self.used.values_mut().for_each(|n| *n = 0);
        self.items[0] = now;
        for d in draws {
            let key = (d.shape, d.material);
            let n = self.used.entry(key).or_insert(0);
            let i = *n;
            *n += 1;
            let xf = place(&d.model);
            let tag = match self.pools.get(&key).and_then(|p| p.get(i)) {
                Some(slot) => {
                    if let Some(mut t) = world.get_mut::<Transform>(slot.entity) {
                        t.set_if_neq(xf);
                    }
                    slot.tag
                }
                None => {
                    let Some(mesh) = self.mesh(world, d.shape, d.material == Kind::WireAdd) else {
                        *self.used.get_mut(&key).expect("recién contado") -= 1;
                        continue;
                    };
                    let tag = self.tag(world);
                    let material = self.materials[&d.material].clone();
                    let mut e =
                        world.spawn((Mesh3d(mesh), MeshMaterial3d(material), MeshTag(tag), xf));
                    if !opaque(d.material) {
                        e.insert(NotShadowCaster);
                    }
                    if matches!(d.material, Kind::Sprite | Kind::Sky) {
                        // Su tamaño en pantalla no es el de la malla.
                        e.insert(NoFrustumCulling);
                    }
                    let entity = e.id();
                    self.pools
                        .entry(key)
                        .or_default()
                        .push(Slot { entity, tag });
                    tag
                }
            };
            self.items[tag as usize] = Item {
                color: d.color,
                p0: d.p0,
                p1: d.p1,
            };
        }
        for (key, pool) in &mut self.pools {
            for slot in pool.drain(self.used.get(key).copied().unwrap_or(0)..) {
                world.despawn(slot.entity);
                self.free.push(slot.tag);
            }
        }
        if let Some(mut b) = world
            .resource_mut::<Assets<ShaderBuffer>>()
            .get_mut(&self.buffer)
        {
            b.data = Some(bytemuck::cast_slice(&self.items).to_vec());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hivelearn_game::game::{layout::build_world, world::GameWorld};
    use hivelearn_render::render::models::Models;
    use hivelearn_render::render::xform::translate;

    use crate::demo;

    fn world() -> World {
        let mut w = World::new();
        w.init_resource::<Assets<Mesh>>();
        w.init_resource::<Assets<Piece>>();
        w.init_resource::<Assets<ShaderBuffer>>();
        w
    }

    fn draw(shape: Shape, kind: Kind, x: f32) -> Draw {
        Draw::new(shape, kind, translate([x, 0.0, 0.0]), [x, 0.0, 0.0, 1.0])
    }

    fn entities(w: &mut World) -> Vec<(Entity, u32, f32)> {
        let mut q = w.query::<(Entity, &MeshTag, &Transform)>();
        let mut v: Vec<_> = q
            .iter(w)
            .map(|(e, t, x)| (e, t.0, x.translation.x))
            .collect();
        v.sort_by(|a, b| a.2.total_cmp(&b.2));
        v
    }

    #[test]
    fn entities_are_reused_and_the_surplus_is_retired() {
        let mut w = world();
        let mut p = Pieces::new(&mut w, Default::default());
        let octa = Shape::Octa { r: 100 };
        let three: Vec<_> = (1..4).map(|i| draw(octa, Kind::Solid, i as f32)).collect();
        p.sync(&mut w, &three, Item::default());
        let first = entities(&mut w);
        assert_eq!(first.len(), 3);

        let moved: Vec<_> = (1..4)
            .map(|i| draw(octa, Kind::Solid, i as f32 + 10.0))
            .collect();
        p.sync(&mut w, &moved, Item::default());
        let second = entities(&mut w);
        assert_eq!(
            first.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>(),
            second.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>()
        );
        for (_, tag, x) in &second {
            assert_eq!(p.items[*tag as usize].color[0], *x);
        }

        p.sync(&mut w, &moved[..1], Item::default());
        assert_eq!(entities(&mut w).len(), 1);
        assert_eq!(
            p.free.len(),
            START - 2,
            "las posiciones vuelven a quedar libres"
        );
        p.sync(&mut w, &[], Item::default());
        assert!(entities(&mut w).is_empty());
    }

    #[test]
    fn the_buffer_grows_when_there_are_more_pieces_than_room() {
        let mut w = world();
        let mut p = Pieces::new(&mut w, Default::default());
        let many: Vec<_> = (0..START + 5)
            .map(|i| draw(Shape::Quad, Kind::Sprite, i as f32))
            .collect();
        p.sync(&mut w, &many, Item::default());
        let all = entities(&mut w);
        assert_eq!(all.len(), START + 5);
        for (_, tag, x) in all {
            assert!(tag != 0, "la posición 0 es del fotograma");
            assert_eq!(p.items[tag as usize].color[0], x);
        }
    }

    #[test]
    fn unknown_models_are_skipped() {
        let mut w = world();
        let mut p = Pieces::new(&mut w, Default::default());
        let draws = [
            draw(Shape::Model(9), Kind::Solid, 1.0),
            draw(Shape::Quad, Kind::Sprite, 2.0),
        ];
        p.sync(&mut w, &draws, Item::default());
        assert_eq!(entities(&mut w).len(), 1);
    }

    /// Bevy guarda posición, giro y escala: una matriz con cizalla se deformaría al convertirla.
    #[test]
    fn every_transform_of_the_game_survives_the_conversion() {
        let models = Models::load();
        let mut game = GameWorld::default();
        let check = |game: &GameWorld| {
            let frame = game.frame(&models);
            let all = frame
                .draws
                .iter()
                .map(|d| d.model)
                .chain(frame.actors.iter().map(|a| a.xf));
            for m in all {
                let back = place(&m).to_matrix().to_cols_array();
                for (a, b) in m.iter().zip(back) {
                    assert!((a - b).abs() < 1e-3, "{m:?} → {back:?}");
                }
            }
        };
        check(&game);
        game.high_quality = true;
        game.set_world(build_world(&demo::program()));
        for _ in 0..60 {
            game.step(1.0 / 60.0);
        }
        check(&game);
    }
}
