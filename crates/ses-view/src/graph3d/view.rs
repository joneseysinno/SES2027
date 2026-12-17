//! Nesting as zoom (stage 5, ADR 0115): what the editor shows this frame.
//!
//! * **Fold far, open near.** A container too small on screen to read
//!   draws as one solid block that says how much is inside; fly close and
//!   it opens. Folding here never moves anything (the layout is the open
//!   one), so zooming does not shuffle the picture. Thresholds differ for
//!   folding and opening, so a container at the edge does not flicker.
//! * **Bundles with counts.** Links are drawn between what is shown, so
//!   every link into a folded container lands on it; links that land on
//!   the same two shown things become one bundle, as wide as its count
//!   says, with the count printed on it.
//! * **Gates.** A link that leaves an open container leaves through its
//!   side (its right side going out, its left side coming in), so links
//!   between two pods run together between them instead of crossing the
//!   whole page one by one.

use std::collections::{BTreeMap, BTreeSet};

use ses_graph3d::{GraphModel, Layout};

/// How a shown node is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Card,
    /// An open container: a plate under what it holds.
    Plate,
    /// A container too far to read: one block, `inside` nodes in it.
    Folded { inside: usize },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub node: u32,
    pub at: [f64; 3],
    pub half: [f64; 3],
    pub look: Look,
}

/// One drawn link, or a bundle of links between the same two shown nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Wire {
    /// Shown ends (`a` is the "from" end of a directed link).
    pub a: u32,
    pub b: u32,
    /// The model links in it.
    pub links: Vec<u32>,
    pub directed: bool,
    /// Where it leaves and enters open containers, mm.
    pub gates: [Option<[f64; 3]>; 2],
    pub word: String,
}

/// A link with more than two shown ends: a hub and its spokes.
#[derive(Clone, Debug, PartialEq)]
pub struct Hub {
    pub link: u32,
    pub at: [f64; 3],
    pub ends: Vec<u32>,
    pub word: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub shown: Vec<Shown>,
    /// Model node -> index in `shown`, when it is shown itself.
    pub slot: BTreeMap<u32, usize>,
    /// Model node -> the shown node standing for it (itself, or the
    /// folded container holding it).
    pub stands: Vec<Option<u32>>,
    pub wires: Vec<Wire>,
    pub hubs: Vec<Hub>,
    /// Containers folded by distance this frame.
    pub far: BTreeSet<u32>,
}

/// A container folds below this many CSS px across, and opens above
/// `OPEN_PX` (between the two it keeps what it was).
pub const FOLD_PX: f64 = 150.0;
pub const OPEN_PX: f64 = 210.0;

impl View {
    pub fn get(&self, node: u32) -> Option<&Shown> {
        self.slot.get(&node).map(|&s| &self.shown[s])
    }
}

