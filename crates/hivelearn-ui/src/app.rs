//! Estado de la app y sus reglas: pantallas, formulario de intención, celda abierta, respuestas y compuerta.
//! No llama al motor ni al modelo: cada acción deja un `Job` en la cola y los resultados vuelven como `Event`.
//! Así toda la lógica se prueba sin modelo ni ventana.

use crate::config::{Provider, PRESETS};
use crate::game::layout::{self, build_world, CellKind, Visual};
use crate::game::world::GameWorld;
use crate::hive_import::Source;
use crate::program::{
    AnswerResult, CheckpointResult, Decision, IntentInput, LevelKind, Material, Program,
};
use hivelearn_storage::school::{Command, Dashboard, Role};
use rune::TextEdit;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Library,
    Welcome,
    School,
    Boot,
    /// Elegir proveedor, modelo y clave.
    Settings,
    Intent,
    Generating,
    Game,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Success,
    Error,
}

/// Trabajo de red pendiente: lo ejecuta un hilo y contesta con un `Event`.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Manage(crate::local::Action),
    Research(hivelearn_research::Task),
    Guidance {
        id: String,
        objective: String,
        response: String,
        step: usize,
    },
    OpenReport(IntentInput, String),
    Start(bool),
    School(Command),
    Study,
    Open(IntentInput),
    Material {
        program: String,
        node: String,
    },
    Answer {
        program: String,
        node: String,
        choice: usize,
        open: String,
    },
    Checkpoint(String),
    Prepare(String),
    Close(String),
    SaveProvider(Provider),
    SaveProfile(crate::config::Profile),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Managed(Result<String, String>, hivelearn_models::Hardware),
    Research(Result<hivelearn_research::LibraryView, String>),
    Guidance(String, Result<String, String>),
    Welcome,
    School(Result<Dashboard, String>),
    History(Vec<Program>),
    /// La configuración guardada del proveedor de modelos (llega antes que `Boot`).
    Provider(Provider),
    ProviderSaved(Result<(), String>),
    /// Proveedores ya configurados en Hive, listos para elegir en los ajustes.
    HiveSources(Vec<Source>),
    /// El motor está listo: el programa en curso, si lo hay.
    Boot(Result<Option<Program>, String>),
    Opened(Result<Program, String>),
    Material(String, Result<Material, String>),
    Answered(String, Result<AnswerResult, String>),
    Checkpoint(Result<CheckpointResult, String>),
    Prepared(Result<Program, String>),
    Closed(Result<Program, String>),
    /// El perfil guardado del alumno (nombre, color de la abeja, silencio).
    Profile(crate::config::Profile),
    ProfileSaved,
    ProfileError(String),
}

pub const MINUTES: [u32; 4] = [15, 30, 45, 60];
pub const ENERGY: [(&str, &str); 3] = [("baja", "Baja"), ("media", "Media"), ("alta", "Alta")];
pub const PRIOR: [(&str, &str); 3] = [
    ("ninguno", "Nada, empiezo de cero"),
    ("algo", "Algo"),
    ("bastante", "Bastante"),
];
pub const STYLE: [(&str, &str); 4] = [
    ("balanceado", "Un poco de todo"),
    ("visual", "Visual"),
    ("lectura", "Leyendo"),
    ("retos", "Con retos"),
];

pub struct State {
    pub local: crate::local::Local,
    pub dashboard: Dashboard,
    pub account: TextEdit,
    pub password: TextEdit,
    pub school_value: TextEdit,
    pub pending_school: bool,
    pub history: Vec<Program>,
    pub show_history: bool,
    pub screen: Screen,
    pub boot_error: Option<String>,
    // ── proveedor de modelos ──
    pub provider: Provider,
    pub url: TextEdit,
    pub model: TextEdit,
    pub overrides: [TextEdit; 3],
    pub key: TextEdit,
    pub settings_error: Option<String>,
    pub hive: Vec<Source>,
    /// Proveedor de Hive elegido en los ajustes (para mostrar sus modelos).
    pub hive_pick: Option<usize>,
    pub saving: bool,
    // ── intención ──
    pub topic: TextEdit,
    pub goal: TextEdit,
    pub minutes: usize,
    pub energy: usize,
    pub prior: usize,
    pub style: usize,
    pub form_error: Option<String>,
    /// Segundos de reloj (los pone `poll`): para mostrar cuánto lleva la generación.
    pub now: f64,
    pub waiting_since: f64,
    // ── juego ──
    pub program: Option<Program>,
    pub game: GameWorld,
    pub material: HashMap<String, String>,
    loading: HashSet<String>,
    pub choice: Option<usize>,
    pub open: TextEdit,
    /// Nombre del alumno (va sobre su abeja) y color elegido.
    pub player: TextEdit,
    pub avatar_color: usize,
    /// Último recorrido del arrastre con el que se gira la cámara.
    pub drag_last: (f32, f32),
    /// Resultado de la última respuesta en la celda abierta: acierto y pista.
    pub result: Option<(bool, Option<String>)>,
    pub answering: bool,
    pub gate_busy: bool,
    pub preparing: bool,
    pub closing: bool,
    pub confirm_close: bool,
    pub message: Option<(Tone, String)>,
    checkpoint_note: Option<(Tone, String)>,
    /// Tamaño del lienzo en puntos (lo anota el compositor).
    pub viewport: (f32, f32),
    pub jobs: Vec<Job>,
}

