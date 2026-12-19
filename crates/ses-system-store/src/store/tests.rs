use std::collections::BTreeSet;

use ses_graph::GraphDb;
use ses_ports::{Endpoint, Graph, NewEdge, NodeRef, Op, Principal, Role, SesError, spaces};
use ses_system::{
    Constraint, Flow, Level, Meaning, Model, Place, Port, Quantity, Share, Thing, ThingId,
};
use ses_units::Length;



use super::{Saved, Store};

fn open() -> (tempfile::TempDir, GraphDb) {
    let dir = tempfile::tempdir().unwrap();
    let graph = GraphDb::open(dir.path()).unwrap();
    graph
        .declare(&[spaces::PROJECT, spaces::PERSON, spaces::SYSTEM_THING])
        .unwrap();
    (dir, graph)
}

fn project(graph: &GraphDb) -> NodeRef {
    let node = graph.alloc_node(spaces::PROJECT).unwrap();
    graph
        .apply(vec![Op::Put {
            node,
            payload: b"{}".to_vec(),
            tags: vec![],
        }])
        .unwrap();
    node
}

fn who(role: Role) -> Principal {
    Principal {
        person: NodeRef::new(spaces::PERSON.id, 7),
        name: "A".into(),
        email: "a@example.com".into(),
        roles: vec![role],
    }
}

fn join(graph: &GraphDb, project: NodeRef, person: NodeRef) {
    graph
        .apply(vec![Op::Link(NewEdge::new(
            ses_ports::shared::kinds::MEMBER,
            vec![
                Endpoint::new("person", person),
                Endpoint::new("project", project),
            ],
        ))])
        .unwrap();
}

fn sample() -> (ThingId, Model, Vec<Flow>) {
    let root = ThingId::new("a");
    let child = ThingId::new("b");
    let mut top = Thing::new(root.clone(), "box", Level::System);
    top.name = "A".into();
    let mut lower = Thing::new(child.clone(), "child", Level::Element);
    lower.name = "B".into();
    lower.parent = Some(root.clone());
    lower.plays = Some("slot".into());
    lower.props.insert("note".into(), "x".into());
    lower.place = Some(Place {
        on: root.clone(),
        face: "top".into(),
        at: [Length::ZERO, Length::inches(1)],
        gap: Length::inches(2),
        turn: 1,
        flip: false,
        locked: true,
    });
    lower.rels.push(Constraint {
        meaning: Meaning::Flush,
        own_face: "left".into(),
        to: root.clone(),
        face: "right".into(),
        offset: Length::ZERO,
        locked: false,
        said: [("typed".to_string(), "0\"".to_string())].into(),
    });
    let flows = vec![Flow {
        quantity: Quantity::new("q"),
        from: Port::new(root.clone(), "out"),
        to: vec![Port::new(child, "in")],
        share: Share::Equal,
    }];
    (
        root,
        Model {
            things: vec![top, lower],
        },
        flows,
    )
}

fn node(id: &ThingId) -> NodeRef {
    id.as_str().parse().unwrap()
}

fn nodes(saved: &Saved) -> BTreeSet<NodeRef> {
    saved
        .model
        .things
        .iter()
        .map(|thing| node(&thing.id))
        .collect()
}

fn named<'a>(saved: &'a Saved, name: &str) -> &'a Thing {
    saved
        .model
        .things
        .iter()
        .find(|thing| thing.name == name)
        .unwrap()
}

#[test]
fn a_stranger_cannot_save_and_an_admin_can() {
    let (_dir, graph) = open();
    let project = project(&graph);
    let store = Store::new(&graph);
    let (root, model, flows) = sample();
    let err = store
        .save(
            &who(Role::Engineer),
            project,
            0,
            Some(&root),
            &model,
            &flows,
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Forbidden(_)), "{err}");
    assert!(store.load(&who(Role::Engineer), project).is_err());

    let saved = store
        .save(&who(Role::Admin), project, 0, Some(&root), &model, &flows)
        .unwrap();
    assert!(saved.writes > 0);
    assert_eq!(saved.model.things.len(), 2);
}

