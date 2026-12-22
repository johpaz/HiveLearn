//! Campos de texto. El texto vive en `State`; aquí se guarda el control de GPUI de cada campo y se mantienen iguales.

use crate::app::State;
use crate::desk::Desk;
use crate::kit::*;
use gpui::{prelude::*, *};
use gpui_components::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use rune::TextEdit;
use std::collections::HashMap;

pub type Pick = fn(&mut State) -> &mut TextEdit;
type Submit = fn(&mut State);

/// Campos que se muestran con puntos.
const SECRET: [&str; 2] = ["school/password", "settings/key"];

#[derive(Clone)]
enum Edit {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

struct Slot {
    /// Sugerencia puesta (solo cambia en los campos de varias líneas).
    hint: String,
    edit: Edit,
    pick: Pick,
    /// Si `State` tenía este campo enfocado en el fotograma anterior.
    was: bool,
    /// Si la pantalla actual lo muestra.
    used: bool,
    _events: Subscription,
}

#[derive(Default)]
pub struct Fields(HashMap<&'static str, Slot>);

fn react(desk: &mut Desk, pick: Pick, submit: Submit, event: &InputEvent, value: SharedString) {
    match event {
        InputEvent::Change => pick(&mut desk.state).text = value.to_string(),
        InputEvent::Focus => pick(&mut desk.state).focused = true,
        InputEvent::Blur => pick(&mut desk.state).focused = false,
        InputEvent::PressEnter { .. } => submit(&mut desk.state),
    }
}

impl Slot {
    fn handle(&self, cx: &App) -> FocusHandle {
        match &self.edit {
            Edit::Line(e) => e.read(cx).focus_handle(cx),
            Edit::Area(e) => e.read(cx).focus_handle(cx),
        }
    }
}

impl Fields {
    /// Antes de dibujar: lleva a los controles lo que las reglas cambiaron en `State` (texto o pérdida de foco).
    pub fn pull(
        &mut self,
        s: &mut State,
        root: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Desk>,
    ) {
        for slot in self.0.values_mut() {
            slot.used = false;
            let (text, focused) = {
                let t = (slot.pick)(s);
                (t.text.clone(), t.focused)
            };
            match &slot.edit {
                Edit::Line(e) => {
                    if e.read(cx).value().as_ref() != text {
                        e.update(cx, |e, cx| e.set_value(text, window, cx));
                    }
                }
                Edit::Area(e) => {
                    if e.read(cx).value().as_ref() != text {
                        e.update(cx, |e, cx| e.set_value(text, window, cx));
                    }
                }
            }
            if slot.was && !focused && slot.handle(cx).is_focused(window) {
                root.focus(window, cx);
            }
            slot.was = focused;
        }
    }

    /// ¿Tiene el teclado algún campo de los que se ven ahora?
    pub fn focused(&self, window: &Window, cx: &App) -> bool {
        self.0
            .values()
            .any(|f| f.used && f.handle(cx).is_focused(window))
    }

    #[cfg(test)]
    pub fn handle(&self, key: &str, cx: &App) -> FocusHandle {
        self.0[key].handle(cx)
    }
}

fn frame(ui: &mut Ui, key: &'static str, inner: AnyElement) -> Div {
    let slot = ui.fields.0.get_mut(key).unwrap();
    slot.used = true;
    let on = slot.handle(ui.cx).is_focused(ui.window);
    div()
        .w_full()
        .occlude()
        .px(px(4.))
        .py(px(3.))
        .rounded(px(10.))
        .bg(control())
        .border_1()
        .border_color(if on { cyan().opacity(0.8) } else { edge() })
        .child(inner)
}

/// Campo de una línea; Intro llama a `submit`.
pub fn field(
    ui: &mut Ui,
    key: &'static str,
    hint: &'static str,
    value: &TextEdit,
    pick: Pick,
    submit: Submit,
) -> Div {
    if !ui.fields.0.contains_key(key) {
        let (text, masked) = (value.text.clone(), SECRET.contains(&key));
        let window = &mut *ui.window;
        let input = ui.cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .masked(masked)
                .default_value(text)
        });
        let events = ui.cx.subscribe(&input, move |desk, input, event, cx| {
            let value = input.read(cx).value();
            react(desk, pick, submit, event, value);
            cx.notify();
        });
        ui.fields.0.insert(
            key,
            Slot {
                hint: String::new(),
                edit: Edit::Line(input),
                pick,
                was: false,
                used: true,
                _events: events,
            },
        );
    }
    let Edit::Line(input) = ui.fields.0[key].edit.clone() else {
        return div();
    };
    frame(
        ui,
        key,
        // El relleno propio del control deja menos alto que una línea y corta los rasgos de «p» y «g».
        Input::new(&input)
            .appearance(false)
            .py_0()
            .text_size(px(14.))
            .line_height(px(22.))
            .into_any_element(),
    )
}

/// Campo de varias líneas, con una sugerencia que cambia según la celda.
pub fn area(ui: &mut Ui, key: &'static str, hint: &str, value: &TextEdit, pick: Pick) -> Div {
    if !ui.fields.0.contains_key(key) {
        let text = value.text.clone();
        let window = &mut *ui.window;
        let input = ui.cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 5)
                .default_value(text)
        });
        let events = ui.cx.subscribe(&input, move |desk, input, event, cx| {
            let value = input.read(cx).value();
            react(desk, pick, |_| {}, event, value);
            cx.notify();
        });
        ui.fields.0.insert(
            key,
            Slot {
                hint: String::new(),
                edit: Edit::Area(input),
                pick,
                was: false,
                used: true,
                _events: events,
            },
        );
    }
    let Edit::Area(input) = ui.fields.0[key].edit.clone() else {
        return div();
    };
    if ui.fields.0[key].hint != hint {
        let (hint, window) = (hint.to_string(), &mut *ui.window);
        ui.fields.0.get_mut(key).unwrap().hint = hint.clone();
        input.update(ui.cx, |e, cx| e.set_placeholder(hint, window, cx));
    }
    frame(
        ui,
        key,
        Textarea::new(&input)
            .appearance(false)
            .text_size(px(14.))
            .into_any_element(),
    )
}
