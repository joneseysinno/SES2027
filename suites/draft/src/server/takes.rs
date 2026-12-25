//! A named system that takes in what is alike by itself (ADR 0207): it
//! keeps rules, "every wall of this type and size", and after each edit of
//! the model what fits a rule is in it and what no longer does is out. What
//! a person put in by hand is never taken out, and what a person took out
//! does not come back.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{Edge, GraphExt, NodeRef, Op, Principal, SesError, SesResult};
use ses_system::Worth;

use super::DraftService;
use super::systems::{SystemRec, held_edges, in_system};
use crate::drawn;
use crate::dto::{DrawnDto, SystemTakes, SystemTakesDto};
use crate::kinds;

/// The edge attribute that says which rule put a thing in, by its key.
pub(super) const BY: &str = "by";

/// One rule: every thing made from `proto`, and with these sizes.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct Rule {
    #[n(0)]
    proto: String,
    /// What the prototype was called when the rule was made.
    #[n(1)]
    name: String,
    /// The values that differ from the prototype's own; None: in any size.
    #[n(2)]
    sizes: Option<Vec<Size>>,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct Size {
    #[n(0)]
    name: String,
    #[n(1)]
    text: String,
}

impl Rule {
    fn key(&self) -> String {
        let sizes = self.sizes.as_ref().map_or("any size".into(), |l| l.iter().map(|s| format!("{}={}", s.name, s.text)).collect::<Vec<_>>().join(";"));
        format!("{}|{sizes}", self.proto)
    }

    fn fits(&self, t: &Typed) -> bool {
        self.proto == t.rule.proto && self.sizes.as_ref().is_none_or(|s| t.rule.sizes.as_ref() == Some(s))
    }

    /// The same rule as this one, for things like `t`.
    fn moved_to(&self, t: &Typed) -> Rule {
        Rule { sizes: self.sizes.as_ref().and(t.rule.sizes.clone()), ..t.rule.clone() }
    }

    fn said(&self) -> String {
        match &self.sizes {
            None => format!("{}, in any size", self.name),
            Some(l) if l.is_empty() => format!("{}, at the type's own sizes", self.name),
            Some(l) => format!("{}, {}", self.name, l.iter().map(|s| format!("{} {}", s.name.replace('_', " "), s.text)).collect::<Vec<_>>().join(", ")),
        }
    }
}

/// A drawn thing with a type, and the rule that only its like would fit.
struct Typed {
    node: NodeRef,
    name: String,
    rule: Rule,
}

/// A typed value, always written the same way: 9' and 108" are one height.
pub(super) fn plain(text: &str) -> String {
    match ses_system::read_text(text) {
        Worth::Length(l) => ses_units::exact(l),
        _ => text.trim().to_string(),
    }
}

/// "Wall 1", "Wall 1 and Wall 2", "5 pieces".
fn listed(names: &[&str]) -> String {
    match names {
        [one] => (*one).to_string(),
        [a, b] if a != b => format!("{a} and {b}"),
        l => format!("{} pieces", l.len()),
    }
}

