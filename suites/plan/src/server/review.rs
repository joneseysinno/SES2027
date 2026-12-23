//! The review desk: one person's approvals on every project, and everything
//! one of them needs on one page (ADR 0141).
//!
//! Like the rest of a workflow, how an approval stands is worked out on every
//! read. Two things are stored: what the team tells the reviewer (an event on
//! the card), and what the reviewer had seen when they last left it, with
//! their own note, which nobody else is given.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{GraphExt, NodeRef, Op, Piece, Prepared, Principal, SesError, SesResult, WorkTask, now_ms};

use super::flow::{Board, Signals, event_edge, open_steps};
use super::service::{ItemRec, PlanRec, PlanService, clean_text, today};
use super::store::{self, LookNode, Saw};
use crate::dto::*;
use crate::kinds;

/// Most things one look remembers.
const MOST_SEEN: usize = 1000;

/// The longest note on where someone left off: a line or two.
const LONGEST_NOTE: usize = 300;

impl LookNode {
    /// The same look with this note, written now.
    fn with_note(self, note: String) -> Self {
        let noted = (!note.is_empty()).then(now_ms);
        LookNode { note, noted, ..self }
    }
}

/// One project's plan, read once for all its approvals.
struct Job {
    project: NodeRef,
    plan: Option<NodeRef>,
    rec: PlanRec,
    tasks: Vec<WorkTask>,
    board: Board,
    open: BTreeSet<NodeRef>,
}

impl Job {
    fn name(&self, task: NodeRef) -> String {
        self.tasks.iter().find(|t| t.id == task).map(|t| t.name.clone()).unwrap_or_else(|| "a step".into())
    }
}

impl PlanService {
    fn job(&self, project: NodeRef) -> SesResult<Job> {
        let (plan, rec) = self.plan_or_new(project)?;
        let tasks = self.work.tasks(project)?;
        let board = self.board(project, plan, &self.joined(&rec, &tasks), &mut Signals::default())?;
        let open = open_steps(&board);
        Ok(Job { project, plan, rec, tasks, board, open })
    }

    /// `task` as an approval, or `None` when it asks nothing of anyone.
    fn review_item(&self, job: &Job, task: NodeRef) -> SesResult<Option<ReviewItem>> {
        let (Some(item), Some(standing), Some(work)) = (
            job.rec.items.iter().find(|i| i.id() == task),
            job.board.get(&task),
            job.tasks.iter().find(|t| t.id == task),
        ) else {
            return Ok(None);
        };
        let flow = standing.flow.clone();
        if flow.rule.gate.is_none() || !flow.needed {
            return Ok(None);
        }
        let given = flow.passed != Passed::No;
        let group = if given {
            ReviewGroup::Changed
        } else if flow.retired {
            return Ok(None);
        } else if flow.ready {
            ReviewGroup::Ready
        } else if flow.round > 0 {
            ReviewGroup::SentBack
        } else {
            ReviewGroup::Coming
        };
        let holds_up = job
            .board
            .values()
            .filter(|s| !s.done && s.flow.needed && !s.flow.retired && s.flow.held_by.contains(&task))
            .count() as u32;
        let mut waiting: Vec<String> = Vec::new();
        if !given {
            let before: BTreeSet<NodeRef> = item
                .depends_on
                .iter()
                .filter(|d| job.open.contains(d))
                .chain(&flow.held_by)
                .copied()
                .collect();
            waiting.extend(before.into_iter().map(|t| job.name(t)));
            waiting.extend(flow.needs.iter().filter(|n| !n.met).map(|n| format!("{} ({})", n.label, n.says)));
        }
        let asked = flow.log.iter().find(|e| e.kind == "sent_back").cloned();
        let phase = job
            .rec
            .phases
            .iter()
            .find(|ph| ph.key == item.phase)
            .map(|ph| ph.name.clone())
            .unwrap_or_else(|| "Other".into());
        let links = self.card_links(job.plan, item)?;
        Ok(Some(ReviewItem {
            project: self.work.summary(job.project)?,
            phase,
            task: Self::task_dto(item, work, &job.open, flow, &today(), &[], &[], links),
            group,
            holds_up,
            waiting,
            asked,
        }))
    }

