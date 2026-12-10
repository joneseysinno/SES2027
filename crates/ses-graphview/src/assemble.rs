//! Many suites' parts → one lens reading.
//!
//! A lens can come from the ledger reader (`Graph::higraph`) or be put
//! together here from what each suite hands back for a project. Either way
//! the editor sees one [`HigraphView`]. Each suite read its own data with
//! its own rules, so nothing here checks permissions.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ses_ports::describe::{GraphPart, NodeInfo};
use ses_ports::lens::HigraphView;
use ses_ports::{Edge, EdgeId, NodeRef};

/// One picture's worth of graph, from every suite.
#[derive(Debug, Clone, Default)]
pub struct Assembled {
    pub view: HigraphView,
    pub nodes: BTreeMap<NodeRef, NodeInfo>,
}

/// Merge suites' parts. Two containers for one node, or a nesting cycle,
/// go to the report (never repaired); the same link from two suites is
/// kept once.
pub fn assemble(parts: &[GraphPart]) -> Assembled {
    let mut nodes = BTreeMap::new();
    let mut containers: BTreeMap<NodeRef, BTreeSet<NodeRef>> = BTreeMap::new();
    let mut links: BTreeMap<EdgeId, Edge> = BTreeMap::new();
    let mut enclosure: BTreeMap<NodeRef, BTreeSet<NodeRef>> = BTreeMap::new();
    let mut regions: BTreeMap<u64, BTreeSet<NodeRef>> = BTreeMap::new();
    for part in parts {
        for (node, info) in &part.nodes {
            nodes.entry(*node).or_insert_with(|| info.clone());
        }
        for (child, parent) in &part.nests {
            containers.entry(*child).or_default().insert(*parent);
        }
        for (blob, member, region) in &part.blobs {
            enclosure.entry(*blob).or_default().insert(*member);
            if let Some(r) = region {
                regions.entry(*r).or_default().insert(*member);
            }
        }
        for edge in &part.links {
            links.entry(edge.id).or_insert_with(|| edge.clone());
        }
    }

    let mut view = HigraphView::default();
    for (child, parents) in &containers {
        if parents.len() == 1 {
            view.parent.insert(*child, *parents.iter().next().unwrap());
        } else {
            view.report.unresolved.push(*child);
        }
    }
    // A nesting cycle: walk up from each node; a node seen twice closes one.
    let mut cut: BTreeSet<NodeRef> = BTreeSet::new();
    for start in view.parent.keys().copied().collect::<Vec<_>>() {
        let mut path = vec![start];
        let mut at = start;
        while let Some(up) = view.parent.get(&at).copied() {
            if let Some(i) = path.iter().position(|n| *n == up) {
                let cycle: Vec<NodeRef> = path[i..].to_vec();
                if cycle.iter().all(|n| !cut.contains(n)) {
                    view.report.cycles.push(cycle.clone());
                    cut.extend(cycle);
                }
                break;
            }
            path.push(up);
            at = up;
        }
    }
    for n in &cut {
        view.parent.remove(n);
    }
    let mut children: HashMap<NodeRef, Vec<NodeRef>> = HashMap::new();
    for (child, parent) in &view.parent {
        children.entry(*parent).or_default().push(*child);
    }
    for kids in children.values_mut() {
        kids.sort();
    }
    view.children = children;

    let mut everyone: BTreeSet<NodeRef> = nodes.keys().copied().collect();
    everyone.extend(view.parent.values().copied());
    let unresolved: BTreeSet<NodeRef> = view.report.unresolved.iter().copied().collect();
    view.roots = everyone
        .into_iter()
        .filter(|n| !view.parent.contains_key(n) && !unresolved.contains(n))
        .collect();
    // Enclosure is transitive through nesting: a blob encloses what nests
    // in its members.
    for (blob, members) in enclosure {
        let mut all: BTreeSet<NodeRef> = BTreeSet::new();
        for m in members {
            all.insert(m);
            all.extend(view.descendants(&m));
        }
        view.enclosure.insert(blob, all.into_iter().collect());
    }
    view.regions = regions
        .into_iter()
        .map(|(r, m)| (r, m.into_iter().collect()))
        .collect();
    view.links = links.into_values().collect();
    Assembled { view, nodes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_ports::Endpoint;

    fn n(id: u128) -> NodeRef {
        NodeRef::new(1, id)
    }

    fn link(id: u128, a: NodeRef, b: NodeRef) -> Edge {
        Edge {
            id: EdgeId(id),
            kind: "t.x".into(),
            endpoints: vec![Endpoint::new("a", a), Endpoint::new("b", b)],
            attrs: Default::default(),
        }
    }

    #[test]
    fn parts_merge_into_one_reading() {
        let mut a = GraphPart::default();
        a.nodes.insert(n(1), NodeInfo::new("Top", "a"));
        a.nodes.insert(n(2), NodeInfo::new("Inside", "a"));
        a.nests.push((n(2), n(1)));
        a.links.push(link(9, n(2), n(3)));
        let mut b = GraphPart::default();
        b.nodes.insert(n(3), NodeInfo::new("Other", "b"));
        b.links.push(link(9, n(2), n(3)));
        b.blobs.push((n(4), n(1), Some(5)));
        let got = assemble(&[a, b]);
        assert_eq!(got.view.parent_of(&n(2)), Some(n(1)));
        assert_eq!(got.view.roots, vec![n(1), n(3)]);
        assert_eq!(got.view.links.len(), 1);
        assert_eq!(got.view.enclosed(&n(4)), &[n(1), n(2)]);
        assert_eq!(got.view.regions.get(&5), Some(&vec![n(1)]));
        assert!(got.view.report.is_clean());
    }

    #[test]
    fn two_containers_and_cycles_are_reported() {
        let mut a = GraphPart::default();
        a.nests.push((n(2), n(1)));
        let mut b = GraphPart::default();
        b.nests.push((n(2), n(3)));
        b.nests.push((n(5), n(6)));
        b.nests.push((n(6), n(5)));
        let got = assemble(&[a, b]);
        assert_eq!(got.view.report.unresolved, vec![n(2)]);
        assert_eq!(got.view.report.cycles.len(), 1);
        assert!(got.view.parent_of(&n(5)).is_none());
    }
}
