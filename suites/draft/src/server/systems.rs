//! The systems a drawn thing is in (ADR 0144) and the assemblies people
//! make of drawn things (ADR 0188).
//!
//! Which systems there are is data ([`ses_system::SystemLibrary`]): one node
//! per project and shipped system, and one for each a person named. A thing
//! or a pulled piece is in it by a `draft.in_system` edge, so an assembly
//! stays an assembly, keeps its one place in the model, and may be in
//! several systems. An assembly is a node too, and what is in it (another
//! assembly, to any depth) has one `draft.in_assembly` edge. The thing's own
//! record never changes, so a check that read it does not go stale.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ses_ports::migrate::content_id;
use ses_ports::{
    BuildingSystem, Edge, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult,
    SystemFunction, SystemSource, SystemThing, ThingReader, spaces,
};
use ses_system::{Constraint, Level, Meaning, SystemLibrary, Thing, ThingId};
use ses_units::Length;

use super::DraftService;
use super::drawing::PulledPiece;
use super::takes::{BY, Rule};
use crate::drawn;
use crate::dto::*;
use crate::kinds;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct SystemRec {
    /// The shipped system it is, or works as when a person named it.
    #[n(0)]
    function: String,
    /// What a person named it.
    #[n(1)]
    name: Option<String>,
    /// What it takes in by itself (ADR 0207).
    #[n(2)]
    takes: Option<Vec<Rule>>,
    /// Things a person took out, which its rules leave out.
    #[n(3)]
    left_out: Option<Vec<String>>,
}

impl SystemRec {
    fn new(function: &str, name: Option<String>) -> Self {
        Self { function: function.into(), name, takes: None, left_out: None }
    }

    pub(super) fn named(&self) -> bool {
        self.name.is_some()
    }

