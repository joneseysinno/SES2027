//! Every suite's parts as one [`GraphModel`] for the 3D graph editor
//! (ADR 0110): what is there, never where it goes. The editor lays it out.

use std::collections::{BTreeMap, BTreeSet};

use ses_graph3d::{Badge, End, GraphModel, Link, Node, Port, Region, Word};
use ses_ports::describe::{LinkDecl, NodeInfo, Tone};
use ses_ports::NodeRef;

use crate::assemble::Assembled;

fn tone(t: Tone) -> &'static str {
    match t {
        Tone::Neutral => "neutral",
        Tone::Good => "good",
        Tone::Warn => "warn",
        Tone::Bad => "bad",
        Tone::Busy => "busy",
    }
}

fn node(key: NodeRef, info: Option<&NodeInfo>, parent: Option<u32>) -> Node {
    let Some(info) = info else {
        return Node { key: key.to_string(), title: key.to_string(), parent, ..Default::default() };
    };
    Node {
        key: key.to_string(),
        title: info.title.clone(),
        subtitle: info.subtitle.clone(),
        suite: info.suite.clone(),
        parent,
        badge: info.badge.as_ref().map(|b| Badge { text: b.text.clone(), tone: tone(b.tone).into() }),
        ports: info.ports.iter().map(|p| Port { name: p.name.clone(), label: p.label.clone(), output: p.output }).collect(),
        facts: info.facts.clone(),
        axes: info.axes.iter().map(|(a, v)| (a.clone(), v.label.clone())).collect(),
        open: info.open.clone(),
        closed: false,
    }
}

