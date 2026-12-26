//! How a suite describes its nodes and links to the node editor
//! (ADR 0038), without the editor knowing what they are.
//!
//! A suite implements [`GraphSource`]: for one project it hands back the
//! part of the graph it owns ([`GraphPart`]: its nodes described, what
//! nests in what, which blobs enclose what, and its links), the link kinds
//! it draws and the axes it offers. The composition root gathers every
//! suite's part into one picture. Each suite reads its own data with its
//! own rules, so a person only sees what they may see.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::SesResult;
use crate::graph::Edge;
use crate::node::NodeRef;
use crate::roles::Principal;

/// Where a node sits on one axis. `rank` orders it (a date in days, a
/// wave number, a status step); `label` is what the axis prints and breaks
/// ties. A category with no natural order uses rank 0 and sorts by label.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AxisValue {
    pub rank: i64,
    pub label: String,
}

impl AxisValue {
    pub fn rank(rank: i64, label: impl Into<String>) -> Self {
        Self {
            rank,
            label: label.into(),
        }
    }

    pub fn category(label: impl Into<String>) -> Self {
        Self::rank(0, label)
    }
}

impl Ord for AxisValue {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank
            .cmp(&other.rank)
            .then_with(|| self.label.cmp(&other.label))
    }
}

impl PartialOrd for AxisValue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// How a status badge reads. Colour comes from the theme, never the suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Neutral,
    Good,
    Warn,
    Bad,
    Busy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Badge {
    pub text: String,
    pub tone: Tone,
}

/// A socket on a card: an input, an output, a face, a start or finish.
/// A wire whose endpoint role equals a port's name lands on that port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortInfo {
    pub name: String,
    pub label: String,
    /// Inputs sit on the left of the card, outputs on the right.
    pub output: bool,
}

/// One node as its suite describes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeInfo {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    /// Which suite describes it (also the `suite` axis and the colour
    /// family).
    pub suite: String,
    #[serde(default)]
    pub badge: Option<Badge>,
    #[serde(default)]
    pub ports: Vec<PortInfo>,
    /// Its value on each axis the suite declared.
    #[serde(default)]
    pub axes: BTreeMap<String, AxisValue>,
    /// What it is, as label and value pairs (its properties: material,
    /// size, the numbers that place it). Shown when a person asks what a
    /// node is; never used to link.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<(String, String)>,
    /// Where its own screen is, when it has one (an app path such as
    /// `/projects/{p}/engineering/runs/{id}`). The suite that describes the
    /// node says it; a viewer only follows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
}

impl NodeInfo {
    pub fn new(title: impl Into<String>, suite: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            subtitle: String::new(),
            suite: suite.into(),
            badge: None,
            ports: Vec::new(),
            axes: BTreeMap::new(),
            facts: Vec::new(),
            open: None,
        }
    }

    pub fn fact(mut self, label: impl Into<String>, value: impl Into<String>) -> Self {
        self.facts.push((label.into(), value.into()));
        self
    }

    pub fn opens_at(mut self, path: impl Into<String>) -> Self {
        self.open = Some(path.into());
        self
    }

    pub fn axis(mut self, id: &str, value: AxisValue) -> Self {
        self.axes.insert(id.into(), value);
        self
    }

    pub fn port(mut self, name: &str, label: &str, output: bool) -> Self {
        self.ports.push(PortInfo {
            name: name.into(),
            label: label.into(),
            output,
        });
        self
    }

    pub fn badge(mut self, text: &str, tone: Tone) -> Self {
        self.badge = Some(Badge {
            text: text.into(),
            tone,
        });
        self
    }

    /// A node the lens found that no suite described: drawn plainly, never
    /// hidden, so a missing description is visible.
    pub fn unknown(node: &NodeRef) -> Self {
        Self::new(node.to_string(), "")
    }
}

/// A link kind a suite draws: its label, and the roles that point from and
/// to (so a wire has a direction). A link kind nobody declared is still
/// drawn, plain, with no direction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkDecl {
    pub kind: String,
    pub suite: String,
    pub label: String,
    pub from_role: String,
    pub to_role: String,
    /// Suites the `to_role` end may belong to. Empty: any suite.
    #[serde(default)]
    pub reaches: Vec<String>,
}

