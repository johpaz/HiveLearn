//! Dispositivo gráfico, textura de salida y lectura de la imagen.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

/// Lo que Bevy necesita del dispositivo. Quien lo cree (GPUI) debe pedirlo antes de abrir la ventana: el
/// resplandor usa un formato opcional y los límites reducidos no alcanzan para los materiales.
pub fn requirements() -> (wgpu::Features, wgpu::Limits) {
    (
        wgpu::Features::RG11B10UFLOAT_RENDERABLE,
        wgpu::Limits::default(),
    )
}

pub struct Gpu {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) instance: wgpu::Instance,
}

impl Gpu {
    /// Usa el dispositivo de otro (la interfaz). Como no presta su adaptador, se busca el mismo en otra instancia.
    pub fn shared(
        device: wgpu::Device,
        queue: wgpu::Queue,
        info: &wgpu::AdapterInfo,
    ) -> Result<Gpu, String> {
        let (features, limits) = requirements();
        if !device.features().contains(features) || !limits.check_limits(&device.limits()) {
            return Err("el dispositivo gráfico de la ventana no alcanza para la escena".into());
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
            .into_iter()
            .find(|a| {
                let i = a.get_info();
                (i.vendor, i.device, i.backend) == (info.vendor, info.device, info.backend)
            })
            .ok_or("no se encontró el adaptador gráfico de la ventana")?;
        Ok(Gpu {
            device,
            queue,
            adapter,
            instance,
        })
    }

    /// Dispositivo propio, para capturas y para los sistemas donde la ventana no puede compartir el suyo.
    pub fn own() -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .map_err(|e| format!("sin adaptador gráfico: {e}"))?;
        let (features, limits) = requirements();
        let (device, queue) = pollster::block_on(
            adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: features,
                required_limits: limits
                    .using_resolution(adapter.limits())
                    .using_alignment(adapter.limits()),
                ..Default::default()
            }),
        )
        .map_err(|e| format!("sin dispositivo: {e}"))?;
        Ok(Gpu {
            device,
            queue,
            adapter,
            instance,
        })
    }
}

/// Bevy escribe en sRGB; quien muestra la textura lee los mismos bytes sin convertir.
pub(crate) const VIEW: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

pub(crate) fn target(device: &wgpu::Device, (w, h): (u32, u32)) -> Arc<wgpu::Texture> {
    Arc::new(device.create_texture(&wgpu::TextureDescriptor {
        label: Some("escena"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[VIEW],
    }))
}

/// Una imagen leída de la GPU: RGBA de 8 bits, por filas y sin relleno.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

const PENDING: u8 = 0;
const READY: u8 = 1;
const FAILED: u8 = 2;
/// Copias en vuelo como máximo: más solo añadirían retraso.
const IN_FLIGHT: usize = 3;

struct Copy {
    buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    size: (u32, u32),
    row: u32,
}

/// Lleva la textura a memoria sin detener el dibujo: se pide la copia en un fotograma y se recoge en otro.
#[derive(Default)]
pub(crate) struct Readback {
    copies: VecDeque<Copy>,
}

impl Readback {
    pub fn request(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) {
        if self.copies.len() >= IN_FLIGHT {
            return;
        }
        let (w, h) = (texture.width(), texture.height());
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("copia de la escena"),
            size: u64::from(row) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            texture.size(),
        );
        queue.submit([encoder.finish()]);
        let state = Arc::new(AtomicU8::new(PENDING));
        let done = state.clone();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            done.store(if r.is_ok() { READY } else { FAILED }, Ordering::Release)
        });
        self.copies.push_back(Copy {
            buffer,
            state,
            size: (w, h),
            row,
        });
    }

    /// La copia terminada más reciente, si hay alguna nueva.
    pub fn take(&mut self) -> Option<Image> {
        let mut last = None;
        while let Some(c) = self.copies.front() {
            match c.state.load(Ordering::Acquire) {
                PENDING => break,
                READY => last = self.copies.pop_front(),
                _ => {
                    self.copies.pop_front();
                }
            }
        }
        let c = last?;
        let data = c.buffer.slice(..).get_mapped_range();
        let mut rgba = Vec::with_capacity((c.size.0 * c.size.1 * 4) as usize);
        for row in data.chunks_exact(c.row as usize) {
            rgba.extend_from_slice(&row[..(c.size.0 * 4) as usize]);
        }
        Some(Image {
            width: c.size.0,
            height: c.size.1,
            rgba,
        })
    }
}
