//! Interfaz de HiveLearn en GPUI sobre la escena de Bevy (`hivelearn-scene`). Usa el mismo `State` y las mismas
//! reglas que la interfaz de Rune (`hivelearn-ui`): aquí solo se dibuja y se traducen los eventos.
#![cfg(target_os = "linux")]

mod desk;
mod fields;
mod hud;
mod input;
mod kit;
mod local;
mod screens;
mod stage;

pub use desk::{run, Tick};
use hivelearn_agents::config;
use hivelearn_core::program;
use hivelearn_game::game;
use hivelearn_ui::app;
