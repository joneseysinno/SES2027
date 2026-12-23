use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{
    Endpoint, ExpectVersion, NewEdge, NewWorkTask, NodeRef, Op, Prepared, Principal,
    ProjectAccess, SesError, SesResult, TaskChange, TaskTime, TimerDto, WorkTask, current_work_name, now_ms, spaces,
};

use crate::dto::*;
use crate::kinds;
use crate::schedule::{self, Item, fmt_date, make_key, parse_date, workdays_between};

use super::service::{
    ItemRec, PlanRec, PlanService, TemplateRec, can_edit_templates, clean_date, clean_text, today,
};
use super::flow::{Signals, card_for, lead_of, stamps_held};
use super::store::{self, Persist};
use super::templates::normalize;

/// See [`PlanService::card_links`].
#[derive(Default)]
pub(super) struct CardLinks {
    about: Vec<AboutLink>,
    revision: u64,
}

impl PlanService {
    fn find_plan(&self, project: NodeRef) -> SesResult<Option<(NodeRef, PlanRec)>> {
        for edge in self.graph.edges_at(&project, Some(kinds::PLAN_OF))? {
            if edge.role("project") != Some(project) {
                continue;
            }
            if let Some(node) = edge.role("plan")
                && let Some(rec) = PlanRec::read(&*self.graph, node)?
            {
                return Ok(Some((node, rec)));
            }
        }
        Ok(None)
    }

    /// The stored plan, or a new empty one (not stored until [`Self::save`]).
    pub(super) fn plan_or_new(&self, project: NodeRef) -> SesResult<(Option<NodeRef>, PlanRec)> {
        Ok(match self.find_plan(project)? {
            Some((node, rec)) => (Some(node), rec),
            None => (
                None,
                PlanRec {
                    project: Some(project),
                    ..Default::default()
                },
            ),
        })
    }

    /// Write the plan, the project suite's prepared steps and `extra` as one
    /// command, then say on the project's feed what happened. `expect`
    /// refuses the whole command when someone else changed that node first.
    pub(super) fn save(
        &self,
        p: &Principal,
        node: Option<NodeRef>,
        rec: &mut PlanRec,
        prepared: Prepared,
        extra: Vec<Op>,
        expect: Option<Op>,
    ) -> SesResult<NodeRef> {
        rec.updated_at = now_ms();
        let project = rec.project.expect("plans name their project");
        let mut ops: Vec<Op> = expect.into_iter().collect();
        ops.extend(prepared.ops);
        let node = match node {
            Some(n) => n,
            None => self.graph.alloc_node(spaces::PLAN)?,
        };
        ops.extend(store::plan_ops(&*self.graph, node, rec)?);
        if self.graph.version(&node)? == 0 {
            ops.push(Op::Link(NewEdge::new(
                kinds::PLAN_OF,
                vec![Endpoint::new("plan", node), Endpoint::new("project", project)],
            )));
        }
        ops.extend(extra);
        // Removing a task drops every relationship at it, some of which the
        // plan drops too: each goes once.
        let mut gone = BTreeSet::new();
        ops.retain(|op| match op {
            Op::Unlink(id) => gone.insert(*id),
            _ => true,
        });
        self.graph.apply(ops)?;
        for n in &prepared.notes {
            self.note(project, p, n);
        }
        Ok(node)
    }

    /// Save a change to the plan as a whole, on top of the version it was
    /// made from.
    fn save_shape(
        &self,
        p: &Principal,
        node: Option<NodeRef>,
        rec: &mut PlanRec,
        expect: ExpectVersion,
    ) -> SesResult<NodeRef> {
        let node = match node {
            Some(n) => n,
            None => self.graph.alloc_node(spaces::PLAN)?,
        };
        self.save(p, Some(node), rec, Prepared::default(), Vec::new(), expect.op(node))
    }

