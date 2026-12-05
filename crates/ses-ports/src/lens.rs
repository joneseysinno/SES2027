//! Structures read *from* the graph, never stored beside it.
//!
//! Storage keeps nodes and relationships flat. A lens names which
//! relationships mean what, and the backend (`ses-graph`, through
//! infinite-db-reader) derives the structure at a sealed cut:
//!
//! * **nesting** (place): a node sits inside exactly one container, such as
//!   a provision inside its section. Two parents or a cycle is reported,
//!   never repaired.
//! * **membership** (enclosure): a blob encloses nodes without being their
//!   parent, such as an adoption bundle enclosing the editions it adopts.
//!   Enclosure is transitive through nesting, so a bundle encloses every
//!   provision of every edition it adopts. A member edge can carry a region
//!   number; members of one blob in different regions are orthogonal parts.
//! * **links**: every other relationship, across the nesting.
//!
//! Relationships are named by kind and by the roles of their two ends, so a
//! suite never has to store them in a particular direction.

use std::collections::{BTreeMap, HashMap};

use crate::graph::Edge;
use crate::node::NodeRef;

/// A relationship kind that means "`part` sits inside `container`".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nest {
    pub kind: String,
    pub container: String,
    pub part: String,
}

/// A relationship kind that means "`blob` encloses `member`", in a region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    pub kind: String,
    pub blob: String,
    pub member: String,
    pub region: u64,
}

/// What to read. Only nodes of `spaces`, and relationships whose every end
/// is in one of them, take part.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HigraphSpec {
    pub spaces: Vec<u16>,
    pub nests: Vec<Nest>,
    pub memberships: Vec<Membership>,
    /// Relationship kinds kept as links. Kinds not named anywhere are ignored.
    pub links: Vec<String>,
}

impl HigraphSpec {
    pub fn nest(mut self, kind: &str, container: &str, part: &str) -> Self {
        self.nests.push(Nest {
            kind: kind.into(),
            container: container.into(),
            part: part.into(),
        });
        self
    }

    pub fn member(mut self, kind: &str, blob: &str, member: &str, region: u64) -> Self {
        self.memberships.push(Membership {
            kind: kind.into(),
            blob: blob.into(),
            member: member.into(),
            region,
        });
        self
    }

    pub fn link(mut self, kind: &str) -> Self {
        self.links.push(kind.into());
        self
    }
}

/// What the reading found wrong. Empty means a clean higraph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HigraphReport {
    /// Nodes with two or more containers.
    pub unresolved: Vec<NodeRef>,
    /// Nesting cycles.
    pub cycles: Vec<Vec<NodeRef>>,
    /// Enclosure cycles (nesting plus membership).
    pub enclosure_cycles: Vec<Vec<NodeRef>>,
    /// Members placed in two regions of one blob.
    pub multiply_assigned: Vec<NodeRef>,
    /// Relationships of a named kind missing one of the named roles.
    pub unoriented: usize,
}

impl HigraphReport {
    pub fn is_clean(&self) -> bool {
        self.unresolved.is_empty()
            && self.cycles.is_empty()
            && self.enclosure_cycles.is_empty()
            && self.multiply_assigned.is_empty()
            && self.unoriented == 0
    }
}

/// A sealed reading. Plain data: cheap to share, nothing to keep in sync.
#[derive(Debug, Clone, Default)]
pub struct HigraphView {
    /// Container of each nested node.
    pub parent: HashMap<NodeRef, NodeRef>,
    /// Parts of each container, sorted by id (callers order by their own
    /// records, for example the printed order).
    pub children: HashMap<NodeRef, Vec<NodeRef>>,
    /// Nodes in the nesting with no container, sorted.
    pub roots: Vec<NodeRef>,
    /// Everything each blob encloses (members, and what nests in them).
    pub enclosure: HashMap<NodeRef, Vec<NodeRef>>,
    /// Region number → its members, sorted.
    pub regions: BTreeMap<u64, Vec<NodeRef>>,
    /// Link relationships, sorted by id.
    pub links: Vec<Edge>,
    pub report: HigraphReport,
    /// Claims the reading looked at, for speed notes.
    pub claims_read: usize,
}

impl HigraphView {
    pub fn parent_of(&self, node: &NodeRef) -> Option<NodeRef> {
        self.parent.get(node).copied()
    }

    pub fn children_of(&self, node: &NodeRef) -> &[NodeRef] {
        self.children.get(node).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Containers from the nearest up to the root.
    pub fn ancestors(&self, node: &NodeRef) -> Vec<NodeRef> {
        let mut out = Vec::new();
        let mut at = *node;
        while let Some(p) = self.parent_of(&at) {
            if out.contains(&p) {
                break;
            }
            out.push(p);
            at = p;
        }
        out
    }

    /// Everything nested under `node`, depth first.
    pub fn descendants(&self, node: &NodeRef) -> Vec<NodeRef> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeRef> = self.children_of(node).iter().rev().copied().collect();
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(self.children_of(&n).iter().rev());
        }
        out
    }

    /// What `blob` encloses (empty for a node that is not a blob).
    pub fn enclosed(&self, blob: &NodeRef) -> &[NodeRef] {
        self.enclosure.get(blob).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn encloses(&self, blob: &NodeRef, node: &NodeRef) -> bool {
        self.enclosed(blob).binary_search(node).is_ok()
    }

    /// Links touching `node`, optionally of one kind.
    pub fn links_at<'a>(
        &'a self,
        node: &'a NodeRef,
        kind: Option<&'a str>,
    ) -> impl Iterator<Item = &'a Edge> + 'a {
        self.links
            .iter()
            .filter(move |e| e.touches(node) && kind.is_none_or(|k| e.kind == k))
    }
}
