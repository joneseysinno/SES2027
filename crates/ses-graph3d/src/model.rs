//! The graph as the editor gets it: places and links, no layout.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// What a server hands the editor for one look at a project (a scope and
/// the containers opened in it).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphModel {
    /// Parents come before their children, so `parent` always points back.
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    /// The link words used here, with which end is the "from" end.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
    /// Higraph regions: parts of a node's inside that are drawn as rooms
    /// side by side (a material's grades beside its factor tables).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<Region>,
    /// What could not be read, said plainly (a suite that failed, a node
    /// with two containers, a nesting cycle).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

/// One node.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// The graph's id for it.
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    /// The suite that describes it (colour family, filter).
    pub suite: String,
    /// Index of its container, earlier in [`GraphModel::nodes`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<Badge>,
    /// Where edges may land: an input, an output, a face.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<Port>,
    /// Label and value pairs shown when a person asks what it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<(String, String)>,
    /// Its value on each axis its suite declared (axis id, label).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axes: Vec<(String, String)>,
    /// Its own screen in the app, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    /// It holds more than was sent: its inside is sent when it is opened.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Badge {
    pub text: String,
    /// good, bad, warn, busy or neutral.
    pub tone: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Port {
    pub name: String,
    pub label: String,
    pub output: bool,
}

/// A link: one relationship with any number of ends. A plain edge has
/// two. A link is itself something a person can pick, name and stand on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// The graph's id for it.
    pub key: String,
    /// Its kind (`page.feeds`, `code.cell`).
    pub kind: String,
    /// How people say it (`feeds`).
    pub word: String,
    /// In order: for a directed link the "from" end first.
    pub ends: Vec<End>,
    /// It has a from end and a to end (its word's declaration says so).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub directed: bool,
}

/// One end of a link.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct End {
    /// The part the node plays (`source`, `cell`, `key 0`).
    pub role: String,
    /// The node, when it is in the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<u32>,
    /// The graph's id for the node (also when it is not in the model: an
    /// end in another project part, outside the scope).
    pub key: String,
    /// The port it lands on, when the node has one for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
}

/// A link word as a suite declared it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub kind: String,
    pub label: String,
    pub from_role: String,
    pub to_role: String,
}

/// A higraph region: some of a node's inside, drawn as a room of its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub id: u64,
    /// The node it divides, when its members share one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<u32>,
    pub members: Vec<u32>,
}

/// The kinds of graph a model uses (it may use several).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum GraphKind {
    Plain,
    Hyper,
    Higraph,
    Bigraph,
}

