//! Piezas visuales comunes: colores, cristal, botones, avisos y tarjetas.

use crate::app::{State, Tone};
use crate::desk::Desk;
use crate::fields::Fields;
use crate::game::layout::Visual;
use gpui::{prelude::*, *};

/// Lo que necesita una pantalla para dibujarse: el estado (solo lectura), los campos de texto y la ventana.
pub struct Ui<'a, 'b> {
    pub s: &'a State,
    pub fields: &'a mut Fields,
    pub window: &'a mut Window,
    pub cx: &'a mut Context<'b, Desk>,
}

pub fn hex(v: u32) -> Hsla {
    rgb_to_hsla(rgb(v))
}
pub fn fg() -> Hsla {
    hex(0xeef4ff)
}
pub fn dim() -> Hsla {
    hex(0x9fb0cc)
}
pub fn amber() -> Hsla {
    hex(0xffc933)
}
pub fn cyan() -> Hsla {
    hex(0x22d3ee)
}
/// Tinta sobre el ámbar.
pub fn ink() -> Hsla {
    hex(0x1a1300)
}
pub fn glass_fill() -> Hsla {
    rgb_to_hsla(rgba(0x080f1fdb))
}
pub fn edge() -> Hsla {
    rgb_to_hsla(rgba(0x09b7dc47))
}
pub fn control() -> Hsla {
    rgb_to_hsla(rgba(0x1e2638e6))
}

pub fn visual_color(v: Visual) -> Hsla {
    hex(match v {
        Visual::Locked => 0x52688a,
        Visual::Available => 0x22d3ee,
        Visual::Tried => 0xff6a3d,
        Visual::Mastered => 0xffc933,
        Visual::Ready => 0x7dffd8,
        Visual::Passed => 0xffd966,
        Visual::Hold => 0xff7a6b,
        Visual::Review => 0xb99cff,
    })
}

pub fn row() -> Div {
    div().flex().flex_row()
}
pub fn col() -> Div {
    div().flex().flex_col()
}

fn styled(size: f32, line: f32, weight: f32, color: Hsla, value: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(FontWeight(weight))
        .text_color(color)
        .child(value.into())
}
pub fn h2(value: impl Into<SharedString>) -> Div {
    styled(17., 23., 650., fg(), value)
}
pub fn body(value: impl Into<SharedString>) -> Div {
    styled(14., 21., 400., fg(), value)
}
pub fn strong(value: impl Into<SharedString>) -> Div {
    styled(14., 20., 600., fg(), value)
}
pub fn small(value: impl Into<SharedString>) -> Div {
    styled(12., 17., 500., dim(), value)
}

/// Panel de cristal oscuro. Tapa la escena de detrás: ni el clic ni la rueda llegan al juego.
pub fn glass() -> Div {
    col()
        .occlude()
        .rounded(px(14.))
        .bg(glass_fill())
        .border_1()
        .border_color(edge())
        .shadow_lg()
}

/// Superficie que se puede pulsar: cursor de mano y un velo claro al pasar y al apretar.
pub fn pad(
    ui: &Ui,
    key: impl Into<SharedString>,
    fill: Hsla,
    enabled: bool,
    f: impl Fn(&mut State) + 'static,
) -> Stateful<Div> {
    let base = row().id(key.into()).bg(fill).occlude();
    if !enabled {
        return base;
    }
    base.cursor_pointer()
        .hover(move |s| s.bg(fill.blend(&white().opacity(0.09))))
        .active(move |s| s.bg(fill.blend(&white().opacity(0.16))))
        .on_click(ui.cx.listener(move |desk, _, _, cx| {
            f(&mut desk.state);
            cx.notify();
        }))
}

