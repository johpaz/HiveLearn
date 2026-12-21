//! Renderer del juego con wgpu (adaptado de la Oficina 3D de hive-desktop-rune): dibuja la escena en un objetivo HDR con profundidad, le aplica bloom
//! (cadena de mips) y viñeta, y deja el resultado en una textura sRGB que el hueco de Rune pinta como un quad.
//!
//! El pase de Rune no tiene profundidad, por eso la escena va a su propia textura y no directamente al hueco.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use rune::compose::DeviceKey;
use rune::render::EffectSite;
use wgpu::util::DeviceExt;

use super::camera::Camera;
use super::scene::{lin, Draw, Material, SceneFrame, Shape};
use super::shaders;

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Capacidad de la reserva de mallas (vértices e índices).
const MAX_VERTS: usize = 400_000;
const MAX_INDICES: usize = 1_600_000;

/// Parámetros del posproceso de la UI web.
pub const BLOOM_THRESHOLD: f32 = 1.0;
pub const BLOOM_SMOOTHING: f32 = 0.5;
pub const BLOOM_RADIUS: f32 = 0.85;
pub const VIGNETTE_OFFSET: f32 = 0.34;
pub const VIGNETTE_DARKNESS: f32 = 0.38;

/// El fondo de la escena: el negro azulado del espacio.
pub fn backdrop() -> u32 {
    0x070a18
}

