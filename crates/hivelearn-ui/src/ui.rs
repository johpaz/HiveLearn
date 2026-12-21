//! Interfaz de Rune sobre la escena: formulario de intención, espera, HUD del juego y pantalla final.

mod local;
use rune::tok::TextStyle;
use rune::{col, el, oklcha, row, text, text_input, Color, Cx, El, Key, ScrollSpec, TextEdit, Tx};

use crate::app::{Screen, State, Tone, ENERGY, MINUTES, PRIOR, STYLE};
use crate::config::PRESETS;
use crate::game::layout::{honey_of, CellKind, Visual};
use crate::program::LevelKind;
use crate::stage::{SCENE_MARK, SLOT_KEY};

const H1: TextStyle = TextStyle::new(24.0, 700.0);
const H2: TextStyle = TextStyle::new(16.0, 650.0);
const BODY: TextStyle = TextStyle::new(14.0, 400.0);
const STRONG: TextStyle = TextStyle::new(14.0, 600.0);
const SMALL: TextStyle = TextStyle::new(12.0, 500.0);

fn hex(s: &str) -> Color {
    rune::color::hex(s).unwrap_or(Color::WHITE)
}
fn fg() -> Color {
    hex("#eef4ff")
}
fn dim() -> Color {
    hex("#9fb0cc")
}
fn amber() -> Color {
    hex("#ffc933")
}
fn cyan() -> Color {
    hex("#22d3ee")
}
fn glass_fill() -> Color {
    oklcha(0.17, 0.035, 264.0, 0.86)
}
fn edge() -> Color {
    oklcha(0.72, 0.13, 220.0, 0.28)
}
fn control() -> Color {
    oklcha(0.27, 0.035, 264.0, 0.9)
}

fn visual_color(v: Visual) -> Color {
    hex(match v {
        Visual::Locked => "#52688a",
        Visual::Available => "#22d3ee",
        Visual::Tried => "#ff6a3d",
        Visual::Mastered => "#ffc933",
        Visual::Ready => "#7dffd8",
        Visual::Passed => "#ffd966",
        Visual::Hold => "#ff7a6b",
        Visual::Review => "#b99cff",
    })
}

/// Un elemento que se puede pulsar: cursor de mano, velo al pasar y al pulsar.
trait Tap {
    fn tap(self, f: impl Fn(&mut State) + 'static) -> Self;
}
impl Tap for El {
    fn tap(self, f: impl Fn(&mut State) + 'static) -> Self {
        self.cursor(rune::Cursor::Pointer)
            .hover(Color::WHITE.alpha(0.06))
            .press(Color::WHITE.alpha(0.12))
            .press_scale(0.98)
            .on_press(f)
    }
}

/// Panel de cristal oscuro. Absorbe las pulsaciones para que no lleguen a la escena de detrás.
fn glass() -> El {
    col()
        .radius(14.0)
        .fill(glass_fill())
        .border(1.0, edge())
        .on_press(|_: &mut State| {})
}

fn button(
    label: impl Into<String>,
    key: &'static str,
    primary: bool,
    enabled: bool,
    f: fn(&mut State),
) -> El {
    let fill = if primary {
        amber().alpha(if enabled { 1.0 } else { 0.35 })
    } else {
        control()
    };
    let ink = if primary {
        hex("#1a1300")
    } else {
        fg().alpha(if enabled { 1.0 } else { 0.5 })
    };
    let b = row()
        .key(key)
        .px(16.0)
        .py(9.0)
        .radius(10.0)
        .fill(fill)
        .center()
        .child(text(label.into()).font(STRONG).color(ink));
    if enabled {
        b.tap(f)
    } else {
        b
    }
}

fn notice(tone: Tone, message: &str) -> El {
    let c = match tone {
        Tone::Info => cyan(),
        Tone::Success => hex("#7dffd8"),
        Tone::Error => hex("#ff7a6b"),
    };
    row()
        .w_full()
        .px(12.0)
        .py(9.0)
        .radius(10.0)
        .fill(c.alpha(0.13))
        .border(1.0, c.alpha(0.45))
        .child(
            text(message.to_string())
                .font(BODY)
                .color(fg())
                .wrap()
                .grow(1.0),
        )
}

fn field(
    edit: &TextEdit,
    key: &'static str,
    hint: &'static str,
    pick: fn(&mut State) -> &mut TextEdit,
    submit: fn(&mut State, &mut Tx),
) -> El {
    row()
        .w_full()
        .px(12.0)
        .py(8.0)
        .radius(10.0)
        .fill(control())
        .border(1.0, edge())
        .child(
            text_input(edit, BODY.lh(22.0))
                .key(key)
                .single_line()
                .grow(1.0)
                .color(fg())
                .placeholder(hint, dim())
                .on_edit(pick)
                .on_submit(submit),
        )
}

fn labelled(label: &str, body: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(label.to_string()).font(SMALL).color(dim()))
        .child(body)
}