    /// The caller's approvals on every open project: what changed after they
    /// approved it, then what holds up the most work, then by date.
    pub fn reviews(&self, p: &Principal) -> SesResult<Vec<ReviewItem>> {
        let mut by_project: BTreeMap<NodeRef, Vec<NodeRef>> = BTreeMap::new();
        for t in self.work.tasks_assigned_to(p.person)? {
            by_project.entry(t.project).or_default().push(t.id);
        }
        let mut out = Vec::new();
        for (project, mine) in by_project {
            if !self.work.summary(project)?.is_active() || !self.work.access(p, project)?.read {
                continue;
            }
            // Most projects ask nothing of most people: look before working
            // out how the whole plan stands.
            let (_, rec) = self.plan_or_new(project)?;
            if !rec.items.iter().any(|i| i.more.rule.gate.is_some() && mine.contains(&i.id())) {
                continue;
            }
            let job = self.job(project)?;
            for t in mine {
                let Some(item) = self.review_item(&job, t)? else { continue };
                if item.group == ReviewGroup::Changed && item.task.flow.changed.is_empty() {
                    continue;
                }
                out.push(item);
            }
        }
        out.sort_by_cached_key(|r| {
            let first = if r.group == ReviewGroup::Ready { u32::MAX - r.holds_up } else { 0 };
            (
                r.group,
                first,
                r.task.due.clone().unwrap_or_else(|| "9999".into()),
                r.project.code.clone(),
                r.task.name.clone(),
            )
        });
        Ok(out)
    }

    /// One approval, for anyone who may read its project. The look and the
    /// note are the caller's own.
    pub fn review(&self, p: &Principal, task: NodeRef) -> SesResult<ReviewDto> {
        let project = self.work.task(task)?.project;
        let access = self.read_access(p, project)?;
        let job = self.job(project)?;
        let item = self
            .review_item(&job, task)?
            .ok_or_else(|| SesError::NotFound("That step is not an approval on this job".into()))?;
        let pieces = self.pieces_of(project)?;
        let look = match job.plan {
            Some(plan) => self
                .graph
                .get_record::<LookNode>(&store::look_node(store::item_node(plan, task), p.person))?,
            None => None,
        };
        // A note alone is not a look: there is nothing to compare with yet.
        let looked = look.as_ref().filter(|l| l.at > 0);
        let since = match looked {
            Some(l) => self.since(&l.seen.iter().filter_map(Saw::view).collect::<Vec<_>>(), &pieces)?,
            None => Vec::new(),
        };
        let round = item.task.flow.round;
        let said = item
            .task
            .flow
            .log
            .iter()
            .filter(|e| e.kind == "told" && e.round == round)
            .cloned()
            .collect();
        let before = item.task.depends_on.iter().filter_map(|d| step_before(&job, *d)).collect();
        Ok(ReviewDto {
            basics: self.work.basics(project)?,
            pieces,
            since,
            looked_at: looked.map(|l| l.at),
            note: look.map(|l| l.note).unwrap_or_default(),
            said,
            before,
            can_work: access.work,
            item,
        })
    }

    /// Everything the suites have to look at on `project`. A suite that
    /// cannot answer fails the page: a reviewer must not take a missing list
    /// for an empty one.
    fn pieces_of(&self, project: NodeRef) -> SesResult<Vec<Piece>> {
        let mut out = Vec::new();
        for s in &self.sources {
            let mut list = s.pieces(project)?;
            list.sort_by(|a, b| {
                b.worry
                    .cmp(&a.worry)
                    .then(b.ratio.unwrap_or(-1.0).total_cmp(&a.ratio.unwrap_or(-1.0)))
                    .then(a.title.cmp(&b.title))
                    .then(a.node.cmp(&b.node))
            });
            out.extend(list);
        }
        Ok(out)
    }

