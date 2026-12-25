use std::collections::HashSet;
use std::time::Duration;

use super::*;
use ses_ports::{Endpoint, Graph as _, NewEdge};

/// Test payloads: any bytes do (the graph never reads them), so these
/// fixtures use JSON text, which is also what old ledgers held for the
/// migration tests.
trait PutTest {
    fn put_test<T: serde::Serialize>(node: NodeRef, value: &T) -> GraphResult<Op>;
}
impl PutTest for Op {
    fn put_test<T: serde::Serialize>(node: NodeRef, value: &T) -> GraphResult<Op> {
        Ok(Op::Put { node, payload: serde_json::to_vec(value).unwrap(), tags: Vec::new() })
    }
}
trait GetTest: ses_ports::Graph {
    fn get_test<T: serde::de::DeserializeOwned>(&self, node: &NodeRef) -> GraphResult<Option<T>> {
        Ok(self.get(node)?.map(|b| serde_json::from_slice(&b).unwrap()))
    }
    fn get_test_versioned<T: serde::de::DeserializeOwned>(
        &self,
        node: &NodeRef,
    ) -> GraphResult<Option<(T, u64)>> {
        Ok(self.get_test(node)?.map(|v| (v, self.version(node).unwrap())))
    }
}
impl<G: ses_ports::Graph + ?Sized> GetTest for G {}

const THING: SpaceDecl = SpaceDecl::new(20, "thing");
const OTHER: SpaceDecl = SpaceDecl::new(21, "other");

fn open(dir: &tempfile::TempDir) -> GraphDb {
    let g = GraphDb::open(dir.path()).unwrap();
    g.declare(&[THING, OTHER]).unwrap();
    g
}

fn put(g: &GraphDb, space: SpaceDecl, text: &str) -> NodeRef {
    let node = g.alloc_node(space).unwrap();
    g.apply(vec![Op::put_test(node, &text).unwrap()]).unwrap();
    node
}

#[test]
fn nodes_round_trip_and_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let a;
    {
        let g = open(&dir);
        a = put(&g, THING, "hello");
        assert_eq!(g.get_test::<String>(&a).unwrap().as_deref(), Some("hello"));
    }
    let g = open(&dir);
    assert_eq!(g.get_test::<String>(&a).unwrap().as_deref(), Some("hello"));
    g.apply(vec![Op::Delete { node: a }]).unwrap();
    assert!(g.get(&a).unwrap().is_none());
}

#[test]
fn updating_a_node_replaces_the_payload() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "one");
    g.apply(vec![Op::put_test(a, &"two").unwrap()]).unwrap();
    assert_eq!(g.get_test::<String>(&a).unwrap().as_deref(), Some("two"));
    assert_eq!(g.list(THING).unwrap().len(), 1);
}

#[test]
fn history_keeps_every_payload_since_the_last_delete() {
    let dir = tempfile::tempdir().unwrap();
    let a;
    {
        let g = open(&dir);
        a = put(&g, THING, "one");
        g.apply(vec![Op::put_test(a, &"two").unwrap()]).unwrap();
        g.apply(vec![Op::put_test(a, &"three").unwrap()]).unwrap();
    }
    let g = open(&dir);
    let texts = |g: &GraphDb| -> Vec<String> {
        g.history(&a)
            .unwrap()
            .iter()
            .map(|b| serde_json::from_slice(b).unwrap())
            .collect()
    };
    assert_eq!(texts(&g), ["one", "two", "three"], "survives reopen, oldest first");
    g.apply(vec![Op::Delete { node: a }]).unwrap();
    assert!(texts(&g).is_empty());
    g.apply(vec![Op::put_test(a, &"again").unwrap()]).unwrap();
    assert_eq!(texts(&g), ["again"], "a delete starts the history over");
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
        ops.push(Op::put_test(n, &i).unwrap());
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
fn a_hub_node_keeps_every_edge() {
    // Regression guard from the 0.4 era, when the endpoint index kept 7 bits
    // per coordinate and edges past 128 at one node collided.
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let hub = put(&g, THING, "hub");
    let mut ops = Vec::new();
    let mut spokes = Vec::new();
    for i in 0..400 {
        let s = g.alloc_node(OTHER).unwrap();
        ops.push(Op::put_test(s, &i).unwrap());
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
        Op::put_test(existing, &"after").unwrap(),
        Op::put_test(fresh, &"new").unwrap(),
        Op::UpdateEdge(bogus_edge),
    ]);
    assert!(result.is_err());
    assert_eq!(
        g.get_test::<String>(&existing).unwrap().as_deref(),
        Some("before")
    );
    assert!(g.get(&fresh).unwrap().is_none());
}

#[test]
fn undeclared_spaces_and_clashing_ids_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let stranger = NodeRef::new(50, 5);
    assert!(g.apply(vec![Op::put_test(stranger, &1).unwrap()]).is_err());
    assert!(g.declare(&[SpaceDecl::new(20, "different")]).is_err());
    assert!(g.declare(&[SpaceDecl::new(99, "thing")]).is_err());
    assert!(g.declare(&[SpaceDecl::new(0, "zero")]).is_err());
    assert!(g.declare(&[SpaceDecl::new(1000, "reserved")]).is_err());
    g.declare(&[SpaceDecl::new(127, "was_reserved_in_0_4")])
        .unwrap();
    g.declare(&[THING]).unwrap();
}

#[test]
fn command_lock_is_reentrant() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let _held = g.command();
    let n = g.alloc_node(THING).unwrap();
    g.apply(vec![Op::put_test(n, &1).unwrap()]).unwrap();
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
            Op::put_test(person, &i).unwrap(),
            Op::put_test(project, &i).unwrap(),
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
fn versions_count_puts_and_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let a;
    {
        let g = open(&dir);
        let fresh = g.alloc_node(THING).unwrap();
        assert_eq!(g.version(&fresh).unwrap(), 0);
        a = put(&g, THING, "one");
        assert_eq!(g.version(&a).unwrap(), 1);
        g.apply(vec![Op::put_test(a, &"two").unwrap()]).unwrap();
        assert_eq!(g.version(&a).unwrap(), 2);
    }
    let g = open(&dir);
    assert_eq!(g.version(&a).unwrap(), 2);
    assert_eq!(
        g.get_test_versioned::<String>(&a).unwrap(),
        Some(("two".to_string(), 2))
    );
}