impl LinkDecl {
    /// Whether this declaration covers `kind`: exactly, or a family when
    /// the declared kind ends in `.*` (`rel.*` covers `rel.flush`).
    pub fn covers(&self, kind: &str) -> bool {
        match self.kind.strip_suffix('*') {
            Some(prefix) if prefix.ends_with('.') => kind.starts_with(prefix),
            _ => self.kind == kind,
        }
    }

    pub fn new(kind: &str, suite: &str, label: &str, from_role: &str, to_role: &str) -> Self {
        Self {
            kind: kind.into(),
            suite: suite.into(),
            label: label.into(),
            from_role: from_role.into(),
            to_role: to_role.into(),
            reaches: Vec::new(),
        }
    }

    /// Only these suites may be at the `to_role` end.
    pub fn reaching(mut self, suites: &[&str]) -> Self {
        self.reaches = suites.iter().map(|s| (*s).to_string()).collect();
        self
    }

    /// A family (`rel.*`) names many kinds and is never offered itself.
    pub fn is_family(&self) -> bool {
        self.kind.ends_with('*')
    }
}

/// The links a person may draw from `from` to `to`: declared by `from`'s
/// suite, not a family, and reaching `to`'s suite. Nothing declared,
/// nothing offered.
pub fn offer<'a>(decls: &'a [LinkDecl], from: &NodeInfo, to: &NodeInfo) -> Vec<&'a LinkDecl> {
    decls
        .iter()
        .filter(|d| d.suite == from.suite && !d.is_family())
        .filter(|d| d.reaches.is_empty() || d.reaches.iter().any(|s| *s == to.suite))
        .collect()
}

/// An axis a suite offers: its id (what [`NodeInfo::axes`] keys by) and the
/// label the axis picker shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisDecl {
    pub id: String,
    pub label: String,
}

impl AxisDecl {
    pub fn new(id: &str, label: &str) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

/// One suite's share of a project's graph.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphPart {
    /// Its nodes, described.
    pub nodes: BTreeMap<NodeRef, NodeInfo>,
    /// (child, container): what nests in what (bigraph place).
    pub nests: Vec<(NodeRef, NodeRef)>,
    /// (blob, member, region): what a higraph blob encloses.
    pub blobs: Vec<(NodeRef, NodeRef, Option<u64>)>,
    /// Its links. An end may be another suite's node (a check's thing).
    pub links: Vec<Edge>,
}

/// One node and everything one step from it, across every suite: what a
/// person sees when they ask a node for its relationships (right click in
/// the drafting window). Built by the composition root from every
/// suite's [`GraphPart`]; nothing here is stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Around {
    pub node: NodeRef,
    /// How its suite describes it; `None` when no suite does (the node is
    /// in the graph but not yet in any suite's picture).
    #[serde(default)]
    pub info: Option<NodeInfo>,
    /// What it sits in (bigraph place), innermost first.
    #[serde(default)]
    pub within: Vec<Near>,
    /// What sits in it.
    #[serde(default)]
    pub holds: Vec<Near>,
    /// Its links, each read from this node's side.
    #[serde(default)]
    pub links: Vec<NearLink>,
}

/// A node one step away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Near {
    pub node: NodeRef,
    #[serde(default)]
    pub info: Option<NodeInfo>,
}

/// One link of the node, read from its side. `outgoing`: the node is at
/// the link's `from_role` end ("this bears on the footing"); otherwise the
/// other node is ("the roof bears on this"). The label is the declared
/// word, never a made-up inverse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NearLink {
    pub edge: crate::graph::EdgeId,
    pub kind: String,
    pub label: String,
    pub outgoing: bool,
    pub other: Near,
}

