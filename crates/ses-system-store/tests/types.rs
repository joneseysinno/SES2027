//! Types and roles in the graph (system-core step 6). Library data such as
//! a wall type lives here, outside `src`, where domain words are allowed.

use ses_ports::{Graph, NodeRef, Op, Principal, SesError, spaces};
use ses_system::{Feed, KindRef, Role, ThingId, Type};
use ses_system_store::Store;
use ses_system_store::types::{
    Expected, OutOfDate, apply, expected, load_type, out_of_date, save_type,
};

use ses_graph::GraphDb;
use ses_system::{Level, Model, Thing};

fn role(name: &str, kind: &str, method: Option<&str>) -> Role {
    Role {
        name: name.into(),
        kind: KindRef::new(kind),
        makes: String::new(),
        checked_by: method.map(str::to_string),
        feeds: vec![Feed {
            input: "/span_ft".into(),
            source: "span".into(),
            worst: Default::default(),
        }],
    }
}

fn wall_type() -> Type {
    Type {
        id: "wall-2x6-16".into(),
        name: "Wall, 2x6 @ 16".into(),
        stand_ins: vec!["$host".into()],
        roles: vec![
            role("$header", "member/beam", Some("beam")),
            role("$stud", "member/column/stud", Some("wall_stud")),
            role("$opening", "void/opening", None),
        ],
        checked: false,
    }
}

#[test]
fn applying_a_type_makes_check_slots_and_editing_it_flags_its_users() {
    let dir = tempfile::tempdir().unwrap();
    let graph = GraphDb::open(dir.path()).unwrap();
    graph
        .declare(&[spaces::PROJECT, spaces::PERSON, spaces::KIND_LIBRARY])
        .unwrap();
    ses_system::import_seeds(&graph).unwrap();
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
    let store = Store::new(&graph);
    let mut things = vec![Thing::new("new:wall", "wall", Level::System)];
    for (id, kind) in [
        ("new:hdr", "member/beam/header"),
        ("new:gap", "void/opening"),
    ] {
        let mut t = Thing::new(id, kind, Level::Element);
        t.parent = Some(ThingId::new("new:wall"));
        things.push(t);
    }
    let saved = store
        .save(
            &who,
            project,
            0,
            Some(&ThingId::new("new:wall")),
            &Model { things },
            &[],
        )
        .unwrap();
    let id = |kind: &str| {
        saved
            .model
            .things
            .iter()
            .find(|t| t.kind.as_str() == kind)
            .unwrap()
            .id
            .clone()
    };
    let (wall, hdr, gap) = (id("wall"), id("member/beam/header"), id("void/opening"));

    let v1 = save_type(&graph, &wall_type()).unwrap();
    assert_eq!(
        save_type(&graph, &wall_type()).unwrap(),
        v1,
        "unchanged: same version"
    );
    assert_eq!(
        load_type(&graph, "wall-2x6-16").unwrap().unwrap(),
        (wall_type(), v1)
    );

    // A header is a beam, so it can play $header; an opening cannot.
    let bad = apply(
        &store,
        &graph,
        &who,
        project,
        saved.revision,
        "wall-2x6-16",
        &wall,
        &[(gap.clone(), "$header".into())],
    );
    assert!(matches!(bad, Err(SesError::Invalid(_))), "{bad:?}");
    let rev = apply(
        &store,
        &graph,
        &who,
        project,
        saved.revision,
        "wall-2x6-16",
        &wall,
        &[
            (hdr.clone(), "$header".into()),
            (gap.clone(), "$opening".into()),
        ],
    )
    .unwrap();
    let back = store.load(&who, project).unwrap();
    assert_eq!(back.revision, rev);
    assert_eq!(
        back.model.get(&hdr).unwrap().plays.as_deref(),
        Some("$header")
    );

    // One slot: the header, checked by `beam`. The opening has no method.
    let hdr_node: NodeRef = hdr.as_str().parse().unwrap();
    let slots = expected(&graph, project).unwrap();
    assert_eq!(
        slots,
        vec![Expected {
            thing: hdr_node,
            role: "$header".into(),
            method: "beam".into(),
            feeds: vec![Feed {
                input: "/span_ft".into(),
                source: "span".into(),
                worst: Default::default(),
            }],
        }]
    );
    assert!(out_of_date(&graph, "wall-2x6-16").unwrap().is_empty());

    // Editing the type flags the wall; it is not rewritten.
    let mut edited = wall_type();
    edited.roles[1].checked_by = Some("column".into());
    let v2 = save_type(&graph, &edited).unwrap();
    assert!(v2 > v1);
    let wall_node: NodeRef = wall.as_str().parse().unwrap();
    assert_eq!(
        out_of_date(&graph, "wall-2x6-16").unwrap(),
        vec![OutOfDate {
            thing: wall_node,
            applied: v1,
            now: v2
        }]
    );
    assert_eq!(store.load(&who, project).unwrap().revision, rev);
    // Applying it again brings the wall up to date.
    apply(
        &store,
        &graph,
        &who,
        project,
        rev,
        "wall-2x6-16",
        &wall,
        &[(hdr.clone(), "$header".into())],
    )
    .unwrap();
    assert!(out_of_date(&graph, "wall-2x6-16").unwrap().is_empty());
}

#[test]
fn shipped_types_are_seeded_once_and_a_checked_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let graph = GraphDb::open(dir.path()).unwrap();
    let n = ses_system_store::types::seed(&graph).unwrap();
    assert!(n >= 10);
    let (mut t, _) = load_type(&graph, "wall/wood-2x6-16").unwrap().unwrap();
    assert!(!t.checked);
    t.checked = true;
    save_type(&graph, &t).unwrap();
    assert_eq!(ses_system_store::types::seed(&graph).unwrap(), 0);
    assert!(
        load_type(&graph, "wall/wood-2x6-16")
            .unwrap()
            .unwrap()
            .0
            .checked
    );
}