#[test]
fn expect_refuses_a_stale_write_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "one");
    let b = put(&g, THING, "b");
    // Someone else saves first.
    g.apply(vec![Op::put_test(a, &"theirs").unwrap()]).unwrap();
    let err = g
        .apply(vec![
            Op::put_test(b, &"b2").unwrap(),
            Op::Expect {
                node: a,
                version: 1,
            },
            Op::put_test(a, &"mine").unwrap(),
        ])
        .unwrap_err();
    assert!(matches!(err, GraphError::Stale(_)));
    assert_eq!(g.get_test::<String>(&a).unwrap().as_deref(), Some("theirs"));
    assert_eq!(g.get_test::<String>(&b).unwrap().as_deref(), Some("b"));
    // The current version goes through.
    g.apply(vec![
        Op::Expect {
            node: a,
            version: 2,
        },
        Op::put_test(a, &"mine").unwrap(),
    ])
    .unwrap();
    assert_eq!(g.version(&a).unwrap(), 3);
    // Version 0 means "must not exist yet".
    let c = g.alloc_node(THING).unwrap();
    g.apply(vec![
        Op::Expect {
            node: c,
            version: 0,
        },
        Op::put_test(c, &"new").unwrap(),
    ])
    .unwrap();
    assert!(
        g.apply(vec![Op::Expect {
            node: c,
            version: 0
        }])
        .is_err()
    );
}

#[test]
fn a_failed_command_puts_versions_back() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "one");
    let err = g.apply(vec![
        Op::put_test(a, &"two").unwrap(),
        Op::UpdateEdge(ses_ports::Edge {
            id: ses_ports::EdgeId(42),
            kind: "nope".into(),
            endpoints: vec![Endpoint::new("x", a), Endpoint::new("y", a)],
            attrs: Default::default(),
        }),
    ]);
    assert!(err.is_err());
    assert_eq!(g.get_test::<String>(&a).unwrap().as_deref(), Some("one"));
    assert_eq!(g.version(&a).unwrap(), 1);
}

// ---- infinite-db conformance: what SES relies on from the 0.5 ledger ----

#[test]
fn ids_are_128_bit_and_print_as_space_dot_hex() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "x");
    let text = a.to_string();
    assert!(text.starts_with("20."));
    assert_eq!(text.len(), 3 + 32);
    assert_eq!(text.parse::<NodeRef>().unwrap(), a);
}

#[test]
fn a_crash_before_commit_leaves_nothing_behind() {
    use infinite_db::{Claim, Kind, NodeId, RevisionId, SpaceId};
    let dir = tempfile::tempdir().unwrap();
    let ghost = NodeRef::new(THING.id, 0xdead_beef);
    {
        let g = open(&dir);
        put(&g, THING, "kept");
        // Assert straight into the ledger and never commit, as if the
        // process died between assert and commit.
        let session = g.db.open_session().unwrap();
        g.db.assert_claim(
            &session,
            Claim::new(
                NodeId::from_raw(ghost.id),
                RevisionId::ZERO,
                SpaceId(THING.id as u64),
                Kind::new("ses.thing"),
            )
            .with_payload(b"\"ghost\"".to_vec()),
        )
        .unwrap();
        assert!(g.get(&ghost).unwrap().is_none(), "invisible before commit");
        std::mem::forget(session);
    }
    let g = open(&dir);
    assert!(g.get(&ghost).unwrap().is_none());
    assert_eq!(g.list(THING).unwrap().len(), 1);
}

#[test]
fn relationships_are_readable_right_after_every_apply() {
    // incident() lags commit without a seal; apply seals when links change.
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let hub = put(&g, THING, "hub");
    for i in 0..150 {
        let s = put(&g, OTHER, "s");
        let id = g
            .apply(vec![Op::Link(NewEdge::new(
                "t.r",
                vec![Endpoint::new("s", s), Endpoint::new("hub", hub)],
            ))])
            .unwrap()[0];
        assert_eq!(g.edges_at(&s, None).unwrap().len(), 1, "link {i}");
        assert_eq!(g.edges_at(&hub, None).unwrap().len(), i + 1);
        if i % 10 == 0 {
            g.apply(vec![Op::Unlink(id)]).unwrap();
            assert!(g.edges_at(&s, None).unwrap().is_empty(), "unlink {i}");
            g.apply(vec![Op::Link(NewEdge::new(
                "t.r",
                vec![Endpoint::new("s", s), Endpoint::new("hub", hub)],
            ))])
            .unwrap();
        }
    }
}

#[test]
fn everything_survives_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, gone, edge);
    {
        let g = open(&dir);
        a = put(&g, THING, "a");
        b = put(&g, OTHER, "b");
        gone = put(&g, THING, "gone");
        edge = g
            .apply(vec![
                Op::Link(
                    NewEdge::new("t.x", vec![Endpoint::new("a", a), Endpoint::new("b", b)])
                        .attr("k", "v"),
                ),
                Op::Delete { node: gone },
            ])
            .unwrap()[0];
        g.apply(vec![Op::put_test(a, &"a2").unwrap()]).unwrap();
    }
    let g = open(&dir);
    assert_eq!(g.get_test::<String>(&a).unwrap().as_deref(), Some("a2"));
    assert_eq!(g.version(&a).unwrap(), 2);
    assert!(g.get(&gone).unwrap().is_none());
    assert_eq!(g.version(&gone).unwrap(), 0);
    assert_eq!(g.list(THING).unwrap().len(), 1);
    let e = g.edge(edge).unwrap().unwrap();
    assert_eq!(e.attr("k"), Some("v"));
    assert_eq!(g.edges_at(&b, Some("t.x")).unwrap().len(), 1);
}

#[test]
fn delete_then_put_starts_the_version_again() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "one");
    g.apply(vec![Op::put_test(a, &"two").unwrap()]).unwrap();
    g.apply(vec![Op::Delete { node: a }]).unwrap();
    assert_eq!(g.version(&a).unwrap(), 0);
    assert!(g.list(THING).unwrap().is_empty());
    g.apply(vec![
        Op::Expect {
            node: a,
            version: 0,
        },
        Op::put_test(a, &"three").unwrap(),
    ])
    .unwrap();
    assert_eq!(g.version(&a).unwrap(), 1);
    assert_eq!(g.list(THING).unwrap().len(), 1);
}