    fn since(&self, seen: &[Seen], now: &[Piece]) -> SesResult<Vec<Since>> {
        let was: BTreeMap<NodeRef, &Seen> = seen.iter().map(|s| (s.node, s)).collect();
        let is: BTreeSet<NodeRef> = now.iter().map(|p| p.node).collect();
        let mut out = Vec::new();
        for p in now {
            let one = |what, lines| Since { node: p.node, title: p.title.clone(), what, lines };
            let Some(s) = was.get(&p.node) else {
                out.push(one(SinceKind::Added, Vec::new()));
                continue;
            };
            let mut lines = Vec::new();
            if s.version != p.version {
                for source in &self.sources {
                    if let Some(l) = source.changes(p.node, s.version)? {
                        lines = l;
                        break;
                    }
                }
            } else if s.says == p.says {
                continue;
            }
            // Its words can move while the record stands still: the criteria
            // it reads changed.
            if lines.is_empty() && s.says != p.says {
                lines.push(format!("Was: {}. Now: {}.", words(&s.says), words(&p.says)));
            }
            out.push(one(SinceKind::Changed, lines));
        }
        for s in seen.iter().filter(|s| !is.contains(&s.node)) {
            out.push(Since { node: s.node, title: s.title.clone(), what: SinceKind::Removed, lines: Vec::new() });
        }
        Ok(out)
    }

    /// Refuse a decision on something other than what was on the page.
    pub(super) fn still_as_seen(&self, project: NodeRef, seen: &[Seen]) -> SesResult<()> {
        let moved = self.since(seen, &self.pieces_of(project)?)?;
        if moved.is_empty() {
            return Ok(());
        }
        let names: Vec<&str> = moved.iter().take(3).map(|s| s.title.as_str()).collect();
        let more = moved.len() - names.len();
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        Err(SesError::Conflict(format!(
            "Changed while you were reading: {}{more}. Look at it again before you decide.",
            names.join(", ")
        )))
    }

    /// Store what `p` had seen of `card`, in place of their last look.
    pub(super) fn look_ops(&self, p: &Principal, card: NodeRef, note: String, seen: Vec<Seen>) -> SesResult<Vec<Op>> {
        let seen = seen.into_iter().take(MOST_SEEN).map(Saw::of).collect();
        let now = now_ms();
        let noted = (!note.is_empty()).then_some(now);
        self.put_look(p, card, LookNode { at: now, note, seen, noted })
    }

    fn put_look(&self, p: &Principal, card: NodeRef, look: LookNode) -> SesResult<Vec<Op>> {
        let node = store::look_node(card, p.person);
        let mut ops = vec![Op::put_record(node, &look)?];
        if self.graph.version(&node)? == 0 {
            ops.push(Op::Link(store::edge(
                kinds::LOOK,
                &[("look", node), ("item", card), ("person", p.person)],
            )));
        }
        Ok(ops)
    }

    /// Leave an approval for later. An empty note clears the last one. What
    /// the page compares with stays where the last decision (or the first
    /// look) put it: a change nobody has judged yet must still be there when
    /// they come back.
    pub fn leave_review(&self, p: &Principal, task: NodeRef, req: LeaveReview) -> SesResult<()> {
        let _lock = self.graph.command();
        let project = self.work.task(task)?.project;
        self.read_access(p, project)?;
        let (plan, rec) = self.plan_or_new(project)?;
        let plan = plan
            .filter(|_| rec.items.iter().any(|i| i.id() == task && i.more.rule.gate.is_some()))
            .ok_or_else(|| SesError::NotFound("That step is not an approval on this job".into()))?;
        let note: String = req.note.trim().chars().take(2000).collect();
        let card = store::item_node(plan, task);
        let ops = match self.graph.get_record::<LookNode>(&store::look_node(card, p.person))? {
            Some(last) if last.at > 0 => self.put_look(p, card, last.with_note(note))?,
            _ => self.look_ops(p, card, note, req.seen)?,
        };
        self.graph.apply(ops)?;
        Ok(())
    }