/// Fila de opciones excluyentes (lo que en la web es un desplegable).
fn segmented(
    key: &'static str,
    options: Vec<String>,
    selected: usize,
    set: fn(&mut State, usize),
) -> El {
    options
        .into_iter()
        .enumerate()
        .fold(row().w_full().gap(6.0).wrap(), |r, (i, label)| {
            let on = i == selected;
            r.child(
                row()
                    .key(format!("{key}/{i}"))
                    .px(12.0)
                    .py(7.0)
                    .radius(9.0)
                    .fill(if on { cyan().alpha(0.22) } else { control() })
                    .border(1.0, if on { cyan().alpha(0.8) } else { edge() })
                    .child(text(label).font(SMALL).color(if on { fg() } else { dim() }))
                    .tap(move |s| set(s, i)),
            )
        })
}

/// Una tarjeta centrada sobre la escena.
fn centred(s: &State, width: f32, card: El) -> El {
    // En ventanas anchas la tarjeta va a la derecha y deja a la vista la colmena de la portada.
    let side = (width + 112.0).min(s.viewport.0);
    let x = if s.viewport.0 >= 1100.0 {
        s.viewport.0 - side
    } else {
        0.0
    };
    col()
        .absolute(x, 0.0)
        .w(s.viewport.0 - x)
        .h(s.viewport.1)
        .center()
        .child(
            card.w(width.min(s.viewport.0 - 32.0))
                .padding(24.0)
                .gap(14.0),
        )
}

fn brand() -> El {
    row()
        .gap(10.0)
        .center_y()
        .child(text("⬡").font(H1).color(amber()))
        .child(text("HiveLearn").font(H1).color(fg()))
}

