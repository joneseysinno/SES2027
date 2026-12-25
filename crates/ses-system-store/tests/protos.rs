//! Prototypes in the graph (ADR 0083): seed, round trip, instances with
//! values of their own, flags when a prototype changes, a connection as
//! an edge with a thing of its own, and a tweak saved as a variation.

use ses_graph::GraphDb;
use ses_ports::{Graph, NodeRef, Op, Principal, SesError, spaces};
use ses_system::{Level, ProtoRef, Source, Thing, ThingId, builtin_protos};
use ses_system_store::Store;
use ses_system_store::protos::{
    End, Gesture, connect, connections_at, draw, instantiate, load_proto, load_protos, made_from,
    out_of_date, overrides, save_as_variation, save_proto, seed, set_values, update_pin, values,
};

fn p(id: &str) -> ProtoRef {
    ProtoRef::new(id)
}

struct World {
    _dir: tempfile::TempDir,
    graph: GraphDb,
    project: NodeRef,
    who: Principal,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let graph = GraphDb::open(dir.path()).unwrap();
    graph
        .declare(&[spaces::PROJECT, spaces::PERSON, spaces::KIND_LIBRARY])
        .unwrap();
    let project = graph.alloc_node(spaces::PROJECT).unwrap();
    graph
        .apply(vec![Op::Put {
            node: project,
            payload: vec![0],
            tags: vec![],
        }])
        .unwrap();
    let who = Principal {
        person: NodeRef::new(spaces::PERSON.id, 1),
        name: String::new(),
        email: String::new(),
        roles: vec![ses_ports::Role::Admin],
    };
    World {
        _dir: dir,
        graph,
        project,
        who,
    }
}

/// Prototypes saved while a beam and a wall were still called systems
/// (before ADR 0136) read as what their kind is now; nothing is rewritten.
#[test]
fn a_prototype_saved_as_a_system_reads_as_its_kind() {
    let w = world();
    seed(&w.graph).unwrap();
    for (id, now) in [("generic/beam", Level::Element), ("generic/wall", Level::Assembly)] {
        let (mut old, _) = load_proto(&w.graph, &p(id)).unwrap().unwrap();
        old.level = Some(Level::System);
        let version = save_proto(&w.graph, &old).unwrap();
        let (read, at) = load_proto(&w.graph, &p(id)).unwrap().unwrap();
        assert_eq!((read.level, at), (Some(now), version), "{id}");
    }
}

#[test]
fn shipped_prototypes_seed_once_and_read_back_the_same() {
    let w = world();
    let n = seed(&w.graph).unwrap();
    let shipped = builtin_protos().unwrap();
    assert_eq!(n, shipped.protos.len());
    assert_eq!(seed(&w.graph).unwrap(), 0, "a second seed writes nothing");
    for (id, want) in &shipped.protos {
        let (got, v) = load_proto(&w.graph, id).unwrap().unwrap();
        assert_eq!(&got, want, "{id} round trip");
        assert_eq!(
            save_proto(&w.graph, want).unwrap(),
            v,
            "{id}: unchanged keeps its version"
        );
    }
    let back = load_protos(&w.graph).unwrap();
    assert_eq!(back, shipped);
}

#[test]
fn an_item_taken_out_is_gone_and_moves_the_version() {
    let w = world();
    seed(&w.graph).unwrap();
    let (mut wall, v1) = load_proto(&w.graph, &p("wall/wood-2x6-16"))
        .unwrap()
        .unwrap();
    wall.params.retain(|x| x.name != "field_nailing");
    wall.notes.pop();
    let v2 = save_proto(&w.graph, &wall).unwrap();
    assert!(v2 > v1);
    assert_eq!(load_proto(&w.graph, &wall.id).unwrap().unwrap().0, wall);
}

fn a_wall_and_a_floor(w: &World) -> (u64, ThingId, ThingId) {
    let store = Store::new(&w.graph);
    seed(&w.graph).unwrap();
    let (rev, wall) = instantiate(
        &store,
        &w.graph,
        &w.who,
        w.project,
        0,
        &p("wall/wood-2x6-16"),
        Thing::new("new:w1", "", Level::System),
    )
    .unwrap();
    let (rev, floor) = instantiate(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &p("floor/wood-diaphragm"),
        Thing::new("new:d1", "", Level::System),
    )
    .unwrap();
    (rev, wall, floor)
}

