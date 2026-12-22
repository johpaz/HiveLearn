//! Avanza el juego un paso por fotograma y dibuja la escena de Bevy en una textura del mismo dispositivo que GPUI.

use crate::app::{Screen, State};
use gpui::{prelude::*, *};
use gpui_wgpu::WgpuContextHandle;
use hivelearn_render::render::models::Models;
use hivelearn_scene::{Gpu, Scene};
use hivelearn_ui::{audio::Audio, stage::target_size};
use std::{sync::Arc, time::Instant};

pub struct Stage {
    models: Arc<Models>,
    scene: Option<Scene>,
    /// Motivo por el que no hay escena; la interfaz sigue funcionando sin ella.
    pub error: Option<String>,
    audio: Option<Audio>,
    last: Instant,
    /// Fotogramas dibujados sin escena.
    waited: u8,
}

impl Stage {
    pub fn new(with_audio: bool) -> Stage {
        Stage {
            models: Arc::new(Models::load()),
            scene: None,
            error: None,
            audio: with_audio.then(Audio::new).flatten(),
            last: Instant::now(),
            waited: 0,
        }
    }

    fn open(&self, window: &Window, size: (u32, u32)) -> Result<Scene, String> {
        let gpui = WgpuContextHandle::from_window(window)
            .ok_or("La ventana no comparte su dispositivo gráfico.")?;
        let gpu = Gpu::shared(
            gpui.device().clone(),
            gpui.queue().clone(),
            &gpui.adapter_info(),
        )?;
        Scene::new(gpu, self.models.clone(), size)
    }

    pub fn advance(&mut self, s: &mut State, window: &Window) -> Option<Surface> {
        let view = window.viewport_size();
        let (w, h) = (f32::from(view.width), f32::from(view.height));
        let dt = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        if w < 1. || h < 1. {
            return None;
        }
        s.viewport = (w, h);
        // Con un panel abierto a la derecha, el encuadre se corre para que la abeja no quede debajo.
        let panel = s.screen == Screen::Game && (s.game.selected.is_some() || s.needs_content());
        s.game.shift = if panel { 2.6 } else { 0. };
        // Un fotograma lento no debe lanzar a la abeja: se limita el paso.
        s.game.step(dt.min(0.1));
        if let Some(audio) = &self.audio {
            audio.sync(s.game.muted, s.game.music, &s.game.sounds);
        }
        s.game.sounds.clear();

        let target = target_size([0., 0., w, h], window.scale_factor(), s.game.high_quality);
        // Preparar la escena bloquea un momento: antes se enseña la interfaz, para no dejar la ventana en negro.
        if self.scene.is_none() && self.waited < 3 {
            self.waited += 1;
            return None;
        }
        if self.scene.is_none() && self.error.is_none() {
            match self.open(window, target) {
                Ok(scene) => self.scene = Some(scene),
                Err(e) => {
                    eprintln!("Escena 3D: {e}");
                    self.error = Some(e);
                }
            }
        }
        let scene = self.scene.as_mut()?;
        scene.resize(target);
        scene.render(
            &s.game.frame(&self.models),
            &s.game.camera,
            s.game.t,
            target.0 as f32 / w,
            s.game.high_quality,
        );
        Some(
            surface(SurfaceSource::Texture {
                texture: scene.texture().clone(),
                size: size(DevicePixels(target.0 as i32), DevicePixels(target.1 as i32)),
            })
            .size_full()
            .object_fit(ObjectFit::Fill),
        )
    }
}
