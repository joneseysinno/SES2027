//! Systems as data (ADR 0188). A library says which systems its things can be
//! in and what passes from thing to thing in each:
//!
//! ```text
//! words
//!   member Members
//!   assembly Assemblies
//!
//! system bearing
//!   name Bearing
//!   about Carries gravity load down
//!   through all
//!   passes rel.bears_on own>to
//! ```
//!
//! [`follow`] walks one: everything in it, in the order it passes through.

use std::collections::{BTreeMap, BTreeSet};

use crate::flow::{Flow, Port, Quantity, Share, waves};
use crate::thing::{Model, ThingId};
use crate::vocab::Meaning;

/// What the window calls the levels below a system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelWords {
    pub member: String,
    pub assembly: String,
}

/// A relationship a system passes through, and which way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    pub meaning: Meaning,
    /// True: from the thing that holds the relationship.
    pub from_own: bool,
}

/// One kind of system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemKind {
    /// Stored, never shown.
    pub id: String,
    pub name: String,
    pub about: String,
    /// It goes through anything linked, not only what is in the system.
    pub through_all: bool,
    pub passes: Vec<Pass>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemLibrary {
    pub words: LevelWords,
    /// In the order they are listed.
    pub systems: Vec<SystemKind>,
}

impl SystemLibrary {
    pub fn get(&self, id: &str) -> Option<&SystemKind> {
        self.systems.iter().find(|s| s.id == id)
    }
}

pub fn parse_systems(text: &str) -> Result<SystemLibrary, String> {
    let mut words = LevelWords { member: "Members".into(), assembly: "Assemblies".into() };
    let mut systems: Vec<SystemKind> = Vec::new();
    let mut in_words = false;
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = n + 1;
        let (key, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(k, r)| (k, r.trim()));
        if key == "words" {
            in_words = true;
            continue;
        }
        if rest.is_empty() {
            return Err(format!("line {at}: {key} says nothing"));
        }
        if key == "system" {
            in_words = false;
            if systems.iter().any(|s| s.id == rest) {
                return Err(format!("line {at}: there are two systems {rest}"));
            }
            systems.push(SystemKind { id: rest.into(), name: rest.into(), about: String::new(), through_all: true, passes: Vec::new() });
            continue;
        }
        if in_words {
            match key {
                "member" => words.member = rest.into(),
                "assembly" => words.assembly = rest.into(),
                _ => return Err(format!("line {at}: no level {key}")),
            }
            continue;
        }
        let s = systems.last_mut().ok_or_else(|| format!("line {at}: {key} is in no system"))?;
        match key {
            "name" => s.name = rest.into(),
            "about" => s.about = rest.into(),
            "through" => {
                s.through_all = match rest {
                    "all" => true,
                    "joined" => false,
                    _ => return Err(format!("line {at}: through all or joined, not {rest}")),
                }
            }
            "passes" => {
                let (rel, way) = rest.split_once(char::is_whitespace).ok_or_else(|| format!("line {at}: passes a relationship and a direction"))?;
                let meaning = Meaning::from_id(rel).ok_or_else(|| format!("line {at}: no relationship {rel}"))?;
                let from_own = match way.trim() {
                    "own>to" => true,
                    "to>own" => false,
                    w => return Err(format!("line {at}: direction is own>to or to>own, not {w}")),
                };
                s.passes.push(Pass { meaning, from_own });
            }
            _ => return Err(format!("line {at}: a system has no {key}")),
        }
    }
    if let Some(s) = systems.iter().find(|s| s.passes.is_empty()) {
        return Err(format!("system {} passes nothing, so it cannot be followed", s.id));
    }
    Ok(SystemLibrary { words, systems })
}

/// A system in the order something passes through it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walk {
    /// The first is where it starts. Things side by side are one step.
    pub steps: Vec<Vec<ThingId>>,
    /// What each hands on to, for every thing in the steps.
    pub to: BTreeMap<ThingId, Vec<ThingId>>,
    /// They pass it round to each other, so none of them comes first.
    pub loops: Vec<ThingId>,
    /// In the system, and linked to nothing it passes through.
    pub loose: Vec<ThingId>,
}