    pub(super) fn read_access(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess> {
        let a = self.work.access(p, project)?;
        if a.read {
            Ok(a)
        } else {
            Err(SesError::Forbidden("You are not on this project".into()))
        }
    }

    pub(super) fn work_access(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess> {
        let a = self.work.access(p, project)?;
        if a.work {
            Ok(a)
        } else {
            Err(SesError::Forbidden(
                "Only members of this project can change its plan".into(),
            ))
        }
    }

    pub(super) fn manage_access(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess> {
        let a = self.work.access(p, project)?;
        if a.manage {
            Ok(a)
        } else {
            Err(SesError::Forbidden(
                "Only a project manager can do that".into(),
            ))
        }
    }

    // --- reading ---------------------------------------------------------

    /// The plan's items joined with the project's tasks. Tasks someone added
    /// on the project's Tasks list (not through the plan) show up under
    /// "Other" so nothing goes missing.
    pub(super) fn joined(&self, rec: &PlanRec, tasks: &[WorkTask]) -> Vec<(ItemRec, WorkTask)> {
        let by_id: BTreeMap<NodeRef, &WorkTask> = tasks.iter().map(|t| (t.id, t)).collect();
        let mut out: Vec<(ItemRec, WorkTask)> = rec
            .items
            .iter()
            .filter_map(|i| by_id.get(&i.id()).map(|t| (i.clone(), (*t).clone())))
            .collect();
        let planned: BTreeSet<NodeRef> = rec.items.iter().map(|i| i.id()).collect();
        for t in tasks {
            if !planned.contains(&t.id) {
                out.push((
                    ItemRec {
                        task: Some(t.id),
                        ..Default::default()
                    },
                    t.clone(),
                ));
            }
        }
        out
    }

    pub(super) fn task_dto(
        item: &ItemRec,
        task: &WorkTask,
        open: &BTreeSet<NodeRef>,
        flow: StepFlow,
        today: &str,
        time: &[&TaskTime],
        timers: &[&TimerDto],
        seen: CardLinks,
    ) -> PlanTaskDto {
        let checklist = keyed(item.checklist.clone());
        // The project suite's done flag wins: someone may have ticked the task
        // off (or reopened it) on the Tasks list.
        // (An approval counts once it is given, whoever ticks its task.)
        let given = flow.rule.gate.is_none() || !flow.needed || flow.passed != Passed::No;
        let stage = match (task.done && given, item.stage) {
            (true, _) => Stage::Done,
            (false, Stage::Done) => Stage::Todo,
            (false, s) => s,
        };
        let late = stage != Stage::Done
            && flow.needed
            && item.due.as_deref().is_some_and(|d| d < today);
        PlanTaskDto {
            id: task.id,
            name: task.name.clone(),
            description: task.description.clone(),
            phase: item.phase.clone(),
            department: item.department.clone(),
            assignee: task.assignee,
            stage,
            start: item.start.clone(),
            due: item.due.clone(),
            hours: item.hours,
            depends_on: item.depends_on.clone(),
            waiting_on: item
                .depends_on
                .iter()
                .filter(|d| open.contains(d))
                .copied()
                .collect(),
            time: card_time(&checklist, time),
            checklist,
            late,
            rate_class: if item.rate_class.is_empty() {
                item.department.clone()
            } else {
                item.rate_class.clone()
            },
            rate_class_set: !item.rate_class.is_empty(),
            billable: item.billable,
            started_at: item.started_at,
            done_at: if stage == Stage::Done { item.done_at } else { None },
            timers: timers.iter().map(|t| (*t).clone()).collect(),
            about: seen.about,
            flow,
            revision: seen.revision,
        }
    }

    /// What the graph says about a card beyond its own body.
    pub(super) fn card_links(&self, plan: Option<NodeRef>, item: &ItemRec) -> SesResult<CardLinks> {
        let task = item.id();
        let mut about: Vec<AboutLink> = Vec::new();
        for e in self.graph.edges_at(&task, Some(kinds::ABOUT))? {
            if e.role("task") != Some(task) {
                continue;
            }
            let Some(node) = e.role("about") else { continue };
            let key = store::link_key(e.id);
            let name = match item.about.iter().find(|a| a.link == key) {
                Some(a) => a.name.clone(),
                None => self.title_of(node),
            };
            about.push(AboutLink { key, name, node: Some(node) });
        }
        for note in &item.about {
            if !about.iter().any(|a| a.key == note.link) {
                about.push(AboutLink { key: note.link.clone(), name: note.name.clone(), node: None });
            }
        }
        about.sort_by(|a, b| a.name.cmp(&b.name).then(a.key.cmp(&b.key)));
        let revision = match plan {
            Some(plan) => self.graph.version(&store::item_node(plan, task))?,
            None => 0,
        };
        Ok(CardLinks { about, revision })
    }

    pub(super) fn dto(
        &self,
        project: NodeRef,
        plan: Option<NodeRef>,
        rec: &PlanRec,
        access: ProjectAccess,
    ) -> SesResult<PlanDto> {
        let tasks = self.work.tasks(project)?;
        let today = today();
        let entries = self.work.time_on_tasks(project)?;
        let timers = self.work.timers_on(project)?;
        let mut time_of: BTreeMap<NodeRef, Vec<&TaskTime>> = BTreeMap::new();
        for e in &entries {
            time_of.entry(e.task).or_default().push(e);
        }
        let mut timers_of: BTreeMap<NodeRef, Vec<&TimerDto>> = BTreeMap::new();
        for t in &timers {
            timers_of.entry(t.task).or_default().push(t);
        }
        let joined = self.joined(rec, &tasks);
        let mut signals = Signals::default();
        let mut board = self.board(project, plan, &joined, &mut signals)?;
        let open = super::flow::open_steps(&board);
        let phase_rank = |key: &str| {
            rec.phases
                .iter()
                .position(|p| p.key == key)
                .unwrap_or(rec.phases.len())
        };
        let mut out: Vec<(usize, usize, PlanTaskDto)> = joined
            .iter()
            .enumerate()
            .map(|(i, (item, task))| {
                Ok((
                    phase_rank(&item.phase),
                    i,
                    Self::task_dto(
                        item,
                        task,
                        &open,
                        board.remove(&task.id).map(|s| s.flow).unwrap_or_default(),
                        &today,
                        time_of.get(&task.id).map(Vec::as_slice).unwrap_or(&[]),
                        timers_of.get(&task.id).map(Vec::as_slice).unwrap_or(&[]),
                        self.card_links(plan, item)?,
                    ),
                ))
            })
            .collect::<SesResult<_>>()?;
        // Phase order, then by date (undated last), then as stored.
        out.sort_by(|a, b| {
            let date = |t: &PlanTaskDto| t.start.clone().unwrap_or_else(|| "9999".into());
            (a.0, date(&a.2), a.1).cmp(&(b.0, date(&b.2), b.1))
        });
        Ok(PlanDto {
            project: self.work.summary(project)?,
            templates: rec.templates.clone(),
            start: rec.start.clone(),
            phases: rec.phases.clone(),
            tasks: out.into_iter().map(|(_, _, t)| t).collect(),
            access,
            today,
            runs: self.run_dtos(rec)?,
            offers: match plan {
                Some(n) => self.offers(project, n, rec, &mut signals)?,
                None => Vec::new(),
            },
            leads: rec.leads.clone(),
            revision: match plan {
                Some(n) => self.graph.version(&n)?,
                None => 0,
            },
        })
    }

    /// A project's plan. A project with no plan yet answers with no phases
    /// and its existing tasks under "Other".
    pub fn plan(&self, p: &Principal, project: NodeRef) -> SesResult<PlanDto> {
        let access = self.read_access(p, project)?;
        let (node, rec) = self.plan_or_new(project)?;
        self.dto(project, node, &rec, access)
    }

    /// Open tasks assigned to the caller on every project, soonest due first.
    pub fn my_work(&self, p: &Principal) -> SesResult<Vec<MyWorkItem>> {
        let mine = self.work.tasks_assigned_to(p.person)?;
        let mut by_project: BTreeMap<NodeRef, Vec<WorkTask>> = BTreeMap::new();
        // Ticked tasks stay in: an approval ticked on the Tasks list has not
        // been given. The done ones go below.
        for t in mine {
            by_project.entry(t.project).or_default().push(t);
        }
        let today = today();
        let mut out = Vec::new();
        for (project, mine) in by_project {
            let summary = self.work.summary(project)?;
            if !summary.is_active() {
                continue;
            }
            let (node, rec) = self.plan_or_new(project)?;
            let all = self.work.tasks(project)?;
            let mut board =
                self.board(project, node, &self.joined(&rec, &all), &mut Signals::default())?;
            let open = super::flow::open_steps(&board);
            let time = self.work.time_on_tasks(project)?;
            let items: BTreeMap<NodeRef, &ItemRec> =
                rec.items.iter().map(|i| (i.id(), i)).collect();
            for t in mine {
                let blank = ItemRec {
                    task: Some(t.id),
                    ..Default::default()
                };
                let item = items.get(&t.id).copied().unwrap_or(&blank);
                let flow = board.remove(&t.id).map(|s| s.flow).unwrap_or_default();
                if !flow.needed {
                    continue;
                }
                let phase = rec
                    .phases
                    .iter()
                    .find(|ph| ph.key == item.phase)
                    .map(|ph| ph.name.clone())
                    .unwrap_or_else(|| "Other".into());
                let entries: Vec<&TaskTime> = time.iter().filter(|e| e.task == t.id).collect();
                let mut task = Self::task_dto(item, &t, &open, flow, &today, &entries, &[], self.card_links(node, item)?);
                // Totals say what is begun and what is left; each entry is
                // the card's to show.
                task.time.log.clear();
                // Finished work comes back when what it rested on changed.
                if task.done() && task.flow.changed.is_empty() {
                    continue;
                }
                out.push(MyWorkItem {
                    project: summary.clone(),
                    phase,
                    left_off: self.left_off_on(p, node, t.id)?,
                    task,
                });
            }
        }
        out.sort_by(|a, b| {
            let key = |m: &MyWorkItem| {
                (
                    m.task.due.clone().unwrap_or_else(|| "9999".into()),
                    m.project.code.clone(),
                    m.task.name.clone(),
                )
            };
            key(a).cmp(&key(b))
        });
        Ok(out)
    }

    // --- templates into plans --------------------------------------------

    /// Lay a template out on a project: its phases join the plan (a phase
    /// with the same name is shared), its tasks become project tasks with
    /// dates from `start`, and each department's tasks go to its lead.
    /// Applying a second template adds to the plan rather than replacing it.
    pub fn apply_template(
        &self,
        p: &Principal,
        project: NodeRef,
        req: ApplyTemplate,
    ) -> SesResult<PlanDto> {
        let lock = self.graph.command();
        self.manage_access(p, project)?;
        let trec: TemplateRec = self.load(req.template, spaces::PLAN_TEMPLATE, "template")?;
        let body = normalize(trec.body.clone());
        let (node, mut rec) = self.plan_or_new(project)?;

        let start = match req.start.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => clean_date("The start date", s)?,
            None => rec.start.clone().unwrap_or_else(today),
        };
        let start_day = parse_date(&start).expect("checked above");
        let dates = schedule::schedule_template(&body, start_day).map_err(SesError::Invalid)?;

        // Leads join the team first so tasks can be assigned to them.
        let mut changes: Vec<TaskChange> =
            req.leads.iter().map(|l| TaskChange::Join(l.person)).collect();
        let mut leads = req.leads.clone();
        leads.extend(rec.leads.iter().cloned());

        // Phases: reuse one with the same name, else add it.
        let phase_map: BTreeMap<String, String> = body
            .phases
            .iter()
            .map(|ph| (ph.key.clone(), self.phase_for(&mut rec, &body, &ph.key)))
            .collect();

        // Optional and repeated steps wait to be added; the rest are laid out.
        let steps: Vec<&TemplateTask> = body.tasks.iter().filter(|t| t.rule.laid_out()).collect();
        changes.extend(steps.iter().map(|t| {
            TaskChange::Add(NewWorkTask {
                name: t.name.clone(),
                description: t.description.clone(),
                assignee: lead_of(&leads, &t.department),
            })
        }));
        let prepared = self.work.prepare(p, project, changes)?;
        let made = prepared.made.clone();
        let ids: BTreeMap<&str, NodeRef> =
            steps.iter().zip(&made).map(|(t, w)| (t.key.as_str(), w.id)).collect();
        let run = rec.templates.len() as u32;
        let on_board = |k: &str| ids.contains_key(k);
        for (t, w) in steps.iter().zip(&made) {
            let waits = crate::merge::waits_on(&body, t, &on_board);
            rec.items.push(card_for(
                t,
                run,
                w.id,
                phase_map[&t.phase].clone(),
                dates[&t.key].0,
                waits.iter().map(|k| ids[k.as_str()]).collect(),
            ));
        }
        if rec.start.is_none() {
            rec.start = Some(start.clone());
        }
        rec.templates.push(body.name.clone());

        let node = match node {
            Some(n) => n,
            None => self.graph.alloc_node(spaces::PLAN)?,
        };
        let mut extra = self.lead_ops(node, &req.leads)?;
        extra.push(Op::Link(
            store::edge(
                kinds::FROM_TEMPLATE,
                &[("plan", node), ("template", req.template), ("by", p.person)],
            )
            .attr("run", run.to_string())
            .attr("version", trec.version.to_string()),
        ));
        // Tasks, cards and team are one command: a crash
        // leaves the whole layout or none of it.
        self.save(p, Some(node), &mut rec, prepared, extra, None)?;
        self.note(
            project,
            p,
            &format!(
                "laid out the plan from template \"{}\" ({} tasks, starting {start})",
                body.name,
                made.len()
            ),
        );
        drop(lock);
        self.after(p, project)
    }

    /// Open a project and, if a template is picked, lay out its plan.
    pub fn create_project(&self, p: &Principal, req: NewPlannedProject) -> SesResult<PlanDto> {
        // Check the template and date before the project exists, so a typo
        // does not leave a half-made job behind.
        if let Some(t) = req.template {
            self.load::<TemplateRec>(t, spaces::PLAN_TEMPLATE, "template")?;
        }
        if let Some(s) = req.start.as_deref().filter(|s| !s.trim().is_empty()) {
            clean_date("The start date", s)?;
        }
        let project = self.work.create_project(p, req.project)?;
        match req.template {
            Some(template) => self.apply_template(
                p,
                project.id,
                ApplyTemplate {
                    template,
                    start: req.start,
                    leads: req.leads,
                },
            ),
            None => self.plan(p, project.id),
        }
    }

    // --- changing a plan ---------------------------------------------------

    pub fn add_task(&self, p: &Principal, project: NodeRef, new: NewPlanTask) -> SesResult<PlanDto> {
        let name = clean_text("Task name", &new.name, 200)?;
        let _lock = self.graph.command();
        let access = self.work_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        if !new.phase.is_empty() && !rec.phases.iter().any(|ph| ph.key == new.phase) {
            return Err(SesError::Invalid("That phase is not in the plan".into()));
        }
        let start = new
            .start
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| clean_date("The start date", s))
            .transpose()?;
        let due = new
            .due
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| clean_date("The due date", s))
            .transpose()?;
        check_order(&start, &due)?;
        let mut changes: Vec<TaskChange> = new.assignee.map(TaskChange::Join).into_iter().collect();
        changes.push(TaskChange::Add(NewWorkTask {
            name,
            description: new.description,
            assignee: new.assignee,
        }));
        let prepared = self.work.prepare(p, project, changes)?;
        rec.items.push(ItemRec {
            task: Some(prepared.made[0].id),
            phase: new.phase,
            department: new.department.trim().to_string(),
            stage: Stage::Todo,
            start,
            due,
            hours: new.hours,
            ..Default::default()
        });
        let node = self.save(p, node, &mut rec, prepared, Vec::new(), None)?;
        self.dto(project, Some(node), &rec, access)
    }