impl Default for State {
    fn default() -> Self {
        State {
            local: Default::default(),
            dashboard: Dashboard::default(),
            account: TextEdit::new(""),
            password: TextEdit::new("").secure(),
            school_value: TextEdit::new(""),
            pending_school: false,
            history: vec![],
            show_history: false,
            screen: Screen::Boot,
            boot_error: None,
            provider: Provider::default(),
            url: TextEdit::new(""),
            model: TextEdit::new(""),
            overrides: std::array::from_fn(|_| TextEdit::new("")),
            key: TextEdit::new("").secure(),
            settings_error: None,
            hive: Vec::new(),
            hive_pick: None,
            saving: false,
            topic: TextEdit::new(""),
            goal: TextEdit::new(""),
            minutes: 1,
            energy: 1,
            prior: 0,
            style: 0,
            form_error: None,
            now: 0.0,
            waiting_since: 0.0,
            program: None,
            game: GameWorld::default(),
            material: HashMap::new(),
            loading: HashSet::new(),
            choice: None,
            open: TextEdit::new(""),
            player: TextEdit::new(""),
            avatar_color: 0,
            drag_last: (0.0, 0.0),
            result: None,
            answering: false,
            gate_busy: false,
            preparing: false,
            closing: false,
            confirm_close: false,
            message: None,
            checkpoint_note: None,
            viewport: (1280.0, 760.0),
            jobs: Vec::new(),
        }
    }
}

/// Cierra con punto una frase que viene del servidor y puede no traerlo.
fn sentence(text: &str) -> String {
    let t = text.trim();
    if t.ends_with(['.', '!', '?', '…']) {
        t.to_string()
    } else {
        format!("{t}.")
    }
}

impl State {
    pub fn busy(&self) -> bool {
        self.answering || self.gate_busy || self.preparing || self.closing
    }

    pub fn selected_cell(&self) -> Option<&layout::Cell> {
        self.game.world()?.cell(self.game.selected.as_deref()?)
    }

    /// ¿Ya se intentaron todas las celdas del nivel en curso?
    pub fn all_attempted(&self) -> bool {
        self.program.as_ref().is_some_and(|p| {
            p.level().is_some_and(|l| !l.nodes.is_empty())
                && p.level_progress.attempted == p.level_progress.total
        })
    }

    /// El nivel en curso aún no tiene contenido: hay que pedir a los agentes que lo preparen.
    pub fn needs_content(&self) -> bool {
        self.program
            .as_ref()
            .is_some_and(|p| !p.closed() && p.level().is_some_and(|l| l.nodes.is_empty()))
    }

    // ── proveedor de modelos ───────────────────────────────────────────────────────────────────

    fn load_provider(&mut self, provider: Provider) {
        self.local.catalog = provider.is_local() || !provider.ready();
        self.local.context = crate::local::CONTEXTS
            .iter()
            .position(|c| Some(*c as u64) == provider.context_window)
            .unwrap_or_else(|| {
                if self.local.hardware.total > 0 {
                    crate::local::CONTEXTS
                        .iter()
                        .position(|c| *c == self.local.hardware.context())
                        .unwrap_or(2)
                } else {
                    2
                }
            });
        self.overrides = std::array::from_fn(|i| TextEdit::new(&provider.agent_models[i]));
        self.url.text = provider.base_url.clone();
        self.model.text = provider.model.clone();
        self.key.text = provider.api_key.clone();
        self.provider = provider;
    }

    pub fn school(&mut self, cmd: Command) {
        if self.pending_school {
            return;
        }
        self.pending_school = true;
        self.form_error = None;
        self.jobs.push(Job::School(cmd));
    }
    pub fn school_submit(&mut self) {
        let n = self.account.text.clone();
        let password = std::mem::take(&mut self.password.text);
        self.password = TextEdit::new("").secure();
        self.school(if self.dashboard.user.is_some() {
            Command::Create(n, password)
        } else {
            Command::Login(self.school_value.text.clone(), n, password)
        });
    }
    pub fn study(&mut self, topic: String) {
        if self.pending_school {
            return;
        }
        self.topic.text = topic;
        self.pending_school = true;
        self.jobs.push(Job::Study);
    }
    pub fn open_settings(&mut self) {
        if self
            .dashboard
            .user
            .as_ref()
            .is_some_and(|u| u.role != Role::Admin)
        {
            return;
        }
        if matches!(self.screen, Screen::Intent | Screen::Game) && !self.busy() {
            let current = self.provider.clone();
            self.load_provider(current);
            self.settings_error = None;
            self.screen = Screen::Settings;
        }
    }

    /// A dónde se vuelve al salir de los ajustes.
    fn after_settings(&self) -> Screen {
        if self.dashboard.user.is_some() {
            Screen::School
        } else if self.program.is_some() {
            Screen::Game
        } else {
            Screen::Intent
        }
    }

    pub fn cancel_settings(&mut self) {
        if self.screen == Screen::Settings
            && (self.provider.ready() || self.dashboard.user.is_some())
            && !self.saving
        {
            self.screen = self.after_settings();
        }
    }

    /// Usa un proveedor ya configurado en Hive (con su clave) y, de entrada, su modelo activo.
    pub fn pick_hive(&mut self, index: usize) {
        let Some(provider) = self.hive.get(index).and_then(|s| s.with_model(None)) else {
            return;
        };
        self.load_provider(provider);
        self.hive_pick = Some(index);
        self.settings_error = None;
    }

