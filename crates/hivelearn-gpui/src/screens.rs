//! Pantallas fuera del juego: bienvenida, intención, institución, ajustes, espera y cierre.

use crate::app::{Job, Screen, State, Tone, ENERGY, MINUTES, PRIOR, STYLE};
use crate::config::PRESETS;
use crate::fields::{field, Pick};
use crate::game::layout::honey_of;
use crate::kit::*;
use crate::local;
use gpui::{prelude::*, *};

pub fn view(ui: &mut Ui) -> AnyElement {
    match ui.s.screen {
        Screen::Library => local::library(ui),
        Screen::Welcome => welcome(ui),
        Screen::School => institution(ui),
        Screen::Settings if ui.s.local.catalog => local::catalog(ui),
        Screen::Settings => settings(ui),
        Screen::Intent if ui.s.show_history => history(ui),
        Screen::Intent => intent(ui),
        Screen::Generating => generating(ui),
        Screen::Closed => closed(ui),
        Screen::Boot | Screen::Game => boot(ui),
    }
}

fn welcome(ui: &mut Ui) -> AnyElement {
    let enter = |institution: bool| {
        move |s: &mut State| {
            s.screen = Screen::Boot;
            s.jobs.push(Job::Start(institution))
        }
    };
    let content = card()
        .child(brand())
        .child(h2("¿Cómo quieres aprender?"))
        .child(
            body("Explora una colmena donde cada celda es un reto hecho para ti.")
                .text_color(dim()),
        )
        .child(button(
            ui,
            "Mi espacio personal",
            "welcome/personal",
            true,
            true,
            enter(false),
        ))
        .child(button(
            ui,
            "Mi institución",
            "welcome/school",
            false,
            true,
            enter(true),
        ));
    centred(ui.s, "welcome", 480., content, None)
}

fn boot(ui: &mut Ui) -> AnyElement {
    let content = card().child(brand());
    let content = match &ui.s.boot_error {
        Some(e) => content.child(notice(Tone::Error, e.clone())).child(
            body("Cierra la app, revisa la carpeta de datos y vuelve a abrirla.").text_color(dim()),
        ),
        None => content.child(body("Abriendo HiveLearn…").text_color(dim())),
    };
    centred(ui.s, "boot", 520., content, None)
}

fn history(ui: &mut Ui) -> AnyElement {
    let mut content = card().child(brand()).child(h2("Tus programas"));
    for p in &ui.s.history {
        let count = p.progress.values().filter(|n| n.mastered).count();
        let score = p
            .final_score
            .map_or("Sin nota".into(), |n| format!("{n:.0}%"));
        content = content.child(
            col()
                .p(px(12.))
                .rounded(px(10.))
                .bg(control())
                .child(strong(p.intent.topic.clone()))
                .child(small(format!("{count} celdas logradas · {score}"))),
        );
    }
    let back = button(ui, "Volver", "history/back", false, true, |s| {
        s.show_history = false
    });
    centred(ui.s, "history", 560., content, Some(row().child(back)))
}

