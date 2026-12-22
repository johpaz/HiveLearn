//! Bevy sin ventana ni bucle propio: quien la usa pide cada fotograma.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::actors::{Actors, CAST};
use crate::gpu::{target, Gpu, Image, Readback, VIEW};
use crate::piece::{Item, Piece, SHADER};
use crate::sync::Pieces;
use bevy::app::{SubApps, TerminalCtrlCHandlerPlugin};
use bevy::asset::io::embedded::EmbeddedAssetRegistry;
use bevy::camera::{Exposure, Hdr, ManualTextureViewHandle, RenderTarget, ShadowLodOrigin};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, GlobalAmbientLight};
use bevy::log::LogPlugin;
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::post_process::effect_stack::Vignette;
use bevy::prelude::*;
use bevy::render::renderer::{
    RenderAdapter, RenderAdapterInfo, RenderDevice, RenderInstance, RenderQueue, WgpuWrapper,
};
use bevy::render::settings::RenderCreation;
use bevy::render::texture::{ManualTextureView, ManualTextureViews};
use bevy::render::view::ColorGrading;
use bevy::render::RenderPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::ExitCondition;
use hivelearn_render::render::camera::Camera as Orbit;
use hivelearn_render::render::models::Models;
use hivelearn_render::render::scene::{lin, SceneFrame};

const OUTPUT: ManualTextureViewHandle = ManualTextureViewHandle(1);
/// El negro azulado del espacio.
const BACKDROP: u32 = 0x070a18;
const LOAD_LIMIT: Duration = Duration::from_secs(20);

struct Lights {
    sun: Entity,
    key: Entity,
    fill: Entity,
}

pub struct Scene {
    subs: SubApps,
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: Arc<wgpu::Texture>,
    readback: Readback,
    models: Arc<Models>,
    pieces: Pieces,
    actors: Actors,
    camera: Entity,
    lights: Lights,
    high: Option<bool>,
    /// Alcance de las sombras con el que se calculó la cascada.
    reach: f32,
    t: f32,
}

fn clamp(size: (u32, u32)) -> (u32, u32) {
    (size.0.clamp(32, 3840), size.1.clamp(32, 2160))
}

fn view(texture: &wgpu::Texture) -> ManualTextureView {
    let v = texture.create_view(&wgpu::TextureViewDescriptor {
        format: Some(VIEW),
        ..Default::default()
    });
    ManualTextureView {
        texture_view: v.into(),
        size: UVec2::new(texture.width(), texture.height()),
        view_format: VIEW,
    }
}

fn color(c: [f32; 3]) -> Color {
    LinearRgba::rgb(c[0], c[1], c[2]).into()
}

fn vec(v: [f32; 3]) -> Vec3 {
    Vec3::from_array(v)
}

impl Scene {
    pub fn new(gpu: Gpu, models: Arc<Models>, size: (u32, u32)) -> Result<Scene, String> {
        let texture = target(&gpu.device, clamp(size));
        let info = gpu.adapter.get_info();
        let creation = RenderCreation::manual(
            RenderDevice::from(gpu.device.clone()),
            RenderQueue(Arc::new(WgpuWrapper::new(gpu.queue.clone()))),
            RenderAdapterInfo(WgpuWrapper::new(info)),
            RenderAdapter(Arc::new(WgpuWrapper::new(gpu.adapter))),
            RenderInstance(Arc::new(WgpuWrapper::new(gpu.instance))),
        );
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: creation,
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(LogPlugin {
                    level: bevy::log::Level::WARN,
                    // Avisa en cada arranque de que falta SSAO, que no se usa.
                    filter: "bevy_pbr::ssao=error".into(),
                    ..default()
                })
                // Ctrl+C es de la app, no de la escena.
                .disable::<TerminalCtrlCHandlerPlugin>(),
        )
        .add_plugins(MaterialPlugin::<Piece>::default())
        .insert_resource(ClearColor(color(lin(BACKDROP))));

