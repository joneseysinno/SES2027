//! The seed libraries. Domain words belong here and in the kind files,
//! not in `src/`.

use ses_building::Thing;
use ses_graph::GraphDb;
use ses_ports::Graph;
use ses_system::{Kind, KindRef, Level, Library, import, import_seeds, kind_node, load, parse};

fn open() -> (tempfile::TempDir, GraphDb) {
    let dir = tempfile::tempdir().unwrap();
    let graph = GraphDb::open(dir.path()).unwrap();
    (dir, graph)
}

fn seeds() -> Library {
    ses_system::builtin().unwrap()
}

#[test]
fn a_header_is_a_beam_and_a_beam_method_accepts_a_lintel() {
    let lib = seeds();
    let beam = KindRef::new("member/beam");
    let header = KindRef::new(Thing::Header.kind_path());
    let lintel = KindRef::new("member/beam/lintel");
    let stud = KindRef::new(Thing::Stud.kind_path());
    assert!(lib.is_a(&header, &beam));
    assert!(lib.accepts(&beam, &header));
    assert!(lib.accepts(&beam, &lintel));
    assert!(!lib.accepts(&beam, &stud));
    assert!(!lib.is_a(&header, &KindRef::new(Thing::Beam.kind_path())));
    assert!(lib.get(&lintel).is_some());
}

#[test]
fn every_catalog_entry_is_a_kind_at_its_rank() {
    let lib = seeds();
    for thing in Thing::ALL {
        let kind = lib
            .get(&KindRef::new(thing.kind_path()))
            .unwrap_or_else(|| panic!("{} has no kind", thing.label()));
        let level = Level::from_name(thing.rank().name()).unwrap();
        assert_eq!(kind.level, Some(level), "{}", thing.kind_path());
    }
}

#[test]
fn form_is_a_property_of_footing_and_a_file_can_add_a_kind() {
    let lib = seeds();
    let footing = lib.get(&KindRef::new(Thing::Footing.kind_path())).unwrap();
    assert_eq!(
        footing.props.get("form").map(String::as_str),
        Some("continuous|spread")
    );
    assert!(lib.get(&KindRef::new("support/footing/spread")).is_none());

    let extra =
        parse("kind member/beam/extra\n  name Extra\n  level element\n  is member/beam\n").unwrap();
    let joined = Library::join([lib, extra]).unwrap();
    assert!(joined.accepts(
        &KindRef::new("member/beam"),
        &KindRef::new("member/beam/extra")
    ));
}

#[test]
fn the_lifting_file_joins_without_a_second_mat() {
    let lib = seeds();
    assert!(lib.get(&KindRef::new("crane")).is_some());
    assert!(lib.get(&KindRef::new("soil")).is_some());
    assert_eq!(
        lib.get(&KindRef::new("plate/crane-mat"))
            .map(|k| k.parents.as_slice()),
        Some([KindRef::new("plate")].as_slice())
    );
}

#[test]
fn importing_twice_writes_nothing_and_a_dropped_parent_unlinks() {
    let (_dir, graph) = open();
    let first = import_seeds(&graph).unwrap();
    assert!(first > 0, "{first}");
    let header = kind_node(Thing::Header.kind_path());
    assert_eq!(graph.version(&header).unwrap(), 1);
    assert_eq!(import_seeds(&graph).unwrap(), 0);
    assert_eq!(graph.version(&header).unwrap(), 1);

    let loaded = load(&graph).unwrap();
    assert!(loaded.is_a(
        &KindRef::new(Thing::Header.kind_path()),
        &KindRef::new("member/beam")
    ));
    let edges = graph.edges_at(&header, Some(ses_system::IS_A)).unwrap();
    assert!(edges.iter().any(|edge| {
        edge.role("child") == Some(header) && edge.role("parent") == Some(kind_node("member/beam"))
    }));

    let mut renamed = loaded
        .get(&KindRef::new(Thing::Header.kind_path()))
        .unwrap()
        .clone();
    renamed.name = "Changed".into();
    let mut kinds = loaded.kinds.clone();
    let slot = kinds
        .iter_mut()
        .find(|kind| kind.id.as_str() == Thing::Header.kind_path())
        .unwrap();
    *slot = renamed;
    assert!(import(&graph, &Library::new(kinds)).unwrap() >= 1);
    assert_eq!(graph.version(&header).unwrap(), 2);

    let (_dir, graph) = open();
    let mut child = Kind::of("alpha/beta");
    child.name = "Beta".into();
    child.level = Some(Level::Element);
    child.parents.push(KindRef::new("alpha"));
    let mut parent = Kind::of("alpha");
    parent.name = "Alpha".into();
    parent.level = Some(Level::Element);
    let with = Library::new(vec![parent.clone(), child.clone()]);
    import(&graph, &with).unwrap();
    let node = kind_node("alpha/beta");
    child.parents.clear();
    import(&graph, &Library::new(vec![parent, child])).unwrap();
    let edges = graph.edges_at(&node, Some(ses_system::IS_A)).unwrap();
    assert!(edges.iter().all(|edge| edge.role("child") != Some(node)));
    assert_eq!(graph.version(&node).unwrap(), 1);
}

