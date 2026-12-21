use crate::{
    app::{Event, Job, Screen, State},
    config::Provider,
};
use hivelearn_models::{hardware, model, Hardware};
use hivelearn_research::{LibraryView, Task};
use rune::TextEdit;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Install(String, Option<String>),
    Remove(String),
    Bench(String),
    Unload,
}

pub fn execute(action: Action) -> Event {
    let run = || -> Result<String, String> {
        match action {
            Action::Install(id, path) => {
                let m = model(&id)?;
                m.install(path.as_deref().map(std::path::Path::new))?;
                let r = hivelearn_inference::calibrate(&id)?;
                Ok(format!("Instalado · {}", r.text))
            }
            Action::Remove(id) => {
                hivelearn_inference::unload()?;
                model(&id)?.remove()?;
                Ok("Modelo eliminado".into())
            }
            Action::Bench(id) => Ok(hivelearn_inference::calibrate(&id)?.text),
            Action::Unload => {
                hivelearn_inference::unload()?;
                Ok("Memoria liberada".into())
            }
        }
    };
    Event::Managed(run(), hardware())
}
pub struct Local {
    pub catalog: bool,
    pub pending: bool,
    pub info: Option<Result<String, String>>,
    pub hardware: Hardware,
    pub path: TextEdit,
    pub question: TextEdit,
    pub view: LibraryView,
    pub citation: Option<usize>,
    pub confirm: String,
    pub reference: Option<String>,
    pub saved: Option<Provider>,
    pub context: usize,
    pub runtime: Option<String>,
    pub feedback: Option<(String, String)>,
    pub attempts: usize,
}
impl Default for Local {
    fn default() -> Self {
        Self {
            catalog: false,
            pending: false,
            info: None,
            hardware: Hardware::default(),
            path: TextEdit::new(""),
            question: TextEdit::new(""),
            view: LibraryView::default(),
            citation: None,
            confirm: String::new(),
            reference: None,
            saved: None,
            context: 2,
            runtime: None,
            feedback: None,
            attempts: 0,
        }
    }
}
pub const CONTEXTS: [u32; 4] = [4096, 8192, 16384, 32768];
impl State {
    pub fn manage(&mut self, a: Action) {
        if self.local.pending || self.saving {
            return;
        }
        self.local.confirm.clear();
        self.local.pending = true;
        self.local.info = None;
        self.jobs.push(Job::Manage(a));
    }
    pub fn activate(&mut self, id: &str) {
        if self.local.pending || self.saving || !model(id).is_ok_and(|m| m.installed()) {
            return;
        }
        let p = Provider::local(id, CONTEXTS[self.local.context]);
        self.saving = true;
        self.settings_error = None;
        self.jobs.push(Job::SaveProvider(p.clone()));
        self.local.saved = Some(p);
    }
    pub fn research(&mut self, task: Task) {
        if self.local.pending || !self.provider.is_local() {
            return;
        }
        self.local.pending = true;
        self.local.citation = None;
        self.local.info = None;
        self.local.confirm.clear();
        self.jobs.push(Job::Research(task))
    }
    pub fn open_library(&mut self) {
        if self.provider.is_local() {
            self.screen = Screen::Library;
            self.local.path = TextEdit::new("");
            self.research(Task::List)
        }
    }
    pub fn from_report(&mut self) {
        if let Some(a) = &self.local.view.answer {
            self.topic = TextEdit::new(&a.query.chars().take(120).collect::<String>());
            self.goal = TextEdit::new("Aplicar y comprobar los hallazgos de mi investigación");
            self.local.reference = Some(a.text.chars().take(2400).collect());
            self.screen = Screen::Intent
        }
    }
    pub fn guidance(&mut self) {
        if self.local.pending || !self.provider.is_local() {
            return;
        }
        let Some(p) = &self.program else { return };
        let Some(id) = &self.game.selected else {
            return;
        };
        let Some(n) = p.node(id) else { return };
        self.local.pending = true;
        self.local.attempts += 1;
        self.jobs.push(Job::Guidance {
            id: id.clone(),
            objective: n.objective.clone(),
            response: self.open.text.chars().take(600).collect(),
            step: self.local.attempts,
        });
    }
}
