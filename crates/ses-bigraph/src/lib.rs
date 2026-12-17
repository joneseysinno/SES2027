//! Bigraphs as plain data (ADR 0102).
//!
//! A bigraph has two halves over the same nodes:
//!
//! * the **place graph**: what is inside what. Each node has at most one
//!   parent; nodes with none are roots (regions). Nesting is open-ended.
//! * the **link graph**: what is joined to what. A [`Link`] is a
//!   hyperedge over any number of points (a node and the port it uses).
//!   A link has a `kind` and may carry a `payload` id, so it can stand for
//!   something with a record of its own (a reified hyperedge). A link with
//!   an outer `name` is **open**: it reaches outside this bigraph, where a
//!   larger one (or the world) binds it. A link without one is closed.
//!
//! Each node has a **control** (what sort of node it is, a word the
//! caller chooses), a **sort** (a finer type the caller matches on, such
//! as a kind), a label and fields. A **pattern** node stands for a row of
//! alike nodes (`count`, read from a field) laid out when needed; one
//! member can be **split out** into a node of its own, and the rest stay
//! the pattern.
//!
//! A [`Rule`] is a reaction rule: a **redex** (nodes of given controls and
//! sorts joined by a link of a given kind) and a **reactum** (a node added
//! that holds that link). [`Rule::matches`] finds where it fits, taking an
//! `is_a` test for sorts so a rule for a general sort fits a specific one;
//! [`Rule::apply`] rewrites. This crate knows no domain: controls, sorts
//! and kinds are the caller's words.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// One node.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// The caller's id for it (a graph node, an item's name).
    pub id: String,
    /// What sort of node it is.
    pub control: String,
    /// A finer type to match on (a kind); may be empty.
    #[serde(default)]
    pub sort: String,
    pub label: String,
    /// Named values (a rule's text, a size), in order of name.
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// The node it sits inside (place graph); `None` for a root.
    #[serde(default)]
    pub parent: Option<usize>,
}

impl Node {
    pub fn new(
        id: impl Into<String>,
        control: impl Into<String>,
        label: impl Into<String>,
    ) -> Self {
        Node {
            id: id.into(),
            control: control.into(),
            label: label.into(),
            ..Default::default()
        }
    }

    pub fn sort(mut self, sort: impl Into<String>) -> Self {
        self.sort = sort.into();
        self
    }

    pub fn field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.insert(name.into(), value.into());
        self
    }

    pub fn is_pattern(&self) -> bool {
        self.control == PATTERN
    }
}

/// The control of a pattern node.
pub const PATTERN: &str = "pattern";
/// The control of a member split out of a pattern.
pub const MEMBER: &str = "member";
/// The field a pattern's member count is read from.
pub const COUNT: &str = "count";
/// The field naming which member a split-out node was.
pub const INDEX: &str = "index";

/// Where a link touches a node.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Point {
    pub node: usize,
    /// Which of the node's ports (a role, a port's name); may be empty.
    #[serde(default)]
    pub port: String,
}

/// A hyperedge of the link graph.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub kind: String,
    /// A record of its own, when the link stands for a thing (reified).
    #[serde(default)]
    pub payload: Option<String>,
    /// Its outer name when open; `None` when closed.
    #[serde(default)]
    pub name: Option<String>,
    pub points: Vec<Point>,
}

impl Link {
    pub fn new(kind: impl Into<String>) -> Self {
        Link {
            kind: kind.into(),
            ..Default::default()
        }
    }

    pub fn open(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn payload(mut self, id: impl Into<String>) -> Self {
        self.payload = Some(id.into());
        self
    }

    pub fn at(mut self, node: usize, port: impl Into<String>) -> Self {
        self.points.push(Point {
            node,
            port: port.into(),
        });
        self
    }

    pub fn is_open(&self) -> bool {
        self.name.is_some()
    }

    /// The nodes it touches, each once, in order.
    pub fn nodes(&self) -> Vec<usize> {
        let mut seen = BTreeSet::new();
        self.points
            .iter()
            .filter(|p| seen.insert(p.node))
            .map(|p| p.node)
            .collect()
    }
}

/// A place graph and a link graph over the same nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bigraph {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
}

