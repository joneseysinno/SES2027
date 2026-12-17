//! The node editor in 3D (aj 2026-12-17): a [`GraphScene`] made into a
//! scene for the drafting window's graphics (`ses_view`, graph mode).
//!
//! * A card that is open (its children drawn inside it) becomes glass
//!   around them; a pod of a page is a glass room you see its values in.
//! * Every other card is a small slab, coloured by its badge (inputs tan,
//!   checked or running nodes steel blue, anything wrong orange).
//! * Children sit a step above the card they are in, so nesting reads as
//!   height when the camera orbits.
//! * Every wire is an edge (a bowed curve in graph mode); a hub is a small
//!   sphere with an edge to each of its ends.
//! * Where a person dragged a card (`moves`, inches) is added on top of
//!   where the axes put it.
//!
//! Canvas units become inches one to one: only proportions matter, the
//! camera fits whatever comes.

use std::collections::{BTreeMap, BTreeSet};

use ses_graphview::{GraphScene, Tone as Look};
use ses_ports::NodeRef;
use ses_units::Length;
use ses_view::scene::at;
use ses_view::{About, Frame, LVec3, Level, Node, Piece, Prim, Scene, SceneLink, Tone};

/// How far a card sits above the card it is in, in.
pub const LIFT: f64 = 40.0;
/// How far apart planes stand, in.
pub const PLANE_STEP: f64 = 600.0;
/// Room between columns and between cards stacked in a column, in.
const GAP: f64 = 140.0;
/// Half a slab's thickness, in.
const HALF_T: f64 = 4.0;
/// Quanta per inch.
const Q_PER_IN: f64 = 16256.0;

fn inch(x: f64, y: f64, z: f64) -> LVec3 {
    LVec3::new(Length::from_in_f64(x), Length::from_in_f64(y), Length::from_in_f64(z))
}

fn tone(badge: Option<&ses_graphview::Badge>) -> Tone {
    match badge {
        Some(b) if b.text == "Input" => Tone::Wood,
        Some(b) => match b.tone {
            Look::Good => Tone::Steel,
            Look::Bad => Tone::Weld,
            Look::Warn => Tone::Roof,
            Look::Busy => Tone::Sheathing,
            Look::Neutral => Tone::Other,
        },
        None => Tone::Other,
    }
}

/// The graph edge behind each of [`space`]'s links, in the same order
/// (a hub's spokes all belong to the hub's edge).
pub fn edges(g: &GraphScene) -> Vec<ses_ports::EdgeId> {
    let mut v: Vec<_> = g.wires.iter().map(|w| w.edge).collect();
    for h in &g.hubs {
        v.extend(h.spokes.iter().map(|_| h.edge));
    }
    v
}

/// Where each outermost card goes (its rect's top-left corner, canvas
/// units), so the flow reads left to right: a card that feeds another
/// stands in an earlier column (loads and material, then section, then
/// the checks, then the result). Cards in one column stack top to bottom
/// in the order the axes had them. What is inside a card keeps its place
/// in it. A cycle is broken where it is met.
pub fn columns(g: &GraphScene) -> BTreeMap<NodeRef, [f64; 2]> {
    let parent: BTreeMap<NodeRef, NodeRef> = g.cards.iter().filter_map(|c| Some((c.node, c.parent?))).collect();
    let top = |mut n: NodeRef| {
        while let Some(&p) = parent.get(&n) {
            n = p;
        }
        n
    };
    let mut tops: Vec<&ses_graphview::Card> = g.cards.iter().filter(|c| c.parent.is_none()).collect();
    tops.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y).then(a.rect.x.total_cmp(&b.rect.x)));
    let mut feeds: BTreeMap<NodeRef, BTreeSet<NodeRef>> = BTreeMap::new();
    let ends = g.wires.iter().map(|w| (w.from.card, w.to.card, w.directed)).chain(
        g.hubs.iter().flat_map(|h| h.spokes.windows(2).map(|p| (p[0].1.card, p[1].1.card, true))),
    );
    for (a, b, _) in ends {
        let (a, b) = (top(a), top(b));
        if a != b {
            feeds.entry(b).or_default().insert(a);
        }
    }
    // Column = the longest chain of feeders in front of it.
    fn col(n: NodeRef, feeds: &BTreeMap<NodeRef, BTreeSet<NodeRef>>, memo: &mut BTreeMap<NodeRef, usize>, path: &mut BTreeSet<NodeRef>) -> usize {
        if let Some(&c) = memo.get(&n) {
            return c;
        }
        if !path.insert(n) {
            return 0;
        }
        let c = feeds.get(&n).map_or(0, |f| f.iter().map(|&a| col(a, feeds, memo, path) + 1).max().unwrap_or(0));
        path.remove(&n);
        memo.insert(n, c);
        c
    }
    let mut memo = BTreeMap::new();
    let mut by_col: BTreeMap<usize, Vec<&ses_graphview::Card>> = BTreeMap::new();
    for c in &tops {
        by_col.entry(col(c.node, &feeds, &mut memo, &mut BTreeSet::new())).or_default().push(c);
    }
    let mut out = BTreeMap::new();
    let mut x = 0.0;
    for list in by_col.values() {
        let mut y = 0.0;
        let mut wide: f64 = 0.0;
        for c in list {
            out.insert(c.node, [x, y]);
            y += c.rect.h + GAP;
            wide = wide.max(c.rect.w);
        }
        x += wide + GAP * 2.0;
    }
    out
}