fn institution(s: &State) -> El {
    use hivelearn_storage::school::{Command, Role};
    let d = &s.dashboard;
    let mut body = glass().child(brand());
    if !d.institution.is_empty() {
        body = body.child(text(d.institution.clone()).font(H2).color(fg()))
    }
    let submit = |s: &mut State, _: &mut Tx| s.school_submit();
    let extra = |label: &str, hint: &'static str| {
        labelled(
            label,
            field(
                &s.school_value,
                "school/value",
                hint,
                |s| &mut s.school_value,
                |_, _| {},
            ),
        )
    };
    if d.user.is_none() && d.institution.is_empty() {
        body = body
            .child(
                text("Crear la institución y su administrador")
                    .font(H2)
                    .color(fg()),
            )
            .child(extra("Institución", "Nombre del centro"));
    }
    if let Some(u) = &d.user {
        let role = match u.role {
            Role::Admin => "Administrador",
            Role::Teacher => "Docente",
            Role::Student => "Estudiante",
        };
        body = body.child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(
                    text(format!("{} · {role}", u.name))
                        .font(STRONG)
                        .color(amber())
                        .grow(1.0),
                )
                .child(button(
                    "Salir",
                    "school/out",
                    false,
                    !s.pending_school,
                    |s| s.school(Command::Logout),
                )),
        );
        if u.role == Role::Admin {
            body = body.child(button(
                "Configurar modelo",
                "school/models",
                false,
                !s.pending_school,
                |s| s.screen = Screen::Settings,
            ));
        }
        if u.role == Role::Student {
            body = body.child(button(
                "Estudiar",
                "school/go",
                true,
                !s.pending_school,
                |s| s.study(String::new()),
            ));
        }
    }
    if d.user.as_ref().is_none_or(|u| u.role != Role::Student) {
        let label = match d.user.as_ref().map(|u| u.role) {
            Some(Role::Admin) => "Crear docente",
            Some(_) => "Crear alumno",
            None if d.institution.is_empty() => "Configurar",
            None => "Entrar",
        };
        body = body
            .child(labelled(
                "Usuario",
                field(
                    &s.account,
                    "school/name",
                    "Usuario",
                    |s| &mut s.account,
                    submit,
                ),
            ))
            .child(labelled(
                "Contraseña",
                field(
                    &s.password,
                    "school/password",
                    "Mínimo 10 caracteres",
                    |s| &mut s.password,
                    submit,
                ),
            ))
            .child(button(
                label,
                "school/submit",
                true,
                !s.pending_school,
                State::school_submit,
            ));
    }
    if d.user.as_ref().is_some_and(|u| u.role == Role::Teacher) {
        body = body
            .child(extra(
                "Tema del grupo o archivo de alumnos",
                "Tema o ruta de Excel (usuario y contraseña)",
            ))
            .child(
                row()
                    .gap(10.)
                    .child(button(
                        "Asignar tema",
                        "school/course",
                        false,
                        !s.pending_school,
                        |s| s.school(Command::Course(s.school_value.text.clone())),
                    ))
                    .child(button(
                        "Revisar Excel",
                        "school/xls",
                        false,
                        !s.pending_school,
                        |s| s.school(Command::Preview(s.school_value.text.clone())),
                    )),
            );
        if !d.preview.is_empty() {
            body = body
                .child(text(d.preview.join(", ")).font(SMALL).color(fg()).wrap())
                .child(button(
                    format!("Importar {} alumnos", d.preview.len()),
                    "school/import",
                    true,
                    !s.pending_school,
                    |s| s.school(Command::Import),
                ));
        }
    }
    if let Some(e) = &s.form_error {
        body = body.child(notice(Tone::Error, e))
    }
    if s.pending_school {
        body = body.child(text("Procesando…").font(BODY).color(amber()))
    }
    if !d.users.is_empty() {
        body = body.child(
            text(format!(
                "Usuarios · {}",
                d.users
                    .iter()
                    .map(|u| u.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
            .font(BODY)
            .color(fg())
            .wrap(),
        )
    }
    for (i, topic) in d.courses.iter().enumerate() {
        let title = topic.clone();
        let mut item = row()
            .key(format!("school/topic/{i}"))
            .padding(10.)
            .fill(control())
            .child(text(title.clone()).font(BODY).color(cyan()).wrap());
        if d.user.as_ref().is_some_and(|u| u.role == Role::Student) {
            item = item.tap(move |s| s.study(title.clone()))
        }
        body = body.child(item);
    }
    for (i, r) in d.reports.iter().enumerate() {
        body = body.child(
            text(format!(
                "{} · {} · {}/{} logradas · {} · {}",
                r.student,
                r.topic,
                r.mastered,
                r.total,
                r.score.map_or("Sin nota".into(), |v| format!("{v:.0}%")),
                r.review
            ))
            .font(BODY)
            .color(fg())
            .wrap(),
        );
        if d.user.as_ref().is_some_and(|u| u.role == Role::Teacher) {
            let mut actions = row().gap(12.);
            for (label, ok) in [("Aprobar", true), ("Reforzar", false)] {
                let cmd = Command::Review(r.student.clone(), r.program.clone(), ok);
                actions = actions.child(
                    row()
                        .key(format!("school/review/{i}/{ok}"))
                        .padding(8.)
                        .fill(control())
                        .child(text(label).font(STRONG).color(cyan()))
                        .tap(move |s| s.school(cmd.clone())),
                );
            }
            body = body.child(actions);
        }
    }
    centred(
        s,
        610.,
        body.max_h((s.viewport.1 - 32.).max(200.))
            .scroll(ScrollSpec {
                stick_bottom: false,
            }),
    )
}

fn boot(s: &State) -> El {
    let card = glass().child(brand());
    centred(
        s,
        520.0,
        match &s.boot_error {
            Some(e) => card.child(notice(Tone::Error, e)).child(
                text("Cierra la app, revisa la carpeta de datos y vuelve a abrirla.")
                    .font(BODY)
                    .color(dim())
                    .wrap(),
            ),
            None => card.child(text("Abriendo HiveLearn…").font(BODY).color(dim())),
        },
    )
}

/// Elegir proveedor, modelo y clave: sin esto los agentes no pueden armar el programa.
fn settings(s: &State) -> El {
    if s.local.catalog {
        return local::catalog(s);
    }
    let submit = |s: &mut State, _: &mut Tx| s.save_settings();
    let preset = s.provider.preset();
    let needs_key = preset.is_none_or(|i| PRESETS[i].needs_key);
    let mut card = glass()
        .child(brand())
        .child(text("Modelo de los agentes").font(H2).color(fg()))
        .child(text("Los agentes de HiveLearn arman y adaptan tu programa con un modelo de lenguaje. Elige el proveedor, el modelo y tu clave; se guardan solo en este equipo.").font(BODY).color(dim()).wrap());
    card = card.child(button(
        "IA local · administrar modelos",
        "settings/local",
        false,
        !s.saving,
        |s| {
            s.local.catalog = true;
            s.settings_error = None;
        },
    ));
    if !s.hive.is_empty() {
        card = card.child(labelled(
            "Ya configurados en tu Hive (con su clave)",
            segmented(
                "settings/hive",
                s.hive.iter().map(|h| h.name.clone()).collect(),
                s.hive_pick.unwrap_or(usize::MAX),
                State::pick_hive,
            ),
        ));
        if let Some(source) = s.hive_pick.and_then(|i| s.hive.get(i)) {
            let current = source.models.iter().position(|(id, _)| {
                source
                    .with_model(Some(id))
                    .is_some_and(|p| p.model == s.model.text.trim())
            });
            card = card.child(labelled(
                "Modelos de ese proveedor",
                segmented(
                    "settings/hive-model",
                    source
                        .models
                        .iter()
                        .take(10)
                        .map(|(id, _)| id.clone())
                        .collect(),
                    current.unwrap_or(usize::MAX),
                    State::pick_hive_model,
                ),
            ));
        }
    }
    card = card
        .child(labelled(
            if s.hive.is_empty() {
                "Proveedor"
            } else {
                "O elige otro proveedor"
            },
            segmented(
                "settings/preset",
                PRESETS.iter().map(|p| p.name.to_string()).collect(),
                if s.hive_pick.is_some() {
                    usize::MAX
                } else {
                    preset.unwrap_or(usize::MAX)
                },
                State::pick_preset,
            ),
        ))
        .child(labelled(
            "Dirección",
            field(
                &s.url,
                "settings/url",
                "https://…/v1",
                |s| &mut s.url,
                submit,
            ),
        ))
        .child(labelled(
            "Modelo",
            field(
                &s.model,
                "settings/model",
                "El nombre del modelo, tal como lo llama el proveedor",
                |s| &mut s.model,
                submit,
            ),
        ));
    card = card.child(labelled(
        "Modelos opcionales por agente",
        col()
            .gap(6.0)
            .w_full()
            .child(field(
                &s.overrides[0],
                "settings/architect",
                "Arquitecto · modelo predeterminado",
                |s| &mut s.overrides[0],
                submit,
            ))
            .child(field(
                &s.overrides[1],
                "settings/adapter",
                "Adaptador · modelo predeterminado",
                |s| &mut s.overrides[1],
                submit,
            ))
            .child(field(
                &s.overrides[2],
                "settings/tutor",
                "Tutor · modelo predeterminado",
                |s| &mut s.overrides[2],
                submit,
            )),
    ));
    if needs_key {
        card = card.child(labelled(
            "Clave de API",
            field(&s.key, "settings/key", "Tu clave", |s| &mut s.key, submit),
        ));
    }
    card = card.child(row().key("settings/structured").gap(10.0).center_y()
        .child(el().size(18.0, 18.0).radius(5.0).fill(if s.provider.structured { cyan() } else { control() }).border(1.0, edge()))
        .child(text("Pedir la respuesta con esquema JSON (desactívalo si tu modelo local no lo admite)").font(SMALL).color(dim()).wrap().grow(1.0))
        .tap(|s| s.provider.structured = !s.provider.structured));
    if let Some(e) = &s.settings_error {
        card = card.child(notice(Tone::Error, e));
    }
    let mut actions = row().w_full().gap(10.0).child(
        button(
            if s.saving { "Guardando…" } else { "Guardar" },
            "settings/save",
            true,
            !s.saving,
            State::save_settings,
        )
        .grow(1.0),
    );
    if s.provider.ready() {
        actions = actions.child(button(
            "Volver",
            "settings/back",
            false,
            !s.saving,
            State::cancel_settings,
        ));
    }
    centred(
        s,
        640.0,
        card.max_h((s.viewport.1 - 32.).max(200.))
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(actions),
    )
}

fn intent(s: &State) -> El {
    if s.show_history {
        let mut card =
            glass()
                .child(brand())
                .child(button("Volver", "history/back", false, true, |s| {
                    s.show_history = false
                }));
        for p in &s.history {
            let count = p.progress.values().filter(|n| n.mastered).count();
            card = card.child(
                text(format!(
                    "{} · {} celdas logradas · {}",
                    p.intent.topic,
                    count,
                    p.final_score
                        .map_or("Sin nota".into(), |n| format!("{n:.0}%"))
                ))
                .font(BODY)
                .color(fg())
                .wrap(),
            );
        }
        return centred(
            s,
            560.,
            card.max_h((s.viewport.1 - 32.).max(200.))
                .scroll(ScrollSpec {
                    stick_bottom: false,
                }),
        );
    }
    let submit = |s: &mut State, _: &mut Tx| s.submit_intent();
    let mut card = glass()
        .child(brand())
        .child(text("¿Qué quieres aprender hoy?").font(H2).color(fg()))
        .child(text("Cuéntanos qué buscas y cuánto tiempo tienes. Con eso los agentes arman un programa solo para ti, que se ajusta según cómo te vaya.").font(BODY).color(dim()).wrap())
        .child(labelled("Tema", field(&s.topic, "intent/topic", "Por ejemplo: tablas dinámicas en Excel", |s| &mut s.topic, submit)))
        .child(labelled("¿Para qué lo quieres?", field(&s.goal, "intent/goal", "Por ejemplo: armar el reporte semanal de ventas", |s| &mut s.goal, submit)))
        .child(labelled("Tiempo que tienes hoy", segmented("intent/minutes", MINUTES.iter().map(|m| format!("{m} min")).collect(), s.minutes, |s, i| s.minutes = i)))
        .child(labelled("Tu energía hoy", segmented("intent/energy", ENERGY.iter().map(|e| e.1.to_string()).collect(), s.energy, |s, i| s.energy = i)))
        .child(labelled("¿Qué tanto sabes ya?", segmented("intent/prior", PRIOR.iter().map(|e| e.1.to_string()).collect(), s.prior, |s, i| s.prior = i)))
        .child(labelled("Cómo prefieres aprender", segmented("intent/style", STYLE.iter().map(|e| e.1.to_string()).collect(), s.style, |s, i| s.style = i)))
        .child(labelled("Tu abeja: nombre y color", col().w_full().gap(8.0)
            .child(field(&s.player, "intent/player", "Tu nombre (opcional)", |s| &mut s.player, submit))
            .child(segmented("intent/avatar", crate::game::world::AVATAR_COLORS.iter().map(|c| c.0.to_string()).collect(), s.avatar_color, |s, i| s.pick_avatar(i)))));
    if let Some(e) = &s.form_error {
        card = card.child(notice(Tone::Error, e));
    }
    if s.provider.is_local() {
        if s.local.reference.is_some() {
            card = card.child(button(
                "Investigación adjunta · quitar",
                "intent/clear-report",
                false,
                true,
                |s| s.local.reference = None,
            ))
        }
        card = card.child(button(
            "Biblioteca e investigación",
            "intent/library",
            false,
            true,
            State::open_library,
        ))
    }
    if !s.history.is_empty() {
        card = card.child(button(
            format!("Historial ({})", s.history.len()),
            "intent/history",
            false,
            true,
            |s| s.show_history = true,
        ))
    }
    centred(
        s,
        560.0,
        card.max_h((s.viewport.1 - 24.).max(200.))
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .child(
                        button(
                            "Crear mi programa",
                            "intent/go",
                            true,
                            true,
                            State::submit_intent,
                        )
                        .grow(1.0),
                    )
                    .child(if s.dashboard.user.is_none() {
                        button(
                            format!("Modelo: {}", s.provider.model),
                            "intent/model",
                            false,
                            true,
                            State::open_settings,
                        )
                    } else {
                        text("Modelo institucional").font(SMALL).color(dim())
                    }),
            ),
    )
}

fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn generating(s: &State) -> El {
    centred(s, 520.0, glass()
        .child(brand())
        .child(text("Diseñando tu programa…").font(H2).color(fg()))
        .child(text(format!("Los agentes están armando tus niveles para «{}». Puede tardar de unos segundos a varios minutos según el modelo.", s.topic.text.trim())).font(BODY).color(dim()).wrap())
        .child(text(format!("Tiempo: {}", clock(s.waited()))).key("generating/clock").font(STRONG).color(amber())))
}

fn closed(s: &State) -> El {
    let Some(p) = &s.program else { return el() };
    let summary = if p.close_reason.as_deref() == Some("completed") {
        format!(
            "Completaste «{}» con {} puntos.",
            p.intent.topic,
            p.final_score.unwrap_or(0.0).round() as i64
        )
    } else {
        "Sesión cerrada.".to_string()
    };
    centred(
        s,
        520.0,
        glass()
            .child(brand())
            .child(text("Programa terminado").font(H2).color(fg()))
            .child(notice(Tone::Success, &summary))
            .child(
                text(format!("Miel reunida: {}", honey_of(p)))
                    .font(BODY)
                    .color(dim()),
            )
            .child(button(
                "Crear un programa nuevo",
                "closed/new",
                true,
                true,
                State::restart,
            )),
    )
}

// ── HUD del juego ────────────────────────────────────────────────────────────────────────────────

fn stat(label: String) -> El {
    row()
        .px(10.0)
        .py(5.0)
        .radius(9.0)
        .fill(control())
        .child(text(label).font(SMALL).color(fg()))
}

/// Recorta a `max` caracteres con puntos suspensivos: Rune no corta el texto de una línea que no cabe.
fn clip(value: &str, max: usize) -> String {
    if value.chars().count() <= max.max(4) {
        return value.to_string();
    }
    let cut: String = value.chars().take(max.max(4) - 1).collect();
    format!("{}…", cut.trim_end())
}

fn top_bar(s: &State) -> El {
    let Some(p) = &s.program else { return el() };
    let toggle = |label: &'static str, key: &'static str, on: bool, f: fn(&mut State)| {
        row()
            .key(key)
            .px(10.0)
            .py(5.0)
            .radius(9.0)
            .fill(if on { cyan().alpha(0.25) } else { control() })
            .child(text(label).font(SMALL).color(fg()))
            .tap(f)
    };
    let close = if s.confirm_close {
        row()
            .gap(6.0)
            .child(toggle(
                "Sí, cerrar la sesión",
                "hud/close-yes",
                true,
                State::close,
            ))
            .child(toggle("Seguir", "hud/close-no", false, |s| {
                s.confirm_close = false
            }))
    } else {
        row().child(toggle("Cerrar sesión", "hud/close", false, State::close))
    };
    // Ancho libre para el tema y el objetivo: la ventana menos los botones de la derecha.
    let room = (s.viewport.0 - if s.confirm_close { 1010.0 } else { 910.0 }).max(120.0);
    glass()
        .absolute(12.0, 12.0)
        .w(s.viewport.0 - 24.0)
        .px(16.0)
        .py(10.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(16.0)
                .child(
                    row()
                        .gap(12.0)
                        .center_y()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text("⬡").font(H1).color(amber()))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .child(
                                    text(clip(&p.intent.topic, (room / 10.5) as usize))
                                        .key("hud/topic")
                                        .font(H2)
                                        .color(fg()),
                                )
                                .child(
                                    text(clip(
                                        &format!("Objetivo: {}", p.objective),
                                        (room / 6.6) as usize,
                                    ))
                                    .font(SMALL)
                                    .color(dim()),
                                ),
                        ),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(stat(format!("{} de miel", honey_of(p))).key("hud/honey"))
                        .child(
                            stat(format!("Nivel {}/{}", p.current_level + 1, p.levels.len()))
                                .key("hud/level"),
                        )
                        .child(stat(format!(
                            "{}/{} logradas",
                            p.level_progress.mastered, p.level_progress.total
                        )))
                        .child(toggle(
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
                            crate::game::world::CAMERA_MODES[s.game.cam_mode as usize % 3],
                            "hud/camera",
                            false,
                            |s| s.game.cycle_camera(),
                        ))
                        .child(toggle(
                            if s.game.muted {
                                "Silencio"
                            } else if s.game.music {
                                "Sonido"
                            } else {
                                "Sin música"
                            },
                            "hud/sound",
                            !s.game.muted,
                            State::toggle_mute,
                        ))
                        .child(toggle(
                            if s.game.high_quality {
                                "Calidad alta"
                            } else {
                                "Calidad baja"
                            },
                            "hud/quality",
                            s.game.high_quality,
                            |s| s.game.high_quality = !s.game.high_quality,
                        ))
                        .child(if s.dashboard.user.is_none() {
                            toggle("Modelo", "hud/model", false, State::open_settings)
                        } else {
                            row()
                        })
                        .child(close),
                ),
        )
}