/// Follow `kind` through `model`. `joined` is what is in the system; with
/// nothing in it yet, one that goes through all walks the whole model.
pub fn follow(model: &Model, kind: &SystemKind, joined: &BTreeSet<ThingId>) -> Walk {
    let mut links: BTreeSet<(ThingId, ThingId)> = BTreeSet::new();
    for t in &model.things {
        for r in t.rels.iter().filter(|r| r.to != t.id && model.get(&r.to).is_some()) {
            for p in kind.passes.iter().filter(|p| p.meaning == r.meaning) {
                let (from, to) = if p.from_own { (&t.id, &r.to) } else { (&r.to, &t.id) };
                links.insert((from.clone(), to.clone()));
            }
        }
    }
    if !kind.through_all {
        links.retain(|(a, b)| joined.contains(a) || joined.contains(b));
    } else if !joined.is_empty() {
        let near = reach(&links, joined);
        links.retain(|(a, b)| near.contains(a) && near.contains(b));
    }
    let mut to: BTreeMap<ThingId, Vec<ThingId>> = BTreeMap::new();
    for (a, b) in links {
        to.entry(b.clone()).or_default();
        to.entry(a).or_default().push(b);
    }
    let flows: Vec<Flow> = to
        .iter()
        .filter(|(_, l)| !l.is_empty())
        .map(|(from, l)| Flow {
            quantity: Quantity::new(kind.id.as_str()),
            from: Port::new(from.clone(), "out"),
            to: l.iter().map(|t| Port::new(t.clone(), "in")).collect(),
            share: Share::Each,
        })
        .collect();
    let plan = waves(&flows);
    let loose = joined.iter().filter(|t| !to.contains_key(t)).cloned().collect();
    Walk { steps: plan.waves, to, loops: plan.loops, loose }
}

/// What is before or after any of `from`, and they themselves. Not what is
/// only beside them: another support of the same thing.
fn reach(links: &BTreeSet<(ThingId, ThingId)>, from: &BTreeSet<ThingId>) -> BTreeSet<ThingId> {
    let mut near = from.clone();
    for down in [true, false] {
        let mut seen: BTreeSet<&ThingId> = from.iter().collect();
        let mut next: Vec<&ThingId> = from.iter().collect();
        while let Some(at) = next.pop() {
            for (a, b) in links {
                let (here, there) = if down { (a, b) } else { (b, a) };
                if here == at && seen.insert(there) {
                    next.push(there);
                }
            }
        }
        near.extend(seen.into_iter().cloned());
    }
    near
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;
    use crate::thing::{Constraint, Thing};
    use ses_units::Length;

    fn rel(meaning: Meaning, to: &str) -> Constraint {
        Constraint { meaning, own_face: String::new(), to: to.into(), face: String::new(), offset: Length::ZERO, locked: false, said: BTreeMap::new() }
    }

    fn model(l: &[(&str, &[&str])]) -> Model {
        let things = l
            .iter()
            .map(|(id, on)| {
                let mut t = Thing::new(*id, "box", Level::Element);
                t.rels = on.iter().map(|o| rel(Meaning::BearsOn, o)).collect();
                t
            })
            .collect();
        Model { things }
    }

    fn said(w: &Walk) -> Vec<String> {
        w.steps.iter().map(|s| s.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(" ")).collect()
    }

    #[test]
    fn a_circle_is_said_and_never_hangs() {
        let lib = crate::builtin_systems().unwrap();
        let w = follow(&model(&[("a", &["b"]), ("b", &["a"]), ("c", &["d"]), ("d", &[])]), lib.get("bearing").unwrap(), &BTreeSet::new());
        assert_eq!(said(&w), ["c", "d"]);
        assert_eq!(w.loops, [ThingId::new("a"), ThingId::new("b")]);
    }

    #[test]
    fn a_file_with_a_slip_says_which_line() {
        for (text, why) in [
            ("system a\n  passes rel.nothing own>to", "line 2: no relationship"),
            ("system a\n  passes rel.bears_on up", "line 2: direction"),
            ("system a\n  through some", "line 2: through"),
            ("  name A", "line 1: name is in no system"),
            ("system a\n  name A", "passes nothing"),
            ("system a\n  passes rel.bears_on own>to\nsystem a", "line 3: there are two"),
        ] {
            assert!(parse_systems(text).unwrap_err().contains(why), "{text}: {:?}", parse_systems(text));
        }
    }
}
