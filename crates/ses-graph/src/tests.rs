use std::collections::HashSet;
use std::sync::atomic::Ordering;

use super::*;
use crate::ids::{make_edge_id, split_edge_id};
use ses_ports::{Endpoint, Graph as _, GraphExt, NewEdge};

const THING: SpaceDecl = SpaceDecl::new(20, "thing");
const OTHER: SpaceDecl = SpaceDecl::new(21, "other");

fn open(dir: &tempfile::TempDir) -> GraphDb {
    let g = GraphDb::open(dir.path()).unwrap();
    g.declare(&[THING, OTHER]).unwrap();
    g
}

fn put(g: &GraphDb, space: SpaceDecl, text: &str) -> NodeRef {
    let node = g.alloc_node(space).unwrap();
    g.apply(vec![Op::put_json(node, &text).unwrap()]).unwrap();
    node
}

#[test]
fn edge_id_packing_round_trips_and_keeps_slot_in_low_bits() {
    for counter in [0u64, 1, 127, 128, 16383, 16384, 1 << 30, (1 << 49) + 12345] {
        for slot in [0u64, 1, 127, 128, 9000, SLOT_COUNT - 1] {
            let id = make_edge_id(counter, slot);
            assert_eq!(split_edge_id(id), (counter, slot));
            // What the engine's endpoint index keeps: 7 bits of each half.
            let kept = ((id & 0x7F) | (((id >> 32) & 0x7F) << 7)) as u64;
            assert_eq!(kept, slot);
        }
    }
}

#[test]
fn nodes_round_trip_and_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let a;
    {
        let g = open(&dir);
        a = put(&g, THING, "hello");
        assert_eq!(g.get_json::<String>(&a).unwrap().as_deref(), Some("hello"));
    }
    let g = open(&dir);
    assert_eq!(g.get_json::<String>(&a).unwrap().as_deref(), Some("hello"));
    g.apply(vec![Op::Delete { node: a }]).unwrap();
    assert!(g.get(&a).unwrap().is_none());
}

#[test]
fn updating_a_node_replaces_the_payload() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "one");
    g.apply(vec![Op::put_json(a, &"two").unwrap()]).unwrap();
    assert_eq!(g.get_json::<String>(&a).unwrap().as_deref(), Some("two"));
    assert_eq!(g.list(THING).unwrap().len(), 1);
}

#[test]
fn many_nodes_with_large_addresses_stay_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let mut nodes = HashSet::new();
    let mut ops = Vec::new();
    for i in 0..300 {
        let n = g.alloc_node(THING).unwrap();
        assert!(nodes.insert(n));
        ops.push(Op::put_json(n, &i).unwrap());
    }
    g.apply(ops).unwrap();
    assert_eq!(g.list(THING).unwrap().len(), 300);
    for n in &nodes {
        assert!(g.get(n).unwrap().is_some());
    }
}

#[test]
fn edges_link_filter_and_unlink() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "a");
    let b = put(&g, OTHER, "b");
    let c = put(&g, OTHER, "c");
    let ids = g
        .apply(vec![
            Op::Link(
                NewEdge::new(
                    "t.owns",
                    vec![Endpoint::new("owner", a), Endpoint::new("item", b)],
                )
                .attr("n", "1"),
            ),
            Op::Link(NewEdge::new(
                "t.sees",
                vec![Endpoint::new("viewer", a), Endpoint::new("item", c)],
            )),
        ])
        .unwrap();
    assert_eq!(ids.len(), 2);

    assert_eq!(g.edges_at(&a, None).unwrap().len(), 2);
    let owns = g.edges_at(&a, Some("t.owns")).unwrap();
    assert_eq!(owns.len(), 1);
    assert_eq!(owns[0].role("item"), Some(b));
    assert_eq!(owns[0].subject(), Some(a));
    assert_eq!(owns[0].attr("n"), Some("1"));
    assert_eq!(g.edges_at(&b, None).unwrap().len(), 1);

    g.apply(vec![Op::Unlink(ids[0])]).unwrap();
    assert!(g.edges_at(&a, Some("t.owns")).unwrap().is_empty());
    assert!(g.edges_at(&b, None).unwrap().is_empty());
    assert_eq!(g.edges_at(&a, None).unwrap().len(), 1);
}