    pub fn pick_hive_model(&mut self, model: usize) {
        let Some(source) = self.hive_pick.and_then(|i| self.hive.get(i)) else {
            return;
        };
        let Some(provider) = source
            .models
            .get(model)
            .and_then(|(id, _)| source.with_model(Some(id)))
        else {
            return;
        };
        self.load_provider(provider);
    }

    pub fn pick_preset(&mut self, index: usize) {
        let Some(preset) = PRESETS.get(index) else {
            return;
        };
        self.hive_pick = None;
        if self.provider.is_local() {
            self.model = TextEdit::new("");
            self.local.reference = None;
        }
        self.provider.apply_preset(index);
        self.key = TextEdit::new("").secure();
        self.overrides = std::array::from_fn(|_| TextEdit::new(""));
        self.url.text = preset.base_url.into();
    }

    pub fn save_settings(&mut self) {
        if self.screen != Screen::Settings || self.saving {
            return;
        }
        if self.url.text.trim() != self.provider.base_url
            && (!self.provider.headers.is_empty()
                || (!self.key.text.is_empty() && self.key.text == self.provider.api_key))
        {
            self.key = TextEdit::new("").secure();
            self.provider.headers.clear();
            self.settings_error =
                Some("Cambió la dirección. Confirma la clave para el nuevo servidor.".into());
            return;
        }
        let draft = Provider {
            agent_models: std::array::from_fn(|i| self.overrides[i].text.trim().into()),
            base_url: self.url.text.trim().into(),
            model: self.model.text.trim().into(),
            api_key: self.key.text.trim().into(),
            ..self.provider.clone()
        };
        self.settings_error = draft.missing().map(str::to_string).or_else(|| {
            let needs_key = draft.preset().is_some_and(|i| PRESETS[i].needs_key);
            (needs_key && draft.api_key.is_empty())
                .then(|| "Este proveedor pide una clave de API.".to_string())
        });
        if self.settings_error.is_none() {
            self.jobs.push(Job::SaveProvider(draft));
            self.saving = true;
        }
    }

    // ── intención ──────────────────────────────────────────────────────────────────────────────

    pub fn submit_intent(&mut self) {
        if self.screen != Screen::Intent {
            return;
        }
        let (topic, goal) = (
            self.topic.text.trim().to_string(),
            self.goal.text.trim().to_string(),
        );
        let count = |s: &str| s.chars().count();
        self.form_error = if count(&topic) < 2 || count(&topic) > 120 {
            Some("Escribe el tema que quieres aprender (de 2 a 120 letras).".into())
        } else if count(&goal) < 2 || count(&goal) > 200 {
            Some("Cuenta para qué lo quieres (de 2 a 200 letras).".into())
        } else {
            None
        };
        if self.form_error.is_some() {
            return;
        }
        let input = IntentInput {
            topic,
            goal,
            minutes: MINUTES[self.minutes],
            energy: ENERGY[self.energy].0.into(),
            prior_knowledge: PRIOR[self.prior].0.into(),
            style: STYLE[self.style].0.into(),
        };
        if let Some(reference) = self
            .local
            .reference
            .as_ref()
            .filter(|_| self.provider.is_local())
        {
            self.jobs.push(Job::OpenReport(input, reference.clone()))
        } else {
            self.jobs.push(Job::Open(input))
        }
        self.save_profile();
        self.screen = Screen::Generating;
        self.waiting_since = self.now;
    }

    fn profile(&self) -> crate::config::Profile {
        crate::config::Profile {
            name: self.player.text.trim().to_string(),
            color: self.avatar_color,
            muted: self.game.muted,
            no_music: !self.game.music,
        }
    }

    /// Lleva el personaje al juego y lo guarda para la próxima vez.
    pub fn save_profile(&mut self) {
        let profile = self.profile();
        self.game.set_avatar(&profile.name, profile.color);
        self.jobs.push(Job::SaveProfile(profile));
    }

    pub fn pick_avatar(&mut self, color: usize) {
        self.avatar_color = color;
        let name = self.player.text.clone();
        self.game.set_avatar(&name, color);
    }

    pub fn toggle_mute(&mut self) {
        // Tres pasos: todo → sin música → silencio.
        (self.game.music, self.game.muted) = match (self.game.music, self.game.muted) {
            (true, false) => (false, false),
            (false, false) => (false, true),
            _ => (true, false),
        };
        self.save_profile();
    }

    fn load_profile(&mut self, profile: crate::config::Profile) {
        self.player = TextEdit::new(&profile.name);
        self.avatar_color = profile
            .color
            .min(crate::game::world::AVATAR_COLORS.len() - 1);
        self.game.muted = profile.muted;
        self.game.music = !profile.no_music;
        self.game.set_avatar(&profile.name, self.avatar_color);
    }

    // ── juego ──────────────────────────────────────────────────────────────────────────────────

    /// Aplica el estado que mandó el servidor y anuncia lo que el plan cambió.
    fn set_program(&mut self, program: Program) {
        let world = build_world(&program);
        let diff = layout::diff_worlds(self.game.world(), &world);
        let adapted = layout::adaptation_notice(&diff, &world);
        let note = self.checkpoint_note.take();
        if note.is_some() || adapted.is_some() {
            let tone = note.as_ref().map_or(Tone::Info, |n| n.0);
            let text: Vec<String> = note.iter().map(|n| sentence(&n.1)).chain(adapted).collect();
            self.message = Some((tone, text.join(" ")));
        }
        self.game.set_world(world);
        self.screen = if program.closed() {
            Screen::Closed
        } else {
            Screen::Game
        };
        self.program = Some(program);
        // La celda abierta dejó de existir (el plan cambió): se suelta.
        if self
            .game
            .selected
            .as_deref()
            .is_some_and(|id| self.game.world().is_some_and(|w| w.cell(id).is_none()))
        {
            self.select(None);
        }
        if self.game.selected.is_none() && self.screen == Screen::Game {
            self.select_first_pending();
        }
    }

