//! What the 3D window lists (ADR 0187): the model's things by level
//! (system, assembly, member), and which of them a click in the picture
//! means while a level is open. No drawing here, so it is tested here.

use std::collections::{BTreeSet, HashMap};

use ses_ports::SystemFunction;
use suite_draft::dto::DrawnThingDto;

use crate::commands::Tree;

/// The scene's nodes by key: what holds what, and what each is called.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Nest {
    at: HashMap<String, Inside>,
    /// The nodes in the scene's order.
    order: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
struct Inside {
    label: String,
    parent: Option<String>,
    facts: Vec<(String, String)>,
}

impl Nest {
    pub fn of(s: &ses_view::Scene) -> Nest {
        let mut at: HashMap<String, Inside> = s
            .nodes
            .iter()
            .map(|n| {
                let parent = n.parent.and_then(|p| s.nodes.get(p as usize)).map(|p| p.key.clone());
                (n.key.clone(), Inside { label: n.label.clone(), parent, facts: Vec::new() })
            })
            .collect();
        for a in &s.about {
            if let Some(i) = at.get_mut(&a.key) {
                i.facts = a.facts.clone();
            }
        }
        Nest { at, order: s.nodes.iter().map(|n| n.key.clone()).collect() }
    }

    pub fn label(&self, key: &str) -> Option<&str> {
        self.at.get(key).map(|i| i.label.as_str())
    }

    pub fn facts(&self, key: &str) -> &[(String, String)] {
        self.at.get(key).map(|i| i.facts.as_slice()).unwrap_or_default()
    }

    /// `key`, then what holds it, outwards.
    fn chain<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        std::iter::successors(Some(key), |k| self.at.get(*k)?.parent.as_deref())
    }

    /// What is straight inside `key`.
    pub fn inside(&self, key: &str) -> Vec<(&str, &str)> {
        self.order
            .iter()
            .filter_map(|k| {
                let i = self.at.get(k)?;
                (i.parent.as_deref() == Some(key)).then_some((k.as_str(), i.label.as_str()))
            })
            .collect()
    }
}

/// What a thing is, roof first and ground last: the order load comes down.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Role {
    Roof,
    Floor,
    Wall,
    Opening,
    Beam,
    Post,
    Footing,
    Detail,
    Other,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Roof => "Roofs",
            Role::Floor => "Floors",
            Role::Wall => "Walls",
            Role::Opening => "Doors and windows",
            Role::Beam => "Beams",
            Role::Post => "Columns",
            Role::Footing => "Footings",
            Role::Detail => "Details",
            Role::Other => "Other",
        }
    }

    /// The level of the tree it is listed in, beside its systems.
    pub fn level(self) -> Tree {
        match self {
            Role::Roof | Role::Floor | Role::Wall | Role::Detail => Tree::Assemblies,
            _ => Tree::Members,
        }
    }
}

pub fn role(t: &DrawnThingDto) -> Role {
    let proto = t.proto.as_deref().unwrap_or_default();
    let is = |w: &str| t.kind.split('/').any(|p| p == w);
    if proto.contains("roof") || is("roof") {
        Role::Roof
    } else if is("floor") || is("deck") {
        Role::Floor
    } else if is("wall") {
        Role::Wall
    } else if is("filler") || is("opening") {
        Role::Opening
    } else if is("beam") {
        Role::Beam
    } else if is("column") {
        Role::Post
    } else if is("footing") || is("stem-wall") {
        Role::Footing
    } else if is("connection") {
        Role::Detail
    } else {
        Role::Other
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub key: String,
    pub name: String,
    pub note: String,
    /// Something about it asks for a person.
    pub flag: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub name: String,
    /// The system it is, when it is one.
    pub system: Option<SystemFunction>,
    pub rows: Vec<Row>,
}

impl Group {
    pub fn keys(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.key.clone()).collect()
    }
}

fn row(t: &DrawnThingDto) -> Row {
    let unchecked = t.proposed.as_deref() == Some("unchecked");
    let again = t.verified.as_ref().is_some_and(|v| v.again.is_some());
    let note = if unchecked {
        "to check".to_string()
    } else if again {
        "look again".to_string()
    } else if let Some(size) = t.verified.as_ref().and_then(|v| v.sheets.first()?.size.clone()) {
        size
    } else if t.verified.is_some() {
        "verified".to_string()
    } else {
        crate::systems_panel::words(&t.systems)
    };
    Row { key: t.id.clone(), name: t.name.clone(), note, flag: unchecked || again }
}