#[test]
fn save_twice_then_change_one_then_delete_one() {
    let (_dir, graph) = open();
    let project = project(&graph);
    let person = who(Role::Engineer);
    join(&graph, project, person.person);
    let store = Store::new(&graph);
    let (root, model, flows) = sample();

    let first = store
        .save(&person, project, 0, Some(&root), &model, &flows)
        .unwrap();
    assert!(first.writes > 0, "{}", first.writes);
    let ids = nodes(&first);
    assert_eq!(ids.len(), 2);
    for id in &ids {
        assert_eq!(graph.version(id).unwrap(), 1);
    }

    let second = store
        .save(
            &person,
            project,
            first.revision,
            first.root.as_ref(),
            &first.model,
            &first.flows,
        )
        .unwrap();
    assert_eq!(second.writes, 0);
    assert_eq!(nodes(&second), ids);
    for id in &ids {
        assert_eq!(graph.version(id).unwrap(), 1);
    }

    let loaded = store.load(&person, project).unwrap();
    assert_eq!(nodes(&loaded), ids);
    let again = store
        .save(
            &person,
            project,
            loaded.revision,
            loaded.root.as_ref(),
            &loaded.model,
            &loaded.flows,
        )
        .unwrap();
    assert_eq!(again.writes, 0, "load then save wrote {}", again.writes);

    let child = named(&loaded, "B");
    assert_eq!(child.plays.as_deref(), Some("slot"));
    assert_eq!(child.props.get("note").map(String::as_str), Some("x"));
    assert_eq!(child.parent.as_ref(), Some(&named(&loaded, "A").id));
    let place = child.place.as_ref().unwrap();
    assert_eq!(place.on, named(&loaded, "A").id);
    assert_eq!(place.face, "top");
    assert_eq!(place.gap, Length::inches(2));
    assert_eq!(place.turn, 1);
    assert!(place.locked);
    assert_eq!(child.rels.len(), 1);
    assert_eq!(child.rels[0].meaning, Meaning::Flush);
    // What the writer said rides on the relationship edge and comes back.
    assert_eq!(child.rels[0].said.get("typed").map(String::as_str), Some("0\""));
    assert_eq!(loaded.flows.len(), 1);
    assert_eq!(loaded.flows[0].from.thing, named(&loaded, "A").id);
    assert_eq!(loaded.flows[0].to[0].thing, child.id);
    assert_eq!(child.body.sizes()[0], Length::inches(1));

    let a = node(&named(&loaded, "A").id);
    let b = node(&child.id);
    let mut renamed = loaded.model.clone();
    renamed
        .things
        .iter_mut()
        .find(|thing| thing.name == "A")
        .unwrap()
        .name = "Changed".into();
    let changed = store
        .save(
            &person,
            project,
            again.revision,
            loaded.root.as_ref(),
            &renamed,
            &loaded.flows,
        )
        .unwrap();
    assert_eq!(nodes(&changed), ids);
    assert_eq!(graph.version(&a).unwrap(), 2);
    assert_eq!(graph.version(&b).unwrap(), 1);
    assert_eq!(named(&changed, "Changed").id.as_str(), a.to_string());

    let mut kept = changed.model.clone();
    kept.things.retain(|thing| thing.name != "B");
    let after = store
        .save(
            &person,
            project,
            changed.revision,
            changed.root.as_ref(),
            &kept,
            &[],
        )
        .unwrap();
    assert_eq!(nodes(&after), BTreeSet::from([a]));
    assert_eq!(graph.version(&a).unwrap(), 2);
    assert_eq!(graph.version(&b).unwrap(), 0);
    assert!(graph.get(&b).unwrap().is_none());
    assert!(graph.edges_at(&b, None).unwrap().is_empty());
    let still = graph.edges_at(&a, Some(crate::kinds::OF)).unwrap();
    assert!(still.iter().any(|edge| edge.role("root") == Some(a)));
}

#[test]
fn a_part_cannot_hold_a_system_and_a_missing_end_is_refused() {
    let (_dir, graph) = open();
    let project = project(&graph);
    let person = who(Role::Engineer);
    join(&graph, project, person.person);
    let store = Store::new(&graph);

    let root = ThingId::new("p");
    let parent = Thing::new(root.clone(), "box", Level::Part);
    let mut child = Thing::new("c", "box", Level::System);
    child.parent = Some(root.clone());
    let err = store
        .save(
            &person,
            project,
            0,
            Some(&root),
            &Model {
                things: vec![parent, child],
            },
            &[],
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Invalid(_)), "{err}");
    assert!(
        store
            .load(&person, project)
            .unwrap()
            .model
            .things
            .is_empty()
    );

    let top = Thing::new("a", "box", Level::System);
    let top_id = top.id.clone();
    let flow = Flow {
        quantity: Quantity::new("q"),
        from: Port::new("a", "out"),
        to: vec![Port::new("missing", "in")],
        share: Share::Equal,
    };
    let err = store
        .save(
            &person,
            project,
            0,
            Some(&top_id),
            &Model { things: vec![top] },
            &[flow],
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Invalid(_)), "{err}");
    assert!(
        store
            .load(&person, project)
            .unwrap()
            .model
            .things
            .is_empty()
    );
}

/// What open screens of `project`'s system hear from the ledger after
/// `cursor` (ADR 0120).
fn heard(graph: &GraphDb, project: NodeRef, cursor: &str) -> Vec<(String, u64)> {
    let docs = ses_ports::Documents::default();
    crate::register_documents(&docs);
    let commits = graph.commits_after(Some(cursor)).unwrap();
    assert!(!commits.reset);
    docs.changes_of(graph, &commits.touched, commits.at_ms)
        .into_iter()
        .filter(|c| c.key == crate::keys::of_project(project))
        .map(|c| (c.key, c.revision))
        .collect()
}

fn cursor(graph: &GraphDb) -> String {
    graph.commits_after(None).unwrap().cursor
}

