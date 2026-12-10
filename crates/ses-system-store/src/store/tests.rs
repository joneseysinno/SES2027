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
        .save(&who(Role::Engineer), project, Some(&root), &model, &flows)
        .unwrap_err();
    assert!(matches!(err, SesError::Forbidden(_)), "{err}");
    assert!(store.load(&who(Role::Engineer), project).is_err());

    let saved = store
        .save(&who(Role::Admin), project, Some(&root), &model, &flows)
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
        .save(&person, project, Some(&root), &model, &flows)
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
        .save(&person, project, changed.root.as_ref(), &kept, &[])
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
