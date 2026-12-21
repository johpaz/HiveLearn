//! Guardas deterministas de la adaptación del plan. El modelo propone contenido; estas funciones deciden si se
//! aplica. Nada que dependa del modelo puede saltárselas: lo ya cursado es inmutable, hay topes de niveles,
//! nodos y revisiones, los ids son únicos y los nodos están bien formados. Port de `program/guards.ts`
//! (las dos operaciones que usa el juego: materializar un nivel e insertar un refuerzo).

use super::def::{Level, Node, Program, Revision, MAX_LEVELS, MAX_NODES_TOTAL, MAX_REVISIONS};
use super::sizing::allowed_nodes;
use crate::program::{LevelKind, LevelStatus};

/// Un nivel se puede adaptar si aún no se cursa: es posterior al actual, o es el actual y nadie ha intentado
/// ninguno de sus nodos (quedó sin contenido). Un nivel cerrado o con intentos es historia del alumno.
fn editable(program: &Program, level: &Level) -> bool {
    if level.status == LevelStatus::Closed {
        return false;
    }
    level.index > program.current_level
        || (level.index == program.current_level
            && level.nodes.iter().all(|n| program.attempts(&n.id) == 0))
}

fn node_problems(program: &Program, nodes: &[Node], replacing: Option<usize>) -> Vec<String> {
    let mut problems: Vec<String> = nodes
        .iter()
        .enumerate()
        .flat_map(|(i, n)| {
            n.problems()
                .into_iter()
                .map(move |p| format!("nodo {}: {p}", i + 1))
        })
        .collect();
    let taken: std::collections::HashSet<&str> = program
        .levels
        .iter()
        .filter(|l| Some(l.index) != replacing)
        .flat_map(|l| l.nodes.iter().map(|n| n.id.as_str()))
        .collect();
    for (i, n) in nodes.iter().enumerate() {
        if taken.contains(n.id.as_str()) || nodes[..i].iter().any(|m| m.id == n.id) {
            problems.push(format!("id de nodo repetido: {}", n.id));
        }
    }
    problems
}

fn record(program: &mut Program, actor: &str, reason: &str, detail: String, now: &str) {
    program.revisions.push(Revision {
        at: now.into(),
        actor: actor.into(),
        reason: reason.chars().take(300).collect(),
        detail,
    });
    program.updated_at = now.into();
}

