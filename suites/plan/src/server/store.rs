//! How planning records are stored (ADR 0036).
//!
//! The service works with [`TemplateRec`] and [`PlanRec`] (whole plans, as
//! one value). In the graph a plan is not one document: the plan node holds
//! what is the plan's own (templates applied, start, phases), and each card
//! is its own node, so a card changes alone and what it points at is a
//! relationship, not a field.
//!
//! | View field                | Stored as                                         |
//! |---------------------------|---------------------------------------------------|
//! | template `starter`        | body field + text tag (seeding finds starters)    |
//! | template `created_by`     | `plan.template_by` (template, person)             |
//! | plan `project`            | `plan.of` (plan, project)                         |
//! | plan `items`              | one `plan_item` node each, `plan.item` (item, plan, task) |
//! | item `depends_on`         | `plan.depends` (item, on), attr `n` = its place   |
//!
//! A card's id is a content address of (plan, task), so the same card keeps
//! its node for good. Cards keep the order they were added in (`pos`).

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::cbor::Later;
use ses_ports::{
    Edge, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Record, SesError, SesResult, SpaceDecl,
    Tag, current_work_name, spaces,
};

use super::service::{AboutNote, CardMore, ItemRec, PlanRec, RunRec, TemplateRec};
use crate::dto::{CheckItem, Lead, Owner, Phase, Seen, Stage, TemplateBody};
use crate::kinds;

/// Edge kinds that replace reference fields.
pub(super) mod refs {
    /// template (tail) - person who made it.
    pub const TEMPLATE_BY: &str = "plan.template_by";
    /// card (tail) - its plan - its task.
    pub const ITEM: &str = "plan.item";
    /// card (tail) - a task it waits for (role `on`).
    pub const DEPENDS: &str = "plan.depends";
}

pub(super) fn edge(kind: &str, ends: &[(&str, NodeRef)]) -> NewEdge {
    NewEdge::new(kind, ends.iter().map(|(r, n)| Endpoint::new(*r, *n)).collect())
}

/// Tag keys (per space).
pub(super) mod tag {
    use ses_ports::Tag;
    /// Template: starter key.
    pub const STARTER: u32 = Tag::FIRST_KEY;
    /// Template: archived.
    pub const ARCHIVED: u32 = Tag::FIRST_KEY + 1;
    /// Card: stage.
    pub const STAGE: u32 = Tag::FIRST_KEY;
    /// Card: something happens by itself around it (it has reactions).
    pub const REACTS: u32 = Tag::FIRST_KEY + 1;
}

/// `plan.depends` from `item` to `on`, the `n`th the card waits for (the
/// order people listed them in is kept).
pub(super) fn depends(item: NodeRef, on: NodeRef, n: usize) -> NewEdge {
    let mut e = edge(refs::DEPENDS, &[("item", item), ("on", on)]);
    e.attrs.insert("n".into(), n.to_string());
    e
}

/// The tasks a card waits for, in order.
fn depends_order(edges: &[Edge]) -> Vec<NodeRef> {
    let mut on: Vec<(usize, NodeRef)> = edges
        .iter()
        .filter_map(|d| {
            let n = d.attrs.get("n").and_then(|n| n.parse().ok()).unwrap_or(usize::MAX);
            Some((n, d.role("on")?))
        })
        .collect();
    on.sort();
    on.into_iter().map(|(_, n)| n).collect()
}

/// An edge's id as text, for a client or a card to name the link by.
pub(super) fn link_key(id: ses_ports::EdgeId) -> String {
    format!("{:032x}", id.0)
}

/// The node of the card for `task` on `plan`.
pub(super) fn item_node(plan: NodeRef, task: NodeRef) -> NodeRef {
    NodeRef::new(
        spaces::PLAN_ITEM.id,
        ses_ports::migrate::content_id(&format!("plan.item|{plan}|{task}")),
    )
}

/// The node of what `person` had seen of `card`.
pub(super) fn look_node(card: NodeRef, person: NodeRef) -> NodeRef {
    NodeRef::new(
        spaces::PLAN_LOOK.id,
        ses_ports::migrate::content_id(&format!("plan.look|{card}|{person}")),
    )
}

// --- stored bodies ------------------------------------------------------------
// Field numbers are forever: add new ones, never reuse.

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct TemplateNode {
    #[n(0)]
    pub(super) body: TemplateBody,
    #[n(1)]
    pub(super) starter: Option<String>,
    #[n(2)]
    pub(super) archived: bool,
    #[n(3)]
    pub(super) used: u32,
    #[n(4)]
    pub(super) created_at: i64,
    #[n(5)]
    pub(super) updated_at: i64,
    /// 0 on templates saved before 2026-12-22, which are version 1.
    #[n(6)]
    pub(super) version: Later<u32>,
    #[n(7)]
    pub(super) required: Later<u32>,
}

