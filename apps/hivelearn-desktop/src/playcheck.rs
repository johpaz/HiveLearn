//! Recorrido sin ventana (`--play-check [--live] [--wrong-level K]`): crea un programa, responde cada nivel,
//! abre las compuertas y termina, con el mismo estado y el mismo motor que la app. Comprueba el juego entero
//! menos el dibujo.
//!
//! Por omisión usa agentes simulados (sin modelo ni red) en una carpeta temporal. Con `--live` usa un modelo
//! de verdad (el configurado, o `--provider <id> [--model <m>]` tomado de Hive) y, como no conoce las claves, las lee del programa guardado en disco.

use crate::app::{Event, Job, Screen, State};
use crate::config;
use crate::engine::core::Engine;
use crate::engine::def;
use crate::engine::llm::Llm;
use crate::game::layout::CellKind;
use crate::sdk::SdkLlm;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Agentes simulados: planes y niveles válidos, siempre con la opción correcta en la posición 1.
#[derive(Default)]
struct Canned {
    serial: AtomicUsize,
}

impl Canned {
    fn nodes(&self, count: usize, label: &str) -> Vec<Value> {
        let batch = self.serial.fetch_add(1, Ordering::SeqCst);
        (1..=count).map(|i| json!({
            "id": format!("n{batch}-{i}"), "title": format!("{label} {i}"),
            "objective": format!("Entender {} {i}", label.to_lowercase()), "evidence": "Lo explica con un ejemplo propio",
            "question": { "prompt": format!("¿Qué describe mejor «{label} {i}»?"), "options": ["Una idea errónea", "La idea correcta", "Otra idea errónea"], "correct": 1 },
        })).collect()
    }
}

