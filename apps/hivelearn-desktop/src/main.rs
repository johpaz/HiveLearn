//! HiveLearn de escritorio: el juego del programa formativo, nativo. Todo corre en este proceso: el motor del
//! programa (`engine`) y los agentes, que llaman al modelo con el SDK de Rust (`sdk`).
//!
//! `hivelearn-desktop` abre la ventana: en Linux con GPUI y Bevy (`hivelearn-gpui`); en Windows y macOS, o con
//! `--rune`, con Rune (`hivelearn-ui`). `--scene <nombre>` abre una pantalla de ejemplo, sin datos ni red. `--shot salida.png` guarda una captura de la escena 3D sin ventana;
//! `--snap salida.png --scene <nombre>` (herramienta de Rune) guarda una pantalla completa con su interfaz;
//! `--play-check` juega un programa entero sin ventana.

mod demo;
mod playcheck;
mod school;
mod shot;
use hivelearn_agents::{config, hive_import, sdk};
use hivelearn_core::program;
use hivelearn_education::engine;
use hivelearn_game::game;
use hivelearn_render::render;
use hivelearn_ui::{app, input, stage, ui};

use app::{Event, Job, Screen, State};
use engine::core::Engine;
use rune::{AppSpec, KeyEvent, Tx};
use sdk::SdkLlm;
use std::sync::{Arc, Mutex, OnceLock};

static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
/// El motor del programa y el modelo que usan sus agentes (se crean al arrancar con ventana).
static ENGINE: OnceLock<(Engine, Arc<SdkLlm>)> = OnceLock::new();

fn post(event: Event) {
    EVENTS.lock().unwrap().push(event);
}

/// Carga la configuración, abre el almacén y retoma el programa en curso.
fn boot() {
    let dir = config::data_dir();
    let mut provider = match config::load(&dir, |name| std::env::var(name).ok()) {
        Ok(p) => p,
        Err(e) => return post(Event::Boot(Err(e))),
    };
    // Lo que ya está configurado en Hive: se ofrece en los ajustes y, si aquí aún no hay modelo, se adopta
    // (HiveAgents primero) para entrar directo.
    let sources = if provider.is_local() {
        vec![]
    } else {
        hive_import::hive_home()
            .map(|home| hive_import::read(&home))
            .unwrap_or_default()
    };
    if !provider.ready() {
        if let Some(found) = hive_import::preferred(&sources) {
            if config::save(&dir, &found).is_ok() {
                provider = found;
            }
        }
    }
    let llm = Arc::new(SdkLlm::new(provider.clone()));
    let engine = match Engine::open_store(dir.clone(), llm.clone()) {
        Ok(engine) => engine,
        Err(error) => return post(Event::Boot(Err(error))),
    };
    let profile = match engine.store.profile::<config::Profile>() {
        Ok(Some(profile)) => profile,
        Ok(None) => {
            let legacy = config::load_profile(&dir);
            if let Err(e) = engine.store.save_profile(&legacy) {
                return post(Event::Boot(Err(e)));
            }
            legacy
        }
        Err(error) => return post(Event::Boot(Err(error))),
    };
    match engine.history() {
        Ok(rows) => post(Event::History(rows)),
        Err(e) => return post(Event::Boot(Err(e))),
    }
    let active = engine.active();
    let _ = ENGINE.set((engine, llm));
    post(Event::Profile(profile));
    post(Event::Provider(provider));
    post(Event::HiveSources(sources));
    post(Event::Boot(Ok(active)));
}