impl Record for TemplateNode {
    fn tags(&self) -> Vec<Tag> {
        let mut out = vec![Tag::flag(tag::ARCHIVED, self.archived)];
        if let Some(s) = &self.starter {
            out.push(Tag::text(tag::STARTER, s));
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct PlanNode {
    #[n(0)]
    pub(super) templates: Vec<String>,
    #[n(1)]
    pub(super) start: Option<String>,
    #[n(2)]
    pub(super) phases: Vec<Phase>,
    #[n(3)]
    pub(super) updated_at: i64,
}

impl Record for PlanNode {}

/// Where a person left off on a card: their note and, on an approval, what
/// they had seen of it.
#[derive(Clone, Debug, Default, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct LookNode {
    /// When they looked at it as a reviewer; 0 when they never have.
    #[n(0)]
    pub(super) at: i64,
    #[n(1)]
    pub(super) note: String,
    #[n(2)]
    pub(super) seen: Vec<Saw>,
    /// When the note was written. Notes from before ADR 0146 have none.
    #[n(3)]
    pub(super) noted: Option<i64>,
}

/// A record as it was seen. Its id is text here, not an edge: this says what
/// was on the page then, and must still say it when the record is deleted.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct Saw {
    #[n(0)]
    node: String,
    #[n(1)]
    version: u64,
    #[n(2)]
    title: String,
    #[n(3)]
    says: String,
}

impl Saw {
    pub(super) fn of(s: Seen) -> Self {
        let cut = |s: String| s.chars().take(300).collect::<String>();
        Saw { node: s.node.to_string(), version: s.version, title: cut(s.title), says: cut(s.says) }
    }

    pub(super) fn view(&self) -> Option<Seen> {
        Some(Seen {
            node: self.node.parse().ok()?,
            version: self.version,
            title: self.title.clone(),
            says: self.says.clone(),
        })
    }
}

impl Record for LookNode {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ItemNode {
    /// Order on the plan (cards are shown in the order they were added).
    #[n(0)]
    pub(super) pos: u32,
    #[n(1)]
    pub(super) phase: String,
    #[n(2)]
    pub(super) department: String,
    #[n(3)]
    pub(super) stage: Stage,
    #[n(4)]
    pub(super) start: Option<String>,
    #[n(5)]
    pub(super) due: Option<String>,
    #[n(6)]
    pub(super) hours: u32,
    #[n(7)]
    pub(super) checklist: Vec<CheckItem>,
    #[n(8)]
    pub(super) rate_class: String,
    #[n(9)]
    pub(super) billable: bool,
    #[n(10)]
    pub(super) started_at: Option<i64>,
    #[n(11)]
    pub(super) done_at: Option<i64>,
    /// Absent on cards saved before 2026-12-22, like every field after it.
    #[n(12)]
    pub(super) about: Later<Vec<AboutNote>>,
    #[n(13)]
    pub(super) more: Later<CardMore>,
}

impl Record for ItemNode {
    fn tags(&self) -> Vec<Tag> {
        let mut out = vec![Tag::number(tag::STAGE, self.stage as u64)];
        if !self.more.rule.then.is_empty() {
            out.push(Tag::flag(tag::REACTS, true));
        }
        out
    }
}

impl ItemNode {
    pub(super) fn of(pos: u32, i: &ItemRec) -> Self {
        ItemNode {
            pos,
            phase: i.phase.clone(),
            department: i.department.clone(),
            stage: i.stage,
            start: i.start.clone(),
            due: i.due.clone(),
            hours: i.hours,
            checklist: i.checklist.clone(),
            rate_class: i.rate_class.clone(),
            billable: i.billable,
            started_at: i.started_at,
            done_at: i.done_at,
            about: i.about.clone().into(),
            more: i.more.clone().into(),
        }
    }

