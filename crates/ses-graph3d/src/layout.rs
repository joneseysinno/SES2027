//! Where every node of a [`GraphModel`] goes in 3D (stage 3, ADR 0113).
//!
//! The rules come from the plan aj accepted:
//!
//! * **z is nesting depth.** A container is a plate at its own depth; what
//!   it holds floats one level above it, inside its outline. Looking down
//!   you see the higraph's boxes inside boxes; looking from the side you
//!   see how deep each thing is.
//! * **x is flow.** Within each container, the things it holds are put in
//!   columns by the longest chain of directed links that reaches them, so
//!   a value always sits right of what it is made from. Links to things
//!   outside the container are lifted to the child that holds their end.
//! * **y is closeness.** Within a column, things are ordered by where
//!   their neighbours sit (a few barycentre sweeps), so linked things sit
//!   level with each other and links cross less. Undirected links pull
//!   only here, never on columns.
//! * **Stable.** Every tie is broken by key, never by input order or a
//!   random seed, so the same graph always lays out the same, and an edit
//!   inside one container does not reshuffle another.
//! * **Pins win.** A node someone dragged keeps where they put it, and
//!   carries what it holds along with it.
//!
//! The layout is behind [`Layouter`] so a different one (force directed,
//! radial, a user's own) can replace it without the editor changing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::model::GraphModel;

/// Sizes, mm. A card is roughly a sheet of paper standing a little proud
/// of its plate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spacing {
    /// A leaf card's size, x y z.
    pub card: [f64; 3],
    /// Between columns.
    pub column_gap: f64,
    /// Between rows in a column.
    pub row_gap: f64,
    /// Height of one nesting level.
    pub level: f64,
    /// Space between a container's outline and what it holds.
    pub margin: f64,
    /// A container plate's thickness.
    pub plate: f64,
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing {
            card: [1200.0, 600.0, 200.0],
            column_gap: 900.0,
            row_gap: 350.0,
            level: 700.0,
            margin: 300.0,
            plate: 60.0,
        }
    }
}

/// What the person has told the layout.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hints {
    /// Node key -> centre mm, from a drag. View data, never a graph edit.
    pub pins: BTreeMap<String, [f64; 3]>,
    /// Containers drawn folded (as a card), whatever `Node::closed` says.
    pub folded: BTreeSet<String>,
    pub spacing: Spacing,
}

/// One node's place: centre and half size, mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub at: [f64; 3],
    pub half: [f64; 3],
    /// Drawn: false for what sits inside a folded container.
    pub shown: bool,
    /// Holds shown children: drawn as a plate, not a card.
    pub plate: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// One per model node, in model order.
    pub nodes: Vec<Place>,
    /// One per model link: where its hub sits when it has more than two
    /// ends in view, else none.
    pub hubs: Vec<Option<[f64; 3]>>,
}

impl Layout {
    /// Where a link's end is drawn: the node, or the folded container that
    /// hides it. None for an end outside the model.
    pub fn end_at(&self, m: &GraphModel, node: Option<u32>) -> Option<u32> {
        let mut i = node?;
        while !self.nodes[i as usize].shown {
            i = m.nodes[i as usize].parent?;
        }
        Some(i)
    }
}

pub trait Layouter {
    fn lay_out(&self, m: &GraphModel, hints: &Hints) -> Layout;
}

/// The plan's layout: containment, flow, closeness, pins.
#[derive(Clone, Copy, Debug, Default)]
pub struct Layered;

impl Layouter for Layered {
    fn lay_out(&self, m: &GraphModel, hints: &Hints) -> Layout {
        lay_out(m, hints)
    }
}

/// Box in a container's own frame (its children's floor at z = 0).
#[derive(Clone, Copy, Debug)]
struct Rel {
    at: [f64; 2],
}


struct Work {
    sp: Spacing,
    kids: Vec<Vec<u32>>,
    folded: Vec<bool>,
    /// Footprint half size (x, y) of each node as laid out.
    half: Vec<[f64; 2]>,
    /// Centre relative to its parent's centre, x y.
    rel: Vec<Rel>,
    /// For each node, its directed successors and undirected neighbours
    /// (as whole-model indices).
    succ: Vec<Vec<u32>>,
    near: Vec<Vec<u32>>,
}