/// A name to sort by, its numbers as numbers: W9 comes before W30.
fn counted(name: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = vec![(0, String::new())];
    let mut last = ' ';
    for ch in name.chars() {
        let part = out.last_mut().expect("starts with one");
        match ch.to_digit(10) {
            Some(d) if last.is_ascii_digit() => part.0 = part.0.saturating_mul(10).saturating_add(d.into()),
            Some(d) => out.push((d.into(), String::new())),
            None => part.1.push(ch),
        }
        last = ch;
    }
    out
}

fn by_role<'a>(things: impl Iterator<Item = &'a DrawnThingDto>) -> Vec<Group> {
    let mut l: Vec<(Role, Row)> = things.map(|t| (role(t), row(t))).collect();
    l.sort_by_cached_key(|(r, row)| (*r, counted(&row.name)));
    let mut out: Vec<Group> = Vec::new();
    for (r, row) in l {
        match out.last_mut().filter(|g| g.name == r.name()) {
            Some(g) => g.rows.push(row),
            None => out.push(Group { name: r.name().into(), system: None, rows: vec![row] }),
        }
    }
    out
}

/// What `tree` lists of the model. `pulled` are the shapes pulled in it (key
/// and name). In the systems each thing is under every system it is in.
pub fn groups(tree: Tree, things: &[DrawnThingDto], pulled: &[(String, String)]) -> Vec<Group> {
    match tree {
        Tree::Systems => {
            // In the order load comes down, so the list reads like the path.
            let down = |f: &dyn Fn(&DrawnThingDto) -> bool| -> Vec<Row> {
                by_role(things.iter().filter(|t| f(t))).into_iter().flat_map(|g| g.rows).collect()
            };
            let mut out: Vec<Group> = SystemFunction::ALL
                .into_iter()
                .map(|f| Group { name: f.word().to_string(), system: Some(f), rows: down(&|t| t.systems.contains(&f)) })
                .collect();
            let none = down(&|t| t.can_join && t.systems.is_empty());
            if !none.is_empty() {
                out.push(Group { name: "In no system yet".into(), system: None, rows: none });
            }
            out
        }
        Tree::Assemblies => by_role(things.iter().filter(|t| role(t).level() == Tree::Assemblies)),
        Tree::Members => {
            let mut out = by_role(things.iter().filter(|t| role(t).level() == Tree::Members));
            // There are the most of these, and they push the beams off the list.
            out.sort_by_key(|g| g.name == Role::Opening.name());
            if !pulled.is_empty() {
                let rows = pulled.iter().map(|(key, name)| Row { key: key.clone(), name: name.clone(), note: String::new(), flag: false }).collect();
                out.push(Group { name: "Shapes you pulled".into(), system: None, rows });
            }
            out
        }
        Tree::Sheets => Vec::new(),
    }
}

/// Only the rows that say `typed`.
pub fn matching(groups: Vec<Group>, typed: &str) -> Vec<Group> {
    let t = typed.trim().to_lowercase();
    if t.is_empty() {
        return groups;
    }
    groups
        .into_iter()
        .filter_map(|mut g| {
            g.rows.retain(|r| r.name.to_lowercase().contains(&t) || r.note.to_lowercase().contains(&t));
            (!g.rows.is_empty()).then_some(g)
        })
        .collect()
}

/// What a click on node `key` picks. While members are open, or inside one
/// assembly, that is the member itself (a stud); otherwise the thing of the
/// model it is part of (the wall).
pub fn meant(nest: &Nest, things: &BTreeSet<String>, tree: Option<Tree>, inside: Option<&str>, key: &str) -> String {
    let own: Vec<&str> = nest.chain(key).filter(|k| things.contains(*k)).collect();
    let pick = match (own.first(), own.last()) {
        _ if tree == Some(Tree::Members) => return key.to_string(),
        // Gone in: what is in it is what is picked.
        _ if inside.is_some_and(|i| own.contains(&i)) => return key.to_string(),
        // A door is part of its wall while assemblies are open.
        (_, Some(outer)) if tree == Some(Tree::Assemblies) => outer,
        (Some(nearest), _) => nearest,
        _ => key,
    };
    pick.to_string()
}

