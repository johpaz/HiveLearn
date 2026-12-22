//! Teclado del juego. Las teclas de movimiento se mantienen: se anotan al pulsar y se sueltan al levantar.

use crate::app::{Screen, State};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    /// Lo que escribe la tecla.
    Text(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// Tecla de Windows o Comando.
    pub logo: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub mods: Mods,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Up,
    Down,
    Left,
    Right,
}

fn movement(key: &Key) -> Option<Move> {
    match key {
        Key::Up => Some(Move::Up),
        Key::Down => Some(Move::Down),
        Key::Left => Some(Move::Left),
        Key::Right => Some(Move::Right),
        Key::Text(t) => match t.to_lowercase().as_str() {
            "w" => Some(Move::Up),
            "s" => Some(Move::Down),
            "a" => Some(Move::Left),
            "d" => Some(Move::Right),
            _ => None,
        },
        _ => None,
    }
}

fn hold(s: &mut State, m: Move, down: bool) {
    let keys = &mut s.game.keys;
    match m {
        Move::Up => keys.up = down,
        Move::Down => keys.down = down,
        Move::Left => keys.left = down,
        Move::Right => keys.right = down,
    }
}

/// Tecla pulsada (o repetida) que ningún campo de texto tomó. Devuelve si el juego la usó.
pub fn key_down(s: &mut State, ev: &KeyEvent) -> bool {
    if s.screen != Screen::Game || ev.mods.logo || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    if let Some(m) = movement(&ev.key) {
        hold(s, m, true);
        s.game.keys.sprint = ev.mods.shift;
        return true;
    }
    match &ev.key {
        Key::Enter => s.interact(),
        Key::Escape => {
            s.confirm_close = false;
            s.select(None);
        }
        Key::Text(t) => match t.as_str() {
            "e" | "E" | " " => s.interact(),
            "c" | "C" => s.game.cycle_camera(),
            "z" | "Z" => s.game.orbit(0.35, 0.0),
            "x" | "X" => s.game.orbit(-0.35, 0.0),
            "+" | "=" => s.game.zoom(0.85),
            "-" | "_" => s.game.zoom(1.18),
            "r" | "R" => s.game.reset_camera(),
            "v" | "V" => s.game.overview = !s.game.overview,
            "m" | "M" => s.toggle_mute(),
            "b" | "B" => {
                // Cambia el color de la abeja sin salir de la partida.
                s.pick_avatar((s.avatar_color + 1) % crate::game::world::AVATAR_COLORS.len());
                s.save_profile();
            }
            "[" => s.game.cycle(false),
            "]" => s.game.cycle(true),
            digit if digit.len() == 1 && ("1"..="9").contains(&digit) => {
                s.choose(digit.parse::<usize>().unwrap_or(1) - 1)
            }
            _ => return false,
        },
        _ => return false,
    }
    true
}

pub fn key_up(s: &mut State, ev: &KeyEvent) -> bool {
    match movement(&ev.key) {
        Some(m) => {
            hold(s, m, false);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Event;
    use crate::program::fixtures::program;

    fn key(k: Key) -> KeyEvent {
        KeyEvent {
            key: k,
            mods: Mods::default(),
        }
    }
    fn typed(t: &str) -> KeyEvent {
        key(Key::Text(t.into()))
    }
    fn playing() -> State {
        let mut s = State::default();
        s.apply(Event::Boot(Ok(Some(program(false)))));
        s
    }

    #[test]
    fn movement_keys_are_held_until_released_and_letters_ignore_case() {
        let mut s = playing();
        assert!(key_down(&mut s, &typed("W")) && key_down(&mut s, &key(Key::Right)));
        assert!(s.game.keys.up && s.game.keys.right);
        assert!(key_up(&mut s, &typed("w")));
        assert!(!s.game.keys.up && s.game.keys.right);
        assert!(!key_up(&mut s, &typed("x")));
    }

    #[test]
    fn digits_choose_an_option_and_enter_checks_it() {
        let mut s = playing();
        s.game.step(0.016);
        s.jobs.clear();
        assert!(key_down(&mut s, &typed("2")));
        assert_eq!(s.choice, Some(1));
        assert!(key_down(&mut s, &key(Key::Enter)));
        assert!(matches!(
            s.jobs[0],
            crate::app::Job::Answer { choice: 1, .. }
        ));
    }

    #[test]
    fn escape_closes_the_cell_and_brackets_cycle() {
        let mut s = playing();
        s.game.step(0.016);
        assert!(key_down(&mut s, &key(Key::Escape)));
        assert_eq!(s.game.selected, None);
        assert!(key_down(&mut s, &typed("]")));
        for _ in 0..120 {
            s.game.step(1.0 / 60.0);
        }
        assert_eq!(s.game.focused.as_deref(), Some("b"));
    }

    #[test]
    fn outside_the_game_and_with_modifiers_keys_are_left_alone() {
        let mut s = State::default();
        assert!(!key_down(&mut s, &typed("w")));
        let mut s = playing();
        assert!(!key_down(
            &mut s,
            &KeyEvent {
                key: Key::Text("w".into()),
                mods: Mods {
                    ctrl: true,
                    ..Default::default()
                }
            }
        ));
        assert!(!key_down(&mut s, &typed("q")));
        assert!(!s.game.keys.any());
    }

    #[test]
    fn camera_keys_turn_zoom_and_change_the_mode() {
        let mut s = playing();
        assert!(key_down(&mut s, &typed("z")));
        assert!(s.game.cam_yaw > 0.0);
        assert!(key_down(&mut s, &typed("+")));
        assert!(s.game.cam_zoom < 1.0);
        assert!(key_down(&mut s, &typed("c")));
        assert_eq!((s.game.cam_mode, s.game.cam_zoom), (1, 1.0));
        assert!(key_down(&mut s, &typed("r")));
        assert_eq!((s.game.cam_mode, s.game.cam_yaw), (0, 0.0));
        assert!(key_down(&mut s, &typed("m")));
        assert!(!s.game.music && !s.game.muted, "primero se va la música");
        assert!(key_down(&mut s, &typed("m")));
        assert!(s.game.muted);
    }
}