/// Work out this frame's view. `px_across(at, half)` says how many CSS px
/// a box is across on screen; `keep_open` are nodes whose containers must
/// stay open (where you stand). `was` is last frame's far set.
pub fn view(
    m: &GraphModel,
    l: &Layout,
    level: f64,
    px_across: impl Fn([f64; 3], [f64; 3]) -> f64,
    keep_open: &[u32],
    was: &BTreeSet<u32>,
) -> View {
    let n = m.nodes.len();
    let kids = m.children();
    let mut pinned_open = BTreeSet::new();
    for &k in keep_open {
        if (k as usize) < n {
            pinned_open.extend(m.chain(k).into_iter().skip(1));
        }
    }
    // Top down: parents come before children in the model.
    let mut far = BTreeSet::new();
    let mut stands: Vec<Option<u32>> = vec![None; n];
    let mut shown = Vec::new();
    let mut slot = BTreeMap::new();
    for i in 0..n as u32 {
        let p = &l.nodes[i as usize];
        let parent = m.nodes[i as usize].parent;
        // Hidden by a fold (layout's own fold, or a far one above).
        if let Some(pa) = parent {
            match stands[pa as usize] {
                Some(s) if s != pa => {
                    stands[i as usize] = Some(s);
                    continue;
                }
                None => continue,
                _ => {}
            }
            if !l.nodes[pa as usize].shown || far.contains(&pa) || !l.nodes[pa as usize].plate {
                stands[i as usize] = stands[pa as usize];
                continue;
            }
        }
        if !p.shown {
            continue;
        }
        stands[i as usize] = Some(i);
        let look = if p.plate {
            let across = px_across(p.at, p.half);
            let fold = if pinned_open.contains(&i) {
                false
            } else if was.contains(&i) {
                across < OPEN_PX
            } else {
                across < FOLD_PX
            };
            if fold {
                far.insert(i);
                Look::Folded { inside: count(&kids, i) }
            } else {
                Look::Plate
            }
        } else if !kids[i as usize].is_empty() {
            // Folded by hand (the layout made it a card).
            Look::Folded { inside: count(&kids, i) }
        } else {
            Look::Card
        };
        let (at, half) = match look {
            // A folded block: the plate's footprint, a card tall, sitting
            // where its contents were.
            Look::Folded { .. } if p.plate => (
                [p.at[0], p.at[1], p.at[2] + level * 0.5],
                [p.half[0], p.half[1], level * 0.4],
            ),
            _ => (p.at, p.half),
        };
        slot.insert(i, shown.len());
        shown.push(Shown { node: i, at, half, look });
    }

    // Links between what is shown, bundled.
    let mut bundles: BTreeMap<(u32, u32, bool), Wire> = BTreeMap::new();
    let mut hubs = Vec::new();
    for (j, k) in m.links.iter().enumerate() {
        let ends: Vec<u32> = k
            .ends
            .iter()
            .filter_map(|e| e.node.and_then(|x| stands[x as usize]))
            .collect();
        let distinct: BTreeSet<u32> = ends.iter().copied().collect();
        if distinct.len() < 2 {
            continue;
        }
        if k.ends.len() > 2 && distinct.len() > 2 {
            let mut c = [0.0; 3];
            let mut top = f64::MIN;
            for &d in &distinct {
                let s = &shown[slot[&d]];
                for a in 0..3 {
                    c[a] += s.at[a];
                }
                top = top.max(s.at[2] + s.half[2]);
            }
            let cnt = distinct.len() as f64;
            hubs.push(Hub {
                link: j as u32,
                at: [c[0] / cnt, c[1] / cnt, top + level * 0.5],
                ends: distinct.into_iter().collect(),
                word: k.word.clone(),
            });
            continue;
        }
        let (a, b) = if k.directed {
            let a = ends[0];
            let Some(&b) = ends.iter().find(|&&x| x != a) else { continue };
            (a, b)
        } else {
            let mut it = distinct.iter();
            (*it.next().unwrap(), *it.next().unwrap())
        };
        let w = bundles.entry((a, b, k.directed)).or_insert_with(|| Wire {
            a,
            b,
            links: Vec::new(),
            directed: k.directed,
            gates: gates(m, &shown, &slot, a, b, level),
            word: k.word.clone(),
        });
        w.links.push(j as u32);
    }
    View {
        shown,
        slot,
        stands,
        wires: bundles.into_values().collect(),
        hubs,
        far,
    }
}

fn count(kids: &[Vec<u32>], i: u32) -> usize {
    let mut n = 0;
    let mut stack = kids[i as usize].clone();
    while let Some(k) = stack.pop() {
        n += 1;
        stack.extend(kids[k as usize].iter().copied());
    }
    n
}

