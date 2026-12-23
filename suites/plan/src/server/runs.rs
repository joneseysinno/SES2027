//! Moving a job to a newer version of the workflow it was laid out from.
//!
//! A job never moves by itself. The comparison is read first, step by step;
//! taking it is one command, refused when the workflow or the plan moved on
//! in between.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{ExpectVersion, NewWorkTask, NodeRef, Op, Principal, SesError, SesResult, TaskChange, WorkTask, spaces};

use super::flow::{card_for, lead_of, run_cards, stamps_held};
use super::plans::keyed;
use super::service::{ItemRec, PlanRec, PlanService, RunRec, TemplateRec, today};
use super::store::{self, Persist};
use crate::dto::*;
use crate::kinds;
use crate::merge::{change, merge_step, waits_on};
use crate::schedule::{Item, add_workdays, dependency_order, fmt_date, parse_date, schedule_template, workdays_between};

/// Which cards start before something they wait on is due.
fn overlaps(items: &[ItemRec]) -> BTreeSet<(NodeRef, NodeRef)> {
    let due: BTreeMap<NodeRef, _> = items
        .iter()
        .filter_map(|i| Some((i.id(), i.due.as_deref().and_then(parse_date)?)))
        .collect();
    items
        .iter()
        .filter_map(|i| Some((i, i.start.as_deref().and_then(parse_date)?)))
        .flat_map(|(i, start)| {
            i.depends_on.iter().filter(|d| due.get(d).is_some_and(|due| *due >= start)).map(|d| (i.id(), *d)).collect::<Vec<_>>()
        })
        .collect()
}

/// Move the cards that now start before what they wait on is due, and those
/// after them, to the next working day; each keeps its length. Overlaps the
/// job had already (`tight`) were somebody's choice, and work that has begun
/// keeps its dates.
fn push_later(items: &mut [ItemRec], tight: &BTreeSet<(NodeRef, NodeRef)>, tasks: &[WorkTask]) {
    let places: Vec<Item<NodeRef>> = items
        .iter()
        .map(|i| Item { key: i.id(), offset: 0, days: 1, depends_on: i.depends_on.clone() })
        .collect();
    let Ok(order) = dependency_order(&places) else { return };
    let begun: BTreeSet<NodeRef> = tasks.iter().filter(|t| t.done).map(|t| t.id).collect();
    for id in order {
        let Some(at) = items.iter().position(|i| i.id() == id) else { continue };
        let i = &items[at];
        if i.stage != Stage::Todo || begun.contains(&id) {
            continue;
        }
        let Some(start) = i.start.as_deref().and_then(parse_date) else { continue };
        let days = i.due.as_deref().and_then(parse_date).map_or(0, |d| workdays_between(start, d).max(0));
        let free = i
            .depends_on
            .iter()
            .filter(|d| !tight.contains(&(id, **d)))
            .filter_map(|d| items.iter().find(|i| i.id() == *d)?.due.as_deref().and_then(parse_date))
            .map(|due| add_workdays(due, 1))
            .max();
        if let Some(free) = free.filter(|f| *f > start) {
            items[at].start = Some(fmt_date(free));
            items[at].due = Some(fmt_date(add_workdays(free, days as u32)));
        }
    }
}

/// What an update does, before any of it is stored.
struct Moved {
    to: u32,
    body: TemplateBody,
    changes: Vec<StepChange>,
    /// Cards to rewrite, as the merged step, and whether the merge took the
    /// new waits.
    write: Vec<(NodeRef, TemplateTask, bool)>,
    remove: Vec<NodeRef>,
    retire: Vec<NodeRef>,
    add: Vec<TemplateTask>,
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v.dedup();
    v
}

