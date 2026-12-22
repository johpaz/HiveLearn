//! Personajes con esqueleto: el GLB completo, con sus animaciones y su propia copia de los materiales para teñirla.

use std::collections::HashMap;
use std::time::Duration;

use crate::sync::place;
use bevy::gltf::GltfAssetLabel;
use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;
use hivelearn_render::render::models::{ModelId, Models};
use hivelearn_render::render::scene::{Actor, Clip};
use hivelearn_render::render::xform::{chain, translate};

/// Personajes que pueden aparecer; sus archivos se cargan al crear la escena.
pub const CAST: [ModelId; 2] = [ModelId::Honeybee, ModelId::Queen];
const CLIPS: [Clip; 3] = [Clip::Idle, Clip::Fly, Clip::FlyFast];
/// Mezcla entre animaciones al cambiar de estado.
const BLEND: Duration = Duration::from_millis(220);

/// Cuánto sube el cuerpo dentro del propio clip, en unidades del archivo. La altura la decide el juego, así que
/// se descuenta: si no, la abeja saltaría al echar a volar y quedaría pegada a la luz que la acompaña.
fn rise(id: ModelId, clip: Clip) -> f32 {
    match (id, clip) {
        (_, Clip::Idle) => 0.0,
        (ModelId::Queen, Clip::Fly) => 0.466,
        (ModelId::Queen, Clip::FlyFast) => 0.498,
        (_, Clip::Fly) => 0.359,
        (_, Clip::FlyFast) => 0.395,
    }
}

/// Acerca `from` a `to` al ritmo de la mezcla entre animaciones.
fn ease(from: f32, to: f32, dt: f32) -> f32 {
    from + (to - from) * (dt / BLEND.as_secs_f32()).min(1.0)
}

pub fn path(id: ModelId) -> String {
    format!("embedded://hivelearn/{}.glb", id.file())
}

struct Source {
    scene: Handle<WorldAsset>,
    graph: Handle<AnimationGraph>,
    nodes: Vec<AnimationNodeIndex>,
}

/// Lo que se ajusta cuando el esqueleto ya está en la escena.
struct Rig {
    player: Entity,
    materials: Vec<(Handle<StandardMaterial>, LinearRgba, LinearRgba)>,
}

struct Slot {
    root: Entity,
    rig: Option<Rig>,
    clip: Option<Clip>,
    rise: f32,
    look: Option<([f32; 3], ([f32; 3], f32))>,
}

pub struct Actors {
    sources: HashMap<ModelId, Source>,
    pools: HashMap<ModelId, Vec<Slot>>,
}

impl Actors {
    pub fn new(world: &mut World) -> Actors {
        let server = world.resource::<AssetServer>().clone();
        let sources = CAST
            .into_iter()
            .map(|id| {
                let file = path(id);
                let clips = CLIPS.map(|c| {
                    server.load(GltfAssetLabel::Animation(c.index()).from_asset(file.clone()))
                });
                let (graph, nodes) = AnimationGraph::from_clips(clips);
                let source = Source {
                    scene: server.load(GltfAssetLabel::Scene(0).from_asset(file)),
                    graph: world.resource_mut::<Assets<AnimationGraph>>().add(graph),
                    nodes,
                };
                (id, source)
            })
            .collect();
        Actors {
            sources,
            pools: HashMap::new(),
        }
    }

    /// ¿Están cargados todos los archivos? Error si alguno no se pudo leer.
    pub fn loaded(&self, server: &AssetServer) -> Result<bool, String> {
        let mut all = true;
        for (id, s) in &self.sources {
            if let Some(bevy::asset::LoadState::Failed(e)) = server.get_load_state(&s.scene) {
                return Err(format!("{}: {e}", id.file()));
            }
            all &= server.is_loaded_with_dependencies(&s.scene);
        }
        Ok(all)
    }