    pub fn edit_task(&self, p: &Principal, task: NodeRef, edit: EditPlanTask) -> SesResult<PlanDto> {
        self.edit_task_at(p, task, edit, ExpectVersion::default())
    }

    /// `expect` is the card's version ([`PlanTaskDto::revision`]). The
    /// changes to the task and to its card are written as one command.
    pub fn edit_task_at(
        &self,
        p: &Principal,
        task: NodeRef,
        edit: EditPlanTask,
        expect: ExpectVersion,
    ) -> SesResult<PlanDto> {
        let lock = self.graph.command();
        let current = self.work.task(task)?;
        let project = current.project;
        self.work_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        let tasks = self.work.tasks(project)?;
        let board = self.board(project, node, &self.joined(&rec, &tasks), &mut Signals::default())?;
        let at = match rec.items.iter().position(|i| i.id() == task) {
            Some(i) => i,
            None => {
                rec.items.push(ItemRec {
                    task: Some(task),
                    ..Default::default()
                });
                rec.items.len() - 1
            }
        };
        let mut item = rec.items[at].clone();

        if let Some(phase) = &edit.phase
            && !phase.is_empty()
            && !rec.phases.iter().any(|ph| &ph.key == phase)
        {
            return Err(SesError::Invalid("That phase is not in the plan".into()));
        }
        let start = match &edit.start {
            Some(Some(s)) if !s.trim().is_empty() => Some(clean_date("The start date", s)?),
            Some(_) => None,
            None => item.start.clone(),
        };
        let due = match &edit.due {
            Some(Some(s)) if !s.trim().is_empty() => Some(clean_date("The due date", s)?),
            Some(_) => None,
            None => item.due.clone(),
        };
        check_order(&start, &due)?;
        if let Some(deps) = &edit.depends_on {
            let in_plan: BTreeSet<NodeRef> = tasks.iter().map(|t| t.id).collect();
            for d in deps {
                if *d == task {
                    return Err(SesError::Invalid("A task cannot wait on itself".into()));
                }
                if !in_plan.contains(d) {
                    return Err(SesError::Invalid(
                        "A task can only wait on tasks of the same project".into(),
                    ));
                }
            }
            // No circles: check the whole plan with the new list in place.
            let mut items: Vec<Item<NodeRef>> = rec
                .items
                .iter()
                .map(|i| Item {
                    key: i.id(),
                    offset: 0,
                    days: 1,
                    depends_on: if i.id() == task { deps.clone() } else { i.depends_on.clone() },
                })
                .collect();
            items.dedup_by_key(|i| i.key);
            if schedule::dependency_order(&items).is_err() {
                return Err(SesError::Invalid(
                    "That would make tasks wait on each other in a circle".into(),
                ));
            }
            // Work that waits for a stamp keeps waiting for it.
            let basics = self.work.basics(project)?;
            let mut with = rec.items.clone();
            with[at].depends_on = deps.clone();
            let after = stamps_held(&with, &basics);
            if stamps_held(&rec.items, &basics)
                .iter()
                .any(|(id, by)| by.iter().any(|s| !after[id].contains(s)))
            {
                return Err(SesError::Conflict(
                    "That would let work go on without its stamp. The stamp can be given to someone else.".into(),
                ));
            }
        }

        // Changes the project suite owns go through it, with its rules.
        let mut changes = Vec::new();
        if edit.name.is_some() || edit.description.is_some() {
            let name = edit.name.clone().unwrap_or(current.name.clone());
            let description = edit.description.clone().unwrap_or(current.description.clone());
            changes.push(TaskChange::Rename { task, name, description });
        }
        if let Some(assignee) = edit.assignee
            && assignee != current.assignee
        {
            if let Some(person) = assignee {
                changes.push(TaskChange::Join(person));
            }
            changes.push(TaskChange::Assign { task, person: assignee });
        }
        if let Some(stage) = edit.stage {
            let done = stage == Stage::Done;
            if done != current.done {
                changes.push(TaskChange::Done { task, done });
            }
            let now = now_ms();
            if stage != Stage::Todo && item.started_at.is_none() {
                item.started_at = Some(now);
            }
            if done {
                if item.stage != Stage::Done || item.done_at.is_none() {
                    item.done_at = Some(now);
                }
            } else {
                item.done_at = None;
            }
            item.stage = stage;
        }
        if let Some(class) = edit.rate_class {
            item.rate_class = class.trim().chars().take(60).collect();
        }
        if let Some(b) = edit.billable {
            item.billable = b;
        }

        if let Some(phase) = edit.phase {
            item.phase = phase;
        }
        if let Some(d) = edit.department {
            item.department = d.trim().to_string();
        }
        if let Some(h) = edit.hours {
            item.hours = h.min(10_000);
        }
        if let Some(deps) = edit.depends_on {
            let mut seen = BTreeSet::new();
            item.depends_on = deps.into_iter().filter(|d| seen.insert(*d)).collect();
        }
        if let Some(list) = edit.checklist {
            item.checklist = keyed(
                list.into_iter()
                    .map(|c| CheckItem {
                        key: c.key.trim().chars().take(40).collect(),
                        text: c.text.trim().chars().take(200).collect(),
                        done: c.done,
                        rate_class: c.rate_class.trim().chars().take(60).collect(),
                    })
                    .filter(|c| !c.text.is_empty())
                    .collect(),
            );
        }
        item.start = start;
        item.due = due;
        let node = match node {
            Some(n) => n,
            None => self.graph.alloc_node(spaces::PLAN)?,
        };
        let new_assignee = edit.assignee.filter(|a| *a != current.assignee);
        let extra = match board.get(&task) {
            Some(was) if edit.stage.is_some() || new_assignee.is_some() => {
                self.moved(p, project, store::item_node(node, task), was, &mut item, new_assignee)?
            }
            _ => Vec::new(),
        };
        rec.items[at] = item;
        let prepared = self.work.prepare(p, project, changes)?;
        let card = store::item_node(node, task);
        self.save(p, Some(node), &mut rec, prepared, extra, expect.op(card))?;
        drop(lock);
        self.after(p, project)
    }