/// Fichas de las celdas del nivel en curso: hacen lo mismo que hacer clic en el mapa.
fn chips(s: &State) -> El {
    let (Some(p), Some(world)) = (&s.program, s.game.world()) else {
        return el();
    };
    let mut bar = row().gap(8.0).wrap();
    for c in world
        .cells
        .iter()
        .filter(|c| c.level == p.current_level && c.real)
    {
        let on = s.game.selected.as_deref() == Some(c.id.as_str());
        let title = if c.kind == CellKind::Gate {
            if c.level_kind == LevelKind::Final {
                "La Reina".to_string()
            } else {
                "Compuerta".to_string()
            }
        } else {
            c.title.clone()
        };
        let id = c.id.clone();
        bar = bar.child(
            row()
                .key(format!("chip/{}", c.id))
                .gap(8.0)
                .center_y()
                .px(12.0)
                .py(7.0)
                .radius(10.0)
                .fill(if on {
                    visual_color(c.visual).alpha(0.22)
                } else {
                    glass_fill()
                })
                .border(1.0, if on { visual_color(c.visual) } else { edge() })
                .child(el().size(9.0, 9.0).radius(5.0).fill(visual_color(c.visual)))
                .child(
                    col().child(text(title).font(SMALL).color(fg())).child(
                        text(c.visual.label())
                            .font(TextStyle::new(10.5, 500.0))
                            .color(dim()),
                    ),
                )
                .tap(move |s| s.select(Some(id.clone()))),
        );
    }
    let help = text("WASD: volar · Mayús: rápido · E: abrir · 1–4: elegir · Z/X o arrastrar: girar · rueda o +/−: zoom · C: cámara · B: color de tu abeja · M: sonido").font(SMALL).color(dim());
    col()
        .absolute(12.0, s.viewport.1 - 12.0 - 86.0)
        .w(s.viewport.0 - 24.0 - PANEL - 12.0)
        .h(86.0)
        .justify_end()
        .gap(8.0)
        .child(help)
        .child(bar)
}