/// The model of `all` under `scope` (everything when `None`; the scope's
/// own node is left out, as when looking into a card).
pub fn model(all: &Assembled, decls: &[LinkDecl], scope: Option<NodeRef>) -> GraphModel {
    let view = &all.view;
    let mut m = GraphModel::default();
    let mut at: BTreeMap<NodeRef, u32> = BTreeMap::new();
    let mut top: Vec<NodeRef> = match scope {
        Some(s) => view.children_of(&s).to_vec(),
        None => {
            let mut t: BTreeSet<NodeRef> = view.roots.iter().copied().collect();
            t.extend(view.report.unresolved.iter().copied());
            t.into_iter().collect()
        }
    };
    top.dedup();
    // Breadth first, so every container comes before what it holds.
    let mut queue: std::collections::VecDeque<(NodeRef, Option<u32>)> = top.into_iter().map(|n| (n, None)).collect();
    while let Some((n, parent)) = queue.pop_front() {
        if at.contains_key(&n) {
            continue;
        }
        let i = m.nodes.len() as u32;
        at.insert(n, i);
        m.nodes.push(node(n, all.nodes.get(&n), parent));
        for c in view.children_of(&n) {
            queue.push_back((*c, Some(i)));
        }
    }
    let mut used: BTreeSet<String> = BTreeSet::new();
    for edge in &view.links {
        if !edge.endpoints.iter().any(|e| at.contains_key(&e.node)) {
            continue;
        }
        let decl = decls.iter().find(|d| d.covers(&edge.kind));
        let mut ends: Vec<End> = edge
            .endpoints
            .iter()
            .map(|e| {
                let node = at.get(&e.node).copied();
                // An end lands on a port named after its role, or after the
                // edge's `port` attribute.
                let port = node.and_then(|i| {
                    let ports = &m.nodes[i as usize].ports;
                    let named = |p: &str| ports.iter().any(|x| x.name == p);
                    if named(&e.role) {
                        Some(e.role.clone())
                    } else {
                        edge.attr("port").filter(|p| named(p)).map(str::to_string)
                    }
                });
                End { role: e.role.clone(), node, key: e.node.to_string(), port }
            })
            .collect();
        let mut directed = false;
        if let (Some(d), 2) = (decl, ends.len()) {
            if ends[1].role == d.from_role && ends[0].role == d.to_role {
                ends.swap(0, 1);
            }
            directed = ends[0].role == d.from_role && ends[1].role == d.to_role;
        }
        if let Some(d) = decl {
            used.insert(d.kind.clone());
        }
        m.links.push(Link {
            key: format!("{:032x}", edge.id.0),
            kind: edge.kind.clone(),
            word: decl.map_or_else(|| edge.kind.clone(), |d| d.label.clone()),
            ends,
            directed,
        });
    }
    m.words = decls
        .iter()
        .filter(|d| used.contains(&d.kind))
        .map(|d| Word { kind: d.kind.clone(), label: d.label.clone(), from_role: d.from_role.clone(), to_role: d.to_role.clone() })
        .collect();
    for (id, members) in &view.regions {
        let members: Vec<u32> = members.iter().filter_map(|n| at.get(n).copied()).collect();
        if members.is_empty() {
            continue;
        }
        let parents: BTreeSet<Option<u32>> = members.iter().map(|&i| m.nodes[i as usize].parent).collect();
        let within = if parents.len() == 1 { parents.into_iter().next().flatten() } else { None };
        m.regions.push(Region { id: *id, within, members });
    }
    for n in &view.report.unresolved {
        m.missing.push(format!("{n} is placed in more than one container; it is drawn at the top"));
    }
    for c in &view.report.cycles {
        let names: Vec<String> = c.iter().map(|n| all.nodes.get(n).map_or_else(|| n.to_string(), |i| i.title.clone())).collect();
        m.missing.push(format!("these nest in each other, so none is nested: {}", names.join(", ")));
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assemble::assemble;
    use ses_graph3d::GraphKind;
    use ses_ports::describe::GraphPart;
    use ses_ports::{Edge, EdgeId, Endpoint};

    fn n(id: u128) -> NodeRef {
        NodeRef::new(77, id)
    }

    fn edge(id: u128, kind: &str, ends: &[(&str, NodeRef)]) -> Edge {
        Edge { id: EdgeId(id), kind: kind.into(), endpoints: ends.iter().map(|(r, x)| Endpoint::new(*r, *x)).collect(), attrs: Default::default() }
    }

    /// A page as its source gives it: a calc holding two pods, a value in
    /// each, one feeds across the pods, one cell link with three ends.
    fn page() -> (Assembled, Vec<LinkDecl>) {
        let mut p = GraphPart::default();
        for (i, t) in [(1, "Calc"), (2, "Loads"), (3, "Bending"), (4, "w"), (5, "M"), (6, "Table"), (7, "key")] {
            p.nodes.insert(n(i), NodeInfo::new(t, "analysis"));
        }
        p.nests.extend([(n(2), n(1)), (n(3), n(1)), (n(4), n(2)), (n(5), n(3))]);
        p.links.push(edge(10, "page.feeds", &[("consumer", n(5)), ("source", n(4))]));
        p.links.push(edge(11, "code.cell", &[("cell", n(5)), ("table", n(6)), ("k0", n(7))]));
        let decls = vec![LinkDecl::new("page.feeds", "analysis", "Feeds", "source", "consumer")];
        (assemble(&[p]), decls)
    }

    #[test]
    fn a_page_becomes_one_model_with_places_and_many_ended_links() {
        let (all, decls) = page();
        let m = model(&all, &decls, None);
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        let titles: Vec<&str> = m.nodes.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles[0], "Calc", "containers first: {titles:?}");
        let w = m.index(&n(4).to_string()).unwrap();
        assert_eq!(m.nodes[m.nodes[w as usize].parent.unwrap() as usize].title, "Loads");
        let feeds = m.links.iter().find(|l| l.kind == "page.feeds").unwrap();
        assert!(feeds.directed);
        assert_eq!(feeds.word, "Feeds");
        assert_eq!(feeds.ends[0].role, "source", "the from end comes first");
        let cell = m.links.iter().find(|l| l.kind == "code.cell").unwrap();
        assert_eq!(cell.ends.len(), 3);
        assert_eq!(m.words.len(), 1);
        assert_eq!(m.kinds(), [GraphKind::Plain, GraphKind::Hyper, GraphKind::Higraph, GraphKind::Bigraph].into());
    }

    #[test]
    fn looking_into_a_card_leaves_the_card_out_and_keeps_far_ends_by_key() {
        let (all, decls) = page();
        let m = model(&all, &decls, Some(n(2)));
        assert_eq!(m.nodes.len(), 1, "only w is inside Loads");
        let feeds = m.links.iter().find(|l| l.kind == "page.feeds").unwrap();
        assert_eq!(feeds.ends[1].node, None, "M is outside the scope");
        assert_eq!(feeds.ends[1].key, n(5).to_string());
    }
}