    /// Deja en escena justo estos personajes. `dt` es el tiempo desde el fotograma anterior; sin él, quedan quietos.
    pub fn sync(&mut self, world: &mut World, models: &Models, actors: &[Actor], dt: Option<f32>) {
        let mut used: HashMap<ModelId, usize> = HashMap::new();
        for a in actors {
            let (Some(source), Some(model)) = (self.sources.get(&a.model), models.get(a.model))
            else {
                continue;
            };
            let n = used.entry(a.model).or_insert(0);
            let i = *n;
            *n += 1;
            let pool = self.pools.entry(a.model).or_default();
            if pool.len() <= i {
                // Oculto hasta que su esqueleto esté listo y teñido.
                let root = world
                    .spawn((WorldAssetRoot(source.scene.clone()), Visibility::Hidden))
                    .id();
                pool.push(Slot {
                    root,
                    rig: None,
                    clip: None,
                    rise: rise(a.model, a.clip),
                    look: None,
                });
            }
            let slot = &mut pool[i];
            let still = dt.is_none();
            let target = rise(a.model, a.clip);
            slot.rise = dt.map_or(target, |dt| ease(slot.rise, target, dt));
            let down = translate([0.0, -slot.rise, 0.0]);
            let xf = place(&chain(&[model.place(a.xf), down]));
            if let Some(mut t) = world.get_mut::<Transform>(slot.root) {
                t.set_if_neq(xf);
            }
            if slot.rig.is_none() {
                slot.rig = rig(world, slot.root, &source.graph);
                if slot.rig.is_some() {
                    world.entity_mut(slot.root).insert(Visibility::Inherited);
                }
            }
            let Some(rig) = &slot.rig else { continue };
            if slot.look != Some((a.tint, a.emissive)) {
                slot.look = Some((a.tint, a.emissive));
                tint(world, rig, a);
            }
            if slot.clip != Some(a.clip) {
                let blend = if slot.clip.is_some() && !still {
                    BLEND
                } else {
                    Duration::ZERO
                };
                slot.clip = Some(a.clip);
                let mut e = world.entity_mut(rig.player);
                if let Ok((mut player, mut change)) =
                    e.get_components_mut::<(&mut AnimationPlayer, &mut AnimationTransitions)>()
                {
                    change
                        .play(&mut player, source.nodes[a.clip.index()], blend)
                        .repeat();
                }
            }
            if let Some(mut player) = world.get_mut::<AnimationPlayer>(rig.player) {
                if player.all_paused() != still {
                    if still {
                        player.pause_all();
                    } else {
                        player.resume_all();
                    }
                }
            }
        }
        for (id, pool) in &mut self.pools {
            for slot in pool.drain(used.get(id).copied().unwrap_or(0)..) {
                if let Some(rig) = &slot.rig {
                    let mut assets = world.resource_mut::<Assets<StandardMaterial>>();
                    for (m, ..) in &rig.materials {
                        assets.remove(m);
                    }
                }
                world.despawn(slot.root);
            }
        }
    }
}

/// Prepara la animación y copia los materiales, si Bevy ya ha creado las piezas del personaje.
fn rig(world: &mut World, root: Entity, graph: &Handle<AnimationGraph>) -> Option<Rig> {
    let mut stack = vec![root];
    let (mut player, mut painted) = (None, Vec::new());
    while let Some(e) = stack.pop() {
        if world.get::<AnimationPlayer>(e).is_some() {
            player = Some(e);
        }
        if let Some(m) = world.get::<MeshMaterial3d<StandardMaterial>>(e) {
            painted.push((e, m.0.clone()));
        }
        if let Some(c) = world.get::<Children>(e) {
            stack.extend(c.iter());
        }
    }
    let player = player?;
    world.entity_mut(player).insert((
        AnimationGraphHandle(graph.clone()),
        AnimationTransitions::new(),
    ));
    let mut materials = Vec::new();
    for (entity, handle) in painted {
        let mut assets = world.resource_mut::<Assets<StandardMaterial>>();
        let Some(mut m) = assets.get(&handle).cloned() else {
            continue;
        };
        m.metallic = 0.1;
        m.perceptual_roughness = 0.87;
        // Vuelan a menos de un metro de su luz: con el brillo normal se queman.
        m.reflectance = 0.2;
        m.base_color = {
            let c = m.base_color.to_linear();
            LinearRgba::new(c.red * 0.7, c.green * 0.7, c.blue * 0.7, c.alpha).into()
        };
        let (base, glow) = (m.base_color.to_linear(), m.emissive);
        let own = assets.add(m);
        world.entity_mut(entity).insert(MeshMaterial3d(own.clone()));
        materials.push((own, base, glow));
    }
    Some(Rig { player, materials })
}

fn tint(world: &mut World, rig: &Rig, a: &Actor) {
    let ([r, g, b], (e, k)) = (a.tint, a.emissive);
    let mut assets = world.resource_mut::<Assets<StandardMaterial>>();
    for (handle, base, glow) in &rig.materials {
        if let Some(mut m) = assets.get_mut(handle) {
            m.base_color =
                LinearRgba::new(base.red * r, base.green * g, base.blue * b, base.alpha).into();
            m.emissive = LinearRgba::rgb(
                glow.red + e[0] * k,
                glow.green + e[1] * k,
                glow.blue + e[2] * k,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_clip_moves_the_body_gradually() {
        let up = rise(ModelId::Honeybee, Clip::Fly);
        let step = ease(0.0, up, 1.0 / 60.0);
        assert!(step > 0.0 && step < up * 0.2, "{step}");
        let end = (0..60).fold(0.0, |r, _| ease(r, up, 1.0 / 60.0));
        assert!((end - up).abs() < 0.01);
        assert_eq!(ease(0.0, up, 5.0), up, "un parón largo no se pasa de largo");
    }
}