/// The 3D scene for `g`, with the person's moves added.
pub fn space(g: &GraphScene, moves: &BTreeMap<NodeRef, [f64; 3]>) -> Scene {
    // How far each card's outermost card moved into its column.
    let placed = columns(g);
    let parent: BTreeMap<NodeRef, NodeRef> = g.cards.iter().filter_map(|c| Some((c.node, c.parent?))).collect();
    let rects: BTreeMap<NodeRef, ses_graphview::Rect> = g.cards.iter().map(|c| (c.node, c.rect)).collect();
    let shift = |mut n: NodeRef| -> [f64; 2] {
        while let Some(&p) = parent.get(&n) {
            n = p;
        }
        match (placed.get(&n), rects.get(&n)) {
            (Some(at), Some(r)) => [at[0] - r.x, at[1] - r.y],
            _ => [0.0, 0.0],
        }
    };
    let mut centres: BTreeMap<NodeRef, [f64; 2]> = BTreeMap::new();
    let mut nodes: Vec<Node> = Vec::new();
    let mut about = Vec::new();
    let mut index: BTreeMap<NodeRef, usize> = BTreeMap::new();
    // Parents come before children: by depth.
    let mut cards: Vec<_> = g.cards.iter().collect();
    cards.sort_by_key(|c| c.depth);
    for c in cards {
        let [cx, cy] = c.rect.centre();
        let [dx, dy] = shift(c.node);
        let (cx, cy) = (cx + dx, cy + dy);
        centres.insert(c.node, [cx, cy]);
        let z = c.depth as f64 * LIFT + c.plane as f64 * PLANE_STEP;
        let glass = c.container && c.open;
        let level = match (glass, c.depth) {
            (true, 0) => Level::System,
            (true, _) => Level::Assembly,
            _ => Level::Element,
        };
        let pieces = if glass {
            Vec::new()
        } else {
            vec![Piece::add(
                Prim::Box { half: [c.rect.w / 2.0, c.rect.h / 2.0, HALF_T].map(Length::from_in_f64) },
                Frame::IDENTITY,
            )]
        };
        let key = c.node.to_string();
        let mut label = c.title.clone();
        if c.container && !c.open && c.hidden_children > 0 {
            label.push_str(&format!(" ▸{}", c.hidden_children));
        }
        let mut facts = Vec::new();
        if !c.subtitle.is_empty() {
            facts.push(("".to_string(), c.subtitle.clone()));
        }
        if let Some(b) = &c.badge {
            facts.push(("".to_string(), b.text.clone()));
        }
        about.push(About { key: key.clone(), node: Some(key.clone()), facts });
        index.insert(c.node, nodes.len());
        nodes.push(Node {
            key,
            label,
            level,
            tone: tone(c.badge.as_ref()),
            parent: c.parent.and_then(|p| index.get(&p)).map(|&i| i as u32),
            frame: at(inch(cx, -cy, z)),
            pieces,
        });
    }
    let mut links: Vec<SceneLink> = g
        .wires
        .iter()
        .map(|w| SceneLink { from: w.from.card.to_string(), to: w.to.card.to_string(), label: w.label.clone() })
        .collect();
    for h in &g.hubs {
        let key = format!("hub:{}", h.edge.0);
        nodes.push(Node {
            key: key.clone(),
            label: h.label.clone(),
            level: Level::Element,
            tone: Tone::Steel,
            parent: None,
            frame: {
                // Amid its ends.
                let ends: Vec<[f64; 2]> = h.spokes.iter().filter_map(|(_, e)| centres.get(&e.card).copied()).collect();
                let n = ends.len().max(1) as f64;
                let [x, y] = ends.iter().fold([0.0, 0.0], |s, e| [s[0] + e[0] / n, s[1] + e[1] / n]);
                at(inch(x, -y, h.plane as f64 * PLANE_STEP + LIFT * 2.0))
            },
            pieces: vec![Piece::add(Prim::Sphere { r: Length::from_in_f64(10.0) }, Frame::IDENTITY)],
        });
        for (role, end) in &h.spokes {
            links.push(SceneLink { from: key.clone(), to: end.card.to_string(), label: role.clone() });
        }
    }
    let mut scene = Scene { name: "graph".into(), up: [0.0, 0.0, 1.0], nodes, about, links, ..Default::default() };
    for (node, by) in moves {
        if let Some(&i) = index.get(node) {
            scene.move_node(i, glam::DVec3::from_array(*by) * Q_PER_IN);
        }
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_graphview::{Card, Rect, Wire, WireEnd};
    use ses_ports::EdgeId;

    fn node(n: u64) -> NodeRef {
        format!("77.{n:x}").parse().unwrap()
    }

    fn card(n: u64, parent: Option<u64>, depth: usize, rect: Rect, open: bool) -> Card {
        Card {
            node: node(n),
            title: format!("card {n}"),
            subtitle: String::new(),
            suite: "analysis".into(),
            badge: None,
            ports: vec![],
            rect,
            parent: parent.map(node),
            depth,
            plane: 0,
            container: open,
            open,
            hidden_children: 0,
            inner_links: 0,
            pinned: false,
            out_of_slice: false,
        }
    }

    fn page() -> GraphScene {
        let r = |x: f64, y: f64, w: f64, h: f64| Rect { x, y, w, h };
        GraphScene {
            cards: vec![
                card(2, Some(1), 1, r(10.0, 40.0, 200.0, 30.0), false),
                card(1, None, 0, r(0.0, 0.0, 420.0, 200.0), true),
                card(3, None, 0, r(600.0, 0.0, 200.0, 30.0), false),
            ],
            wires: vec![Wire {
                edge: EdgeId(9),
                kind: "page.feeds".into(),
                label: "feeds".into(),
                from: WireEnd { card: node(2), port: None, node: node(2) },
                to: WireEnd { card: node(3), port: None, node: node(3) },
                directed: true,
                across: false,
                bundle: (node(2), node(3)),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn an_open_card_is_glass_and_what_is_in_it_sits_a_step_above() {
        let s = space(&page(), &BTreeMap::new());
        let pod = s.nodes.iter().position(|n| n.key == node(1).to_string()).unwrap();
        let val = s.nodes.iter().position(|n| n.key == node(2).to_string()).unwrap();
        assert!(pod < val, "parents come first");
        assert!(s.nodes[pod].pieces.is_empty() && s.is_container(pod), "glass");
        assert_eq!(s.nodes[val].parent, Some(pod as u32));
        let lift = s.nodes[val].frame.pos.q().z - s.nodes[pod].frame.pos.q().z;
        assert!((lift / Q_PER_IN - LIFT).abs() < 0.01);
        assert_eq!(s.links.len(), 1);
        assert_eq!(s.links[0].label, "feeds");
        assert_eq!(edges(&page()), vec![EdgeId(9)], "a picked link names its graph edge");
    }

    #[test]
    fn what_feeds_stands_in_an_earlier_column() {
        // 2 (inside 1) feeds 3: card 1 is column 0, card 3 column 1.
        let at = columns(&page());
        assert_eq!(at[&node(1)], [0.0, 0.0]);
        assert!(at[&node(3)][0] > 420.0, "{at:?}");
        let s = space(&page(), &BTreeMap::new());
        let x = |n: u64| s.nodes.iter().find(|x| x.key == node(n).to_string()).unwrap().frame.pos.q().x / Q_PER_IN;
        assert!((x(2) - 110.0).abs() < 0.01, "the value keeps its place in its pod: {}", x(2));
    }

    #[test]
    fn a_move_carries_what_is_inside() {
        let still = space(&page(), &BTreeMap::new());
        let moved = space(&page(), &BTreeMap::from([(node(1), [0.0, 0.0, 100.0])]));
        let z = |s: &Scene, n: u64| s.nodes.iter().find(|x| x.key == node(n).to_string()).unwrap().frame.pos.q().z / Q_PER_IN;
        assert!((z(&moved, 2) - z(&still, 2) - 100.0).abs() < 0.01, "the value went up with its pod");
        assert!((z(&moved, 3) - z(&still, 3)).abs() < 0.01);
    }
}