#[test]
fn a_stale_save_is_refused_and_deletes_nothing() {
    let (_dir, graph) = open();
    let project = project(&graph);
    let person = who(Role::Engineer);
    join(&graph, project, person.person);
    let start = cursor(&graph);
    let store = Store::new(&graph);
    let (root, model, flows) = sample();
    let first = store
        .save(&person, project, 0, Some(&root), &model, &flows)
        .unwrap();
    assert_eq!(first.revision, 1);
    assert_eq!(store.revision(project).unwrap(), 1);
    assert_eq!(heard(&graph, project, &start), [(crate::keys::of_project(project), 1)]);

    // Two people open revision 1. One adds a thing and saves.
    let mine = store.load(&person, project).unwrap();
    let theirs = store.load(&person, project).unwrap();
    let mut added = theirs.model.clone();
    let mut extra = Thing::new("new", "box", Level::Element);
    extra.parent = theirs.root.clone();
    added.things.push(extra);
    let after = store
        .save(
            &person,
            project,
            theirs.revision,
            theirs.root.as_ref(),
            &added,
            &theirs.flows,
        )
        .unwrap();
    assert_eq!(after.revision, 2);
    assert_eq!(after.model.things.len(), 3);
    let at_two = cursor(&graph);

    // The other saves from revision 1, without the new thing: refused.
    let err = store
        .save(
            &person,
            project,
            mine.revision,
            mine.root.as_ref(),
            &mine.model,
            &mine.flows,
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Conflict(_)), "{err}");
    assert_eq!(store.load(&person, project).unwrap().model.things.len(), 3);

    // Saving nothing new does not move the revision or announce.
    let same = store
        .save(
            &person,
            project,
            after.revision,
            after.root.as_ref(),
            &after.model,
            &after.flows,
        )
        .unwrap();
    assert_eq!(same.writes, 0);
    assert_eq!(same.revision, 2);
    assert!(heard(&graph, project, &at_two).is_empty());
}

#[test]
fn deleting_a_thing_reports_the_links_other_suites_held() {
    let (_dir, graph) = open();
    let project = project(&graph);
    let person = who(Role::Engineer);
    join(&graph, project, person.person);
    let store = Store::new(&graph);
    let (root, model, flows) = sample();
    let saved = store
        .save(&person, project, 0, Some(&root), &model, &flows)
        .unwrap();
    let b = node(&named(&saved, "B").id);
    // Another suite links its own node to B.
    let other = graph.alloc_node(spaces::PERSON).unwrap();
    graph
        .apply(vec![
            Op::Put {
                node: other,
                payload: b"x".to_vec(),
                tags: vec![],
            },
            Op::Link(NewEdge::new(
                "test.about",
                vec![Endpoint::new("note", other), Endpoint::new("thing", b)],
            )),
        ])
        .unwrap();
    let mut kept = saved.model.clone();
    kept.things.retain(|thing| thing.name != "B");
    let after = store
        .save(
            &person,
            project,
            saved.revision,
            saved.root.as_ref(),
            &kept,
            &[],
        )
        .unwrap();
    assert_eq!(after.dropped.len(), 1);
    assert_eq!(after.dropped[0].kind, "test.about");
    assert_eq!(after.dropped[0].role("note"), Some(other));
}

#[test]
fn the_same_relationship_twice_is_refused() {
    let (_dir, graph) = open();
    let project = project(&graph);
    let person = who(Role::Engineer);
    join(&graph, project, person.person);
    let store = Store::new(&graph);
    let (root, mut model, flows) = sample();
    let child = model
        .things
        .iter_mut()
        .find(|thing| thing.name == "B")
        .unwrap();
    let rel: Constraint = child.rels[0].clone();
    child.rels.push(rel);
    let err = store
        .save(&person, project, 0, Some(&root), &model, &flows)
        .unwrap_err();
    assert!(matches!(err, SesError::Invalid(_)), "{err}");
    assert_eq!(store.revision(project).unwrap(), 0);
}

#[test]
fn the_system_is_a_part_of_the_graph_view() {
    use ses_ports::describe::GraphSource;
    use std::sync::Arc;

    let (_dir, graph) = open();
    let graph = Arc::new(graph);
    let project = project(&graph);
    let admin = who(Role::Admin);
    let (root, model, flows) = sample();
    let saved = Store::new(graph.as_ref())
        .save(&admin, project, 0, Some(&root), &model, &flows)
        .unwrap();
    let source = crate::SystemGraph::new(graph.clone(), "drafting");
    let part = source.part(&admin, project).unwrap();
    let (a, b) = (node(&named(&saved, "A").id), node(&named(&saved, "B").id));
    assert_eq!(part.nodes.len(), 2);
    assert_eq!(part.nodes[&a].title, "A");
    assert_eq!(part.nodes[&b].axes["containment"].label, "element");
    assert_eq!(part.nests, vec![(b, a)]);
    let mut kinds: Vec<_> = part.links.iter().map(|e| e.kind.as_str()).collect();
    kinds.sort();
    assert_eq!(kinds, ["flow.q", "rel.flush", "rel.mates"]);
    let decls = source.link_kinds();
    for edge in &part.links {
        assert!(decls.iter().any(|d| d.covers(&edge.kind)), "{}", edge.kind);
    }
}
