//! Getting around a graph (stage 4, ADR 0114): what is one step from a
//! node, everything a result depends on or feeds, the shortest way between
//! two nodes, finding a node by name, and the trail of where you have been.
//!
//! Pure graph questions over a [`GraphModel`], no positions: the editor
//! asks these and then flies the camera.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::model::GraphModel;

/// One step along a link from the node you stand on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// The link, as a model index.
    pub link: u32,
    /// Where the step lands.
    pub to: u32,
    /// The link's word read from this side ("feeds", "made by", ...).
    pub word: String,
    /// The link leaves the node you stand on (you are its "from" end).
    /// Undirected links are always `out`.
    pub out: bool,
    /// The link has more than two ends: this step goes through its hub.
    pub hub: bool,
    /// The link has a direction (depends-on questions follow only these).
    pub directed: bool,
}

/// Neighbours of every node, worked out once per model.
#[derive(Clone, Debug, Default)]
pub struct Travel {
    steps: Vec<Vec<Step>>,
}

impl Travel {
    pub fn new(m: &GraphModel) -> Travel {
        let mut steps: Vec<Vec<Step>> = vec![Vec::new(); m.nodes.len()];
        let word_of = |kind: &str, out: bool| -> String {
            match m.words.iter().find(|w| w.kind == kind) {
                Some(w) if out => w.label.clone(),
                Some(w) => format!("{} (from)", w.label),
                None if out => kind.to_string(),
                None => format!("{kind} (from)"),
            }
        };
        for (li, l) in m.links.iter().enumerate() {
            let ends: Vec<u32> = l.ends.iter().filter_map(|e| e.node).collect();
            let hub = l.ends.len() > 2;
            for (a_i, &a) in ends.iter().enumerate() {
                for (b_i, &b) in ends.iter().enumerate() {
                    if a_i == b_i || a == b {
                        continue;
                    }
                    // Directed: the first end is "from"; between two "to"
                    // ends of one hub, the step is sideways (not out).
                    let out = !l.directed || a_i == 0;
                    if l.directed && a_i != 0 && b_i != 0 {
                        // Siblings of one hub: still one step, read as the
                        // link's own word.
                        steps[a as usize].push(Step {
                            link: li as u32,
                            to: b,
                            word: l.word.clone(),
                            out: false,
                            hub,
                            directed: false,
                        });
                        continue;
                    }
                    let word = if l.word.is_empty() || !out {
                        word_of(&l.kind, out)
                    } else {
                        l.word.clone()
                    };
                    steps[a as usize].push(Step {
                        link: li as u32,
                        to: b,
                        word,
                        out,
                        hub,
                        directed: l.directed,
                    });
                }
            }
        }
        for s in &mut steps {
            s.sort_by(|x, y| {
                (!x.out, &x.word, x.to, x.link).cmp(&(!y.out, &y.word, y.to, y.link))
            });
            s.dedup();
        }
        Travel { steps }
    }

    /// Every step from `i`, links leaving first, then by word.
    pub fn steps(&self, i: u32) -> &[Step] {
        self.steps.get(i as usize).map_or(&[], |v| v.as_slice())
    }

    /// Everything `i` depends on: follow directed links backwards, as far
    /// as they go. Not `i` itself.
    pub fn upstream(&self, i: u32) -> BTreeSet<u32> {
        self.reach(i, false)
    }

    /// Everything that depends on `i`.
    pub fn downstream(&self, i: u32) -> BTreeSet<u32> {
        self.reach(i, true)
    }

    fn reach(&self, i: u32, forward: bool) -> BTreeSet<u32> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![i];
        while let Some(n) = stack.pop() {
            for s in self.steps(n) {
                // Directed only: out means n -> to, else to -> n. Hub
                // siblings are not directed steps.
                let along = s.directed && if forward { s.out } else { !s.out };
                if along && seen.insert(s.to) {
                    stack.push(s.to);
                }
            }
        }
        seen.remove(&i);
        seen
    }

    /// The links (as model indices) that join the nodes of `set` to each
    /// other.
    pub fn links_within(&self, set: &BTreeSet<u32>) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        for &n in set {
            for s in self.steps(n) {
                if set.contains(&s.to) {
                    out.insert(s.link);
                }
            }
        }
        out
    }

    /// The shortest way from `a` to `b`, any direction: the nodes on it,
    /// `a` first, and the link of each step. None when they do not meet.
    pub fn path(&self, a: u32, b: u32) -> Option<(Vec<u32>, Vec<u32>)> {
        if a == b {
            return Some((vec![a], vec![]));
        }
        let mut came: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
        let mut q = VecDeque::from([a]);
        while let Some(n) = q.pop_front() {
            for s in self.steps(n) {
                if s.to == a || came.contains_key(&s.to) {
                    continue;
                }
                came.insert(s.to, (n, s.link));
                if s.to == b {
                    let mut nodes = vec![b];
                    let mut links = vec![];
                    let mut at = b;
                    while at != a {
                        let (p, l) = came[&at];
                        nodes.push(p);
                        links.push(l);
                        at = p;
                    }
                    nodes.reverse();
                    links.reverse();
                    return Some((nodes, links));
                }
                q.push_back(s.to);
            }
        }
        None
    }
}

