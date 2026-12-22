//! Traduce las teclas de GPUI al mapa del juego, que es el mismo de `hivelearn_ui::input`.

use gpui::Keystroke;
use rune::{Key, KeyEvent, Mods};

pub fn translate(k: &Keystroke) -> KeyEvent {
    let key = match k.key.as_str() {
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "space" => Key::Text(" ".into()),
        // Las letras van por su nombre latino, para que WASD sirva en cualquier distribución; los signos, por lo que
        // escriben («+» puede ser Mayús y «=»).
        name if name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic() => {
            Key::Text(name.into())
        }
        name => Key::Text(k.key_char.clone().unwrap_or_else(|| name.into())),
    };
    KeyEvent {
        key,
        mods: Mods {
            shift: k.modifiers.shift,
            ctrl: k.modifiers.control,
            alt: k.modifiers.alt,
            cmd: k.modifiers.platform || k.modifiers.control,
            logo: k.modifiers.platform,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: &str, typed: Option<&str>) -> Key {
        translate(&Keystroke {
            key: key.into(),
            key_char: typed.map(Into::into),
            ..Default::default()
        })
        .key
        .clone()
    }

    #[test]
    fn letters_go_by_name_and_signs_by_what_they_type() {
        assert!(matches!(key("w", Some("ц")), Key::Text(t) if t == "w"));
        assert!(matches!(key("=", Some("+")), Key::Text(t) if t == "+"));
        assert!(matches!(key("space", Some(" ")), Key::Text(t) if t == " "));
        assert!(matches!(key("left", None), Key::Left));
        assert!(matches!(key("escape", None), Key::Escape));
    }
}