const PANEL: f32 = 400.0;

fn panel_frame(s: &State, key: &'static str, body: El) -> El {
    let h = (s.viewport.1 - 86.0 - 12.0).max(160.0);
    glass()
        .key(key)
        .absolute(s.viewport.0 - PANEL - 12.0, 86.0)
        .w(PANEL)
        .max_h(h)
        .child(
            body.w_full()
                .max_h(h - 2.0)
                .min_h(0.0)
                .padding(18.0)
                .gap(12.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                }),
        )
}

fn cell_panel(s: &State) -> Option<El> {
    let (p, cell) = (s.program.as_ref()?, s.selected_cell()?);
    let node = p.node(&cell.id)?;
    let progress = p.progress.get(&cell.id);
    let mastered = progress.is_some_and(|x| x.mastered);
    let attempts = progress.map_or(0, |x| x.attempts);
    let badge = if mastered {
        "Lograda".to_string()
    } else if attempts > 0 {
        format!("{attempts} intento(s)")
    } else {
        "Pendiente".to_string()
    };
    let mut body = col()
        .child(
            row()
                .w_full()
                .justify_between()
                .gap(10.0)
                .child(
                    text(node.title.clone())
                        .key("cell/title")
                        .font(H2)
                        .color(fg())
                        .wrap()
                        .grow(1.0),
                )
                .child(
                    row()
                        .px(9.0)
                        .py(4.0)
                        .radius(8.0)
                        .fill(visual_color(cell.visual).alpha(0.2))
                        .child(text(badge).font(SMALL).color(visual_color(cell.visual))),
                ),
        )
        .child(text(node.objective.clone()).font(SMALL).color(dim()).wrap())
        .child(
            text(
                s.material
                    .get(&cell.id)
                    .cloned()
                    .unwrap_or_else(|| "Preparando la explicación…".into()),
            )
            .key("cell/explain")
            .font(BODY.lh(21.0))
            .color(fg())
            .wrap(),
        )
        .child(el().w_full().h(1.0).fill(edge()))
        .child(
            text(node.question.prompt.clone())
                .font(STRONG)
                .color(fg())
                .wrap(),
        );
    let locked = mastered || s.busy();
    for (i, option) in node.question.options.iter().enumerate() {
        let on = s.choice == Some(i);
        let pad = row()
            .key(format!("option/{i}"))
            .w_full()
            .gap(10.0)
            .center_y()
            .px(12.0)
            .py(10.0)
            .radius(10.0)
            .fill(if on { cyan().alpha(0.2) } else { control() })
            .border(1.0, if on { cyan() } else { edge() })
            .child(
                row()
                    .size(24.0, 24.0)
                    .radius(7.0)
                    .fill(if on { cyan() } else { edge() })
                    .center()
                    .child(text((i + 1).to_string()).font(SMALL).color(if on {
                        hex("#04222a")
                    } else {
                        fg()
                    })),
            )
            .child(
                text(option.clone())
                    .font(BODY)
                    .color(fg().alpha(if locked && !on { 0.55 } else { 1.0 }))
                    .wrap()
                    .grow(1.0),
            );
        body = body.child(if locked {
            pad
        } else {
            pad.tap(move |s| s.choose(i))
        });
    }
    if !mastered {
        body = body.child(labelled(
            "Cuéntalo con tus palabras (opcional)",
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .radius(10.0)
                .fill(control())
                .border(1.0, edge())
                .child(
                    text_input(&s.open, BODY.lh(21.0))
                        .key("cell/open")
                        .grow(1.0)
                        .min_h(42.0)
                        .color(fg())
                        .placeholder(node.evidence.clone(), dim())
                        .on_edit(|s: &mut State| &mut s.open)
                        // Esc devuelve el teclado al juego (si no, WASD seguiría escribiendo aquí).
                        .on_input_key(|s: &mut State, ev: &rune::KeyEvent, _| {
                            let escape = ev.key == Key::Escape;
                            if escape {
                                s.open.focused = false;
                            }
                            escape
                        }),
                ),
        ));
    }
    if s.provider.is_local() && !mastered {
        body = body.child(button(
            if s.open.text.trim().is_empty() {
                "Pedir una pista"
            } else {
                "Revisar mi explicación"
            },
            "cell/guide",
            false,
            !s.local.pending,
            State::guidance,
        ));
        if let Some((id, hint)) = &s.local.feedback {
            if id == &cell.id {
                body = body.child(notice(Tone::Info, hint))
            }
        }
    }
    if let Some((correct, hint)) = &s.result {
        body = body.child(if *correct {
            notice(Tone::Success, "¡Correcto! La celda se llenó de miel.")
        } else {
            notice(
                Tone::Info,
                hint.as_deref()
                    .unwrap_or("Todavía no. Revisa la explicación e inténtalo de nuevo."),
            )
        });
    }
    if !mastered {
        body = body.child(button(
            if s.answering {
                "Comprobando…"
            } else {
                "Comprobar"
            },
            "cell/check",
            true,
            s.choice.is_some() && !s.busy(),
            State::submit_answer,
        ));
    }
    Some(panel_frame(s, "panel/cell", body))
}

