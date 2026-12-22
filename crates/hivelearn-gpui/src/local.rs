//! IA local: catálogo de modelos, biblioteca de documentos y progreso.

use crate::app::{Screen, State, Tone};
use crate::fields::field;
use crate::kit::*;
use gpui::{prelude::*, *};
use hivelearn_models::{CATALOG, GIB};
use hivelearn_research::Task;
use hivelearn_ui::local::{Action, CONTEXTS};

/// Estado de la generación local en curso, con su botón de cancelar.
pub fn inference(ui: &mut Ui) -> Option<Div> {
    let status = ui.s.local.runtime.clone()?;
    let stop = button(ui, "Cancelar", "inference/cancel", false, true, |_| {
        hivelearn_inference::cancel()
    });
    Some(
        row()
            .gap(px(10.))
            .items_center()
            .child(small(status).text_color(fg()).flex_1().min_w_0())
            .child(stop),
    )
}

/// Resultado de la última operación local y avance de la que está en marcha.
fn feedback(ui: &mut Ui) -> Vec<Div> {
    let s = ui.s;
    let mut out = vec![];
    match &s.local.info {
        Some(Ok(m)) => out.push(notice(Tone::Success, m.clone())),
        Some(Err(e)) => out.push(notice(Tone::Error, e.clone())),
        None => {}
    }
    if let Some(e) = &s.settings_error {
        out.push(notice(Tone::Error, e.clone()));
    }
    if !s.local.pending {
        return out;
    }
    let Some(p) = hivelearn_models::progress() else {
        let status = s.local.runtime.clone();
        out.push(notice(
            Tone::Info,
            status
                .clone()
                .unwrap_or_else(|| "Procesando en este equipo…".into()),
        ));
        if status.is_some() {
            out.push(row().child(button(
                ui,
                "Cancelar generación",
                "local/cancel",
                false,
                true,
                |_| hivelearn_inference::cancel(),
            )));
        }
        return out;
    };
    let Ok(m) = hivelearn_models::model(&p.id) else {
        return out;
    };
    let done = (p.bytes as f64 / m.bytes as f64).clamp(0., 1.);
    let eta = m.bytes.saturating_sub(p.bytes) / p.rate.max(1);
    let label = if p.verifying {
        "Verificando SHA-256…".into()
    } else if p.rate == 0 {
        "Conectando…".into()
    } else {
        format!(
            "{:.1}% · {:.1} MB/s · {} min {} s",
            100. * done,
            p.rate as f64 / 1e6,
            eta / 60,
            eta % 60
        )
    };
    out.push(notice(Tone::Info, label));
    out.push(bar(done as f32, cyan()));
    let pause = button(ui, "Pausar", "transfer/pause", false, !p.verifying, |_| {
        hivelearn_models::stop(false)
    });
    let stop = button(
        ui,
        "Cancelar descarga",
        "transfer/stop",
        false,
        true,
        |_| hivelearn_models::stop(true),
    );
    out.push(row().gap(px(8.)).child(pause).child(stop));
    out
}

/// Barra de avance fina.
pub fn bar(done: f32, color: Hsla) -> Div {
    div()
        .w_full()
        .h(px(4.))
        .rounded(px(2.))
        .bg(edge())
        .child(div().h_full().rounded(px(2.)).bg(color).w(relative(done)))
}

