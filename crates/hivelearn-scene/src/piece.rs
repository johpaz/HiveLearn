//! Material de las piezas de la escena. Hay uno por clase, no uno por pieza: el color, el emisivo y el acabado de
//! cada una van en un búfer común y la pieza lleva su posición en `MeshTag`. Así Bevy las dibuja por lotes.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, RenderPipelineDescriptor,
    SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use hivelearn_render::render::scene::Material as Kind;

pub const SHADER: &str = "embedded://hivelearn/piece.wgsl";

/// Datos de una pieza en la GPU. La posición 0 del búfer guarda los del fotograma.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Item {
    pub color: [f32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key(Kind);

impl From<&Piece> for Key {
    fn from(p: &Piece) -> Key {
        Key(p.kind)
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Key)]
pub struct Piece {
    pub kind: Kind,
    #[storage(0, read_only)]
    pub items: Handle<ShaderBuffer>,
}

/// ¿Se dibuja en el pase opaco?
pub fn opaque(kind: Kind) -> bool {
    matches!(kind, Kind::Solid | Kind::Basic)
}

/// Orden dentro de lo translúcido: primero lo que tapa y después lo que solo suma luz, junto por clases.
fn layer(kind: Kind) -> f32 {
    match kind {
        Kind::Solid | Kind::Basic | Kind::SolidAlpha => 0.0,
        Kind::Floor => 1.0,
        Kind::Hologram => 2.0,
        Kind::BasicAdd => 3.0,
        Kind::Beam => 4.0,
        Kind::Sprite => 5.0,
        Kind::WireAdd => 6.0,
        Kind::Sky => 7.0,
    }
}

fn define(kind: Kind) -> &'static str {
    match kind {
        Kind::Solid => "SOLID",
        Kind::SolidAlpha => "SOLID_ALPHA",
        Kind::Basic => "BASIC",
        Kind::BasicAdd | Kind::WireAdd => "BASIC_ADD",
        Kind::Floor => "FLOOR",
        Kind::Hologram => "HOLOGRAM",
        Kind::Beam => "BEAM",
        Kind::Sprite => "SPRITE",
        Kind::Sky => "SKY",
    }
}

const ADD: BlendState = BlendState {
    color: BlendComponent {
        src_factor: BlendFactor::SrcAlpha,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    },
    alpha: BlendComponent {
        src_factor: BlendFactor::Zero,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    },
};

impl Material for Piece {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        if opaque(self.kind) {
            AlphaMode::Opaque
        } else {
            AlphaMode::Blend
        }
    }

    fn depth_bias(&self) -> f32 {
        // Bevy lo suma a la distancia al ordenar; con saltos mayores que la escena no se mezclan las clases.
        layer(self.kind) * 10_000.0
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let kind = key.bind_group_data.0;
        descriptor.primitive.cull_mode = None;
        descriptor.vertex.shader_defs.push(define(kind).into());
        if let Some(fragment) = &mut descriptor.fragment {
            fragment.shader_defs.push(define(kind).into());
            if !opaque(kind) && kind != Kind::SolidAlpha {
                for target in fragment.targets.iter_mut().flatten() {
                    target.blend = Some(ADD);
                }
            }
        }
        Ok(())
    }
}

/// Todas las clases, para crear su material.
pub const KINDS: [Kind; 10] = [
    Kind::Floor,
    Kind::Solid,
    Kind::SolidAlpha,
    Kind::Basic,
    Kind::BasicAdd,
    Kind::Hologram,
    Kind::Beam,
    Kind::Sprite,
    Kind::WireAdd,
    Kind::Sky,
];