fn gate_panel(s: &State) -> Option<El> {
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
        "Ya probaste todas las celdas. Abre la compuerta y vemos cómo te fue.".to_string()
    } else {
        format!(
            "Responde las celdas del nivel para abrirla ({}/{}).",
            p.level_progress.attempted, p.level_progress.total
        )
    };
    let mut body = col()
        .child(
            text(State::gate_title(cell.level_kind))
                .key("gate/title")
                .font(H2)
                .color(fg()),
        )
        .child(text(lead).font(BODY).color(dim()).wrap());
    if s.gate_busy {
        body = body.child(
            text(format!(
                "Los agentes revisan tu nivel y adaptan el plan… {}",
                clock(s.waited())
            ))
            .font(SMALL)
            .color(amber())
            .wrap(),
        );
    }
    if current {
        let label = if s.gate_busy {
            "Revisando…"
        } else if last {
            "Terminar el programa"
        } else {
            "Abrir la compuerta"
        };
        body = body.child(button(
            label,
            "gate/open",
            true,
            ready && !s.busy(),
            State::open_gate,
        ));
    }
    Some(panel_frame(s, "panel/gate", body))
}

fn prepare_panel(s: &State) -> Option<El> {
    let level = s.program.as_ref()?.level()?;
    if !s.needs_content() {
        return None;
    }
    let mut body = col()
        .child(text(level.title.clone()).font(H2).color(fg()).wrap())
        .child(
            text("Estamos preparando este nivel a partir de cómo te fue.")
                .font(BODY)
                .color(dim())
                .wrap(),
        );
    if s.preparing {
        body = body.child(
            text(format!(
                "Los agentes lo están armando… {}",
                clock(s.waited())
            ))
            .font(SMALL)
            .color(amber()),
        );
    }
    Some(panel_frame(
        s,
        "panel/prepare",
        body.child(button(
            if s.preparing {
                "Preparando…"
            } else {
                "Preparar nivel"
            },
            "prepare/go",
            true,
            !s.busy(),
            State::prepare,
        )),
    ))
}