/// Nodes whose title or subtitle holds every word of `q` (any case), best
/// first: title starts with it, then title holds it, then subtitle.
pub fn search(m: &GraphModel, q: &str) -> Vec<u32> {
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(u8, usize, u32)> = m
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            let t = n.title.to_lowercase();
            let s = n.subtitle.to_lowercase();
            if !words.iter().all(|w| t.contains(w) || s.contains(w)) {
                return None;
            }
            let rank = if t.starts_with(&words[0]) {
                0
            } else if words.iter().all(|w| t.contains(w)) {
                1
            } else {
                2
            };
            Some((rank, t.len(), i as u32))
        })
        .collect();
    hits.sort();
    hits.into_iter().map(|h| h.2).collect()
}

/// Where you have been, like a browser's history: Back and Forward, and a
/// new step from the middle drops what was ahead.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trail {
    pub stops: Vec<u32>,
    /// Index of where you stand in `stops`.
    pub at: usize,
}

impl Trail {
    pub fn here(&self) -> Option<u32> {
        self.stops.get(self.at).copied()
    }

    pub fn go(&mut self, i: u32) {
        if self.here() == Some(i) {
            return;
        }
        if !self.stops.is_empty() {
            self.stops.truncate(self.at + 1);
        }
        self.stops.push(i);
        self.at = self.stops.len() - 1;
    }

    pub fn back(&mut self) -> Option<u32> {
        if self.at == 0 {
            return None;
        }
        self.at -= 1;
        self.here()
    }

    pub fn forward(&mut self) -> Option<u32> {
        if self.at + 1 >= self.stops.len() {
            return None;
        }
        self.at += 1;
        self.here()
    }

    /// Nodes gone (a new model): drop stops that no longer exist.
    pub fn keep(&mut self, n: usize) {
        let here = self.here();
        self.stops.retain(|&s| (s as usize) < n);
        self.at = here
            .and_then(|h| self.stops.iter().rposition(|&s| s == h))
            .unwrap_or(self.stops.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{End, Link, Node, Word};

    fn node(key: &str) -> Node {
        Node {
            key: key.into(),
            title: key.into(),
            subtitle: format!("about {key}"),
            suite: String::new(),
            parent: None,
            badge: None,
            ports: vec![],
            facts: vec![],
            axes: vec![],
            open: None,
            closed: false,
        }
    }

    fn link(kind: &str, ends: &[u32], directed: bool) -> Link {
        Link {
            key: String::new(),
            kind: kind.into(),
            word: kind.into(),
            ends: ends
                .iter()
                .map(|&n| End {
                    role: String::new(),
                    node: Some(n),
                    key: String::new(),
                    port: None,
                })
                .collect(),
            directed,
        }
    }

    /// w -> M <- L ; M -> fb -> ok ; code cell hub (fb, table, ok); x alone.
    fn g() -> GraphModel {
        GraphModel {
            nodes: ["w", "L", "M", "fb", "ok", "table", "x"].map(node).to_vec(),
            links: vec![
                link("feeds", &[0, 2], true),
                link("feeds", &[1, 2], true),
                link("feeds", &[2, 3], true),
                link("feeds", &[3, 4], true),
                link("code.cell", &[3, 5, 4], false),
            ],
            words: vec![Word {
                kind: "feeds".into(),
                label: "feeds".into(),
                from_role: "from".into(),
                to_role: "to".into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn steps_read_both_ways_and_through_hubs() {
        let t = Travel::new(&g());
        let m_steps = t.steps(2);
        assert_eq!(m_steps.len(), 3);
        assert!(m_steps[0].out && m_steps[0].to == 3, "leaving first");
        assert!(m_steps[1..].iter().all(|s| !s.out && s.word == "feeds (from)"));
        let fb: Vec<u32> = t.steps(3).iter().filter(|s| s.hub).map(|s| s.to).collect();
        assert_eq!(fb, vec![4, 5]);
        assert!(t.steps(6).is_empty());
    }

    #[test]
    fn upstream_and_downstream_follow_direction_only() {
        let t = Travel::new(&g());
        assert_eq!(t.upstream(4), BTreeSet::from([0, 1, 2, 3]));
        assert_eq!(t.downstream(0), BTreeSet::from([2, 3, 4]));
        // The undirected cell does not count as depending.
        assert!(!t.upstream(4).contains(&5));
        let within = t.links_within(&BTreeSet::from([0, 2, 3]));
        assert_eq!(within, BTreeSet::from([0, 2]));
    }

    #[test]
    fn path_is_shortest_any_direction() {
        let t = Travel::new(&g());
        let (nodes, links) = t.path(0, 5).unwrap();
        assert_eq!(nodes, vec![0, 2, 3, 5]);
        assert_eq!(links, vec![0, 2, 4]);
        assert!(t.path(0, 6).is_none());
        assert_eq!(t.path(1, 1), Some((vec![1], vec![])));
    }

    #[test]
    fn search_ranks_title_starts_first() {
        let m = g();
        assert_eq!(search(&m, "ok"), vec![4]);
        assert_eq!(search(&m, "about f"), vec![3]);
        assert_eq!(search(&m, "  "), Vec::<u32>::new());
    }

    #[test]
    fn trail_goes_back_and_forward_and_forgets_ahead() {
        let mut tr = Trail::default();
        for i in [1, 2, 3] {
            tr.go(i);
        }
        assert_eq!(tr.back(), Some(2));
        assert_eq!(tr.back(), Some(1));
        assert_eq!(tr.back(), None);
        assert_eq!(tr.forward(), Some(2));
        tr.go(7);
        assert_eq!(tr.stops, vec![1, 2, 7]);
        assert_eq!(tr.forward(), None);
        tr.go(7);
        assert_eq!(tr.stops.len(), 3);
        tr.keep(5);
        assert_eq!(tr.stops, vec![1, 2]);
        assert_eq!(tr.here(), Some(2));
    }
}
