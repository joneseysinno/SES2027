//! The systems a drawn thing is in (ADR 0144): bearing, lateral, or both.
//!
//! A system is one node per project and function. A thing is in it by a
//! `draft.in_system` edge, so an assembly stays an assembly, keeps its one
//! place in the model, and may be in several systems. The thing's own
//! record does not change, so a check that read it does not go stale.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ses_ports::migrate::content_id;
use ses_ports::{
    BuildingSystem, Endpoint, Graph, NewEdge, NodeRef, Op, Principal, SesError, SesResult,
    SystemFunction, SystemSource, SystemThing, ThingReader, spaces,
};
use ses_system::ThingId;

use super::DraftService;
use crate::drawn;
use crate::dto::{DrawnDto, SetSystemRequest};
use crate::kinds;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct SystemRec {
    /// [`SystemFunction::id`].
    #[n(0)]
    function: String,
}

/// A content address, so a project never has two systems of one function.
fn system_node(project: NodeRef, function: SystemFunction) -> NodeRef {
    NodeRef::new(spaces::BUILDING_SYSTEM.id, content_id(&format!("draft.system|{project}|{}", function.id())))
}

/// The things in the project's system of `function`.
fn things_in(graph: &dyn Graph, project: NodeRef, function: SystemFunction) -> SesResult<BTreeSet<NodeRef>> {
    let edges = graph.edges_at(&system_node(project, function), Some(kinds::IN_SYSTEM))?;
    Ok(edges.iter().filter_map(|e| e.role("thing")).collect())
}

/// Each thing's systems, for every thing in one.
pub(super) fn by_thing(graph: &dyn Graph, project: NodeRef) -> SesResult<BTreeMap<NodeRef, Vec<SystemFunction>>> {
    let mut out: BTreeMap<NodeRef, Vec<SystemFunction>> = BTreeMap::new();
    for f in SystemFunction::ALL {
        for t in things_in(graph, project, f)? {
            out.entry(t).or_default().push(f);
        }
    }
    Ok(out)
}

/// The things in the project's bearing system, as the drawing names them.
pub(super) fn bearing(graph: &dyn Graph, project: NodeRef) -> SesResult<BTreeSet<ThingId>> {
    Ok(things_in(graph, project, SystemFunction::Bearing)?.into_iter().map(|n| ThingId::new(n.to_string())).collect())
}

impl DraftService {
    /// The things in the project's bearing system.
    pub(super) fn bearing_in(&self, project: NodeRef) -> SesResult<BTreeSet<ThingId>> {
        bearing(self.graph.as_ref(), project)
    }

    /// Put drawn things in a system, or take them out. One undo step for
    /// all of them; the other systems they are in stay.
    pub fn set_system(&self, p: &Principal, project: NodeRef, body: SetSystemRequest) -> SesResult<DrawnDto> {
        let mut notes = Vec::new();
        let mut out = self.journaled(p, project, || {
            let graph = self.graph.as_ref();
            let saved = self.system().load(p, project)?;
            let model = Self::model_id(&saved).ok_or_else(|| SesError::Invalid("This project has no drawn model".into()))?;
            let sub = drawn::sub_model(&saved.model, &model);
            let mut wanted = BTreeSet::new();
            for id in &body.things {
                let t = sub.get(&ThingId::new(id.as_str())).ok_or_else(|| SesError::NotFound(format!("{id} is not drawn in this project")))?;
                if !drawn::may_join_system(t.kind.as_str()) {
                    return Err(SesError::Invalid(format!("{} is not something a system is made of", t.name)));
                }
                wanted.insert(id.parse::<NodeRef>().map_err(|_| SesError::Invalid(format!("{id} is not a saved thing")))?);
            }
            let system = system_node(project, body.function);
            let mut ops = Vec::new();
            if body.on {
                ops = self.join_ops(project, body.function, &wanted)?;
            } else {
                for e in graph.edges_at(&system, Some(kinds::IN_SYSTEM))? {
                    if e.role("thing").is_some_and(|t| wanted.contains(&t)) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
            }
            // Refused when the model moved since the window read it.
            self.system().commit(p, project, body.revision, ops)?;
            // A verified thing gets the new system's sheet at once.
            if body.on {
                for t in &wanted {
                    notes.extend(self.sheets_for(p, project, *t)?);
                }
            }
            let saved = self.system().load(p, project)?;
            self.drawn_of(project, &saved)
        })?;
        out.notes = notes;
        Ok(out)
    }

    /// What puts `things` in the project's system of `function`, and makes
    /// that when nothing was in it.
    pub(super) fn join_ops(&self, project: NodeRef, function: SystemFunction, things: &BTreeSet<NodeRef>) -> SesResult<Vec<Op>> {
        let graph = self.graph.as_ref();
        let system = system_node(project, function);
        let mut ops = Vec::new();
        let have = things_in(graph, project, function)?;
        let new: Vec<NodeRef> = things.difference(&have).copied().collect();
        if !new.is_empty() && graph.get(&system)?.is_none() {
            ops.push(Op::put_cbor(system, &SystemRec { function: function.id().into() })?);
            ops.push(Op::Link(NewEdge::new(kinds::SYSTEM_OF, vec![Endpoint::new("system", system), Endpoint::new("project", project)])));
        }
        ops.extend(new.into_iter().map(|t| Op::Link(NewEdge::new(kinds::IN_SYSTEM, vec![Endpoint::new("thing", t), Endpoint::new("system", system)]))));
        Ok(ops)
    }
}

/// The drawn model's systems, for the other suites.
pub struct DrawnSystems {
    graph: Arc<dyn Graph>,
}

impl DrawnSystems {
    pub fn new(graph: Arc<dyn Graph>) -> Self {
        Self { graph }
    }
}

impl SystemSource for DrawnSystems {
    fn systems(&self, project: NodeRef) -> SesResult<Vec<BuildingSystem>> {
        self.graph.declare(&[spaces::BUILDING_SYSTEM])?;
        let about = ses_system_store::SystemGraph::new(self.graph.clone(), "drafting").about(project)?;
        SystemFunction::ALL
            .into_iter()
            .map(|function| {
                let inside = things_in(self.graph.as_ref(), project, function)?;
                let mut things: Vec<SystemThing> = about
                    .iter()
                    .filter(|t| inside.contains(&t.thing))
                    .map(|t| SystemThing { thing: t.thing, name: t.name.clone(), kind: t.kind.clone() })
                    .collect();
                things.sort_by(|a, b| (&a.name, a.thing).cmp(&(&b.name, b.thing)));
                Ok(BuildingSystem { function, things })
            })
            .collect()
    }
}