impl Bigraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `node` inside `parent`; answers its index.
    pub fn add(&mut self, mut node: Node, parent: Option<usize>) -> usize {
        node.parent = parent;
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    pub fn link(&mut self, link: Link) -> usize {
        self.links.push(link);
        self.links.len() - 1
    }

    /// The node with caller id `id`.
    pub fn find(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    pub fn roots(&self) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|i| self.nodes[*i].parent.is_none())
            .collect()
    }

    pub fn children(&self, of: usize) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|i| self.nodes[*i].parent == Some(of))
            .collect()
    }

    /// How deep `i` sits (a root is 0).
    pub fn depth(&self, i: usize) -> usize {
        let mut d = 0;
        let mut at = self.nodes[i].parent;
        while let Some(p) = at {
            d += 1;
            at = self.nodes[p].parent;
            if d > self.nodes.len() {
                break;
            }
        }
        d
    }

    /// Whether `inner` sits inside `outer` (at any depth).
    pub fn inside(&self, inner: usize, outer: usize) -> bool {
        let mut at = self.nodes[inner].parent;
        let mut steps = 0;
        while let Some(p) = at {
            if p == outer {
                return true;
            }
            at = self.nodes[p].parent;
            steps += 1;
            if steps > self.nodes.len() {
                return false;
            }
        }
        false
    }

    /// The links touching `i`.
    pub fn links_at(&self, i: usize) -> Vec<usize> {
        (0..self.links.len())
            .filter(|l| self.links[*l].points.iter().any(|p| p.node == i))
            .collect()
    }

    /// The open names, each once, in order of name: the bigraph's outer
    /// interface.
    pub fn open_names(&self) -> Vec<String> {
        let set: BTreeSet<String> = self.links.iter().filter_map(|l| l.name.clone()).collect();
        set.into_iter().collect()
    }

    /// Refuses a parent out of range or a circle in the place graph, and
    /// a link point out of range.
    pub fn check(&self) -> Result<(), String> {
        let n = self.nodes.len();
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(p) = node.parent {
                if p >= n {
                    return Err(format!("{} sits inside a node that is not there", node.id));
                }
                if p == i || self.inside(p, i) {
                    return Err(format!("{} sits inside itself", node.id));
                }
            }
        }
        for l in &self.links {
            if let Some(p) = l.points.iter().find(|p| p.node >= n) {
                return Err(format!(
                    "a {} link touches node {} that is not there",
                    l.kind, p.node
                ));
            }
        }
        Ok(())
    }

    /// Split member `index` out of pattern `pattern` into a node of its
    /// own, inside the pattern's parent, with `fields` over the pattern's.
    /// The pattern keeps standing for the rest. Splitting the same member
    /// again answers the node already split. Refuses a node that is not a
    /// pattern or an index past its count.
    pub fn split(
        &mut self,
        pattern: usize,
        index: usize,
        fields: BTreeMap<String, String>,
    ) -> Result<usize, String> {
        let p = self
            .nodes
            .get(pattern)
            .ok_or_else(|| "no such node".to_string())?
            .clone();
        if !p.is_pattern() {
            return Err(format!("{} is not a pattern", p.id));
        }
        let count: usize = p
            .fields
            .get(COUNT)
            .and_then(|c| c.parse().ok())
            .unwrap_or(usize::MAX);
        if index >= count {
            return Err(format!("{} has {count} members", p.label));
        }
        let id = format!("{}#{index}", p.id);
        if let Some(i) = self.find(&id) {
            self.nodes[i].fields.extend(fields);
            return Ok(i);
        }
        let mut node =
            Node::new(id, MEMBER, format!("{} {}", p.label, index + 1)).sort(p.sort.clone());
        node.fields = p.fields.clone();
        node.fields.remove(COUNT);
        node.fields.insert(INDEX.into(), index.to_string());
        node.fields.extend(fields);
        let i = self.add(node, p.parent);
        // The member keeps the pattern's links.
        for l in &mut self.links {
            let at: Vec<Point> = l
                .points
                .iter()
                .filter(|x| x.node == pattern)
                .cloned()
                .collect();
            for x in at {
                l.points.push(Point {
                    node: i,
                    port: x.port,
                });
            }
        }
        // And says which pattern it was split from.
        self.link(
            Link::new("split.from")
                .at(i, "member")
                .at(pattern, "pattern"),
        );
        Ok(i)
    }

    /// The members split out of pattern `pattern`, by index.
    pub fn split_members(&self, pattern: usize) -> BTreeMap<usize, usize> {
        let mut out = BTreeMap::new();
        for l in &self.links {
            if l.kind == "split.from"
                && let [m, p] = l.points.as_slice()
                && p.node == pattern
                && let Some(k) = self.nodes[m.node]
                    .fields
                    .get(INDEX)
                    .and_then(|k| k.parse().ok())
            {
                out.insert(k, m.node);
            }
        }
        out
    }
}