    /// Al abrir, apunta al primer nodo pendiente del nivel activo.
    fn select_first_pending(&mut self) {
        let Some(program) = &self.program else { return };
        let first = self
            .game
            .world()
            .and_then(|w| {
                w.cells.iter().find(|c| {
                    c.level == program.current_level
                        && c.kind == CellKind::Node
                        && c.real
                        && c.visual != Visual::Mastered
                })
            })
            .map(|c| c.id.clone());
        if first.is_some() {
            self.select(first);
        }
    }

    pub fn select(&mut self, id: Option<String>) {
        if id != self.game.selected {
            self.local.feedback = None;
            self.local.attempts = 0
        }
        if self.game.selected != id {
            self.choice = None;
            self.result = None;
            self.open.clear();
            self.open.focused = false;
        }
        self.game.select(id.clone());
        let (Some(id), Some(program)) = (id, &self.program) else {
            return;
        };
        let is_node = program.node(&id).is_some();
        if is_node && !self.material.contains_key(&id) && self.loading.insert(id.clone()) {
            self.jobs.push(Job::Material {
                program: program.id.clone(),
                node: id,
            });
        }
    }

    /// Abre la celda que la abeja tiene cerca (E, Enter o Espacio).
    pub fn interact(&mut self) {
        if self.screen != Screen::Game {
            return;
        }
        if let Some(id) = self.game.focused.clone() {
            if self.game.selected.as_deref() != Some(id.as_str()) {
                self.select(Some(id));
            } else if self
                .selected_cell()
                .is_some_and(|c| c.kind == CellKind::Gate)
            {
                self.open_gate();
            } else if self.choice.is_some() {
                self.submit_answer();
            }
        }
    }

    pub fn choose(&mut self, option: usize) {
        let Some(cell) = self.selected_cell() else {
            return;
        };
        let Some(node) = self.program.as_ref().and_then(|p| p.node(&cell.id)) else {
            return;
        };
        if option < node.question.options.len() && cell.visual != Visual::Mastered && !self.busy() {
            self.choice = Some(option);
        }
    }

    pub fn submit_answer(&mut self) {
        let (Some(choice), Some(program), false) = (self.choice, &self.program, self.busy()) else {
            return;
        };
        let Some(cell) = self
            .selected_cell()
            .filter(|c| c.kind == CellKind::Node && c.visual != Visual::Mastered)
        else {
            return;
        };
        self.jobs.push(Job::Answer {
            program: program.id.clone(),
            node: cell.id.clone(),
            choice,
            open: self.open.text.trim().to_string(),
        });
        self.answering = true;
        self.message = None;
    }

    pub fn open_gate(&mut self) {
        let (Some(program), false, true) = (&self.program, self.busy(), self.all_attempted())
        else {
            return;
        };
        self.jobs.push(Job::Checkpoint(program.id.clone()));
        self.gate_busy = true;
        self.message = None;
        self.waiting_since = self.now;
    }

    pub fn prepare(&mut self) {
        let (Some(program), false, true) = (&self.program, self.busy(), self.needs_content())
        else {
            return;
        };
        self.jobs.push(Job::Prepare(program.id.clone()));
        self.preparing = true;
        self.message = None;
        self.waiting_since = self.now;
    }

    /// Cerrar la sesión de estudio pide confirmación: la primera pulsación pregunta, la segunda cierra.
    pub fn close(&mut self) {
        let (Some(program), false) = (&self.program, self.busy()) else {
            return;
        };
        if !self.confirm_close {
            self.confirm_close = true;
            return;
        }
        self.jobs.push(Job::Close(program.id.clone()));
        self.closing = true;
        self.confirm_close = false;
    }