impl DraftService {
    /// Everything drawn that a rule could be about.
    fn typed(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<Typed>> {
        let saved = self.system().load(p, project)?;
        let Some(model) = Self::model_id(&saved) else { return Ok(Vec::new()) };
        let sub = drawn::sub_model(&saved.model, &model);
        let all = self.protos_of(project)?;
        let mut known = BTreeMap::new();
        let mut out = Vec::new();
        for t in sub.things.iter().filter(|t| drawn::may_join_system(t.kind.as_str()) && !drawn::is_built(t.kind.as_str())) {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else { continue };
            let Some(made) = self.made_from(node)? else { continue };
            let r = match known.entry(made.proto.clone()) {
                std::collections::btree_map::Entry::Occupied(o) => o.into_mut(),
                std::collections::btree_map::Entry::Vacant(v) => match all.resolve(&made.proto) {
                    Ok(r) => v.insert(r),
                    Err(_) => continue,
                },
            };
            let own = ses_system_store::protos::overrides(self.graph.as_ref(), node)?;
            let sizes = r
                .params
                .iter()
                .filter_map(|q| {
                    let text = plain(own.get(&q.item.name)?);
                    (text != plain(&q.item.text)).then(|| Size { name: q.item.name.clone(), text })
                })
                .collect();
            out.push(Typed { node, name: t.name.clone(), rule: Rule { proto: made.proto.as_str().into(), name: r.name.clone(), sizes: Some(sizes) } });
        }
        Ok(out)
    }

    /// The project's systems that have rules.
    fn taking(&self, project: NodeRef) -> SesResult<Vec<(NodeRef, SystemRec)>> {
        let mut out = Vec::new();
        for node in self.graph.edges_at(&project, Some(kinds::SYSTEM_OF))?.iter().filter_map(|e| e.role("system")) {
            out.extend(self.graph.get_cbor::<SystemRec>(&node)?.filter(|r| !r.takes().is_empty()).map(|r| (node, r)));
        }
        Ok(out)
    }

    /// What each system takes in, for the window.
    pub(super) fn takes_of(&self, project: NodeRef) -> SesResult<Vec<SystemTakesDto>> {
        let l = self.taking(project)?;
        Ok(l.into_iter()
            .map(|(n, r)| {
                // By name: rules are made in the order of node ids, which are random.
                let mut what: Vec<String> = r.takes().iter().map(Rule::said).collect();
                what.sort();
                SystemTakesDto { system: ses_ports::SystemFunction::new(n.to_string()), what }
            })
            .collect())
    }

    /// The rules for what is alike to `things`, each once. Those with no type
    /// have none.
    pub(super) fn rules_for(&self, p: &Principal, project: NodeRef, things: &BTreeSet<NodeRef>, any_size: bool) -> SesResult<Vec<Rule>> {
        let mut out: Vec<Rule> = Vec::new();
        for t in self.typed(p, project)?.into_iter().filter(|t| things.contains(&t.node)) {
            let rule = Rule { sizes: t.rule.sizes.filter(|_| !any_size), ..t.rule };
            if !out.contains(&rule) {
                out.push(rule);
            }
        }
        if out.is_empty() {
            return Err(SesError::Invalid("Nothing in it is made from a type, so there is nothing to go by. Put a wall, a beam or another typed piece in it first.".into()));
        }
        Ok(out)
    }

    /// Have a named system take in all that is alike to what is in it, now
    /// and later, or stop that. Stopped, what is in it stays.
    pub fn system_takes(&self, p: &Principal, project: NodeRef, node: NodeRef, body: SystemTakes) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            let ours = self.graph.edges_at(&project, Some(kinds::SYSTEM_OF))?.iter().any(|e| e.role("system") == Some(node));
            if !ours || !self.graph.get_cbor::<SystemRec>(&node)?.is_some_and(|r| r.named()) {
                return Err(SesError::NotFound("That is not a named system of this project".into()));
            }
            let rules = match body.any_size {
                Some(any) => self.rules_for(p, project, &held_edges(self.graph.as_ref(), node)?.into_keys().collect(), any)?,
                None => Vec::new(),
            };
            if self.system().revision(project)? != body.revision {
                return Err(SesError::Conflict("The model changed since you opened it. Reload.".into()));
            }
            self.set_rules(p, project, node, rules)
        })
    }

    /// Give system `node` these rules, in place of what it had.
    pub(super) fn set_rules(&self, p: &Principal, project: NodeRef, node: NodeRef, rules: Vec<Rule>) -> SesResult<DrawnDto> {
        let rec = self.graph.get_cbor::<SystemRec>(&node)?.ok_or_else(|| SesError::NotFound("That system is gone".into()))?;
        let typed = self.typed(p, project)?;
        let mut ops = vec![Op::put_cbor(node, &rec.taking(rules.clone(), Vec::new()))?];
        // What a rule holds now is held by it, or else by hand.
        for (thing, e) in held_edges(self.graph.as_ref(), node)? {
            let rule = typed.iter().find(|t| t.node == thing).and_then(|t| rules.iter().find(|r| r.fits(t))).map(Rule::key);
            if rule.as_deref() != e.attr(BY) {
                ops.extend([Op::Unlink(e.id), in_system(thing, node, rule.as_deref())]);
            }
        }
        self.system().commit(p, project, self.system().revision(project)?, ops)?;
        self.drawn_of(project, &self.system().load(p, project)?)
    }

    /// After an edit: what fits a system's rules is in it, what a rule put in
    /// and no longer fits is out. When all that a rule held changed the same
    /// way, the rule goes with them.
    pub(super) fn take_alike(&self, p: &Principal, project: NodeRef, done: DrawnDto) -> SesResult<DrawnDto> {
        let systems = self.taking(project)?;
        if systems.is_empty() {
            return Ok(done);
        }
        let typed = self.typed(p, project)?;
        let (mut ops, mut notes, mut joined) = (Vec::new(), Vec::new(), BTreeSet::new());
        for (node, rec) in systems {
            let held: BTreeMap<NodeRef, Edge> = held_edges(self.graph.as_ref(), node)?;
            let name = rec.name().to_string();
            let left_out = |t: &Typed| rec.left_out().contains(&t.node.to_string());
            let mut rules: Vec<Rule> = Vec::new();
            for r in rec.takes() {
                let had: Vec<&Typed> = typed.iter().filter(|t| held.get(&t.node).is_some_and(|e| e.attr(BY) == Some(r.key().as_str()))).collect();
                let went = had.first().map(|t| r.moved_to(t)).filter(|to| to != r && had.iter().all(|t| to.fits(t)));
                let kept = typed.iter().any(|t| r.fits(t) && !left_out(t));
                let now = match went.filter(|_| !kept) {
                    Some(to) => {
                        notes.push(format!("{name} now takes in {}.", to.said()));
                        to
                    }
                    None => r.clone(),
                };
                if !rules.contains(&now) {
                    rules.push(now);
                }
            }
            if rules != rec.takes() {
                ops.push(Op::put_cbor(node, &rec.taking(rules.clone(), rec.left_out().to_vec()))?);
            }
            let (mut came, mut went) = (Vec::new(), Vec::new());
            for t in &typed {
                let want = rules.iter().find(|r| r.fits(t) && !left_out(t)).map(Rule::key);
                match (held.get(&t.node), want) {
                    (None, Some(key)) => {
                        ops.push(in_system(t.node, node, Some(&key)));
                        joined.insert(t.node);
                        came.push(t.name.as_str());
                    }
                    (Some(e), want) if e.attr(BY).is_some() && e.attr(BY) != want.as_deref() => {
                        ops.push(Op::Unlink(e.id));
                        match want {
                            Some(key) => ops.push(in_system(t.node, node, Some(&key))),
                            None => went.push(t.name.as_str()),
                        }
                    }
                    _ => {}
                }
            }
            if !came.is_empty() {
                notes.push(format!("{} joined {name}.", listed(&came)));
            }
            if !went.is_empty() {
                notes.push(format!("{} left {name}: not alike any more.", listed(&went)));
            }
        }
        if ops.is_empty() {
            return Ok(done);
        }
        self.system().commit(p, project, self.system().revision(project)?, ops)?;
        // A verified thing gets the new system's sheet at once.
        for t in &joined {
            notes.extend(self.sheets_for(p, project, *t)?);
        }
        let mut out = self.drawn_of(project, &self.system().load(p, project)?)?;
        out.notes = done.notes;
        out.notes.extend(notes);
        Ok(out)
    }

    /// `things` were put in or taken out of `node` by a person: a rule does
    /// not undo that.
    pub(super) fn by_hand(&self, node: NodeRef, things: &BTreeSet<NodeRef>, on: bool) -> SesResult<Option<Op>> {
        let Some(rec) = self.graph.get_cbor::<SystemRec>(&node)?.filter(|r| !r.takes().is_empty()) else { return Ok(None) };
        let ids: Vec<String> = things.iter().map(NodeRef::to_string).collect();
        let mut out: Vec<String> = rec.left_out().iter().filter(|i| !ids.contains(i)).cloned().collect();
        if !on {
            out.extend(ids);
        }
        Ok((out != rec.left_out()).then(|| Op::put_cbor(node, &rec.taking(rec.takes().to_vec(), out))).transpose()?)
    }
}