pub fn button(
    ui: &Ui,
    label: impl Into<SharedString>,
    key: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
    f: impl Fn(&mut State) + 'static,
) -> Stateful<Div> {
    let fill = match (primary, enabled) {
        (true, true) => amber(),
        (true, false) => amber().opacity(0.35),
        _ => control(),
    };
    let color = match (primary, enabled) {
        (true, _) => ink(),
        (false, true) => fg(),
        (false, false) => fg().opacity(0.5),
    };
    pad(ui, key, fill, enabled, f)
        .px(px(16.))
        .py(px(9.))
        .rounded(px(10.))
        .justify_center()
        .items_center()
        .child(strong(label).text_color(color).whitespace_nowrap())
}

/// Conmutador pequeño de la barra del juego.
pub fn toggle(
    ui: &Ui,
    label: impl Into<SharedString>,
    key: &'static str,
    on: bool,
    f: impl Fn(&mut State) + 'static,
) -> Stateful<Div> {
    let fill = if on { cyan().opacity(0.25) } else { control() };
    pad(ui, key, fill, true, f)
        .px(px(10.))
        .py(px(5.))
        .rounded(px(9.))
        .child(small(label).text_color(fg()).whitespace_nowrap())
}

pub fn notice(tone: Tone, message: impl Into<SharedString>) -> Div {
    let c: Hsla = match tone {
        Tone::Info => cyan(),
        Tone::Success => hex(0x7dffd8),
        Tone::Error => hex(0xff7a6b),
    };
    div()
        .w_full()
        .px(px(12.))
        .py(px(9.))
        .rounded(px(10.))
        .bg(c.opacity(0.13))
        .border_1()
        .border_color(c.opacity(0.45))
        .child(body(message))
}

pub fn labelled(label: impl Into<SharedString>, content: impl IntoElement) -> Div {
    col()
        .w_full()
        .gap(px(6.))
        .child(small(label))
        .child(content)
}

/// Fila de opciones excluyentes.
pub fn segmented(
    ui: &Ui,
    key: &'static str,
    options: Vec<String>,
    selected: usize,
    set: fn(&mut State, usize),
) -> Div {
    let mut out = row().w_full().flex_wrap().gap(px(6.));
    for (i, label) in options.into_iter().enumerate() {
        let on = i == selected;
        let fill = if on { cyan().opacity(0.22) } else { control() };
        out = out.child(
            pad(ui, format!("{key}/{i}"), fill, true, move |s| set(s, i))
                .px(px(12.))
                .py(px(7.))
                .rounded(px(9.))
                .border_1()
                .border_color(if on { cyan().opacity(0.8) } else { edge() })
                .child(small(label).text_color(if on { fg() } else { dim() })),
        );
    }
    out
}

pub fn brand() -> Div {
    let title = |v: &'static str, c| styled(24., 32., 700., c, v);
    row()
        .gap(px(10.))
        .items_center()
        .child(title("⬡", amber()))
        .child(title("HiveLearn", fg()))
}

/// Contenido de una tarjeta: columna con el aire de siempre.
pub fn card() -> Div {
    col().w_full().p(px(24.)).gap(px(14.))
}

/// Tarjeta sobre la escena. El contenido se desplaza si no cabe y el pie queda siempre a la vista.
/// En ventanas anchas va a la derecha y deja ver la colmena de la portada.
pub fn centred(
    s: &State,
    key: &'static str,
    width: f32,
    content: Div,
    footer: Option<Div>,
) -> AnyElement {
    let (w, h) = s.viewport;
    let side = (width + 112.).min(w);
    let x = if w >= 1100. { w - side } else { 0. };
    col()
        .absolute()
        .left(px(x))
        .top_0()
        .w(px(w - x))
        .h(px(h))
        .items_center()
        .justify_center()
        .child(
            glass()
                .w(px(width.min(w - 32.)))
                .max_h(px((h - 28.).max(200.)))
                .overflow_hidden()
                .child(
                    div()
                        .id(key)
                        .w_full()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(content),
                )
                .children(footer.map(|f| {
                    f.w_full()
                        .flex_shrink_0()
                        .px(px(24.))
                        .py(px(14.))
                        .border_t_1()
                        .border_color(edge())
                })),
        )
        .into_any_element()
}