fn intent(ui: &mut Ui) -> AnyElement {
    let s = ui.s;
    let names = |o: &[(&str, &str)]| o.iter().map(|e| e.1.to_string()).collect::<Vec<_>>();
    let mut content = card()
        .child(brand())
        .child(h2("¿Qué quieres aprender hoy?"))
        .child(body("Cuéntanos qué buscas y cuánto tiempo tienes. Con eso los agentes arman un programa solo para ti, que se ajusta según cómo te vaya.").text_color(dim()))
        .child(labelled("Tema", field(ui, "intent/topic", "Por ejemplo: tablas dinámicas en Excel", &s.topic, |s| &mut s.topic, State::submit_intent)))
        .child(labelled("¿Para qué lo quieres?", field(ui, "intent/goal", "Por ejemplo: armar el reporte semanal de ventas", &s.goal, |s| &mut s.goal, State::submit_intent)))
        .child(labelled("Tiempo que tienes hoy", segmented(ui, "intent/minutes", MINUTES.iter().map(|m| format!("{m} min")).collect(), s.minutes, |s, i| s.minutes = i)))
        .child(labelled("Tu energía hoy", segmented(ui, "intent/energy", names(&ENERGY), s.energy, |s, i| s.energy = i)))
        .child(labelled("¿Qué tanto sabes ya?", segmented(ui, "intent/prior", names(&PRIOR), s.prior, |s, i| s.prior = i)))
        .child(labelled("Cómo prefieres aprender", segmented(ui, "intent/style", names(&STYLE), s.style, |s, i| s.style = i)))
        .child(labelled("Tu abeja: nombre y color", col().w_full().gap(px(8.))
            .child(field(ui, "intent/player", "Tu nombre (opcional)", &s.player, |s| &mut s.player, State::submit_intent))
            .child(segmented(ui, "intent/avatar", crate::game::world::AVATAR_COLORS.iter().map(|c| c.0.to_string()).collect(), s.avatar_color, |s, i| s.pick_avatar(i)))));
    if s.provider.is_local() {
        if s.local.reference.is_some() {
            content = content.child(button(
                ui,
                "Investigación adjunta · quitar",
                "intent/clear-report",
                false,
                true,
                |s| s.local.reference = None,
            ));
        }
        content = content.child(button(
            ui,
            "Biblioteca e investigación",
            "intent/library",
            false,
            true,
            State::open_library,
        ));
    }
    if !s.history.is_empty() {
        content = content.child(button(
            ui,
            format!("Historial ({})", s.history.len()),
            "intent/history",
            false,
            true,
            |s| s.show_history = true,
        ));
    }
    let go = button(
        ui,
        "Crear mi programa",
        "intent/go",
        true,
        true,
        State::submit_intent,
    )
    .flex_1();
    let actions = row().w_full().gap(px(10.)).items_center().child(go);
    let actions = if s.dashboard.user.is_none() {
        actions.child(button(
            ui,
            if s.provider.model.is_empty() {
                "Elegir modelo".into()
            } else {
                format!("Modelo: {}", s.provider.model)
            },
            "intent/model",
            false,
            true,
            State::open_settings,
        ))
    } else {
        actions.child(small("Modelo institucional"))
    };
    // El error va junto al botón: arriba podría quedar fuera de la vista.
    let footer = col()
        .gap(px(10.))
        .children(s.form_error.clone().map(|e| notice(Tone::Error, e)))
        .child(actions);
    centred(s, "intent", 560., content, Some(footer))
}

pub fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn generating(ui: &mut Ui) -> AnyElement {
    let s = ui.s;
    let mut content = card()
        .child(brand())
        .child(h2("Diseñando tu programa…"))
        .child(body(format!("Los agentes están armando tus niveles para «{}». Puede tardar de unos segundos a varios minutos según el modelo.", s.topic.text.trim())).text_color(dim()))
        .child(strong(format!("Tiempo: {}", clock(s.waited()))).text_color(amber()));
    content = content.children(local::inference(ui));
    centred(s, "generating", 520., content, None)
}

fn closed(ui: &mut Ui) -> AnyElement {
    let Some(p) = &ui.s.program else {
        return div().into_any_element();
    };
    let summary = if p.close_reason.as_deref() == Some("completed") {
        format!(
            "Completaste «{}» con {} puntos.",
            p.intent.topic,
            p.final_score.unwrap_or(0.).round() as i64
        )
    } else {
        "Sesión cerrada.".into()
    };
    let content = card()
        .child(brand())
        .child(h2("Programa terminado"))
        .child(notice(Tone::Success, summary))
        .child(body(format!("Miel reunida: {}", honey_of(p))).text_color(dim()))
        .child(button(
            ui,
            "Crear un programa nuevo",
            "closed/new",
            true,
            true,
            State::restart,
        ));
    centred(ui.s, "closed", 520., content, None)
}

