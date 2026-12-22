//! La escena del juego dibujada con Bevy, sin ventana propia: `GameWorld` decide qué hay en cada fotograma
//! (`SceneFrame`) y este crate lo refleja en entidades y lo pinta en una textura.
//!
//! La lógica, la cámara y la selección no viven aquí. Quien abre la ventana presta su dispositivo gráfico
//! (`Gpu::shared`) para mostrar la textura sin copias, o crea uno aparte (`Gpu::own`) y lee la imagen.
mod actors;
mod gpu;
mod piece;
mod scene;
mod sync;

// El programa de ejemplo de la app, que lo busca en la raíz del crate.
#[cfg(test)]
#[path = "../../../apps/hivelearn-desktop/src/demo.rs"]
#[allow(dead_code)]
mod demo;
#[cfg(test)]
use hivelearn_core::program;

pub use gpu::{requirements, Gpu, Image};
pub use scene::Scene;
