//! Programas de ejemplo para capturas (`--shot`, `--snap --scene …`) y pruebas de la interfaz. No se usan al jugar.

use crate::program::*;

fn node(id: &str, title: &str) -> Node {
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
        },
    }
}

/// Un programa a medio camino: primer nivel superado, un refuerzo en curso, un nivel por detallar y el final.
pub fn program() -> Program {
    let level =
        |index, kind, title: &str, goal: &str, status, planned, nodes: Vec<Node>, checkpoint| {
            Level {
                index,
                kind,
                title: title.into(),
                goal: goal.into(),
                status,
                planned_nodes: planned,
                nodes,
                checkpoint,
            }
        };
    let mut progress = std::collections::HashMap::new();
    for (id, attempts, mastered) in [
        ("f1", 1, true),
        ("f2", 2, true),
        ("f3", 1, true),
        ("f4", 1, true),
        ("r1", 1, true),
        ("r2", 2, false),
    ] {
        progress.insert(id.to_string(), NodeProgress { attempts, mastered });
    }
    Program {
        id: "demo".into(),
        status: "active".into(),
        objective: "Al terminar podrás consultar y filtrar datos con SQL en tu trabajo.".into(),
        intent: Intent {
            topic: "Consultas SQL para el reporte semanal".into(),
            goal: "Armar el reporte de ventas".into(),
        },
        current_level: 1,
        levels: vec![
            level(
                0,
                LevelKind::Learning,
                "Fundamentos",
                "Entiende tablas y SELECT",
                LevelStatus::Closed,
                4,
                vec![
                    node("f1", "Tablas y filas"),
                    node("f2", "La consulta SELECT"),
                    node("f3", "Columnas y alias"),
                    node("f4", "Tipos de datos"),
                ],
                Some(Checkpoint {
                    decision: Decision::Advance,
                    reason: "Dominaste el nivel.".into(),
                }),
            ),
            level(
                1,
                LevelKind::Reinforcement,
                "Refuerzo",
                "Afianzar lo anterior",
                LevelStatus::Active,
                3,
                vec![
                    node("r1", "Repaso de la consulta"),
                    node("r2", "Repaso de las columnas"),
                    node("r3", "Filtrar con WHERE"),
                ],
                None,
            ),
            level(
                2,
                LevelKind::Learning,
                "Filtrar y ordenar",
                "Usa WHERE y ORDER BY",
                LevelStatus::Outline,
                5,
                vec![],
                None,
            ),
            level(
                3,
                LevelKind::Final,
                "Evaluación final",
                "Integra todo",
                LevelStatus::Outline,
                3,
                vec![],
                None,
            ),
        ],
        progress,
        level_progress: LevelProgress {
            mastered: 1,
            total: 3,
            attempted: 2,
        },
        validation: "formative".into(),
        ..Default::default()
    }
}