pub fn catalog(ui: &mut Ui) -> AnyElement {
    let s = ui.s;
    let hw = &s.local.hardware;
    let free = !(s.local.pending || s.saving);
    let gib = |v: u64| v as f64 / GIB as f64;
    let mut content = card()
        .child(brand())
        .child(h2("Inteligencia artificial local"))
        .child(small(format!(
            "{} · {:.1} GiB disponibles de {:.1} GiB · {:.0} GiB libres en disco",
            hw.cpu,
            gib(hw.free),
            gib(hw.total),
            gib(hw.disk)
        )));
    let recommended = hw.recommended().map(|r| r.id);
    if recommended.is_none() {
        content = content.child(notice(
            Tone::Info,
            "Hay poca memoria disponible. Cierra otras aplicaciones antes de cargar un modelo.",
        ))
    }
    for m in CATALOG {
        let (id, installed, partial) = (m.id, m.installed(), m.partial().is_file());
        let active = s.provider.is_local() && s.provider.model == id;
        let title = if id == "qwen3-4b" {
            "Qwen3 4B Instruct · Tutoría"
        } else {
            "Qwen3 8B · Investigación"
        };
        let tag = if active {
            "Activo"
        } else if recommended == Some(id) {
            "Recomendado"
        } else {
            ""
        };
        let mut actions = row().gap(px(8.)).flex_wrap();
        if installed {
            let label = if active {
                "Guardar ajustes"
            } else {
                "Usar modelo"
            };
            actions = actions
                .child(button(
                    ui,
                    label,
                    format!("{id}/activate"),
                    true,
                    free,
                    move |s| s.activate(id),
                ))
                .child(button(
                    ui,
                    "Medir velocidad",
                    format!("{id}/bench"),
                    false,
                    free,
                    move |s| s.manage(Action::Bench(id.into())),
                ));
        } else {
            let label = if partial { "Reanudar" } else { "Descargar" };
            actions = actions.child(button(
                ui,
                label,
                format!("{id}/download"),
                true,
                free,
                move |s| s.manage(Action::Install(id.into(), None)),
            ));
            if !s.local.path.text.is_empty() {
                actions = actions.child(button(
                    ui,
                    "Importar GGUF",
                    format!("{id}/import"),
                    false,
                    free,
                    move |s| {
                        let path = s.local.path.text.trim().to_string();
                        s.manage(Action::Install(id.into(), Some(path)))
                    },
                ));
            }
        }
        if (installed || partial) && !active {
            let label = if s.local.confirm == id {
                "Confirmar eliminación"
            } else {
                "Eliminar"
            };
            actions = actions.child(button(
                ui,
                label,
                format!("{id}/remove"),
                false,
                free,
                move |s| {
                    if s.local.confirm == id {
                        s.manage(Action::Remove(id.into()))
                    } else {
                        s.local.confirm = id.into()
                    }
                },
            ));
        }
        content = content.child(
            col()
                .w_full()
                .p(px(14.))
                .gap(px(8.))
                .rounded(px(12.))
                .border_1()
                .border_color(if active { cyan() } else { edge() })
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .child(strong(title))
                        .child(small(tag).text_color(amber())),
                )
                .child(small(format!(
                    "Q5_K_M · {:.2} GB · Apache 2.0 · {}",
                    m.bytes as f64 / 1e9,
                    if installed {
                        "Instalado"
                    } else {
                        "Hugging Face"
                    }
                )))
                .child(actions),
        );
    }
    content = content
        .children(feedback(ui))
        .child(labelled(
            "Contexto en tokens · aceleración automática",
            segmented(
                ui,
                "local/context",
                CONTEXTS.iter().map(u32::to_string).collect(),
                s.local.context,
                |s, i| s.local.context = i,
            ),
        ))
        .child(field(
            ui,
            "local/path",
            "Ruta opcional de un GGUF del catálogo",
            &s.local.path,
            |s| &mut s.local.path,
            |_| {},
        ))
        .child(small(
            "Tus consultas se procesan en este equipo. Solo las descargas requieren Internet.",
        ));
    let mut footer = row()
        .gap(px(8.))
        .flex_wrap()
        .child(button(
            ui,
            "Proveedor externo",
            "local/remote",
            false,
            free,
            |s| {
                s.local.catalog = false;
                s.settings_error = None;
            },
        ))
        .child(button(
            ui,
            "Liberar RAM",
            "local/unload",
            false,
            free,
            |s| s.manage(Action::Unload),
        ));
    if s.provider.ready() || s.dashboard.user.is_some() {
        footer = footer.child(button(
            ui,
            "Volver",
            "local/back",
            false,
            free,
            State::cancel_settings,
        ));
    }
    centred(s, "catalog", 640., content, Some(footer))
}