#[test]
fn steps_in_one_command_see_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = g.alloc_node(THING).unwrap();
    let b = put(&g, OTHER, "b");
    // Put then Delete in one command: the node ends deleted.
    g.apply(vec![
        Op::put_test(a, &"tmp").unwrap(),
        Op::Delete { node: a },
    ])
    .unwrap();
    assert!(g.get(&a).unwrap().is_none());
    assert!(g.list(THING).unwrap().is_empty());
    // Link then Unlink of the same new edge cannot be named (its id is
    // returned only at the end), but Link + UpdateEdge on a stored edge can.
    let id = g
        .apply(vec![Op::Link(NewEdge::new(
            "t.y",
            vec![Endpoint::new("a", b), Endpoint::new("b", b)],
        ))])
        .unwrap()[0];
    let mut e = g.edge(id).unwrap().unwrap();
    e.attrs.insert("n".into(), "1".into());
    let mut e2 = e.clone();
    e2.attrs.insert("n".into(), "2".into());
    g.apply(vec![Op::UpdateEdge(e), Op::UpdateEdge(e2), Op::Unlink(id)])
        .unwrap();
    assert!(g.edge(id).unwrap().is_none());
    assert!(g.edges_at(&b, None).unwrap().is_empty());
}

#[test]
fn an_id_belongs_to_one_space() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "a");
    let clash = NodeRef::new(OTHER.id, a.id);
    assert!(g.apply(vec![Op::put_test(clash, &"b").unwrap()]).is_err());
    assert!(g.get(&clash).unwrap().is_none());
    assert_eq!(g.version(&clash).unwrap(), 0);
}

#[test]
fn session_logs_are_retired_as_commits_pile_up() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    for i in 0..25 {
        put(&g, THING, &i.to_string());
    }
    assert_eq!(g.list(THING).unwrap().len(), 25);
    let wals = std::fs::read_dir(dir.path().join(LEDGER_DIR).join("sessions"))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".wal")
        })
        .count();
    assert!(wals <= 2, "{wals} live session logs");
    drop(g);
    let g = open(&dir);
    assert_eq!(g.list(THING).unwrap().len(), 25);
}

#[test]
fn ten_thousand_nodes_list_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let n = 10_000;
    {
        let g = open(&dir);
        for chunk in 0..10 {
            let ops = (0..n / 10)
                .map(|i| {
                    let node = g.alloc_node(THING).unwrap();
                    Op::put_test(node, &serde_json::json!({ "i": chunk * 1000 + i })).unwrap()
                })
                .collect();
            g.apply(ops).unwrap();
        }
        assert_eq!(g.list(THING).unwrap().len(), n);
    }
    let started = std::time::Instant::now();
    let g = open(&dir);
    let opened = started.elapsed();
    let started = std::time::Instant::now();
    assert_eq!(g.list(THING).unwrap().len(), n);
    eprintln!(
        "10k nodes: reopen {opened:?}, list {:?}",
        started.elapsed()
    );
}

#[test]
fn link_as_uses_the_callers_id_and_only_rewrites_attrs() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let (a, b, c) = (put(&g, THING, "a"), put(&g, THING, "b"), put(&g, THING, "c"));
    let edge = ses_ports::Edge {
        id: EdgeId(0xC0DE),
        kind: "t.x".into(),
        endpoints: vec![Endpoint::new("s", a), Endpoint::new("o", b)],
        attrs: attrs([("k", "1")]),
    };
    let made = g.apply(vec![Op::LinkAs(edge.clone())]).unwrap();
    assert_eq!(made, vec![EdgeId(0xC0DE)]);
    // Same edge again: nothing created, nothing written.
    assert!(g.apply(vec![Op::LinkAs(edge.clone())]).unwrap().is_empty());
    let mut changed = edge.clone();
    changed.attrs = attrs([("k", "2")]);
    g.apply(vec![Op::LinkAs(changed)]).unwrap();
    assert_eq!(g.edge(EdgeId(0xC0DE)).unwrap().unwrap().attr("k"), Some("2"));
    let mut moved = edge;
    moved.endpoints[1].node = c;
    assert!(g.apply(vec![Op::LinkAs(moved)]).is_err());
    assert_eq!(g.edges_at(&b, None).unwrap().len(), 1);
}

#[test]
fn a_higraph_is_read_from_flat_relationships() {
    use ses_ports::lens::HigraphSpec;
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    // book ⊃ ch1 ⊃ s1, s2; set (blob) encloses book in region 7; s2 cites s1.
    let book = put(&g, THING, "book");
    let ch1 = put(&g, THING, "ch1");
    let s1 = put(&g, THING, "s1");
    let s2 = put(&g, THING, "s2");
    let set = put(&g, OTHER, "set");
    let stray = put(&g, THING, "stray");
    let inside = |item, parent| {
        Op::Link(NewEdge::new(
            "t.in",
            vec![Endpoint::new("item", item), Endpoint::new("in", parent)],
        ))
    };
    g.apply(vec![
        inside(ch1, book),
        inside(s1, ch1),
        inside(s2, ch1),
        Op::Link(NewEdge::new(
            "t.adopts",
            vec![Endpoint::new("set", set), Endpoint::new("book", book)],
        )),
        Op::Link(NewEdge::new(
            "t.cites",
            vec![Endpoint::new("by", s2), Endpoint::new("of", s1)],
        )),
        Op::Link(NewEdge::new(
            "t.ignored",
            vec![Endpoint::new("a", stray), Endpoint::new("b", s1)],
        )),
    ])
    .unwrap();
    let spec = HigraphSpec {
        spaces: vec![THING.id, OTHER.id],
        ..Default::default()
    }
    .nest("t.in", "in", "item")
    .member("t.adopts", "set", "book", 7)
    .link("t.cites");
    let v = g.higraph(&spec).unwrap();
    assert!(v.report.is_clean(), "{:?}", v.report);
    assert_eq!(v.parent_of(&s1), Some(ch1));
    assert_eq!(v.ancestors(&s2), vec![ch1, book]);
    assert_eq!(v.roots, vec![book]);
    let mut kids = vec![s1, s2];
    kids.sort();
    assert_eq!(v.children_of(&ch1), kids.as_slice());
    // Enclosure goes through nesting: the set encloses every section.
    for n in [book, ch1, s1, s2] {
        assert!(v.encloses(&set, &n), "{n}");
    }
    assert!(!v.encloses(&set, &stray));
    assert_eq!(v.regions.get(&7), Some(&vec![book]));
    assert_eq!(v.links.len(), 1);
    assert_eq!(v.links_at(&s1, Some("t.cites")).count(), 1);

    // A second container is reported, not repaired.
    g.apply(vec![inside(s1, book)]).unwrap();
    let v = g.higraph(&spec).unwrap();
    assert_eq!(v.report.unresolved, vec![s1]);
    assert_eq!(v.parent_of(&s1), None);
}