/// Ejecuta un trabajo contra el motor. Bloquea mientras el modelo responde: va en su propio hilo.
fn perform(engine: &Engine, llm: &SdkLlm, job: Job) -> Event {
    match job {
        Job::Start(_) | Job::School(_) | Job::Study => {
            Event::School(Err("Institución no disponible".into()))
        }
        Job::Manage(a) => hivelearn_ui::local::execute(a),
        Job::Research(task) => Event::Research(if llm.is_local() {
            hivelearn_research::Library::open(&engine.library_path())
                .and_then(|lib| lib.run(task, llm))
        } else {
            Err("La biblioteca requiere IA local".into())
        }),
        Job::Guidance {
            id,
            objective,
            response,
            step,
        } => {
            let result = if llm.is_local() {
                hivelearn_research::guide(llm, &objective, &response, step)
            } else {
                Err("Activa un modelo local".into())
            };
            Event::Guidance(id, result)
        }
        Job::OpenReport(input, reference) => Event::Opened(if llm.is_local() {
            engine.open_report(&input, Some(&reference))
        } else {
            Err("La investigación se mantiene en este equipo".into())
        }),
        Job::Open(intent) => Event::Opened(engine.open(&intent)),
        Job::Material { program, node } => {
            let result = engine.material(&program, &node);
            Event::Material(node, result)
        }
        Job::Answer {
            program,
            node,
            choice,
            open,
        } => {
            let result = engine.answer(&program, &node, choice, &open);
            Event::Answered(node, result)
        }
        Job::Checkpoint(program) => Event::Checkpoint(engine.checkpoint(&program)),
        Job::Prepare(program) => Event::Prepared(engine.prepare(&program)),
        Job::Close(program) => Event::Closed(engine.close(&program)),
        Job::SaveProvider(provider) => {
            let saved = config::save(&config::data_dir(), &provider);
            if saved.is_ok() {
                llm.set(provider);
            }
            Event::ProviderSaved(saved)
        }
        Job::SaveProfile(profile) => {
            if let Err(e) = engine.store.save_profile(&profile) {
                return Event::ProfileError(e);
            }
            Event::ProfileSaved
        }
    }
}

fn run(job: Job) {
    std::thread::spawn(move || {
        if let Job::Start(institution) = job {
            if institution {
                if let Err(e) = school::start() {
                    post(Event::Boot(Err(e)))
                }
            } else {
                boot()
            }
            return;
        }
        if let Job::Manage(action) = job {
            return post(hivelearn_ui::local::execute(action));
        }
        match school::dispatch(&job) {
            Ok(true) => return,
            Err(e) => return post(Event::School(Err(e))),
            Ok(false) => {}
        }
        if let Some((engine, llm)) = ENGINE.get() {
            let event = perform(engine, llm, job);
            if let Err(e) = school::record(&event) {
                post(Event::ProfileError(e))
            }
            post(event);
        }
    });
}

fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    // En el juego la vista se rehace a unos 30 fps para que la etiqueta siga a la abeja; fuera, basta con menos.
    tx.wake_after(std::time::Duration::from_millis(
        if s.screen == Screen::Game { 33 } else { 150 },
    ));
    tick(s, t)
}

/// Aplica los resultados que llegaron y lanza los trabajos pendientes. Devuelve si hay que redibujar.
fn tick(s: &mut State, t: f64) -> bool {
    s.now = t;
    let events: Vec<Event> = std::mem::take(&mut *EVENTS.lock().unwrap());
    let status = hivelearn_inference::status();
    let changed =
        status != s.local.runtime || s.local.pending || !events.is_empty() || !s.jobs.is_empty();
    s.local.runtime = status;
    if s.screen == Screen::Settings && s.local.hardware.threads == 0 {
        s.local.hardware = hivelearn_models::hardware();
        if !s.provider.is_local() {
            s.local.context = hivelearn_ui::local::CONTEXTS
                .iter()
                .position(|v| *v == s.local.hardware.context())
                .unwrap_or(2)
        }
    }
    for event in events {
        s.apply(event);
    }
    for job in std::mem::take(&mut s.jobs) {
        run(job);
    }
    changed || s.screen == Screen::Settings || matches!(s.screen, Screen::Game | Screen::Generating)
}

fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    input::key_down(s, ev)
}

// ── escenas para capturas (`--snap salida.png --scene <nombre>`) ──

