//! What is alike (ADR 0206): things of one type and the same sizes are one
//! family, and the families of a type go together. Nobody makes these
//! groups. They are worked out from the model each time, so they are never
//! out of date.

use std::collections::{BTreeMap, BTreeSet};

use dioxus::prelude::*;
use suite_draft::dto::*;

use crate::nest::{Group, Row};
use crate::several::{counted, kinds, sort_of, still};
use crate::systems_panel::within;

/// What a thing, a pulled shape or an assembly is alike by.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Family {
    /// The type: a prototype, a profile, or what an assembly holds.
    kind: String,
    pub name: String,
    /// The values that set it apart from others of its type: "height 9'".
    /// Empty while all of its type say the same.
    pub size: String,
}

impl Family {
    fn of(t: &DrawnThingDto) -> Option<Family> {
        // One with a document of its own is like no other.
        if t.built.is_some() {
            return None;
        }
        let name = [&t.type_name, &t.kind_name, &t.name].into_iter().find(|n| !n.is_empty())?.clone();
        let size = t.differs.iter().map(|(n, v)| format!("{} {v}", n.replace('_', " "))).collect::<Vec<_>>().join(", ");
        Some(Family { kind: t.proto.clone().unwrap_or_else(|| t.kind.clone()), name, size })
    }

    pub fn called(&self) -> String {
        if self.size.is_empty() { self.name.clone() } else { format!("{}, {}", self.name, self.size) }
    }

    /// The key of its row in a list; of its whole type's row when not `sized`.
    fn key(&self, sized: bool) -> String {
        if sized { format!("like:{}|{}", self.kind, self.size) } else { format!("like:{}", self.kind) }
    }
}

/// The family of everything in the model that has one, by id.
pub fn families(d: &DrawnDto) -> BTreeMap<String, Family> {
    let mut out: BTreeMap<String, Family> = d.things.iter().filter_map(|t| Some((t.id.clone(), Family::of(t)?))).collect();
    out.extend(d.pieces.iter().map(|p| (p.id.clone(), Family { kind: format!("profile {}", p.name), name: p.name.clone(), size: String::new() })));
    // Assemblies are alike when what is in them is. One with something of
    // its own kind in it is like no other.
    let made: Vec<(String, Family)> = d
        .assemblies
        .iter()
        .filter_map(|a| {
            let inside = within(d, &a.id);
            let mut all: Vec<String> = inside.iter().map(|i| out.get(i).map(|f| f.key(true))).collect::<Option<_>>()?;
            all.sort();
            let name = kinds(d, &inside).iter().map(|(k, l)| counted(l.len(), k)).collect::<Vec<_>>().join(", ");
            (!all.is_empty()).then(|| (a.id.clone(), Family { kind: format!("made of {}", all.join(" + ")), name, size: String::new() }))
        })
        .collect();
    out.extend(made);
    out
}

/// The picks and more like them, one step wider each time: the same type and
/// sizes, then the whole type, then all of that kind. What the wider pick is
/// called comes with it. None when there is no more.
pub fn wider(d: &DrawnDto, picks: &[String]) -> Option<(Vec<String>, String)> {
    let of = families(d);
    let picks = still(d, picks);
    let has: BTreeSet<&String> = picks.iter().collect();
    let everything = || d.things.iter().map(|t| &t.id).chain(d.pieces.iter().map(|p| &p.id)).chain(d.assemblies.iter().map(|a| &a.id));
    let grown = |same: &dyn Fn(&str, &str) -> bool| -> Option<Vec<String>> {
        let more: Vec<String> = everything().filter(|id| !has.contains(id) && picks.iter().any(|p| same(p, id))).cloned().collect();
        (!more.is_empty()).then(|| picks.iter().cloned().chain(more).collect())
    };
    let both = |a: &str, b: &str, f: &dyn Fn(&Family, &Family) -> bool| of.get(a).zip(of.get(b)).is_some_and(|(a, b)| f(a, b));
    let named = |l: Vec<String>, what: &str| {
        let n = crate::several::called(d, &l);
        (l, format!("{n}{what}"))
    };
    grown(&|a, b| both(a, b, &|a, b| a == b))
        .map(|l| named(l, " of the same type and size"))
        .or_else(|| grown(&|a, b| both(a, b, &|a, b| a.kind == b.kind)).map(|l| named(l, " of the same type, in any size")))
        .or_else(|| grown(&|a, b| sort_of(d, a) == sort_of(d, b)).map(|l| named(l, ", of every type")))
}

/// The picks by family, the most first; what has none is by itself.
fn parted(d: &DrawnDto, picks: &[String]) -> Vec<(String, Vec<String>)> {
    let of = families(d);
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for id in still(d, picks) {
        let name = of.get(&id).map(Family::called).unwrap_or_else(|| crate::several::name_of(d, &id));
        match out.iter_mut().find(|o| o.0 == name) {
            Some(o) => o.1.push(id),
            None => out.push((name, vec![id])),
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.1.len()));
    out
}