/// Elegir proveedor, modelo y clave: sin esto los agentes no pueden armar el programa.
fn settings(ui: &mut Ui) -> AnyElement {
    let s = ui.s;
    let preset = s.provider.preset();
    let save = State::save_settings;
    let mut content = card()
        .child(brand())
        .child(h2("Modelo de los agentes"))
        .child(body("Los agentes de HiveLearn arman y adaptan tu programa con un modelo de lenguaje. Elige el proveedor, el modelo y tu clave; se guardan solo en este equipo.").text_color(dim()))
        .child(button(ui, "IA local · administrar modelos", "settings/local", false, !s.saving, |s| {
            s.local.catalog = true;
            s.settings_error = None;
        }));
    if !s.hive.is_empty() {
        content = content.child(labelled(
            "Ya configurados en tu Hive (con su clave)",
            segmented(
                ui,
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
            let models = source.models.iter().take(10).map(|m| m.0.clone());
            content = content.child(labelled(
                "Modelos de ese proveedor",
                segmented(
                    ui,
                    "settings/hive-model",
                    models.collect(),
                    current.unwrap_or(usize::MAX),
                    State::pick_hive_model,
                ),
            ));
        }
    }
    let title = if s.hive.is_empty() {
        "Proveedor"
    } else {
        "O elige otro proveedor"
    };
    let chosen = if s.hive_pick.is_some() { None } else { preset };
    content = content
        .child(labelled(
            title,
            segmented(
                ui,
                "settings/preset",
                PRESETS.iter().map(|p| p.name.to_string()).collect(),
                chosen.unwrap_or(usize::MAX),
                State::pick_preset,
            ),
        ))
        .child(labelled(
            "Dirección",
            field(
                ui,
                "settings/url",
                "https://…/v1",
                &s.url,
                |s| &mut s.url,
                save,
            ),
        ))
        .child(labelled(
            "Modelo",
            field(
                ui,
                "settings/model",
                "El nombre del modelo, tal como lo llama el proveedor",
                &s.model,
                |s| &mut s.model,
                save,
            ),
        ));
    if preset.is_none_or(|i| PRESETS[i].needs_key) {
        content = content.child(labelled(
            "Clave de API",
            field(ui, "settings/key", "Tu clave", &s.key, |s| &mut s.key, save),
        ));
    }
    let agents: [(&'static str, &'static str, Pick); 3] = [
        (
            "settings/architect",
            "Arquitecto · modelo predeterminado",
            |s| &mut s.overrides[0],
        ),
        (
            "settings/adapter",
            "Adaptador · modelo predeterminado",
            |s| &mut s.overrides[1],
        ),
        ("settings/tutor", "Tutor · modelo predeterminado", |s| {
            &mut s.overrides[2]
        }),
    ];
    let mut list = col().w_full().gap(px(6.));
    for (i, (key, hint, pick)) in agents.into_iter().enumerate() {
        list = list.child(field(ui, key, hint, &s.overrides[i], pick, save));
    }
    content = content.child(labelled("Modelos opcionales por agente", list));
    let on = s.provider.structured;
    let mark = div()
        .flex_shrink_0()
        .size(px(18.))
        .rounded(px(5.))
        .bg(if on { cyan() } else { control() })
        .border_1()
        .border_color(edge());
    content = content.child(
        pad(ui, "settings/structured", transparent_black(), true, |s| {
            s.provider.structured = !s.provider.structured
        })
        .w_full()
        .rounded(px(8.))
        .p(px(4.))
        .gap(px(10.))
        .items_center()
        .child(mark)
        .child(
            small(
                "Pedir la respuesta con esquema JSON (desactívalo si tu modelo local no lo admite)",
            )
            .flex_1()
            .min_w_0(),
        ),
    );
    let label = if s.saving { "Guardando…" } else { "Guardar" };
    let mut actions = row()
        .w_full()
        .gap(px(10.))
        .child(button(ui, label, "settings/save", true, !s.saving, save).flex_1());
    if s.provider.ready() {
        actions = actions.child(button(
            ui,
            "Volver",
            "settings/back",
            false,
            !s.saving,
            State::cancel_settings,
        ));
    }
    let footer = col()
        .gap(px(10.))
        .children(s.settings_error.clone().map(|e| notice(Tone::Error, e)))
        .child(actions);
    centred(s, "settings", 640., content, Some(footer))
}

fn institution(ui: &mut Ui) -> AnyElement {
    use hivelearn_storage::school::{Command, Role};
    let s = ui.s;
    let d = &s.dashboard;
    let free = !s.pending_school;
    let role = d.user.as_ref().map(|u| u.role);
    let submit = State::school_submit;
    let mut content = card().child(brand());
    if !d.institution.is_empty() {
        content = content.child(h2(d.institution.clone()))
    }
    if role.is_none() && d.institution.is_empty() {
        content = content
            .child(h2("Crear la institución y su administrador"))
            .child(labelled(
                "Institución",
                field(
                    ui,
                    "school/institution",
                    "Nombre del centro",
                    &s.school_value,
                    |s| &mut s.school_value,
                    |_| {},
                ),
            ));
    }
    if let Some(u) = &d.user {
        let title = match u.role {
            Role::Admin => "Administrador",
            Role::Teacher => "Docente",
            Role::Student => "Estudiante",
        };
        let out = button(ui, "Salir", "school/out", false, free, |s| {
            s.school(Command::Logout)
        });
        content = content.child(
            row()
                .w_full()
                .items_center()
                .gap(px(12.))
                .child(
                    strong(format!("{} · {title}", u.name))
                        .text_color(amber())
                        .flex_1()
                        .min_w_0(),
                )
                .child(out),
        );
    }
    if role == Some(Role::Admin) {
        content = content.child(button(
            ui,
            "Configurar modelo",
            "school/models",
            false,
            free,
            |s| s.screen = Screen::Settings,
        ));
    }
    if role == Some(Role::Student) {
        content = content.child(button(ui, "Estudiar", "school/go", true, free, |s| {
            s.study(String::new())
        }));
    } else {
        let label = match role {
            Some(Role::Admin) => "Crear docente",
            Some(_) => "Crear alumno",
            None if d.institution.is_empty() => "Configurar",
            None => "Entrar",
        };
        content = content
            .child(labelled(
                "Usuario",
                field(
                    ui,
                    "school/name",
                    "Usuario",
                    &s.account,
                    |s| &mut s.account,
                    submit,
                ),
            ))
            .child(labelled(
                "Contraseña",
                field(
                    ui,
                    "school/password",
                    "Mínimo 10 caracteres",
                    &s.password,
                    |s| &mut s.password,
                    submit,
                ),
            ))
            .child(button(ui, label, "school/submit", true, free, submit));
    }
    if role == Some(Role::Teacher) {
        content = content
            .child(labelled(
                "Tema del grupo o archivo de alumnos",
                field(
                    ui,
                    "school/value",
                    "Tema o ruta de Excel (usuario y contraseña)",
                    &s.school_value,
                    |s| &mut s.school_value,
                    |_| {},
                ),
            ))
            .child(
                row()
                    .gap(px(10.))
                    .child(button(
                        ui,
                        "Asignar tema",
                        "school/course",
                        false,
                        free,
                        |s| s.school(Command::Course(s.school_value.text.clone())),
                    ))
                    .child(button(
                        ui,
                        "Revisar Excel",
                        "school/xls",
                        false,
                        free,
                        |s| s.school(Command::Preview(s.school_value.text.clone())),
                    )),
            );
        if !d.preview.is_empty() {
            content = content
                .child(small(d.preview.join(", ")).text_color(fg()))
                .child(button(
                    ui,
                    format!("Importar {} alumnos", d.preview.len()),
                    "school/import",
                    true,
                    free,
                    |s| s.school(Command::Import),
                ));
        }
    }
    if let Some(e) = &s.form_error {
        content = content.child(notice(Tone::Error, e.clone()))
    }
    if s.pending_school {
        content = content.child(body("Procesando…").text_color(amber()))
    }
    if !d.users.is_empty() {
        let names: Vec<&str> = d.users.iter().map(|u| u.name.as_str()).collect();
        content = content.child(body(format!("Usuarios · {}", names.join(", "))));
    }
    for (i, topic) in d.courses.iter().enumerate() {
        let title = topic.clone();
        let student = role == Some(Role::Student);
        content = content.child(
            pad(
                ui,
                format!("school/topic/{i}"),
                control(),
                student,
                move |s| s.study(title.clone()),
            )
            .p(px(10.))
            .rounded(px(9.))
            .child(body(topic.clone()).text_color(cyan())),
        );
    }
    for (i, r) in d.reports.iter().enumerate() {
        content = content.child(body(format!(
            "{} · {} · {}/{} logradas · {} · {}",
            r.student,
            r.topic,
            r.mastered,
            r.total,
            r.score.map_or("Sin nota".into(), |v| format!("{v:.0}%")),
            r.review
        )));
        if role == Some(Role::Teacher) {
            let mut actions = row().gap(px(12.));
            for (label, ok) in [("Aprobar", true), ("Reforzar", false)] {
                let cmd = Command::Review(r.student.clone(), r.program.clone(), ok);
                actions = actions.child(button(
                    ui,
                    label,
                    format!("school/review/{i}/{ok}"),
                    false,
                    true,
                    move |s| s.school(cmd.clone()),
                ));
            }
            content = content.child(actions);
        }
    }
    centred(s, "school", 610., content, None)
}