fn scene_settings(s: &mut State) {
    s.screen = Screen::Settings;
    s.pick_preset(1);
    s.model.text = "gemini-3.8-flash".into();
    s.key.text = "clave-de-ejemplo".into();
}
fn scene_settings_hive(s: &mut State) {
    let source =
        |id: &str, name: &str, kind: &str, url: &str, models: &[&str]| hive_import::Source {
            id: id.into(),
            name: name.into(),
            provider: config::Provider {
                kind: kind.into(),
                base_url: url.into(),
                api_key: "clave-de-ejemplo".into(),
                structured: kind == "gemini",
                ..Default::default()
            },
            models: models
                .iter()
                .map(|m| (m.to_string(), Some(32768)))
                .collect(),
        };
    s.screen = Screen::Settings;
    s.apply(Event::HiveSources(vec![
        source(
            "hiveagents",
            "HiveAgents",
            "hiveagents",
            "https://llm.hiveagents.io/v1",
            &["modelo-local-a.gguf", "modelo-local-b.gguf"],
        ),
        source(
            "deepseek",
            "DeepSeek",
            "openai_compatible",
            "https://api.deepseek.com/v1",
            &["deepseek-chat"],
        ),
        source(
            "gemini",
            "Gemini",
            "gemini",
            "https://generativelanguage.googleapis.com/v1beta",
            &["gemini-flash"],
        ),
    ]));
    s.pick_hive(0);
}
fn scene_intent(s: &mut State) {
    s.screen = Screen::Intent;
    s.topic.text = "Consultas SQL para el reporte semanal".into();
    s.goal.text = "Armar el reporte de ventas".into();
}
fn scene_generating(s: &mut State) {
    scene_intent(s);
    s.screen = Screen::Generating;
    s.now = 47.0;
}
fn scene_game(s: &mut State) {
    s.apply(Event::Boot(Ok(Some(demo::program()))));
    s.jobs.clear();
    s.material.insert("r2".into(), "Una columna es cada dato que guarda la tabla: nombre, fecha, total. En SELECT eliges cuáles quieres ver y en qué orden; con AS les das un nombre más claro para el reporte.".into());
    s.choice = Some(1);
    s.result = Some((
        false,
        Some("Fíjate en qué parte de la consulta decide las columnas.".into()),
    ));
}
/// La misma celda con una explicación larga: comprueba que el panel se desplaza en vez de salirse de la ventana.
fn scene_game_long(s: &mut State) {
    scene_game(s);
    let text = s.material["r2"].clone();
    s.material
        .insert("r2".into(), [text.as_str(); 5].join("\n\n"));
}
fn scene_gate(s: &mut State) {
    scene_game(s);
    if let Some(p) = &mut s.program {
        p.level_progress.attempted = p.level_progress.total;
    }
    let p = s.program.clone().unwrap();
    s.apply(Event::Prepared(Ok(p)));
    s.select(Some("gate:1".into()));
    s.message = Some((
        app::Tone::Info,
        "Vamos a reforzar antes de seguir. Tu programa se adaptó: nuevo refuerzo «Refuerzo»."
            .into(),
    ));
    s.jobs.clear();
}
fn scene_closed(s: &mut State) {
    let mut p = demo::program();
    p.status = "closed".into();
    p.close_reason = Some("completed".into());
    p.final_score = Some(92.0);
    p.validation = "pending_review".into();
    s.apply(Event::Boot(Ok(Some(p))));
    s.jobs.clear();
}
fn scene_boot_error(s: &mut State) {
    s.boot_error = Some("No se pudo abrir la carpeta de datos de HiveLearn.".into());
}

/// Pantallas de ejemplo, por nombre.
const SCENES: &[(&str, fn(&mut State))] = &[
    ("local", |s| {
        s.screen = Screen::Settings;
        s.local.catalog = true;
        s.local.hardware = hivelearn_models::hardware()
    }),
    ("library", |s| s.screen = Screen::Library),
    ("welcome", |s| s.screen = Screen::Welcome),
    ("school", |s| s.screen = Screen::School),
    ("settings", scene_settings),
    ("settings-hive", scene_settings_hive),
    ("intent", scene_intent),
    ("generating", scene_generating),
    ("game", scene_game),
    ("game-long", scene_game_long),
    ("gate", scene_gate),
    ("closed", scene_closed),
    ("boot-error", scene_boot_error),
];

/// Pantalla de ejemplo pedida con `--scene`, si la hay.
fn example(args: &[String]) -> Option<&str> {
    let i = args.iter().position(|a| a == "--scene")?;
    args.get(i + 1).map(String::as_str)
}