#[test]
fn a_thing_from_a_prototype_holds_only_its_own_values() {
    let w = world();
    let store = Store::new(&w.graph);
    let (rev, wall, _) = a_wall_and_a_floor(&w);
    let node: NodeRef = wall.as_str().parse().unwrap();
    let thing = store
        .load(&w.who, w.project)
        .unwrap()
        .model
        .get(&wall)
        .cloned()
        .unwrap();
    assert_eq!(thing.kind.as_str(), "wall");
    assert_eq!(thing.name, "Wall, 2x6 @ 16");
    let made = made_from(&w.graph, node).unwrap().unwrap();
    assert_eq!(made.proto, p("wall/wood-2x6-16"));
    assert!(made.pinned > 0);

    let rev = set_values(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &wall,
        &[("height".into(), Some("10'".into()))],
    )
    .unwrap();
    assert_eq!(overrides(&w.graph, node).unwrap().len(), 1);
    let vals = values(&w.graph, node, None).unwrap();
    let h = vals.iter().find(|v| v.name == "height").unwrap();
    assert_eq!(h.source, Source::Here);
    assert_eq!(
        vals.iter()
            .find(|v| v.name == "stud_height")
            .unwrap()
            .number(),
        Some(115.5)
    );
    assert!(matches!(
        set_values(
            &store,
            &w.graph,
            &w.who,
            w.project,
            rev,
            &wall,
            &[("colour".into(), Some("red".into()))]
        ),
        Err(SesError::Invalid(_))
    ));
    // A stale revision is refused.
    assert!(matches!(
        set_values(
            &store,
            &w.graph,
            &w.who,
            w.project,
            rev - 1,
            &wall,
            &[("height".into(), None)]
        ),
        Err(SesError::Conflict(_))
    ));
    set_values(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &wall,
        &[("height".into(), None)],
    )
    .unwrap();
    assert!(overrides(&w.graph, node).unwrap().is_empty());
}

