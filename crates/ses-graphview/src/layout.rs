//! Where cards go: columns by the x axis, order by the y axis, children
//! inside open cards, pins over everything. Deterministic: the same input
//! gives the same picture, so people keep their mental map.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::NodeRef;
use ses_ports::lens::HigraphView;

use crate::axis::{AxisMap, AxisValue, SUITE_AXIS};
use crate::decl::NodeInfo;
use crate::metrics::{CARD_W, COL_GAP, HEADER_H, PAD, PORT_H, ROW_GAP};
use crate::scene::{Card, Rect};

/// What the layout reads.
pub(crate) struct Ctx<'a> {
    pub view: &'a HigraphView,
    pub nodes: &'a BTreeMap<NodeRef, NodeInfo>,
    pub axes: &'a AxisMap,
    pub pins: &'a BTreeMap<NodeRef, [f64; 2]>,
    pub open: &'a BTreeSet<NodeRef>,
}

impl Ctx<'_> {
    pub fn info(&self, node: &NodeRef) -> NodeInfo {
        self.nodes
            .get(node)
            .cloned()
            .unwrap_or_else(|| NodeInfo::unknown(node))
    }

    /// A node's value on an axis. Every node has `suite`.
    pub fn value(&self, node: &NodeRef, axis: &str) -> Option<AxisValue> {
        let info = self.nodes.get(node);
        if let Some(v) = info.and_then(|i| i.axes.get(axis)) {
            return Some(v.clone());
        }
        if axis == SUITE_AXIS {
            return Some(AxisValue::category(
                info.map(|i| i.suite.clone()).unwrap_or_default(),
            ));
        }
        None
    }

    fn title(&self, node: &NodeRef) -> String {
        self.nodes
            .get(node)
            .map(|i| i.title.clone())
            .unwrap_or_else(|| node.to_string())
    }

    fn out_of_slice(&self, node: &NodeRef) -> bool {
        self.axes
            .slice
            .iter()
            .any(|(axis, at)| self.value(node, axis).is_some_and(|v| v != *at))
    }
}

/// A laid-out group: cards relative to the group's origin, its size, and
/// its columns (label, x).
pub(crate) struct Group {
    pub cards: Vec<Card>,
    pub w: f64,
    pub h: f64,
    pub columns: Vec<(String, f64)>,
}

/// Lay out `nodes` (siblings) with their open descendants.
pub(crate) fn group(
    ctx: &Ctx,
    nodes: &[NodeRef],
    parent: Option<NodeRef>,
    depth: usize,
    plane: usize,
    seen: &mut BTreeSet<NodeRef>,
) -> Group {
    // Each sibling as a block: its card first, then everything inside it,
    // relative to the card's top left.
    let mut blocks: Vec<(NodeRef, Vec<Card>, f64, f64)> = Vec::new();
    for node in nodes {
        if !seen.insert(*node) {
            continue;
        }
        let (cards, w, h) = block(ctx, *node, parent, depth, plane, seen);
        blocks.push((*node, cards, w, h));
    }

    // Columns by the x axis (no value goes last), order by the y axis,
    // then title, then id.
    let x_of = |n: &NodeRef| ctx.axes.x.as_deref().and_then(|a| ctx.value(n, a));
    let y_of = |n: &NodeRef| ctx.axes.y.as_deref().and_then(|a| ctx.value(n, a));
    let mut columns: BTreeMap<(bool, Option<AxisValue>), Vec<usize>> = BTreeMap::new();
    for (i, (node, ..)) in blocks.iter().enumerate() {
        let x = x_of(node);
        columns.entry((x.is_none(), x)).or_default().push(i);
    }
    let mut placed: Vec<(usize, f64, f64)> = Vec::new();
    let mut ruler = Vec::new();
    let mut col_x = 0.0;
    let mut height: f64 = 0.0;
    let mut width: f64 = 0.0;
    for ((_, value), mut members) in columns {
        members.sort_by(|a, b| {
            let (na, nb) = (&blocks[*a].0, &blocks[*b].0);
            (y_of(na).is_none(), y_of(na), ctx.title(na), *na).cmp(&(
                y_of(nb).is_none(),
                y_of(nb),
                ctx.title(nb),
                *nb,
            ))
        });
        let col_w = members.iter().map(|i| blocks[*i].2).fold(0.0_f64, f64::max);
        let mut y = 0.0;
        for i in members {
            placed.push((i, col_x, y));
            y += blocks[i].3 + ROW_GAP;
        }
        ruler.push((value.map(|v| v.label).unwrap_or_default(), col_x));
        height = height.max(y - ROW_GAP);
        width = width.max(col_x + col_w);
        col_x += col_w + COL_GAP;
    }

    // Pins win over the axes for the one card pinned; nothing else moves.
    let mut cards = Vec::new();
    for (i, x, y) in placed {
        let (node, block_cards, w, h) = &blocks[i];
        let (x, y, pinned) = match ctx.pins.get(node) {
            Some([px, py]) => (*px, *py, true),
            None => (x, y, false),
        };
        width = width.max(x + w);
        height = height.max(y + h);
        for (k, card) in block_cards.iter().enumerate() {
            let mut card = card.clone();
            card.rect.x += x;
            card.rect.y += y;
            if k == 0 {
                card.pinned = pinned;
            }
            cards.push(card);
        }
    }
    Group {
        cards,
        w: width.max(0.0),
        h: height.max(0.0),
        columns: ruler,
    }
}

/// One node's card, and its children inside it when it is open.
fn block(
    ctx: &Ctx,
    node: NodeRef,
    parent: Option<NodeRef>,
    depth: usize,
    plane: usize,
    seen: &mut BTreeSet<NodeRef>,
) -> (Vec<Card>, f64, f64) {
    let info = ctx.info(&node);
    let kids = ctx.view.children_of(&node).to_vec();
    let container = !kids.is_empty();
    let open = container && ctx.open.contains(&node);
    let ports_h = info.ports.len() as f64 * PORT_H;
    let mut card = Card {
        node,
        title: info.title.clone(),
        subtitle: info.subtitle.clone(),
        suite: info.suite.clone(),
        badge: info.badge.clone(),
        ports: info.ports.clone(),
        rect: Rect::default(),
        parent,
        depth,
        plane,
        container,
        open,
        hidden_children: if open { 0 } else { kids.len() },
        inner_links: 0,
        pinned: false,
        out_of_slice: ctx.out_of_slice(&node),
    };
    if !open {
        card.rect.w = CARD_W;
        card.rect.h = HEADER_H + ports_h + PAD;
        let (w, h) = (card.rect.w, card.rect.h);
        return (vec![card], w, h);
    }
    let inner = group(ctx, &kids, Some(node), depth + 1, plane, seen);
    let top = HEADER_H + ports_h + PAD;
    let w = CARD_W.max(inner.w + 2.0 * PAD);
    let h = top + inner.h + PAD;
    card.rect.w = w;
    card.rect.h = h;
    let mut out = vec![card];
    for mut child in inner.cards {
        child.rect.x += PAD;
        child.rect.y += top;
        out.push(child);
    }
    (out, w, h)
}