/// Etiqueta flotante sobre la celda que la abeja tiene cerca y aún no está abierta.
fn focus_tag(s: &State) -> Option<El> {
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
    Some(
        col().absolute(x, y - 92.0).w(0.0).items_center().child(
            row()
                .key("hud/focus")
                .gap(8.0)
                .center_y()
                .px(10.0)
                .py(6.0)
                .radius(9.0)
                .fill(glass_fill())
                .border(1.0, visual_color(cell.visual))
                .child(
                    row()
                        .px(6.0)
                        .py(1.0)
                        .radius(5.0)
                        .fill(amber())
                        .child(text("E").font(SMALL).color(hex("#1a1300"))),
                )
                .child(text(name).font(SMALL).color(fg())),
        ),
    )
}

fn hud(s: &State) -> Vec<El> {
    let mut out = vec![top_bar(s), chips(s)];
    out.extend(focus_tag(s));
    if let Some((tone, message)) = &s.message {
        let w = (s.viewport.0 - PANEL - 48.0).clamp(240.0, 640.0);
        out.push(
            col()
                .key("hud/message")
                .absolute(12.0, 86.0)
                .w(w)
                .child(glass().w_full().child(notice(*tone, message))),
        );
    }
    out.extend(
        prepare_panel(s)
            .or_else(|| gate_panel(s))
            .or_else(|| cell_panel(s)),
    );
    out
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let mut overlay = match s.screen {
        Screen::Library => vec![local::library(s)],
        Screen::Welcome => vec![centred(
            s,
            480.,
            glass()
                .child(brand())
                .child(text("¿Cómo quieres aprender?").font(H2).color(fg()))
                .child(button(
                    "Mi espacio personal",
                    "welcome/personal",
                    true,
                    true,
                    |s| {
                        s.screen = Screen::Boot;
                        s.jobs.push(crate::app::Job::Start(false))
                    },
                ))
                .child(button(
                    "Mi institución",
                    "welcome/school",
                    false,
                    true,
                    |s| {
                        s.screen = Screen::Boot;
                        s.jobs.push(crate::app::Job::Start(true))
                    },
                )),
        )],
        Screen::School => vec![institution(s)],
        Screen::Boot => vec![boot(s)],
        Screen::Settings => vec![settings(s)],
        Screen::Intent => vec![intent(s)],
        Screen::Generating => vec![generating(s)],
        Screen::Game => hud(s),
        Screen::Closed => vec![closed(s)],
    };
    if matches!(s.screen, Screen::Game | Screen::Generating) {
        if let Some(status) = &s.local.runtime {
            overlay.push(
                row()
                    .absolute(18., (s.viewport.1 - 66.).max(0.))
                    .gap(10.)
                    .padding(8.)
                    .radius(10.)
                    .fill(glass_fill())
                    .center_y()
                    .child(text(status.clone()).font(SMALL).color(fg()))
                    .child(button("Cancelar", "inference/cancel", false, true, |_| {
                        hivelearn_inference::cancel()
                    })),
            )
        }
    }
    let slot = overlay
        .into_iter()
        .fold(rune::effect(SCENE_MARK), |slot, e| slot.child(e))
        .key(SLOT_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // Un clic (arrastre sin recorrido) elige la celda de debajo o manda a la abeja a ese punto del suelo.
        .on_drag(|s: &mut State, d: &mut rune::Drag, _| {
            // Arrastrar gira e inclina la cámara.
            if s.screen == Screen::Game {
                match d.phase {
                    rune::Phase::Down => s.drag_last = (0.0, 0.0),
                    rune::Phase::Move if d.dx.abs() > 5.0 || d.dy.abs() > 5.0 => {
                        s.game.orbit(
                            (d.dx - s.drag_last.0) * 0.007,
                            (d.dy - s.drag_last.1) * 0.005,
                        );
                        s.drag_last = (d.dx, d.dy);
                    }
                    _ => {}
                }
            }
            if d.phase == rune::Phase::Up
                && d.dx.abs() < 5.0
                && d.dy.abs() < 5.0
                && s.screen == Screen::Game
            {
                s.open.focused = false;
                if let Some(id) = s.game.click(d.x, d.y, (d.w, d.h)) {
                    s.select(Some(id));
                }
            }
        });
    // La rueda acerca y aleja la cámara (el panel de la pregunta se queda con la suya).
    let slot = slot.on_wheel(|s: &mut State, ev: rune::WheelEvent, _| {
        if s.screen != Screen::Game {
            return false;
        }
        s.game.zoom((1.0 - ev.dy * 0.004).clamp(0.8, 1.25));
        true
    });
    col()
        .w_full()
        .h_full()
        .fill(hex("#070a18"))
        .child(slot)
        .on_key_up(|s: &mut State, ev: &rune::KeyEvent, _| crate::input::key_up(s, ev))
}