#[test]
fn a_changed_prototype_flags_its_things_and_never_rewrites_them() {
    let w = world();
    let store = Store::new(&w.graph);
    let (rev, wall, _) = a_wall_and_a_floor(&w);
    let node: NodeRef = wall.as_str().parse().unwrap();
    assert!(
        out_of_date(&w.graph, &p("wall/wood-2x6-16"))
            .unwrap()
            .is_empty()
    );
    let (mut proto, _) = load_proto(&w.graph, &p("wall/wood-2x6-16"))
        .unwrap()
        .unwrap();
    proto
        .params
        .iter_mut()
        .find(|x| x.name == "spacing")
        .unwrap()
        .text = "12\"".into();
    save_proto(&w.graph, &proto).unwrap();
    let flagged = out_of_date(&w.graph, &p("wall/wood-2x6-16")).unwrap();
    assert_eq!(flagged.len(), 1);
    assert_eq!(flagged[0].thing, node);
    update_pin(&store, &w.graph, &w.who, w.project, rev, &wall).unwrap();
    assert!(
        out_of_date(&w.graph, &p("wall/wood-2x6-16"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_connection_is_an_edge_with_a_thing_of_its_own() {
    let w = world();
    let store = Store::new(&w.graph);
    let (rev, wall, floor) = a_wall_and_a_floor(&w);
    let detail = p("connection/floor-to-wall-top");
    // The wall's bottom is not a support top.
    let wrong = connect(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &detail,
        None,
        &[
            End {
                role: "$floor".into(),
                thing: floor.clone(),
                port: "edge".into(),
            },
            End {
                role: "$wall".into(),
                thing: wall.clone(),
                port: "bottom".into(),
            },
        ],
    );
    assert!(matches!(wrong, Err(SesError::Invalid(_))), "{wrong:?}");
    let half = connect(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &detail,
        None,
        &[End {
            role: "$floor".into(),
            thing: floor.clone(),
            port: "edge".into(),
        }],
    );
    assert!(matches!(half, Err(SesError::Invalid(_))));
    let (rev, conn) = connect(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &detail,
        None,
        &[
            End {
                role: "$floor".into(),
                thing: floor.clone(),
                port: "edge".into(),
            },
            End {
                role: "$wall".into(),
                thing: wall.clone(),
                port: "top".into(),
            },
        ],
    )
    .unwrap();
    let wall_node: NodeRef = wall.as_str().parse().unwrap();
    let at = connections_at(&w.graph, wall_node).unwrap();
    assert_eq!(at.len(), 1);
    assert_eq!(at[0].conn.to_string(), conn.as_str());
    assert_eq!(at[0].proto, Some(detail.clone()));
    assert!(
        at[0]
            .ends
            .iter()
            .any(|(r, _, port)| r == "$wall" && port == "top")
    );
    // The connection's own thing can take values like any other.
    set_values(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &conn,
        &[("clip_spacing".into(), Some("12\"".into()))],
    )
    .unwrap();
    let thing = store
        .load(&w.who, w.project)
        .unwrap()
        .model
        .get(&conn)
        .cloned()
        .unwrap();
    assert_eq!(thing.kind.as_str(), "connection");
    assert_eq!(thing.level, Level::Assembly);
}

#[test]
fn a_tweak_on_a_project_saves_to_the_library_as_a_variation() {
    let w = world();
    let store = Store::new(&w.graph);
    let (rev, wall, _) = a_wall_and_a_floor(&w);
    let node: NodeRef = wall.as_str().parse().unwrap();
    let rev = set_values(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &wall,
        &[("spacing".into(), Some("12\"".into()))],
    )
    .unwrap();
    let (_rev, _v) = save_as_variation(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &wall,
        &p("wall/wood-2x6-12"),
        "Wall, 2x6 @ 12",
    )
    .unwrap();
    assert_eq!(
        made_from(&w.graph, node).unwrap().unwrap().proto,
        p("wall/wood-2x6-12")
    );
    assert!(overrides(&w.graph, node).unwrap().is_empty());
    let vals = values(&w.graph, node, None).unwrap();
    let s = vals.iter().find(|v| v.name == "spacing").unwrap();
    assert_eq!(s.text, "12\"");
    assert_eq!(s.source, Source::Proto(p("wall/wood-2x6-12")));
    assert_eq!(
        vals.iter().find(|v| v.name == "height").unwrap().source,
        Source::Proto(p("wall/wood-2x6-16"))
    );
    let (var, _) = load_proto(&w.graph, &p("wall/wood-2x6-12"))
        .unwrap()
        .unwrap();
    assert_eq!(var.from, Some(p("wall/wood-2x6-16")));
    assert_eq!(var.params.len(), 1);
    assert!(!var.checked);
}

#[test]
fn a_path_drawn_on_a_level_makes_placed_runs_and_an_outline_a_prism() {
    use ses_units::Length;
    let w = world();
    let store = Store::new(&w.graph);
    seed(&w.graph).unwrap();
    // The level they are drawn on: a foundation 40 x 30 ft.
    let mut base = Thing::new("new:base", "foundation", Level::System);
    base.body = ses_system::Body::new_box(Length::feet(40), Length::feet(30), Length::feet(1));
    let saved = store
        .save(
            &w.who,
            w.project,
            0,
            Some(&ThingId::new("new:base")),
            &ses_system::Model { things: vec![base] },
            &[],
        )
        .unwrap();
    let level = saved.root.clone().unwrap();
    let ft = |n| Length::feet(n);
    let (rev, walls) = draw(
        &store,
        &w.graph,
        &w.who,
        w.project,
        saved.revision,
        &p("wall/wood-2x6-16"),
        &level,
        "top",
        None,
        &Gesture::Path(vec![[ft(0), ft(0)], [ft(24), ft(0)], [ft(24), ft(16)]]),
    )
    .unwrap();
    assert_eq!(walls.len(), 2);
    for t in &walls {
        let node: NodeRef = t.as_str().parse().unwrap();
        assert_eq!(
            made_from(&w.graph, node).unwrap().unwrap().proto,
            p("wall/wood-2x6-16")
        );
    }
    let (_, floors) = draw(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &p("floor/wood-diaphragm"),
        &level,
        "top",
        None,
        &Gesture::Outline(vec![
            [ft(0), ft(0)],
            [ft(24), ft(0)],
            [ft(24), ft(16)],
            [ft(0), ft(16)],
        ]),
    )
    .unwrap();
    let back = store.load(&w.who, w.project).unwrap();
    let kinds = ses_system::load(&w.graph).unwrap();
    let solved = ses_system::solve(&back.model, &kinds);
    assert!(solved.flags.is_empty(), "{:?}", solved.flags);
    let i = back.model.index(&walls[1]).unwrap();
    let floor = back.model.get(&floors[0]).unwrap();
    assert!(matches!(floor.body, ses_system::Body::Prism { .. }));
    assert_eq!(floor.body.sizes()[0], ft(24));
    // The second run starts at the corner, turned a quarter, a foot up
    // (on the level's top).
    let q = |l: Length| l.quanta();
    assert_eq!(solved.poses[i].pos, [q(ft(24)), 0, q(ft(1))]);
    assert_eq!(solved.bodies[i].sizes()[0], ft(16));
}

#[test]
fn a_snapshot_restores_deleted_things_with_their_ids_values_and_joins() {
    let w = world();
    let store = Store::new(&w.graph);
    let owned = [spaces::VALUE_SET.id];
    let (rev, wall, floor) = a_wall_and_a_floor(&w);
    let rev = set_values(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &wall,
        &[("height".into(), Some("10'".into()))],
    )
    .unwrap();
    let (rev, conn) = connect(
        &store,
        &w.graph,
        &w.who,
        w.project,
        rev,
        &p("connection/floor-to-wall-top"),
        None,
        &[
            End {
                role: "$floor".into(),
                thing: floor.clone(),
                port: "edge".into(),
            },
            End {
                role: "$wall".into(),
                thing: wall.clone(),
                port: "top".into(),
            },
        ],
    )
    .unwrap();
    let before = store.snapshot(&w.who, w.project, &owned).unwrap();
    assert_eq!(before.revision, rev);
    assert!(!before.edges.is_empty() && !before.nodes.is_empty());

    // Take the floor and its connection out (the wall is the root), and
    // take the wall's own height off.
    let wall_node: NodeRef = wall.as_str().parse().unwrap();
    let floor_node: NodeRef = floor.as_str().parse().unwrap();
    let now = store.load(&w.who, w.project).unwrap();
    let mut model = now.model.clone();
    model.things.retain(|t| t.id != floor && t.id != conn);
    let saved = store
        .save(
            &w.who,
            w.project,
            rev,
            now.root.as_ref(),
            &model,
            &now.flows,
        )
        .unwrap();
    let rev = set_values(
        &store,
        &w.graph,
        &w.who,
        w.project,
        saved.revision,
        &wall,
        &[("height".into(), None)],
    )
    .unwrap();
    assert!(store.load(&w.who, w.project).unwrap().model.get(&floor).is_none());
    assert!(connections_at(&w.graph, wall_node).unwrap().is_empty());
    assert!(overrides(&w.graph, wall_node).unwrap().is_empty());
    let after = store.snapshot(&w.who, w.project, &owned).unwrap();

    // Undo: the same ids come back with their values and the join.
    let rev = store.restore(&w.who, w.project, rev, &before, &owned).unwrap();
    let back = store.load(&w.who, w.project).unwrap();
    assert!(back.model.get(&floor).is_some(), "floor back with its id");
    assert!(back.model.get(&conn).is_some(), "connection back with its id");
    assert_eq!(
        made_from(&w.graph, floor_node).unwrap().unwrap().proto,
        p("floor/wood-diaphragm")
    );
    assert_eq!(connections_at(&w.graph, wall_node).unwrap().len(), 1);
    assert_eq!(
        overrides(&w.graph, wall_node).unwrap().get("height").map(String::as_str),
        Some("10'")
    );
    let again = store.snapshot(&w.who, w.project, &owned).unwrap();
    assert_eq!(again.model, before.model);
    let ids = |s: &ses_system_store::Snapshot| {
        let mut v: Vec<_> = s.edges.iter().map(|e| e.id).collect();
        v.sort();
        v
    };
    assert_eq!(ids(&again), ids(&before));
    assert_eq!(again.nodes, before.nodes);

    // Redo: back to the state without the floor.
    store.restore(&w.who, w.project, rev, &after, &owned).unwrap();
    assert!(store.load(&w.who, w.project).unwrap().model.get(&floor).is_none());
    assert!(connections_at(&w.graph, wall_node).unwrap().is_empty());
    assert!(overrides(&w.graph, wall_node).unwrap().is_empty());
}