impl GraphModel {
    /// Each node's children, by index.
    pub fn children(&self) -> Vec<Vec<u32>> {
        let mut out = vec![Vec::new(); self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                out[p as usize].push(i as u32);
            }
        }
        out
    }

    /// The node and every container it sits in, innermost first.
    pub fn chain(&self, mut i: u32) -> Vec<u32> {
        let mut out = vec![i];
        while let Some(p) = self.nodes.get(i as usize).and_then(|n| n.parent) {
            out.push(p);
            i = p;
        }
        out
    }

    /// The outermost container of `i` (itself at the top level).
    pub fn top(&self, i: u32) -> u32 {
        *self.chain(i).last().expect("chain holds the node")
    }

    pub fn index(&self, key: &str) -> Option<u32> {
        self.nodes.iter().position(|n| n.key == key).map(|i| i as u32)
    }

    /// Which kinds of graph this model uses.
    pub fn kinds(&self) -> BTreeSet<GraphKind> {
        let mut out = BTreeSet::new();
        let nested = self.nodes.iter().any(|n| n.parent.is_some());
        if nested || !self.regions.is_empty() {
            out.insert(GraphKind::Higraph);
        }
        for l in &self.links {
            if l.ends.len() > 2 {
                out.insert(GraphKind::Hyper);
            } else {
                out.insert(GraphKind::Plain);
            }
            // A link that joins nodes in different places: the link graph
            // and the place graph are independent, which is a bigraph.
            let places: BTreeSet<Option<u32>> = l
                .ends
                .iter()
                .filter_map(|e| e.node)
                .map(|n| self.nodes[n as usize].parent)
                .collect();
            if nested && places.len() > 1 {
                out.insert(GraphKind::Bigraph);
            }
        }
        out
    }

    /// Problems in the model itself: a parent after its child, an end that
    /// points past the nodes, an end whose key is not its node's.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(p) = n.parent
                && p as usize >= i
            {
                out.push(format!("{} comes before its container", n.key));
            }
        }
        for l in &self.links {
            for e in &l.ends {
                match e.node.map(|n| self.nodes.get(n as usize)) {
                    Some(None) => out.push(format!("{}: end {} points past the nodes", l.key, e.role)),
                    Some(Some(n)) if n.key != e.key => out.push(format!("{}: end {} names {} but points at {}", l.key, e.role, e.key, n.key)),
                    _ => {}
                }
            }
            if l.ends.len() < 2 {
                out.push(format!("{} has fewer than two ends", l.key));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(key: &str, parent: Option<u32>) -> Node {
        Node { key: key.into(), title: key.to_uppercase(), suite: "s".into(), parent, ..Default::default() }
    }

    fn link(key: &str, ends: &[(&str, u32)], m: &[Node]) -> Link {
        Link {
            key: key.into(),
            kind: "k".into(),
            word: "joins".into(),
            ends: ends.iter().map(|(r, n)| End { role: (*r).into(), node: Some(*n), key: m[*n as usize].key.clone(), port: None }).collect(),
            directed: ends.len() == 2,
        }
    }

    /// One sample of each graph kind, as small as it can be.
    pub(crate) fn samples() -> Vec<(GraphKind, GraphModel)> {
        let plain = {
            let nodes = vec![node("a", None), node("b", None)];
            let links = vec![link("l", &[("from", 0), ("to", 1)], &nodes)];
            GraphModel { nodes, links, ..Default::default() }
        };
        let hyper = {
            let nodes = vec![node("cell", None), node("table", None), node("k0", None)];
            let links = vec![link("c", &[("cell", 0), ("table", 1), ("key 0", 2)], &nodes)];
            GraphModel { nodes, links, ..Default::default() }
        };
        let higraph = {
            let nodes = vec![node("material", None), node("grades", Some(0)), node("factors", Some(0))];
            GraphModel { nodes, regions: vec![Region { id: 1, within: Some(0), members: vec![1] }, Region { id: 2, within: Some(0), members: vec![2] }], ..Default::default() }
        };
        let bigraph = {
            let nodes = vec![node("page", None), node("loads", Some(0)), node("bending", Some(0)), node("w", Some(1)), node("m", Some(2))];
            let links = vec![link("f", &[("from", 3), ("to", 4)], &nodes)];
            GraphModel { nodes, links, ..Default::default() }
        };
        vec![(GraphKind::Plain, plain), (GraphKind::Hyper, hyper), (GraphKind::Higraph, higraph), (GraphKind::Bigraph, bigraph)]
    }

    #[test]
    fn every_graph_kind_fits_the_one_model_and_goes_over_the_wire_whole() {
        for (kind, m) in samples() {
            assert!(m.problems().is_empty(), "{kind:?}: {:?}", m.problems());
            assert!(m.kinds().contains(&kind), "{kind:?} sample reads as {:?}", m.kinds());
            let text = serde_json::to_string(&m).unwrap();
            let back: GraphModel = serde_json::from_str(&text).unwrap();
            assert_eq!(back, m, "{kind:?} lost something on the wire");
        }
    }

    #[test]
    fn the_place_tree_reads_both_ways() {
        let (_, m) = samples().pop().unwrap();
        assert_eq!(m.chain(3), vec![3, 1, 0]);
        assert_eq!(m.top(4), 0);
        assert_eq!(m.children()[0], vec![1, 2]);
        assert_eq!(m.index("m"), Some(4));
    }

    #[test]
    fn a_broken_model_says_what_is_wrong() {
        let mut m = GraphModel { nodes: vec![node("a", Some(1)), node("b", None)], ..Default::default() };
        m.links.push(Link { key: "x".into(), ends: vec![End { role: "only".into(), node: Some(9), key: "z".into(), port: None }], ..Default::default() });
        let p = m.problems();
        assert_eq!(p.len(), 3, "{p:?}");
    }
}