/// Where a value goes: a tree read along graph links, root first. The root
/// is the value (or the choice) an input sets; each child is something that
/// reads its parent, with the link it was reached by read from the
/// reader's side ("reads it as span"), never a made-up inverse. Built on
/// request from the links; nothing here is stored (ADR 0062).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct UseNode {
    /// The graph node, when it is one. `None` for a step that is worked out
    /// rather than stored (a criteria value derived from the input).
    #[serde(default)]
    pub node: Option<NodeRef>,
    pub title: String,
    /// What it is, in a word or two ("Shared value", "Calculation", "Thing").
    #[serde(default)]
    pub kind: String,
    /// How it was reached from its parent ("reads it as /span_ft").
    #[serde(default)]
    pub via: String,
    /// One line about it now (`25 psf`, `fails`, `stale`).
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub tone: Tone,
    /// An app path that opens it, when there is one.
    #[serde(default)]
    pub open: Option<String>,
    #[serde(default)]
    pub children: Vec<UseNode>,
}

impl UseNode {
    /// Every node in the tree, the root included.
    pub fn count(&self) -> usize {
        1 + self.children.iter().map(UseNode::count).sum::<usize>()
    }
}

/// Implemented by each suite (and shared store) that shows up in the node
/// editor.
pub trait GraphSource: Send + Sync {
    /// The suite id, used as the `suite` axis value and colour family.
    fn suite(&self) -> &'static str;
    /// Link kinds it draws.
    fn link_kinds(&self) -> Vec<LinkDecl> {
        Vec::new()
    }
    /// Axes it offers (its nodes carry values on them).
    fn axes(&self) -> Vec<AxisDecl> {
        Vec::new()
    }
    /// Its part of `project`'s graph, as `p` may see it.
    fn part(&self, p: &Principal, project: NodeRef) -> SesResult<GraphPart>;
    /// Its nodes' links to the project itself. The editor shows one project,
    /// so it leaves them out; [`Around`] tells them (ADR 0228).
    fn on_project(&self, _p: &Principal, _project: NodeRef) -> SesResult<Vec<Edge>> {
        Ok(Vec::new())
    }
    /// What is inside `node` when a person looks into it or opens it (a
    /// calculation's page: pods, values, compute nodes; ADR 0100). Only
    /// asked for the card being looked into and the open cards, so a
    /// source may build it on demand. `None`: nothing more inside.
    fn inside(&self, _p: &Principal, _project: NodeRef, _node: NodeRef) -> SesResult<Option<GraphPart>> {
        Ok(None)
    }
    /// A person drew a link of `kind` (one this source declares) from the
    /// `from_role` end to the `to_role` end. The source applies its own
    /// rule (who may, what may be linked) and writes it, or refuses.
    fn link(
        &self,
        _p: &Principal,
        _project: NodeRef,
        kind: &str,
        _from: NodeRef,
        _to: NodeRef,
    ) -> SesResult<()> {
        Err(crate::SesError::Invalid(format!(
            "{} does not draw {kind} links yet",
            self.suite()
        )))
    }
    /// A person took `edge` (one of this source's links) away.
    fn unlink(&self, _p: &Principal, _project: NodeRef, edge: &Edge) -> SesResult<()> {
        Err(crate::SesError::Invalid(format!(
            "{} does not take {} links away yet",
            self.suite(),
            edge.kind
        )))
    }
    /// Change-feed keys that announce a change to `part` (what an open
    /// node editor follows). Empty: this source does not announce yet.
    fn follow(&self, _project: NodeRef, _part: &GraphPart) -> Vec<String> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_may_be_about_a_thing_and_not_an_invoice() {
        let decls = vec![
            LinkDecl::new("work.about", "planning", "About", "task", "about")
                .reaching(&["drafting", "analysis"]),
            LinkDecl::new("rel.*", "drafting", "Relationship", "thing", "to"),
        ];
        let task = NodeInfo::new("Frame walls", "planning");
        let wall = NodeInfo::new("North wall", "drafting");
        let invoice = NodeInfo::new("Invoice 12", "billing");
        let kinds =
            |a, b| -> Vec<String> { offer(&decls, a, b).iter().map(|d| d.kind.clone()).collect() };
        assert_eq!(kinds(&task, &wall), ["work.about"]);
        assert!(kinds(&task, &invoice).is_empty());
        // A family is drawn, never offered.
        assert!(kinds(&wall, &wall).is_empty());
        assert!(decls[1].covers("rel.flush") && !decls[1].covers("relx"));
    }
}
