//! Texto que escribe la persona. El control que lo dibuja vive en `hivelearn-gpui`; aquí solo están sus datos.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub text: String,
    /// Si el campo tiene el teclado. Ponerlo en `false` se lo devuelve al juego.
    pub focused: bool,
    /// Si se muestra con puntos.
    pub secret: bool,
}

impl Field {
    pub fn new(text: &str) -> Field {
        Field {
            text: text.into(),
            ..Default::default()
        }
    }
    pub fn secret() -> Field {
        Field {
            secret: true,
            ..Default::default()
        }
    }
    pub fn clear(&mut self) {
        self.text.clear();
    }
}
