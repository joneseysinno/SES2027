//! The system as a part of the node editor's graph (ADR 0038, step G2).
//!
//! Every thing is a node, nested by `thing.in`. Relationships and flows are
//! the links. The composition root says which suite owns the system screen
//! (drafting, today); this crate names no suite and no domain.

use std::collections::BTreeSet;
use std::sync::Arc;

use ses_ports::describe::{AxisDecl, AxisValue, GraphPart, GraphSource, LinkDecl, NodeInfo};
use ses_ports::{Graph, NodeRef, Principal, SesError, SesResult};
use ses_system::{Level, Meaning};

use crate::Store;

/// Axis ids this source fills.
pub mod axes {
    /// System, assembly, element, part (outermost first).
    pub const CONTAINMENT: &str = "containment";
    /// The thing's kind, by its kind id.
    pub const KIND: &str = "kind";
}

/// The system store as a [`GraphSource`].
pub struct SystemGraph {
    graph: Arc<dyn Graph>,
    suite: &'static str,
}

impl SystemGraph {
    /// `suite` is the suite whose screens own things, chosen by the
    /// composition root.
    pub fn new(graph: Arc<dyn Graph>, suite: &'static str) -> Self {
        Self { graph, suite }
    }
}

fn containment(level: Level) -> AxisValue {
    let rank = match level {
        Level::System => 0,
        Level::Assembly => 1,
        Level::Element => 2,
        Level::Part => 3,
    };
    AxisValue::rank(rank, level.name())
}

/// What a person reads about a thing: its kind, the role a type gave it,
/// and its properties (material, form, the numbers that place it). Keys
/// that only keep order or a relationship's stored numbers (`order`,
/// `link.0001`) are left out: the links say those.
fn facts(thing: &ses_system::Thing) -> Vec<(String, String)> {
    let mut out = vec![("kind".to_string(), thing.kind.to_string())];
    if let Some(role) = &thing.plays {
        out.push(("plays".into(), role.clone()));
    }
    for (k, v) in &thing.props {
        if k == "order" || k.starts_with("link.") || v.is_empty() {
            continue;
        }
        out.push((k.clone(), v.clone()));
    }
    out
}

impl GraphSource for SystemGraph {
    fn suite(&self) -> &'static str {
        self.suite
    }

    fn link_kinds(&self) -> Vec<LinkDecl> {
        let mut out: Vec<LinkDecl> = Meaning::all()
            .into_iter()
            .map(|m| {
                let to = if m == Meaning::Mates { "on" } else { "to" };
                LinkDecl::new(m.id(), self.suite, m.word(), "thing", to)
            })
            .collect();
        out.push(LinkDecl::new("flow.*", self.suite, "Flow", "from", "to"));
        out
    }

    fn axes(&self) -> Vec<AxisDecl> {
        vec![
            AxisDecl::new(axes::CONTAINMENT, "Containment"),
            AxisDecl::new(axes::KIND, "Kind"),
        ]
    }

    fn follow(&self, project: NodeRef, _part: &GraphPart) -> Vec<String> {
        vec![crate::keys::of_project(project)]
    }

    fn part(&self, who: &Principal, project: NodeRef) -> SesResult<GraphPart> {
        let saved = Store::new(self.graph.as_ref()).load(who, project)?;
        let mut part = GraphPart::default();
        let mut nodes = BTreeSet::new();
        let node_of = |id: &ses_system::ThingId| -> SesResult<NodeRef> {
            id.as_str()
                .parse()
                .map_err(|_| SesError::Internal(format!("{id} is not a node")))
        };
        for thing in &saved.model.things {
            let node = node_of(&thing.id)?;
            nodes.insert(node);
            let title = if thing.name.is_empty() {
                thing.kind.to_string()
            } else {
                thing.name.clone()
            };
            let info = NodeInfo {
                subtitle: thing.kind.to_string(),
                facts: facts(thing),
                ..NodeInfo::new(title, self.suite)
            }
            .axis(axes::CONTAINMENT, containment(thing.level))
            .axis(axes::KIND, AxisValue::category(thing.kind.to_string()));
            part.nodes.insert(node, info);
            if let Some(parent) = &thing.parent {
                part.nests.push((node, node_of(parent)?));
            }
        }
        let mut seen = BTreeSet::new();
        for node in &nodes {
            for edge in self.graph.edges_at(node, None)? {
                let ours = edge.kind.starts_with("rel.") || edge.kind.starts_with("flow.");
                let inside = edge.endpoints.iter().all(|e| nodes.contains(&e.node));
                if ours && inside && edge.subject() == Some(*node) && seen.insert(edge.id) {
                    part.links.push(edge);
                }
            }
        }
        Ok(part)
    }
}