/// The model's thing that `key` is, or is part of.
pub fn thing_of(nest: &Nest, things: &BTreeSet<String>, key: &str) -> Option<String> {
    nest.chain(key).find(|k| things.contains(*k)).map(String::from)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn thing(id: &str, kind: &str, proto: &str) -> DrawnThingDto {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "kind": kind, "proto": proto, "on": null, "members": 0, "flags": [], "can_join": true,
        }))
        .unwrap()
    }

    fn nest(l: &[(&str, Option<u32>)]) -> Nest {
        let nodes = l
            .iter()
            .map(|(k, p)| serde_json::json!({ "key": k, "label": k, "level": "Part", "parent": p, "frame": ses_view::Frame::default() }))
            .collect::<Vec<_>>();
        Nest::of(&serde_json::from_value(serde_json::json!({ "name": "", "nodes": nodes })).unwrap())
    }

    #[test]
    fn numbers_in_names_sort_as_numbers() {
        let mut l = ["Door W30.O1", "Window W9.O3", "Door W4.O2", "Door W4.O1", "Door W10.O1", "Beam"];
        l.sort_by_cached_key(|n| counted(n));
        assert_eq!(l, ["Beam", "Door W4.O1", "Door W4.O2", "Door W10.O1", "Door W30.O1", "Window W9.O3"]);
    }

    #[test]
    fn a_click_means_the_level_that_is_open() {
        let n = nest(&[("model", None), ("wall", Some(0)), ("stud", Some(1)), ("door", Some(1)), ("king", Some(3)), ("beam", Some(0))]);
        let things: BTreeSet<String> = ["wall", "door", "beam"].map(String::from).into();
        let at = |tree, inside, key| meant(&n, &things, tree, inside, key);
        assert_eq!(at(None, None, "stud"), "wall");
        assert_eq!(at(None, None, "king"), "door");
        assert_eq!(at(Some(Tree::Assemblies), None, "king"), "wall");
        assert_eq!(at(Some(Tree::Members), None, "stud"), "stud");
        // Gone inside the wall, its members are picked; others are not in it.
        assert_eq!(at(Some(Tree::Assemblies), Some("wall"), "stud"), "stud");
        assert_eq!(at(Some(Tree::Systems), Some("wall"), "beam"), "beam");
        // A shape that was pulled is no thing of the model.
        assert_eq!(at(None, None, "piece-4"), "piece-4");
        assert_eq!(thing_of(&n, &things, "stud").as_deref(), Some("wall"));
        assert_eq!(thing_of(&n, &things, "model"), None);
        assert_eq!(n.inside("wall"), [("stud", "stud"), ("door", "door")]);
    }

    #[test]
    fn each_thing_is_on_one_level_and_in_all_its_systems() {
        let mut wall = thing("W1", "wall", "wall/wood-2x6-16");
        wall.systems = SystemFunction::ALL.to_vec();
        let all = [
            thing("F", "support/footing", "generic/footing"),
            wall,
            thing("R", "floor", "generic/roof"),
            thing("B", "system/beam", "generic/beam"),
            thing("D", "filler/door", "opening/door-3068"),
        ];
        let names = |t| groups(t, &all, &[("piece-1".into(), "W10x22".into())]).into_iter().map(|g| (g.name.clone(), g.keys().join(" "))).collect::<Vec<_>>();
        let two = |l: &[(&str, &str)]| l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(names(Tree::Assemblies), two(&[("Roofs", "R"), ("Walls", "W1")]));
        assert_eq!(names(Tree::Members), two(&[("Beams", "B"), ("Footings", "F"), ("Doors and windows", "D"), ("Shapes you pulled", "piece-1")]));
        // Down the load path: roof, opening, beam, footing.
        assert_eq!(names(Tree::Systems), two(&[("Bearing", "W1"), ("Lateral", "W1"), ("In no system yet", "R D B F")]));
        let few = matching(groups(Tree::Members, &all, &[]), "b");
        assert_eq!(few.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Beams"]);
    }
}
