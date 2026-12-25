//! Following the shipped systems through a small building (ADR 0188).

use std::collections::{BTreeMap, BTreeSet};

use ses_system::{Constraint, Level, Meaning, Model, Thing, ThingId, Walk, follow};
use ses_units::Length;

fn model(l: &[(&str, &[&str])]) -> Model {
    let rel = |to: &&str| Constraint { meaning: Meaning::BearsOn, own_face: String::new(), to: (*to).into(), face: String::new(), offset: Length::ZERO, locked: false, said: BTreeMap::new() };
    let things = l
        .iter()
        .map(|(id, on)| {
            let mut t = Thing::new(*id, "thing", Level::Element);
            t.rels = on.iter().map(rel).collect();
            t
        })
        .collect();
    Model { things }
}

fn ids(l: &[&str]) -> BTreeSet<ThingId> {
    l.iter().map(|s| ThingId::new(*s)).collect()
}

fn said(w: &Walk) -> Vec<String> {
    w.steps.iter().map(|s| s.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(" ")).collect()
}

/// A roof on two walls and a beam; the beam on a post; a pad under each.
fn house() -> Model {
    model(&[
        ("roof", &["wall-a", "wall-b", "beam"]),
        ("beam", &["post"]),
        ("post", &["pad"]),
        ("wall-a", &["strip-a"]),
        ("wall-b", &["strip-b"]),
        ("pad", &[]),
        ("strip-a", &[]),
        ("strip-b", &[]),
        ("shelf", &[]),
    ])
}

#[test]
fn bearing_walks_from_the_roof_to_the_ground() {
    let lib = ses_system::builtin_systems().unwrap();
    let bearing = lib.get("bearing").unwrap();
    let all = follow(&house(), bearing, &BTreeSet::new());
    assert_eq!(said(&all), ["roof", "beam wall-a wall-b", "post strip-a strip-b", "pad"]);
    assert!(all.loops.is_empty() && all.loose.is_empty());
    // From one wall: what is over it and under it, not the wall beside.
    let one = follow(&house(), bearing, &ids(&["wall-a", "shelf"]));
    assert_eq!(said(&one), ["roof", "wall-a", "strip-a"]);
    assert_eq!(one.loose, [ThingId::new("shelf")]);
}

#[test]
fn lateral_goes_only_through_the_walls_in_it() {
    let lib = ses_system::builtin_systems().unwrap();
    let lateral = lib.get("lateral").unwrap();
    assert!(follow(&house(), lateral, &BTreeSet::new()).steps.is_empty());
    let w = follow(&house(), lateral, &ids(&["wall-b"]));
    assert_eq!(said(&w), ["roof", "wall-b", "strip-b"]);
}