pub fn bloom_intensity(high: bool) -> f32 {
    if high {
        0.52
    } else {
        0.32
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    vp: [f32; 16],
    eye: [f32; 4],
    fog: [f32; 4],
    fog_color: [f32; 4],
    ambient: [f32; 4],
    dir_to_light: [f32; 4],
    dir_color: [f32; 4],
    pl_pos: [f32; 4],
    pl_color: [f32; 4],
    ol_pos: [f32; 4],
    ol_color: [f32; 4],
    view: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Inst {
    model: [f32; 16],
    color: [f32; 4],
    p0: [f32; 4],
    p1: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GVert {
    pos: [f32; 3],
    nrm: [f32; 3],
    col: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostParams {
    texel: [f32; 2],
    threshold: f32,
    smoothing: f32,
    intensity: f32,
    vig_offset: f32,
    vig_dark: f32,
    radius: f32,
}

#[derive(Clone, Copy)]
struct MeshRef {
    id: u32,
    base_vertex: i32,
    first_index: u32,
    count: u32,
    /// Índices de aristas (para el alambre), a continuación de los triángulos.
    wire_first: u32,
    wire_count: u32,
}

/// Orden de dibujo: primero lo opaco (que escribe profundidad) y luego lo translúcido.
fn material_order(m: Material) -> Option<u32> {
    Some(match m {
        Material::Solid => 0,
        Material::Basic => 1,
        Material::Floor => 2,
        Material::SolidAlpha => 3,
        Material::Hologram => 4,
        Material::BasicAdd => 5,
        Material::Beam => 6,
        Material::Sprite => 7,
        Material::WireAdd => 8,
        Material::Sky => 9,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PassKind {
    Threshold,
    Down,
    Up,
    Composite,
}

struct Pass {
    kind: PassKind,
    target: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

struct Targets {
    size: (u32, u32),
    hdr: wgpu::TextureView,
    depth: wgpu::TextureView,
    _out: wgpu::TextureView,
    /// La textura de salida: la lee `read_pixels` (pruebas); en la app basta con mantenerla viva.
    out_tex: wgpu::Texture,
    passes: Vec<Pass>,
    comp_params: wgpu::Buffer,
    blit_bind: wgpu::BindGroup,
}

struct Post {
    bgl: wgpu::BindGroupLayout,
    thr: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    comp: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    dummy: wgpu::TextureView,
}

pub struct SceneGpu {
    /// Dispositivo para el que se creó (`None` fuera de Rune, en las pruebas).
    pub key: Option<DeviceKey>,
    globals: wgpu::Buffer,
    globals_bind: wgpu::BindGroup,
    pipes: HashMap<Material, wgpu::RenderPipeline>,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    vcount: usize,
    icount: usize,
    meshes: HashMap<Shape, MeshRef>,
    /// Mallas cargadas de GLB, por índice de `Shape::Model`.
    models: std::sync::Arc<Vec<super::mesh::Mesh>>,
    inst: wgpu::Buffer,
    inst_cap: usize,
    post: Post,
    targets: Option<Targets>,
    blit_module: wgpu::ShaderModule,
    blit_layout: wgpu::PipelineLayout,
    blit_bgl: wgpu::BindGroupLayout,
    blit_pipes: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

fn blend_add() -> wgpu::BlendState {
    let add = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState {
        color: add,
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn blend_alpha() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn texture_with(
    device: &wgpu::Device,
    label: &str,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    extra: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | extra,
        view_formats: &[],
    })
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    size: (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    texture_with(device, label, size, format, wgpu::TextureUsages::empty())
        .create_view(&Default::default())
}

impl SceneGpu {
    pub fn new(
        device: &wgpu::Device,
        key: Option<DeviceKey>,
        models: std::sync::Arc<Vec<super::mesh::Mesh>>,
    ) -> SceneGpu {
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene globals"),
            layout: &globals_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene scene"),
            bind_group_layouts: &[Some(&globals_bgl)],
            immediate_size: 0,
        });

        let attr = |loc, off, fmt| wgpu::VertexAttribute {
            shader_location: loc,
            offset: off,
            format: fmt,
        };
        let mesh_attrs = [
            attr(0, 0, wgpu::VertexFormat::Float32x3),
            attr(1, 12, wgpu::VertexFormat::Float32x3),
            attr(9, 24, wgpu::VertexFormat::Float32x4),
        ];
        let f4 = wgpu::VertexFormat::Float32x4;
        let inst_attrs = [
            attr(2, 0, f4),
            attr(3, 16, f4),
            attr(4, 32, f4),
            attr(5, 48, f4),
            attr(6, 64, f4),
            attr(7, 80, f4),
            attr(8, 96, f4),
        ];

        let mut pipes = HashMap::new();
        let mut make = |m: Material,
                        body: &str,
                        fs: &str,
                        blend: Option<wgpu::BlendState>,
                        depth_write: bool,
                        topology: wgpu::PrimitiveTopology| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("scene scene"),
                source: wgpu::ShaderSource::Wgsl(shaders::scene(body).into()),
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&format!("scene {m:?}")),
                layout: Some(&scene_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<GVert>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &mesh_attrs,
                        }),
                        Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<Inst>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &inst_attrs,
                        }),
                    ],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            pipes.insert(m, pipeline);
        };
        make(
            Material::Solid,
            shaders::SOLID,
            "fs_opaque",
            None,
            true,
            wgpu::PrimitiveTopology::TriangleList,
        );
        make(
            Material::SolidAlpha,
            shaders::SOLID,
            "fs_alpha",
            Some(blend_alpha()),
            false,
            wgpu::PrimitiveTopology::TriangleList,
        );
        make(
            Material::Basic,
            shaders::BASIC,
            "fs_opaque",
            None,
            true,
            wgpu::PrimitiveTopology::TriangleList,
        );
        make(
            Material::BasicAdd,
            shaders::BASIC,
            "fs_add",
            Some(blend_add()),
            false,
            wgpu::PrimitiveTopology::TriangleList,
        );
        make(
            Material::WireAdd,
            shaders::BASIC,
            "fs_add",
            Some(blend_add()),
            false,
            wgpu::PrimitiveTopology::LineList,
        );
        make(
            Material::Floor,
            shaders::FLOOR,
            "fs",
            Some(blend_add()),
            false,
            wgpu::PrimitiveTopology::TriangleList,
        );
        make(
            Material::Hologram,
            shaders::HOLOGRAM,
            "fs",
            Some(blend_add()),
            false,
            wgpu::PrimitiveTopology::TriangleList,
        );
        make(
            Material::Beam,
            shaders::BEAM,
            "fs",
            Some(blend_add()),
            false,
            wgpu::PrimitiveTopology::TriangleList,
        );
        make(
            Material::Sprite,
            shaders::SPRITE,
            "fs",
            Some(blend_add()),
            false,
            wgpu::PrimitiveTopology::TriangleList,
        );
        make(
            Material::Sky,
            shaders::SKY,
            "fs",
            Some(blend_add()),
            false,
            wgpu::PrimitiveTopology::TriangleList,
        );

        let vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene verts"),
            size: (MAX_VERTS * std::mem::size_of::<GVert>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ibuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene indices"),
            size: (MAX_INDICES * 4) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inst_cap = 1024;
        let inst = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene instances"),
            size: (inst_cap * std::mem::size_of::<Inst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Posproceso.
        let post_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene post"),
            source: wgpu::ShaderSource::Wgsl(shaders::post().into()),
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene post"),
            entries: &[
                tex_entry(0),
                tex_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene post"),
            bind_group_layouts: &[Some(&post_bgl)],
            immediate_size: 0,
        });
        let post_pipe = |fs: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&post_layout),
                vertex: wgpu::VertexState {
                    module: &post_module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &post_module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let post = Post {
            bgl: post_bgl,
            thr: post_pipe("fs_thr", HDR),
            down: post_pipe("fs_down", HDR),
            up: post_pipe("fs_up", HDR),
            comp: post_pipe("fs_comp", OUT),
            sampler,
            dummy: texture(device, "scene dummy", (1, 1), HDR),
        };

        // Volcado del resultado en el hueco de Rune.
        let blit_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene blit"),
            source: wgpu::ShaderSource::Wgsl(shaders::BLIT.into()),
        });
        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene blit"),
            entries: &[
                tex_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene blit"),
            bind_group_layouts: &[Some(&blit_bgl)],
            immediate_size: 0,
        });

        SceneGpu {
            key,
            globals,
            globals_bind,
            pipes,
            vbuf,
            ibuf,
            vcount: 0,
            icount: 0,
            meshes: HashMap::new(),
            models,
            inst,
            inst_cap,
            post,
            targets: None,
            blit_module,
            blit_layout,
            blit_bgl,
            blit_pipes: HashMap::new(),
        }
    }

    /// Crea la malla la primera vez que se pide y la añade a la reserva; `None` si ya no cabe.
    fn mesh(&mut self, queue: &wgpu::Queue, shape: Shape) -> Option<MeshRef> {
        if let Some(m) = self.meshes.get(&shape) {
            return Some(*m);
        }
        let mesh = match shape {
            Shape::Model(i) => self.models.get(i as usize)?.clone(),
            _ => shape.build(),
        };
        // Los modelos cargados nunca se dibujan en alambre: no se guardan sus aristas.
        let wire = if matches!(shape, Shape::Model(_)) {
            Vec::new()
        } else {
            mesh.wire_indices()
        };
        if self.vcount + mesh.verts.len() > MAX_VERTS
            || self.icount + mesh.idx.len() + wire.len() > MAX_INDICES
        {
            return None;
        }
        let verts: Vec<GVert> = mesh
            .verts
            .iter()
            .enumerate()
            .map(|(i, v)| GVert {
                pos: v.pos,
                nrm: v.nrm,
                col: mesh.cols.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 0.0]),
            })
            .collect();
        queue.write_buffer(
            &self.vbuf,
            (self.vcount * std::mem::size_of::<GVert>()) as u64,
            bytemuck::cast_slice(&verts),
        );
        queue.write_buffer(
            &self.ibuf,
            (self.icount * 4) as u64,
            bytemuck::cast_slice(&mesh.idx),
        );
        queue.write_buffer(
            &self.ibuf,
            ((self.icount + mesh.idx.len()) * 4) as u64,
            bytemuck::cast_slice(&wire),
        );
        let r = MeshRef {
            id: self.meshes.len() as u32,
            base_vertex: self.vcount as i32,
            first_index: self.icount as u32,
            count: mesh.idx.len() as u32,
            wire_first: (self.icount + mesh.idx.len()) as u32,
            wire_count: wire.len() as u32,
        };
        self.vcount += mesh.verts.len();
        self.icount += mesh.idx.len() + wire.len();
        self.meshes.insert(shape, r);
        Some(r)
    }

    /// Cuántos niveles tiene la cadena del bloom para este tamaño.
    pub fn bloom_levels(size: (u32, u32)) -> usize {
        ((size.0.min(size.1).max(1) as f32).log2().floor() as i32 - 3).clamp(1, 8) as usize
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let hdr = texture(device, "scene hdr", size, HDR);
        let depth = texture(device, "scene depth", size, DEPTH);
        let out_tex = texture_with(
            device,
            "scene out",
            size,
            OUT,
            wgpu::TextureUsages::COPY_SRC,
        );
        let out = out_tex.create_view(&Default::default());

        let levels = Self::bloom_levels(size);
        let mip_size = |i: usize| ((size.0 >> (i + 1)).max(1), (size.1 >> (i + 1)).max(1));
        let downs: Vec<wgpu::TextureView> = (0..levels)
            .map(|i| texture(device, "scene down", mip_size(i), HDR))
            .collect();
        let ups: Vec<wgpu::TextureView> = (0..levels.saturating_sub(1))
            .map(|i| texture(device, "scene up", mip_size(i), HDR))
            .collect();

        let params = |texel: (u32, u32), intensity: f32| PostParams {
            texel: [1.0 / texel.0.max(1) as f32, 1.0 / texel.1.max(1) as f32],
            threshold: BLOOM_THRESHOLD,
            smoothing: BLOOM_SMOOTHING,
            intensity,
            vig_offset: VIGNETTE_OFFSET,
            vig_dark: VIGNETTE_DARKNESS,
            radius: BLOOM_RADIUS,
        };
        let bind = |a: &wgpu::TextureView, b: &wgpu::TextureView, buf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene post"),
                layout: &self.post.bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(a),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(b),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.post.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: buf.as_entire_binding(),
                    },
                ],
            })
        };
        let uniform = |p: PostParams| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("scene post params"),
                contents: bytemuck::bytes_of(&p),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        };

        let mut passes = Vec::new();
        // Umbral + primera reducción: del HDR al primer nivel.
        let b = uniform(params(size, 0.0));
        passes.push(Pass {
            kind: PassKind::Threshold,
            target: downs[0].clone(),
            bind: bind(&hdr, &self.post.dummy, &b),
        });
        // Reducciones sucesivas.
        for i in 1..levels {
            let b = uniform(params(mip_size(i - 1), 0.0));
            passes.push(Pass {
                kind: PassKind::Down,
                target: downs[i].clone(),
                bind: bind(&downs[i - 1], &self.post.dummy, &b),
            });
        }
        // Ampliaciones: de lo más pequeño a lo más grande, mezclando con el nivel de reducción.
        let mut prev: Option<&wgpu::TextureView> = None;
        for i in (0..levels.saturating_sub(1)).rev() {
            let small = prev.unwrap_or(&downs[i + 1]);
            let b = uniform(params(mip_size(i + 1), 0.0));
            passes.push(Pass {
                kind: PassKind::Up,
                target: ups[i].clone(),
                bind: bind(small, &downs[i], &b),
            });
            prev = Some(&ups[i]);
        }
        let bloom = ups.first().unwrap_or(&downs[0]);
        let comp_params = uniform(params(size, bloom_intensity(true)));
        passes.push(Pass {
            kind: PassKind::Composite,
            target: out.clone(),
            bind: bind(&hdr, bloom, &comp_params),
        });

        let blit_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene blit"),
            layout: &self.blit_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&out),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.post.sampler),
                },
            ],
        });
        self.targets = Some(Targets {
            size,
            hdr,
            depth,
            _out: out,
            out_tex,
            passes,
            comp_params,
            blit_bind,
        });
    }

    fn globals(frame: &SceneFrame, camera: &Camera, size: (u32, u32), dpr: f32, t: f32) -> Globals {
        let aspect = size.0 as f32 / size.1 as f32;
        let eye = camera.eye();
        let fog = lin(backdrop());
        let dir = lin(0xd6ecff);
        let l = {
            let v = [8.0f32, 16.0, 6.0];
            let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            [v[0] / n, v[1] / n, v[2] / n]
        };
        let (lp, lc, li) = frame.key_light;
        Globals {
            vp: camera.view_proj(aspect),
            eye: [eye[0], eye[1], eye[2], t],
            fog: [frame.fog.0, frame.fog.1, 0.0, 0.0],
            fog_color: [fog[0], fog[1], fog[2], 1.0],
            ambient: [frame.ambient[0], frame.ambient[1], frame.ambient[2], 0.0],
            dir_to_light: [l[0], l[1], l[2], 0.0],
            dir_color: [
                dir[0] * frame.sun,
                dir[1] * frame.sun,
                dir[2] * frame.sun,
                0.0,
            ],
            pl_pos: [lp[0], lp[1], lp[2], 18.0],
            pl_color: [lc[0] * li, lc[1] * li, lc[2] * li, 1.8],
            // Luz del oráculo (como la `pointLight` de la web: distancia 12, decaimiento 1,8); apagada si no hay Jev.
            ol_pos: frame
                .fill_light
                .map_or([0.0; 4], |(p, _, _)| [p[0], p[1], p[2], 12.0]),
            ol_color: frame
                .fill_light
                .map_or([0.0; 4], |(_, c, i)| [c[0] * i, c[1] * i, c[2] * i, 1.8]),
            view: [size.0 as f32, size.1 as f32, dpr, 0.0],
        }
    }

    /// Dibuja la escena en `size` píxeles y deja el resultado listo para `blit`.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &SceneFrame,
        camera: &Camera,
        t: f32,
        size: (u32, u32),
        dpr: f32,
        high: bool,
    ) {
        let size = (size.0.clamp(32, 3840), size.1.clamp(32, 2160));
        self.ensure_targets(device, size);
        queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Self::globals(frame, camera, size, dpr, t)),
        );
        if let Some(t) = &self.targets {
            let p = PostParams {
                texel: [1.0 / size.0 as f32, 1.0 / size.1 as f32],
                threshold: BLOOM_THRESHOLD,
                smoothing: BLOOM_SMOOTHING,
                intensity: bloom_intensity(high),
                vig_offset: VIGNETTE_OFFSET,
                vig_dark: VIGNETTE_DARKNESS,
                radius: BLOOM_RADIUS,
            };
            queue.write_buffer(&t.comp_params, 0, bytemuck::bytes_of(&p));
        }

        // Agrupa por material y malla: cada grupo es una llamada instanciada.
        let mut items: Vec<(u32, MeshRef, &Draw)> = Vec::with_capacity(frame.draws.len());
        for d in &frame.draws {
            let Some(order) = material_order(d.material) else {
                continue;
            };
            let Some(m) = self.mesh(queue, d.shape) else {
                continue;
            };
            items.push((order, m, d));
        }
        items.sort_by_key(|(o, m, _)| (*o, m.id));
        if items.len() > self.inst_cap {
            self.inst_cap = items.len().next_power_of_two();
            self.inst = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene instances"),
                size: (self.inst_cap * std::mem::size_of::<Inst>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let data: Vec<Inst> = items
            .iter()
            .map(|(_, _, d)| Inst {
                model: d.model,
                color: d.color,
                p0: d.p0,
                p1: d.p1,
            })
            .collect();
        if !data.is_empty() {
            queue.write_buffer(&self.inst, 0, bytemuck::cast_slice(&data));
        }

        let targets = self.targets.as_ref().expect("objetivos creados");
        let clear = lin(backdrop());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.hdr,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear[0] as f64,
                            g: clear[1] as f64,
                            b: clear[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bind, &[]);
            pass.set_vertex_buffer(0, self.vbuf.slice(..));
            pass.set_vertex_buffer(1, self.inst.slice(..));
            pass.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            let mut i = 0;
            while i < items.len() {
                let (order, mesh, draw) = (items[i].0, items[i].1, items[i].2);
                let mut j = i;
                while j < items.len() && items[j].0 == order && items[j].1.id == mesh.id {
                    j += 1;
                }
                if let Some(p) = self.pipes.get(&draw.material) {
                    pass.set_pipeline(p);
                    let (first, count) = if draw.material == Material::WireAdd {
                        (mesh.wire_first, mesh.wire_count)
                    } else {
                        (mesh.first_index, mesh.count)
                    };
                    pass.draw_indexed(first..first + count, mesh.base_vertex, i as u32..j as u32);
                }
                i = j;
            }
        }

        // Bloom y composición final.
        for p in &targets.passes {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &p.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(match p.kind {
                PassKind::Threshold => &self.post.thr,
                PassKind::Down => &self.post.down,
                PassKind::Up => &self.post.up,
                PassKind::Composite => &self.post.comp,
            });
            pass.set_bind_group(0, &p.bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Pinta el resultado en el hueco: el viewport lo recorta a la caja del elemento (en puntos).
    pub fn blit(
        &mut self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        site: &EffectSite<'_>,
        rect: [f32; 4],
    ) {
        let Some(target) = &self.targets else { return };
        let bind = target.blit_bind.clone();
        let pipe = self.blit_pipes.entry(site.format).or_insert_with(|| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("scene blit"),
                layout: Some(&self.blit_layout),
                vertex: wgpu::VertexState {
                    module: &self.blit_module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.blit_module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: site.format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        let s = site.scale;
        pass.set_viewport(
            rect[0] * s - site.origin[0],
            rect[1] * s - site.origin[1],
            rect[2] * s,
            rect[3] * s,
            0.0,
            1.0,
        );
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Tamaño con el que se dibujó por última vez (para pruebas).
    pub fn size(&self) -> Option<(u32, u32)> {
        self.targets.as_ref().map(|t| t.size)
    }

    /// Lee de vuelta la imagen final (RGBA8, filas sin relleno). Solo para pruebas con GPU real.
    pub fn read_out(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let t = self.targets.as_ref()?;
        let (w, h) = t.size;
        let row = ((w * 4 + 255) / 256) * 256;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene readback"),
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &t.out_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = slice.get_mapped_range().ok()?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            out.extend_from_slice(&data[(y * row) as usize..(y * row + w * 4) as usize]);
        }
        Some((w, h, out))
    }
}