// --- records and tags (ADR 0036) -------------------------------------------

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct Client {
    #[n(0)]
    name: String,
    #[n(1)]
    email: String,
}

const EMAIL: u32 = ses_ports::Tag::FIRST_KEY;

impl ses_ports::Record for Client {
    fn tags(&self) -> Vec<ses_ports::Tag> {
        vec![ses_ports::Tag::text(EMAIL, &self.email)]
    }
}

#[test]
fn records_are_found_by_claim_tags_through_updates_deletes_and_reopen() {
    use ses_ports::{GraphExt, Tag};
    let dir = tempfile::tempdir().unwrap();
    let a;
    {
        let g = open(&dir);
        a = g.alloc_node(THING).unwrap();
        let rec = Client {
            name: "Acme".into(),
            email: "Office@Acme.com".into(),
        };
        g.apply(vec![Op::put_record(a, &rec).unwrap()]).unwrap();
        assert_eq!(g.find_tag(THING, Tag::text(EMAIL, "office@acme.com")).unwrap(), vec![a]);
        assert_eq!(g.get_record::<Client>(&a).unwrap(), Some(rec));
        // The payload is CBOR with no field names in it.
        let bytes = g.get(&a).unwrap().unwrap();
        assert!(ses_ports::cbor::is_cbor(&bytes));
        assert!(!bytes.windows(5).any(|w| w == b"email"));

        let rec = Client {
            name: "Acme".into(),
            email: "billing@acme.com".into(),
        };
        g.apply(vec![Op::put_record(a, &rec).unwrap()]).unwrap();
        assert!(g.find_tag(THING, Tag::text(EMAIL, "office@acme.com")).unwrap().is_empty());
        assert_eq!(g.find_tag(THING, Tag::text(EMAIL, "billing@acme.com")).unwrap(), vec![a]);
        assert!(g.find_tag(OTHER, Tag::text(EMAIL, "billing@acme.com")).unwrap().is_empty());
    }
    // Rebuilt at open from the claims' tags alone.
    let g = open(&dir);
    assert_eq!(g.find_tag(THING, Tag::text(EMAIL, "billing@acme.com")).unwrap(), vec![a]);
    assert_eq!(g.list_records::<Client>(THING).unwrap().len(), 1);
    g.apply(vec![Op::Delete { node: a }]).unwrap();
    assert!(g.find_tag(THING, Tag::text(EMAIL, "billing@acme.com")).unwrap().is_empty());
}

#[test]
fn reserved_tag_keys_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = g.alloc_node(THING).unwrap();
    let err = g
        .apply(vec![Op::Put {
            node: a,
            payload: vec![1],
            tags: vec![ses_ports::Tag::number(1, 5)],
        }])
        .unwrap_err();
    assert!(err.to_string().contains("reserved"), "{err}");
}

// --- copy-and-convert (ADR 0036) -------------------------------------------

#[derive(serde::Serialize, serde::Deserialize)]
struct OldClient {
    name: String,
    email: String,
}

fn convert_client(_: NodeRef, bytes: &[u8]) -> Result<ses_ports::migrate::Converted, String> {
    ses_ports::migrate::Converter::check::<OldClient, Client>(
        bytes,
        |o| Client {
            name: o.name,
            email: o.email,
        },
        |r| OldClient {
            name: r.name.clone(),
            email: r.email.clone(),
        },
    )
}

#[test]
fn copy_convert_replays_history_converts_json_and_keeps_ids_and_links() {
    use ses_ports::migrate::Converter;
    use ses_ports::{GraphExt, Tag};
    let old_dir = tempfile::tempdir().unwrap();
    let new_dir = tempfile::tempdir().unwrap();
    let (a, b, gone, other, edge);
    {
        let g = open(&old_dir);
        a = g.alloc_node(THING).unwrap();
        b = g.alloc_node(THING).unwrap();
        gone = g.alloc_node(THING).unwrap();
        other = put(&g, OTHER, "kept as is");
        let j = |n: &str, e: &str| serde_json::json!({ "name": n, "email": e });
        g.apply(vec![Op::put_test(a, &j("A", "a@x.co")).unwrap()]).unwrap();
        g.apply(vec![Op::put_test(a, &j("A2", "a@x.co")).unwrap()]).unwrap();
        g.apply(vec![
            Op::put_test(b, &j("B", "b@x.co")).unwrap(),
            Op::put_test(gone, &j("G", "g@x.co")).unwrap(),
        ])
        .unwrap();
        edge = g
            .apply(vec![Op::Link(NewEdge::new(
                "thing.knows",
                vec![Endpoint::new("from", a), Endpoint::new("to", other)],
            ))])
            .unwrap()[0];
        let dead = g
            .apply(vec![Op::Link(NewEdge::new(
                "thing.knows",
                vec![Endpoint::new("from", b), Endpoint::new("to", other)],
            ))])
            .unwrap()[0];
        g.apply(vec![Op::Unlink(dead)]).unwrap();
        g.apply(vec![Op::Delete { node: gone }]).unwrap();
        // Already a record: copied as it is, tags included.
        g.apply(vec![Op::put_record(b, &Client { name: "B2".into(), email: "b@x.co".into() }).unwrap()])
            .unwrap();
    }
    let conv = [Converter {
        space: THING,
        convert: convert_client,
    }];
    let report = migrate::copy_convert(old_dir.path(), new_dir.path(), &[THING, OTHER], &conv).unwrap();
    assert_eq!(report.spaces[&THING.id].converted, 4, "{report}");
    assert_eq!(report.spaces[&THING.id].live, 2);
    assert_eq!(report.live_links, 1);
    let problems = migrate::verify(old_dir.path(), new_dir.path(), &[THING, OTHER], &[THING]).unwrap();
    assert!(problems.is_empty(), "{problems:?}");

    let g = open(&new_dir);
    assert_eq!(g.version(&a).unwrap(), 2, "every revision kept");
    assert_eq!(g.history(&a).unwrap().len(), 2);
    assert!(g.history(&a).unwrap().iter().all(|p| ses_ports::cbor::is_cbor(p)));
    assert_eq!(g.get_record::<Client>(&a).unwrap().unwrap().name, "A2");
    assert_eq!(g.version(&b).unwrap(), 2);
    assert_eq!(g.get(&gone).unwrap(), None);
    assert_eq!(g.get(&other).unwrap(), Some(b"\"kept as is\"".to_vec()));
    assert_eq!(g.edge(edge).unwrap().unwrap().role("to"), Some(other), "same edge id");
    assert_eq!(g.edges_at(&b, None).unwrap().len(), 0);
    let mut found = g.find_tag(THING, Tag::text(EMAIL, "a@x.co")).unwrap();
    found.sort();
    assert_eq!(found, vec![a]);
    assert!(migrate::json_left(&g, &[THING]).unwrap().is_empty());

    // A second run never writes over a ledger.
    assert!(migrate::copy_convert(old_dir.path(), new_dir.path(), &[THING, OTHER], &conv).is_err());
}

