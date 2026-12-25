//! The base is right when a machine needs no change to the program (ADR
//! 0188). Everything about this made-up one is in the three files beside
//! this test: its kinds, its relationships and its systems.

use std::collections::BTreeMap;

use ses_system::{Constraint, Meaning, Model, Thing, ThingId, builtin, declare, follow, parse, parse_systems};
use ses_units::Length;

#[test]
fn a_machine_joins_from_data_files_alone() {
    declare(include_str!("machine/machine.rels")).unwrap();
    let systems = parse_systems(include_str!("machine/machine.systems")).unwrap();
    let kinds = ses_system::Library::join([builtin().unwrap(), parse(include_str!("machine/machine.kind")).unwrap()]).unwrap();
    assert_eq!((systems.words.member.as_str(), systems.words.assembly.as_str()), ("Parts", "Modules"));

    // Modules in modules, five deep.
    let mut things: Vec<Thing> = Vec::new();
    let mut add = |id: &str, kind: &str, parent: Option<&str>, rels: &[(&str, &str)]| {
        let level = kinds.get(&kind.into()).unwrap_or_else(|| panic!("no kind {kind}")).level.unwrap();
        let mut t = Thing::new(id, kind, level);
        t.parent = parent.map(ThingId::new);
        t.rels = rels
            .iter()
            .map(|(m, to)| Constraint { meaning: Meaning::from_id(m).unwrap(), own_face: String::new(), to: (*to).into(), face: String::new(), offset: Length::ZERO, locked: false, said: BTreeMap::new() })
            .collect();
        things.push(t);
    };
    add("set", "machine", None, &[]);
    add("engine", "module", Some("set"), &[]);
    add("hot end", "module", Some("engine"), &[]);
    add("power turbine", "module", Some("hot end"), &[]);
    add("disk", "rotor", Some("power turbine"), &[("rel.drives", "shaft")]);
    add("blade", "blade", Some("disk"), &[("rel.drives", "disk")]);
    add("shaft", "rotor", Some("engine"), &[("rel.drives", "generator")]);
    add("generator", "rotor", Some("set"), &[]);
    add("pump", "pump", Some("set"), &[("rel.feeds", "front"), ("rel.feeds", "rear")]);
    add("front", "bearing-housing", Some("engine"), &[]);
    add("rear", "bearing-housing", Some("engine"), &[]);
    let model = Model { things };
    assert_eq!(model.containment(), [], "each level holds the ones below it, and its own");
    assert!(model.within(&"blade".into(), &"engine".into()));

    let walk = |system: &str, joined: &[&str]| -> Vec<String> {
        let w = follow(&model, systems.get(system).unwrap(), &joined.iter().map(|s| ThingId::new(*s)).collect());
        w.steps.iter().map(|s| s.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(", ")).collect()
    };
    assert_eq!(walk("torque", &[]), ["blade", "disk", "shaft", "generator"]);
    assert_eq!(walk("lube", &["rear"]), ["pump", "rear"]);
    assert_eq!(Meaning::from_id("rel.drives").unwrap().back(), "Driven by");
    // What it is saved as reads back.
    let saved = serde_json::to_string(&model.things[4].rels[0].meaning).unwrap();
    assert_eq!(serde_json::from_str::<Meaning>(&saved).unwrap().word(), "Drives");
}
