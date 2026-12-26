//! The plan as a part of the node editor's graph (ADR 0038, step G2).
//!
//! One card per task. Wires: "depends on" between tasks (made from the
//! plan, not stored as edges) and `work.about` from a task to whatever it
//! is about (a thing, a calc, a sheet). Axes: schedule (start date) and
//! task status (stage).

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::describe::{AxisDecl, AxisValue, GraphPart, GraphSource, LinkDecl, NodeInfo, Tone};
use ses_ports::migrate::content_id;
use ses_ports::{Edge, EdgeId, Endpoint, NodeRef, Principal, SesError, SesResult};

use super::PlanService;
use crate::dto::{EditPlanTask, PlanTaskDto, Stage};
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

/// `task` is about `about`: one edge per pair, whoever draws it.
fn about(task: NodeRef, about: NodeRef) -> Edge {
    Edge {
        id: EdgeId(content_id(&format!("{}|{task}|{about}", kinds::ABOUT))),
        kind: kinds::ABOUT.into(),
        endpoints: vec![Endpoint::new("task", task), Endpoint::new("about", about)],
        attrs: BTreeMap::new(),
    }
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

impl PlanService {
    /// One of `project`'s plan tasks, as the plan shows it.
    fn task_of(&self, p: &Principal, project: NodeRef, task: NodeRef) -> SesResult<PlanTaskDto> {
        let plan = self.plan(p, project)?;
        plan.tasks
            .into_iter()
            .find(|t| t.id == task)
            .ok_or_else(|| SesError::Invalid("That is not a task of this project's plan".into()))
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

    fn follow(&self, project: NodeRef, _part: &GraphPart) -> Vec<String> {
        vec![crate::keys::of_project(project)]
    }

    /// `work.about`: a project member ties one of the project's tasks to
    /// what it is about. `plan.depends`: `from` must finish before `to`,
    /// through the same rule as editing the task.
    fn link(
        &self,
        p: &Principal,
        project: NodeRef,
        kind: &str,
        from: NodeRef,
        to: NodeRef,
    ) -> SesResult<()> {
        match kind {
            kinds::ABOUT => {
                self.work_access(p, project)?;
                self.task_of(p, project, from)?;
                self.link_about(p, project, from, about(from, to), to)
            }
            kinds::DEPENDS => {
                self.task_of(p, project, from)?;
                let after = self.task_of(p, project, to)?;
                let mut deps = after.depends_on.clone();
                if deps.contains(&from) {
                    return Ok(());
                }
                deps.push(from);
                self.edit_task(
                    p,
                    to,
                    EditPlanTask {
                        depends_on: Some(deps),
                        ..EditPlanTask::default()
                    },
                )?;
                Ok(())
            }
            other => Err(SesError::Invalid(format!(
                "Planning does not draw {other} links"
            ))),
        }
    }

    fn unlink(&self, p: &Principal, project: NodeRef, edge: &Edge) -> SesResult<()> {
        match edge.kind.as_str() {
            kinds::ABOUT => {
                self.work_access(p, project)?;
                let task = edge
                    .role("task")
                    .ok_or_else(|| SesError::Invalid("That link names no task".into()))?;
                self.unlink_about(p, task, &super::store::link_key(edge.id))?;
                Ok(())
            }
            kinds::DEPENDS => {
                let (Some(before), Some(after)) = (edge.role("before"), edge.role("after")) else {
                    return Err(SesError::Invalid("That link names no tasks".into()));
                };
                let task = self.task_of(p, project, after)?;
                let deps: Vec<NodeRef> = task
                    .depends_on
                    .iter()
                    .copied()
                    .filter(|d| *d != before)
                    .collect();
                self.edit_task(
                    p,
                    after,
                    EditPlanTask {
                        depends_on: Some(deps),
                        ..EditPlanTask::default()
                    },
                )?;
                Ok(())
            }
            other => Err(SesError::Invalid(format!(
                "Planning does not take {other} links away"
            ))),
        }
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
            .axis(axes::TASK_STATUS, status(task.stage))
            .opens_at(format!("/projects/{project}/plan"));
            let info = [("Start", &task.start), ("Due", &task.due)]
                .into_iter()
                .filter_map(|(label, date)| date.as_ref().map(|d| (label, d)))
                .fold(info, |info, (label, date)| info.fact(label, date.clone()));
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