/// Checks read numbers from things through the same door (step 7).
/// No signals yet: only the names of things, for what links to them.
impl ses_ports::SignalSource for SystemGraph {
    fn title(&self, node: NodeRef) -> SesResult<Option<String>> {
        crate::store::thing_title(self.graph.as_ref(), node)
    }

    /// The building model as one item: it is saved as a whole.
    fn pieces(&self, project: NodeRef) -> SesResult<Vec<ses_ports::Piece>> {
        let (node, version) = crate::store::head_of(self.graph.as_ref(), project)?;
        if version == 0 {
            return Ok(Vec::new());
        }
        Ok(vec![ses_ports::Piece {
            node,
            version,
            group: "Drafting".into(),
            title: "Building model".into(),
            says: String::new(),
            worry: false,
            ratio: None,
            open: self.suite.into(),
        }])
    }

    fn changes(&self, node: NodeRef, version: u64) -> SesResult<Option<Vec<String>>> {
        if node.space != ses_ports::spaces::SYSTEM_HEAD.id {
            return Ok(None);
        }
        let n = self.graph.version(&node)?.saturating_sub(version);
        Ok(Some(vec![format!("Saved {n} time{} since", if n == 1 { "" } else { "s" })]))
    }
}

impl ses_ports::ThingReader for SystemGraph {
    fn read(&self, thing: NodeRef, reading: &str) -> SesResult<ses_ports::ThingRead> {
        let what = ses_system::Reading::from_id(reading)
            .ok_or_else(|| SesError::Invalid(format!("\"{reading}\" is not a reading")))?;
        let project = crate::store::project_of(self.graph.as_ref(), thing)?;
        let saved = Store::trusted(self.graph.as_ref()).load(&crate::store::nobody(), project)?;
        let read = ses_system::read(&saved.model, &ses_system::ThingId::new(thing.to_string()), what)
            .map_err(SesError::Invalid)?;
        let from = read
            .from
            .iter()
            .map(|id| {
                id.as_str()
                    .parse()
                    .map_err(|_| SesError::Internal(format!("{id} is not a node")))
            })
            .collect::<SesResult<_>>()?;
        Ok(ses_ports::ThingRead {
            inches: read.value.to_in_f64(),
            from,
        })
    }

    fn expected(&self, project: NodeRef) -> SesResult<Vec<(NodeRef, String, String)>> {
        Ok(crate::types::expected(self.graph.as_ref(), project)?
            .into_iter()
            .map(|e| (e.thing, e.role, e.method))
            .collect())
    }

    fn slots(&self, project: NodeRef) -> SesResult<Vec<ses_ports::Slot>> {
        Ok(crate::types::expected(self.graph.as_ref(), project)?
            .into_iter()
            .map(|e| ses_ports::Slot {
                thing: e.thing,
                role: e.role,
                method: e.method,
                feeds: e
                    .feeds
                    .into_iter()
                    .map(|f| ses_ports::SlotFeed {
                        input: f.input,
                        source: f.source,
                        low: f.worst == ses_system::Worst::Low,
                    })
                    .collect(),
            })
            .collect())
    }

    fn about(&self, project: NodeRef) -> SesResult<Vec<ses_ports::ThingAbout>> {
        let saved = Store::trusted(self.graph.as_ref()).load(&crate::store::nobody(), project)?;
        saved
            .model
            .things
            .iter()
            .map(|t| {
                Ok(ses_ports::ThingAbout {
                    thing: t
                        .id
                        .as_str()
                        .parse()
                        .map_err(|_| SesError::Internal(format!("{} is not a node", t.id)))?,
                    name: t.name.clone(),
                    kind: t.kind.to_string(),
                    props: t.props.clone(),
                })
            })
            .collect()
    }

    fn project_of(&self, thing: NodeRef) -> SesResult<NodeRef> {
        crate::store::project_of(self.graph.as_ref(), thing)
    }

    fn flows(&self, project: NodeRef) -> SesResult<Vec<ses_ports::FlowEdge>> {
        let saved = Store::trusted(self.graph.as_ref()).load(&crate::store::nobody(), project)?;
        let node = |id: &ses_system::ThingId| -> SesResult<NodeRef> {
            id.as_str()
                .parse()
                .map_err(|_| SesError::Internal(format!("{id} is not a node")))
        };
        saved
            .flows
            .iter()
            .map(|f| {
                Ok(ses_ports::FlowEdge {
                    quantity: f.quantity.as_str().to_string(),
                    from: node(&f.from.thing)?,
                    to: f.to.iter().map(|p| node(&p.thing)).collect::<SesResult<_>>()?,
                    ports: f.to.iter().map(|p| p.name.clone()).collect(),
                    share: crate::store::share_name(f.share).to_string(),
                })
            })
            .collect()
    }
}