    /// Remove a task from the plan and the project. Refused once time is
    /// logged against it.
    pub fn remove_task(&self, p: &Principal, task: NodeRef) -> SesResult<PlanDto> {
        let lock = self.graph.command();
        let current = self.work.task(task)?;
        let project = current.project;
        self.work_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        if rec.items.iter().any(|i| i.id() == task && i.more.rule.gate.as_ref().is_some_and(|g| g.stamp)) {
            return Err(SesError::Conflict(format!(
                "\"{}\" is a stamp. It can be given to someone else, not removed",
                current.name
            )));
        }
        let prepared = self.work.prepare(p, project, vec![TaskChange::Remove(task)])?;
        // What waited on it now waits on what it waited on, so taking a step
        // out never lets work past an approval before it.
        let before = rec.items.iter().find(|i| i.id() == task).map(|i| i.depends_on.clone()).unwrap_or_default();
        rec.items.retain(|i| i.id() != task);
        for i in rec.items.iter_mut() {
            if let Some(at) = i.depends_on.iter().position(|d| *d == task) {
                let own = i.depends_on.clone();
                i.depends_on.splice(at..=at, before.iter().copied().filter(|d| !own.contains(d)));
            }
        }
        self.save(p, node, &mut rec, prepared, Vec::new(), None)?;
        drop(lock);
        self.after(p, project)
    }