/// One end of a rule's redex: a node of this control whose sort is (or
/// descends from) `sort`, touching the redex link at the port it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    /// The name the reactum gives this end (a role).
    pub role: String,
    pub control: String,
    pub sort: String,
}

/// A reaction rule: where `ends` meet by a link of kind `link`, add a
/// node (`adds`) that holds a link of kind `holds` to each end, by role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// The caller's id for the rule (what it adds is made from it).
    pub id: String,
    pub link: String,
    pub ends: Vec<End>,
    pub adds: Node,
    pub holds: String,
}

/// Where a rule fits: the redex link and the node each end took, in the
/// order of the rule's ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub link: usize,
    pub ends: Vec<usize>,
}

impl Rule {
    /// Every place this rule fits in `g`: each link of the rule's kind
    /// touching exactly as many nodes as it has ends, in each order of
    /// those nodes where every node has the end's control and a sort that
    /// `is_a` the end's sort. Orders are tried as the link lists them,
    /// then the others.
    pub fn matches(&self, g: &Bigraph, is_a: &dyn Fn(&str, &str) -> bool) -> Vec<Match> {
        let mut out = Vec::new();
        for (li, l) in g.links.iter().enumerate() {
            if l.kind != self.link {
                continue;
            }
            let nodes = l.nodes();
            if nodes.len() != self.ends.len() {
                continue;
            }
            for order in orders(&nodes) {
                let fits = order.iter().zip(&self.ends).all(|(n, e)| {
                    let node = &g.nodes[*n];
                    node.control == e.control && is_a(&node.sort, &e.sort)
                });
                if fits {
                    out.push(Match {
                        link: li,
                        ends: order,
                    });
                    break;
                }
            }
        }
        out
    }

    /// Add the rule's node where `m` fits, inside the first end's parent,
    /// holding a link to each end by role. Answers the new node.
    pub fn apply(&self, g: &mut Bigraph, m: &Match) -> usize {
        let parent = m.ends.first().and_then(|e| g.nodes[*e].parent);
        let i = g.add(self.adds.clone(), parent);
        let mut l = Link::new(self.holds.clone()).at(i, "");
        for (n, e) in m.ends.iter().zip(&self.ends) {
            l = l.at(*n, e.role.clone());
        }
        g.link(l);
        i
    }
}

