//! Lens + declarations + axes → scene.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::lens::HigraphView;
use ses_ports::{Edge, NodeRef};

use crate::axis::{AxisMap, AxisValue};
use crate::decl::{LinkDecl, NodeInfo};
use crate::layout::{Ctx, group};
use crate::metrics::PLANE_GAP;
use crate::scene::{
    BlobMember, Card, Flag, GraphScene, Hub, Plane, Portal, SceneBlob, Wire, WireEnd,
};

/// Everything a scene is made from. None of it is the editor's own except
/// `pins` and `open`.
pub struct Input<'a> {
    /// The lens reading: nesting, blobs, links.
    pub view: &'a HigraphView,
    /// What the suites say about each node.
    pub nodes: &'a BTreeMap<NodeRef, NodeInfo>,
    /// The link kinds the suites declared.
    pub links: &'a [LinkDecl],
    /// The place being looked at (None: the top of the lens).
    pub scope: Option<NodeRef>,
    pub axes: &'a AxisMap,
    /// Cards dragged by hand, relative to the card they sit in (or the
    /// plane).
    pub pins: &'a BTreeMap<NodeRef, [f64; 2]>,
    /// Containers drawn open (semantic zoom decides, or a double-click).
    pub open: &'a BTreeSet<NodeRef>,
}

pub fn build(input: &Input) -> GraphScene {
    let ctx = Ctx {
        view: input.view,
        nodes: input.nodes,
        axes: input.axes,
        pins: input.pins,
        open: input.open,
    };
    let mut scene = GraphScene::default();
    report(input.view, &mut scene);

    // What sits on the plane: the scope's children, or the lens's roots
    // plus anything it could not nest (drawn once, and flagged).
    let mut top: Vec<NodeRef> = match input.scope {
        Some(scope) => input.view.children_of(&scope).to_vec(),
        None => {
            let mut all: BTreeSet<NodeRef> = input.view.roots.iter().copied().collect();
            all.extend(input.view.report.unresolved.iter().copied());
            all.into_iter().collect()
        }
    };
    top.dedup();

    // Planes, one per value of the plane axis (one plane when none).
    let mut planes: BTreeMap<Option<AxisValue>, Vec<NodeRef>> = BTreeMap::new();
    for node in &top {
        let value = input.axes.plane.as_deref().and_then(|a| ctx.value(node, a));
        planes.entry(value).or_default().push(*node);
    }
    let mut seen = BTreeSet::new();
    for (index, (value, members)) in planes.into_iter().enumerate() {
        let laid = group(&ctx, &members, None, 0, index, &mut seen);
        let bounds = laid
            .cards
            .iter()
            .filter(|c| c.depth == 0)
            .map(|c| c.rect)
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default();
        for (label, x) in laid.columns {
            scene.columns.push((index, label, x));
        }
        scene.cards.extend(laid.cards);
        scene.planes.push(Plane {
            label: value.map(|v| v.label).unwrap_or_default(),
            z: index as f64 * PLANE_GAP,
            bounds,
        });
    }

    let at: BTreeMap<NodeRef, usize> = scene
        .cards
        .iter()
        .enumerate()
        .map(|(i, c)| (c.node, i))
        .collect();
    // The card that stands for a node: itself, or its nearest drawn
    // container (closed cards hold what is inside them).
    let shown = |node: &NodeRef| -> Option<NodeRef> {
        if at.contains_key(node) {
            return Some(*node);
        }
        input
            .view
            .ancestors(node)
            .into_iter()
            .find(|a| at.contains_key(a))
    };

    let decls: BTreeMap<&str, &LinkDecl> =
        input.links.iter().map(|d| (d.kind.as_str(), d)).collect();
    let mut inner: BTreeMap<NodeRef, usize> = BTreeMap::new();
    for edge in &input.view.links {
        let decl = decls.get(edge.kind.as_str()).copied();
        let label = decl.map_or_else(|| edge.kind.clone(), |d| d.label.clone());
        if edge.endpoints.len() > 2 {
            if let Some(hub) = hub(edge, &label, &scene.cards, &at, &shown) {
                scene.hubs.push(hub);
            }
            continue;
        }
        let Some((from, to, directed)) = orient(edge, decl) else {
            continue;
        };
        match (shown(&from.1), shown(&to.1)) {
            (Some(a), Some(b)) if a == b => *inner.entry(a).or_default() += 1,
            (Some(a), Some(b)) => {
                let (ca, cb) = (&scene.cards[at[&a]], &scene.cards[at[&b]]);
                let across = ca.plane != cb.plane;
                scene.wires.push(Wire {
                    edge: edge.id,
                    kind: edge.kind.clone(),
                    label: label.clone(),
                    from: end(ca, &from.0, from.1, edge),
                    to: end(cb, &to.0, to.1, edge),
                    directed,
                    across,
                    bundle: (a.min(b), a.max(b)),
                });
            }
            (Some(a), None) | (None, Some(a)) => {
                let outward = shown(&from.1) == Some(a);
                let (mine, other) = if outward { (&from, &to) } else { (&to, &from) };
                let card = &scene.cards[at[&a]];
                scene.portals.push(Portal {
                    edge: edge.id,
                    kind: edge.kind.clone(),
                    label,
                    card: a,
                    port: port_of(card, &mine.0, mine.1, edge),
                    target: other.1,
                    target_title: ctx.info(&other.1).title,
                    outward,
                });
            }
            (None, None) => {}
        }
    }
    for (card, count) in inner {
        scene.cards[at[&card]].inner_links = count;
    }

    blobs(input, &ctx, &shown, &mut scene);
    scene.wires.sort_by_key(|w| w.edge);
    scene.hubs.sort_by_key(|h| h.edge);
    scene.portals.sort_by_key(|p| (p.card, p.edge));
    scene
}