    /// Replace the phase list: rename, reorder, add, or drop empty phases.
    pub fn set_phases(&self, p: &Principal, project: NodeRef, phases: Vec<Phase>) -> SesResult<PlanDto> {
        self.set_phases_at(p, project, phases, ExpectVersion::default())
    }

    /// `expect` is the plan's version ([`PlanDto::revision`]).
    pub fn set_phases_at(
        &self,
        p: &Principal,
        project: NodeRef,
        phases: Vec<Phase>,
        expect: ExpectVersion,
    ) -> SesResult<PlanDto> {
        let _lock = self.graph.command();
        let access = self.manage_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        let mut keys = BTreeSet::new();
        let mut clean = Vec::new();
        for ph in phases {
            let name = clean_text("Phase name", &ph.name, 80)?;
            let key = if ph.key.trim().is_empty() {
                make_key(&name, &keys)
            } else {
                ph.key.trim().to_string()
            };
            if !keys.insert(key.clone()) {
                return Err(SesError::Invalid(format!("Two phases share the key \"{key}\"")));
            }
            clean.push(Phase::new(key, name));
        }
        if let Some(lost) = rec.phases.iter().find(|old| {
            !keys.contains(&old.key) && rec.items.iter().any(|i| i.phase == old.key)
        }) {
            return Err(SesError::Conflict(format!(
                "Move the tasks out of \"{}\" before removing it",
                lost.name
            )));
        }
        rec.phases = clean;
        let node = self.save_shape(p, node, &mut rec, expect)?;
        self.dto(project, Some(node), &rec, access)
    }