#[test]
fn the_building_types_read_and_name_known_kinds() {
    let types = ses_system::builtin_types().unwrap();
    assert!(types.len() >= 10);
    assert!(types.iter().all(|t| !t.checked), "types start unchecked");
    let wall = types.iter().find(|t| t.id == "wall/wood-2x6-16").unwrap();
    let header = wall.roles.iter().find(|r| r.name == "$header").unwrap();
    assert_eq!(header.checked_by.as_deref(), Some("wood.beam"));
    assert_eq!(header.feeds[0].source, "span");
    let masonry = types.iter().find(|t| t.id == "wall/masonry").unwrap();
    let lintel = masonry.roles.iter().find(|r| r.name == "$lintel").unwrap();
    assert_eq!(lintel.checked_by.as_deref(), Some("concrete.beam"));
    assert_eq!(lintel.feeds[0].source, "span");
    // Columns: wood kings, trimmers and posts on the NDS column check, fed
    // the load from above and their own height; a concrete column on ACI.
    for (t, role) in [("wall/wood-2x6-16", "$king"), ("wall/wood-2x6-16", "$trimmer"), ("post-line", "$post")] {
        let r = types.iter().find(|x| x.id == t).unwrap().roles.iter().find(|r| r.name == role).unwrap();
        assert_eq!(r.checked_by.as_deref(), Some("wood.column"), "{t} {role}");
        assert!(r.feeds.iter().any(|f| f.source == "flow.force"));
        assert!(r.feeds.iter().any(|f| f.source == "size.z"));
    }
    let concrete = types.iter().find(|t| t.id == "column/concrete").unwrap();
    let col = concrete.roles.iter().find(|r| r.name == "$column").unwrap();
    assert_eq!(col.checked_by.as_deref(), Some("concrete.column"));
}

#[test]
fn bearing_relationships_make_one_force_flow_per_thing() {
    use ses_system::{Constraint, Level, Meaning, Model, Share, Thing, ThingId, derive_flows, rederive_flows, waves};
    use ses_units::Length;
    let rules = ses_system::builtin_flow_rules().unwrap();
    let on = |to: &str| Constraint {
        meaning: Meaning::BearsOn,
        own_face: String::new(),
        to: ThingId::new(to),
        face: String::new(),
        offset: Length::ZERO,
        locked: false,
        said: Default::default(),
    };
    let mut beam = Thing::new("b", "member/beam", Level::Element);
    beam.rels = vec![on("p1"), on("p2")];
    let mut p1 = Thing::new("p1", "member/column", Level::Element);
    p1.rels = vec![on("f1")];
    let mut p2 = Thing::new("p2", "member/column", Level::Element);
    p2.rels = vec![on("f2")];
    let f1 = Thing::new("f1", "support/footing", Level::Element);
    let f2 = Thing::new("f2", "support/footing", Level::Element);
    let flows = derive_flows(&Model { things: vec![beam, p1, p2, f1, f2] }, &rules);
    assert_eq!(flows.len(), 3);
    let b = flows.iter().find(|f| f.from.thing.as_str() == "b").unwrap();
    assert_eq!(b.to.len(), 2, "one flow, two ends");
    assert_eq!(b.share, Share::Each);
    assert_eq!(b.quantity.as_str(), "force");
    let plan = waves(&flows);
    assert_eq!(plan.waves.len(), 3);
    assert_eq!(plan.waves[2], vec![ThingId::new("f1"), ThingId::new("f2")]);

    // A pad the takeoff put under p1 by itself, and one it put under the
    // beam beside its posts, outlive the next save of the rest (ADR 0174).
    let mut was = Model { things: vec![
        Thing::new("b", "member/beam", Level::Element),
        Thing::new("p1", "member/column", Level::Element),
        Thing::new("p2", "member/column", Level::Element),
        Thing::new("f1", "support/footing", Level::Element),
    ] };
    was.things[0].rels = vec![on("p1"), on("p2")];
    let mut had = derive_flows(&was, &rules);
    had[0].to.push(ses_system::Port::new(ThingId::new("f1"), "in"));
    had.push(ses_system::Flow { from: ses_system::Port::new(ThingId::new("p1"), "out"), to: vec![ses_system::Port::new(ThingId::new("f1"), "in")], ..had[0].clone() });
    let mut now = was.clone();
    now.things[0].rels = vec![on("p1")];
    let ends = |m: &Model, from: &str| -> Vec<String> {
        rederive_flows(&was, &had, m, &rules).iter().filter(|f| f.from.thing.as_str() == from).flat_map(|f| f.to.iter().map(|p| p.thing.to_string())).collect()
    };
    assert_eq!(ends(&now, "p1"), ["f1"], "nobody drew a relationship; the flow is still there");
    assert_eq!(ends(&now, "b"), ["p1", "f1"], "p2 no longer holds the beam");
    now.things.retain(|t| t.id.as_str() != "f1");
    assert!(ends(&now, "p1").is_empty(), "no pad, no flow");
}
