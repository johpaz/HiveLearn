use super::{config, post, program, Engine, Event, Job, SdkLlm, ENGINE};
use hivelearn_storage::school::{Report, Role, School};
use std::sync::{Arc, Mutex, OnceLock};

static SCHOOL: OnceLock<Mutex<School>> = OnceLock::new();
fn dir() -> std::path::PathBuf {
    config::data_dir().join("institution")
}
pub fn start() -> Result<(), String> {
    let school = School::open(&dir().join("db"))?;
    let d = school.dashboard()?;
    SCHOOL
        .set(Mutex::new(school))
        .map_err(|_| "Ya hay una institución abierta")?;
    post(Event::School(Ok(d)));
    Ok(())
}
fn report(p: &program::Program) -> Report {
    Report {
        student: String::new(),
        program: p.id.clone(),
        topic: p.intent.topic.clone(),
        score: p.final_score,
        mastered: p.progress.values().filter(|v| v.mastered).count(),
        total: p.levels.iter().map(|l| l.nodes.len()).sum(),
        review: String::new(),
    }
}
pub fn record(event: &Event) -> Result<(), String> {
    let Some(lock) = SCHOOL.get() else {
        return Ok(());
    };
    let program = match event {
        Event::Closed(Ok(p)) => p,
        Event::Checkpoint(Ok(c)) if c.program.closed() => &c.program,
        _ => return Ok(()),
    };
    lock.lock().unwrap().record(report(program))
}
pub fn dispatch(job: &Job) -> Result<bool, String> {
    let Some(lock) = SCHOOL.get() else {
        return Ok(false);
    };
    let mut school = lock.lock().unwrap();
    match job {
        Job::School(command) => {
            if ENGINE.get().is_some() {
                return Err("Cierra la aplicación antes de cambiar de alumno".into());
            }
            let d = school.run(command.clone())?;
            if d.user.as_ref().is_some_and(|u| u.role == Role::Admin) {
                post(Event::Provider(config::load(&dir(), |_| None)?));
            }
            post(Event::School(Ok(d)));
        }
        Job::SaveProvider(provider) => {
            let saved = if school.user()?.role == Role::Admin {
                config::save(&dir(), provider)
            } else {
                Err("Se necesita una cuenta de administrador".into())
            };
            post(Event::ProviderSaved(saved));
        }
        Job::Study => {
            let u = school.user()?;
            if u.role != Role::Student {
                return Err("Se necesita una cuenta de alumno".into());
            }
            let mut provider = config::load(&dir(), |k| std::env::var(k).ok())?;
            if !provider.ready() {
                return Err("El administrador debe configurar el modelo de la institución".into());
            }
            let llm = Arc::new(SdkLlm::new(provider.clone()));
            provider.api_key.clear();
            provider.headers.clear();
            let engine = Engine::open_store(dir().join("students").join(&u.name), llm.clone())?;
            let profile = engine.store.profile()?.unwrap_or_else(|| config::Profile {
                name: u.name.clone(),
                ..Default::default()
            });
            let history = engine.history()?;
            for p in &history {
                school.record(report(p))?;
            }
            let active = engine.active();
            ENGINE
                .set((engine, llm))
                .map_err(|_| "Ya hay una sesión en curso")?;
            post(Event::History(history));
            post(Event::Provider(provider));
            post(Event::Profile(profile));
            post(Event::Boot(Ok(active)));
        }
        _ => return Ok(false),
    }
    Ok(true)
}