/// Each order of `items` (few: the ends of a rule), the given one first.
fn orders(items: &[usize]) -> Vec<Vec<usize>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let first = rest.remove(i);
        for mut tail in orders(&rest) {
            tail.insert(0, first);
            out.push(tail);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eq(a: &str, b: &str) -> bool {
        a == b || b == "any"
    }

    #[test]
    fn places_nest_and_circles_are_refused() {
        let mut g = Bigraph::new();
        let a = g.add(Node::new("a", "box", "A"), None);
        let b = g.add(Node::new("b", "box", "B"), Some(a));
        let c = g.add(Node::new("c", "box", "C"), Some(b));
        assert_eq!(g.roots(), vec![a]);
        assert_eq!(g.children(a), vec![b]);
        assert_eq!(g.depth(c), 2);
        assert!(g.inside(c, a));
        g.check().unwrap();
        g.nodes[a].parent = Some(c);
        assert!(g.check().is_err());
    }

    #[test]
    fn open_names_are_the_outer_interface() {
        let mut g = Bigraph::new();
        let a = g.add(Node::new("a", "box", "A"), None);
        g.link(Link::new("is").open("sort:x").at(a, "kind"));
        g.link(Link::new("reads").at(a, "").payload("f1"));
        assert_eq!(g.open_names(), vec!["sort:x".to_string()]);
        assert_eq!(g.links_at(a).len(), 2);
    }

    #[test]
    fn a_member_split_from_a_pattern_is_its_own_node_and_keeps_its_links() {
        let mut g = Bigraph::new();
        let host = g.add(Node::new("h", "box", "Host"), None);
        let row = g.add(
            Node::new("row", PATTERN, "Row")
                .sort("piece")
                .field(COUNT, "5")
                .field("size", "small"),
            Some(host),
        );
        g.link(Link::new("is").open("sort:piece").at(row, "kind"));
        let one = g
            .split(row, 2, [("size".to_string(), "big".to_string())].into())
            .unwrap();
        assert_eq!(g.nodes[one].fields["size"], "big");
        assert_eq!(g.nodes[one].parent, Some(host));
        assert_eq!(g.split_members(row), [(2, one)].into());
        assert!(
            g.links[0].nodes().contains(&one),
            "the member keeps the pattern's links"
        );
        assert_eq!(g.split(row, 2, BTreeMap::new()).unwrap(), one, "split once");
        assert!(g.split(row, 5, BTreeMap::new()).is_err());
        assert!(g.split(host, 0, BTreeMap::new()).is_err());
    }

    #[test]
    fn a_rule_fits_either_way_round_and_adds_a_node_holding_both_ends() {
        let mut g = Bigraph::new();
        let a = g.add(Node::new("pa", "port", "A top").sort("flat"), None);
        let b = g.add(Node::new("pb", "port", "B edge").sort("edge"), None);
        let meet = g.link(Link::new("meets").at(b, "").at(a, ""));
        let rule = Rule {
            id: "r1".into(),
            link: "meets".into(),
            ends: vec![
                End {
                    role: "lower".into(),
                    control: "port".into(),
                    sort: "flat".into(),
                },
                End {
                    role: "upper".into(),
                    control: "port".into(),
                    sort: "edge".into(),
                },
            ],
            adds: Node::new("r1", "joint", "R1"),
            holds: "joins".into(),
        };
        let ms = rule.matches(&g, &eq);
        assert_eq!(
            ms,
            vec![Match {
                link: meet,
                ends: vec![a, b]
            }]
        );
        let i = rule.apply(&mut g, &ms[0]);
        let held = g.links.last().unwrap();
        assert_eq!(held.kind, "joins");
        assert_eq!(held.points[0].node, i);
        assert_eq!(
            (held.points[1].node, held.points[1].port.as_str()),
            (a, "lower")
        );
        // A general rule fits through is_a; a wrong sort does not.
        let general = Rule {
            ends: vec![
                End {
                    sort: "any".into(),
                    ..rule.ends[0].clone()
                },
                End {
                    sort: "any".into(),
                    ..rule.ends[1].clone()
                },
            ],
            ..rule.clone()
        };
        assert_eq!(general.matches(&g, &eq).len(), 1);
        let wrong = Rule {
            ends: vec![
                End {
                    sort: "round".into(),
                    ..rule.ends[0].clone()
                },
                rule.ends[1].clone(),
            ],
            ..rule
        };
        assert!(wrong.matches(&g, &eq).is_empty());
    }
}