pub fn lay_out(m: &GraphModel, hints: &Hints) -> Layout {
    let n = m.nodes.len();
    let sp = hints.spacing;
    let mut kids = m.children();
    for k in &mut kids {
        k.sort_by(|a, b| m.nodes[*a as usize].key.cmp(&m.nodes[*b as usize].key));
    }
    let folded: Vec<bool> = m
        .nodes
        .iter()
        .map(|nd| nd.closed || hints.folded.contains(&nd.key))
        .collect();
    let mut succ = vec![Vec::new(); n];
    let mut near = vec![Vec::new(); n];
    for l in &m.links {
        let ends: Vec<u32> = l.ends.iter().filter_map(|e| e.node).collect();
        if l.directed && ends.len() >= 2 {
            for &t in &ends[1..] {
                if t != ends[0] {
                    succ[ends[0] as usize].push(t);
                }
            }
        }
        for (i, &a) in ends.iter().enumerate() {
            for &b in &ends[i + 1..] {
                if a != b {
                    near[a as usize].push(b);
                    near[b as usize].push(a);
                }
            }
        }
    }
    let mut w = Work {
        sp,
        kids,
        folded,
        half: vec![[0.0; 2]; n],
        rel: vec![Rel { at: [0.0; 2] }; n],
        succ,
        near,
    };
    // Bottom up: children are later in the model than their parents.
    for i in (0..n as u32).rev() {
        w.size(i);
    }
    let roots: Vec<u32> = (0..n as u32)
        .filter(|&i| m.nodes[i as usize].parent.is_none())
        .collect();
    let mut roots = roots;
    roots.sort_by(|a, b| m.nodes[*a as usize].key.cmp(&m.nodes[*b as usize].key));
    let (_, root_rel) = w.arrange(None, &roots);

    // Top down: absolute places.
    let mut places = vec![
        Place {
            at: [0.0; 3],
            half: [0.0; 3],
            shown: true,
            plate: false,
        };
        n
    ];
    for i in 0..n {
        let nd = &m.nodes[i];
        let depth = m.chain(i as u32).len() as f64 - 1.0;
        let (base, shown) = match nd.parent {
            None => {
                let r = root_rel[&(i as u32)];
                ([r[0], r[1]], true)
            }
            Some(p) => {
                let pp = &places[p as usize];
                let shown = pp.shown && !w.folded[p as usize];
                let r = w.rel[i].at;
                ([pp.at[0] + r[0], pp.at[1] + r[1]], shown)
            }
        };
        let plate = !w.folded[i] && !w.kids[i].is_empty();
        let hz = if plate { sp.plate / 2.0 } else { sp.card[2] / 2.0 };
        let z = depth * sp.level + if plate { 0.0 } else { hz };
        places[i] = Place {
            at: [base[0], base[1], z],
            half: [w.half[i][0], w.half[i][1], hz],
            shown,
            plate,
        };
    }

    // Pins: parents first, each carrying what it holds.
    for i in 0..n {
        if let Some(pin) = hints.pins.get(&m.nodes[i].key) {
            let d = [
                pin[0] - places[i].at[0],
                pin[1] - places[i].at[1],
                pin[2] - places[i].at[2],
            ];
            if d == [0.0; 3] {
                continue;
            }
            let mut stack = vec![i as u32];
            while let Some(j) = stack.pop() {
                let p = &mut places[j as usize];
                for k in 0..3 {
                    p.at[k] += d[k];
                }
                stack.extend(w.kids[j as usize].iter().copied());
            }
        }
    }

    let mut out = Layout {
        nodes: places,
        hubs: Vec::new(),
    };
    out.hubs = m
        .links
        .iter()
        .map(|l| {
            let shown: BTreeSet<u32> = l
                .ends
                .iter()
                .filter_map(|e| out.end_at(m, e.node))
                .collect();
            if l.ends.len() <= 2 || shown.len() < 2 {
                return None;
            }
            let mut c = [0.0; 3];
            let mut top: f64 = f64::MIN;
            for &s in &shown {
                let p = &out.nodes[s as usize];
                for k in 0..3 {
                    c[k] += p.at[k];
                }
                top = top.max(p.at[2] + p.half[2]);
            }
            let k = shown.len() as f64;
            // Above its ends, so spokes rise to it and it is never hidden
            // inside a card.
            Some([c[0] / k, c[1] / k, top + sp.level * 0.5])
        })
        .collect();
    out
}

