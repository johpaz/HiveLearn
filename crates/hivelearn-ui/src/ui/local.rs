use super::*;
use crate::local::{Action, CONTEXTS};
use hivelearn_models::{CATALOG, GIB};
use hivelearn_research::Task;

fn chip(
    key: String,
    title: &str,
    primary: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let item = row()
        .key(key)
        .px(12.)
        .py(8.)
        .radius(9.)
        .fill(if primary { amber() } else { control() })
        .child(text(title.to_owned()).font(STRONG).color(if primary {
            hex("#1a1300")
        } else {
            fg()
        }));
    if enabled {
        item.tap(action)
    } else {
        item
    }
}
fn feedback(s: &State, mut card: El) -> El {
    if let Some(result) = &s.local.info {
        card = card.child(match result {
            Ok(message) => notice(Tone::Success, message),
            Err(e) => notice(Tone::Error, e),
        })
    }
    if let Some(e) = &s.settings_error {
        card = card.child(notice(Tone::Error, e))
    }
    if s.local.pending {
        if let Some(p) = hivelearn_models::progress() {
            if let Ok(m) = hivelearn_models::model(&p.id) {
                let eta = (m.bytes.saturating_sub(p.bytes)) / p.rate.max(1);
                let label = if p.verifying {
                    "Verificando SHA-256…".into()
                } else if p.rate == 0 {
                    "Conectando…".into()
                } else {
                    format!(
                        "{:.1}% · {:.1} MB/s · {} min {} s",
                        100. * p.bytes as f64 / m.bytes as f64,
                        p.rate as f64 / 1e6,
                        eta / 60,
                        eta % 60
                    )
                };
                card = card.child(notice(Tone::Info, &label)).child(
                    row()
                        .gap(8.)
                        .child(button(
                            "Pausar",
                            "transfer/pause",
                            false,
                            !p.verifying,
                            |_| hivelearn_models::stop(false),
                        ))
                        .child(button(
                            "Cancelar descarga",
                            "transfer/stop",
                            false,
                            true,
                            |_| hivelearn_models::stop(true),
                        )),
                );
            }
        } else {
            card = card.child(notice(
                Tone::Info,
                s.local
                    .runtime
                    .as_deref()
                    .unwrap_or("Procesando en este equipo…"),
            ));
            if s.local.runtime.is_some() {
                card = card.child(button(
                    "Cancelar generación",
                    "local/cancel",
                    false,
                    true,
                    |_| hivelearn_inference::cancel(),
                ))
            }
        }
    }
    card
}
pub fn catalog(s: &State) -> El {
    let hw = &s.local.hardware;
    let busy = s.local.pending || s.saving;
    let mut card = glass()
        .child(brand())
        .child(text("Inteligencia artificial local").font(H2).color(fg()))
        .child(
            text(format!(
                "{} · {:.1} GiB disponibles de {:.1} GiB · {:.0} GiB libres en disco",
                hw.cpu,
                hw.free as f64 / GIB as f64,
                hw.total as f64 / GIB as f64,
                hw.disk as f64 / GIB as f64
            ))
            .font(SMALL)
            .color(dim())
            .wrap(),
        );
    if hw.recommended().is_none() {
        card = card.child(notice(
            Tone::Info,
            "Hay poca memoria disponible. Cierra otras aplicaciones antes de cargar un modelo.",
        ))
    }
    for m in CATALOG {
        let installed = m.installed();
        let id = m.id;
        let active = s.provider.is_local() && s.provider.model == id;
        let title = if id == "qwen3-4b" {
            "Qwen3 4B Instruct · Tutoría"
        } else {
            "Qwen3 8B · Investigación"
        };
        let tag = if active {
            "Activo"
        } else if hw.recommended().is_some_and(|r| r.id == id) {
            "Recomendado"
        } else {
            ""
        };
        let mut item = col()
            .w_full()
            .padding(14.)
            .gap(8.)
            .radius(12.)
            .border(1., if active { cyan() } else { edge() })
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text(title).font(STRONG).color(fg()))
                    .child(text(tag).font(SMALL).color(amber())),
            )
            .child(
                text(format!(
                    "Q5_K_M · {:.2} GB · Apache 2.0 · {}",
                    m.bytes as f64 / 1e9,
                    if installed {
                        "Instalado"
                    } else {
                        "Hugging Face"
                    }
                ))
                .font(SMALL)
                .color(dim()),
            );
        let mut actions = row().gap(8.).wrap();
        if installed {
            actions = actions
                .child(chip(
                    format!("{id}/activate"),
                    if active {
                        "Guardar ajustes"
                    } else {
                        "Usar modelo"
                    },
                    true,
                    !busy,
                    move |s| s.activate(id),
                ))
                .child(chip(
                    format!("{id}/bench"),
                    "Medir velocidad",
                    false,
                    !busy,
                    move |s| s.manage(Action::Bench(id.into())),
                ));
        } else {
            let resume = m.partial().is_file();
            actions = actions.child(chip(
                format!("{id}/download"),
                if resume { "Reanudar" } else { "Descargar" },
                true,
                !busy,
                move |s| s.manage(Action::Install(id.into(), None)),
            ));
            if !s.local.path.text.is_empty() {
                actions = actions.child(chip(
                    format!("{id}/import"),
                    "Importar GGUF",
                    false,
                    !busy,
                    move |s| {
                        s.manage(Action::Install(
                            id.into(),
                            Some(s.local.path.text.trim().into()),
                        ))
                    },
                ))
            }
        }
        if (installed || m.partial().is_file()) && !active {
            actions = actions.child(chip(
                format!("{id}/remove"),
                if s.local.confirm == id {
                    "Confirmar eliminación"
                } else {
                    "Eliminar"
                },
                false,
                !busy,
                move |s| {
                    if s.local.confirm == id {
                        s.manage(Action::Remove(id.into()))
                    } else {
                        s.local.confirm = id.into()
                    }
                },
            ));
        }
        item = item.child(actions);
        card = card.child(item);
    }
    card = feedback(s, card)
        .child(labelled(
            "Contexto en tokens · aceleración automática",
            segmented(
                "local/context",
                CONTEXTS.iter().map(u32::to_string).collect(),
                s.local.context,
                |s, i| s.local.context = i,
            ),
        ))
        .child(field(
            &s.local.path,
            "local/path",
            "Ruta opcional de un GGUF del catálogo",
            |s| &mut s.local.path,
            |_, _| {},
        ))
        .child(
            text(
                "Tus consultas se procesan en este equipo. Solo las descargas requieren Internet.",
            )
            .font(SMALL)
            .color(dim())
            .wrap(),
        );
    let mut footer = row()
        .gap(8.)
        .wrap()
        .child(button(
            "Proveedor externo",
            "local/remote",
            false,
            !busy,
            |s| {
                s.local.catalog = false;
                s.settings_error = None;
            },
        ))
        .child(button("Liberar RAM", "local/unload", false, !busy, |s| {
            s.manage(Action::Unload)
        }));
    if s.provider.ready() || s.dashboard.user.is_some() {
        footer = footer.child(button(
            "Volver",
            "local/back",
            false,
            !busy,
            State::cancel_settings,
        ))
    }
    centred(
        s,
        640.,
        card.child(footer)
            .max_h((s.viewport.1 - 28.).max(240.))
            .scroll(ScrollSpec {
                stick_bottom: false,
            }),
    )
}
pub fn library(s: &State) -> El {
    let idle = !s.local.pending;
    let mut card = glass()
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Biblioteca e investigación").font(H2).color(fg()))
                .child(button("Volver", "library/back", false, idle, |s| {
                    s.screen = Screen::Intent
                })),
        )
        .child(
            text(
                "Trabaja con archivos locales. Pulsa una referencia para leer la fuente original.",
            )
            .font(BODY)
            .color(dim())
            .wrap(),
        )
        .child(labelled(
            "Documento · PDF con texto, TXT o Markdown",
            field(
                &s.local.path,
                "library/file",
                "Ruta del archivo",
                |s| &mut s.local.path,
                |s, _| s.research(Task::Import(s.local.path.text.clone())),
            ),
        ))
        .child(button(
            "Añadir documento",
            "library/add",
            false,
            idle && !s.local.path.text.is_empty(),
            |s| s.research(Task::Import(s.local.path.text.clone())),
        ));
    for d in &s.local.view.docs {
        let id = d.id.clone();
        card = card.child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(
                    text(format!("{} · {} fragmentos", d.name, d.count))
                        .font(SMALL)
                        .color(fg())
                        .wrap()
                        .grow(1.),
                )
                .child(chip(
                    format!("library/delete/{id}"),
                    if s.local.confirm == id {
                        "Borrar documento e informes"
                    } else {
                        "Eliminar"
                    },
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
                )),
        );
    }
    let ask = |s: &mut State| s.research(Task::Ask(s.local.question.text.clone()));
    card = card
        .child(labelled(
            "Pregunta o tarea",
            field(
                &s.local.question,
                "library/query",
                "Compara las conclusiones sobre…",
                |s| &mut s.local.question,
                |s, _| s.research(Task::Ask(s.local.question.text.clone())),
            ),
        ))
        .child(button(
            "Investigar con mis fuentes",
            "library/ask",
            true,
            idle && !s.local.view.docs.is_empty(),
            ask,
        ));
    card = feedback(s, card);
    if let Some(a) = &s.local.view.answer {
        card = card
            .child(text(a.query.clone()).font(STRONG).color(amber()).wrap())
            .child(text(a.text.clone()).font(BODY.lh(21.)).color(fg()).wrap());
        for (i, p) in a.citations.iter().enumerate() {
            card = card.child(chip(
                format!("library/cite/{i}"),
                &format!(
                    "[{}] {} · pág. {} · posición {}",
                    i + 1,
                    clip(&p.title, 38),
                    p.page,
                    p.start + 1
                ),
                false,
                idle,
                move |s| {
                    s.local.citation = if s.local.citation == Some(i) {
                        None
                    } else {
                        Some(i)
                    }
                },
            ));
            if s.local.citation == Some(i) {
                card = card.child(text(p.text.clone()).font(BODY).color(dim()).wrap())
            }
        }
        card = card.child(button(
            "Convertir en programa",
            "library/learn",
            true,
            idle,
            State::from_report,
        ))
    }
    if !s.local.view.history.is_empty() {
        card = card.child(text("Investigaciones recientes").font(STRONG).color(fg()))
    }
    for (id, title) in &s.local.view.history {
        let id = id.clone();
        card = card.child(chip(
            format!("library/history/{id}"),
            &clip(title, 64),
            false,
            idle,
            move |s| s.research(Task::History(id.clone())),
        ))
    }
    centred(
        s,
        660.,
        card.max_h((s.viewport.1 - 28.).max(240.))
            .scroll(ScrollSpec {
                stick_bottom: false,
            }),
    )
}
