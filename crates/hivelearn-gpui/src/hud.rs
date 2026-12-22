//! Interfaz del juego: barra superior, fichas de celdas, panel de la celda, compuerta y avisos.

use crate::app::{State, Tone};
use crate::fields::area;
use crate::game::layout::{honey_of, CellKind};
use crate::game::world::CAMERA_MODES;
use crate::kit::*;
use crate::local::{bar, inference};
use crate::program::LevelKind;
use crate::screens::clock;
use gpui::{prelude::*, *};

const PANEL: f32 = 400.;
/// Alto que ocupa la barra superior con su margen.
const TOP: f32 = 90.;

pub fn view(ui: &mut Ui) -> Vec<AnyElement> {
    let mut out = vec![];
    out.extend(focus_tag(ui.s));
    out.extend(chips(ui));
    if let Some((tone, message)) = &ui.s.message {
        let w = (ui.s.viewport.0 - PANEL - 48.).clamp(240., 640.);
        out.push(
            glass()
                .absolute()
                .left(px(12.))
                .top(px(TOP))
                .w(px(w))
                .child(notice(*tone, message.clone()))
                .into_any_element(),
        );
    }
    let panel = match prepare_panel(ui) {
        Some(p) => Some(p),
        None => match gate_panel(ui) {
            Some(p) => Some(p),
            None => cell_panel(ui),
        },
    };
    out.extend(panel);
    out.extend(top_bar(ui));
    out
}

fn stat(label: String) -> Div {
    div()
        .px(px(10.))
        .py(px(5.))
        .rounded(px(9.))
        .bg(control())
        .child(small(label).text_color(fg()).whitespace_nowrap())
}

fn top_bar(ui: &mut Ui) -> Option<AnyElement> {
    let s = ui.s;
    let p = s.program.as_ref()?;
    let sound = match (s.game.muted, s.game.music) {
        (true, _) => "Silencio",
        (_, true) => "Sonido",
        _ => "Sin música",
    };
    let mut tools = row()
        .flex_shrink_0()
        .gap(px(8.))
        .items_center()
        .child(stat(format!("{} de miel", honey_of(p))))
        .child(stat(format!(
            "Nivel {}/{}",
            p.current_level + 1,
            p.levels.len()
        )))
        .child(stat(format!(
            "{}/{} logradas",
            p.level_progress.mastered, p.level_progress.total
        )))
        .child(toggle(
            ui,
            if s.game.overview {
                "Seguir mi isla"
            } else {
                "Vista general"
            },
            "hud/overview",
            s.game.overview,
            |s| s.game.overview = !s.game.overview,
        ))
        .child(toggle(
            ui,
            CAMERA_MODES[s.game.cam_mode as usize % 3],
            "hud/camera",
            false,
            |s| s.game.cycle_camera(),
        ))
        .child(toggle(
            ui,
            sound,
            "hud/sound",
            !s.game.muted,
            State::toggle_mute,
        ))
        .child(toggle(
            ui,
            if s.game.high_quality {
                "Calidad alta"
            } else {
                "Calidad baja"
            },
            "hud/quality",
            s.game.high_quality,
            |s| s.game.high_quality = !s.game.high_quality,
        ));
    if s.dashboard.user.is_none() {
        tools = tools.child(toggle(
            ui,
            "Modelo",
            "hud/model",
            false,
            State::open_settings,
        ));
    }
    tools = if s.confirm_close {
        tools
            .child(toggle(
                ui,
                "Sí, cerrar la sesión",
                "hud/close-yes",
                true,
                State::close,
            ))
            .child(toggle(ui, "Seguir", "hud/close-no", false, |s| {
                s.confirm_close = false
            }))
    } else {
        tools.child(toggle(
            ui,
            "Cerrar sesión",
            "hud/close",
            false,
            State::close,
        ))
    };
    let done = p.level_progress.mastered as f32 / (p.level_progress.total as f32).max(1.);
    Some(
        glass()
            .absolute()
            .left(px(12.))
            .top(px(12.))
            .w(px(s.viewport.0 - 24.))
            .overflow_hidden()
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(px(16.))
                    .px(px(16.))
                    .py(px(9.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(24.))
                            .text_color(amber())
                            .child("⬡"),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(h2(p.intent.topic.clone()).truncate())
                            .child(small(format!("Objetivo: {}", p.objective)).truncate()),
                    )
                    .child(tools),
            )
            // Avance del nivel: se llena de miel.
            .child(bar(done, amber()))
            .into_any_element(),
    )
}