    pub(super) fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.function)
    }

    pub(super) fn takes(&self) -> &[Rule] {
        self.takes.as_deref().unwrap_or_default()
    }

    pub(super) fn left_out(&self) -> &[String] {
        self.left_out.as_deref().unwrap_or_default()
    }

    /// The same system with these rules.
    pub(super) fn taking(&self, rules: Vec<Rule>, left_out: Vec<String>) -> Self {
        let some = |l: Vec<String>| (!l.is_empty()).then_some(l);
        Self { takes: (!rules.is_empty()).then_some(rules), left_out: some(left_out), ..self.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct AssemblyRec {
    #[n(0)]
    name: String,
}

/// One of a project's systems, and the node it is.
struct Known {
    node: NodeRef,
    said: DrawnSystemDto,
}

fn bad(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

/// A name someone typed, or what is wrong with it.
fn named(typed: &str) -> SesResult<String> {
    match typed.trim() {
        "" => Err(bad("Give it a name")),
        n if n.chars().count() > 80 => Err(bad("That name is too long")),
        n => Ok(n.into()),
    }
}

/// A content address, so a project never has two of one shipped system.
fn shipped_node(project: NodeRef, id: &str) -> NodeRef {
    NodeRef::new(spaces::BUILDING_SYSTEM.id, content_id(&format!("draft.system|{project}|{id}")))
}

/// Every system of the project: the shipped ones in their order, then the
/// named by name.
fn known(graph: &dyn Graph, library: &SystemLibrary, project: NodeRef) -> SesResult<Vec<Known>> {
    let mut out: Vec<Known> = library
        .systems
        .iter()
        .map(|s| {
            let id = SystemFunction::new(s.id.as_str());
            Known { node: shipped_node(project, &s.id), said: DrawnSystemDto { like: id.clone(), id, name: s.name.clone(), about: s.about.clone() } }
        })
        .collect();
    let mut own = Vec::new();
    for node in graph.edges_at(&project, Some(kinds::SYSTEM_OF))?.iter().filter_map(|e| e.role("system")) {
        let Some(SystemRec { function, name: Some(name), .. }) = graph.get_cbor(&node)? else { continue };
        let about = library.get(&function).map_or_else(String::new, |s| format!("Works as {}. {}", s.name.to_lowercase(), s.about));
        own.push(Known { node, said: DrawnSystemDto { id: SystemFunction::new(node.to_string()), name, about, like: SystemFunction::new(function) } });
    }
    own.sort_by(|a, b| (&a.said.name, a.node).cmp(&(&b.said.name, b.node)));
    out.extend(own);
    Ok(out)
}

/// What is in the system or assembly `node`.
pub(super) fn held_by(graph: &dyn Graph, node: NodeRef, kind: &str) -> SesResult<BTreeSet<NodeRef>> {
    let role = if kind == kinds::IN_SYSTEM { "system" } else { "assembly" };
    let edges = graph.edges_at(&node, Some(kind))?;
    Ok(edges.iter().filter(|e| e.role(role) == Some(node)).filter_map(|e| e.role("thing")).collect())
}

/// The things in the project's bearing system, and in any named one that
/// works as it, as the drawing names them.
pub(super) fn bearing(graph: &dyn Graph, project: NodeRef) -> SesResult<BTreeSet<ThingId>> {
    works(graph, project, SystemFunction::bearing())
}

pub(super) fn lateral(graph: &dyn Graph, project: NodeRef) -> SesResult<BTreeSet<ThingId>> {
    works(graph, project, SystemFunction::lateral())
}

/// What is in the systems that work as `like`.
fn works(graph: &dyn Graph, project: NodeRef, like: SystemFunction) -> SesResult<BTreeSet<ThingId>> {
    let mut out = BTreeSet::new();
    let library = SystemLibrary { words: ses_system::LevelWords { member: String::new(), assembly: String::new() }, systems: Vec::new() };
    let own = known(graph, &library, project)?.into_iter().filter(|k| k.said.like == like).map(|k| k.node);
    for node in own.chain([shipped_node(project, like.id())]) {
        out.extend(held_by(graph, node, kinds::IN_SYSTEM)?.into_iter().map(|n| ThingId::new(n.to_string())));
    }
    Ok(out)
}

/// What is in the system `node`, each with the edge that says so.
pub(super) fn held_edges(graph: &dyn Graph, node: NodeRef) -> SesResult<BTreeMap<NodeRef, Edge>> {
    let edges = graph.edges_at(&node, Some(kinds::IN_SYSTEM))?;
    Ok(edges.into_iter().filter(|e| e.role("system") == Some(node)).filter_map(|e| Some((e.role("thing")?, e))).collect())
}

/// `rule`: the key of the rule that puts it in; none when a person does.
pub(super) fn in_system(thing: NodeRef, system: NodeRef, rule: Option<&str>) -> Op {
    let e = NewEdge::new(kinds::IN_SYSTEM, vec![Endpoint::new("thing", thing), Endpoint::new("system", system)]);
    Op::Link(match rule {
        Some(key) => e.attr(BY, key),
        None => e,
    })
}

pub(super) fn in_assembly(thing: NodeRef, assembly: NodeRef) -> Op {
    Op::Link(NewEdge::new(kinds::IN_ASSEMBLY, vec![Endpoint::new("thing", thing), Endpoint::new("assembly", assembly)]))
}

/// A new assembly of `project`, empty, and what makes it.
pub(super) fn new_assembly_ops(graph: &dyn Graph, project: NodeRef, name: String) -> SesResult<(NodeRef, Vec<Op>)> {
    let node = graph.alloc_node(spaces::DRAWN_ASSEMBLY)?;
    let of = NewEdge::new(kinds::DRAWN_ASSEMBLY_OF, vec![Endpoint::new("assembly", node), Endpoint::new("project", project)]);
    Ok((node, vec![Op::put_cbor(node, &AssemblyRec { name })?, Op::Link(of)]))
}

/// The assembly `thing` is straight in, and the edge that says so.
pub(super) fn around(graph: &dyn Graph, thing: NodeRef) -> SesResult<Option<(NodeRef, Edge)>> {
    let edges = graph.edges_at(&thing, Some(kinds::IN_ASSEMBLY))?;
    Ok(edges.into_iter().find(|e| e.role("thing") == Some(thing)).and_then(|e| Some((e.role("assembly")?, e))))
}

/// What a person's lists need to know, read once.
pub(super) struct Groups {
    pub systems: Vec<DrawnSystemDto>,
    pub assemblies: Vec<DrawnAssemblyDto>,
    systems_of: BTreeMap<NodeRef, Vec<SystemFunction>>,
    assembly_of: BTreeMap<NodeRef, NodeRef>,
}

impl Groups {
    pub fn systems_of(&self, node: &NodeRef) -> Vec<SystemFunction> {
        self.systems_of.get(node).cloned().unwrap_or_default()
    }

    pub fn assembly_of(&self, node: &NodeRef) -> Option<String> {
        self.assembly_of.get(node).map(NodeRef::to_string)
    }
}

/// The named systems and assemblies of a project, with every edge that says
/// what is in them: what undo puts back besides the model's own things.
#[derive(Clone, Default)]
pub(super) struct GroupsKept {
    nodes: BTreeMap<NodeRef, Vec<u8>>,
    /// All but the pieces'.
    edges: Vec<Edge>,
    pieces: BTreeSet<PieceIn>,
}

/// A pulled piece in a system or an assembly, by what it is called: deleted
/// and undone in its drawing it is a new node, and still the same piece.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct PieceIn {
    key: String,
    name: String,
    assembly: bool,
    group: NodeRef,
}

impl DraftService {
    /// The things in the project's bearing system.
    pub(super) fn bearing_in(&self, project: NodeRef) -> SesResult<BTreeSet<ThingId>> {
        bearing(self.graph.as_ref(), project)
    }

    fn system_known(&self, project: NodeRef, id: &SystemFunction) -> SesResult<Known> {
        known(self.graph.as_ref(), &self.systems, project)?
            .into_iter()
            .find(|k| k.said.id == *id)
            .ok_or_else(|| SesError::NotFound("That system is not in this project any more".into()))
    }

    pub(super) fn assembly_nodes(&self, project: NodeRef) -> SesResult<BTreeSet<NodeRef>> {
        Ok(self.graph.edges_at(&project, Some(kinds::DRAWN_ASSEMBLY_OF))?.iter().filter_map(|e| e.role("assembly")).collect())
    }

    pub(super) fn groups_of(&self, project: NodeRef) -> SesResult<Groups> {
        let graph = self.graph.as_ref();
        let mut systems_of: BTreeMap<NodeRef, Vec<SystemFunction>> = BTreeMap::new();
        let mut systems = Vec::new();
        for k in known(graph, &self.systems, project)? {
            for t in held_by(graph, k.node, kinds::IN_SYSTEM)? {
                systems_of.entry(t).or_default().push(k.said.id.clone());
            }
            systems.push(k.said);
        }
        let mut assembly_of = BTreeMap::new();
        let mut assemblies = Vec::new();
        for node in self.assembly_nodes(project)? {
            assembly_of.extend(held_by(graph, node, kinds::IN_ASSEMBLY)?.into_iter().map(|t| (t, node)));
            if let Some(rec) = graph.get_cbor::<AssemblyRec>(&node)? {
                assemblies.push(DrawnAssemblyDto { id: node.to_string(), name: rec.name, part_of: None });
            }
        }
        for a in &mut assemblies {
            a.part_of = a.id.parse().ok().and_then(|n: NodeRef| assembly_of.get(&n)).map(NodeRef::to_string);
        }
        assemblies.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        Ok(Groups { systems, assemblies, systems_of, assembly_of })
    }

    /// The shipped systems that say how `thing` works.
    pub(super) fn works_as(&self, project: NodeRef, thing: NodeRef) -> SesResult<BTreeSet<SystemFunction>> {
        let g = self.groups_of(project)?;
        let inside = g.systems_of(&thing);
        Ok(g.systems.into_iter().filter(|s| inside.contains(&s.id)).map(|s| s.like).collect())
    }

    /// The nodes `ids` name: things of the model, pulled pieces
    /// (`piece-4`) and assemblies.
    pub(super) fn members_named(&self, p: &Principal, project: NodeRef, ids: &[String]) -> SesResult<BTreeSet<NodeRef>> {
        let saved = self.system().load(p, project)?;
        let sub = Self::model_id(&saved).map(|m| drawn::sub_model(&saved.model, &m));
        let pieces = self.pulled_pieces(project)?;
        let assemblies = self.assembly_nodes(project)?;
        let mut out = BTreeSet::new();
        for id in ids {
            if let Some(piece) = pieces.iter().find(|x| x.key == *id) {
                out.insert(piece.node);
                continue;
            }
            let node = id.parse::<NodeRef>().map_err(|_| SesError::NotFound(format!("{id} is not drawn in this project")))?;
            if assemblies.contains(&node) {
                out.insert(node);
                continue;
            }
            let t = sub.as_ref().and_then(|s| s.get(&ThingId::new(id.as_str()))).ok_or_else(|| SesError::NotFound(format!("{id} is not drawn in this project")))?;
            if !drawn::may_join_system(t.kind.as_str()) {
                return Err(bad(format!("{} is not something a system or an assembly is made of", t.name)));
            }
            out.insert(node);
        }
        Ok(out)
    }

    /// `members` with each assembly replaced by all that is in it, however
    /// deep.
    pub(super) fn opened(&self, project: NodeRef, members: BTreeSet<NodeRef>) -> SesResult<BTreeSet<NodeRef>> {
        let assemblies = self.assembly_nodes(project)?;
        let mut next: Vec<NodeRef> = members.into_iter().collect();
        let mut seen = BTreeSet::new();
        while let Some(n) = next.pop() {
            if seen.insert(n) && assemblies.contains(&n) {
                next.extend(held_by(self.graph.as_ref(), n, kinds::IN_ASSEMBLY)?);
            }
        }
        seen.retain(|n| !assemblies.contains(n));
        Ok(seen)
    }

    pub(super) fn assembly_name(&self, node: NodeRef) -> SesResult<String> {
        Ok(self.graph.get_cbor::<AssemblyRec>(&node)?.map(|r| r.name).unwrap_or_default())
    }

    /// Commit `ops` and answer the model with it.
    pub(super) fn grouped(&self, p: &Principal, project: NodeRef, revision: u64, ops: Vec<Op>) -> SesResult<DrawnDto> {
        // Refused when the model moved since the window read it.
        self.system().commit(p, project, revision, ops)?;
        self.drawn_of(project, &self.system().load(p, project)?)
    }

    /// Put things, pieces, or all that is in an assembly, in a system, or
    /// take them out. One undo step for all of them; the other systems they
    /// are in stay.
    pub fn set_system(&self, p: &Principal, project: NodeRef, body: SetSystemRequest) -> SesResult<DrawnDto> {
        let mut notes = Vec::new();
        let mut out = self.journaled(p, project, || {
            let wanted = self.opened(project, self.members_named(p, project, &body.things)?)?;
            let system = self.system_known(project, &body.function)?;
            let mut ops = Vec::new();
            if body.on {
                ops = self.join_ops(project, &body.function, &wanted)?;
            } else {
                for e in self.graph.edges_at(&system.node, Some(kinds::IN_SYSTEM))? {
                    if e.role("thing").is_some_and(|t| wanted.contains(&t)) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
            }
            ops.extend(self.by_hand(system.node, &wanted, body.on)?);
            let done = self.grouped(p, project, body.revision, ops)?;
            if !body.on {
                return Ok(done);
            }
            // A verified thing gets the new system's sheet at once.
            for t in &wanted {
                notes.extend(self.sheets_for(p, project, *t)?);
            }
            self.drawn_of(project, &self.system().load(p, project)?)
        })?;
        out.notes.splice(0..0, notes);
        Ok(out)
    }

    /// What puts `things` in the project's system `id`, and makes that when
    /// nothing was in it.
    pub(super) fn join_ops(&self, project: NodeRef, id: &SystemFunction, things: &BTreeSet<NodeRef>) -> SesResult<Vec<Op>> {
        let graph = self.graph.as_ref();
        let system = self.system_known(project, id)?.node;
        let have = held_by(graph, system, kinds::IN_SYSTEM)?;
        let new: Vec<NodeRef> = things.difference(&have).copied().collect();
        let mut ops = Vec::new();
        if !new.is_empty() && graph.get(&system)?.is_none() {
            ops.extend(self.system_ops(project, system, SystemRec::new(id.id(), None))?);
        }
        ops.extend(new.into_iter().map(|t| in_system(t, system, None)));
        Ok(ops)
    }

    fn system_ops(&self, project: NodeRef, node: NodeRef, rec: SystemRec) -> SesResult<[Op; 2]> {
        let of = NewEdge::new(kinds::SYSTEM_OF, vec![Endpoint::new("system", node), Endpoint::new("project", project)]);
        Ok([Op::put_cbor(node, &rec)?, Op::Link(of)])
    }

    /// Name a system of the project's own, with `things` in it.
    pub fn new_system(&self, p: &Principal, project: NodeRef, body: NewSystem) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            let name = named(&body.name)?;
            let have = known(self.graph.as_ref(), &self.systems, project)?;
            if have.iter().any(|k| k.said.name.eq_ignore_ascii_case(&name)) {
                return Err(bad(format!("There is already a system called {name}")));
            }
            if self.systems.get(body.like.id()).is_none() {
                return Err(bad("Say which system it works as"));
            }
            let things = self.opened(project, self.members_named(p, project, &body.things)?)?;
            let node = self.graph.alloc_node(spaces::BUILDING_SYSTEM)?;
            let mut ops = self.system_ops(project, node, SystemRec::new(body.like.id(), Some(name)))?.to_vec();
            ops.extend(things.iter().map(|t| in_system(*t, node, None)));
            if !body.takes_alike {
                return self.grouped(p, project, body.revision, ops);
            }
            let rules = self.rules_for(p, project, &things, false)?;
            self.system().commit(p, project, body.revision, ops)?;
            self.set_rules(p, project, node, rules)
        })
    }

    /// Make an assembly of what `things` names.
    pub fn new_assembly(&self, p: &Principal, project: NodeRef, body: NewDrawnAssembly) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            let name = named(&body.name)?;
            let graph = self.graph.as_ref();
            let members = self.members_named(p, project, &body.things)?;
            if members.is_empty() {
                return Err(bad("Pick what goes in it first"));
            }
            let (node, mut ops) = new_assembly_ops(graph, project, name)?;
            let mut were = BTreeSet::new();
            for m in members {
                let had = around(graph, m)?;
                were.insert(had.as_ref().map(|h| h.0));
                ops.extend(had.map(|(_, e)| Op::Unlink(e.id)));
                ops.push(in_assembly(m, node));
            }
            // All from one assembly: the new one is a part of that.
            if let (1, Some(Some(outer))) = (were.len(), were.first()) {
                ops.push(in_assembly(node, *outer));
            }
            self.grouped(p, project, body.revision, ops)
        })
    }

    /// Move what `things` names into an assembly, or out of theirs.
    pub fn move_into_assembly(&self, p: &Principal, project: NodeRef, body: MoveIntoAssembly) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            let graph = self.graph.as_ref();
            let members = self.members_named(p, project, &body.things)?;
            let into = match &body.into {
                Some(id) => {
                    let node = id.parse().ok().filter(|n| self.assembly_nodes(project).is_ok_and(|l| l.contains(n)));
                    Some(node.ok_or_else(|| SesError::NotFound("That assembly is not in this project any more".into()))?)
                }
                None => None,
            };
            let mut at = into;
            while let Some(n) = at {
                if members.contains(&n) {
                    return Err(bad("An assembly cannot be inside itself"));
                }
                at = around(graph, n)?.map(|a| a.0);
            }
            let mut ops = Vec::new();
            for m in members {
                let had = around(graph, m)?;
                if had.as_ref().map(|h| h.0) == into {
                    continue;
                }
                ops.extend(had.map(|(_, e)| Op::Unlink(e.id)));
                ops.extend(into.map(|a| in_assembly(m, a)));
            }
            self.grouped(p, project, body.revision, ops)
        })
    }

    /// Rename a named system or an assembly, or take it away.
    pub fn change_named(&self, p: &Principal, project: NodeRef, node: NodeRef, body: ChangeNamed) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            let graph = self.graph.as_ref();
            let assembly = self.assembly_nodes(project)?.contains(&node);
            let system = known(graph, &self.systems, project)?.into_iter().find(|k| k.node == node && k.said.named());
            if !assembly && system.is_none() {
                return Err(SesError::NotFound("That is not a named system or assembly of this project".into()));
            }
            let ops = match (&body.name, system) {
                (Some(n), Some(s)) => {
                    let was = graph.get_cbor::<SystemRec>(&node)?.unwrap_or_else(|| SystemRec::new(s.said.like.id(), None));
                    vec![Op::put_cbor(node, &SystemRec { name: Some(named(n)?), ..was })?]
                },
                (Some(n), None) => vec![Op::put_cbor(node, &AssemblyRec { name: named(n)? })?],
                (None, _) => {
                    let outer = around(graph, node)?.map(|a| a.0);
                    let mut ops: Vec<Op> = graph.edges_at(&node, None)?.into_iter().map(|e| Op::Unlink(e.id)).collect();
                    if let Some(outer) = outer {
                        ops.extend(held_by(graph, node, kinds::IN_ASSEMBLY)?.into_iter().map(|t| in_assembly(t, outer)));
                    }
                    ops.push(Op::Delete { node });
                    ops
                }
            };
            self.grouped(p, project, body.revision, ops)
        })
    }

    /// Out of every system and assembly.
    pub(super) fn leave_groups(&self, things: &[ses_system::ThingId]) -> SesResult<()> {
        let mut ops = Vec::new();
        for n in things.iter().filter_map(|t| t.as_str().parse::<NodeRef>().ok()) {
            for kind in [kinds::IN_SYSTEM, kinds::IN_ASSEMBLY] {
                ops.extend(self.graph.edges_at(&n, Some(kind))?.into_iter().map(|e| Op::Unlink(e.id)));
            }
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(())
    }

    /// Delete drawn things, and assemblies with every drawn thing in them.
    /// Pulled pieces in one stay: they are deleted in their drawing.
    pub fn delete_drawn(&self, p: &Principal, project: NodeRef, body: DeleteDrawn) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            let graph = self.graph.as_ref();
            let all = self.assembly_nodes(project)?;
            let (mut things, mut groups, mut next) = (BTreeSet::new(), BTreeSet::new(), Vec::new());
            for id in &body.things {
                match id.parse::<NodeRef>().ok().filter(|n| all.contains(n)) {
                    Some(n) => next.push(n),
                    None => {
                        things.insert(id.clone());
                    }
                }
            }
            while let Some(a) = next.pop() {
                if !groups.insert(a) {
                    continue;
                }
                for m in held_by(graph, a, kinds::IN_ASSEMBLY)? {
                    if all.contains(&m) {
                        next.push(m);
                    } else if m.space == spaces::SYSTEM_THING.id {
                        things.insert(m.to_string());
                    }
                }
            }
            let mut revision = body.revision;
            if !things.is_empty() {
                revision = self.delete_things_now(p, project, &things.into_iter().collect::<Vec<_>>(), revision)?.revision;
            }
            let mut edges = BTreeSet::new();
            for a in &groups {
                edges.extend(graph.edges_at(a, None)?.into_iter().map(|e| e.id));
            }
            let mut ops: Vec<Op> = edges.into_iter().map(Op::Unlink).collect();
            ops.extend(groups.into_iter().map(|node| Op::Delete { node }));
            self.grouped(p, project, revision, ops)
        })
    }

    /// Walk a system in the order something passes through it.
    pub fn follow_system(&self, p: &Principal, project: NodeRef, id: &SystemFunction) -> SesResult<FollowDto> {
        self.access(p, project)?;
        let system = self.system_known(project, id)?;
        let kind = self.systems.get(system.said.like.id()).ok_or_else(|| bad("Nothing says how that system works"))?;
        let saved = self.system().load(p, project)?;
        let mut model = Self::model_id(&saved).map(|m| drawn::sub_model(&saved.model, &m)).unwrap_or_default();
        let pieces = self.pulled_pieces(project)?;
        let inside = held_by(self.graph.as_ref(), system.node, kinds::IN_SYSTEM)?;
        let joined: BTreeSet<ThingId> = inside
            .iter()
            .map(|n| pieces.iter().find(|x| x.node == *n).map_or_else(|| ThingId::new(n.to_string()), |x| ThingId::new(x.key.as_str())))
            .filter(|id| model.get(id).is_some() || id.as_str().starts_with("piece-"))
            .collect();
        // A door hangs in its wall and a connection holds two things
        // together: neither is a step of its own.
        model.things.retain(|t| drawn::may_join_system(t.kind.as_str()));
        model.things.extend(pieces.iter().map(as_thing));
        let mut walk = ses_system::follow(&model, kind, &joined);
        let name = |id: &ThingId| model.get(id).map_or_else(|| id.to_string(), |t| t.name.clone());
        let mut said = |ids: &[ThingId]| -> Vec<FollowedDto> {
            let mut l: Vec<FollowedDto> = ids
                .iter()
                .map(|id| FollowedDto {
                    id: id.to_string(),
                    name: name(id),
                    inside: joined.contains(id),
                    to: walk.to.remove(id).unwrap_or_default().iter().map(&name).collect(),
                })
                .collect();
            l.sort_by(|a, b| a.name.cmp(&b.name));
            l
        };
        Ok(FollowDto {
            name: system.said.name,
            steps: walk.steps.iter().map(|s| said(s)).collect(),
            loops: said(&walk.loops),
            loose: said(&walk.loose),
        })
    }

    pub(super) fn keep_groups(&self, project: NodeRef) -> SesResult<GroupsKept> {
        let graph = self.graph.as_ref();
        let mut out = GroupsKept::default();
        let systems: Vec<NodeRef> = graph.edges_at(&project, Some(kinds::SYSTEM_OF))?.iter().filter_map(|e| e.role("system")).collect();
        let mut edges: BTreeMap<ses_ports::EdgeId, Edge> = BTreeMap::new();
        for node in systems.into_iter().chain(self.assembly_nodes(project)?) {
            if let Some(bytes) = graph.get(&node)? {
                out.nodes.insert(node, bytes);
                edges.extend(graph.edges_at(&node, None)?.into_iter().map(|e| (e.id, e)));
            }
        }
        let pieces = self.pulled_pieces(project)?;
        for e in edges.into_values() {
            let Some(member) = e.role("thing").filter(|m| m.space == spaces::PULL_PIECE.id) else {
                out.edges.push(e);
                continue;
            };
            let assembly = e.kind == kinds::IN_ASSEMBLY;
            if let (Some(x), Some(group)) = (pieces.iter().find(|x| x.node == member), e.role(if assembly { "assembly" } else { "system" })) {
                out.pieces.insert(PieceIn { key: x.key.clone(), name: x.name.clone(), assembly, group });
            }
        }
        Ok(out)
    }

    /// Put the named systems and assemblies back to `to`. What says a thing
    /// of the model is in one comes back with the model itself.
    pub(super) fn restore_groups(&self, project: NodeRef, to: &GroupsKept) -> SesResult<()> {
        let graph = self.graph.as_ref();
        let now = self.keep_groups(project)?;
        let pieces = self.pulled_pieces(project)?;
        let node = |x: &PieceIn| pieces.iter().find(|p| p.key == x.key && p.name == x.name).map(|p| p.node);
        let mut ops: Vec<Op> = Vec::new();
        for x in now.pieces.difference(&to.pieces) {
            let kind = if x.assembly { kinds::IN_ASSEMBLY } else { kinds::IN_SYSTEM };
            let member = node(x);
            ops.extend(graph.edges_at(&x.group, Some(kind))?.into_iter().filter(|e| e.role("thing") == member).map(|e| Op::Unlink(e.id)));
        }
        ops.extend(now.edges.iter().filter(|e| !to.edges.contains(e)).map(|e| Op::Unlink(e.id)));
        ops.extend(now.nodes.keys().filter(|n| !to.nodes.contains_key(n)).map(|n| Op::Delete { node: *n }));
        for (n, bytes) in to.nodes.iter().filter(|(n, b)| now.nodes.get(n) != Some(b)) {
            ops.push(Op::Put { node: *n, payload: bytes.clone(), tags: Vec::new() });
        }
        for e in to.edges.iter().filter(|e| !now.edges.contains(e)) {
            if e.role("thing").is_none_or(|m| m.space != spaces::SYSTEM_THING.id) {
                ops.push(Op::LinkAs(e.clone()));
            }
        }
        // A piece that is gone since has its own undo.
        for x in to.pieces.difference(&now.pieces) {
            if let Some(m) = node(x) {
                ops.push(if x.assembly { in_assembly(m, x.group) } else { in_system(m, x.group, None) });
            }
        }
        if !ops.is_empty() {
            graph.apply(ops)?;
        }
        Ok(())
    }
}