fn report(view: &HigraphView, scene: &mut GraphScene) {
    let r = &view.report;
    for node in &r.unresolved {
        scene.flags.push(Flag {
            node: Some(*node),
            message: "is inside two things at once; drawn once at the top".into(),
        });
    }
    for cycle in r.cycles.iter().chain(&r.enclosure_cycles) {
        scene.flags.push(Flag {
            node: cycle.first().copied(),
            message: format!("is in a nesting cycle of {} things", cycle.len()),
        });
    }
    for node in &r.multiply_assigned {
        scene.flags.push(Flag {
            node: Some(*node),
            message: "is in two regions of one blob".into(),
        });
    }
    if r.unoriented > 0 {
        scene.flags.push(Flag {
            node: None,
            message: format!("{} links are missing an end role", r.unoriented),
        });
    }
}

/// (role, node) of each end, from first; directed when a declaration
/// names both roles.
type End = (String, NodeRef);

fn orient(edge: &Edge, decl: Option<&LinkDecl>) -> Option<(End, End, bool)> {
    let ends: Vec<End> = edge
        .endpoints
        .iter()
        .map(|e| (e.role.clone(), e.node))
        .collect();
    let [a, b] = ends.as_slice() else {
        return None;
    };
    if let Some(d) = decl {
        if a.0 == d.from_role && b.0 == d.to_role {
            return Some((a.clone(), b.clone(), true));
        }
        if b.0 == d.from_role && a.0 == d.to_role {
            return Some((b.clone(), a.clone(), true));
        }
    }
    Some((a.clone(), b.clone(), false))
}

/// A wire lands on a port when the card is the node itself and has a port
/// named after the end's role, or after the edge's `port` attribute.
fn port_of(card: &Card, role: &str, node: NodeRef, edge: &Edge) -> Option<String> {
    if card.node != node {
        return None;
    }
    let named = |name: &str| card.ports.iter().any(|p| p.name == name);
    if named(role) {
        return Some(role.to_string());
    }
    edge.attr("port").filter(|p| named(p)).map(str::to_string)
}

fn end(card: &Card, role: &str, node: NodeRef, edge: &Edge) -> WireEnd {
    WireEnd {
        card: card.node,
        port: port_of(card, role, node, edge),
        node,
    }
}

fn hub(
    edge: &Edge,
    label: &str,
    cards: &[Card],
    at: &BTreeMap<NodeRef, usize>,
    shown: &dyn Fn(&NodeRef) -> Option<NodeRef>,
) -> Option<Hub> {
    let mut spokes = Vec::new();
    let mut away = Vec::new();
    for e in &edge.endpoints {
        match shown(&e.node) {
            Some(c) => spokes.push((e.role.clone(), end(&cards[at[&c]], &e.role, e.node, edge))),
            None => away.push((e.role.clone(), e.node)),
        }
    }
    if spokes.is_empty() {
        return None;
    }
    let n = spokes.len() as f64;
    let (sx, sy) = spokes.iter().fold((0.0, 0.0), |(x, y), (_, s)| {
        let c = cards[at[&s.card]].rect.centre();
        (x + c[0], y + c[1])
    });
    let plane = cards[at[&spokes[0].1.card]].plane;
    Some(Hub {
        edge: edge.id,
        kind: edge.kind.clone(),
        label: label.to_string(),
        at: [sx / n, sy / n],
        plane,
        spokes,
        away,
    })
}

fn blobs(
    input: &Input,
    ctx: &Ctx,
    shown: &dyn Fn(&NodeRef) -> Option<NodeRef>,
    scene: &mut GraphScene,
) {
    let region_of = |node: &NodeRef| -> Option<u64> {
        input
            .view
            .regions
            .iter()
            .find(|(_, members)| members.binary_search(node).is_ok())
            .map(|(r, _)| *r)
    };
    let mut keys: Vec<&NodeRef> = input.view.enclosure.keys().collect();
    keys.sort();
    for blob in keys {
        let mut members = Vec::new();
        let mut on: BTreeSet<NodeRef> = BTreeSet::new();
        let mut away = 0;
        for node in input.view.enclosed(blob) {
            match shown(node) {
                Some(card) if card != *blob => {
                    if on.insert(card) {
                        members.push(BlobMember {
                            card,
                            region: region_of(node),
                        });
                    }
                }
                Some(_) => {}
                None => away += 1,
            }
        }
        if members.is_empty() {
            continue;
        }
        scene.blobs.push(SceneBlob {
            blob: *blob,
            title: ctx.info(blob).title,
            members,
            away,
        });
    }
}