/// Abre la ventana de GPUI, salvo que se pida Rune o una de sus herramientas. Devuelve si la abrió.
#[cfg(target_os = "linux")]
fn open_gpui(args: &[String]) -> bool {
    if is_headless(args) || args.iter().any(|a| a == "--rune") {
        return false;
    }
    let mut state = State::default();
    let Some(name) = example(args) else {
        hivelearn_gpui::run(
            state,
            |s, t| {
                tick(s, t);
            },
            true,
        );
        return true;
    };
    let Some((_, setup)) = SCENES.iter().find(|(n, _)| *n == name) else {
        let names: Vec<_> = SCENES.iter().map(|s| s.0).collect();
        eprintln!("No existe la pantalla «{name}». Hay: {}", names.join(", "));
        std::process::exit(1)
    };
    setup(&mut state);
    state.jobs.clear();
    // Los trabajos de una pantalla de ejemplo se descartan: no tocan el disco ni la red.
    hivelearn_gpui::run(state, |s, _| s.jobs.clear(), false);
    true
}
#[cfg(not(target_os = "linux"))]
fn open_gpui(_: &[String]) -> bool {
    false
}

/// Las herramientas sin ventana de Rune terminan el proceso sin tocar el disco ni la red.
fn is_headless(args: &[String]) -> bool {
    args.iter().any(|a| {
        ["--snap", "--script", "--trace", "--strip"]
            .iter()
            .any(|f| a == f || a.starts_with(&format!("{f}=")))
    })
}

fn local_check(id: &str, benchmark: bool) -> Result<(), String> {
    use hivelearn_education::engine::llm::{explanation_schema, Llm};
    if benchmark {
        println!("{}", hivelearn_inference::calibrate(id)?.text);
        return Ok(());
    }
    let context = hivelearn_models::hardware().context();
    let llm = SdkLlm::new(config::Provider::local(id, context));
    let result = llm.complete(
        "Eres un tutor. Responde en español con un objeto JSON.",
        "Explica el concepto de fracción en una frase y un ejemplo breve.",
        "explicacion_v1",
        &explanation_schema(),
        256,
    )?;
    println!("{result}");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args
        .iter()
        .position(|a| a == "--local-check" || a == "--benchmark")
    {
        if let Err(e) = local_check(
            args.get(i + 1).map(String::as_str).unwrap_or("qwen3-8b"),
            args[i] == "--benchmark",
        ) {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    if args.iter().any(|a| a == "--shot") {
        if let Err(e) = shot::run(&args) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--providers") {
        // Lo que ofrece la Hive instalada (sin mostrar las claves).
        let sources = hive_import::hive_home()
            .map(|home| hive_import::read(&home))
            .unwrap_or_default();
        if sources.is_empty() {
            println!("No se encontraron proveedores utilizables en Hive.");
        }
        for s in sources {
            let models: Vec<&str> = s.models.iter().map(|(id, _)| id.as_str()).collect();
            println!(
                "{} ({}) · {} · {} · clave: {} · modelos: {}",
                s.id,
                s.name,
                s.provider.kind,
                s.provider.base_url,
                if s.provider.api_key.is_empty() {
                    "no"
                } else {
                    "sí"
                },
                models.join(", ")
            );
        }
        return;
    }
    if args.iter().any(|a| a == "--play-check") {
        if let Err(e) = playcheck::run(&args) {
            eprintln!("play-check: {e}");
            std::process::exit(1);
        }
        return;
    }
    if !is_headless(&args) && example(&args).is_none() {
        if args.iter().any(|a| a == "--institution") {
            if let Err(e) = school::start() {
                post(Event::Boot(Err(e)))
            }
        } else if args.iter().any(|a| a == "--personal") {
            boot()
        } else {
            post(Event::Welcome)
        }
    }
    if open_gpui(&args) {
        return;
    }
    let app = rune::App::new(AppSpec::<State> {
        scenes: SCENES,
        poll: Some(poll),
        on_key: Some(on_key),
        min_size: Some((960.0, 600.0)),
        ..AppSpec::new("HiveLearn", (1280.0, 760.0), State::default, ui::view)
    })
    .compositor(stage::Stage::new(!is_headless(&args)));
    app.run();
}