    pub(super) fn view(self, task: NodeRef, depends_on: Vec<NodeRef>) -> ItemRec {
        ItemRec {
            task: Some(task),
            phase: self.phase,
            // Renamed departments and rates read as their new names (ADR 0063);
            // the next save stores the new name.
            department: current_work_name(&self.department),
            stage: self.stage,
            start: self.start,
            due: self.due,
            hours: self.hours,
            depends_on,
            checklist: self.checklist,
            rate_class: current_work_name(&self.rate_class),
            billable: self.billable,
            started_at: self.started_at,
            done_at: self.done_at,
            about: self.about.0,
            more: self.more.0,
        }
    }
}

impl TemplateNode {
    pub(super) fn of(r: &TemplateRec) -> Self {
        TemplateNode {
            body: r.body.clone(),
            starter: r.starter.clone(),
            archived: r.archived,
            used: r.used,
            created_at: r.created_at,
            updated_at: r.updated_at,
            // Version 1 is left out, so older templates keep their bytes.
            version: if r.version <= 1 { 0 } else { r.version }.into(),
            required: r.required.into(),
        }
    }
}

impl PlanNode {
    pub(super) fn of(r: &PlanRec) -> Self {
        PlanNode {
            templates: r.templates.clone(),
            start: r.start.clone(),
            phases: r.phases.clone(),
            updated_at: r.updated_at,
        }
    }
}

// --- reading -------------------------------------------------------------------

fn decode<T: Record>(id: NodeRef, bytes: &[u8]) -> SesResult<T> {
    ses_ports::cbor::decode(bytes)
        .map_err(|e| SesError::Internal(format!("{id} could not be read: {e}")))
}

/// A record view stored as CBOR plus relationships.
pub(super) trait Persist: Sized {
    const SPACE: SpaceDecl;
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self>;

    fn read(graph: &dyn Graph, id: NodeRef) -> SesResult<Option<Self>> {
        if id.space != Self::SPACE.id {
            return Ok(None);
        }
        match graph.get(&id)? {
            Some(bytes) => Self::from_body(graph, id, &bytes).map(Some),
            None => Ok(None),
        }
    }

    fn list(graph: &dyn Graph) -> SesResult<Vec<(NodeRef, Self)>> {
        graph
            .list(Self::SPACE)?
            .into_iter()
            .map(|(id, bytes)| Ok((id, Self::from_body(graph, id, &bytes)?)))
            .collect()
    }
}

impl Persist for TemplateRec {
    const SPACE: SpaceDecl = spaces::PLAN_TEMPLATE;
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: TemplateNode = decode(id, body)?;
        Ok(TemplateRec {
            body: renamed(b.body),
            starter: b.starter,
            archived: b.archived,
            used: b.used,
            created_by: graph.follow(&id, refs::TEMPLATE_BY, "person")?,
            created_at: b.created_at,
            updated_at: b.updated_at,
            version: b.version.max(1),
            required: *b.required,
            owner: match graph.follow(&id, kinds::OWNED_BY, "owner")? {
                Some(n) if n.space == spaces::PROJECT.id => Owner::Project(n),
                Some(n) => Owner::Person(n),
                None => Owner::Company,
            },
        })
    }
}

/// A card as stored: its node, body, and the relationships that make it.
struct StoredItem {
    node: NodeRef,
    task: NodeRef,
    body: ItemNode,
    depends: Vec<Edge>,
}

fn stored_items(graph: &dyn Graph, plan: NodeRef) -> SesResult<Vec<StoredItem>> {
    let mut out = Vec::new();
    for e in graph.edges_at(&plan, Some(refs::ITEM))? {
        let (Some(node), Some(task)) = (e.role("item"), e.role("task")) else {
            continue;
        };
        if e.role("plan") != Some(plan) {
            continue;
        }
        let Some(bytes) = graph.get(&node)? else {
            continue;
        };
        out.push(StoredItem {
            node,
            task,
            body: decode(node, &bytes)?,
            depends: graph
                .edges_at(&node, Some(refs::DEPENDS))?
                .into_iter()
                .filter(|d| d.role("item") == Some(node))
                .collect(),
        });
    }
    out.sort_by_key(|s| (s.body.pos, s.node));
    Ok(out)
}

fn runs_of(graph: &dyn Graph, plan: NodeRef) -> SesResult<Vec<RunRec>> {
    let number = |e: &Edge, k| e.attr(k).and_then(|v| v.parse::<u32>().ok());
    let mut out: Vec<RunRec> = graph
        .edges_at(&plan, Some(kinds::FROM_TEMPLATE))?
        .into_iter()
        .filter_map(|edge| {
            Some(RunRec {
                run: number(&edge, "run")?,
                template: edge.role("template")?,
                version: number(&edge, "version").unwrap_or(0),
                by: edge.role("by"),
                edge,
            })
        })
        .collect();
    out.sort_by_key(|r| r.run);
    Ok(out)
}

/// The body `template` had at `version`, from the ledger's history of it.
pub(super) fn body_at(
    graph: &dyn Graph,
    template: NodeRef,
    version: u32,
) -> SesResult<Option<TemplateBody>> {
    for bytes in graph.history(&template)?.iter().rev() {
        let node: TemplateNode = decode(template, bytes)?;
        if node.version.max(1) == version {
            return Ok(Some(renamed(node.body)));
        }
    }
    Ok(None)
}

/// Old department and rate names read as the new ones (ADR 0063).
fn renamed(mut body: TemplateBody) -> TemplateBody {
    for t in &mut body.tasks {
        t.department = current_work_name(&t.department);
        t.rate_class = current_work_name(&t.rate_class);
    }
    body
}

impl Persist for PlanRec {
    const SPACE: SpaceDecl = spaces::PLAN;
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: PlanNode = decode(id, body)?;
        let items = stored_items(graph, id)?
            .into_iter()
            .map(|s| {
                let on = depends_order(&s.depends);
                s.body.view(s.task, on)
            })
            .collect();
        Ok(PlanRec {
            project: graph.follow(&id, kinds::PLAN_OF, "project")?,
            templates: b.templates,
            start: b.start,
            phases: b.phases,
            items,
            runs: runs_of(graph, id)?,
            leads: graph
                .edges_at(&id, Some(kinds::LEAD))?
                .into_iter()
                .filter_map(|e| {
                    Some(Lead { department: e.attr("department")?.into(), person: e.role("person")? })
                })
                .collect(),
            updated_at: b.updated_at,
        })
    }
}