/// What the picks are all called, when they are one family.
pub fn one_family(d: &DrawnDto, picks: &[String]) -> Option<String> {
    let of = families(d);
    let first = of.get(picks.first()?)?;
    picks.iter().all(|p| of.get(p) == Some(first)).then(|| first.called())
}

/// `groups` with a row over each two or more that are alike, and one over the
/// families of a type. What a row over others stands for is in its `of`.
pub fn gathered(groups: Vec<Group>, d: &DrawnDto) -> Vec<Group> {
    let of = families(d);
    groups.into_iter().map(|g| Group { rows: rows(g.rows, &of), ..g }).collect()
}

fn rows(rows: Vec<Row>, of: &BTreeMap<String, Family>) -> Vec<Row> {
    // An assembly someone made goes with the rows that are in it.
    let mut blocks: Vec<Vec<Row>> = Vec::new();
    for r in rows {
        match blocks.last_mut() {
            Some(b) if r.depth > 0 => b.push(r),
            _ => blocks.push(vec![r]),
        }
    }
    let family = |b: &Vec<Row>| of.get(&b[0].key);
    let mut types: Vec<(Option<&Family>, Vec<Vec<Row>>)> = Vec::new();
    for b in blocks {
        let f = family(&b);
        match types.iter_mut().find(|t| f.is_some() && t.0.map(|t| &t.kind) == f.map(|f| &f.kind)) {
            Some(t) => t.1.push(b),
            None => types.push((f, vec![b])),
        }
    }
    let over = |key: String, name: String, depth: usize, l: &[Vec<Row>]| Row {
        depth,
        holds: true,
        flag: l.iter().any(|b| b[0].flag),
        of: l.iter().map(|b| b[0].key.clone()).collect(),
        ..Row::plain(key, name, l.len().to_string())
    };
    let deeper = |l: Vec<Vec<Row>>, by: usize| l.into_iter().flatten().map(move |r| Row { depth: r.depth + by, ..r });
    let mut out = Vec::new();
    for (f, l) in types {
        let Some(f) = f.filter(|_| l.len() > 1) else {
            out.extend(deeper(l, 0));
            continue;
        };
        let mut sizes: BTreeMap<&str, Vec<Vec<Row>>> = BTreeMap::new();
        let whole = over(f.key(false), f.name.clone(), 0, &l);
        for b in l {
            sizes.entry(family(&b).map(|f| f.size.as_str()).unwrap_or_default()).or_default().push(b);
        }
        if sizes.len() == 1 {
            out.push(Row { key: f.key(true), name: f.called(), ..whole });
            out.extend(deeper(sizes.into_values().flatten().collect(), 1));
            continue;
        }
        out.push(whole);
        for (size, l) in sizes {
            out.push(over(Family { size: size.into(), ..f.clone() }.key(true), size.into(), 1, &l));
            out.extend(deeper(l, 2));
        }
    }
    out
}

/// `keys` with what each row over others stands for in its place.
pub fn meant(rows: &[Row], keys: Vec<String>) -> Vec<String> {
    let each = |k: String| match rows.iter().find(|r| r.key == k && !r.of.is_empty()) {
        Some(r) => r.of.clone(),
        None => vec![k],
    };
    crate::several::joined(Vec::new(), keys.into_iter().flat_map(each))
}