    /// The caller's own note on a card, for when they come back to it.
    pub fn left_off(&self, p: &Principal, task: NodeRef) -> SesResult<LeftOff> {
        let project = self.work.task(task)?.project;
        self.read_access(p, project)?;
        self.left_off_on(p, self.plan_or_new(project)?.0, task)
    }

    pub(super) fn left_off_on(&self, p: &Principal, plan: Option<NodeRef>, task: NodeRef) -> SesResult<LeftOff> {
        let Some(plan) = plan else { return Ok(LeftOff::default()) };
        let look: Option<LookNode> = self.graph.get_record(&store::look_node(store::item_node(plan, task), p.person))?;
        Ok(look.map(|l| LeftOff { note: l.note, at: l.noted }).unwrap_or_default())
    }

    /// Replace it. Empty takes it away. What a reviewer had seen stays.
    pub fn set_left_off(&self, p: &Principal, task: NodeRef, note: &str) -> SesResult<LeftOff> {
        let note: String = note.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_NOTE).collect();
        let _lock = self.graph.command();
        let project = self.work.task(task)?.project;
        self.work_access(p, project)?;
        let (mut plan, mut rec) = self.plan_or_new(project)?;
        // A task added on the Tasks list has no card until something is
        // said about it.
        if !rec.items.iter().any(|i| i.id() == task) {
            rec.items.push(ItemRec { task: Some(task), ..Default::default() });
            plan = Some(self.save(p, plan, &mut rec, Prepared::default(), Vec::new(), None)?);
        }
        let plan = plan.ok_or_else(|| SesError::Internal("a plan with a card has a node".into()))?;
        let card = store::item_node(plan, task);
        let last: LookNode = self.graph.get_record(&store::look_node(card, p.person))?.unwrap_or_default();
        let look = last.with_note(note);
        let out = LeftOff { note: look.note.clone(), at: look.noted };
        self.graph.apply(self.put_look(p, card, look)?)?;
        Ok(out)
    }

    /// Tell whoever reviews next what to look at. From an approval, or from a
    /// step just before one or more.
    pub fn tell_reviewer(&self, p: &Principal, task: NodeRef, says: &str) -> SesResult<PlanDto> {
        let says = clean_text("The note", says, 1000)?;
        let lock = self.graph.command();
        let project = self.work.task(task)?.project;
        self.work_access(p, project)?;
        let (plan, rec) = self.plan_or_new(project)?;
        let open = |i: &&ItemRec| i.more.rule.gate.is_some() && i.more.passed == Passed::No && !i.more.retired;
        let stops: Vec<&ItemRec> = match rec.items.iter().filter(open).find(|i| i.id() == task) {
            Some(i) => vec![i],
            None => rec.items.iter().filter(open).filter(|i| i.depends_on.contains(&task)).collect(),
        };
        let (Some(plan), false) = (plan, stops.is_empty()) else {
            return Err(SesError::Invalid("No open approval comes right after that step".into()));
        };
        let ops = stops
            .iter()
            .map(|i| Op::Link(event_edge(store::item_node(plan, i.id()), p.person, "told", &says, i.more.round)))
            .collect();
        self.graph.apply(ops)?;
        drop(lock);
        self.plan(p, project)
    }
}

fn words(s: &str) -> &str {
    if s.is_empty() { "nothing noted" } else { s }
}

fn step_before(job: &Job, task: NodeRef) -> Option<StepBefore> {
    let work = job.tasks.iter().find(|t| t.id == task)?;
    let standing = job.board.get(&task).filter(|s| s.flow.needed)?;
    let unticked = job
        .rec
        .items
        .iter()
        .find(|i| i.id() == task)
        .map(|i| i.checklist.iter().filter(|c| !c.done).map(|c| c.text.clone()).collect())
        .unwrap_or_default();
    Some(StepBefore { task, name: work.name.clone(), assignee: work.assignee, done: standing.done, unticked })
}