/// Da contenido a un nivel que aún no se cursa. Devuelve los motivos si no se puede.
pub fn materialize(
    program: &mut Program,
    level: usize,
    nodes: Vec<Node>,
    actor: &str,
    reason: &str,
    now: &str,
) -> Result<(), Vec<String>> {
    let Some(target) = program.levels.get(level) else {
        return Err(vec!["el nivel no existe".into()]);
    };
    if !editable(program, target) {
        return Err(vec![format!(
            "el nivel {} ya se cursa o está cerrado",
            level + 1
        )]);
    }
    if program.revisions.len() >= MAX_REVISIONS {
        return Err(vec!["se alcanzó el tope de revisiones del programa".into()]);
    }
    let mut problems = node_problems(program, &nodes, Some(level));
    let (min, max) = allowed_nodes(&program.sizing, level);
    let total = program.total_nodes() - target.nodes.len() + nodes.len();
    if nodes.len() < min || nodes.len() > max || total > MAX_NODES_TOTAL {
        problems.push(format!(
            "el nivel admite entre {min} y {max} nodos (recibió {})",
            nodes.len()
        ));
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let detail = format!("nivel {}: {} nodos", level + 1, nodes.len());
    let target = &mut program.levels[level];
    target.planned_nodes = nodes.len();
    target.nodes = nodes;
    record(program, actor, reason, detail, now);
    Ok(())
}

/// Inserta un nivel de refuerzo justo después de `after` (nunca antes de lo ya cursado).
pub fn add_reinforcement(
    program: &mut Program,
    after: usize,
    title: &str,
    goal: &str,
    nodes: Vec<Node>,
    reason: &str,
    now: &str,
) -> Result<(), Vec<String>> {
    if after >= program.levels.len() {
        return Err(vec!["el nivel no existe".into()]);
    }
    if program.levels.len() >= MAX_LEVELS {
        return Err(vec![format!("máximo {MAX_LEVELS} niveles")]);
    }
    if after < program.current_level {
        return Err(vec!["no se puede insertar antes del nivel actual".into()]);
    }
    if program.revisions.len() >= MAX_REVISIONS {
        return Err(vec!["se alcanzó el tope de revisiones del programa".into()]);
    }
    let mut problems = node_problems(program, &nodes, None);
    let (title, goal) = (title.trim(), goal.trim());
    if title.is_empty()
        || title.chars().count() > 160
        || goal.is_empty()
        || goal.chars().count() > 300
    {
        problems.push("título (hasta 160) y meta (hasta 300) son obligatorios".into());
    }
    let (min, max) = allowed_nodes(&program.sizing, after + 1);
    if nodes.len() < min.min(2) || nodes.len() > max {
        problems.push(format!(
            "el refuerzo admite entre {} y {max} nodos (recibió {})",
            min.min(2),
            nodes.len()
        ));
    }
    if program.total_nodes() + nodes.len() > MAX_NODES_TOTAL {
        problems.push(format!("máximo {MAX_NODES_TOTAL} nodos en el programa"));
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let detail = format!("refuerzo «{title}» tras el nivel {}", after + 1);
    program.levels.insert(
        after + 1,
        Level {
            index: after + 1,
            kind: LevelKind::Reinforcement,
            title: title.into(),
            goal: goal.into(),
            status: LevelStatus::Outline,
            planned_nodes: nodes.len(),
            nodes,
            checkpoint: None,
        },
    );
    for (i, level) in program.levels.iter_mut().enumerate() {
        level.index = i;
    }
    record(program, "agent", reason, detail, now);
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::engine::def::fixtures::nodes;
    use crate::engine::def::{Intent, Progress, Sizing};

    /// Programa de tres niveles (3 nodos cada uno): el primero en curso, los otros en esquema.
    pub fn program() -> Program {
        let level = |index, kind, status, nodes: Vec<Node>| Level {
            index,
            kind,
            title: format!("Nivel {}", index + 1),
            goal: "meta".into(),
            status,
            planned_nodes: 3,
            nodes,
            checkpoint: None,
        };
        Program {
            id: "prg_1".into(),
            status: "active".into(),
            intent: Intent {
                topic: "SQL".into(),
                goal: "reportes".into(),
                minutes: 30,
                energy: "media".into(),
                prior_knowledge: "ninguno".into(),
                style: "balanceado".into(),
            },
            objective: "Al terminar podrá consultar datos.".into(),
            sizing: Sizing {
                levels: 3,
                nodes_per_level: vec![3, 3, 3],
                minutes_per_node: 10,
            },
            levels: vec![
                level(0, LevelKind::Learning, LevelStatus::Active, nodes("a", 3)),
                level(1, LevelKind::Learning, LevelStatus::Outline, vec![]),
                level(2, LevelKind::Final, LevelStatus::Outline, vec![]),
            ],
            current_level: 0,
            progress: Default::default(),
            revisions: vec![],
            final_score: None,
            close_reason: None,
            explanations: Default::default(),
            created_at: "t0".into(),
            updated_at: "t0".into(),
        }
    }

    #[test]
    fn a_future_level_can_be_materialized_within_its_range() {
        let mut p = program();
        materialize(&mut p, 1, nodes("b", 3), "agent", "domina", "t1").unwrap();
        assert_eq!(p.levels[1].nodes.len(), 3);
        assert_eq!((p.revisions.len(), p.updated_at.as_str()), (1, "t1"));
        let errors = materialize(&mut p, 2, nodes("c", 6), "agent", "x", "t2").unwrap_err();
        assert!(errors[0].contains("entre 2 y 4"), "{errors:?}");
        assert!(
            p.levels[2].nodes.is_empty(),
            "un parche rechazado no cambia nada"
        );
    }

    #[test]
    fn what_the_student_already_did_cannot_be_touched() {
        let mut p = program();
        p.progress.insert(
            "a1".into(),
            Progress {
                attempts: 1,
                ..Default::default()
            },
        );
        assert!(
            materialize(&mut p, 0, nodes("z", 3), "agent", "x", "t").unwrap_err()[0]
                .contains("ya se cursa")
        );
        p.levels[0].status = LevelStatus::Closed;
        p.current_level = 1;
        assert!(materialize(&mut p, 0, nodes("z", 3), "agent", "x", "t").is_err());
        assert!(
            add_reinforcement(&mut p, 0, "R", "g", nodes("r", 2), "x", "t").unwrap_err()[0]
                .contains("antes del nivel actual")
        );
        assert!(
            materialize(&mut p, 9, nodes("z", 3), "agent", "x", "t").unwrap_err()[0]
                .contains("no existe")
        );
    }

    #[test]
    fn the_current_level_can_be_filled_only_while_nobody_tried_it() {
        let mut p = program();
        p.levels[0].status = LevelStatus::Closed;
        p.current_level = 1;
        materialize(&mut p, 1, nodes("b", 2), "system", "repaso", "t").unwrap();
        p.progress.insert(
            "b1".into(),
            Progress {
                attempts: 1,
                ..Default::default()
            },
        );
        assert!(materialize(&mut p, 1, nodes("c", 2), "agent", "x", "t").is_err());
    }

    #[test]
    fn ids_must_be_unique_across_the_whole_program_and_nodes_well_formed() {
        let mut p = program();
        let errors = materialize(&mut p, 1, nodes("a", 3), "agent", "x", "t").unwrap_err();
        assert!(
            errors.iter().any(|e| e.contains("repetido: a1")),
            "{errors:?}"
        );
        let mut twins = nodes("b", 3);
        twins[2].id = "b1".into();
        assert!(materialize(&mut p, 1, twins, "agent", "x", "t")
            .unwrap_err()
            .iter()
            .any(|e| e.contains("repetido: b1")));
        let mut bad = nodes("b", 3);
        bad[1].question.options.pop();
        assert!(
            materialize(&mut p, 1, bad, "agent", "x", "t").unwrap_err()[0].starts_with("nodo 2:")
        );
        // Reemplazar el contenido de un nivel no choca con sus propios ids anteriores.
        materialize(&mut p, 1, nodes("b", 3), "agent", "x", "t").unwrap();
        materialize(&mut p, 1, nodes("b", 2), "agent", "x", "t").unwrap();
    }

    #[test]
    fn a_reinforcement_goes_right_after_the_closed_level_and_shifts_the_rest() {
        let mut p = program();
        add_reinforcement(
            &mut p,
            0,
            " Refuerzo ",
            "Afianzar",
            nodes("r", 2),
            "falló",
            "t1",
        )
        .unwrap();
        assert_eq!(
            p.levels
                .iter()
                .map(|l| (l.index, l.kind))
                .collect::<Vec<_>>(),
            vec![
                (0, LevelKind::Learning),
                (1, LevelKind::Reinforcement),
                (2, LevelKind::Learning),
                (3, LevelKind::Final)
            ]
        );
        assert_eq!(p.levels[1].title, "Refuerzo");
        assert!(p.revisions[0].detail.contains("tras el nivel 1"));
    }

    #[test]
    fn hard_caps_on_levels_nodes_and_revisions_hold() {
        let mut p = program();
        for i in 0..3 {
            add_reinforcement(&mut p, 0, "R", "g", nodes(&format!("r{i}x"), 2), "x", "t").unwrap();
        }
        assert_eq!(p.levels.len(), MAX_LEVELS);
        assert!(
            add_reinforcement(&mut p, 0, "R", "g", nodes("q", 2), "x", "t").unwrap_err()[0]
                .contains("máximo 6 niveles")
        );

        let mut p = program();
        p.sizing.nodes_per_level = vec![6, 6, 6];
        p.levels[0].nodes = nodes("a", 6);
        materialize(&mut p, 1, nodes("b", 6), "agent", "x", "t").unwrap();
        materialize(&mut p, 2, nodes("c", 6), "agent", "x", "t").unwrap();
        assert!(
            add_reinforcement(&mut p, 0, "R", "g", nodes("r", 3), "x", "t")
                .unwrap_err()
                .iter()
                .any(|e| e.contains("máximo 20 nodos"))
        );

        let mut p = program();
        p.revisions = vec![
            Revision {
                at: "t".into(),
                actor: "agent".into(),
                reason: "x".into(),
                detail: "d".into()
            };
            MAX_REVISIONS
        ];
        assert!(
            materialize(&mut p, 1, nodes("b", 3), "agent", "x", "t").unwrap_err()[0]
                .contains("tope de revisiones")
        );
    }
}