/// A pulled piece as the walk sees it: it bears on what it sits on.
fn as_thing(p: &PulledPiece) -> Thing {
    let mut t = Thing::new(p.key.as_str(), "piece", Level::Element);
    t.name = p.name.clone();
    t.rels = p
        .on
        .iter()
        .map(|on| Constraint {
            meaning: Meaning::BearsOn,
            own_face: String::new(),
            to: ThingId::new(on.as_str()),
            face: String::new(),
            offset: Length::ZERO,
            locked: false,
            said: BTreeMap::new(),
        })
        .collect();
    t
}

/// The drawn model's systems, for the other suites.
pub struct DrawnSystems {
    graph: Arc<dyn Graph>,
    library: SystemLibrary,
}

impl DrawnSystems {
    pub fn new(graph: Arc<dyn Graph>) -> Self {
        Self { graph, library: ses_system::builtin_systems().expect("the shipped systems parse") }
    }
}

impl SystemSource for DrawnSystems {
    fn systems(&self, project: NodeRef) -> SesResult<Vec<BuildingSystem>> {
        self.graph.declare(&[spaces::BUILDING_SYSTEM, spaces::PULL_DRAWING, spaces::PULL_PIECE])?;
        let about = ses_system_store::SystemGraph::new(self.graph.clone(), "drafting").about(project)?;
        let graph = self.graph.as_ref();
        let mut all: Vec<SystemThing> = about.iter().map(|t| SystemThing { thing: t.thing, name: t.name.clone(), kind: t.kind.clone() }).collect();
        all.extend(super::drawing::pulled_pieces(graph, project)?.into_iter().map(|x| SystemThing { thing: x.node, name: x.name, kind: "piece".into() }));
        all.sort_by(|a, b| (&a.name, a.thing).cmp(&(&b.name, b.thing)));
        known(graph, &self.library, project)?
            .into_iter()
            .map(|k| {
                let inside = held_by(graph, k.node, kinds::IN_SYSTEM)?;
                let things = all.iter().filter(|t| inside.contains(&t.thing)).cloned().collect();
                let DrawnSystemDto { id: function, name, about, like } = k.said;
                Ok(BuildingSystem { function, name, about, like, things })
            })
            .collect()
    }
}