impl PlanService {
    fn run_of<'a>(&self, rec: &'a PlanRec, run: u32) -> SesResult<&'a RunRec> {
        rec.runs
            .iter()
            .find(|r| r.run == run && r.version > 0)
            .ok_or_else(|| SesError::NotFound(
                "That part of the plan was laid out before workflows had versions".into(),
            ))
    }

    fn compare(
        &self,
        rec: &PlanRec,
        tasks: &[WorkTask],
        run: &RunRec,
        add_past: &[String],
    ) -> SesResult<Moved> {
        let template: TemplateRec = self.load(run.template, spaces::PLAN_TEMPLATE, "template")?;
        let old = store::body_at(&*self.graph, run.template, run.version)?.ok_or_else(|| {
            SesError::Internal(format!("version {} of the workflow is not in its history", run.version))
        })?;
        let new = template.body;
        let task_of: BTreeMap<NodeRef, &WorkTask> = tasks.iter().map(|t| (t.id, t)).collect();
        let cards = run_cards(rec, run.run);
        let step_of: BTreeMap<NodeRef, &str> = cards
            .iter()
            .flat_map(|(k, ids)| ids.iter().map(move |id| (*id, k.as_str())))
            .collect();
        let old_steps: BTreeMap<&str, &TemplateTask> = old.tasks.iter().map(|t| (t.key.as_str(), t)).collect();
        let new_steps: BTreeMap<&str, &TemplateTask> = new.tasks.iter().map(|t| (t.key.as_str(), t)).collect();
        let started = |i: &ItemRec| i.stage != Stage::Todo || i.started_at.is_some();
        let done = |id: NodeRef| task_of.get(&id).is_some_and(|t| t.done);
        let mut timed: BTreeSet<NodeRef> = BTreeSet::new();
        if let Some(project) = rec.project {
            timed.extend(self.work.time_on_tasks(project)?.iter().map(|t| t.task));
        }

        let mut out = Moved {
            to: template.version,
            body: new.clone(),
            changes: Vec::new(),
            write: Vec::new(),
            remove: Vec::new(),
            retire: Vec::new(),
            add: Vec::new(),
        };

        // New steps first, so the merge knows what will be on the board.
        for (n, step) in new.tasks.iter().enumerate() {
            if old_steps.contains_key(step.key.as_str())
                || cards.contains_key(&step.key)
                || !step.rule.laid_out()
            {
                continue;
            }
            // Does anything after it already run? Then the job is past it.
            let mut after: BTreeSet<&str> = BTreeSet::from([step.key.as_str()]);
            loop {
                let more: Vec<&str> = new
                    .tasks
                    .iter()
                    .filter(|t| !after.contains(t.key.as_str()))
                    .filter(|t| t.depends_on.iter().any(|d| after.contains(d.as_str())))
                    .map(|t| t.key.as_str())
                    .collect();
                if more.is_empty() {
                    break;
                }
                after.extend(more);
            }
            let past = rec.items.iter().any(|i| {
                i.more.run == Some(run.run)
                    && after.contains(i.more.step.as_str())
                    && (started(i) || done(i.id()))
            });
            let stamp = step.rule.gate.as_ref().is_some_and(|g| g.stamp);
            let kind = if past { ChangeKind::AddedPast } else { ChangeKind::Added };
            let says = match (past, stamp) {
                (true, _) => vec!["work after it has already started".to_string()],
                (false, true) => vec!["a stamp".to_string()],
                _ => Vec::new(),
            };
            out.changes.push(change(step, kind, says));
            if !past || add_past.contains(&step.key) {
                out.add.push(new.tasks[n].clone());
            }
        }

        let had = |k: &str| cards.contains_key(k);
        let added: BTreeSet<String> = out.add.iter().map(|t| t.key.clone()).collect();
        let will = |k: &str| added.contains(k) || (cards.contains_key(k) && new_steps.contains_key(k));
        for item in rec.items.iter().filter(|i| i.more.run == Some(run.run) && !i.more.retired) {
            let id = item.id();
            let (Some(task), Some(old_step)) = (task_of.get(&id), old_steps.get(item.more.step.as_str())) else {
                continue;
            };
            let Some(new_step) = new_steps.get(item.more.step.as_str()) else {
                let stamp = item.more.rule.gate.as_ref().is_some_and(|g| g.stamp);
                let named = TemplateTask { name: task.name.clone(), ..(*old_step).clone() };
                if stamp && item.more.passed == Passed::No {
                    out.changes.push(change(&named, ChangeKind::Changed, vec![
                        "the stamp stays: it cannot be dropped from a job".into(),
                    ]));
                } else if task.done {
                    out.changes.push(change(&named, ChangeKind::Finished, vec!["no longer in the workflow".into()]));
                } else if started(item) || timed.contains(&id) || stamp {
                    out.changes.push(change(&named, ChangeKind::Retired, Vec::new()));
                    out.retire.push(id);
                } else {
                    out.changes.push(change(&named, ChangeKind::Removed, Vec::new()));
                    out.remove.push(id);
                }
                continue;
            };
            if task.done {
                if old_step != new_step {
                    let named = TemplateTask { name: task.name.clone(), ..(*old_step).clone() };
                    out.changes.push(change(&named, ChangeKind::Finished, Vec::new()));
                }
                continue;
            }
            // The card as a step, so the job is one more copy to merge.
            let phase_name = rec.phases.iter().find(|p| p.key == item.phase).map(|p| p.name.as_str());
            let same_phase = |b: &TemplateBody, key: &str| {
                b.phases.iter().any(|p| p.key == key && Some(p.name.as_str()) == phase_name)
            };
            let base = TemplateTask {
                days: old_step.days.max(1),
                depends_on: sorted(waits_on(&old, old_step, &had)),
                offset: 0,
                ..(*old_step).clone()
            };
            let theirs = TemplateTask {
                days: new_step.days.max(1),
                depends_on: sorted(waits_on(&new, new_step, &will)),
                offset: 0,
                ..(*new_step).clone()
            };
            // A repeated step's card is named after its item.
            let many = old_step.rule.repeat.is_some();
            let mine = TemplateTask {
                key: item.more.step.clone(),
                name: if many { base.name.clone() } else { task.name.clone() },
                description: task.description.clone(),
                phase: if same_phase(&old, &base.phase) { base.phase.clone() } else { format!("\u{0}{}", item.phase) },
                department: item.department.clone(),
                offset: 0,
                days: match (item.start.as_deref().and_then(parse_date), item.due.as_deref().and_then(parse_date)) {
                    (Some(s), Some(d)) => workdays_between(s, d).max(0) as u32 + 1,
                    _ => base.days,
                },
                hours: item.hours,
                depends_on: sorted(
                    item.depends_on.iter().filter_map(|d| step_of.get(d)).map(|k| k.to_string()).collect(),
                ),
                checklist: item.checklist.iter().map(|c| c.text.clone()).collect(),
                rate_class: item.rate_class.clone(),
                billable: item.billable,
                rule: item.more.rule.clone().into(),
            };
            let (mut merged, says) = merge_step(&base, &theirs, &mine);
            if says.is_empty() {
                continue;
            }
            let named = TemplateTask { name: task.name.clone(), ..merged.clone() };
            out.changes.push(change(&named, ChangeKind::Changed, says));
            if many {
                merged.name = task.name.clone();
            }
            let waits = merged.depends_on != mine.depends_on;
            out.write.push((id, merged, waits));
        }
        Ok(out)
    }

    /// What the newest version would change on this job.
    pub fn run_update(&self, p: &Principal, project: NodeRef, run: u32) -> SesResult<RunUpdate> {
        self.read_access(p, project)?;
        let (_, rec) = self.plan_or_new(project)?;
        let r = self.run_of(&rec, run)?;
        let tasks = self.work.tasks(project)?;
        let moved = self.compare(&rec, &tasks, r, &[])?;
        Ok(RunUpdate { run, name: moved.body.name, from: r.version, to: moved.to, changes: moved.changes })
    }

    /// Move the job. `expect` is the plan's version.
    pub fn take_run_update(
        &self,
        p: &Principal,
        project: NodeRef,
        run: u32,
        req: TakeRunUpdate,
        expect: ExpectVersion,
    ) -> SesResult<PlanDto> {
        let lock = self.graph.command();
        self.manage_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        let r = self.run_of(&rec, run)?.clone();
        let node = node.expect("a run is on a stored plan");
        let tasks = self.work.tasks(project)?;
        let moved = self.compare(&rec, &tasks, &r, &req.add_past)?;
        if moved.to != req.to {
            return Err(SesError::Conflict(
                "The workflow was changed again. Look at the new comparison first.".into(),
            ));
        }
        if moved.to == r.version {
            return Err(SesError::Conflict("The job is on the newest version already".into()));
        }
        let basics = self.work.basics(project)?;
        let stamps = stamps_held(&rec.items, &basics);
        let tight = overlaps(&rec.items);

        let mut changes: Vec<TaskChange> = moved.remove.iter().map(|t| TaskChange::Remove(*t)).collect();
        for (id, step, _) in &moved.write {
            let t = tasks.iter().find(|t| t.id == *id).expect("compared from these");
            if t.name != step.name || t.description != step.description {
                changes.push(TaskChange::Rename {
                    task: *id,
                    name: step.name.clone(),
                    description: step.description.clone(),
                });
            }
        }
        changes.extend(moved.add.iter().map(|t| {
            TaskChange::Add(NewWorkTask {
                name: t.name.clone(),
                description: t.description.clone(),
                assignee: lead_of(&rec.leads, &t.department),
            })
        }));
        let prepared = self.work.prepare(p, project, changes)?;

        // Cards that go or stay behind, then the new ones, so that waits can
        // name every card that will be there.
        rec.items.retain(|i| !moved.remove.contains(&i.id()));
        for i in rec.items.iter_mut() {
            i.depends_on.retain(|d| !moved.remove.contains(d));
            if moved.retire.contains(&i.id()) {
                i.more.retired = true;
            }
        }
        let now = parse_date(&today()).expect("today is a date");
        let from = rec.start.as_deref().and_then(parse_date).unwrap_or(now);
        let dates = schedule_template(&moved.body, from).map_err(SesError::Invalid)?;
        for (step, made) in moved.add.iter().zip(&prepared.made) {
            let phase = self.phase_for(&mut rec, &moved.body, &step.phase);
            let start = dates[&step.key].0.max(now);
            rec.items.push(card_for(step, run, made.id, phase, start, Vec::new()));
        }
        let cards = run_cards(&rec, run);
        let ids = |keys: &[String]| -> Vec<NodeRef> {
            keys.iter().filter_map(|k| cards.get(k)).flatten().copied().collect()
        };
        let on_board = |k: &str| cards.contains_key(k);
        for step in &moved.add {
            let on = ids(&waits_on(&moved.body, step, &on_board));
            let id = cards[&step.key][0];
            rec.items.iter_mut().find(|i| i.id() == id).expect("just added").depends_on = on;
        }
        let in_run: BTreeSet<NodeRef> = cards.values().flatten().copied().collect();
        for (id, step, waits) in &moved.write {
            let phase = match step.phase.strip_prefix('\u{0}') {
                Some(own) => own.to_string(),
                None => self.phase_for(&mut rec, &moved.body, &step.phase),
            };
            let item = rec.items.iter_mut().find(|i| i.id() == *id).expect("compared from these");
            item.phase = phase;
            item.department = step.department.clone();
            if let Some(s) = item.start.as_deref().and_then(parse_date) {
                item.due = Some(fmt_date(add_workdays(s, step.days.max(1) - 1)));
            }
            item.hours = step.hours;
            item.rate_class = step.rate_class.clone();
            item.billable = step.billable;
            item.checklist = keyed(
                step.checklist
                    .iter()
                    .map(|text| {
                        item.checklist.iter().find(|c| c.text == *text).cloned().unwrap_or_else(|| CheckItem::new(text))
                    })
                    .collect(),
            );
            item.more.rule = step.rule.0.clone();
            if *waits {
                item.depends_on.retain(|d| !in_run.contains(d));
                item.depends_on.extend(ids(&step.depends_on));
            }
        }
        // Whatever the new version rearranged, work that waited for a stamp
        // still waits for it.
        let after = stamps_held(&rec.items, &basics);
        for i in rec.items.iter_mut() {
            for s in stamps.get(&i.id()).into_iter().flatten() {
                if !after[&i.id()].contains(s) && !i.depends_on.contains(s) {
                    i.depends_on.push(*s);
                }
            }
        }
        push_later(&mut rec.items, &tight, &tasks);
        if let Some(name) = rec.templates.get_mut(run as usize) {
            *name = moved.body.name.clone();
        }
        let extra = vec![
            Op::Unlink(r.edge.id),
            Op::Link(
                store::edge(
                    kinds::FROM_TEMPLATE,
                    &[("plan", node), ("template", r.template), ("by", r.by.unwrap_or(p.person))],
                )
                .attr("run", run.to_string())
                .attr("version", moved.to.to_string()),
            ),
        ];
        self.save(p, Some(node), &mut rec, prepared, extra, expect.op(node))?;
        self.note(project, p, &format!("moved \"{}\" from version {} to {}", moved.body.name, r.version, moved.to));
        drop(lock);
        self.after(p, project)
    }

    pub(super) fn run_dtos(&self, rec: &PlanRec) -> SesResult<Vec<RunDto>> {
        let mut out = Vec::new();
        for (n, name) in rec.templates.iter().enumerate() {
            let run = rec.runs.iter().find(|r| r.run == n as u32);
            let now = match run {
                Some(r) => TemplateRec::read(&*self.graph, r.template)?,
                None => None,
            };
            let version = run.map_or(0, |r| r.version);
            out.push(RunDto {
                run: n as u32,
                name: name.clone(),
                template: run.filter(|_| now.is_some()).map(|r| r.template),
                version,
                newer: now.as_ref().map(|t| t.version).filter(|v| version > 0 && *v > version),
                required: now.is_some_and(|t| version > 0 && version < t.required),
            });
        }
        Ok(out)
    }
}