        let files = app.world_mut().resource_mut::<EmbeddedAssetRegistry>();
        let put = |name: String, bytes: &'static [u8]| {
            let path = std::path::PathBuf::from(format!("hivelearn/{name}"));
            files.insert_asset(path.clone(), &path, bytes);
        };
        put("piece.wgsl".into(), include_bytes!("piece.wgsl"));
        for id in CAST {
            put(format!("{}.glb", id.file()), id.bytes());
        }

        let world = app.world_mut();
        world
            .resource_mut::<ManualTextureViews>()
            .insert(OUTPUT, view(&texture));
        let camera = world
            .spawn((
                Camera3d::default(),
                Hdr,
                RenderTarget::TextureView(OUTPUT),
                Tonemapping::AcesFitted,
                // Factor de exposición 1: las luces y los emisivos del juego ya están en la escala final.
                Exposure {
                    ev100: -(1.2f32.log2()),
                },
                grade(),
                ShadowLodOrigin,
                Vignette {
                    intensity: 0.35,
                    radius: 0.95,
                    smoothness: 1.2,
                    ..default()
                },
            ))
            .id();
        let sun = world
            .spawn((
                DirectionalLight {
                    color: color(lin(0xd6ecff)),
                    ..default()
                },
                Transform::from_xyz(8.0, 16.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
            ))
            .id();
        let mut point = |range| {
            world
                .spawn((
                    PointLight {
                        range,
                        intensity: 0.0,
                        ..default()
                    },
                    Transform::default(),
                ))
                .id()
        };
        let lights = Lights {
            sun,
            key: point(18.0),
            fill: point(12.0),
        };
        let pieces = Pieces::new(world, models.meshes.clone());
        let actors = Actors::new(world);
        let shader: Handle<Shader> = world.resource::<AssetServer>().load(SHADER);

        app.finish();
        app.cleanup();
        let mut scene = Scene {
            subs: std::mem::take(app.sub_apps_mut()),
            device: gpu.device,
            queue: gpu.queue,
            texture,
            readback: Readback::default(),
            models,
            pieces,
            actors,
            camera,
            lights,
            high: None,
            reach: 0.0,
            t: 0.0,
        };
        // Los archivos van en el binario, pero Bevy los prepara en otros hilos.
        let start = Instant::now();
        loop {
            scene.subs.update();
            let server = scene.subs.main.world().resource::<AssetServer>();
            if scene.actors.loaded(server)? && server.is_loaded(&shader) {
                return Ok(scene);
            }
            if start.elapsed() > LOAD_LIMIT {
                return Err("los modelos de la escena no terminaron de cargar".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// La textura con el último fotograma (bytes sRGB). Cambia al cambiar de tamaño.
    pub fn texture(&self) -> &Arc<wgpu::Texture> {
        &self.texture
    }

    pub fn size(&self) -> (u32, u32) {
        (self.texture.width(), self.texture.height())
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        let size = clamp(size);
        if size == self.size() {
            return;
        }
        self.texture = target(&self.device, size);
        let v = view(&self.texture);
        self.subs
            .main
            .world_mut()
            .resource_mut::<ManualTextureViews>()
            .insert(OUTPUT, v);
    }

    /// Dibuja un fotograma. `t` es el tiempo del juego, `dpr` los píxeles por punto y `high` la calidad alta.
    pub fn render(&mut self, frame: &SceneFrame, camera: &Orbit, t: f32, dpr: f32, high: bool) {
        let dt = (t - self.t).clamp(0.0, 0.1);
        self.t = t;
        let world = self.subs.main.world_mut();
        world.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            dt,
        )));
        if self.high != Some(high) {
            self.high = Some(high);
            quality(world, self.camera, self.lights.sun, high);
        }
        let reach = (camera.distance + 22.0).round();
        if self.reach != reach {
            self.reach = reach;
            let cascade: CascadeShadowConfig = CascadeShadowConfigBuilder {
                num_cascades: 1,
                minimum_distance: 1.0,
                maximum_distance: reach,
                ..default()
            }
            .build();
            world.entity_mut(self.lights.sun).insert(cascade);
        }
        world.entity_mut(self.camera).insert((
            Transform::from_translation(vec(camera.eye())).looking_at(vec(camera.target), Vec3::Y),
            Projection::Perspective(PerspectiveProjection {
                fov: camera.fov,
                near: 0.1,
                far: 1000.0,
                ..default()
            }),
        ));
        light(world, &self.lights, frame);
        let [r, g, b] = lin(BACKDROP);
        let now = Item {
            color: [r, g, b, 1.0],
            p0: [t, dpr, frame.fog.0, frame.fog.1],
            p1: [0.0; 4],
        };
        self.pieces.sync(world, &frame.draws, now);
        self.actors.sync(
            world,
            &self.models,
            &frame.actors,
            (!frame.still).then_some(dt),
        );
        self.subs.update();
        let _ = self.device.poll(wgpu::PollType::Poll);
    }

    /// Pide copiar a memoria el fotograma recién dibujado; llega más tarde a `take_copy`.
    pub fn request_copy(&mut self) {
        self.readback
            .request(&self.device, &self.queue, &self.texture);
    }

    /// La copia más reciente que ya haya llegado, sin esperar.
    pub fn take_copy(&mut self) -> Option<Image> {
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.readback.take()
    }

    /// Espera a que la GPU termine lo pendiente (mediciones).
    pub fn wait(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// Lee el último fotograma esperando a la GPU (capturas y pruebas).
    pub fn read(&mut self) -> Result<Image, String> {
        let mut now = Readback::default();
        now.request(&self.device, &self.queue, &self.texture);
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        now.take().ok_or("no se pudo leer la imagen".into())
    }
}

/// La curva ACES de Bevy oscurece y apaga los colores respecto a la que usaba el juego: se compensa aquí.
fn grade() -> ColorGrading {
    let mut g = ColorGrading::default();
    g.global.exposure = 0.75;
    g.global.post_saturation = 1.18;
    g
}

fn quality(world: &mut World, camera: Entity, sun: Entity, high: bool) {
    world.entity_mut(camera).insert((
        if high { Msaa::Sample4 } else { Msaa::Off },
        Bloom {
            intensity: if high { 0.14 } else { 0.09 },
            prefilter: BloomPrefilter {
                threshold: 1.0,
                threshold_softness: 0.5,
            },
            composite_mode: BloomCompositeMode::Additive,
            ..Bloom::NATURAL
        },
    ));
    if let Some(mut l) = world.get_mut::<DirectionalLight>(sun) {
        l.shadow_maps_enabled = high;
    }
}

fn light(world: &mut World, lights: &Lights, frame: &SceneFrame) {
    use std::f32::consts::PI;
    // El juego da la irradiancia ambiente; Bevy espera la luz que devuelve una superficie blanca.
    world.insert_resource(GlobalAmbientLight {
        color: color(frame.ambient),
        brightness: 1.0 / PI,
        ..default()
    });
    if let Some(mut l) = world.get_mut::<DirectionalLight>(lights.sun) {
        l.illuminance = frame.sun;
    }
    let off = ([0.0; 3], [0.0; 3], 0.0);
    for (entity, (at, tint, power)) in [
        (lights.key, frame.key_light),
        (lights.fill, frame.fill_light.unwrap_or(off)),
    ] {
        if let Some(mut l) = world.get_mut::<PointLight>(entity) {
            l.color = color(tint);
            // De intensidad a flujo en todas direcciones.
            l.intensity = power * 4.0 * PI;
        }
        if let Some(mut x) = world.get_mut::<Transform>(entity) {
            x.translation = vec(at);
        }
    }
}
