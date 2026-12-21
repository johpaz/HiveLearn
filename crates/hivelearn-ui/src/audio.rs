//! Síntesis local de música y efectos. La falta de dispositivo no bloquea el juego.
use rodio::{buffer::SamplesBuffer, OutputStream, OutputStreamBuilder, Sink, Source};
const RATE: u32 = 44100;
fn melody(notes: &[f32], seconds: f32) -> SamplesBuffer {
    let len = (seconds * RATE as f32) as usize;
    let samples: Vec<f32> = notes
        .iter()
        .flat_map(|&frequency| {
            (0..len).map(move |i| {
                let t = i as f32 / RATE as f32;
                let phase = std::f32::consts::TAU * frequency * t;
                let amplitude = (t * 180.).min(1.) * (1. - i as f32 / len as f32).powi(2);
                (phase.sin() + 0.22 * (2. * phase).sin()) * amplitude * 0.16
            })
        })
        .collect();
    SamplesBuffer::new(1, RATE, samples)
}

pub struct Audio {
    music: Sink,
    effects: Sink,
    _stream: OutputStream,
}
impl Audio {
    pub fn new() -> Option<Self> {
        let stream = OutputStreamBuilder::open_default_stream().ok()?;
        let music = Sink::connect_new(stream.mixer());
        music.pause();
        music.set_volume(0.32);
        music.append(
            melody(
                &[
                    196., 294., 392., 494., 440., 330., 294., 247., 220., 330., 440., 523., 494.,
                    392., 330., 294.,
                ],
                0.43,
            )
            .repeat_infinite(),
        );
        Some(Self {
            music,
            effects: Sink::connect_new(stream.mixer()),
            _stream: stream,
        })
    }
    pub fn sync(&self, muted: bool, music: bool, events: &[&str]) {
        if music && !muted {
            self.music.play()
        } else {
            self.music.pause()
        }
        if muted {
            self.effects.clear();
            return;
        }
        if let Some(event) = events.last() {
            let notes: &[f32] = match *event {
                "fail" => &[294., 196.],
                "bump" => &[110.],
                "level" | "gate" => &[392., 494., 587., 784.],
                "ok" => &[523., 659., 784.],
                "focus" => &[494.],
                _ => &[659., 784.],
            };
            self.effects.clear();
            self.effects.append(melody(notes, 0.095));
            self.effects.play();
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn audio_is_bounded_and_fades_out() {
        let samples: Vec<_> = super::melody(&[440., 660.], 0.1).collect();
        assert_eq!(samples.len(), 8820);
        assert!(samples.iter().all(|s| s.abs() < 0.2));
        assert!(samples.iter().any(|s| s.abs() > 0.1));
        assert!(samples.last().unwrap().abs() < 0.001);
    }
}
