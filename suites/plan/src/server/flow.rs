//! How the steps of a plan stand, the decisions people take on them, and
//! what happens by itself afterwards (ADR 0133).
//!
//! Nothing here is a running process. Whether a step is held, ready, proven
//! or not needed is worked out each time from the plan, the project's facts
//! and the other suites' signals, so it is right after a crash, an edit in
//! another suite, or a year on the shelf. Only decisions are stored: on the
//! card, with an event that says who and why.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak, mpsc};
use std::time::Duration;

use ses_ports::migrate::content_id;
use ses_ports::{
    Edge, EdgeId, Endpoint, ExpectVersion, GraphExt, NewEdge, NodeRef, Op, Principal,
    ProjectBasics, RequestDecl, SesError, SesResult, SignalDecl, SignalState, Tag, TaskChange, WorkTask,
    now_ms, same_work, spaces,
};

use super::service::{ItemRec, PlanRec, PlanService};
use super::store;
use crate::dto::*;
use crate::flow::{Moment, Need, asks, need_words};
use crate::kinds;

/// Most records one finish is tied to. A step proven by more than this is
/// still checked by its signal, just not record by record.
const MOST_PROOF: usize = 300;

/// Every signal the plan's steps name, read once.
#[derive(Default)]
pub(super) struct Signals(BTreeMap<Need, SignalState>);

impl Signals {
    pub(super) fn get(&mut self, svc: &PlanService, project: NodeRef, need: &Need) -> SignalState {
        self.0
            .entry(need.clone())
            .or_insert_with(|| svc.read_signal(project, need))
            .clone()
    }
}

/// A card's standing, with what only the server needs.
pub(super) struct Standing {
    pub(super) flow: StepFlow,
    pub(super) done: bool,
    /// Ids of its events: a reaction happens once per id.
    events: BTreeSet<EdgeId>,
}

pub(super) type Board = BTreeMap<NodeRef, Standing>;

fn is_stamp(item: &ItemRec) -> bool {
    item.more.rule.gate.as_ref().is_some_and(|g| g.stamp)
}

pub(super) fn event_edge(card: NodeRef, by: NodeRef, kind: &str, says: &str, round: u32) -> NewEdge {
    NewEdge::new(kinds::EVENT, vec![Endpoint::new("item", card), Endpoint::new("person", by)])
        .attr("kind", kind)
        .attr("at", now_ms().to_string())
        .attr("says", says)
        .attr("round", round.to_string())
}