    /// Move the job to a new start date. Open tasks keep their length and
    /// their distance from the start, and still follow what they wait on;
    /// finished tasks keep their dates.
    pub fn reschedule(&self, p: &Principal, project: NodeRef, start: &str) -> SesResult<PlanDto> {
        self.reschedule_at(p, project, start, ExpectVersion::default())
    }

    /// `expect` is the plan's version ([`PlanDto::revision`]).
    pub fn reschedule_at(
        &self,
        p: &Principal,
        project: NodeRef,
        start: &str,
        expect: ExpectVersion,
    ) -> SesResult<PlanDto> {
        let start = clean_date("The start date", start)?;
        let _lock = self.graph.command();
        let access = self.manage_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        let new_start = parse_date(&start).expect("checked");
        let old_start = rec.start.as_deref().and_then(parse_date).unwrap_or(new_start);
        let done: BTreeSet<NodeRef> = self
            .work
            .tasks(project)?
            .iter()
            .filter(|t| t.done)
            .map(|t| t.id)
            .collect();
        let items: Vec<Item<NodeRef>> = rec
            .items
            .iter()
            .filter(|i| !done.contains(&i.id()))
            .map(|i| {
                let s = i.start.as_deref().and_then(parse_date);
                let d = i.due.as_deref().and_then(parse_date);
                Item {
                    key: i.id(),
                    offset: s
                        .map(|s| workdays_between(old_start, s).max(0) as u32)
                        .unwrap_or(0),
                    days: match (s, d) {
                        (Some(s), Some(d)) => (workdays_between(s, d).max(0) + 1) as u32,
                        _ => 1,
                    },
                    depends_on: i.depends_on.clone(),
                }
            })
            .collect();
        let dates = schedule::schedule(new_start, &items)
            .map_err(|_| SesError::Invalid("Tasks wait on each other in a circle".into()))?;
        for i in rec.items.iter_mut() {
            if let Some((s, d)) = dates.get(&i.id()) {
                i.start = Some(fmt_date(*s));
                i.due = Some(fmt_date(*d));
            }
        }
        rec.start = Some(start.clone());
        let node = self.save_shape(p, node, &mut rec, expect)?;
        self.note(project, p, &format!("moved the plan to start {start}"));
        self.dto(project, Some(node), &rec, access)
    }