pub fn library(ui: &mut Ui) -> AnyElement {
    let s = ui.s;
    let idle = !s.local.pending;
    let import = |s: &mut State| s.research(Task::Import(s.local.path.text.clone()));
    let ask = |s: &mut State| s.research(Task::Ask(s.local.question.text.clone()));
    let mut content = card()
        .child(h2("Biblioteca e investigación"))
        .child(
            body(
                "Trabaja con archivos locales. Pulsa una referencia para leer la fuente original.",
            )
            .text_color(dim()),
        )
        .child(labelled(
            "Documento · PDF con texto, TXT o Markdown",
            field(
                ui,
                "library/file",
                "Ruta del archivo",
                &s.local.path,
                |s| &mut s.local.path,
                import,
            ),
        ))
        .child(button(
            ui,
            "Añadir documento",
            "library/add",
            false,
            idle && !s.local.path.text.is_empty(),
            import,
        ));
    for d in &s.local.view.docs {
        let id = d.id.clone();
        let label = if s.local.confirm == id {
            "Borrar documento e informes"
        } else {
            "Eliminar"
        };
        let remove = button(
            ui,
            label,
            format!("library/delete/{id}"),
            false,
            idle,
            move |s| {
                if s.local.confirm == id {
                    s.local.reference = None;
                    s.research(Task::Remove(id.clone()))
                } else {
                    s.local.confirm = id.clone()
                }
            },
        );
        content = content.child(
            row()
                .w_full()
                .gap(px(8.))
                .items_center()
                .child(
                    small(format!("{} · {} fragmentos", d.name, d.count))
                        .text_color(fg())
                        .flex_1()
                        .min_w_0(),
                )
                .child(remove),
        );
    }
    content = content
        .child(labelled(
            "Pregunta o tarea",
            field(
                ui,
                "library/query",
                "Compara las conclusiones sobre…",
                &s.local.question,
                |s| &mut s.local.question,
                ask,
            ),
        ))
        .child(button(
            ui,
            "Investigar con mis fuentes",
            "library/ask",
            true,
            idle && !s.local.view.docs.is_empty(),
            ask,
        ))
        .children(feedback(ui));
    if let Some(a) = &s.local.view.answer {
        content = content
            .child(strong(a.query.clone()).text_color(amber()))
            .child(body(a.text.clone()));
        for (i, p) in a.citations.iter().enumerate() {
            let place = format!(" · pág. {} · posición {}", p.page, p.start + 1);
            let open = s.local.citation == Some(i);
            content = content.child(
                pad(ui, format!("library/cite/{i}"), control(), idle, move |s| {
                    let same = s.local.citation == Some(i);
                    s.local.citation = (!same).then_some(i)
                })
                .w_full()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(9.))
                .child(
                    small(format!("[{}] {}", i + 1, p.title))
                        .text_color(fg())
                        .min_w_0()
                        .truncate(),
                )
                .child(small(place).flex_shrink_0()),
            );
            if open {
                content = content.child(body(p.text.clone()).text_color(dim()));
            }
        }
        content = content.child(button(
            ui,
            "Convertir en programa",
            "library/learn",
            true,
            idle,
            State::from_report,
        ));
    }
    if !s.local.view.history.is_empty() {
        content = content.child(strong("Investigaciones recientes"));
    }
    for (id, title) in &s.local.view.history {
        let task = Task::History(id.clone());
        content = content.child(
            pad(
                ui,
                format!("library/history/{id}"),
                control(),
                idle,
                move |s| s.research(task.clone()),
            )
            .w_full()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(9.))
            .child(small(title.clone()).text_color(fg()).min_w_0().truncate()),
        );
    }
    let back = button(ui, "Volver", "library/back", false, idle, |s| {
        s.screen = Screen::Intent
    });
    centred(s, "library", 660., content, Some(row().child(back)))
}