    /// Tras un programa terminado: vuelve al formulario para crear otro.
    pub fn restart(&mut self) {
        let keep = (self.viewport, self.now);
        let quality = self.game.high_quality;
        let profile = self.profile();
        let (provider, hive, pick) = (
            self.provider.clone(),
            std::mem::take(&mut self.hive),
            self.hive_pick,
        );
        let mut history = std::mem::take(&mut self.history);
        if let Some(p) = self.program.take().filter(|p| p.closed()) {
            history.insert(0, p);
        }
        *self = State {
            dashboard: std::mem::take(&mut self.dashboard),
            history,
            screen: Screen::Intent,
            viewport: keep.0,
            now: keep.1,
            ..State::default()
        };
        self.load_provider(provider);
        self.hive = hive;
        self.hive_pick = pick;
        self.game.high_quality = quality;
        self.load_profile(profile);
    }

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Managed(result, hw) => {
                self.local.pending = false;
                self.local.info = Some(result);
                self.local.hardware = hw;
            }
            Event::Research(result) => {
                self.local.pending = false;
                match result {
                    Ok(v) => {
                        self.local.view = v;
                        self.local.path = TextEdit::new("")
                    }
                    Err(e) => self.local.info = Some(Err(e)),
                }
            }
            Event::Guidance(id, result) => {
                self.local.pending = false;
                self.local.feedback = Some((id, result.unwrap_or_else(|e| e)))
            }
            Event::Welcome => self.screen = Screen::Welcome,
            Event::History(rows) => self.history = rows,
            Event::School(result) => {
                self.pending_school = false;
                self.screen = Screen::School;
                match result {
                    Err(e) => self.form_error = Some(e),
                    Ok(d) => {
                        if d.user.is_none() {
                            *self = State {
                                screen: Screen::School,
                                viewport: self.viewport,
                                ..Default::default()
                            }
                        }
                        self.dashboard = d;
                        self.form_error = None;
                        self.account = TextEdit::new("");
                        self.school_value = TextEdit::new("");
                    }
                }
            }
            Event::Boot(Ok(Some(program))) => self.set_program(program),
            Event::Provider(provider) => self.load_provider(provider),
            Event::Profile(profile) => self.load_profile(profile),
            Event::ProfileSaved => {}
            Event::ProfileError(e) => self.form_error = Some(e),
            Event::HiveSources(sources) => {
                self.hive_pick = sources.iter().position(|s| {
                    s.provider.kind == self.provider.kind
                        && s.provider.base_url == self.provider.base_url
                });
                self.hive = sources;
            }
            Event::ProviderSaved(result) => {
                self.saving = false;
                if let Some(local) = self.local.saved.take() {
                    match result {
                        Ok(()) => {
                            self.load_provider(local);
                            self.screen = self.after_settings();
                        }
                        Err(e) => self.settings_error = Some(e),
                    }
                    return;
                }
                match result {
                    Ok(()) => {
                        self.provider = Provider {
                            agent_models: std::array::from_fn(|i| {
                                self.overrides[i].text.trim().into()
                            }),
                            base_url: self.url.text.trim().into(),
                            model: self.model.text.trim().into(),
                            api_key: self.key.text.trim().into(),
                            ..self.provider.clone()
                        };
                        self.form_error = None;
                        self.screen = self.after_settings();
                    }
                    Err(e) => self.settings_error = Some(e),
                }
            }
            // Sin modelo configurado no se puede crear un programa: primero los ajustes.
            Event::Boot(Ok(None)) => {
                self.screen = if self.provider.ready() {
                    Screen::Intent
                } else {
                    Screen::Settings
                }
            }
            Event::Boot(Err(e)) => {
                self.screen = Screen::Boot;
                self.boot_error = Some(e)
            }
            Event::Opened(Ok(program)) => self.set_program(program),
            Event::Opened(Err(e)) => {
                self.screen = Screen::Intent;
                self.form_error = Some(e);
            }
            Event::Material(node, result) => {
                self.loading.remove(&node);
                // Si falla, la celda sigue jugable con su pregunta: solo falta la explicación.
                self.material.insert(
                    node,
                    result.map(|m| m.explanation).unwrap_or_else(|_| {
                        "No se pudo cargar la explicación. Puedes responder igual.".into()
                    }),
                );
            }
            Event::Answered(node, result) => {
                self.answering = false;
                match result {
                    Ok(answer) => {
                        self.game.react(&node, answer.correct);
                        if self.game.selected.as_deref() == Some(node.as_str()) {
                            self.result = Some((answer.correct, answer.hint));
                            if answer.correct {
                                self.choice = None;
                            }
                        }
                        self.set_program(answer.program);
                    }
                    Err(e) => self.message = Some((Tone::Error, e)),
                }
            }
            Event::Checkpoint(result) => {
                self.gate_busy = false;
                match result {
                    Ok(r) => {
                        let level = self.program.as_ref().map_or(0, |p| p.current_level);
                        self.game
                            .react(&layout::gate_id(level), r.decision != Decision::Hold);
                        let note = match r.decision {
                            _ if r.program.status == "closed" => {
                                (Tone::Info, format!("Programa terminado. {}", r.reason))
                            }
                            Decision::Hold => (
                                Tone::Info,
                                format!("Vamos a reforzar antes de seguir. {}", r.reason),
                            ),
                            Decision::TeacherReview => (
                                Tone::Success,
                                format!(
                                    "Pasas al siguiente nivel; tu docente revisará este avance. {}",
                                    r.reason
                                ),
                            ),
                            Decision::Advance => {
                                (Tone::Success, format!("¡Nivel superado! {}", r.reason))
                            }
                        };
                        // Queda visible por si el plan no cambió; si cambió, `set_program` lo une al aviso de adaptación.
                        self.message = Some((note.0, sentence(&note.1)));
                        self.checkpoint_note = Some(note);
                        self.select(None);
                        self.set_program(r.program);
                    }
                    Err(e) => self.message = Some((Tone::Error, e)),
                }
            }
            Event::Prepared(result) => {
                self.preparing = false;
                match result {
                    Ok(program) => self.set_program(program),
                    Err(e) => self.message = Some((Tone::Error, e)),
                }
            }
            Event::Closed(result) => {
                self.closing = false;
                match result {
                    Ok(program) => self.set_program(program),
                    Err(e) => self.message = Some((Tone::Error, e)),
                }
            }
        }
    }

    /// Título del nivel final o de una compuerta, para el HUD.
    pub fn gate_title(kind: LevelKind) -> &'static str {
        if kind == LevelKind::Final {
            "La Reina"
        } else {
            "Compuerta del nivel"
        }
    }

    /// Segundos que lleva la operación lenta en curso.
    pub fn waited(&self) -> u32 {
        (self.now - self.waiting_since).max(0.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::fixtures::program;
    use crate::program::{Checkpoint, Level, LevelStatus, NodeProgress};

    fn playing() -> State {
        let mut s = State::default();
        s.apply(Event::Boot(Ok(Some(program(false)))));
        s.jobs.clear();
        s
    }

    fn answered(mut p: Program, id: &str, mastered: bool) -> Program {
        p.progress.insert(
            id.into(),
            NodeProgress {
                attempts: 1,
                mastered,
            },
        );
        p.level_progress.attempted = p.progress.len();
        p.level_progress.mastered = p.progress.values().filter(|n| n.mastered).count();
        p
    }

    #[test]
    fn boot_goes_to_the_form_without_a_program_and_to_the_game_with_one() {
        let mut s = State::default();
        s.apply(Event::Provider(ready()));
        s.apply(Event::Boot(Ok(None)));
        assert_eq!(s.screen, Screen::Intent);

        let mut s = State::default();
        s.apply(Event::Boot(Ok(Some(program(false)))));
        assert_eq!(s.screen, Screen::Game);
        assert_eq!(
            s.game.selected.as_deref(),
            Some("a"),
            "apunta al primer nodo pendiente"
        );
        assert_eq!(
            s.jobs,
            vec![Job::Material {
                program: "p1".into(),
                node: "a".into()
            }],
            "y pide su explicación"
        );

        let mut s = State::default();
        s.apply(Event::Boot(Err("sin gateway".into())));
        assert_eq!(
            (s.screen, s.boot_error.as_deref()),
            (Screen::Boot, Some("sin gateway"))
        );
    }

    fn ready() -> Provider {
        Provider {
            kind: "gemini".into(),
            base_url: "https://g/v1beta".into(),
            model: "m".into(),
            api_key: "k".into(),
            structured: true,
            ..Default::default()
        }
    }

    #[test]
    fn without_a_model_the_app_opens_on_settings_and_saves_before_going_on() {
        let mut s = State::default();
        s.apply(Event::Provider(Provider::default()));
        s.apply(Event::Boot(Ok(None)));
        assert_eq!(s.screen, Screen::Settings);
        s.cancel_settings();
        assert_eq!(
            s.screen,
            Screen::Settings,
            "sin modelo no hay a dónde volver"
        );
        s.save_settings();
        assert_eq!(
            s.settings_error.as_deref(),
            Some("Elige un proveedor de modelos.")
        );
        s.pick_preset(0);
        assert_eq!(s.url.text, "https://api.anthropic.com/v1");
        s.model.text = " un-modelo ".into();
        s.save_settings();
        assert_eq!(
            s.settings_error.as_deref(),
            Some("Este proveedor pide una clave de API.")
        );
        s.key.text = "clave".into();
        s.save_settings();
        s.save_settings();
        assert_eq!(
            s.jobs,
            vec![Job::SaveProvider(Provider {
                kind: "anthropic".into(),
                base_url: "https://api.anthropic.com/v1".into(),
                model: "un-modelo".into(),
                api_key: "clave".into(),
                structured: true,
                ..Default::default()
            })]
        );
        s.apply(Event::ProviderSaved(Err("disco lleno".into())));
        assert_eq!(
            (s.screen, s.settings_error.as_deref()),
            (Screen::Settings, Some("disco lleno"))
        );
        s.save_settings();
        s.apply(Event::ProviderSaved(Ok(())));
        assert_eq!(s.screen, Screen::Intent);
        assert!(s.provider.ready() && s.provider.model == "un-modelo");
    }

    #[test]
    fn a_provider_from_hive_brings_its_key_and_lets_you_switch_model() {
        let source = Source {
            id: "hiveagents".into(),
            name: "HiveAgents".into(),
            provider: Provider {
                kind: "hiveagents".into(),
                base_url: "https://llm.hiveagents.io/v1".into(),
                api_key: "ha".into(),
                structured: false,
                ..Default::default()
            },
            models: vec![
                ("qwen-9b.gguf".into(), Some(32768)),
                ("qwen-35b.gguf".into(), Some(65536)),
            ],
        };
        let mut s = State::default();
        s.apply(Event::Provider(Provider::default()));
        s.apply(Event::HiveSources(vec![source]));
        s.apply(Event::Boot(Ok(None)));
        assert_eq!((s.screen, s.hive_pick), (Screen::Settings, None));
        s.pick_hive(0);
        assert_eq!(
            (
                s.model.text.as_str(),
                s.key.text.as_str(),
                s.provider.context_window
            ),
            ("qwen-9b.gguf", "ha", Some(32768))
        );
        s.pick_hive_model(1);
        assert_eq!(
            (s.model.text.as_str(), s.provider.context_window),
            ("qwen-35b.gguf", Some(65536))
        );
        s.save_settings();
        assert!(
            matches!(&s.jobs[0], Job::SaveProvider(p) if p.kind == "hiveagents" && p.model == "qwen-35b.gguf" && p.api_key == "ha" && p.context_window == Some(65536))
        );
        s.pick_preset(0);
        assert_eq!(
            s.hive_pick, None,
            "un preset manual deja de mostrar los modelos de Hive"
        );
        s.pick_hive(9);
        assert_eq!(
            s.provider.kind, "anthropic",
            "un índice que no existe no cambia nada"
        );
    }

    #[test]
    fn settings_can_be_opened_and_left_from_the_form_and_from_the_game() {
        let mut s = State::default();
        s.apply(Event::Provider(ready()));
        s.apply(Event::Boot(Ok(None)));
        assert_eq!(s.screen, Screen::Intent);
        s.open_settings();
        s.model.text = "borrador".into();
        s.cancel_settings();
        assert_eq!((s.screen, s.provider.model.as_str()), (Screen::Intent, "m"));
        s.open_settings();
        assert_eq!(
            s.model.text, "m",
            "al reabrir se ven los valores guardados, no el borrador"
        );

        let mut s = playing();
        s.apply(Event::Provider(ready()));
        s.open_settings();
        s.cancel_settings();
        assert_eq!(s.screen, Screen::Game);
        s.answering = true;
        s.open_settings();
        assert_eq!(
            s.screen,
            Screen::Game,
            "no se cambia de modelo a mitad de una operación"
        );
    }

    #[test]
    fn the_form_validates_before_asking_the_agents() {
        let mut s = State {
            screen: Screen::Intent,
            ..Default::default()
        };
        s.submit_intent();
        assert!(s.form_error.as_deref().unwrap().contains("tema") && s.jobs.is_empty());
        s.topic.text = "Consultas SQL".into();
        s.submit_intent();
        assert!(s.form_error.as_deref().unwrap().contains("para qué"));
        s.goal.text = "  Armar el reporte semanal ".into();
        s.minutes = 3;
        s.style = 3;
        s.submit_intent();
        assert_eq!(s.screen, Screen::Generating);
        assert_eq!(
            s.jobs,
            vec![
                Job::Open(IntentInput {
                    topic: "Consultas SQL".into(),
                    goal: "Armar el reporte semanal".into(),
                    minutes: 60,
                    energy: "media".into(),
                    prior_knowledge: "ninguno".into(),
                    style: "retos".into()
                }),
                Job::SaveProfile(crate::config::Profile::default()),
            ]
        );
        s.submit_intent();
        assert_eq!(s.jobs.len(), 2, "no se envía dos veces");
    }

    #[test]
    fn logout_clears_admin_credentials_and_history() {
        let mut s = State::default();
        s.apply(Event::Provider(ready()));
        s.apply(Event::History(vec![Program::default()]));
        s.apply(Event::School(Ok(Dashboard::default())));
        assert!(s.key.text.is_empty() && s.provider.api_key.is_empty() && s.history.is_empty());
    }

    #[test]
    fn student_cannot_open_provider_settings() {
        let mut s = State::default();
        s.dashboard.user = Some(hivelearn_storage::school::User {
            name: "alumno".into(),
            owner: "docente".into(),
            role: Role::Student,
        });
        s.screen = Screen::Intent;
        s.open_settings();
        assert_eq!(s.screen, Screen::Intent);
        s.restart();
        assert_eq!(s.dashboard.user.unwrap().role, Role::Student);
    }

    #[test]
    fn a_failed_generation_returns_to_the_form_with_the_reason() {
        let mut s = State {
            screen: Screen::Generating,
            ..Default::default()
        };
        s.apply(Event::Opened(Err(
            "No hay un proveedor de modelos configurado".into(),
        )));
        assert_eq!(s.screen, Screen::Intent);
        assert_eq!(
            s.form_error.as_deref(),
            Some("No hay un proveedor de modelos configurado")
        );
    }

    #[test]
    fn answering_needs_a_choice_and_sends_it_once() {
        let mut s = playing();
        s.submit_answer();
        assert!(s.jobs.is_empty(), "sin opción elegida no hay envío");
        s.choose(7);
        assert_eq!(s.choice, None, "una opción que no existe se ignora");
        s.choose(1);
        s.open.text = " porque filtra ".into();
        s.submit_answer();
        s.submit_answer();
        assert_eq!(
            s.jobs,
            vec![Job::Answer {
                program: "p1".into(),
                node: "a".into(),
                choice: 1,
                open: "porque filtra".into()
            }]
        );
        assert!(s.answering);
    }

    #[test]
    fn a_right_answer_lights_the_cell_and_a_wrong_one_keeps_the_choice_with_a_hint() {
        let mut s = playing();
        s.choose(1);
        s.submit_answer();
        s.apply(Event::Answered(
            "a".into(),
            Ok(AnswerResult {
                correct: false,
                hint: Some("Mira la cláusula.".into()),
                program: answered(program(false), "a", false),
            }),
        ));
        assert_eq!(s.result, Some((false, Some("Mira la cláusula.".into()))));
        assert_eq!(s.choice, Some(1), "puede corregir sobre lo que eligió");
        assert_eq!(s.selected_cell().unwrap().visual, Visual::Tried);

        s.submit_answer();
        s.apply(Event::Answered(
            "a".into(),
            Ok(AnswerResult {
                correct: true,
                hint: None,
                program: answered(program(false), "a", true),
            }),
        ));
        assert_eq!(s.result, Some((true, None)));
        assert_eq!(s.choice, None);
        assert_eq!(s.selected_cell().unwrap().visual, Visual::Mastered);
        s.choose(0);
        assert_eq!(s.choice, None, "una celda lograda ya no se responde");
    }

    #[test]
    fn a_network_error_while_answering_is_shown_and_unblocks() {
        let mut s = playing();
        s.choose(0);
        s.submit_answer();
        s.apply(Event::Answered(
            "a".into(),
            Err("Demasiados intentos. Espera un minuto.".into()),
        ));
        assert!(!s.answering);
        assert_eq!(
            s.message,
            Some((Tone::Error, "Demasiados intentos. Espera un minuto.".into()))
        );
    }

    #[test]
    fn switching_cells_clears_the_draft_and_fetches_each_explanation_once() {
        let mut s = playing();
        s.choose(1);
        s.open.text = "borrador".into();
        s.select(Some("b".into()));
        assert_eq!((s.choice, s.open.text.as_str()), (None, ""));
        s.select(Some("a".into()));
        s.select(Some("b".into()));
        assert_eq!(
            s.jobs,
            vec![Job::Material {
                program: "p1".into(),
                node: "b".into()
            }],
            "«a» ya se pidió al arrancar y «b» solo una vez"
        );
        s.apply(Event::Material(
            "b".into(),
            Ok(Material {
                explanation: "Una fila es un registro.".into(),
            }),
        ));
        assert_eq!(s.material["b"], "Una fila es un registro.");
        s.apply(Event::Material("a".into(), Err("x".into())));
        assert!(s.material["a"].contains("Puedes responder igual"));
        s.select(Some("gate:0".into()));
        assert_eq!(s.jobs.len(), 1, "la compuerta no tiene explicación");
    }

    #[test]
    fn the_gate_opens_only_after_every_cell_was_tried() {
        let mut s = playing();
        s.select(Some("gate:0".into()));
        s.open_gate();
        assert!(s.jobs.is_empty() && !s.all_attempted());
        let mut p = program(false);
        for id in ["a", "b", "c"] {
            p = answered(p, id, true);
        }
        s.apply(Event::Prepared(Ok(p)));
        assert!(s.all_attempted());
        s.open_gate();
        assert_eq!(s.jobs, vec![Job::Checkpoint("p1".into())]);
        assert!(s.gate_busy);
    }

    #[test]
    fn passing_the_gate_joins_the_verdict_with_the_adaptation_notice() {
        let mut s = playing();
        s.gate_busy = true;
        s.apply(Event::Checkpoint(Ok(CheckpointResult {
            decision: Decision::Advance,
            reason: "Dominaste el nivel".into(),
            program: program(true),
        })));
        assert!(!s.gate_busy);
        let (tone, text) = s.message.clone().unwrap();
        assert_eq!(tone, Tone::Success);
        assert_eq!(text, "¡Nivel superado! Dominaste el nivel. Tu programa se adaptó: se añadieron 2 celdas nuevas.");
        assert_eq!(
            s.game.selected.as_deref(),
            Some("d"),
            "apunta al primer nodo del nivel nuevo"
        );
    }

    #[test]
    fn a_hold_inserts_the_reinforcement_and_says_so() {
        let mut s = playing();
        let mut held = program(false);
        held.levels[0].status = LevelStatus::Closed;
        held.levels[0].checkpoint = Some(Checkpoint {
            decision: Decision::Hold,
            reason: "x".into(),
        });
        held.levels.insert(
            1,
            Level {
                index: 1,
                kind: LevelKind::Reinforcement,
                title: "Refuerzo".into(),
                status: LevelStatus::Active,
                nodes: vec![crate::program::fixtures::node("r1")],
                ..Default::default()
            },
        );
        for (i, l) in held.levels.iter_mut().enumerate() {
            l.index = i;
        }
        held.current_level = 1;
        s.apply(Event::Checkpoint(Ok(CheckpointResult {
            decision: Decision::Hold,
            reason: "Conviene repasar".into(),
            program: held,
        })));
        let (tone, text) = s.message.clone().unwrap();
        assert_eq!(tone, Tone::Info);
        assert_eq!(text, "Vamos a reforzar antes de seguir. Conviene repasar. Tu programa se adaptó: nuevo refuerzo «Refuerzo».");
    }

    #[test]
    fn an_empty_level_asks_to_be_prepared() {
        let mut p = program(true);
        p.levels[1].nodes.clear();
        let mut s = State::default();
        s.apply(Event::Boot(Ok(Some(p))));
        assert!(s.needs_content());
        s.prepare();
        s.prepare();
        assert_eq!(s.jobs, vec![Job::Prepare("p1".into())]);
        s.apply(Event::Prepared(Ok(program(true))));
        assert!(!s.preparing && !s.needs_content());
    }

    #[test]
    fn closing_asks_twice_and_then_shows_the_end_screen() {
        let mut s = playing();
        s.close();
        assert!(s.confirm_close && s.jobs.is_empty());
        s.close();
        assert_eq!(s.jobs, vec![Job::Close("p1".into())]);
        let mut closed = program(false);
        closed.status = "closed".into();
        closed.close_reason = Some("voluntary".into());
        s.apply(Event::Closed(Ok(closed)));
        assert_eq!(s.screen, Screen::Closed);
        s.restart();
        assert_eq!(s.screen, Screen::Intent);
        assert!(s.program.is_none() && s.game.world().is_none());
    }

    #[test]
    fn interact_opens_the_focused_cell_then_acts_on_it() {
        let mut s = playing();
        s.select(None);
        s.game.step(0.016);
        assert_eq!(s.game.focused.as_deref(), Some("a"));
        s.interact();
        assert_eq!(s.game.selected.as_deref(), Some("a"));
        s.choose(0);
        s.jobs.clear();
        s.interact();
        assert!(
            matches!(s.jobs[0], Job::Answer { .. }),
            "con opción elegida, Enter comprueba"
        );
    }

    #[test]
    fn server_reasons_get_a_full_stop_only_when_missing() {
        assert_eq!(sentence("Bien hecho"), "Bien hecho.");
        assert_eq!(sentence("¿Seguro? "), "¿Seguro?");
        assert_eq!(sentence("Listo…"), "Listo…");
    }
}