    /// Turn this project's plan into a new template, so a job that went well
    /// becomes the starting point for the next one.
    pub fn save_as_template(
        &self,
        p: &Principal,
        project: NodeRef,
        req: SaveAsTemplate,
    ) -> SesResult<TemplateDto> {
        if !can_edit_templates(p) {
            return Err(SesError::Forbidden(
                "Only admins and engineers change templates".into(),
            ));
        }
        let name = clean_text("Template name", &req.name, 120)?;
        let _lock = self.graph.command();
        self.read_access(p, project)?;
        let (_, rec) = self.plan_or_new(project)?;
        let tasks = self.work.tasks(project)?;
        let joined = self.joined(&rec, &tasks);
        if joined.is_empty() {
            return Err(SesError::Invalid("The plan has no tasks to save".into()));
        }

        let mut phases = rec.phases.clone();
        if joined.iter().any(|(i, _)| !phases.iter().any(|ph| ph.key == i.phase)) {
            let taken: BTreeSet<String> = phases.iter().map(|ph| ph.key.clone()).collect();
            phases.push(Phase::new(make_key("other", &taken), "Other"));
        }
        let fallback = phases.last().expect("at least one phase").key.clone();
        let base = rec
            .start
            .as_deref()
            .and_then(parse_date)
            .or_else(|| {
                joined
                    .iter()
                    .filter_map(|(i, _)| i.start.as_deref().and_then(parse_date))
                    .min()
            });

        let mut keys = BTreeSet::new();
        let mut key_of: BTreeMap<NodeRef, String> = BTreeMap::new();
        for (_, t) in &joined {
            let k = make_key(&t.name, &keys);
            keys.insert(k.clone());
            key_of.insert(t.id, k);
        }
        let body = TemplateBody {
            name,
            description: req.description,
            category: req.category,
            phases: phases.clone(),
            tasks: joined
                .iter()
                .map(|(i, t)| {
                    let s = i.start.as_deref().and_then(parse_date);
                    let d = i.due.as_deref().and_then(parse_date);
                    TemplateTask {
                        key: key_of[&t.id].clone(),
                        name: t.name.clone(),
                        description: t.description.clone(),
                        phase: if phases.iter().any(|ph| ph.key == i.phase) {
                            i.phase.clone()
                        } else {
                            fallback.clone()
                        },
                        department: if i.department.is_empty() {
                            "Office".into()
                        } else {
                            i.department.clone()
                        },
                        offset: match (base, s) {
                            (Some(b), Some(s)) => workdays_between(b, s).max(0) as u32,
                            _ => 0,
                        },
                        days: match (s, d) {
                            (Some(s), Some(d)) => (workdays_between(s, d).max(0) + 1) as u32,
                            _ => 1,
                        },
                        hours: i.hours,
                        depends_on: i
                            .depends_on
                            .iter()
                            .filter_map(|d| key_of.get(d).cloned())
                            .collect(),
                        checklist: i.checklist.iter().map(|c| c.text.clone()).collect(),
                        rate_class: i.rate_class.clone(),
                        billable: i.billable,
                        rule: rule_with_keys(i, &joined, &key_of).into(),
                    }
                })
                .collect(),
        };
        let body = normalize(body);
        let wrong = schedule::problems(&body);
        if !wrong.is_empty() {
            return Err(SesError::Invalid(wrong.join(" ")));
        }
        self.store_new_template(p, body, req.owner, None)
    }
}

