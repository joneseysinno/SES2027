//! The plan as a part of the node editor's graph (ADR 0038, step G2).
//!
//! One card per task. Wires: "depends on" between tasks (made from the
//! plan, not stored as edges) and `work.about` from a task to whatever it
//! is about (a thing, a calc, a sheet). Axes: schedule (start date) and
//! task status (stage).

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::describe::{AxisDecl, AxisValue, GraphPart, GraphSource, LinkDecl, NodeInfo, Tone};
use ses_ports::migrate::content_id;
use ses_ports::{Edge, EdgeId, Endpoint, NodeRef, Principal, SesResult};

use super::PlanService;
use crate::dto::{PlanTaskDto, Stage};
use crate::kinds;

/// The suite that shows plans.
pub const SUITE: &str = "planning";

/// Axis ids this source fills.
pub mod axes {
    /// Start date, earliest first; unscheduled last.
    pub const SCHEDULE: &str = "schedule";
    /// To do, in progress, in review, done.
    pub const TASK_STATUS: &str = "task_status";
}

/// `YYYY-MM-DD` as a sortable number.
fn day(date: &str) -> Option<i64> {
    let mut it = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    Some(y * 10_000 + m * 100 + d)
}

fn schedule(task: &PlanTaskDto) -> AxisValue {
    match task.start.as_deref().and_then(|s| day(s).map(|d| (s, d))) {
        Some((label, rank)) => AxisValue::rank(rank, label),
        None => AxisValue::rank(i64::MAX, "Unscheduled"),
    }
}

fn status(stage: Stage) -> AxisValue {
    let rank = Stage::ALL.iter().position(|s| *s == stage).unwrap_or(0);
    AxisValue::rank(rank as i64, stage.label())
}

/// "`task` depends on `on`", made from the plan with a stable id.
fn depends(task: NodeRef, on: NodeRef) -> Edge {
    Edge {
        id: EdgeId(content_id(&format!("{}|{task}|{on}", kinds::DEPENDS))),
        kind: kinds::DEPENDS.into(),
        endpoints: vec![Endpoint::new("before", on), Endpoint::new("after", task)],
        attrs: BTreeMap::new(),
    }
}

impl GraphSource for PlanService {
    fn suite(&self) -> &'static str {
        SUITE
    }

    fn link_kinds(&self) -> Vec<LinkDecl> {
        vec![
            LinkDecl::new(kinds::DEPENDS, SUITE, "Before", "before", "after"),
            LinkDecl::new(kinds::ABOUT, SUITE, "About", "task", "about")
                .reaching(&["drafting", "analysis"]),
        ]
    }

    fn axes(&self) -> Vec<AxisDecl> {
        vec![
            AxisDecl::new(axes::SCHEDULE, "Schedule"),
            AxisDecl::new(axes::TASK_STATUS, "Task status"),
        ]
    }

    fn part(&self, p: &Principal, project: NodeRef) -> SesResult<GraphPart> {
        let plan = self.plan(p, project)?;
        let mut part = GraphPart::default();
        let ids: BTreeSet<NodeRef> = plan.tasks.iter().map(|t| t.id).collect();
        let mut seen = BTreeSet::new();
        for task in &plan.tasks {
            let tone = if task.late {
                Tone::Bad
            } else if task.done() {
                Tone::Good
            } else if task.stage == Stage::Todo {
                Tone::Neutral
            } else {
                Tone::Busy
            };
            let badge = if task.late {
                "Late"
            } else {
                task.stage.label()
            };
            let info = NodeInfo {
                subtitle: plan.phase_name(&task.phase),
                ..NodeInfo::new(task.name.clone(), SUITE)
            }
            .badge(badge, tone)
            .axis(axes::SCHEDULE, schedule(task))
            .axis(axes::TASK_STATUS, status(task.stage));
            part.nodes.insert(task.id, info);
            for on in &task.depends_on {
                if ids.contains(on) {
                    part.links.push(depends(task.id, *on));
                }
            }
            for edge in self.graph.edges_at(&task.id, Some(kinds::ABOUT))? {
                if edge.role("task") == Some(task.id) && seen.insert(edge.id) {
                    part.links.push(edge);
                }
            }
        }
        Ok(part)
    }
}