#[test]
fn a_conversion_that_would_lose_data_stops_the_migration() {
    use ses_ports::migrate::{Converted, Converter};
    fn lossy(_: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
        Converter::check::<OldClient, Client>(
            bytes,
            |o| Client {
                name: o.name,
                email: String::new(),
            },
            |r| OldClient {
                name: r.name.clone(),
                email: r.email.clone(),
            },
        )
    }
    let old_dir = tempfile::tempdir().unwrap();
    let new_dir = tempfile::tempdir().unwrap();
    {
        let g = open(&old_dir);
        let a = g.alloc_node(THING).unwrap();
        g.apply(vec![Op::put_test(a, &serde_json::json!({"name": "A", "email": "a@x.co"})).unwrap()])
            .unwrap();
    }
    let err = migrate::copy_convert(
        old_dir.path(),
        new_dir.path(),
        &[THING, OTHER],
        &[Converter { space: THING, convert: lossy }],
    )
    .unwrap_err();
    assert!(err.to_string().contains("would change the record"), "{err}");
}

#[test]
fn an_id_stays_with_its_space_even_after_a_delete() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let a = put(&g, THING, "mine");
    let stolen = NodeRef::new(OTHER.id, a.id);

    // Live in THING: OTHER may not take the id, and reads it as version 0.
    assert!(g.apply(vec![Op::put_test(stolen, &"theirs").unwrap()]).is_err());
    assert_eq!(g.version(&stolen).unwrap(), 0);

    // Deleted in THING: still THING's for life.
    g.apply(vec![Op::Delete { node: a }]).unwrap();
    assert!(g.apply(vec![Op::put_test(stolen, &"theirs").unwrap()]).is_err());
    assert_eq!(g.version(&stolen).unwrap(), 0);

    // THING itself may bring it back, and counts from the delete.
    g.apply(vec![Op::put_test(a, &"back").unwrap()]).unwrap();
    assert_eq!(g.version(&a).unwrap(), 1);
    assert!(g.apply(vec![Op::put_test(stolen, &"theirs").unwrap()]).is_err());
}

#[test]
fn a_pinned_read_keeps_one_moment() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let hub = put(&g, THING, "hub");
    let a = put(&g, OTHER, "a");
    g.apply(vec![Op::Link(NewEdge::new(
        "has",
        vec![Endpoint::new("whole", hub), Endpoint::new("part", a)],
    ))])
    .unwrap();

    let pinned = g.pinned().unwrap();

    // Later commits: edit a, add b and a second edge, delete hub's payload.
    g.apply(vec![Op::put_test(a, &"a2").unwrap()]).unwrap();
    let b = put(&g, OTHER, "b");
    g.apply(vec![Op::Link(NewEdge::new(
        "has",
        vec![Endpoint::new("whole", hub), Endpoint::new("part", b)],
    ))])
    .unwrap();
    g.apply(vec![Op::Delete { node: hub }]).unwrap();

    // The pinned view still sees the first moment.
    assert_eq!(pinned.get_test::<String>(&a).unwrap().as_deref(), Some("a"));
    assert_eq!(pinned.version(&a).unwrap(), 1);
    assert!(pinned.get(&b).unwrap().is_none());
    assert!(pinned.get(&hub).unwrap().is_some());
    assert_eq!(pinned.edges_at(&hub, Some("has")).unwrap().len(), 1);
    assert_eq!(pinned.list(OTHER).unwrap().len(), 1);
    let parts = ses_ports::GraphExt::neighbors(pinned.as_ref(), &hub, "has", "part").unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].0, a);

    // Live reads see now.
    assert_eq!(g.version(&a).unwrap(), 2);
    assert_eq!(g.list(OTHER).unwrap().len(), 2);
    assert!(g.get(&hub).unwrap().is_none());

    // A pinned view never writes.
    assert!(pinned.apply(vec![Op::put_test(a, &"no").unwrap()]).is_err());
    assert!(pinned.alloc_node(THING).is_err());
}