#[test]
fn edge_update_changes_attributes_only() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "a");
    let b = put(&g, OTHER, "b");
    let id = g
        .apply(vec![Op::Link(
            NewEdge::new(
                "t.member",
                vec![Endpoint::new("a", a), Endpoint::new("b", b)],
            )
            .attr("manager", "false"),
        )])
        .unwrap()[0];
    let mut edge = g.edge(id).unwrap().unwrap();
    edge.attrs.insert("manager".into(), "true".into());
    g.apply(vec![Op::UpdateEdge(edge.clone())]).unwrap();
    assert_eq!(g.edge(id).unwrap().unwrap().attr("manager"), Some("true"));
    assert_eq!(g.edges_at(&a, None).unwrap().len(), 1);

    edge.endpoints.reverse();
    assert!(g.apply(vec![Op::UpdateEdge(edge)]).is_err());
}

#[test]
fn a_hub_node_keeps_every_edge_beyond_the_index_precision() {
    // The endpoint index keeps 7 bits per coordinate; naive sequential edge
    // ids would start overwriting each other after 128 edges at one node.
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let hub = put(&g, THING, "hub");
    let mut ops = Vec::new();
    let mut spokes = Vec::new();
    for i in 0..400 {
        let s = g.alloc_node(OTHER).unwrap();
        ops.push(Op::put_json(s, &i).unwrap());
        spokes.push(s);
    }
    g.apply(ops).unwrap();
    let links: Vec<Op> = spokes
        .iter()
        .map(|s| {
            Op::Link(NewEdge::new(
                "t.spoke",
                vec![Endpoint::new("s", *s), Endpoint::new("hub", hub)],
            ))
        })
        .collect();
    g.apply(links).unwrap();

    let at_hub = g.edges_at(&hub, Some("t.spoke")).unwrap();
    assert_eq!(at_hub.len(), 400);
    let found: HashSet<NodeRef> = at_hub.iter().filter_map(|e| e.role("s")).collect();
    assert_eq!(found.len(), 400);

    // And it still holds across batches and a restart.
    let extra = put(&g, OTHER, "late");
    g.apply(vec![Op::Link(NewEdge::new(
        "t.spoke",
        vec![Endpoint::new("s", extra), Endpoint::new("hub", hub)],
    ))])
    .unwrap();
    assert_eq!(g.edges_at(&hub, Some("t.spoke")).unwrap().len(), 401);
    drop(g);
    let g = open(&dir);
    assert_eq!(g.edges_at(&hub, Some("t.spoke")).unwrap().len(), 401);
    let before = g.next_counter.load(Ordering::SeqCst);
    assert!(
        before >= 401,
        "counter resumes past existing edges, got {before}"
    );
}

#[test]
fn a_failed_command_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let existing = put(&g, THING, "before");
    let fresh = g.alloc_node(OTHER).unwrap();
    let bogus_edge = Edge {
        id: EdgeId(999_999),
        kind: "t.x".into(),
        endpoints: vec![Endpoint::new("a", existing), Endpoint::new("b", fresh)],
        attrs: Default::default(),
    };
    let result = g.apply(vec![
        Op::put_json(existing, &"after").unwrap(),
        Op::put_json(fresh, &"new").unwrap(),
        Op::UpdateEdge(bogus_edge),
    ]);
    assert!(result.is_err());
    assert_eq!(
        g.get_json::<String>(&existing).unwrap().as_deref(),
        Some("before")
    );
    assert!(g.get(&fresh).unwrap().is_none());
}

#[test]
fn undeclared_spaces_and_clashing_ids_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let stranger = NodeRef::new(50, 5);
    assert!(g.apply(vec![Op::put_json(stranger, &1).unwrap()]).is_err());
    assert!(g.declare(&[SpaceDecl::new(20, "different")]).is_err());
    assert!(g.declare(&[SpaceDecl::new(99, "thing")]).is_err());
    assert!(g.declare(&[SpaceDecl::new(0, "zero")]).is_err());
    assert!(g.declare(&[SpaceDecl::new(127, "reserved")]).is_err());
    g.declare(&[THING]).unwrap();
}

#[test]
fn command_lock_is_reentrant() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let _held = g.command();
    let n = g.alloc_node(THING).unwrap();
    g.apply(vec![Op::put_json(n, &1).unwrap()]).unwrap();
}