/// Fichas de las celdas del nivel en curso: hacen lo mismo que hacer clic en el mapa.
fn chips(ui: &mut Ui) -> Option<AnyElement> {
    let s = ui.s;
    let (p, world) = (s.program.as_ref()?, s.game.world()?);
    let mut list = row().flex_wrap().gap(px(8.));
    for c in world
        .cells
        .iter()
        .filter(|c| c.level == p.current_level && c.real)
    {
        let on = s.game.selected.as_deref() == Some(c.id.as_str());
        let color = visual_color(c.visual);
        let title = match (c.kind == CellKind::Gate, c.level_kind == LevelKind::Final) {
            (true, true) => "La Reina".to_string(),
            (true, false) => "Compuerta".to_string(),
            _ => c.title.clone(),
        };
        let id = c.id.clone();
        let fill = if on {
            glass_fill().blend(&color.opacity(0.22))
        } else {
            glass_fill()
        };
        list = list.child(
            pad(ui, format!("chip/{}", c.id), fill, true, move |s| {
                s.select(Some(id.clone()))
            })
            .gap(px(8.))
            .items_center()
            .px(px(12.))
            .py(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(if on { color } else { edge() })
            .child(div().size(px(9.)).rounded_full().bg(color))
            .child(
                col().child(small(title).text_color(fg())).child(
                    small(c.visual.label())
                        .text_size(px(10.5))
                        .line_height(px(13.)),
                ),
            ),
        );
    }
    let help = "WASD: volar · Mayús: rápido · E: abrir · 1–4: elegir · Z/X o arrastrar: girar · rueda o +/−: zoom · C: cámara · B: color de tu abeja · M: sonido";
    let status = inference(ui).map(|d| {
        d.occlude()
            .p(px(8.))
            .rounded(px(10.))
            .bg(glass_fill())
            .max_w(px(520.))
    });
    Some(
        col()
            .absolute()
            .left(px(12.))
            .bottom(px(12.))
            .w(px(s.viewport.0 - 24. - PANEL - 12.))
            .gap(px(8.))
            .children(status)
            // Sobre fondo propio: la escena de detrás cambia de clara a oscura.
            .child(
                row().child(
                    small(help)
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .bg(glass_fill().opacity(0.6)),
                ),
            )
            .child(list)
            .into_any_element(),
    )
}

fn panel_frame(
    s: &State,
    key: impl Into<SharedString>,
    content: Div,
    footer: Option<Div>,
) -> AnyElement {
    glass()
        .absolute()
        .right(px(12.))
        .top(px(TOP))
        .w(px(PANEL))
        .max_h(px((s.viewport.1 - TOP - 12.).max(160.)))
        .overflow_hidden()
        .child(
            div()
                .id(key.into())
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .child(content.w_full().p(px(18.)).gap(px(12.))),
        )
        .children(footer.map(|f| {
            f.w_full()
                .flex_shrink_0()
                .px(px(18.))
                .py(px(12.))
                .border_t_1()
                .border_color(edge())
        }))
        .into_any_element()
}

fn cell_panel(ui: &mut Ui) -> Option<AnyElement> {
    let s = ui.s;
    let (p, cell) = (s.program.as_ref()?, s.selected_cell()?);
    let node = p.node(&cell.id)?;
    let progress = p.progress.get(&cell.id);
    let mastered = progress.is_some_and(|x| x.mastered);
    let attempts = progress.map_or(0, |x| x.attempts);
    let badge = match (mastered, attempts) {
        (true, _) => "Lograda".into(),
        (_, 0) => "Pendiente".into(),
        (_, n) => format!("{n} intento(s)"),
    };
    let color = visual_color(cell.visual);
    let explanation = s
        .material
        .get(&cell.id)
        .cloned()
        .unwrap_or_else(|| "Preparando la explicación…".into());
    let mut content = col()
        .child(
            row()
                .w_full()
                .justify_between()
                .items_start()
                .gap(px(10.))
                .child(h2(node.title.clone()).flex_1().min_w_0())
                .child(
                    small(badge)
                        .flex_shrink_0()
                        .px(px(9.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .bg(color.opacity(0.2))
                        .text_color(color),
                ),
        )
        .child(small(node.objective.clone()))
        .child(body(explanation))
        .child(div().w_full().h(px(1.)).bg(edge()))
        .child(strong(node.question.prompt.clone()));
    let locked = mastered || s.busy();
    for (i, option) in node.question.options.iter().enumerate() {
        let on = s.choice == Some(i);
        let fill = if on {
            control().blend(&cyan().opacity(0.2))
        } else {
            control()
        };
        let number = div()
            .flex()
            .flex_shrink_0()
            .size(px(24.))
            .rounded(px(7.))
            .items_center()
            .justify_center()
            .bg(if on { cyan() } else { edge() })
            .child(small((i + 1).to_string()).text_color(if on { ink() } else { fg() }));
        content = content.child(
            pad(ui, format!("option/{i}"), fill, !locked, move |s| {
                s.choose(i)
            })
            .w_full()
            .gap(px(10.))
            .items_center()
            .px(px(12.))
            .py(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(if on { cyan() } else { edge() })
            .child(number)
            .child(
                body(option.clone())
                    .flex_1()
                    .min_w_0()
                    .opacity(if locked && !on { 0.55 } else { 1. }),
            ),
        );
    }
    if !mastered {
        content = content.child(labelled(
            "Cuéntalo con tus palabras (opcional)",
            area(ui, "cell/open", &node.evidence, &s.open, |s| &mut s.open),
        ));
    }
    if s.provider.is_local() && !mastered {
        let label = if s.open.text.trim().is_empty() {
            "Pedir una pista"
        } else {
            "Revisar mi explicación"
        };
        content = content.child(button(
            ui,
            label,
            "cell/guide",
            false,
            !s.local.pending,
            State::guidance,
        ));
        if let Some((id, hint)) = &s.local.feedback {
            if id == &cell.id {
                content = content.child(notice(Tone::Info, hint.clone()))
            }
        }
    }
    // El resultado y «Comprobar» quedan fijos abajo: con una explicación larga no hay que buscarlos.
    let result = s.result.as_ref().map(|(correct, hint)| {
        if *correct {
            notice(Tone::Success, "¡Correcto! La celda se llenó de miel.")
        } else {
            let hint = hint.clone().unwrap_or_else(|| {
                "Todavía no. Revisa la explicación e inténtalo de nuevo.".into()
            });
            notice(Tone::Info, hint)
        }
    });
    let check = (!mastered).then(|| {
        let label = if s.answering {
            "Comprobando…"
        } else {
            "Comprobar"
        };
        let ready = s.choice.is_some() && !s.busy();
        button(ui, label, "cell/check", true, ready, State::submit_answer)
    });
    let footer = (result.is_some() || check.is_some())
        .then(|| col().gap(px(10.)).children(result).children(check));
    // La clave lleva la celda: al cambiar de una a otra el panel vuelve arriba.
    Some(panel_frame(
        s,
        format!("panel/cell/{}", cell.id),
        content,
        footer,
    ))
}

fn gate_panel(ui: &mut Ui) -> Option<AnyElement> {
    let s = ui.s;
    let (p, cell) = (s.program.as_ref()?, s.selected_cell()?);
    if cell.kind != CellKind::Gate {
        return None;
    }
    let last = cell.level_kind == LevelKind::Final;
    let current = cell.level == p.current_level;
    let ready = current && s.all_attempted();
    let lead = if !current {
        format!("{}.", cell.visual.label())
    } else if ready {
        "Ya probaste todas las celdas. Abre la compuerta y vemos cómo te fue.".into()
    } else {
        format!(
            "Responde las celdas del nivel para abrirla ({}/{}).",
            p.level_progress.attempted, p.level_progress.total
        )
    };
    let mut content = col()
        .child(h2(State::gate_title(cell.level_kind)))
        .child(body(lead).text_color(dim()));
    if s.gate_busy {
        content = content.child(
            small(format!(
                "Los agentes revisan tu nivel y adaptan el plan… {}",
                clock(s.waited())
            ))
            .text_color(amber()),
        );
    }
    if current {
        let label = match (s.gate_busy, last) {
            (true, _) => "Revisando…",
            (_, true) => "Terminar el programa",
            _ => "Abrir la compuerta",
        };
        content = content.child(button(
            ui,
            label,
            "gate/open",
            true,
            ready && !s.busy(),
            State::open_gate,
        ));
    }
    Some(panel_frame(s, "panel/gate", content, None))
}

fn prepare_panel(ui: &mut Ui) -> Option<AnyElement> {
    let s = ui.s;
    let level = s.program.as_ref()?.level()?;
    if !s.needs_content() {
        return None;
    }
    let mut content = col()
        .child(h2(level.title.clone()))
        .child(body("Estamos preparando este nivel a partir de cómo te fue.").text_color(dim()));
    if s.preparing {
        content = content.child(
            small(format!(
                "Los agentes lo están armando… {}",
                clock(s.waited())
            ))
            .text_color(amber()),
        );
    }
    let label = if s.preparing {
        "Preparando…"
    } else {
        "Preparar nivel"
    };
    let go = button(ui, label, "prepare/go", true, !s.busy(), State::prepare);
    Some(panel_frame(s, "panel/prepare", content.child(go), None))
}

/// Etiqueta flotante sobre la celda que la abeja tiene cerca y aún no está abierta.
fn focus_tag(s: &State) -> Option<AnyElement> {
    let id = s.game.focused.as_deref()?;
    if s.game.selected.as_deref() == Some(id) {
        return None;
    }
    let cell = s.game.world()?.cell(id)?;
    let (x, y) = s.game.screen_position(id, s.viewport)?;
    let name = if cell.kind == CellKind::Gate {
        State::gate_title(cell.level_kind).to_string()
    } else {
        cell.title.clone()
    };
    let key = small("E")
        .px(px(6.))
        .rounded(px(5.))
        .bg(amber())
        .text_color(ink());
    Some(
        col()
            .absolute()
            .left(px(x))
            .top(px(y - 92.))
            .w_0()
            .items_center()
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(8.))
                    .items_center()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(9.))
                    .bg(glass_fill())
                    .border_1()
                    .border_color(visual_color(cell.visual))
                    .child(key)
                    .child(small(name).text_color(fg()).whitespace_nowrap()),
            )
            .into_any_element(),
    )
}
