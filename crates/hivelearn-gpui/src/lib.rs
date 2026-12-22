//! Interfaz de HiveLearn en GPUI sobre la escena de Bevy (`hivelearn-scene`). El estado y las reglas
//! están en `hivelearn-ui`: aquí solo se dibuja y se traducen los eventos.

mod desk;
mod fields;
mod hud;
mod input;
mod kit;
mod local;
mod picture;
mod screens;
mod stage;

pub use desk::{run, Tick};
use hivelearn_agents::config;
use hivelearn_core::program;
use hivelearn_game::game;
use hivelearn_ui::app;