// --- writing --------------------------------------------------------------------

pub(super) fn template_ops(id: NodeRef, rec: &TemplateRec) -> SesResult<Vec<Op>> {
    Ok(vec![Op::put_record(id, &TemplateNode::of(rec))?])
}

/// Everything that writes `rec` over what `plan` holds now: the plan's own
/// body, then only the cards and dependencies that changed.
pub(super) fn plan_ops(graph: &dyn Graph, plan: NodeRef, rec: &PlanRec) -> SesResult<Vec<Op>> {
    let mut ops = Vec::new();
    // The plan's own node moves only when its shape does, so its version
    // tells a person changing phases or dates that someone else did.
    let body = PlanNode::of(rec);
    let same = graph.get_record::<PlanNode>(&plan)?.is_some_and(|old| {
        PlanNode { updated_at: body.updated_at, ..old } == body
    });
    if !same {
        ops.push(Op::put_record(plan, &body)?);
    }
    let mut before: BTreeMap<NodeRef, StoredItem> = stored_items(graph, plan)?
        .into_iter()
        .map(|s| (s.task, s))
        .collect();
    let mut next = before.values().map(|s| s.body.pos + 1).max().unwrap_or(0);
    for item in &rec.items {
        let task = item.id();
        let mut seen = BTreeSet::new();
        let want_on: Vec<NodeRef> =
            item.depends_on.iter().copied().filter(|d| seen.insert(*d)).collect();
        match before.remove(&task) {
            Some(old) => {
                let body = ItemNode::of(old.body.pos, item);
                if body != old.body {
                    ops.push(Op::put_record(old.node, &body)?);
                }
                // Rewritten whole when the list (or its order) changed.
                if depends_order(&old.depends) != want_on || old.depends.len() != want_on.len() {
                    ops.extend(old.depends.iter().map(|d| Op::Unlink(d.id)));
                    for (n, on) in want_on.iter().enumerate() {
                        ops.push(Op::Link(depends(old.node, *on, n)));
                    }
                }
            }
            None => {
                let node = item_node(plan, task);
                ops.push(Op::put_record(node, &ItemNode::of(next, item))?);
                next += 1;
                ops.push(Op::Link(edge(
                    refs::ITEM,
                    &[("item", node), ("plan", plan), ("task", task)],
                )));
                for (n, on) in want_on.iter().enumerate() {
                    ops.push(Op::Link(depends(node, *on, n)));
                }
            }
        }
    }
    // Cards no longer on the plan.
    for (_, gone) in before {
        for e in graph.edges_at(&gone.node, None)? {
            // What people noted about the card goes with it.
            if let Some(look) = e.role("look").filter(|_| e.kind == kinds::LOOK) {
                ops.push(Op::Delete { node: look });
            }
            ops.push(Op::Unlink(e.id));
        }
        ops.push(Op::Delete { node: gone.node });
    }
    Ok(ops)
}