/// Where a link from shown `a` to shown `b` leaves and enters open
/// containers: the outermost open container holding one end and not the
/// other, on its right side going out and its left side coming in.
fn gates(
    m: &GraphModel,
    shown: &[Shown],
    slot: &BTreeMap<u32, usize>,
    a: u32,
    b: u32,
    level: f64,
) -> [Option<[f64; 3]>; 2] {
    let ca = m.chain(a);
    let cb = m.chain(b);
    let shared: BTreeSet<u32> = ca.iter().copied().filter(|x| cb.contains(x)).collect();
    let exit = |chain: &[u32], end: u32, right: bool| -> Option<[f64; 3]> {
        // chain is node first, root last: the last one not shared.
        let outer = chain.iter().rev().find(|x| !shared.contains(x) && **x != end)?;
        let s = &shown[*slot.get(outer)?];
        let x = if right { s.at[0] + s.half[0] } else { s.at[0] - s.half[0] };
        Some([x, s.at[1], s.at[2] + level * 0.5])
    };
    [exit(&ca, a, true), exit(&cb, b, false)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_graph3d::{End, Hints, Link, Node, lay_out};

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

    fn link(ends: &[u32]) -> Link {
        Link {
            key: String::new(),
            kind: "feeds".into(),
            word: "feeds".into(),
            ends: ends
                .iter()
                .map(|&n| End { role: String::new(), node: Some(n), key: String::new(), port: None })
                .collect(),
            directed: true,
        }
    }

    /// Pod A (a1, a2, a3) feeds pod B (b1) three times.
    fn model() -> GraphModel {
        GraphModel {
            nodes: vec![
                node("A", None),
                node("B", None),
                node("a1", Some(0)),
                node("a2", Some(0)),
                node("a3", Some(0)),
                node("b1", Some(1)),
            ],
            links: vec![link(&[2, 5]), link(&[3, 5]), link(&[4, 5]), link(&[2, 3])],
            ..Default::default()
        }
    }

    #[test]
    fn near_everything_is_open_and_links_leave_through_gates() {
        let m = model();
        let l = lay_out(&m, &Hints::default());
        let v = view(&m, &l, 700.0, |_, _| 1000.0, &[], &BTreeSet::new());
        assert!(v.far.is_empty());
        assert_eq!(v.shown.len(), 6);
        assert_eq!(v.wires.len(), 4, "no bundling when every end is shown");
        let w = v.wires.iter().find(|w| w.a == 2 && w.b == 5).unwrap();
        let (ga, gb) = (w.gates[0].unwrap(), w.gates[1].unwrap());
        let (pa, pb) = (&l.nodes[0], &l.nodes[1]);
        assert_eq!(ga[0], pa.at[0] + pa.half[0], "leaves A on its right");
        assert_eq!(gb[0], pb.at[0] - pb.half[0], "enters B on its left");
        // Inside one pod: no gates.
        let w = v.wires.iter().find(|w| w.a == 2 && w.b == 3).unwrap();
        assert_eq!(w.gates, [None, None]);
    }

    #[test]
    fn far_containers_fold_into_one_block_and_links_bundle() {
        let m = model();
        let l = lay_out(&m, &Hints::default());
        let v = view(&m, &l, 700.0, |_, _| 80.0, &[], &BTreeSet::new());
        assert_eq!(v.far, BTreeSet::from([0, 1]));
        assert_eq!(v.shown.len(), 2);
        assert_eq!(v.get(0).unwrap().look, Look::Folded { inside: 3 });
        assert_eq!(v.stands[3], Some(0));
        assert_eq!(v.wires.len(), 1);
        assert_eq!(v.wires[0].links.len(), 3, "a1, a2, a3 -> b1 in one bundle; a1 -> a2 is inside A");
        // Nothing moved: the block sits over the plate.
        assert_eq!(v.get(0).unwrap().at[0], l.nodes[0].at[0]);
    }

    #[test]
    fn folding_waits_between_the_thresholds_and_where_you_stand_stays_open() {
        let m = model();
        let l = lay_out(&m, &Hints::default());
        let mid = (FOLD_PX + OPEN_PX) / 2.0;
        let open = view(&m, &l, 700.0, |_, _| mid, &[], &BTreeSet::new());
        assert!(open.far.is_empty(), "open stays open");
        let shut = view(&m, &l, 700.0, |_, _| mid, &[], &BTreeSet::from([0, 1]));
        assert_eq!(shut.far, BTreeSet::from([0, 1]), "folded stays folded");
        let here = view(&m, &l, 700.0, |_, _| 10.0, &[3], &BTreeSet::new());
        assert_eq!(here.far, BTreeSet::from([1]));
        assert!(here.get(3).is_some());
    }
}
