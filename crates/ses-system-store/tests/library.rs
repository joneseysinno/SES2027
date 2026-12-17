//! Each project owns its library (ADR 0101): copied in on use with a
//! came-from link, office changes offered and never pushed, another
//! project's copies never seen, copies between projects on purpose.

use ses_graph::GraphDb;
use ses_ports::{Graph, NodeRef, Op, spaces};
use ses_system::ProtoRef;
use ses_system_store::library::{
    adopt, base, came_from, copy_from_project, library, owned, owner, save_to_office, take_update,
};
use ses_system_store::protos::{load_proto, save_proto, seed};

fn p(id: &str) -> ProtoRef {
    ProtoRef::new(id)
}

fn graph() -> (tempfile::TempDir, GraphDb, NodeRef, NodeRef) {
    let dir = tempfile::tempdir().unwrap();
    let graph = GraphDb::open(dir.path()).unwrap();
    graph
        .declare(&[spaces::PROJECT, spaces::KIND_LIBRARY])
        .unwrap();
    let mut ps = Vec::new();
    for _ in 0..2 {
        let n = graph.alloc_node(spaces::PROJECT).unwrap();
        graph
            .apply(vec![Op::Put {
                node: n,
                payload: vec![0],
                tags: vec![],
            }])
            .unwrap();
        ps.push(n);
    }
    seed(&graph).unwrap();
    (dir, graph, ps[0], ps[1])
}

#[test]
fn ids_name_their_owner_and_read_back_plain() {
    let a = NodeRef::new(spaces::PROJECT.id, 7);
    let id = owned(a, "wall/wood-2x6-16");
    assert_eq!(owner(&id), Some(a));
    assert_eq!(base(&id), p("wall/wood-2x6-16"));
    assert_eq!(owner(&p("wall/wood-2x6-16")), None);
    // Owning twice does not nest.
    assert_eq!(owned(a, id.as_str()), id);
}

#[test]
fn using_a_prototype_copies_it_and_its_parents_into_the_project() {
    let (_d, g, a, b) = graph();
    let lib = library(&g, a).unwrap();
    assert!(!lib.owns(&p("wall/wood-2x6-24")), "offered, not owned yet");
    let id = adopt(&g, a, &p("wall/wood-2x6-24")).unwrap();
    assert_eq!(owner(&id), Some(a));
    // Its parent came too, so the copy resolves inside the project.
    let lib = library(&g, a).unwrap();
    assert!(lib.owns(&p("wall/wood-2x6-24")));
    let parent = lib
        .protos
        .get(&p("wall/wood-2x6-24"))
        .unwrap()
        .from
        .clone()
        .unwrap();
    assert!(lib.owns(&parent), "{parent} copied with it");
    lib.protos.resolve(&p("wall/wood-2x6-24")).unwrap();
    let cf = came_from(&g, &id).unwrap().unwrap();
    assert_eq!(cf.from, p("wall/wood-2x6-24"));
    assert!(!cf.changed());
    // Adopting again changes nothing.
    assert_eq!(adopt(&g, a, &p("wall/wood-2x6-24")).unwrap(), id);
    // The other project owns nothing and sees none of a's copies.
    let other = library(&g, b).unwrap();
    assert!(!other.owns(&p("wall/wood-2x6-24")));
    assert!(other.entries.values().all(|e| owner(&e.id) != Some(a)));
}

#[test]
fn a_project_change_stays_in_the_project_and_office_changes_are_offered() {
    let (_d, g, a, b) = graph();
    let id = adopt(&g, a, &p("wall/wood-2x6-16")).unwrap();
    // This job's spacing: only this project sees it.
    let (mut mine, _) = load_proto(&g, &id).unwrap().unwrap();
    mine.params
        .iter_mut()
        .find(|x| x.name == "spacing")
        .unwrap()
        .text = "12\"".into();
    save_proto(&g, &mine).unwrap();
    let spacing = |lib: &ses_system_store::library::Library| {
        lib.protos
            .resolve(&p("wall/wood-2x6-16"))
            .unwrap()
            .params
            .iter()
            .find(|x| x.item.name == "spacing")
            .unwrap()
            .item
            .text
            .clone()
    };
    assert_eq!(spacing(&library(&g, a).unwrap()), "12\"");
    assert_ne!(spacing(&library(&g, b).unwrap()), "12\"");
    let (office_before, _) = load_proto(&g, &p("wall/wood-2x6-16")).unwrap().unwrap();
    // The office changes its wall: the project is told, not changed.
    let mut office = office_before.clone();
    office.name = "2x6 stud wall (office rev)".into();
    save_proto(&g, &office).unwrap();
    let lib = library(&g, a).unwrap();
    assert!(
        lib.entries[&p("wall/wood-2x6-16")]
            .came_from
            .as_ref()
            .unwrap()
            .changed()
    );
    assert_eq!(spacing(&lib), "12\"", "nothing changes until taken");
    // Taken: the office version replaces the copy, and the flag clears.
    take_update(&g, a, &p("wall/wood-2x6-16")).unwrap();
    let lib = library(&g, a).unwrap();
    assert!(
        !lib.entries[&p("wall/wood-2x6-16")]
            .came_from
            .as_ref()
            .unwrap()
            .changed()
    );
    assert_eq!(
        lib.protos.get(&p("wall/wood-2x6-16")).unwrap().name,
        "2x6 stud wall (office rev)"
    );
}

