//! El programa formativo tal como lo ve la interfaz: el plan y el progreso, sin la clave de las preguntas. El
//! motor (`engine`) decide el estado; aquí solo se lee. Misma forma que `ProgramState` de la UI web.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Question {
    pub prompt: String,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Node {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub objective: String,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
    pub question: Question,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelKind {
    #[default]
    Learning,
    Reinforcement,
    Final,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelStatus {
    #[default]
    Outline,
    Active,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Advance,
    Hold,
    TeacherReview,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    pub decision: Decision,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    pub index: usize,
    #[serde(default)]
    pub kind: LevelKind,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub status: LevelStatus,
    #[serde(default)]
    pub planned_nodes: usize,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub checkpoint: Option<Checkpoint>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct NodeProgress {
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub mastered: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Intent {
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub goal: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LevelProgress {
    #[serde(default)]
    pub mastered: usize,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub attempted: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub objective: String,
    #[serde(default)]
    pub intent: Intent,
    #[serde(default)]
    pub current_level: usize,
    #[serde(default)]
    pub levels: Vec<Level>,
    #[serde(default)]
    pub progress: HashMap<String, NodeProgress>,
    #[serde(default)]
    pub level_progress: LevelProgress,
    #[serde(default)]
    pub validation: String,
    #[serde(default)]
    pub final_score: Option<f64>,
    #[serde(default)]
    pub close_reason: Option<String>,
}

impl Program {
    pub fn closed(&self) -> bool {
        self.status == "closed"
    }
    pub fn level(&self) -> Option<&Level> {
        self.levels.get(self.current_level)
    }
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.levels
            .iter()
            .flat_map(|l| l.nodes.iter())
            .find(|n| n.id == id)
    }
}

/// Lo que la persona declara para abrir un programa.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntentInput {
    pub topic: String,
    pub goal: String,
    pub minutes: u32,
    pub energy: String,
    pub prior_knowledge: String,
    pub style: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Material {
    #[serde(default)]
    pub explanation: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AnswerResult {
    pub correct: bool,
    #[serde(default)]
    pub hint: Option<String>,
    pub program: Program,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CheckpointResult {
    pub decision: Decision,
    #[serde(default)]
    pub reason: String,
    pub program: Program,
}

#[doc(hidden)]
pub mod fixtures {
    use super::*;

    pub fn node(id: &str) -> Node {
        Node {
            id: id.into(),
            title: format!("Nodo {id}"),
            objective: "o".into(),
            evidence: "e".into(),
            question: Question {
                prompt: "p".into(),
                options: vec!["a".into(), "b".into()],
            },
        }
    }

    /// El programa de las pruebas de la UI web: tres niveles; con `closed_first` el primero ya se superó.
    pub fn program(closed_first: bool) -> Program {
        let level =
            |index, kind, title: &str, status, planned, nodes: Vec<Node>, checkpoint| Level {
                index,
                kind,
                title: title.into(),
                goal: "g".into(),
                status,
                planned_nodes: planned,
                nodes,
                checkpoint,
            };
        Program {
            id: "p1".into(),
            status: "active".into(),
            objective: "Objetivo".into(),
            intent: Intent {
                topic: "t".into(),
                goal: "g".into(),
            },
            current_level: if closed_first { 1 } else { 0 },
            levels: vec![
                level(
                    0,
                    LevelKind::Learning,
                    "Base",
                    if closed_first {
                        LevelStatus::Closed
                    } else {
                        LevelStatus::Active
                    },
                    3,
                    vec![node("a"), node("b"), node("c")],
                    closed_first.then(|| Checkpoint {
                        decision: Decision::Advance,
                        reason: "ok".into(),
                    }),
                ),
                level(
                    1,
                    LevelKind::Learning,
                    "Más",
                    if closed_first {
                        LevelStatus::Active
                    } else {
                        LevelStatus::Outline
                    },
                    2,
                    if closed_first {
                        vec![node("d"), node("e")]
                    } else {
                        vec![]
                    },
                    None,
                ),
                level(
                    2,
                    LevelKind::Final,
                    "Final",
                    LevelStatus::Outline,
                    2,
                    vec![],
                    None,
                ),
            ],
            level_progress: LevelProgress {
                mastered: 0,
                total: 3,
                attempted: 0,
            },
            validation: "formative".into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_portal_json_parses() {
        let json = r#"{"id":"p","status":"active","objective":"O","intent":{"topic":"SQL","goal":"g","minutes":30},"currentLevel":0,
          "levels":[{"index":0,"kind":"learning","title":"Base","goal":"g","status":"active","plannedNodes":2,
            "nodes":[{"id":"n1","title":"T","objective":"o","evidence":"e","question":{"prompt":"¿?","options":["a","b"]}}],
            "checkpoint":{"decision":"teacher_review","masteredCount":1,"total":2,"reason":"r"}},
           {"index":1,"kind":"final","title":"F","goal":"g","status":"outline","plannedNodes":3,"nodes":[]}],
          "progress":{"n1":{"attempts":2,"mastered":true,"correct":true,"openVerdict":null}},"needsContent":false,
          "levelProgress":{"mastered":1,"total":1,"attempted":1},"validation":"formative","finalScore":null,"closeReason":null}"#;
        let p: Program = serde_json::from_str(json).unwrap();
        assert_eq!(
            p.levels[0].checkpoint.as_ref().unwrap().decision,
            Decision::TeacherReview
        );
        assert_eq!(p.levels[1].kind, LevelKind::Final);
        assert!(p.progress["n1"].mastered && p.progress["n1"].attempts == 2);
        assert_eq!(p.node("n1").unwrap().question.options.len(), 2);
        assert!(!p.closed());
    }
}
