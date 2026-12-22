//! Cómo llega la escena a la ventana: con la textura compartida (Linux y macOS) o copiando cada fotograma por
//! memoria (Windows, y cualquier equipo donde lo primero falle).

use gpui::{prelude::*, *};
use hivelearn_render::render::models::Models;
use hivelearn_scene::{Gpu, Image, Scene};
use std::sync::Arc;

/// Píxeles que se copian como máximo por fotograma: con más, la copia no sigue el ritmo.
const COPY_LIMIT: f32 = 960. * 540.;

pub struct Picture {
    pub scene: Scene,
    link: Link,
}

enum Link {
    #[cfg(not(target_os = "windows"))]
    Shared,
    Copied(Option<Arc<RenderImage>>),
}

/// Obliga a copiar, para probar en cualquier sistema lo que se usa en Windows.
#[cfg(not(target_os = "windows"))]
fn copy_forced() -> bool {
    std::env::var_os("HIVELEARN_SCENE_COPY").is_some()
}

#[cfg(not(target_os = "windows"))]
fn shared(window: &Window) -> Result<Gpu, String> {
    let gpui = gpui_wgpu::WgpuContextHandle::from_window(window)
        .ok_or("la ventana no comparte su dispositivo gráfico")?;
    Gpu::shared(
        gpui.device().clone(),
        gpui.queue().clone(),
        gpui.adapter_info(),
    )
}

/// Tamaño de la imagen que se copia: la misma forma, sin pasar del límite.
fn copied_size((w, h): (u32, u32)) -> (u32, u32) {
    let k = (COPY_LIMIT / (w as f32 * h as f32)).sqrt().min(1.);
    let fit = |v: u32| ((v as f32 * k).round() as u32).max(1);
    (fit(w), fit(h))
}

/// GPUI espera los colores en orden azul, verde, rojo.
fn to_gpui(image: Image) -> Option<Arc<RenderImage>> {
    let mut bytes = image.rgba;
    for p in bytes.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(image.width, image.height, bytes)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

impl Picture {
    #[cfg_attr(target_os = "windows", allow(unused_variables))]
    pub fn new(window: &Window, models: Arc<Models>, size: (u32, u32)) -> Result<Picture, String> {
        #[cfg(not(target_os = "windows"))]
        if !copy_forced() {
            match shared(window) {
                Ok(gpu) => {
                    return Ok(Picture {
                        scene: Scene::new(gpu, models, size)?,
                        link: Link::Shared,
                    })
                }
                Err(e) => eprintln!("Escena 3D por copia, más lenta: {e}"),
            }
        }
        Ok(Picture {
            scene: Scene::new(Gpu::own()?, models, copied_size(size))?,
            link: Link::Copied(None),
        })
    }

    /// Ajusta la escena al hueco y devuelve su ancho real en píxeles.
    pub fn resize(&mut self, size: (u32, u32)) -> u32 {
        let size = match self.link {
            #[cfg(not(target_os = "windows"))]
            Link::Shared => size,
            Link::Copied(_) => copied_size(size),
        };
        self.scene.resize(size);
        self.scene.size().0
    }

    /// Lo que hay que pintar tras dibujar la escena. Por copia puede ir uno o dos fotogramas por detrás.
    pub fn show(&mut self, window: &mut Window) -> Option<AnyElement> {
        match &mut self.link {
            #[cfg(not(target_os = "windows"))]
            Link::Shared => {
                let (w, h) = self.scene.size();
                Some(
                    surface(SurfaceSource::Texture {
                        texture: self.scene.texture().clone(),
                        size: size(DevicePixels(w as i32), DevicePixels(h as i32)),
                    })
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .into_any_element(),
                )
            }
            Link::Copied(last) => {
                self.scene.request_copy();
                if let Some(new) = self.scene.take_copy().and_then(to_gpui) {
                    if let Some(old) = last.replace(new) {
                        // Sin esto cada fotograma se quedaría en la memoria gráfica.
                        let _ = window.drop_image(old);
                    }
                }
                last.clone().map(|image| {
                    img(image)
                        .size_full()
                        .object_fit(ObjectFit::Fill)
                        .into_any_element()
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_copied_image_keeps_its_shape_and_stays_under_the_limit() {
        assert_eq!(copied_size((800, 450)), (800, 450));
        assert_eq!(copied_size((1920, 1080)), (960, 540));
        let (w, h) = copied_size((3440, 1440));
        assert!((w * h) as f32 <= COPY_LIMIT * 1.01);
        assert!((w as f32 / h as f32 - 3440. / 1440.).abs() < 0.01);
        assert_eq!(copied_size((1, 1)), (1, 1));
    }

    #[test]
    fn copied_pixels_change_to_the_order_of_gpui() {
        let image = to_gpui(Image {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
        })
        .unwrap();
        assert_eq!(image.as_bytes(0), Some(&[3, 2, 1, 255][..]));
    }
}
