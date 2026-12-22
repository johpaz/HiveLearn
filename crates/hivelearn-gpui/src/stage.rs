//! Avanza el juego un paso por fotograma y dibuja la escena.

use crate::app::{Screen, State};
use crate::picture::Picture;
use gpui::{AnyElement, Window};
use hivelearn_render::render::models::Models;
use hivelearn_ui::audio::Audio;
use std::{sync::Arc, time::Instant};

/// Tamaño en píxeles de la escena para una ventana de `w`×`h` puntos.
fn target_size((w, h): (f32, f32), scale: f32, high: bool) -> (u32, u32) {
    // En calidad alta se limita a 1,75 píxeles por punto; en baja, a uno.
    let dpr = if high { scale.clamp(1., 1.75) } else { 1. };
    let fit = |v: f32| ((v * dpr).round() as u32).max(1);
    (fit(w), fit(h))
}

pub struct Stage {
    models: Arc<Models>,
    picture: Option<Picture>,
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
            picture: None,
            error: None,
            audio: with_audio.then(Audio::new).flatten(),
            last: Instant::now(),
            waited: 0,
        }
    }

    pub fn advance(&mut self, s: &mut State, window: &mut Window) -> Option<AnyElement> {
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

        let target = target_size((w, h), window.scale_factor(), s.game.high_quality);
        // Preparar la escena bloquea un momento: antes se enseña la interfaz, para no dejar la ventana en negro.
        if self.picture.is_none() && self.waited < 3 {
            self.waited += 1;
            return None;
        }
        if self.picture.is_none() && self.error.is_none() {
            match Picture::new(window, self.models.clone(), target) {
                Ok(picture) => self.picture = Some(picture),
                Err(e) => {
                    eprintln!("Escena 3D: {e}");
                    self.error = Some(e);
                }
            }
        }
        let picture = self.picture.as_mut()?;
        let width = picture.resize(target);
        picture.scene.render(
            &s.game.frame(&self.models),
            &s.game.camera,
            s.game.t,
            width as f32 / w,
            s.game.high_quality,
        );
        picture.show(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texture_follows_the_window_and_the_quality_cap() {
        let size = |scale, high| target_size((800., 500.), scale, high);
        assert_eq!(size(1., true), (800, 500));
        assert_eq!(size(2., true), (1400, 875), "tope de 1,75 px por punto");
        assert_eq!(size(2., false), (800, 500), "en calidad baja, uno");
        assert_eq!(target_size((0., 0.), 1., true), (1, 1), "nunca cero");
    }
}