#[test]
fn stress_membership_lookup_is_reliable() {
    use ses_ports::{Endpoint, Graph as _, NewEdge, Op, spaces};
    let dir = tempfile::tempdir().unwrap();
    let db = GraphDb::open(dir.path()).unwrap();
    db.declare(&[spaces::PERSON, spaces::PROJECT]).unwrap();
    let mut misses = Vec::new();
    for i in 0..400u32 {
        let person = db.alloc_node(spaces::PERSON).unwrap();
        let project = db.alloc_node(spaces::PROJECT).unwrap();
        db.apply(vec![
            Op::put_json(person, &i).unwrap(),
            Op::put_json(project, &i).unwrap(),
            Op::Link(
                NewEdge::new(
                    "project.member",
                    vec![
                        Endpoint::new("person", person),
                        Endpoint::new("project", project),
                    ],
                )
                .attr("manager", "true"),
            ),
        ])
        .unwrap();
        let found = db.edges_at(&project, Some("project.member")).unwrap();
        if !found.iter().any(|e| e.role("person") == Some(person)) {
            misses.push((i, found.len()));
        }
    }
    assert!(
        misses.is_empty(),
        "lookup missed {} of 400: {:?}",
        misses.len(),
        &misses[..misses.len().min(10)]
    );
}

#[test]
fn find_indexes_top_level_and_nested_scalars() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = g.alloc_node(THING).unwrap();
    g.apply(vec![Op::put_json(
        a,
        &serde_json::json!({ "code": "WCS101", "site": { "city": "Logan" } }),
    )
    .unwrap()])
    .unwrap();
    assert_eq!(g.find(THING, "code", "WCS101").unwrap(), vec![a]);
    assert_eq!(g.find(THING, "site.city", "Logan").unwrap(), vec![a]);
    assert!(g.find(THING, "code", "OTHER").unwrap().is_empty());
}

#[test]
fn versions_count_puts_and_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let a;
    {
        let g = open(&dir);
        let fresh = g.alloc_node(THING).unwrap();
        assert_eq!(g.version(&fresh).unwrap(), 0);
        a = put(&g, THING, "one");
        assert_eq!(g.version(&a).unwrap(), 1);
        g.apply(vec![Op::put_json(a, &"two").unwrap()]).unwrap();
        assert_eq!(g.version(&a).unwrap(), 2);
    }
    let g = open(&dir);
    assert_eq!(g.version(&a).unwrap(), 2);
    assert_eq!(g.get_json_versioned::<String>(&a).unwrap(), Some(("two".to_string(), 2)));
    // A version is not a findable field.
    assert!(g.find(THING, "ses.version", "2").unwrap().is_empty());
}

#[test]
fn expect_refuses_a_stale_write_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "one");
    let b = put(&g, THING, "b");
    // Someone else saves first.
    g.apply(vec![Op::put_json(a, &"theirs").unwrap()]).unwrap();
    let err = g
        .apply(vec![
            Op::put_json(b, &"b2").unwrap(),
            Op::Expect { node: a, version: 1 },
            Op::put_json(a, &"mine").unwrap(),
        ])
        .unwrap_err();
    assert!(matches!(err, GraphError::Stale(_)));
    assert_eq!(g.get_json::<String>(&a).unwrap().as_deref(), Some("theirs"));
    assert_eq!(g.get_json::<String>(&b).unwrap().as_deref(), Some("b"));
    // The current version goes through.
    g.apply(vec![Op::Expect { node: a, version: 2 }, Op::put_json(a, &"mine").unwrap()])
        .unwrap();
    assert_eq!(g.version(&a).unwrap(), 3);
    // Version 0 means "must not exist yet".
    let c = g.alloc_node(THING).unwrap();
    g.apply(vec![Op::Expect { node: c, version: 0 }, Op::put_json(c, &"new").unwrap()])
        .unwrap();
    assert!(g.apply(vec![Op::Expect { node: c, version: 0 }]).is_err());
}

#[test]
fn a_failed_command_puts_versions_back() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "one");
    let err = g.apply(vec![
        Op::put_json(a, &"two").unwrap(),
        Op::UpdateEdge(ses_ports::Edge {
            id: ses_ports::EdgeId(42),
            kind: "nope".into(),
            endpoints: vec![Endpoint::new("x", a), Endpoint::new("y", a)],
            attrs: Default::default(),
        }),
    ]);
    assert!(err.is_err());
    assert_eq!(g.get_json::<String>(&a).unwrap().as_deref(), Some("one"));
    assert_eq!(g.version(&a).unwrap(), 1);
}