impl Llm for Canned {
    fn complete(
        &self,
        _: &str,
        prompt: &str,
        name: &str,
        _: &Value,
        _: u64,
    ) -> Result<String, String> {
        Ok(match name {
            "programa_v1" => {
                let levels: usize = prompt.split("EXACTAMENTE ").nth(1).and_then(|rest| rest.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or(3);
                let titles = ["Fundamentos", "Filtrar y ordenar", "Combinar datos", "Resumir", "Evaluación final"];
                json!({
                    "objective": "Al terminar podrá consultar y filtrar datos con SQL en su trabajo.",
                    "levels": (0..levels).map(|i| json!({ "title": if i + 1 == levels { "Evaluación final" } else { titles[i.min(3)] }, "goal": "Lo demuestra con un caso", "plannedNodes": 3 })).collect::<Vec<_>>(),
                    "firstLevelNodes": self.nodes(3, "Fundamento"),
                })
            }
            "nivel_v1" => {
                let reinforce = prompt.contains("nivel de REFUERZO");
                json!({ "reason": if reinforce { "Conviene reforzar antes de seguir" } else { "Dominó el nivel" }, "title": if reinforce { "Refuerzo" } else { "Nivel" }, "goal": "Afianzar lo anterior",
                    "nodes": self.nodes(if reinforce { 2 } else { 3 }, if reinforce { "Repaso" } else { "Tema" }) })
            }
            _ => json!({ "explicacion": "Esta idea es la base de lo que sigue: entenderla bien ahorra errores más adelante.", "ejemplo": "Piensa en una hoja de cálculo ordenada." }),
        }.to_string())
    }
}

fn drain(s: &mut State, engine: &Engine, llm: &SdkLlm) {
    while !s.jobs.is_empty() {
        for job in std::mem::take(&mut s.jobs) {
            // Las explicaciones no hacen falta para jugar; en vivo ahorran llamadas al modelo.
            if matches!(job, Job::Material { .. }) {
                continue;
            }
            s.apply(crate::perform(engine, llm, job));
        }
    }
}

/// La clave de un nodo, leída del programa guardado (el estado de la interfaz no la tiene).
fn key_of(engine: &Engine, node: &str) -> Option<usize> {
    let program: def::Program = engine.store.active().ok()??;
    program.node(node).map(|n| n.question.correct)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let live = args.iter().any(|a| a == "--live");
    // Nivel (desde 0) que se falla a propósito la primera vez, para ver el refuerzo.
    let wrong_level: Option<usize> = value("--wrong-level").and_then(|p| p.parse().ok());
    let sdk = Arc::new(SdkLlm::default());
    let (dir, model): (std::path::PathBuf, Arc<dyn Llm>) = if live {
        let dir = config::data_dir().join("play-check");
        // `--provider <id> [--model <m>]` toma la conexión de Hive; si no, la configuración guardada de la app.
        let provider = match value("--provider") {
            Some(id) => {
                let sources = crate::hive_import::hive_home()
                    .map(|home| crate::hive_import::read(&home))
                    .unwrap_or_default();
                let source = sources.iter().find(|s| s.id == id).ok_or_else(|| {
                    format!("Hive no ofrece el proveedor «{id}» (prueba --providers)")
                })?;
                source
                    .with_model(value("--model").as_deref())
                    .ok_or("ese proveedor no tiene ese modelo habilitado en Hive")?
            }
            None => config::load(&config::data_dir(), |name| std::env::var(name).ok())?,
        };
        if let Some(missing) = provider.missing() {
            return Err(format!("falta configurar el modelo: {missing}"));
        }
        println!("modelo: {} en {}", provider.model, provider.base_url);
        sdk.set(provider);
        (dir, sdk.clone())
    } else {
        (
            std::env::temp_dir().join(format!("hivelearn-play-check-{}", std::process::id())),
            Arc::new(Canned::default()),
        )
    };
    let _ = std::fs::remove_dir_all(&dir);
    let engine = Engine::open_store(dir.clone(), model)?;
    let result = play(&engine, &sdk, wrong_level, value("--topic"));
    drop(engine);
    if !live {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

fn play(
    engine: &Engine,
    sdk: &SdkLlm,
    wrong_level: Option<usize>,
    topic: Option<String>,
) -> Result<(), String> {
    let mut s = State::default();
    s.apply(Event::Provider(config::Provider {
        kind: "openai_compatible".into(),
        base_url: "http://local".into(),
        model: "m".into(),
        api_key: String::new(),
        structured: true,
        ..Default::default()
    }));
    s.apply(Event::Boot(Ok(engine.active())));
    s.topic.text = topic.unwrap_or_else(|| "Consultas SQL".into());
    s.goal.text = "Armar el reporte semanal de ventas".into();
    let started = std::time::Instant::now();
    s.submit_intent();
    drain(&mut s, engine, sdk);
    if let Some(e) = &s.form_error {
        return Err(format!("no se pudo crear el programa: {e}"));
    }
    println!(
        "plan en {:.1} s: {}",
        started.elapsed().as_secs_f32(),
        s.program.as_ref().map_or("", |p| p.objective.as_str())
    );
    let mut failed_once = false;
    for round in 1..=16 {
        if s.screen != Screen::Game {
            break;
        }
        let p = s.program.clone().ok_or("sin programa")?;
        let level = p.level().ok_or("sin nivel")?.clone();
        println!(
            "ronda {round}: nivel {}/{} «{}» ({:?}), {} celdas",
            p.current_level + 1,
            p.levels.len(),
            level.title,
            level.kind,
            level.nodes.len()
        );
        if s.needs_content() {
            s.prepare();
            drain(&mut s, engine, sdk);
            continue;
        }
        let fail = wrong_level == Some(p.current_level) && !failed_once;
        failed_once |= fail;
        for node in &level.nodes {
            if p.progress.get(&node.id).is_some_and(|x| x.mastered) {
                continue;
            }
            let right = key_of(engine, &node.id).ok_or("no se pudo leer la clave")?;
            s.select(Some(node.id.clone()));
            s.choose(if fail { (right + 1) % 3 } else { right });
            s.submit_answer();
            drain(&mut s, engine, sdk);
            let (correct, _) = s
                .result
                .clone()
                .ok_or_else(|| format!("sin resultado en {}: {:?}", node.id, s.message))?;
            println!(
                "  {} → {}",
                node.title,
                if correct { "correcto" } else { "incorrecto" }
            );
            for _ in 0..30 {
                s.game.step(1.0 / 60.0);
            }
        }
        let gate = s
            .game
            .world()
            .and_then(|w| {
                w.cells
                    .iter()
                    .find(|c| c.kind == CellKind::Gate && c.level == p.current_level)
            })
            .map(|c| c.id.clone())
            .ok_or("sin compuerta")?;
        s.select(Some(gate));
        if !s.all_attempted() {
            return Err("quedaron celdas sin intentar".into());
        }
        let started = std::time::Instant::now();
        s.open_gate();
        drain(&mut s, engine, sdk);
        println!(
            "  compuerta ({:.1} s) → {}",
            started.elapsed().as_secs_f32(),
            s.message.as_ref().map_or("(sin aviso)", |m| m.1.as_str())
        );
        for _ in 0..240 {
            s.game.step(1.0 / 60.0);
        }
    }
    let p = s.program.as_ref().ok_or("sin programa")?;
    println!(
        "fin: pantalla {:?}, estado {}, motivo {:?}, nota {:?}",
        s.screen, p.status, p.close_reason, p.final_score
    );
    if s.screen == Screen::Closed && p.close_reason.as_deref() == Some("completed") {
        Ok(())
    } else {
        Err("el programa no llegó a completarse".into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_whole_program_plays_through_with_simulated_agents_including_a_reinforcement() {
        super::run(&["--play-check".into(), "--wrong-level".into(), "1".into()])
            .expect("el recorrido completo termina");
    }
}