/// A card's rule for a new template, where its steps have new keys.
fn rule_with_keys(
    item: &ItemRec,
    all: &[(ItemRec, WorkTask)],
    key_of: &BTreeMap<NodeRef, String>,
) -> crate::flow::StepRule {
    let mut rule = item.more.rule.clone();
    // The card is one of the repeats; the template gets it as a plain step.
    rule.repeat = None;
    if let Some(g) = &mut rule.gate {
        g.back_to = all
            .iter()
            .find(|(i, _)| i.more.run == item.more.run && i.more.step == g.back_to)
            .and_then(|(_, t)| key_of.get(&t.id).cloned())
            .unwrap_or_default();
    }
    rule
}

fn check_order(start: &Option<String>, due: &Option<String>) -> SesResult<()> {
    if let (Some(s), Some(d)) = (start, due)
        && d < s
    {
        return Err(SesError::Invalid("The due date is before the start".into()));
    }
    Ok(())
}

/// Give every step a key, keeping the ones it has. Keys stay unique inside
/// the card, so time recorded on a step finds it again.
pub(super) fn keyed(list: Vec<CheckItem>) -> Vec<CheckItem> {
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::with_capacity(list.len());
    for mut c in list {
        if c.key.is_empty() || taken.contains(&c.key) {
            c.key = make_key(&c.text, &taken);
        }
        taken.insert(c.key.clone());
        out.push(c);
    }
    out
}

/// Sum a card's time entries: totals, by step, by person and by rate.
pub(super) fn card_time(checklist: &[CheckItem], entries: &[&TaskTime]) -> CardTime {
    let mut out = CardTime::default();
    let mut steps: BTreeMap<String, StepTime> = BTreeMap::new();
    let mut people: BTreeMap<NodeRef, u32> = BTreeMap::new();
    let mut rates: BTreeMap<String, u32> = BTreeMap::new();
    for e in entries {
        out.minutes += e.minutes;
        out.entries += 1;
        if e.billable {
            out.billable_minutes += e.minutes;
        }
        let s = steps.entry(e.tag.item.clone()).or_insert_with(|| StepTime {
            key: e.tag.item.clone(),
            label: e.tag.item_label.clone(),
            ..Default::default()
        });
        s.minutes += e.minutes;
        if e.billable {
            s.billable_minutes += e.minutes;
        }
        *people.entry(e.person).or_default() += e.minutes;
        // An old name for a type of work counts with its new one.
        *rates
            .entry(current_work_name(&e.tag.rate_class))
            .or_default() += e.minutes;
        if out.first_day.as_deref().is_none_or(|d| e.date.as_str() < d) {
            out.first_day = Some(e.date.clone());
        }
        if out.last_day.as_deref().is_none_or(|d| e.date.as_str() > d) {
            out.last_day = Some(e.date.clone());
        }
    }
    // The card itself, then its steps in order (with their current text),
    // then steps removed since.
    if let Some(s) = steps.remove("") {
        out.by_step.push(s);
    }
    for c in checklist {
        if let Some(mut s) = steps.remove(&c.key) {
            s.label = c.text.clone();
            out.by_step.push(s);
        }
    }
    out.by_step.extend(steps.into_values());
    out.by_person = people.into_iter().collect();
    out.by_person.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out.by_rate = rates.into_iter().collect();
    out.by_rate.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out.log = entries.iter().map(|e| (*e).clone()).collect();
    out.log.sort_by(|a, b| b.date.cmp(&a.date).then(b.entry.cmp(&a.entry)));
    out
}