fn event_of(e: &Edge) -> CardEvent {
    let number = |k: &str| e.attr(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    CardEvent {
        kind: e.attr("kind").unwrap_or_default().into(),
        by: e.role("person"),
        whom: e.role("whom"),
        at: number("at"),
        says: e.attr("says").unwrap_or_default().into(),
        round: number("round") as u32,
    }
}

/// What a finish is tied to: the step's "done when", and for a stamp also
/// the signals every stamp rests on. The second list is only shown: it does
/// not hold the stamp up.
fn rests_on(item: &ItemRec, decls: &[SignalDecl]) -> (Vec<Need>, Vec<Need>) {
    let said = item.more.rule.done_when.clone();
    let also = decls
        .iter()
        .filter(|d| d.stamped && is_stamp(item) && !said.iter().any(|n| n.signal == d.id && n.detail.trim().is_empty()))
        .map(|d| Need::new(d.id.clone(), ""))
        .collect();
    (said, also)
}

/// The unpassed approvals each card has to wait for, however far before it.
/// A step that is not needed is looked through: skipping a step never skips
/// the approval before it.
pub(super) fn held(items: &[ItemRec], basics: &ProjectBasics) -> BTreeMap<NodeRef, BTreeSet<NodeRef>> {
    let by_id: BTreeMap<NodeRef, &ItemRec> = items.iter().map(|i| (i.id(), i)).collect();
    let stops = |i: &ItemRec| {
        i.more.rule.gate.is_some()
            && i.more.passed == Passed::No
            && !i.more.retired
            && i.more.rule.applies(basics)
    };
    items
        .iter()
        .map(|i| {
            let mut out = BTreeSet::new();
            let mut seen = BTreeSet::new();
            let mut queue = i.depends_on.clone();
            while let Some(d) = queue.pop() {
                if let Some(before) = by_id.get(&d)
                    && seen.insert(d)
                {
                    if stops(before) {
                        out.insert(d);
                    }
                    queue.extend(before.depends_on.iter().copied());
                }
            }
            (i.id(), out)
        })
        .collect()
}

/// The stamps among `held`: these may never be got around.
pub(super) fn stamps_held(items: &[ItemRec], basics: &ProjectBasics) -> BTreeMap<NodeRef, BTreeSet<NodeRef>> {
    let stamps: BTreeSet<NodeRef> = items.iter().filter(|i| is_stamp(i)).map(ItemRec::id).collect();
    held(items, basics)
        .into_iter()
        .map(|(id, by)| (id, by.intersection(&stamps).copied().collect()))
        .collect()
}

impl PlanService {
    /// Everything a workflow may name.
    pub fn catalog(&self) -> Catalog {
        let plan = |id, label| RequestDecl::new(id, "Planning", label);
        let mut requests = vec![
            plan(asks::ASSIGN, "give it to the department's lead"),
            plan(asks::REMIND, "remind its person"),
            plan(asks::FINISH, "mark it done"),
        ];
        requests.extend(self.targets.iter().flat_map(|t| t.requests()));
        Catalog {
            signals: self.sources.iter().flat_map(|s| s.signals()).collect(),
            requests,
        }
    }

    fn read_signal(&self, project: NodeRef, need: &Need) -> SignalState {
        let owner = self
            .sources
            .iter()
            .find(|s| s.signals().iter().any(|d| d.id == need.signal));
        let not = |says: String| SignalState { met: false, says, proof: Vec::new() };
        match owner {
            None => not("nothing here can answer this".into()),
            Some(s) => s
                .read(project, &need.signal, need.detail.trim())
                .unwrap_or_else(|e| not(format!("could not be checked: {e}"))),
        }
    }

    /// How every card of the plan stands right now.
    pub(super) fn board(
        &self,
        project: NodeRef,
        plan: Option<NodeRef>,
        cards: &[(ItemRec, WorkTask)],
        signals: &mut Signals,
    ) -> SesResult<Board> {
        let basics = self.work.basics(project)?;
        let decls = self.catalog().signals;
        let items: Vec<ItemRec> = cards.iter().map(|(i, _)| i.clone()).collect();
        let held = held(&items, &basics);
        // An approval is done when it was given, not when someone ticks its
        // task on the Tasks list.
        let finished: BTreeMap<NodeRef, bool> = cards
            .iter()
            .map(|(i, t)| {
                let stop = i.more.rule.gate.is_some() && i.more.rule.applies(&basics);
                (t.id, t.done && (!stop || i.more.passed != Passed::No))
            })
            .collect();
        let open: BTreeSet<NodeRef> = cards
            .iter()
            .filter(|(i, t)| !finished[&t.id] && !i.more.retired && i.more.rule.applies(&basics))
            .map(|(_, t)| t.id)
            .collect();

        let mut out = Board::new();
        for (item, task) in cards {
            let done = finished[&task.id];
            let more = &item.more;
            let mut flow = StepFlow {
                rule: more.rule.clone(),
                run: more.run,
                step: more.step.clone(),
                needed: more.rule.applies(&basics),
                retired: more.retired,
                held_by: held[&task.id].iter().copied().collect(),
                passed: more.passed,
                round: more.round,
                ..StepFlow::default()
            };
            flow.ready = !done
                && flow.needed
                && flow.held_by.is_empty()
                && !item.depends_on.iter().any(|d| open.contains(d));

            let (said, also) = rests_on(item, &decls);
            let mut read = |list: &[Need]| -> Vec<(String, SignalState)> {
                list.iter().map(|n| (need_words(n, &decls), signals.get(self, project, n))).collect()
            };
            let shown = |states: &[(String, SignalState)]| -> Vec<NeedDto> {
                states
                    .iter()
                    .map(|(label, s)| NeedDto { label: label.clone(), met: s.met, says: s.says.clone() })
                    .collect()
            };
            let mut states = read(&said);
            flow.needs = shown(&states);
            flow.proven = !states.is_empty() && states.iter().all(|(_, s)| s.met);
            if flow.needed {
                let also = read(&also);
                flow.rests = shown(&also);
                if *more.watched {
                    states.extend(also);
                }
            }

            // Only a card of a workflow has anything more to read.
            let mut events = BTreeSet::new();
            if let Some(plan) = plan
                && *more != Default::default()
            {
                let node = store::item_node(plan, task.id);
                let mut log: Vec<(CardEvent, EdgeId)> = Vec::new();
                for e in self.graph.edges_at(&node, Some(kinds::EVENT))? {
                    events.insert(e.id);
                    log.push((event_of(&e), e.id));
                }
                log.sort_by(|a, b| b.0.at.cmp(&a.0.at).then(b.1.cmp(&a.1)));
                flow.log = log.into_iter().map(|(e, _)| e).collect();
                if done && !states.is_empty() {
                    flow.changed = self.changed(node, item, &states)?;
                }
            }
            out.insert(task.id, Standing { flow, done, events });
        }
        Ok(out)
    }

    /// What a finished step rested on that is not as it was.
    fn changed(
        &self,
        card: NodeRef,
        item: &ItemRec,
        states: &[(String, SignalState)],
    ) -> SesResult<Vec<String>> {
        let mut out: Vec<String> = unmet(states)
            .into_iter()
            .filter(|s| !item.more.accepted.contains(s))
            .collect();
        let now: BTreeMap<NodeRef, u64> = states
            .iter()
            .flat_map(|(_, s)| s.proof.iter().map(|p| (p.node, p.version)))
            .collect();
        let then = self.graph.edges_at(&card, Some(kinds::PROOF))?;
        for e in &then {
            let Some(node) = e.role("proof") else { continue };
            let title = e.attr("title").unwrap_or("a record");
            let version = e.attr("version").and_then(|v| v.parse::<u64>().ok());
            match now.get(&node) {
                None => out.push(format!("{title} no longer counts")),
                Some(v) if Some(*v) != version => out.push(format!("{title} changed since")),
                Some(_) => {}
            }
        }
        // Work added after a stamp is not covered by it.
        if *item.more.watched && then.len() < MOST_PROOF {
            let mut had: BTreeSet<NodeRef> = then.iter().filter_map(|e| e.role("proof")).collect();
            for p in states.iter().flat_map(|(_, s)| &s.proof) {
                if had.insert(p.node) {
                    out.push(format!("{} was added since", p.title));
                }
            }
        }
        let lost = (item.more.proofs as usize).saturating_sub(then.len());
        if lost > 0 {
            out.push(format!("{lost} record{} it rested on {} deleted",
                if lost == 1 { "" } else { "s" }, if lost == 1 { "was" } else { "were" }));
        }
        Ok(out)
    }

    /// Tie a finished card to the records that prove it, at the versions they
    /// have now, in place of what it was tied to. Answers what is not true.
    fn settle(
        &self,
        project: NodeRef,
        card: NodeRef,
        item: &mut ItemRec,
        signals: &mut Signals,
        ops: &mut Vec<Op>,
    ) -> SesResult<Vec<String>> {
        self.unsettle(card, item, ops)?;
        let decls = self.catalog().signals;
        let (said, also) = rests_on(item, &decls);
        item.more.watched = is_stamp(item).into();
        let states: Vec<(String, SignalState)> = said
            .iter()
            .chain(&also)
            .map(|n| (need_words(n, &decls), signals.get(self, project, n)))
            .collect();
        let mut seen = BTreeSet::new();
        for p in states.iter().flat_map(|(_, s)| &s.proof) {
            if seen.len() < MOST_PROOF && seen.insert(p.node) {
                ops.push(Op::Link(
                    store::edge(kinds::PROOF, &[("item", card), ("proof", p.node)])
                        .attr("version", p.version.to_string())
                        .attr("title", &p.title),
                ));
            }
        }
        item.more.proofs = seen.len() as u32;
        item.more.accepted = unmet(&states);
        Ok(item.more.accepted.clone())
    }

    fn unsettle(&self, card: NodeRef, item: &mut ItemRec, ops: &mut Vec<Op>) -> SesResult<()> {
        for e in self.graph.edges_at(&card, Some(kinds::PROOF))? {
            ops.push(Op::Unlink(e.id));
        }
        item.more.proofs = 0;
        item.more.watched = false.into();
        item.more.accepted.clear();
        Ok(())
    }

    /// The rules for moving a card by hand. Called with the card as edited,
    /// before it is stored; answers what else to store.
    pub(super) fn moved(
        &self,
        p: &Principal,
        project: NodeRef,
        card: NodeRef,
        was: &Standing,
        item: &mut ItemRec,
        new_assignee: Option<Option<NodeRef>>,
    ) -> SesResult<Vec<Op>> {
        let mut ops = Vec::new();
        let done = item.stage == Stage::Done;
        let stop = item.more.rule.gate.is_some() && was.flow.needed;
        if item.stage != Stage::Todo && !was.done && !was.flow.held_by.is_empty() {
            return Err(self.held_error(&was.flow.held_by, "This step"));
        }
        if done && !was.done {
            if stop && item.more.passed == Passed::No {
                return Err(SesError::Conflict(
                    "This is an approval stop. Approve it, or send it back.".into(),
                ));
            }
            if !item.more.rule.done_when.is_empty() {
                let missing = self.settle(project, card, item, &mut Signals::default(), &mut ops)?;
                if !missing.is_empty() {
                    let says = format!("before this was true: {}", missing.join("; "));
                    ops.push(Op::Link(event_edge(card, p.person, "finished", &says, item.more.round)));
                }
            }
        }
        if !done && was.done {
            self.unsettle(card, item, &mut ops)?;
            if item.more.passed != Passed::No {
                item.more.passed = Passed::No;
                ops.push(Op::Link(event_edge(card, p.person, "reopened", "", item.more.round)));
            }
        }
        if let Some(whom) = new_assignee
            && stop
        {
            let mut e = event_edge(card, p.person, "reassigned", "", item.more.round);
            if let Some(whom) = whom {
                e.endpoints.push(Endpoint::new("whom", whom));
            }
            ops.push(Op::Link(e));
        }
        Ok(ops)
    }

    fn held_error(&self, by: &[NodeRef], what: &str) -> SesError {
        let names: Vec<String> = by
            .iter()
            .filter_map(|t| self.work.task(*t).ok())
            .map(|t| format!("\"{}\"", t.name))
            .collect();
        SesError::Conflict(format!("{what} waits for an approval: {}", names.join(", ")))
    }

    /// Approve, send back, go on without, or accept a change. `expect` is the
    /// card's version.
    pub fn decide(
        &self,
        p: &Principal,
        task: NodeRef,
        req: Decide,
        expect: ExpectVersion,
    ) -> SesResult<PlanDto> {
        let lock = self.graph.command();
        let project = self.work.task(task)?.project;
        self.work_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        let missing = || SesError::NotFound("That task is not on the plan".into());
        let node = node.ok_or_else(missing)?;
        let at = rec.items.iter().position(|i| i.id() == task).ok_or_else(missing)?;
        let tasks = self.work.tasks(project)?;
        let mut signals = Signals::default();
        let board = self.board(project, Some(node), &self.joined(&rec, &tasks), &mut signals)?;
        let was = &board[&task];
        let card = store::item_node(node, task);
        let reason: String = req.reason.trim().chars().take(1000).collect();
        let because = |why: &str| {
            if reason.is_empty() {
                Err(SesError::Invalid(format!("Say why {why}")))
            } else {
                Ok(())
            }
        };
        let mut item = rec.items[at].clone();
        let gate = item.more.rule.gate.clone();
        if req.decision != Decision::Accept && gate.is_none() {
            return Err(SesError::Invalid("That step is not an approval stop".into()));
        }
        let gate = gate.unwrap_or_default();
        // Both vouch for the work as it was on the page.
        if matches!(req.decision, Decision::Approve | Decision::Accept)
            && let Some(seen) = &req.seen
        {
            self.still_as_seen(project, seen)?;
        }
        let mut changes = Vec::new();
        let mut extra = Vec::new();
        let kind = match req.decision {
            Decision::Approve | Decision::Override => {
                if item.more.passed != Passed::No {
                    return Err(SesError::Conflict("That is already approved".into()));
                }
                if !was.flow.held_by.is_empty() {
                    return Err(self.held_error(&was.flow.held_by, "This approval"));
                }
                let approve = req.decision == Decision::Approve;
                if gate.stamp && !approve {
                    return Err(SesError::Forbidden(
                        "A stamp cannot be overridden. It can be given to another engineer.".into(),
                    ));
                }
                if gate.stamp && tasks.iter().find(|t| t.id == task).and_then(|t| t.assignee) != Some(p.person) {
                    return Err(SesError::Forbidden(
                        "Only the person this stamp is assigned to can give it. Assign it to them first.".into(),
                    ));
                }
                if !approve {
                    because("the work goes on without this approval")?;
                } else if !was.flow.ready || was.flow.needs.iter().any(|n| !n.met) {
                    because("you approve it before the work it covers is finished")?;
                }
                item.more.passed = if approve { Passed::Approved } else { Passed::Overridden };
                item.stage = Stage::Done;
                let now = now_ms();
                item.started_at = item.started_at.or(Some(now));
                item.done_at = Some(now);
                self.settle(project, card, &mut item, &mut signals, &mut extra)?;
                changes.push(TaskChange::Done { task, done: true });
                if approve { "approved" } else { "overridden" }
            }
            Decision::SendBack => {
                because("it goes back")?;
                let back = self.reopen_between(p, project, node, &mut rec, task, &gate.back_to, &mut extra)?;
                changes.extend(back.iter().map(|t| TaskChange::Done { task: *t, done: false }));
                changes.push(TaskChange::Done { task, done: false });
                item.more.passed = Passed::No;
                item.more.round += 1;
                item.stage = Stage::Todo;
                item.done_at = None;
                self.unsettle(card, &mut item, &mut extra)?;
                "sent_back"
            }
            Decision::Accept => {
                if gate.stamp && tasks.iter().find(|t| t.id == task).and_then(|t| t.assignee) != Some(p.person) {
                    return Err(SesError::Forbidden(
                        "Only the engineer this stamp is assigned to can say a change makes no difference to it.".into(),
                    ));
                }
                if was.flow.changed.is_empty() {
                    return Err(SesError::Conflict("Nothing it relied on has changed".into()));
                }
                because("the change makes no difference")?;
                self.settle(project, card, &mut item, &mut signals, &mut extra)?;
                "accepted"
            }
        };
        extra.push(Op::Link(event_edge(card, p.person, kind, &reason, item.more.round)));
        if let Some(seen) = req.seen {
            extra.extend(self.look_ops(p, card, String::new(), seen)?);
        }
        rec.items[at] = item;
        let mut prepared = self.work.prepare(p, project, changes)?;
        let name = tasks.iter().find(|t| t.id == task).map(|t| t.name.clone()).unwrap_or_default();
        prepared.notes = vec![match req.decision {
            Decision::Approve => format!("approved \"{name}\""),
            Decision::Override => format!("went on without \"{name}\": {reason}"),
            Decision::SendBack => format!("sent work back at \"{name}\": {reason}"),
            Decision::Accept => format!("confirmed a change makes no difference to \"{name}\": {reason}"),
        }];
        self.save(p, Some(node), &mut rec, prepared, extra, expect.op(card))?;
        drop(lock);
        self.after(p, project)
    }

    /// Reopen the steps between `to` and the approval at `gate`: the ones
    /// that led to it. Without `to`, the steps it waits on directly.
    fn reopen_between(
        &self,
        p: &Principal,
        project: NodeRef,
        plan: NodeRef,
        rec: &mut PlanRec,
        gate: NodeRef,
        to: &str,
        ops: &mut Vec<Op>,
    ) -> SesResult<Vec<NodeRef>> {
        let on: BTreeMap<NodeRef, Vec<NodeRef>> =
            rec.items.iter().map(|i| (i.id(), i.depends_on.clone())).collect();
        let before = |t: NodeRef| {
            let mut out = BTreeSet::new();
            let mut queue = on.get(&t).cloned().unwrap_or_default();
            while let Some(d) = queue.pop() {
                if out.insert(d) {
                    queue.extend(on.get(&d).into_iter().flatten().copied());
                }
            }
            out
        };
        let run = rec.items.iter().find(|i| i.id() == gate).and_then(|i| i.more.run);
        let led = before(gate);
        let mut targets: BTreeSet<NodeRef> = rec
            .items
            .iter()
            .filter(|i| !to.is_empty() && i.more.run == run && i.more.step == to && led.contains(&i.id()))
            .map(ItemRec::id)
            .collect();
        if targets.is_empty() {
            targets = on.get(&gate).into_iter().flatten().copied().collect();
        }
        let back: BTreeSet<NodeRef> = led
            .into_iter()
            .filter(|t| targets.contains(t) || !before(*t).is_disjoint(&targets))
            .collect();
        let basics = self.work.basics(project)?;
        let mut out = Vec::new();
        for item in rec.items.iter_mut().filter(|i| back.contains(&i.id())) {
            if item.more.retired || !item.more.rule.applies(&basics) {
                continue;
            }
            let card = store::item_node(plan, item.id());
            self.unsettle(card, item, ops)?;
            item.more.round += 1;
            item.more.passed = Passed::No;
            item.stage = if targets.contains(&item.id()) { Stage::Doing } else { Stage::Todo };
            item.done_at = None;
            ops.push(Op::Link(event_edge(card, p.person, "reopened", "sent back", item.more.round)));
            out.push(item.id());
        }
        Ok(out)
    }

    // --- steps added as the job goes ----------------------------------------

    /// Optional steps, and repeated steps with an item that has no card yet.
    pub(super) fn offers(
        &self,
        project: NodeRef,
        plan: NodeRef,
        rec: &PlanRec,
        signals: &mut Signals,
    ) -> SesResult<Vec<Offer>> {
        let basics = self.work.basics(project)?;
        let mut out = Vec::new();
        for run in rec.runs.iter().filter(|r| r.version > 0) {
            let Some(body) = store::body_at(&*self.graph, run.template, run.version)? else {
                continue;
            };
            for t in body.tasks.iter().filter(|t| !t.rule.laid_out() && t.rule.applies(&basics)) {
                let offer = |name: String, each| Offer { run: run.run, step: t.key.clone(), name, each };
                let Some(need) = &t.rule.repeat else {
                    out.push(offer(t.name.clone(), None));
                    continue;
                };
                let mut have = BTreeSet::new();
                for i in rec.items.iter().filter(|i| i.more.run == Some(run.run) && i.more.step == t.key) {
                    let card = store::item_node(plan, i.id());
                    have.extend(self.graph.follow(&card, kinds::EACH, "each")?);
                }
                for p in signals.get(self, project, need).proof {
                    if !have.contains(&p.node) {
                        out.push(offer(format!("{}: {}", t.name, p.title), Some(p.node)));
                    }
                }
            }
        }
        Ok(out)
    }

    /// Add one offered step to the plan. It waits on what the workflow says,
    /// and the open steps after it wait on it.
    pub fn take_offer(&self, p: &Principal, project: NodeRef, req: TakeOffer) -> SesResult<PlanDto> {
        let lock = self.graph.command();
        self.work_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        let gone = || SesError::Conflict("That step is no longer waiting to be added".into());
        let node = node.ok_or_else(gone)?;
        let offer = self
            .offers(project, node, &rec, &mut Signals::default())?
            .into_iter()
            .find(|o| o.run == req.run && o.step == req.step && o.each == req.each)
            .ok_or_else(gone)?;
        let run = rec.runs.iter().find(|r| r.run == req.run).cloned().ok_or_else(gone)?;
        let body = store::body_at(&*self.graph, run.template, run.version)?.ok_or_else(gone)?;
        let step = body.tasks.iter().find(|t| t.key == req.step).ok_or_else(gone)?;

        let prepared = self.work.prepare(
            p,
            project,
            vec![TaskChange::Add(ses_ports::NewWorkTask {
                name: offer.name.chars().take(200).collect(),
                description: step.description.clone(),
                assignee: lead_of(&rec.leads, &step.department),
            })],
        )?;
        let task = prepared.made[0].id;
        let cards = run_cards(&rec, req.run);
        let on_board = |k: &str| cards.contains_key(k);
        let waits: Vec<NodeRef> = crate::merge::waits_on(&body, step, &on_board)
            .iter()
            .flat_map(|k| cards[k].iter().copied())
            .collect();
        let today = crate::schedule::parse_date(&super::service::today()).expect("today is a date");
        let phase = self.phase_for(&mut rec, &body, &step.phase);
        rec.items.push(card_for(step, req.run, task, phase, today, waits));
        // What the workflow puts after this step now waits on it.
        let done: BTreeSet<NodeRef> =
            self.work.tasks(project)?.iter().filter(|t| t.done).map(|t| t.id).collect();
        let on_board = |k: &str| k == step.key || cards.contains_key(k);
        for next in &body.tasks {
            if !crate::merge::waits_on(&body, next, &on_board).contains(&step.key) {
                continue;
            }
            for i in rec.items.iter_mut() {
                if i.more.run == Some(req.run) && i.more.step == next.key && !done.contains(&i.id()) {
                    i.depends_on.push(task);
                }
            }
        }
        let extra = req
            .each
            .map(|each| {
                Op::Link(store::edge(
                    kinds::EACH,
                    &[("item", store::item_node(node, task)), ("each", each)],
                ))
            })
            .into_iter()
            .collect();
        self.save(p, Some(node), &mut rec, prepared, extra, None)?;
        drop(lock);
        self.after(p, project)
    }

    /// Say who leads a department on this job. Later automatic assignments
    /// go to them; cards that have someone keep them.
    pub fn set_lead(&self, p: &Principal, project: NodeRef, req: SetLead) -> SesResult<PlanDto> {
        let department = super::service::clean_text("Department", &req.department, 80)?;
        let lock = self.graph.command();
        self.manage_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        let node = match node {
            Some(n) => n,
            None => self.graph.alloc_node(spaces::PLAN)?,
        };
        let join = req.person.map(TaskChange::Join).into_iter().collect();
        let prepared = self.work.prepare(p, project, join)?;
        let leads: Vec<Lead> =
            req.person.map(|person| Lead { department: department.clone(), person }).into_iter().collect();
        let mut extra = self.lead_ops(node, &leads)?;
        if leads.is_empty() {
            extra = self.old_leads(node, &department)?;
        }
        self.save(p, Some(node), &mut rec, prepared, extra, None)?;
        drop(lock);
        self.after(p, project)
    }

    fn old_leads(&self, plan: NodeRef, department: &str) -> SesResult<Vec<Op>> {
        Ok(self
            .graph
            .edges_at(&plan, Some(kinds::LEAD))?
            .into_iter()
            .filter(|e| e.attr("department").is_some_and(|d| same_work(d, department)))
            .map(|e| Op::Unlink(e.id))
            .collect())
    }

    /// Store `leads` on the plan, each in place of its department's last.
    pub(super) fn lead_ops(&self, plan: NodeRef, leads: &[Lead]) -> SesResult<Vec<Op>> {
        let mut ops = Vec::new();
        for l in leads {
            ops.extend(self.old_leads(plan, &l.department)?);
            ops.push(Op::Link(
                store::edge(kinds::LEAD, &[("plan", plan), ("person", l.person)])
                    .attr("department", ses_ports::current_work_name(&l.department)),
            ));
        }
        Ok(ops)
    }

    // --- what happens by itself ----------------------------------------------

    /// The plan after a person's change: reactions first, then as it stands.
    /// The change is stored already, so a reaction that fails is logged and
    /// tried again on the next one.
    pub(super) fn after(&self, p: &Principal, project: NodeRef) -> SesResult<PlanDto> {
        if let Err(e) = self.react(p, project, &|_| true) {
            tracing::warn!("reactions on {project}: {e}");
        }
        self.plan(p, project)
    }

    /// Do what the plan's steps say should happen now, as `p`, on the runs
    /// `mine` picks. Each reaction happens once per step and round: its event
    /// has an id made from exactly that, and is written with (or before) what
    /// it does.
    pub(super) fn react(
        &self,
        p: &Principal,
        project: NodeRef,
        mine: &dyn Fn(Option<u32>) -> bool,
    ) -> SesResult<()> {
        // One reaction can make the next one due (finishing a step makes the
        // next ready); every pass does at least one, so this ends.
        for _ in 0..25 {
            let _lock = self.graph.command();
            let (Some(node), mut rec) = self.plan_or_new(project)? else {
                return Ok(());
            };
            if rec.items.iter().all(|i| i.more.rule.then.is_empty()) {
                return Ok(());
            }
            let tasks = self.work.tasks(project)?;
            let mut signals = Signals::default();
            let board = self.board(project, Some(node), &self.joined(&rec, &tasks), &mut signals)?;
            let mut changes = Vec::new();
            let mut extra = Vec::new();
            let mut outside: Vec<(Edge, String)> = Vec::new();
            let leads = rec.leads.clone();
            for item in rec.items.iter_mut() {
                let task = item.id();
                let (Some(was), Some(t)) = (board.get(&task), tasks.iter().find(|t| t.id == task)) else {
                    continue;
                };
                if !was.flow.needed || was.flow.retired || !mine(item.more.run) {
                    continue;
                }
                let card = store::item_node(node, task);
                for then in item.more.rule.then.clone() {
                    let due = match then.at {
                        Moment::Ready => was.flow.ready,
                        Moment::Proven => was.flow.ready && was.flow.proven,
                        Moment::Done => was.done,
                    };
                    let id = EdgeId(content_id(&format!(
                        "{}|{card}|{}|{}|{}",
                        kinds::EVENT, then.at.id(), item.more.round, then.ask
                    )));
                    if !due || was.events.contains(&id) {
                        continue;
                    }
                    let event = |kind: &str, says: &str| {
                        let e = event_edge(card, p.person, kind, says, item.more.round);
                        Edge { id, kind: e.kind, endpoints: e.endpoints, attrs: e.attrs }
                    };
                    match then.ask.as_str() {
                        asks::ASSIGN => {
                            let Some(lead) = lead_of(&leads, &item.department) else { continue };
                            if t.assignee.is_some() {
                                continue;
                            }
                            changes.push(TaskChange::Assign { task, person: Some(lead) });
                            extra.push(Op::LinkAs(event("asked", "given to the department's lead")));
                        }
                        asks::REMIND => {
                            let says = match then.at {
                                Moment::Ready => "It can start now",
                                Moment::Proven => "Its proof is ready. Is it done?",
                                Moment::Done => "It is done",
                            };
                            extra.push(Op::LinkAs(event("reminder", says)));
                        }
                        asks::FINISH => {
                            if item.more.rule.gate.is_some() || then.at != Moment::Proven {
                                continue;
                            }
                            extra.push(Op::LinkAs(event("asked", "marked done: its proof was ready")));
                            let now = now_ms();
                            item.stage = Stage::Done;
                            item.started_at = item.started_at.or(Some(now));
                            item.done_at = Some(now);
                            self.settle(project, card, item, &mut signals, &mut extra)?;
                            changes.push(TaskChange::Done { task, done: true });
                        }
                        // Written down before it is asked: after a crash in
                        // between, the card says so and nobody asks twice.
                        other => outside.push((
                            event("asked", "Asked, but no answer was kept. Look before asking again."),
                            other.to_string(),
                        )),
                    }
                }
            }
            if extra.is_empty() && outside.is_empty() {
                return Ok(());
            }
            extra.extend(outside.iter().map(|(e, _)| Op::LinkAs(e.clone())));
            let mut prepared = self.work.prepare(p, project, changes)?;
            prepared.notes = prepared.notes.into_iter().map(|n| format!("{n} (by the workflow)")).collect();
            self.save(p, Some(node), &mut rec, prepared, extra, None)?;
            for (mut e, ask) in outside {
                let (kind, says) = match self.ask(p, project, &ask) {
                    Ok(says) => ("asked", says),
                    Err(e) => ("refused", e.to_string()),
                };
                e.attrs.insert("kind".into(), kind.into());
                e.attrs.insert("says".into(), says);
                self.graph.apply(vec![Op::LinkAs(e)])?;
            }
        }
        Ok(())
    }

    fn ask(&self, p: &Principal, project: NodeRef, ask: &str) -> SesResult<String> {
        self.targets
            .iter()
            .find(|t| t.requests().iter().any(|r| r.id == ask))
            .ok_or_else(|| SesError::Invalid(format!("Nothing here can do \"{ask}\"")))?
            .ask(p, project, ask)
    }

    /// Reactions for every open job that has any, as whoever laid out each
    /// run. `who` answers a person's present roles, `None` once they left.
    pub fn sweep(&self, who: &dyn Fn(NodeRef) -> Option<Principal>) -> SesResult<()> {
        let mut plans = BTreeSet::new();
        for card in self.graph.find_tag(spaces::PLAN_ITEM, Tag::flag(store::tag::REACTS, true))? {
            plans.extend(self.graph.follow(&card, store::refs::ITEM, "plan")?);
        }
        for plan in plans {
            let Some(project) = self.graph.follow(&plan, kinds::PLAN_OF, "project")? else {
                continue;
            };
            if !self.work.summary(project)?.is_active() {
                continue;
            }
            let (_, rec) = self.plan_or_new(project)?;
            let people: BTreeSet<NodeRef> = rec.runs.iter().filter_map(|r| r.by).collect();
            for person in people {
                let Some(p) = who(person) else { continue };
                let mine = |run: Option<u32>| {
                    rec.runs.iter().any(|r| Some(r.run) == run && r.by == Some(person))
                };
                if let Err(e) = self.react(&p, project, &mine) {
                    tracing::warn!("reactions on {project}: {e}");
                }
            }
        }
        Ok(())
    }

    /// Sweep shortly after anything is saved, so a calculation issued in
    /// another suite moves the plan without anyone opening it. Missing a wake
    /// loses nothing: the next one looks at how things are, not at what
    /// happened. Ends when the service is dropped.
    pub fn watch(self: &Arc<Self>, who: impl Fn(NodeRef) -> Option<Principal> + Send + 'static) {
        let (wake, woken) = mpsc::sync_channel::<()>(1);
        // Look once at the start: something may have changed while we were off.
        let _ = wake.try_send(());
        self.graph.on_commit(Arc::new(move || {
            let _ = wake.try_send(());
        }));
        let service: Weak<Self> = Arc::downgrade(self);
        let run = move || {
            while woken.recv().is_ok() {
                std::thread::sleep(Duration::from_secs(2));
                let _ = woken.try_recv();
                let Some(s) = service.upgrade() else { return };
                if let Err(e) = s.sweep(&who) {
                    tracing::warn!("workflow reactions: {e}");
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("workflows".into()).spawn(run) {
            tracing::warn!("workflow reactions are off: {e}");
        }
    }

    /// The plan's phase for a template's phase `key`: the one with the same
    /// name, or a new one.
    pub(super) fn phase_for(&self, rec: &mut PlanRec, body: &TemplateBody, key: &str) -> String {
        let Some(want) = body.phases.iter().find(|x| x.key == key) else {
            return String::new();
        };
        if let Some(have) = rec.phases.iter().find(|x| x.name.eq_ignore_ascii_case(&want.name)) {
            return have.key.clone();
        }
        let taken: BTreeSet<String> = rec.phases.iter().map(|x| x.key.clone()).collect();
        let key = if taken.contains(&want.key) {
            crate::schedule::make_key(&want.name, &taken)
        } else {
            want.key.clone()
        };
        rec.phases.push(Phase::new(key.clone(), want.name.clone()));
        key
    }
}

/// The steps others may still be waiting for.
pub(super) fn open_steps(board: &Board) -> BTreeSet<NodeRef> {
    board
        .iter()
        .filter(|(_, s)| !s.done && s.flow.needed && !s.flow.retired)
        .map(|(id, _)| *id)
        .collect()
}

/// The needs that are not met, as sentences.
fn unmet(states: &[(String, SignalState)]) -> Vec<String> {
    states
        .iter()
        .filter(|(_, s)| !s.met)
        .map(|(label, s)| if s.says.is_empty() { label.clone() } else { format!("{label} ({})", s.says) })
        .collect()
}

pub(super) fn lead_of(leads: &[Lead], department: &str) -> Option<NodeRef> {
    leads.iter().find(|l| same_work(&l.department, department)).map(|l| l.person)
}

/// The cards of a run, by step (a repeated step has several).
pub(super) fn run_cards(rec: &PlanRec, run: u32) -> BTreeMap<String, Vec<NodeRef>> {
    let mut out: BTreeMap<String, Vec<NodeRef>> = BTreeMap::new();
    for i in rec.items.iter().filter(|i| i.more.run == Some(run) && !i.more.retired) {
        out.entry(i.more.step.clone()).or_default().push(i.id());
    }
    out
}

/// A new card for `step`, starting on `start`.
pub(super) fn card_for(
    step: &TemplateTask,
    run: u32,
    task: NodeRef,
    phase: String,
    start: time::Date,
    depends_on: Vec<NodeRef>,
) -> ItemRec {
    use crate::schedule::{add_workdays, fmt_date};
    ItemRec {
        task: Some(task),
        phase,
        department: step.department.clone(),
        start: Some(fmt_date(add_workdays(start, 0))),
        due: Some(fmt_date(add_workdays(start, step.days.max(1) - 1))),
        hours: step.hours,
        depends_on,
        checklist: super::plans::keyed(step.checklist.iter().map(CheckItem::new).collect()),
        rate_class: step.rate_class.trim().to_string(),
        billable: step.billable,
        more: super::service::CardMore {
            rule: step.rule.0.clone(),
            run: Some(run),
            step: step.key.clone(),
            ..Default::default()
        },
        ..Default::default()
    }
}
