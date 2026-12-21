//! El programa formativo completo, tal como se guarda: plan por niveles con la clave de cada pregunta, el
//! progreso y las revisiones. Port de `packages/core/src/institutional/program/program-def.ts`.
//!
//! La interfaz nunca ve este documento: recibe la vista de `view()`, sin las claves.

use crate::program as view;
use crate::program::{Decision, LevelKind, LevelStatus};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_LEVELS: usize = 6;
pub const MAX_NODES_TOTAL: usize = 20;
pub const MIN_NODES_PER_LEVEL: usize = 2;
pub const MAX_NODES_PER_LEVEL: usize = 6;
pub const MAX_REVISIONS: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub prompt: String,
    pub options: Vec<String>,
    /// Comprobación determinista: la clave manda, nunca el modelo.
    pub correct: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub title: String,
    pub objective: String,
    /// Qué debe poder mostrar el alumno para dar el nodo por logrado.
    pub evidence: String,
    pub question: Question,
}

fn chars(s: &str) -> usize {
    s.trim().chars().count()
}

fn valid_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    let first = bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    first
        && id.len() <= 48
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

impl Node {
    /// Problemas de forma de un nodo propuesto por el modelo (vacío = bien formado).
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut text = |name: &str, value: &str, max: usize| {
            if chars(value) == 0 || chars(value) > max {
                out.push(format!("{name}: texto de 1 a {max} caracteres"));
            }
        };
        text("title", &self.title, 120);
        text("objective", &self.objective, 300);
        text("evidence", &self.evidence, 300);
        text("question.prompt", &self.question.prompt, 300);
        if !valid_id(&self.id) {
            out.push(format!(
                "id «{}»: usa minúsculas, números, guion o guion bajo (máx. 48)",
                self.id.chars().take(60).collect::<String>()
            ));
        }
        let options = &self.question.options;
        if options.len() != 3 {
            out.push(format!(
                "question.options: deben ser EXACTAMENTE 3 opciones (hay {})",
                options.len()
            ));
        } else {
            if options.iter().any(|o| chars(o) == 0 || chars(o) > 160) {
                out.push("question.options: cada opción de 1 a 160 caracteres".into());
            }
            let distinct: std::collections::HashSet<String> =
                options.iter().map(|o| o.trim().to_lowercase()).collect();
            if distinct.len() != 3 {
                out.push("question.options: las 3 opciones deben ser distintas".into());
            }
        }
        if self.question.correct > 2 {
            out.push("question.correct: índice 0, 1 o 2".into());
        }
        out
    }

    /// Recorta espacios sobrantes de lo que escribió el modelo.
    pub fn tidy(mut self) -> Node {
        for s in [
            &mut self.id,
            &mut self.title,
            &mut self.objective,
            &mut self.evidence,
            &mut self.question.prompt,
        ] {
            *s = s.trim().to_string();
        }
        for o in &mut self.question.options {
            *o = o.trim().to_string();
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub decision: Decision,
    pub mastered: usize,
    pub total: usize,
    pub reason: String,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub index: usize,
    pub kind: LevelKind,
    pub title: String,
    pub goal: String,
    pub status: LevelStatus,
    /// Cantidad estimada de nodos mientras el nivel es solo un esquema.
    pub planned_nodes: usize,
    pub nodes: Vec<Node>,
    pub checkpoint: Option<Checkpoint>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub attempts: u32,
    pub correct: bool,
    pub first_try: bool,
    pub mastered: bool,
    /// Práctica abierta: en escritorio queda autodeclarada (nadie la juzga).
    pub open: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Intent {
    pub topic: String,
    pub goal: String,
    pub minutes: u32,
    pub energy: String,
    pub prior_knowledge: String,
    pub style: String,
}

impl Intent {
    /// Valida lo declarado, como `intentSchema` del portal.
    pub fn parse(input: &view::IntentInput) -> Result<Intent, String> {
        let (topic, goal) = (input.topic.trim(), input.goal.trim());
        if chars(topic) == 0 || chars(topic) > 120 {
            return Err("Escribe el tema (hasta 120 caracteres).".into());
        }
        if chars(goal) == 0 || chars(goal) > 200 {
            return Err("Cuenta para qué lo quieres (hasta 200 caracteres).".into());
        }
        if !(10..=120).contains(&input.minutes) {
            return Err("El tiempo debe estar entre 10 y 120 minutos.".into());
        }
        let one_of = |value: &str, allowed: &[&str], what: &str| {
            if allowed.contains(&value) {
                Ok(value.to_string())
            } else {
                Err(format!("{what} no válido"))
            }
        };
        Ok(Intent {
            topic: topic.into(),
            goal: goal.into(),
            minutes: input.minutes,
            energy: one_of(&input.energy, &["baja", "media", "alta"], "Energía")?,
            prior_knowledge: one_of(
                &input.prior_knowledge,
                &["ninguno", "algo", "bastante"],
                "Conocimiento previo",
            )?,
            style: one_of(
                &input.style,
                &["visual", "lectura", "retos", "balanceado"],
                "Estilo",
            )?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sizing {
    pub levels: usize,
    pub nodes_per_level: Vec<usize>,
    pub minutes_per_node: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub at: String,
    pub actor: String,
    pub reason: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub id: String,
    pub status: String,
    pub intent: Intent,
    /// Lo que el programa busca lograr (lo redacta el Arquitecto).
    pub objective: String,
    pub sizing: Sizing,
    pub levels: Vec<Level>,
    pub current_level: usize,
    pub progress: HashMap<String, Progress>,
    pub revisions: Vec<Revision>,
    pub final_score: Option<f64>,
    pub close_reason: Option<String>,
    /// Explicaciones ya redactadas, por nodo: no se vuelven a pedir al modelo.
    #[serde(default)]
    pub explanations: HashMap<String, String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Program {
    pub fn level(&self) -> Option<&Level> {
        self.levels.get(self.current_level)
    }
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.levels
            .iter()
            .flat_map(|l| l.nodes.iter())
            .find(|n| n.id == id)
    }
    pub fn total_nodes(&self) -> usize {
        self.levels.iter().map(|l| l.nodes.len()).sum()
    }
    pub fn node_ids(&self) -> std::collections::HashSet<&str> {
        self.levels
            .iter()
            .flat_map(|l| l.nodes.iter().map(|n| n.id.as_str()))
            .collect()
    }
    pub fn attempts(&self, id: &str) -> u32 {
        self.progress.get(id).map_or(0, |p| p.attempts)
    }
    pub fn mastered(&self, id: &str) -> bool {
        self.progress.get(id).is_some_and(|p| p.mastered)
    }

    /// Lo que ve la interfaz: el plan y el progreso, SIN la clave de las preguntas.
    pub fn view(&self) -> view::Program {
        let ids: Vec<&str> = self
            .level()
            .map(|l| l.nodes.iter().map(|n| n.id.as_str()).collect())
            .unwrap_or_default();
        view::Program {
            id: self.id.clone(),
            status: self.status.clone(),
            objective: self.objective.clone(),
            intent: view::Intent {
                topic: self.intent.topic.clone(),
                goal: self.intent.goal.clone(),
            },
            current_level: self.current_level,
            levels: self
                .levels
                .iter()
                .map(|l| view::Level {
                    index: l.index,
                    kind: l.kind,
                    title: l.title.clone(),
                    goal: l.goal.clone(),
                    status: l.status,
                    planned_nodes: l.planned_nodes,
                    nodes: l
                        .nodes
                        .iter()
                        .map(|n| view::Node {
                            id: n.id.clone(),
                            title: n.title.clone(),
                            objective: n.objective.clone(),
                            evidence: n.evidence.clone(),
                            question: view::Question {
                                prompt: n.question.prompt.clone(),
                                options: n.question.options.clone(),
                            },
                        })
                        .collect(),
                    checkpoint: l.checkpoint.as_ref().map(|c| view::Checkpoint {
                        decision: c.decision,
                        reason: c.reason.clone(),
                    }),
                })
                .collect(),
            progress: self
                .progress
                .iter()
                .map(|(id, p)| {
                    (
                        id.clone(),
                        view::NodeProgress {
                            attempts: p.attempts,
                            mastered: p.mastered,
                        },
                    )
                })
                .collect(),
            level_progress: view::LevelProgress {
                total: ids.len(),
                mastered: ids.iter().filter(|id| self.mastered(id)).count(),
                attempted: ids.iter().filter(|id| self.attempts(id) > 0).count(),
            },
            validation: "formative".into(),
            final_score: if self.status == "closed" {
                self.final_score
            } else {
                None
            },
            close_reason: self.close_reason.clone(),
        }
    }
}

#[cfg(test)]
pub mod fixtures {
    use super::*;

    pub fn node(id: &str, title: &str) -> Node {
        Node {
            id: id.into(),
            title: title.into(),
            objective: format!("Entender {}", title.to_lowercase()),
            evidence: format!("Explica {} con un ejemplo propio", title.to_lowercase()),
            question: Question {
                prompt: format!("¿Qué describe mejor «{title}»?"),
                options: vec![
                    "Una idea errónea".into(),
                    "La idea correcta".into(),
                    "Otra idea errónea".into(),
                ],
                correct: 1,
            },
        }
    }

    pub fn nodes(prefix: &str, n: usize) -> Vec<Node> {
        (1..=n)
            .map(|i| node(&format!("{prefix}{i}"), &format!("Tema {prefix}{i}")))
            .collect()
    }

    #[test]
    fn a_well_formed_node_has_no_problems() {
        assert!(node("tablas-y-filas", "Tablas y filas")
            .problems()
            .is_empty());
    }

    #[test]
    fn malformed_nodes_say_what_is_wrong() {
        let mut n = node("Mal Id", "T");
        n.question.options = vec!["a".into(), "A ".into(), "b".into()];
        n.question.correct = 3;
        n.evidence = " ".into();
        let problems = n.problems().join(" | ");
        for expected in ["id «Mal Id»", "distintas", "índice 0, 1 o 2", "evidence"] {
            assert!(
                problems.contains(expected),
                "falta «{expected}» en: {problems}"
            );
        }
        n.question.options.pop();
        assert!(n.problems().join(" ").contains("EXACTAMENTE 3"));
    }

    #[test]
    fn tidy_trims_what_the_model_wrote() {
        let mut n = node(" a1 ", "  Título ");
        n.question.options[0] = " x ".into();
        let n = n.tidy();
        assert_eq!(
            (
                n.id.as_str(),
                n.title.as_str(),
                n.question.options[0].as_str()
            ),
            ("a1", "Título", "x")
        );
    }

    #[test]
    fn the_intent_is_validated_like_in_the_portal() {
        let ok = view::IntentInput {
            topic: " SQL ".into(),
            goal: "reportes".into(),
            minutes: 30,
            energy: "media".into(),
            prior_knowledge: "ninguno".into(),
            style: "balanceado".into(),
        };
        assert_eq!(Intent::parse(&ok).unwrap().topic, "SQL");
        assert!(Intent::parse(&view::IntentInput {
            minutes: 5,
            ..ok.clone()
        })
        .is_err());
        assert!(Intent::parse(&view::IntentInput {
            energy: "infinita".into(),
            ..ok.clone()
        })
        .is_err());
        assert!(Intent::parse(&view::IntentInput {
            topic: "  ".into(),
            ..ok
        })
        .is_err());
    }
}