#[test]
fn copies_go_between_projects_and_back_to_the_office_on_purpose() {
    let (_d, g, a, b) = graph();
    let id = adopt(&g, a, &p("wall/wood-2x6-16")).unwrap();
    let (mut mine, _) = load_proto(&g, &id).unwrap().unwrap();
    mine.name = "Our wall".into();
    save_proto(&g, &mine).unwrap();
    // b copies a's on purpose, and it came from a's copy.
    let got = copy_from_project(&g, b, a, &p("wall/wood-2x6-16")).unwrap();
    assert_eq!(
        library(&g, b)
            .unwrap()
            .protos
            .get(&p("wall/wood-2x6-16"))
            .unwrap()
            .name,
        "Our wall"
    );
    assert_eq!(came_from(&g, &got).unwrap().unwrap().from, id);
    assert!(
        copy_from_project(&g, b, a, &p("wall/wood-2x6-16")).is_err(),
        "already there"
    );
    // A variation made in the project goes to the office with its parent known.
    let var = owned(a, "wall/our-wall-12");
    save_proto(
        &g,
        &ses_system::Prototype::variation(var.clone(), "12 in", &id, &Default::default()),
    )
    .unwrap();
    save_to_office(&g, a, &p("wall/our-wall-12")).unwrap();
    let (office, _) = load_proto(&g, &p("wall/our-wall-12")).unwrap().unwrap();
    assert_eq!(office.from, Some(p("wall/wood-2x6-16")));
    assert!(!came_from(&g, &var).unwrap().unwrap().changed());
}

#[test]
fn a_projects_graph_is_edited_on_its_own_copy() {
    use ses_system_store::library::{Edit, edit};
    let (_d, g, a, b) = graph();
    let wall = p("wall/wood-2x6-16");
    let lib = library(&g, a).unwrap();
    let pattern = lib.protos.resolve(&wall).unwrap().gens[0].item.name.clone();
    edit(
        &g,
        a,
        &wall,
        &Edit::SetValue {
            name: "spacing".into(),
            text: "12\"".into(),
        },
    )
    .unwrap();
    edit(
        &g,
        a,
        &wall,
        &Edit::CopyPattern {
            name: pattern.clone(),
            new_name: "extra".into(),
        },
    )
    .unwrap();
    edit(
        &g,
        a,
        &wall,
        &Edit::SetPattern {
            name: "extra".into(),
            field: "size".into(),
            text: "2x8 DF-L No. 2".into(),
        },
    )
    .unwrap();
    let r = library(&g, a).unwrap().protos.resolve(&wall).unwrap();
    assert_eq!(r.param("spacing").unwrap().item.text, "12\"");
    assert_eq!(
        r.gens
            .iter()
            .find(|x| x.item.name == "extra")
            .unwrap()
            .item
            .size,
        "2x8 DF-L No. 2"
    );
    assert!(!r.checked, "changed: unchecked until checked again");
    // The office and the other project are untouched.
    let theirs = library(&g, b).unwrap().protos.resolve(&wall).unwrap();
    assert!(theirs.gens.iter().all(|x| x.item.name != "extra"));
    assert_ne!(theirs.param("spacing").unwrap().item.text, "12\"");
    // A bad rule is refused; an inherited value cannot be removed.
    assert!(
        edit(
            &g,
            a,
            &wall,
            &Edit::SetPattern {
                name: "extra".into(),
                field: "rule".into(),
                text: "sometimes".into()
            }
        )
        .is_err()
    );
    edit(
        &g,
        a,
        &wall,
        &Edit::RemovePattern {
            name: "extra".into(),
        },
    )
    .unwrap();
    assert!(
        edit(
            &g,
            a,
            &wall,
            &Edit::RemovePattern {
                name: "extra".into()
            }
        )
        .is_err()
    );
}