impl Work {
    /// A node's footprint, once its children have theirs.
    fn size(&mut self, i: u32) {
        let iu = i as usize;
        let kids = self.kids[iu].clone();
        if self.folded[iu] || kids.is_empty() {
            self.half[iu] = [self.sp.card[0] / 2.0, self.sp.card[1] / 2.0];
            return;
        }
        let (half, rel) = self.arrange(Some(i), &kids);
        self.half[iu] = [half[0] + self.sp.margin, half[1] + self.sp.margin];
        for (k, r) in rel {
            self.rel[k as usize].at = r;
        }
    }

    /// Lay `kids` out in columns by flow, rows by closeness. Returns the
    /// half extent of what they cover and each one's centre relative to
    /// the middle of that cover.
    fn arrange(&self, _parent: Option<u32>, kids: &[u32]) -> ([f64; 2], BTreeMap<u32, [f64; 2]>) {
        let k = kids.len();
        // Every node at or under a kid maps to that kid.
        let mut under: BTreeMap<u32, usize> = BTreeMap::new();
        for (s, &i) in kids.iter().enumerate() {
            let mut stack = vec![i];
            while let Some(j) = stack.pop() {
                under.insert(j, s);
                stack.extend(self.kids[j as usize].iter().copied());
            }
        }
        let mut out: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); k];
        let mut nb: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); k];
        for (&j, &s) in &under {
            for &t in &self.succ[j as usize] {
                if let Some(&u) = under.get(&t)
                    && u != s
                {
                    out[s].insert(u);
                }
            }
            for &t in &self.near[j as usize] {
                if let Some(&u) = under.get(&t)
                    && u != s
                {
                    nb[s].insert(u);
                }
            }
        }
        // Break cycles: drop edges that close one, found by a DFS in key
        // order (kids are sorted by key).
        let mut state = vec![0u8; k];
        let mut keep: Vec<Vec<usize>> = vec![Vec::new(); k];
        fn dfs(s: usize, out: &[BTreeSet<usize>], st: &mut [u8], keep: &mut [Vec<usize>]) {
            st[s] = 1;
            for &t in &out[s] {
                match st[t] {
                    0 => {
                        keep[s].push(t);
                        dfs(t, out, st, keep);
                    }
                    2 => keep[s].push(t),
                    _ => {} // back edge: a cycle, dropped for columns
                }
            }
            st[s] = 2;
        }
        for s in 0..k {
            if state[s] == 0 {
                dfs(s, &out, &mut state, &mut keep);
            }
        }
        // Longest path columns.
        let mut indeg = vec![0usize; k];
        for s in 0..k {
            for &t in &keep[s] {
                indeg[t] += 1;
            }
        }
        let mut col = vec![0usize; k];
        let mut ready: BTreeSet<usize> = (0..k).filter(|&s| indeg[s] == 0).collect();
        while let Some(s) = ready.pop_first() {
            for &t in &keep[s] {
                col[t] = col[t].max(col[s] + 1);
                indeg[t] -= 1;
                if indeg[t] == 0 {
                    ready.insert(t);
                }
            }
        }
        // Things with no directed links sit next to what they are near.
        for s in 0..k {
            let directed = !keep[s].is_empty() || keep.iter().any(|o| o.contains(&s));
            if !directed && let Some(&o) = nb[s].iter().next() {
                col[s] = col[o];
            }
        }
        let ncols = col.iter().copied().max().map_or(0, |c| c + 1);
        let mut cols: Vec<Vec<usize>> = vec![Vec::new(); ncols];
        for s in 0..k {
            cols[col[s]].push(s); // already in key order
        }
        // Closeness: barycentre sweeps, ties kept in key order.
        let mut row = vec![0.0f64; k];
        let set_rows = |cols: &Vec<Vec<usize>>, row: &mut Vec<f64>| {
            for c in cols {
                for (r, &s) in c.iter().enumerate() {
                    row[s] = r as f64;
                }
            }
        };
        set_rows(&cols, &mut row);
        for sweep in 0..6 {
            let order: Vec<usize> = if sweep % 2 == 0 {
                (1..ncols).collect()
            } else {
                (0..ncols.saturating_sub(1)).rev().collect()
            };
            for c in order {
                let mut keyed: Vec<(f64, usize, usize)> = cols[c]
                    .iter()
                    .enumerate()
                    .map(|(r, &s)| {
                        let ns: Vec<f64> = nb[s]
                            .iter()
                            .filter(|&&o| col[o] != c)
                            .map(|&o| row[o])
                            .collect();
                        let b = if ns.is_empty() {
                            r as f64
                        } else {
                            ns.iter().sum::<f64>() / ns.len() as f64
                        };
                        (b, r, s)
                    })
                    .collect();
                keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                cols[c] = keyed.into_iter().map(|t| t.2).collect();
                for (r, &s) in cols[c].iter().enumerate() {
                    row[s] = r as f64;
                }
            }
        }
        // Place: columns left to right, each centred on y = 0.
        let mut at: BTreeMap<u32, [f64; 2]> = BTreeMap::new();
        let mut x = 0.0;
        let mut widest_y: f64 = 0.0;
        for c in &cols {
            let w = c
                .iter()
                .map(|&s| self.half[kids[s] as usize][0])
                .fold(0.0, f64::max);
            let total: f64 = c
                .iter()
                .map(|&s| self.half[kids[s] as usize][1] * 2.0)
                .sum::<f64>()
                + self.sp.row_gap * (c.len().saturating_sub(1)) as f64;
            widest_y = widest_y.max(total / 2.0);
            let mut y = total / 2.0;
            for &s in c {
                let h = self.half[kids[s] as usize][1];
                // First in the column at the top (largest y).
                at.insert(kids[s], [x + w, y - h]);
                y -= 2.0 * h + self.sp.row_gap;
            }
            x += 2.0 * w + self.sp.column_gap;
        }
        let width = (x - self.sp.column_gap).max(0.0);
        for v in at.values_mut() {
            v[0] -= width / 2.0;
        }
        ([width / 2.0, widest_y], at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{End, Link, Node};

    fn node(key: &str, parent: Option<u32>) -> Node {
        Node {
            key: key.into(),
            title: key.into(),
            subtitle: String::new(),
            suite: String::new(),
            parent,
            badge: None,
            ports: vec![],
            facts: vec![],
            axes: vec![],
            open: None,
            closed: false,
        }
    }

    fn link(key: &str, ends: &[u32], directed: bool) -> Link {
        Link {
            key: key.into(),
            kind: "feeds".into(),
            word: "feeds".into(),
            ends: ends
                .iter()
                .enumerate()
                .map(|(i, &n)| End {
                    role: if i == 0 { "from".into() } else { format!("to{i}") },
                    node: Some(n),
                    key: String::new(),
                    port: None,
                })
                .collect(),
            directed,
        }
    }

    /// Two pods: loads (w, l -> M) and check (M -> fb -> ok), plus a
    /// three-ended code cell hub (fb, table, ok).
    fn page() -> GraphModel {
        let nodes = vec![
            node("pod.check", None), // 0
            node("pod.loads", None), // 1
            node("fb", Some(0)),     // 2
            node("ok", Some(0)),     // 3
            node("l", Some(1)),      // 4
            node("m", Some(1)),      // 5
            node("w", Some(1)),      // 6
            node("table", None),     // 7
        ];
        let links = vec![
            link("w-m", &[6, 5], true),
            link("l-m", &[4, 5], true),
            link("m-fb", &[5, 2], true),
            link("fb-ok", &[2, 3], true),
            link("cell", &[2, 7, 3], false),
        ];
        GraphModel {
            nodes,
            links,
            ..Default::default()
        }
    }

    fn inside(outer: &Place, inner: &Place) -> bool {
        (0..2).all(|k| {
            inner.at[k] - inner.half[k] >= outer.at[k] - outer.half[k] - 1e-6
                && inner.at[k] + inner.half[k] <= outer.at[k] + outer.half[k] + 1e-6
        })
    }

    #[test]
    fn nesting_is_height_and_children_sit_inside_their_container() {
        let m = page();
        let l = lay_out(&m, &Hints::default());
        let p = &l.nodes;
        assert!(p[0].plate && p[1].plate && !p[2].plate);
        // One level up.
        assert!(p[2].at[2] > p[0].at[2] + 300.0);
        assert_eq!(p[4].at[2], p[2].at[2]);
        for (kid, parent) in [(2, 0), (3, 0), (4, 1), (5, 1), (6, 1)] {
            assert!(inside(&p[parent], &p[kid]), "{kid} in {parent}");
        }
        // Containers do not overlap.
        let (a, b) = (&p[0], &p[1]);
        let apart = (0..2).any(|k| (a.at[k] - b.at[k]).abs() >= a.half[k] + b.half[k]);
        assert!(apart);
    }

    #[test]
    fn flow_runs_left_to_right_inside_and_across_containers() {
        let m = page();
        let l = lay_out(&m, &Hints::default());
        let x = |i: usize| l.nodes[i].at[0];
        assert!(x(6) < x(5) && x(4) < x(5), "w and l left of M");
        assert!(x(2) < x(3), "fb left of ok");
        // M feeds fb across pods, so the loads pod is left of the check pod.
        assert!(x(1) < x(0));
        // w and l are one column, so they share x.
        assert_eq!(x(4), x(6));
    }

    #[test]
    fn a_many_ended_link_gets_a_hub_above_its_ends() {
        let m = page();
        let l = lay_out(&m, &Hints::default());
        assert!(l.hubs[..4].iter().all(Option::is_none));
        let h = l.hubs[4].expect("hub");
        for e in [2, 7, 3] {
            assert!(h[2] > l.nodes[e].at[2] + l.nodes[e].half[2]);
        }
    }

    #[test]
    fn same_graph_same_layout_and_edits_stay_local() {
        let m = page();
        let a = lay_out(&m, &Hints::default());
        assert_eq!(a, lay_out(&m, &Hints::default()));
        // A new value inside the check pod: the loads pod's insides keep
        // their places relative to their pod.
        let mut m2 = page();
        m2.nodes.push(node("note", Some(0)));
        m2.links.push(link("ok-note", &[3, 8], true));
        let b = lay_out(&m2, &Hints::default());
        for i in [4, 5, 6] {
            let ra = [a.nodes[i].at[0] - a.nodes[1].at[0], a.nodes[i].at[1] - a.nodes[1].at[1]];
            let rb = [b.nodes[i].at[0] - b.nodes[1].at[0], b.nodes[i].at[1] - b.nodes[1].at[1]];
            assert_eq!(ra, rb, "node {i}");
        }
    }

    #[test]
    fn a_pin_wins_and_carries_what_it_holds() {
        let m = page();
        let free = lay_out(&m, &Hints::default());
        let mut h = Hints::default();
        h.pins.insert("pod.loads".into(), [0.0, 9000.0, 0.0]);
        let pinned = lay_out(&m, &h);
        assert_eq!(pinned.nodes[1].at, [0.0, 9000.0, 0.0]);
        let d = |l: &Layout, i: usize| [l.nodes[i].at[0] - l.nodes[1].at[0], l.nodes[i].at[1] - l.nodes[1].at[1]];
        assert_eq!(d(&free, 5), d(&pinned, 5));
        // Others stay put.
        assert_eq!(free.nodes[0].at, pinned.nodes[0].at);
    }

    #[test]
    fn a_folded_container_is_a_card_and_takes_its_childrens_links() {
        let m = page();
        let mut h = Hints::default();
        h.folded.insert("pod.loads".into());
        let l = lay_out(&m, &h);
        assert!(!l.nodes[1].plate);
        assert!(!l.nodes[5].shown);
        assert_eq!(l.end_at(&m, Some(5)), Some(1));
        assert_eq!(l.end_at(&m, Some(2)), Some(2));
    }

    #[test]
    fn five_thousand_nodes_lay_out_quickly() {
        // 50 pods of 100 values, each value fed by two before it, and
        // links across pods: the plan's scale.
        let mut nodes = Vec::new();
        let mut links = Vec::new();
        for p in 0..50u32 {
            nodes.push(node(&format!("pod{p:02}"), None));
        }
        for p in 0..50u32 {
            for v in 0..99u32 {
                nodes.push(node(&format!("p{p:02}v{v:02}"), Some(p)));
            }
        }
        let at = |p: u32, v: u32| 50 + p * 99 + v;
        for p in 0..50u32 {
            for v in 2..99u32 {
                links.push(link("", &[at(p, v - 1), at(p, v)], true));
                links.push(link("", &[at(p, v - 2), at(p, v)], true));
            }
            if p > 0 {
                for v in 0..40u32 {
                    links.push(link("", &[at(p - 1, 98 - v), at(p, v)], true));
                }
            }
        }
        let m = GraphModel { nodes, links, ..Default::default() };
        let t = std::time::Instant::now();
        let l = lay_out(&m, &Hints::default());
        let took = t.elapsed();
        assert_eq!(l.nodes.len(), 50 + 50 * 99);
        assert!(took.as_millis() < 2000, "{took:?}");
    }

    #[test]
    fn a_cycle_still_lays_out() {
        let mut m = page();
        m.links.push(link("ok-fb", &[3, 2], true));
        let l = lay_out(&m, &Hints::default());
        assert!(l.nodes.iter().all(|p| p.at.iter().all(|v| v.is_finite())));
    }
}