/// How the picks are alike: the families among them, to keep one, and a
/// button that takes in more like them.
#[component]
pub fn AlikePanel(
    drawn: DrawnDto,
    picks: Vec<String>,
    on_picks: EventHandler<Vec<String>>,
    /// Make a system of them.
    #[props(default)]
    on_system: Option<EventHandler<()>>,
) -> Element {
    let l = parted(&drawn, &picks);
    let more = wider(&drawn, &picks);
    rsx! {
        if l.len() > 1 || more.is_some() || on_system.is_some() {
            div { class: "dw3-part",
                div { class: "dw3-head", strong { "Alike" } }
                if l.len() > 1 {
                    for (name, ids) in l {
                        button { key: "{name}", class: "dk-row", title: "Keep only these", onclick: move |_| on_picks.call(ids.clone()), span { "{name}" } i { "{ids.len()}" } }
                    }
                }
                if let Some((ids, name)) = more {
                    button { class: "dw-chip", title: "Pick these together (SA)", onclick: move |_| on_picks.call(ids.clone()), "Pick all {name}" }
                }
                if let Some(make) = on_system {
                    button { class: "dw-chip", title: "Name a system of these. It can take in others like them as they are drawn (NS)", onclick: move |_| make.call(()), "Make a system of these" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Tree;
    use crate::nest::{groups, matching, tests::thing};

    fn wall(id: &str, proto: &str, height: &str) -> DrawnThingDto {
        let differs = if height.is_empty() { vec![] } else { vec![("height".to_string(), height.to_string())] };
        DrawnThingDto { type_name: format!("Type {proto}"), differs, ..thing(id, "wall", proto) }
    }

    fn model() -> DrawnDto {
        let piece = |id: &str, name: &str| DrawnPieceDto { id: id.into(), name: name.into(), systems: vec![], part_of: None, on: None };
        DrawnDto {
            things: vec![wall("W1", "a", "9'"), wall("W2", "a", "10'"), wall("W3", "b", ""), wall("W4", "a", "9'"), thing("B1", "system/beam", "beam"), thing("B2", "system/beam", "beam")],
            pieces: vec![piece("piece-1", "W10x22"), piece("piece-2", "W10x22")],
            ..DrawnDto::default()
        }
    }

    fn ids(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn all_like_it_goes_wider_one_step_at_a_time() {
        let d = model();
        let (one, name) = wider(&d, &ids(&["W4"])).unwrap();
        assert_eq!((one.clone(), name.as_str()), (ids(&["W4", "W1"]), "2 walls of the same type and size"));
        let (two, name) = wider(&d, &one).unwrap();
        assert_eq!((two.clone(), name.as_str()), (ids(&["W4", "W1", "W2"]), "3 walls of the same type, in any size"));
        let (three, name) = wider(&d, &two).unwrap();
        assert_eq!((three.clone(), name.as_str()), (ids(&["W4", "W1", "W2", "W3"]), "4 walls, of every type"));
        assert_eq!(wider(&d, &three), None);
        assert_eq!(wider(&d, &ids(&["piece-2"])).unwrap().0, ids(&["piece-2", "piece-1"]));
        assert_eq!(wider(&d, &[]), None);
    }

    #[test]
    fn a_list_has_a_row_over_what_is_alike() {
        let d = model();
        let l = gathered(groups(Tree::Assemblies, &d), &d);
        let see: Vec<_> = l[0].rows.iter().map(|r| (r.name.as_str(), r.depth, r.of.len())).collect();
        assert_eq!(see, [("Type a", 0, 3), ("height 10'", 1, 1), ("W2", 2, 0), ("height 9'", 1, 2), ("W1", 2, 0), ("W4", 2, 0), ("W3", 0, 0)]);
        assert_eq!(l[0].keys(), ["W2", "W1", "W4", "W3"], "a group still counts each once");
        assert_eq!(meant(&l[0].rows, vec![l[0].rows[3].key.clone(), "W1".into(), "W3".into()]), ["W1", "W4", "W3"]);
        // Found by name first, so a row over others stands for what is shown.
        let l = gathered(matching(groups(Tree::Assemblies, &d), "w4"), &d);
        assert_eq!(l[0].rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["W4"]);
        let l = gathered(groups(Tree::Members, &d), &d);
        assert_eq!(l.iter().map(|g| g.rows[0].of.len()).collect::<Vec<_>>(), [2, 2], "beams, and shapes of one profile");
    }

    #[test]
    fn assemblies_with_the_same_in_them_are_alike() {
        let mut d = model();
        let made = |id: &str| DrawnAssemblyDto { id: id.into(), name: id.into(), part_of: None };
        d.assemblies = vec![made("P1"), made("P2"), made("P3"), made("Empty")];
        for (i, a) in [(4, "P1"), (5, "P2"), (0, "P3")] {
            d.things[i].part_of = Some(a.into());
        }
        d.pieces[0].part_of = Some("P1".into());
        d.pieces[1].part_of = Some("P2".into());
        assert_eq!(wider(&d, &ids(&["P1"])).unwrap().0, ["P1", "P2"]);
        let l = gathered(groups(Tree::Assemblies, &d), &d);
        let see: Vec<_> = l[0].rows.iter().map(|r| (r.name.as_str(), r.depth)).collect();
        assert_eq!(see, [("1 beam, 1 shape you pulled", 0), ("P1", 1), ("B1", 2), ("W10x22", 2), ("P2", 1), ("B2", 2), ("W10x22", 2), ("P3", 0), ("W1", 1), ("Empty", 0)]);
    }

    #[test]
    fn mixed_picks_are_parted_by_family() {
        let d = model();
        let l = parted(&d, &ids(&["W2", "W1", "W4", "B1"]));
        assert_eq!(l, [("Type a, height 9'".to_string(), ids(&["W1", "W4"])), ("Type a, height 10'".into(), ids(&["W2"])), ("B1".into(), ids(&["B1"]))]);
    }
}