#[test]
fn threads_can_share_one_pinned_read() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let hub = put(&g, THING, "hub");
    let mut ops = Vec::new();
    let mut parts = Vec::new();
    for i in 0..64 {
        let p = g.alloc_node(OTHER).unwrap();
        ops.push(Op::put_test(p, &format!("part {i}")).unwrap());
        ops.push(Op::Link(NewEdge::new(
            "has",
            vec![Endpoint::new("whole", hub), Endpoint::new("part", p)],
        )));
        parts.push(p);
    }
    g.apply(ops).unwrap();
    let pinned = g.pinned().unwrap();
    let seen: usize = std::thread::scope(|s| {
        let handles: Vec<_> = parts
            .chunks(16)
            .map(|chunk| {
                let view = pinned.as_ref();
                s.spawn(move || {
                    view.get_many(chunk)
                        .unwrap()
                        .into_iter()
                        .filter(Option::is_some)
                        .count()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert_eq!(seen, 64);
}

#[test]
fn as_of_reads_everything_at_that_copy() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let hub = put(&g, THING, "v1");
    let a = put(&g, OTHER, "a");
    g.apply(vec![Op::Link(NewEdge::new(
        "has",
        vec![Endpoint::new("whole", hub), Endpoint::new("part", a)],
    ))])
    .unwrap();
    g.apply(vec![Op::put_test(hub, &"v2").unwrap()]).unwrap();
    let edge = g.edges_at(&hub, Some("has")).unwrap()[0].id;
    g.apply(vec![Op::Unlink(edge)]).unwrap();

    let copies = Graph::history_claims(&g, &hub).unwrap();
    assert_eq!(copies.len(), 2);
    let first = g.as_of(&copies[0]).unwrap();
    assert_eq!(first.get_test::<String>(&hub).unwrap().as_deref(), Some("v1"));
    // The edge came after v1.
    assert!(first.edges_at(&hub, Some("has")).unwrap().is_empty());
    let second = g.as_of(&copies[1]).unwrap();
    assert_eq!(second.get_test::<String>(&hub).unwrap().as_deref(), Some("v2"));
    assert_eq!(second.edges_at(&hub, Some("has")).unwrap().len(), 1);
    assert!(g.edges_at(&hub, Some("has")).unwrap().is_empty());
}

#[test]
fn as_of_still_reads_when_the_commit_log_lost_the_record() {
    // Production ledger, 2026-12-21: `commits.bin` kept only sessions 57–58
    // after the older WALs had already been retired, so `cut_for_revision`
    // failed and the criteria page returned 500. `as_of` rebuilds a ceiling
    // from later claims of the same save (ADR 0122).
    let dir = tempfile::tempdir().unwrap();
    let hub;
    let part;
    {
        let g = open(&dir);
        hub = g.alloc_node(THING).unwrap();
        part = g.alloc_node(OTHER).unwrap();
        g.apply(vec![
            Op::put_test(hub, &"v1").unwrap(),
            Op::put_test(part, &"a").unwrap(),
        ])
        .unwrap();
        std::thread::sleep(Duration::from_millis(800));
        g.apply(vec![
            Op::put_test(hub, &"v2").unwrap(),
            Op::put_test(part, &"b").unwrap(),
        ])
        .unwrap();
        std::thread::sleep(Duration::from_millis(800));
        g.apply(vec![Op::put_test(part, &"c").unwrap()]).unwrap();
        // Enough commits that the engine retires the session WALs, so open
        // cannot rebuild the missing commit records from them.
        for i in 0..25 {
            put(&g, THING, &format!("pad{i}"));
        }
    }
    forget_commit_log(&dir);
    let g = open(&dir);
    let copies = Graph::history_claims(&g, &hub).unwrap();
    assert_eq!(copies.len(), 2);
    let first = g.as_of(&copies[0]).expect("as_of survives a missing commit");
    assert_eq!(first.get_test::<String>(&hub).unwrap().as_deref(), Some("v1"));
    assert_eq!(first.get_test::<String>(&part).unwrap().as_deref(), Some("a"));
    let second = g.as_of(&copies[1]).expect("as_of survives a missing commit");
    assert_eq!(second.get_test::<String>(&hub).unwrap().as_deref(), Some("v2"));
    assert_eq!(second.get_test::<String>(&part).unwrap().as_deref(), Some("b"));
}

fn forget_commit_log(dir: &tempfile::TempDir) {
    let ledger = dir.path().join(LEDGER_DIR);
    // Drop the checkpoint floor so a short `commits.bin` is a missing log,
    // not "corrupt below its checkpointed length".
    let _ = std::fs::remove_file(ledger.join("meta").join("checkpoint.bin"));
    std::fs::write(ledger.join("meta").join("commits.bin"), b"IDB_CMT4").unwrap();
    if let Ok(sessions) = std::fs::read_dir(ledger.join("sessions")) {
        for entry in sessions.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[test]
fn stamps_move_only_when_their_space_changes() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let t0 = g.stamp(THING.id).unwrap();
    let o0 = g.stamp(OTHER.id).unwrap();

    let a = put(&g, THING, "a");
    let t1 = g.stamp(THING.id).unwrap();
    assert_ne!(t1, t0);
    assert_eq!(g.stamp(OTHER.id).unwrap(), o0, "a Put in THING leaves OTHER alone");

    // A relationship moves the stamp of every space it has an end in.
    let b = put(&g, OTHER, "b");
    let o1 = g.stamp(OTHER.id).unwrap();
    g.apply(vec![Op::Link(NewEdge::new(
        "has",
        vec![Endpoint::new("whole", a), Endpoint::new("part", b)],
    ))])
    .unwrap();
    let t2 = g.stamp(THING.id).unwrap();
    assert_ne!(t2, t1);
    assert_ne!(g.stamp(OTHER.id).unwrap(), o1);

    // A failed command and a no-op leave stamps as they were.
    let _ = g.apply(vec![Op::Expect { node: a, version: 99 }]);
    g.apply(vec![Op::Delete { node: g.alloc_node(THING).unwrap() }]).unwrap();
    assert_eq!(g.stamp(THING.id).unwrap(), t2);

    // Another handle on the same ledger never shares stamps.
    drop(g);
    let again = open(&dir);
    assert_ne!(again.stamp(THING.id).unwrap().graph, t2.graph);
    // A pinned view cannot promise anything about later commits.
    assert!(again.pinned().unwrap().stamp(THING.id).is_none());
}

#[test]
fn derived_values_rebuild_only_after_their_space_changes() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    put(&g, THING, "one");
    let cache: ses_ports::Derived<usize> = ses_ports::Derived::new();
    let builds = std::sync::atomic::AtomicUsize::new(0);
    let count = |graph: &dyn ses_ports::Graph| {
        builds.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(graph.list(THING)?.len())
    };
    assert_eq!(*cache.get(&g, &[THING.id], count).unwrap(), 1);
    assert_eq!(*cache.get(&g, &[THING.id], count).unwrap(), 1);
    put(&g, OTHER, "elsewhere");
    assert_eq!(*cache.get(&g, &[THING.id], count).unwrap(), 1);
    assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 1);
    put(&g, THING, "two");
    assert_eq!(*cache.get(&g, &[THING.id], count).unwrap(), 2);
    assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn the_commit_feed_names_touched_nodes_and_survives_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, cursor);
    {
        let g = open(&dir);
        a = put(&g, THING, "a");
        cursor = g.commits_after(None).unwrap().cursor;
        b = put(&g, OTHER, "b");
        let since = g.commits_after(Some(&cursor)).unwrap();
        assert!(!since.reset);
        assert_eq!(since.touched, vec![b]);
        // Nothing new after the new cursor.
        assert!(g.commits_after(Some(&since.cursor)).unwrap().touched.is_empty());
    }
    // A new server on the same ledger reads on from the old cursor.
    let g = open(&dir);
    let woke = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = woke.clone();
    g.on_commit(std::sync::Arc::new(move || {
        w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    let id = g
        .apply(vec![Op::Link(NewEdge::new(
            "has",
            vec![Endpoint::new("whole", a), Endpoint::new("part", b)],
        ))])
        .unwrap()[0];
    let since = g.commits_after(Some(&cursor)).unwrap();
    assert!(!since.reset, "an old cursor must keep reading after a reopen");
    let mut want = vec![a, b];
    want.sort();
    assert_eq!(since.touched, want);
    // An unlink names the ends it had.
    let before = since.cursor;
    g.apply(vec![Op::Unlink(id)]).unwrap();
    let mut got = g.commits_after(Some(&before)).unwrap().touched;
    got.sort();
    assert_eq!(got, want);
    assert_eq!(woke.load(std::sync::atomic::Ordering::SeqCst), 2);
    // Garbage or another ledger's cursor resets.
    assert!(g.commits_after(Some("nonsense")).unwrap().reset);
    assert!(g.commits_after(Some("ffff.ffffffffffffffffffff")).unwrap().reset);
}

#[test]
fn a_long_catch_up_comes_in_pages_not_a_reset() {
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let cursor = g.commits_after(None).unwrap().cursor;
    let mut ops = Vec::new();
    for _ in 0..20_005 {
        let node = g.alloc_node(THING).unwrap();
        ops.push(Op::Put { node, payload: b"x".to_vec(), tags: Vec::new() });
    }
    g.apply(ops).unwrap();
    // The first page stops at the limit and says more are waiting ...
    let first = g.commits_after(Some(&cursor)).unwrap();
    assert!(!first.reset && first.more);
    assert_eq!(first.touched.len(), 20_000);
    // ... and the next page, from where the stream stopped, has the rest.
    let rest = g.commits_after(Some(&first.cursor)).unwrap();
    assert!(!rest.reset && !rest.more);
    assert_eq!(rest.touched.len(), 5);
    assert!(rest.touched.iter().all(|n| !first.touched.contains(n)));
}

// infinite-db 0.7.0, tried on SES's own claims (feedback F-17 to F-23).

/// Everything a ledger says as of each past copy of `nodes`.
fn past(g: &GraphDb, nodes: &[NodeRef]) -> Vec<(Vec<Option<Vec<u8>>>, Vec<usize>)> {
    let mut out = Vec::new();
    for node in nodes {
        for copy in Graph::history_claims(g, node).unwrap() {
            let then = g.as_of(&copy).unwrap();
            out.push((
                then.get_many(nodes).unwrap(),
                nodes.iter().map(|n| then.edges_at(n, None).unwrap().len()).collect(),
            ));
        }
    }
    out
}

#[test]
fn a_backfill_gives_the_exact_history_back() {
    let dir = tempfile::tempdir().unwrap();
    let (nodes, exact);
    {
        let g = open(&dir);
        let hub = g.alloc_node(THING).unwrap();
        let parts: Vec<_> = (0..3).map(|_| g.alloc_node(OTHER).unwrap()).collect();
        for save in 0..12 {
            let mut ops = vec![Op::put_test(hub, &format!("hub {save}")).unwrap()];
            for part in parts.iter().take(save % 4) {
                ops.push(Op::put_test(*part, &format!("part {save}")).unwrap());
                ops.push(Op::Link(NewEdge::new(
                    "has",
                    vec![Endpoint::new("whole", hub), Endpoint::new("part", *part)],
                )));
            }
            g.apply(ops).unwrap();
            std::thread::sleep(Duration::from_millis(60));
        }
        nodes = [vec![hub], parts].concat();
        exact = past(&g, &nodes);
    }
    forget_commit_log(&dir);
    let g = open(&dir);
    let engine = g.db.inner();
    let missing = engine.unrecorded_claims().unwrap();
    assert!(!missing.is_empty());
    let spans = engine.guess_commit_spans(Duration::from_millis(40)).unwrap();
    assert_eq!(spans.len(), 12);
    engine.record_past_commits(spans).unwrap();
    assert!(engine.unrecorded_claims().unwrap().is_empty());
    assert_eq!(past(&g, &nodes), exact);
    drop(g);
    assert_eq!(past(&open(&dir), &nodes), exact, "and after a reopen");
}

#[test]
fn a_commit_note_does_not_reach_the_change_feed_as_a_node() {
    use infinite_db::CommitNote;
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let node = put(&g, THING, "one");
    let cursor = g.commits_after(None).unwrap().cursor;
    let id = {
        let session = g.db.open_session().unwrap();
        let claim = claims::node_claim(&node, "thing", b"two".to_vec(), &[]);
        g.db.assert_claim(&session, claim).unwrap();
        let note = CommitNote::new(b"aj: retyped".to_vec());
        g.db.commit_with(&session, &note).unwrap().1
    };
    assert_eq!(g.commits_after(Some(&cursor)).unwrap().touched, vec![node]);
    let last = Graph::history_claims(&g, &node).unwrap().pop().unwrap();
    let revision = infinite_db::RevisionId::from_stamp(infinite_db::HlcStamp::unpack(last.revision));
    let found = g
        .db
        .inner()
        .commit_note(infinite_db::SessionId(last.session), revision)
        .unwrap()
        .expect("the save has its note");
    assert_eq!((found.id, found.note.payload.as_slice()), (id, &b"aj: retyped"[..]));
}

#[test]
fn a_filtered_feed_sees_one_kind_of_link_come_and_go() {
    use infinite_db::{FeedFilter, Kind};
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let (a, b) = (put(&g, THING, "a"), put(&g, OTHER, "b"));
    let from = g.db.read().version_vector().clone();
    let link = |kind: &str| {
        let ends = vec![Endpoint::new("whole", a), Endpoint::new("part", b)];
        g.apply(vec![Op::Link(NewEdge::new(kind, ends))]).unwrap()[0]
    };
    let approval = link("approves");
    link("has");
    put(&g, THING, "unrelated");
    g.apply(vec![Op::Unlink(approval)]).unwrap();
    let kind = Kind::new(format!("{}approves", claims::LINK_KIND_PREFIX));
    let mut feed = g
        .db
        .inner()
        .subscribe_where(&from, FeedFilter::kinds([kind]))
        .unwrap();
    let seen: Vec<_> = feed.next_chunk(100).iter().map(|c| (c.id().raw(), c.tombstone())).collect();
    assert_eq!(seen, vec![(approval.0, false), (approval.0, true)]);
}

#[test]
fn ses_reads_answer_on_a_branch_and_leave_main_alone() {
    use infinite_db::ReadView;
    use infinite_db::merge::MergeStrategy;
    let dir = tempfile::tempdir().unwrap();
    let g = open(&dir);
    let (a, gone) = (put(&g, THING, "a"), put(&g, THING, "gone"));
    let b = put(&g, OTHER, "b");
    g.apply(vec![Op::Delete { node: gone }]).unwrap();
    let engine = g.db.inner();
    let branch = engine.fork_branch("what if", Default::default()).unwrap();
    let link = Edge {
        id: EdgeId(77),
        kind: "has".into(),
        endpoints: vec![Endpoint::new("whole", a), Endpoint::new("part", b)],
        attrs: Default::default(),
    };
    {
        let mut session = engine.open_branch_session(branch).unwrap();
        session
            .assert_claim(claims::node_claim(&a, "thing", b"a2".to_vec(), &[]))
            .unwrap();
        session.assert_claim(claims::link_claim(&link)).unwrap();
        session.commit().unwrap();
    }
    let what_if = engine.branch_view(branch).unwrap();
    let view = ReadView::Branch(&what_if);
    assert_eq!(g.payload_at(&a, view).as_deref(), Some(&b"a2"[..]));
    assert_eq!(g.edges_at_view(&a, Some("has"), view).unwrap(), vec![link.clone()]);
    assert_eq!(g.list_at(THING, view).unwrap().len(), 1);
    assert_eq!(g.history_claims_at(&a, view).len(), 2);
    let spec = ses_ports::lens::HigraphSpec {
        spaces: vec![THING.id, OTHER.id],
        ..Default::default()
    }
    .nest("has", "whole", "part");
    let loaded = infinite_db_reader::EndScopeSource::load_branch(
        &g.db,
        &what_if,
        &lens::node_scopes(&spec),
    )
    .unwrap();
    let nested = lens::build(&spec, &loaded).unwrap();
    assert_eq!(nested.children.get(&a), Some(&vec![b]));
    assert_eq!(g.higraph(&spec).unwrap().children.get(&a), None);
    // Main has not moved, and the feed has nothing to say.
    assert_eq!(g.version(&a).unwrap(), 1);
    assert!(g.edges_at(&a, None).unwrap().is_empty());

    let merged = engine.merge_branch(branch, MergeStrategy::Interactive).unwrap();
    assert!(merged.conflicts.is_empty());
    assert_eq!(g.get(&a).unwrap().as_deref(), Some(&b"a2"[..]));
    assert_eq!(g.edges_at(&a, Some("has")).unwrap(), vec![link]);
    assert!(g.get(&gone).unwrap().is_none(), "a merge keeps main's deletes");
}

/// Moving bytes out of records must not move the past (ADR 0198).
#[test]
fn a_rewrite_changes_what_it_is_told_to_and_keeps_every_past_save() {
    use crate::keys::LedgerKey;
    use crate::rewrite::{Outcome, rewrite};
    let outside = tempfile::tempdir().unwrap();
    let key = LedgerKey::create(&outside.path().join("key")).unwrap();
    for key in [None, Some(&key)] {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            let g = GraphDb::open_with(dir.path(), key).unwrap();
            g.declare(&[THING, OTHER]).unwrap();
            g
        };
        let mut nodes = Vec::new();
        // Three server starts: three sessions.
        for start in 0..3 {
            let g = open();
            if nodes.is_empty() {
                nodes.push(g.alloc_node(THING).unwrap());
                nodes.extend((0..3).map(|_| g.alloc_node(OTHER).unwrap()));
            }
            for save in 0..5 {
                let mut ops = vec![Op::put_test(nodes[0], &format!("hub {start} {save}")).unwrap()];
                for part in &nodes[1..1 + save % 4] {
                    ops.push(Op::Put { node: *part, payload: vec![b'x'; 10_000 + save], tags: Vec::new() });
                    ops.push(Op::Link(NewEdge::new(
                        "has",
                        vec![Endpoint::new("whole", nodes[0]), Endpoint::new("part", *part)],
                    )));
                }
                if save == 4 {
                    ops.push(Op::Delete { node: nodes[1] });
                }
                g.apply(ops).unwrap();
            }
        }
        let small = |node: &NodeRef, payload: &[u8]| -> GraphResult<Option<Vec<u8>>> {
            Ok((node.space == OTHER.id).then(|| payload.len().to_string().into_bytes()))
        };
        let read = || {
            let g = open();
            let stamps: Vec<_> =
                nodes.iter().flat_map(|n| Graph::history_claims(&g, n).unwrap()).map(|c| (c.session, c.revision)).collect();
            (past(&g, &nodes), stamps)
        };
        let (mut then, stamps) = read();
        for (payloads, _) in &mut then {
            for (node, payload) in nodes.iter().zip(payloads) {
                if let Some(p) = payload && let Some(new) = small(node, p).unwrap() {
                    *p = new;
                }
            }
        }
        let Outcome::Unchanged(would) = rewrite(dir.path(), key, "big", true, small).unwrap() else { panic!() };
        assert!(would.changed > 0 && would.after * 10 < would.before, "{would:?}");
        assert_ne!(read().0, then, "a dry run changes nothing");

        let Outcome::Done { did, kept, code } = rewrite(dir.path(), key, "big", false, small).unwrap() else { panic!() };
        assert_eq!((did.changed, did.saves), (would.changed, 15));
        assert!(kept.exists());
        assert_eq!(code.is_some(), key.is_some());
        assert_eq!(read(), (then.clone(), stamps.clone()));
        // Work goes on, and the past stays as it was.
        open().apply(vec![Op::put_test(nodes[0], &"after").unwrap()]).unwrap();
        let (now, _) = read();
        assert_eq!(now.len(), then.len() + 1);
        let Outcome::Unchanged(none) = rewrite(dir.path(), key, "big", false, |_, _| Ok(None)).unwrap() else { panic!() };
        assert_eq!(none.changed, 0);
    }
}
