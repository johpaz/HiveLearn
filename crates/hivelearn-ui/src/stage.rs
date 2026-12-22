//! Compositor de Rune: avanza el juego, dibuja la escena 3D en su propia textura y la pinta en el hueco que
//! ocupa toda la ventana; la interfaz de Rune (HUD, formularios) va encima.

use rune::{Compositor, Frame};

use crate::app::State;
use crate::render::gpu::SceneGpu;
use crate::render::models::Models;

/// Marca del hueco (`rune::effect`) y clave del elemento que lo contiene.
pub const SCENE_MARK: u32 = 21;
pub const SLOT_KEY: &str = "scene";

pub struct Stage {
    models: Models,
    gpu: Option<SceneGpu>,
    audio: Option<crate::audio::Audio>,
}

impl Stage {
    pub fn new(with_audio: bool) -> Stage {
        Stage {
            models: Models::load(),
            gpu: None,
            audio: with_audio.then(crate::audio::Audio::new).flatten(),
        }
    }
}

/// Tamaño en píxeles de la textura de la escena para un hueco de `rect` puntos.
pub fn target_size(rect: [f32; 4], scale: f32, high: bool) -> (u32, u32) {
    // En calidad alta se limita a 1,75 píxeles por punto; en baja, a uno.
    let dpr = if high { scale.clamp(1.0, 1.75) } else { 1.0 };
    (
        ((rect[2] * dpr).round() as u32).max(1),
        ((rect[3] * dpr).round() as u32).max(1),
    )
}

impl Compositor<State> for Stage {
    fn render(&mut self, f: &mut Frame<'_, State>) {
        let rect = f.rt.presented(SLOT_KEY).map(|(r, _)| r).unwrap_or([0.0; 4]);
        let device = f.device;
        let key = f.device_key();
        if self.gpu.as_ref().and_then(|g| g.key) != Some(key) {
            self.gpu = Some(SceneGpu::new(device, Some(key), self.models.meshes.clone()));
        }
        if rect[2] >= 1.0 && rect[3] >= 1.0 {
            let s = &mut f.rt.state;
            s.viewport = (rect[2], rect[3]);
            // Con un panel abierto a la derecha, el encuadre se corre para que la abeja no quede debajo.
            s.game.shift = if s.screen == crate::app::Screen::Game
                && (s.game.selected.is_some() || s.needs_content())
            {
                2.6
            } else {
                0.0
            };
            // Un fotograma lento no debe lanzar a la abeja: se limita el paso.
            s.game.step((f.dt as f32).min(0.1));
            let frame = s.game.frame(&self.models).flatten(&self.models);
            let size = target_size(rect, f.rt.env.scale, s.game.high_quality);
            let dpr = size.0 as f32 / rect[2].max(1.0);
            let gpu = self.gpu.as_mut().unwrap();
            if let Some(audio) = &self.audio {
                audio.sync(s.game.muted, s.game.music, &s.game.sounds);
            }
            s.game.sounds.clear();

            gpu.render(
                device,
                f.queue,
                f.encoder,
                &frame,
                &s.game.camera,
                s.game.t,
                size,
                dpr,
                s.game.high_quality,
            );
        }
        let clear = f.rt.clear_color();
        f.ui.prepare(
            device,
            f.queue,
            &mut f.rt.text.atlas,
            &f.rt.instances,
            f.size,
        );
        let gpu = self.gpu.as_mut().unwrap();
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            gpu.blit(device, pass, site, rect)
        });
    }

    fn animating(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texture_follows_the_slot_and_the_quality_cap() {
        assert_eq!(target_size([0.0, 0.0, 800.0, 500.0], 1.0, true), (800, 500));
        assert_eq!(
            target_size([0.0, 0.0, 800.0, 500.0], 2.0, true),
            (1400, 875),
            "tope de 1,75 px por punto"
        );
        assert_eq!(
            target_size([0.0, 0.0, 800.0, 500.0], 2.0, false),
            (800, 500),
            "en calidad baja, uno"
        );
        assert_eq!(
            target_size([0.0, 0.0, 0.0, 0.0], 1.0, true),
            (1, 1),
            "nunca cero"
        );
    }
}
