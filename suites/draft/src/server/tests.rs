use std::sync::Arc;

use ses_graph::GraphDb;
use ses_ports::{
    Graph, NodeRef, Op, Principal, ProjectBasics, ProjectWork, Role, SesError, SuiteMeta,
    spaces,
};
use suite_project::ProjectSuite;
use suite_project::server::ProjectService;

use super::DraftService;
use crate::DraftSuite;
use crate::dto::*;
use crate::relate::{JointForm, Severity};

struct World {
    draft: DraftService,
    project: Arc<ProjectService>,
    graph: Arc<GraphDb>,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON]).unwrap();
    graph.declare(ProjectSuite.spaces()).unwrap();
    graph.declare(DraftSuite.spaces()).unwrap();
    let project = Arc::new(ProjectService::new(graph.clone()));
    let draft = DraftService::new(graph.clone(), project.clone(), project.clone());
    World {
        draft,
        project,
        graph,
        _dir: dir,
    }
}

fn person(w: &World, name: &str, roles: &[Role]) -> Principal {
    let node = w.graph.alloc_node(spaces::PERSON).unwrap();
    w.graph
        .apply(vec![
            Op::Put { node, payload: vec![0], tags: vec![] },
        ])
        .unwrap();
    Principal {
        person: node,
        name: name.into(),
        email: format!("{name}@example.com"),
        roles: roles.to_vec(),
    }
}

/// An engineer opens a lift job; a drafter is on the team.
fn job(w: &World) -> (Principal, Principal, NodeRef) {
    let eng = person(w, "Erin", &[Role::Engineer]);
    let dft = person(w, "Dana", &[Role::Drafter]);
    let client = w
        .project
        .create_client(
            &eng,
            suite_project::dto::NewClient {
                name: "Red Lift Co".into(),
                ..Default::default()
            },
        )
        .unwrap()
        .id;
    let project = ProjectWork::create_project(
        &*w.project,
        &eng,
        ProjectBasics {
            code: "RL100".into(),
            name: "100t spreader bar".into(),
            client: Some(client),
            category: "lift plan".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    w.project.add_member(&eng, project, suite_project::dto::NewMember { person: dft.person, manager: false }).unwrap();
    (eng, dft, project)
}

fn bar(w: &World, p: &Principal, project: NodeRef) -> AssemblyDto {
    w.draft
        .create(
            p,
            project,
            NewAssembly {
                starter: Some("spreader_bar_100t".into()),
                ..Default::default()
            },
        )
        .unwrap()
}

#[test]
fn suite_adds_the_drafting_department_for_drafting_roles() {
    let w = world();
    let dft = person(&w, "Dana", &[Role::Drafter]);
    let acct = person(&w, "Abe", &[Role::Accountant]);
    let ids: Vec<String> = DraftSuite
        .project_sections(&dft)
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, ["drafting"]);
    assert!(DraftSuite.project_sections(&acct).is_empty());
}

#[test]
fn a_drafter_starts_from_the_spreader_bar_and_sees_its_relations() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    assert_eq!(w.draft.starters()[0].parts, 25);
    let a = bar(&w, &dft, project);
    assert_eq!(a.summary.revision, 1);
    assert_eq!(a.summary.parts, 25);
    assert_eq!(a.summary.beads, 30);
    assert!(a.can_edit);
    let listed = w.draft.list(&dft, project).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, a.summary.id);

    let rel = w.draft.relations(&dft, a.summary.id).unwrap();
    assert_eq!(rel.revision, 1);
    let r = &rel.relations;
    assert_eq!(r.bores.len(), 35);
    assert!(
        r.contacts
            .iter()
            .any(|c| c.form == JointForm::Tee && c.a == "P1")
    );
    assert!(!r.contacts.iter().any(|c| c.form == JointForm::Interference));
    // Cached: the second call is the same answer.
    assert_eq!(w.draft.relations(&dft, a.summary.id).unwrap(), rel);
}

#[test]
fn outsiders_cannot_see_and_readers_cannot_change() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    let a = bar(&w, &dft, project).summary;
    let stranger = person(&w, "Sam", &[Role::Drafter]);
    assert!(matches!(
        w.draft.get(&stranger, a.id),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.draft.list(&stranger, project),
        Err(SesError::Forbidden(_))
    ));
    // An accountant sees every project but does not draft.
    let acct = person(&w, "Abe", &[Role::Accountant]);
    let seen = w.draft.get(&acct, a.id).unwrap();
    assert!(!seen.can_edit);
    let moved = w.draft.move_part(
        &acct,
        a.id,
        "P5-N4",
        MovePart {
            revision: 1,
            by: [0.0, 0.0, 1.0],
        },
    );
    assert!(matches!(moved, Err(SesError::Forbidden(_))));
}

#[test]
fn moving_a_stiffener_off_the_web_shows_at_once() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    let a = bar(&w, &dft, project).summary;
    let before = w.draft.relations(&dft, a.id).unwrap().relations;
    let touches = |r: &crate::relate::Relations| {
        r.contacts
            .iter()
            .filter(|c| c.a == "P1" && c.b == "P5-N4")
            .count()
    };
    assert_eq!(touches(&before), 1);

    // Pull the stiffener half an inch off the web (away from it in y).
    let stiff = before
        .contacts
        .iter()
        .find(|c| c.a == "P1" && c.b == "P5-N4")
        .unwrap();
    let away = crate::geom::scale(stiff.normal, 0.5);
    let moved = w
        .draft
        .move_part(
            &dft,
            a.id,
            "P5-N4",
            MovePart {
                revision: 1,
                by: away,
            },
        )
        .unwrap();
    assert_eq!(moved.summary.revision, 2);
    let after = w.draft.relations(&dft, a.id).unwrap();
    assert_eq!(after.revision, 2);
    assert_eq!(touches(&after.relations), 0);
    // Off the web means into the tee flange above it: the move made a
    // clash, and the ledger says so straight away.
    let clash = |r: &crate::relate::Relations| {
        r.findings.iter().any(|f| {
            f.code == "clash"
                && f.severity == Severity::Problem
                && f.parts.contains(&"P5-N4".to_string())
        })
    };
    assert!(!clash(&before));
    assert!(clash(&after.relations), "{:?}", after.relations.findings);

    // A save based on the old revision is refused, not merged silently.
    let stale = w.draft.move_part(
        &dft,
        a.id,
        "P5-N4",
        MovePart {
            revision: 1,
            by: away,
        },
    );
    assert!(matches!(stale, Err(SesError::Conflict(_))));
}

#[test]
fn bad_assemblies_are_refused() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    let mut asm = crate::starters::spreader_bar_100t();
    asm.parts[1].mark = asm.parts[0].mark.clone();
    let out = w.draft.create(
        &dft,
        project,
        NewAssembly {
            assembly: Some(asm),
            ..Default::default()
        },
    );
    assert!(matches!(out, Err(SesError::Invalid(m)) if m.contains("used twice")));
    let none = w.draft.create(&dft, project, NewAssembly::default());
    assert!(matches!(none, Err(SesError::Invalid(_))));
    let a = bar(&w, &dft, project).summary;
    let fine = SliceRequest {
        name: String::new(),
        origin: [-100.0, 0.0, -5.0],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
        width: 200.0,
        height: 60.0,
        step: 0.01,
    };
    assert!(matches!(
        w.draft.slice(&dft, a.id, fine),
        Err(SesError::Invalid(_))
    ));
}

#[test]
fn sections_and_views_come_from_the_fields() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    let a = bar(&w, &dft, project).summary;
    let s = w
        .draft
        .slice(
            &dft,
            a.id,
            SliceRequest {
                name: "Web mid-plane".into(),
                origin: [-10.0, 0.0, 40.0],
                u: [1.0, 0.0, 0.0],
                v: [0.0, 0.0, 1.0],
                width: 20.0,
                height: 12.0,
                step: 0.25,
            },
        )
        .unwrap();
    assert_eq!((s.nu, s.nv), (81, 49));
    assert_eq!(s.owners.len(), 55);
    let v = w.draft.view(&dft, a.id, None).unwrap();
    assert_eq!(v.solids.len(), 25 + 30 + 2);
    assert!(
        v.solids.iter().all(|s| s.count > 0),
        "every solid has points"
    );
    assert!(v.solids.iter().map(|s| s.count).sum::<usize>() <= crate::view::MAX_VIEW_POINTS + 5000);
    // The drafting window's scene: the assembly, its 25 parts, 30 welds.
    let scene = w.draft.scene(&dft, a.id).unwrap();
    assert_eq!(scene.nodes.len(), 1 + 25 + 30);
}

#[test]
fn similar_joints_are_found_across_assemblies() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    let a = bar(&w, &dft, project).summary;
    let b = w
        .draft
        .create(
            &dft,
            project,
            NewAssembly {
                starter: Some("spreader_bar_100t".into()),
                name: Some("Copy for the 120t".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .summary;
    let hits = w
        .draft
        .similar(
            &dft,
            a.id,
            SimilarQuery {
                kind: SimilarKind::Joint,
                key: "P1|P5-N4".into(),
                k: 5,
            },
        )
        .unwrap();
    // The same joint in the copy is the best match, scored as identical.
    assert_eq!(hits[0].assembly, b.id);
    assert_eq!(hits[0].key, "P1|P5-N4");
    assert!(hits[0].score > 0.999, "{hits:?}");
    assert!(hits.iter().all(|h| h.key.starts_with("P1|P5-")), "{hits:?}");
    assert!(
        !hits
            .iter()
            .any(|h| h.assembly == a.id && h.key == "P1|P5-N4")
    );

    let parts = w
        .draft
        .similar(
            &dft,
            a.id,
            SimilarQuery {
                kind: SimilarKind::Part,
                key: "P5-F2".into(),
                k: 10,
            },
        )
        .unwrap();
    assert!(parts.iter().all(|h| h.key.starts_with("P5-")), "{parts:?}");

    // Deleting the copy takes its fingerprints with it.
    w.draft.delete(&dft, b.id).unwrap();
    let again = w
        .draft
        .similar(
            &dft,
            a.id,
            SimilarQuery {
                kind: SimilarKind::Joint,
                key: "P1|P5-N4".into(),
                k: 5,
            },
        )
        .unwrap();
    assert!(again.iter().all(|h| h.assembly == a.id));
    assert!(matches!(
        w.draft.get(&dft, b.id),
        Err(SesError::NotFound(_))
    ));
}

// --- building tree (ADR 0018) ---------------------------------------------

/// The criteria's building, as the analysis suite would hand it over.
struct Rickert;

impl ses_ports::BuildingSource for Rickert {
    fn building(&self, _: NodeRef) -> ses_ports::SesResult<Option<serde_json::Value>> {
        Ok(Some(
            serde_json::to_value(crate::tree::rickert::rickert().0).unwrap(),
        ))
    }
}

#[test]
fn the_building_tree_is_nodes_and_relationship_edges_and_reads_back_the_same() {
    let mut w = world();
    let (eng, dft, project) = job(&w);
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone())
        .with_building(Arc::new(Rickert));
    let empty = w.draft.get_tree(&dft, project).unwrap();
    assert_eq!(empty.revision, 0);
    assert!(empty.tree.nodes.is_empty() && empty.building.is_some() && empty.can_edit);
    let (_, tree) = crate::tree::rickert::rickert();
    let saved = w
        .draft
        .save_tree(
            &dft,
            project,
            SaveTree {
                revision: 0,
                tree: tree.clone(),
                view: None,
            },
        )
        .unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(
        saved.tree, tree,
        "every node, relationship and number reads back"
    );
    // One node per element; relationships are edges, not fields.
    let tree_nodes = stored(&w, spaces::TREE_NODE);
    assert_eq!(tree_nodes.len(), tree.nodes.len());
    for (_, v) in &tree_nodes {
        for k in ["x", "y", "z", "at", "links", "rels"] {
            assert!(v.get(k).is_none(), "{k} stored on a node: {v}");
        }
    }
    let (n, _) = &tree_nodes[0];
    assert!(
        !w.graph
            .edges_at(n, Some(crate::kinds::REL))
            .unwrap()
            .is_empty()
            || !w
                .graph
                .edges_at(n, Some(crate::kinds::NODE_IN))
                .unwrap()
                .is_empty()
    );
    // A stale save is refused; a fresh one replaces nodes it dropped.
    let e = w
        .draft
        .save_tree(
            &dft,
            project,
            SaveTree {
                revision: 0,
                tree: tree.clone(),
                view: None,
            },
        )
        .unwrap_err();
    assert!(matches!(e, SesError::Conflict(_)));
    let mut smaller = tree.clone();
    let gone = smaller
        .nodes
        .iter()
        .find(|n| n.id.ends_with(".joists2"))
        .unwrap()
        .id
        .clone();
    smaller.remove(&gone);
    let again = w
        .draft
        .save_tree(
            &dft,
            project,
            SaveTree {
                revision: 1,
                tree: smaller.clone(),
                view: None,
            },
        )
        .unwrap();
    assert_eq!(again.tree, smaller);
    assert_eq!(
        stored(&w, spaces::TREE_NODE)
            .len(),
        smaller.nodes.len()
    );
    // Sheets come from it.
    let svg = w.draft.sheet_svg(&eng, project, "S-1").unwrap();
    assert!(svg.contains("FRAMING PLAN") && svg.contains("data-node"));
    // So does the drafting window's scene.
    let scene = w.draft.building_scene(&eng, project).unwrap();
    assert!(scene.nodes.iter().any(|n| n.level == ses_view::Level::Assembly));
    // Each element says which graph node it is, so a right click in the
    // window can ask the graph about it.
    let el = scene
        .nodes
        .iter()
        .find(|n| n.level == ses_view::Level::Element)
        .expect("an element");
    let about = scene.about.iter().find(|a| a.key == el.key).unwrap();
    let node: NodeRef = about.node.as_ref().expect("a graph node").parse().unwrap();
    assert_eq!(node.space, spaces::TREE_NODE.id);
    assert_eq!(scene.find(&node.to_string()).map(|i| &scene.nodes[i].key), Some(&el.key));
    // Someone who does not draft cannot change it.
    let outsider = person(&w, "Olive", &[Role::Accountant]);
    assert!(
        w.draft
            .save_tree(
                &outsider,
                project,
                SaveTree {
                    revision: 2,
                    tree,
                    view: None
                }
            )
            .is_err()
    );
}

#[test]
fn the_company_library_is_shared_and_guarded() {
    let w = world();
    let (eng, _dft, _project) = job(&w);
    let outsider = person(&w, "Olive", &[Role::Accountant]);
    let lib = w.draft.library(&outsider).unwrap();
    assert!(lib.iter().all(|e| e.builtin) && lib.len() >= 6);
    let mut t = crate::tree::library::builtin("floor-2x10-16").unwrap();
    t.key = "floor-2x12-16".into();
    t.name = "Floor: 2x12 @ 16\"".into();
    t.numbers.insert("joist_d".into(), "11.25".into());
    let e = w
        .draft
        .add_library_item(
            &outsider,
            SaveLibraryItem {
                revision: 0,
                template: t.clone(),
            },
        )
        .unwrap_err();
    assert!(matches!(e, SesError::Forbidden(_)));
    let added = w
        .draft
        .add_library_item(
            &eng,
            SaveLibraryItem {
                revision: 0,
                template: t.clone(),
            },
        )
        .unwrap();
    // A second copy of a key, or a built-in key, is refused.
    let e = w
        .draft
        .add_library_item(
            &eng,
            SaveLibraryItem {
                revision: 0,
                template: t.clone(),
            },
        )
        .unwrap_err();
    assert!(matches!(e, SesError::Conflict(_)));
    let e = w
        .draft
        .add_library_item(
            &eng,
            SaveLibraryItem {
                revision: 0,
                template: crate::tree::library::builtin("floor-2x10-16").unwrap(),
            },
        )
        .unwrap_err();
    assert!(matches!(e, SesError::Invalid(_)));
    // Everyone sees it.
    assert!(
        w.draft
            .library(&outsider)
            .unwrap()
            .iter()
            .any(|e| e.template.key == "floor-2x12-16")
    );
    let id = added.id.unwrap();
    let mut changed = t.clone();
    changed.name = "Floor: 2x12 DF #2 @ 16\"".into();
    let up = w
        .draft
        .save_library_item(
            &eng,
            id,
            SaveLibraryItem {
                revision: 1,
                template: changed.clone(),
            },
        )
        .unwrap();
    assert_eq!(up.revision, 2);
    let e = w
        .draft
        .save_library_item(
            &eng,
            id,
            SaveLibraryItem {
                revision: 1,
                template: changed,
            },
        )
        .unwrap_err();
    assert!(matches!(e, SesError::Conflict(_)));
    w.draft.delete_library_item(&eng, id).unwrap();
    assert!(w.draft.library(&eng).unwrap().iter().all(|e| e.builtin));
}

#[test]
fn regions_function_nodes_value_links_and_the_view_are_graph_records() {
    use crate::tree::canvas::EditorView;
    use crate::tree::{Region, RegionKind, ValueNode};
    let mut w = world();
    let (_eng, dft, project) = job(&w);
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone())
        .with_building(Arc::new(Rickert));
    let (_, mut tree) = crate::tree::rickert::rickert();
    tree.regions.push(Region {
        id: "d1".into(),
        name: "Diaphragm D1".into(),
        kind: RegionKind::Diaphragm,
        members: vec![
            "floor1.sheathing".into(),
            "floor1.rimS".into(),
            "floor1".into(),
        ],
        parent: String::new(),
    });
    tree.values.push(ValueNode {
        id: "floor1.depth_fn".into(),
        name: "F1 depth".into(),
        parent: "floor1".into(),
        formula: "floor1.joists1.d + floor1.sheathing.d".into(),
    });
    tree.set_field("floor1.headerS", "d", "floor1.beam1.d");
    let mut view = EditorView::default();
    view.pin("floor1", "floor1.sheathing", [900.0, 40.0]);
    let saved = w
        .draft
        .save_tree(
            &dft,
            project,
            SaveTree {
                revision: 0,
                tree: tree.clone(),
                view: Some(view.clone()),
            },
        )
        .unwrap();
    assert_eq!(saved.tree, tree);
    assert_eq!(saved.view, view);
    // The region is one hyperedge from the region to its tree-node members.
    let regions = stored(&w, spaces::TREE_REGION);
    assert_eq!(regions.len(), 1);
    let edges = w
        .graph
        .edges_at(&regions[0].0, Some(crate::kinds::REGION))
        .unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(
        edges[0].attr("members"),
        Some("floor1.sheathing floor1.rimS floor1")
    );
    // Value links are edges: the header reads beam1, the function reads two nodes.
    let values = stored(&w, spaces::TREE_VALUE);
    assert_eq!(values.len(), 1);
    let reads = w
        .graph
        .edges_at(&values[0].0, Some(crate::kinds::READS))
        .unwrap();
    assert_eq!(reads.len(), 2);
    // Pins live on the view, not on any tree node.
    for (_, v) in stored(&w, spaces::TREE_NODE)
    {
        assert!(!v.to_string().contains("900"), "{v}");
    }
    // Saving without a view keeps it; removing the region deletes it.
    let mut t2 = saved.tree.clone();
    t2.regions.clear();
    let again = w
        .draft
        .save_tree(
            &dft,
            project,
            SaveTree {
                revision: saved.revision,
                tree: t2,
                view: None,
            },
        )
        .unwrap();
    assert_eq!(again.view, view);
    assert!(again.tree.regions.is_empty());
    assert!(
        stored(&w, spaces::TREE_REGION)
            .is_empty()
    );
}

/// A building the drawing view may change (the analysis suite's rules are
/// tested there).
struct Editable(std::sync::Mutex<serde_json::Value>);

impl ses_ports::BuildingSource for Editable {
    fn building(&self, _: NodeRef) -> ses_ports::SesResult<Option<serde_json::Value>> {
        Ok(Some(self.0.lock().unwrap().clone()))
    }
    fn set_building(
        &self,
        _: &Principal,
        _: NodeRef,
        parts: serde_json::Value,
    ) -> ses_ports::SesResult<()> {
        *self.0.lock().unwrap() = parts;
        Ok(())
    }
}

#[test]
fn details_are_graph_records_and_the_drawing_view_changes_the_building() {
    use crate::tree::DetailNode;
    let mut w = world();
    let (_eng, dft, project) = job(&w);
    let (s, mut tree) = crate::tree::rickert::rickert();
    let source = Arc::new(Editable(std::sync::Mutex::new(
        serde_json::to_value(&s).unwrap(),
    )));
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone())
        .with_building(source.clone());
    tree.details.push(DetailNode {
        id: "floor1.hanger1".into(),
        name: String::new(),
        parent: "floor1".into(),
        key: "hanger-face-mount".into(),
        at: vec!["floor1.joists1".into(), "floor1.beam1".into()],
        fastener: String::new(),
    });
    let saved = w
        .draft
        .save_tree(
            &dft,
            project,
            SaveTree {
                revision: 0,
                tree: tree.clone(),
                view: None,
            },
        )
        .unwrap();
    assert_eq!(saved.tree.details, tree.details);
    // One record, one hyperedge to the members it joins.
    let details = stored(&w, spaces::TREE_DETAIL);
    assert_eq!(details.len(), 1);
    let edges = w
        .graph
        .edges_at(&details[0].0, Some(crate::kinds::DETAIL_AT))
        .unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].attr("at"), Some("floor1.joists1 floor1.beam1"));
    // The drawing view makes the foundation longer; the tree's revision
    // moves so the windows redraw; the building is the owner's to keep.
    let fdn = s
        .parts
        .iter()
        .find(|p| matches!(p.kind, ses_criteria::parts::PartKind::Foundation { .. }))
        .unwrap()
        .id
        .clone();
    let after = w
        .draft
        .edit_building(
            &dft,
            project,
            BuildingEdit {
                part: fdn.clone(),
                key: "length".into(),
                value: 40.0,
            },
        )
        .unwrap();
    assert_eq!(after.revision, saved.revision + 1);
    let b: ses_criteria::parts::Structure =
        serde_json::from_value(after.building.unwrap()).unwrap();
    assert!(matches!(
        b.part(&fdn).unwrap().kind,
        ses_criteria::parts::PartKind::Foundation { length, .. } if length == 40.0
    ));
    // A bad number is refused, and the read-only source refuses outright.
    assert!(
        w.draft
            .edit_building(
                &dft,
                project,
                BuildingEdit {
                    part: fdn.clone(),
                    key: "length".into(),
                    value: -1.0,
                },
            )
            .is_err()
    );
}

#[test]
fn a_design_made_from_scratch_is_parts_and_sits_on_edges() {
    use crate::design::{Body, Face};
    use ses_units::Length;
    use ses_view::LVec3;
    use ses_view::make::{DrawPlane, Made, Outline};

    let w = world();
    let (eng, dft, project) = job(&w);
    let d = w
        .draft
        .create_design(
            &dft,
            project,
            NewDesign {
                name: "Lifting lug".into(),
                metric: false,
            },
        )
        .unwrap();
    assert!(d.design.parts.is_empty() && d.can_edit);

    // Draw a base plate on the bare grid, then a lug on its top.
    let mut design = d.design.clone();
    let world_plane = |z: Length| DrawPlane {
        zero: LVec3::new(Length::ZERO, Length::ZERO, z),
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    design
        .apply(&Made::Solid {
            on: None,
            plane: world_plane(Length::ZERO),
            outline: Outline::Rect {
                a: [Length::ZERO; 2],
                b: [Length::inches(12), Length::inches(8)],
            },
            depth: Length::inch_fraction(3, 4),
        })
        .unwrap();
    design
        .apply(&Made::Solid {
            on: Some("P1".into()),
            plane: world_plane(Length::inch_fraction(3, 4)),
            outline: Outline::Rect {
                a: [Length::inches(2), Length::inches(3)],
                b: [Length::inches(10), Length::inches(4)],
            },
            depth: Length::inches(6),
        })
        .unwrap();
    design
        .group(
            &["P1".into(), "P2".into()],
            crate::design::GroupLevel::Element,
            "Lug",
            "lug",
        )
        .unwrap();
    // The lug goes into a spreader bar assembly, repeated twice.
    let a = design
        .group(
            &["E1".into()],
            crate::design::GroupLevel::Assembly,
            "Bar",
            "spreader bar",
        )
        .unwrap();
    design.groups[1].repeat = Some(crate::design::Repeat {
        count: 2,
        spacing: "10'".into(),
        along: crate::design::Axis::X,
        skip: vec![],
    });
    assert_eq!(a, "A1");
    design.parts[1].material = "A36".into();
    // The lug's left side 2" in from the plate's left (ADR 0029).
    design.parts[1].rels.push(crate::design::Relate {
        kind: crate::design::RelKind::Flush,
        own: Face::Left,
        to: "P1".into(),
        face: Face::Left,
        offset: "-2\"".into(),
        locked: false,
        source: crate::design::Source::Typed,
    });
    let saved = w
        .draft
        .save_design(
            &dft,
            d.id,
            SaveDesign {
                revision: d.revision,
                design: design.clone(),
            },
        )
        .unwrap();
    assert_eq!(saved.revision, d.revision + 1);
    // It reads back exactly, relationships and all.
    assert_eq!(saved.design, design);
    let back = w.draft.get_design(&eng, d.id).unwrap();
    assert_eq!(back.design.parts[1].place.as_ref().unwrap().face, Face::Top);
    assert!(matches!(back.design.parts[0].body, Body::Block { .. }));

    // Every part and group is a thing in the project's system; P1 and E1
    // are marks. The place is a `rel.mates` edge between the two part
    // things, the flush is a `rel.flush` edge, and E1 is in A1 by
    // `thing.in`: relationships are links, not fields.
    let sys = things_of(&w, &eng, project);
    let node = |mark: &str| -> NodeRef {
        sys.model
            .things
            .iter()
            .find(|t| t.props.get("mark").map(String::as_str) == Some(mark))
            .unwrap_or_else(|| panic!("{mark} is not a thing"))
            .id
            .as_str()
            .parse()
            .unwrap()
    };
    let (p1, p2, e1, a1) = (node("P1"), node("P2"), node("E1"), node("A1"));
    assert!([p1, p2, e1, a1].iter().all(|n| n.space == spaces::SYSTEM_THING.id));
    assert_eq!(d.id.space, spaces::SYSTEM_THING.id);
    let mates = w.graph.edges_at(&p2, Some("rel.mates")).unwrap();
    assert_eq!(mates.len(), 1);
    assert_eq!((mates[0].role("on"), mates[0].attr("face")), (Some(p1), Some("top")));
    let flush = w.graph.edges_at(&p2, Some("rel.flush")).unwrap();
    assert_eq!(flush.len(), 1);
    let ins = w.graph.edges_at(&e1, Some("thing.in")).unwrap();
    assert!(ins.iter().any(|e| e.role("child") == Some(e1) && e.role("parent") == Some(a1)));

    // Saving the same design again keeps every node; only the design's own
    // record moves (its revision), so no part looks changed.
    let before: Vec<u64> = [p1, p2, e1, a1]
        .iter()
        .map(|n| w.graph.version(n).unwrap())
        .collect();
    let saved = w
        .draft
        .save_design(
            &dft,
            d.id,
            SaveDesign {
                revision: saved.revision,
                design: design.clone(),
            },
        )
        .unwrap();
    assert_eq!(saved.design, design);
    assert_eq!((node("P1"), node("P2"), node("E1"), node("A1")), (p1, p2, e1, a1));
    let after: Vec<u64> = [p1, p2, e1, a1]
        .iter()
        .map(|n| w.graph.version(n).unwrap())
        .collect();
    assert_eq!(before, after);

    // A stale save is refused; a part sitting on a missing part too.
    assert!(matches!(
        w.draft.save_design(
            &dft,
            d.id,
            SaveDesign {
                revision: d.revision,
                design: design.clone(),
            },
        ),
        Err(SesError::Conflict(_))
    ));
    let mut broken = design.clone();
    broken.parts.remove(0);
    assert!(
        w.draft
            .save_design(
                &dft,
                d.id,
                SaveDesign {
                    revision: saved.revision,
                    design: broken,
                },
            )
            .is_err()
    );

    let list = w.draft.list_designs(&eng, project).unwrap();
    assert_eq!((list.len(), list[0].parts), (1, 2));
    w.draft.delete_design(&dft, d.id).unwrap();
    assert!(w.draft.list_designs(&eng, project).unwrap().is_empty());
    assert!(w.graph.get(&p1).unwrap().is_none());
    let left = things_of(&w, &eng, project);
    assert!(left.model.things.iter().all(|t| !t.props.contains_key("mark")));
}

/// The project's system, as the system store reads it.
fn things_of(w: &World, p: &Principal, project: NodeRef) -> ses_system_store::Saved {
    ses_system_store::Store::trusted(w.graph.as_ref())
        .load(p, project)
        .unwrap()
}

#[test]
fn designs_saved_before_step_4_move_into_the_system_once() {
    let w = world();
    let (eng, _dft, project) = job(&w);
    let old = w.draft.write_old_design(project);
    assert_eq!(w.draft.move_designs().unwrap(), 1);
    assert_eq!(w.draft.move_designs().unwrap(), 0, "a second start copies nothing");
    // The old node is still there, and its id opens the moved design.
    assert!(w.graph.get(&old).unwrap().is_some());
    let by_old = w.draft.get_design(&eng, old).unwrap();
    assert_eq!(by_old.id.space, spaces::SYSTEM_THING.id);
    assert_eq!(by_old.revision, 3);
    let d = &by_old.design;
    assert_eq!(d.name, "Old bar");
    assert_eq!(d.parts.len(), 2);
    let pl = d.parts[1].place.as_ref().unwrap();
    assert_eq!((pl.on.as_str(), pl.at[0].as_str()), ("P1", "6\""));
    assert_eq!(d.parts[1].group.as_deref(), Some("E1"));
    assert_eq!(w.draft.list_designs(&eng, project).unwrap().len(), 1);
}

/// The stored records of a space, as plain values.
fn stored(w: &World, space: ses_ports::SpaceDecl) -> Vec<(NodeRef, serde_json::Value)> {
    w.graph
        .list(space)
        .unwrap()
        .into_iter()
        .map(|(n, b)| (n, super::store::raw(&b).expect("a drafting record")))
        .collect()
}


/// A joist floor: two beams on a sill, joists between them at 16" o.c.,
/// sizes from named values. It reopens exactly as typed.
#[test]
fn a_joist_floor_reopens_identical() {
    use crate::design::*;
    let w = world();
    let (eng, dft, project) = job(&w);
    let d = w
        .draft
        .create_design(
            &dft,
            project,
            NewDesign {
                name: "Floor F1".into(),
                metric: false,
            },
        )
        .unwrap();
    let s = |t: &str| t.to_string();
    let block = |x: &str, y: &str, z: &str| Body::Block {
        x: s(x),
        y: s(y),
        z: s(z),
    };
    let on = |to: &str, face: Face, at0: &str| Place {
        on: s(to),
        face,
        at: [s(at0), s("0")],
        gap: s(""),
        turn: 0,
        flip: false,
        locked: false,
        source: Source::Typed,
    };
    let part = |id: &str, name: &str, role: &str, body: Body, place: Option<Place>| Part {
        id: s(id),
        name: s(name),
        role: s(role),
        material: s("SPF #2"),
        group: Some(s("E1")),
        body,
        holes: vec![],
        place,
        repeat: None,
        rels: vec![],
    };
    let mut joist = part(
        "P4",
        "Joist",
        "joist",
        block("1'", "1 1/2\"", "joist_d"),
        Some(on("P1", Face::Top, "1'")),
    );
    joist.repeat = Some(Repeat {
        count: 10,
        spacing: s("16\""),
        along: Axis::Y,
        skip: vec![4],
    });
    joist.rels = vec![
        Relate {
            kind: RelKind::Flush,
            own: Face::Left,
            to: s("P2"),
            face: Face::Right,
            offset: s(""),
            locked: false,
            source: Source::Drawn,
        },
        Relate {
            kind: RelKind::UpTo,
            own: Face::Right,
            to: s("P3"),
            face: Face::Left,
            offset: s("1/2\""),
            locked: true,
            source: Source::Typed,
        },
    ];
    let floor = Design {
        name: s("Floor F1"),
        units: ses_units::System::Imperial,
        values: vec![
            Value {
                name: s("joist_d"),
                formula: s("9 1/4\""),
            },
            Value {
                name: s("beam_w"),
                formula: s("joist_d / 2"),
            },
        ],
        groups: vec![Group {
            id: s("E1"),
            name: s("Floor framing"),
            kind: s("floor"),
            level: GroupLevel::Assembly,
            parent: None,
            repeat: None,
        }],
        parts: vec![
            part("P1", "Sill", "", block("14'", "16'", "1 1/2\""), None),
            part(
                "P2",
                "Beam",
                "beam",
                block("beam_w", "16'", "joist_d"),
                Some(on("P1", Face::Top, "0")),
            ),
            part(
                "P3",
                "Beam",
                "beam",
                block("beam_w", "16'", "joist_d"),
                Some(on("P1", Face::Top, "13'")),
            ),
            joist,
        ],
    };
    let saved = w
        .draft
        .save_design(
            &dft,
            d.id,
            SaveDesign {
                revision: d.revision,
                design: floor.clone(),
            },
        )
        .unwrap();
    assert_eq!(saved.design, floor);
    assert_eq!(w.draft.get_design(&eng, d.id).unwrap().design, floor);
    // The window and the core still agree on where the joist ends.
    assert!(floor.solve().flags.is_empty(), "{:?}", floor.solve().flags);
    let sys = things_of(&w, &eng, project);
    let joist = sys
        .model
        .things
        .iter()
        .find(|t| t.props.get("mark").map(String::as_str) == Some("P4"))
        .unwrap();
    assert_eq!(joist.rels.len(), 2);
    assert_eq!(joist.body.sizes()[2], ses_units::Length::inch_fraction(37, 4));
}

/// System-core step 5: the building is things in the system store. The
/// drafting window reads it from there (no port), a tree node whose
/// parent is a building part is linked to that part's node, and Rickert
/// draws the same as from the port.
#[test]
fn the_tree_hangs_off_the_building_things_and_rickert_draws_the_same() {
    use ses_criteria::parts::things;
    let mut w = world();
    let (eng, dft, project) = job(&w);
    // The sheets as drawn from the port, before the building is things.
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone())
        .with_building(Arc::new(Rickert));
    let (building, tree) = crate::tree::rickert::rickert();
    w.draft
        .save_tree(
            &dft,
            project,
            SaveTree {
                revision: 0,
                tree: tree.clone(),
                view: None,
            },
        )
        .unwrap();
    let before = w.draft.sheet_svg(&eng, project, "S-1").unwrap();

    // The criteria put the building in the system store.
    let store = ses_system_store::Store::trusted(w.graph.as_ref());
    let root = ses_system::ThingId::new("new:project");
    let mut model = ses_system::Model {
        things: vec![ses_system::Thing::new(
            root.clone(),
            "project",
            ses_system::Level::System,
        )],
    };
    let b = ses_system::ThingId::new("new:building");
    model.things.extend(things::to_things(
        &building,
        &b,
        Some(&root),
        &Default::default(),
    ));
    store
        .save(&eng, project, 0, Some(&root), &model, &[])
        .unwrap();
    // No port now: the window reads the things.
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone());
    let got = w.draft.get_tree(&dft, project).unwrap();
    let read: ses_criteria::parts::Structure =
        serde_json::from_value(got.building.unwrap()).unwrap();
    // Framing systems stay the criteria's nodes; drafting does not read
    // them.
    let mut bare = building.clone();
    bare.systems.clear();
    assert_eq!(read, bare);
    assert_eq!(got.tree, tree);
    assert_eq!(w.draft.sheet_svg(&eng, project, "S-1").unwrap(), before);

    // Saving the tree links its nodes to the building parts by node.
    w.draft
        .save_tree(
            &dft,
            project,
            SaveTree {
                revision: got.revision,
                tree: tree.clone(),
                view: None,
            },
        )
        .unwrap();
    let saved = store.load(&eng, project).unwrap();
    let bid = saved
        .model
        .things
        .iter()
        .find(|t| t.kind.as_str() == things::KIND)
        .unwrap()
        .id
        .clone();
    let parts = things::marks(&bid, &saved.model);
    let on_part = tree
        .nodes
        .iter()
        .find(|n| parts.contains_key(&n.parent))
        .expect("a tree node hangs off a building part");
    let part: NodeRef = parts[&on_part.parent].as_str().parse().unwrap();
    let children = w
        .graph
        .edges_at(&part, Some(crate::kinds::CHILD_OF))
        .unwrap();
    assert!(
        children.iter().any(|e| e.role("parent") == Some(part)),
        "{} is linked to {}",
        on_part.id,
        on_part.parent
    );
    assert_eq!(w.draft.get_tree(&dft, project).unwrap().tree, tree);
}

/// ADR 0051: a drafter reads a plan PDF, checks some finds, changes one
/// kind, marks one not structural, builds, and builds again: the walls
/// keep their things, a find unchecked since loses its thing, and the
/// finds link to the things they made.
#[test]
fn a_scanned_plan_is_checked_and_built_into_things() {
    use crate::scan::{ScanReview, Status};
    let w = world();
    let (eng, dft, project) = job(&w);
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    // Readers on the project cannot read drawings in; drafters can.
    let outsider = person(&w, "Olive", &[Role::Engineer]);
    assert!(matches!(w.draft.create_scan(&outsider, project, "A-1", &pdf), Err(SesError::Forbidden(_))));
    let scan = w.draft.create_scan(&dft, project, "Sample set", &pdf).unwrap();
    assert_eq!(scan.views.len(), 1);
    let v = &scan.views[0];
    assert_eq!(v.title, "MAIN FLOOR PLAN");
    assert!(!v.lines.is_empty());
    let door = v.finds.iter().find(|f| f.proposed == "filler/door").unwrap();
    assert!(door.host.is_some(), "an opening links to its wall");
    assert_eq!(w.draft.list_scans(&eng, project).unwrap()[0].unchecked, v.finds.len());

    // Nothing checked: nothing to build.
    let r = w.draft.get_review(&dft, scan.summary.id).unwrap();
    assert!(matches!(w.draft.build_scan(&dft, scan.summary.id, Some(r.revision)), Err(SesError::Invalid(_))));

    // Check everything; the partition is a bearing wall, so change nothing
    // there, but call the stair not structural and the window a void.
    let mut review: ScanReview = r.review.clone();
    for f in &mut review.finds {
        f.status = Status::Confirmed;
    }
    let stair = v.finds.iter().find(|f| f.key == "S1").unwrap().id;
    let window = v.finds.iter().find(|f| f.proposed == "filler/window").unwrap().id;
    review.finds.iter_mut().find(|f| f.id == stair).unwrap().status = Status::Rejected;
    review.finds.iter_mut().find(|f| f.id == window).unwrap().kind = "void/opening".into();
    // A stale copy is refused; a kind the library lacks is refused.
    assert!(matches!(w.draft.save_review(&dft, scan.summary.id, Some(r.revision + 7), review.clone()), Err(SesError::Conflict(_))));
    let mut wrong = review.clone();
    wrong.finds[0].kind = "spaceship".into();
    assert!(matches!(w.draft.save_review(&dft, scan.summary.id, Some(r.revision), wrong), Err(SesError::Invalid(_))));
    let saved = w.draft.save_review(&dft, scan.summary.id, Some(r.revision), review.clone()).unwrap();
    assert!(saved.revision > r.revision);
    assert_eq!(saved.review, review);
    // The kind is an edge to the kind library, and who checked it is an edge.
    let is: Vec<_> = w.graph.edges_at(&window, Some(super::scan::kinds::IS)).unwrap();
    assert_eq!(is.len(), 1);
    assert_eq!(is[0].role("kind"), Some(ses_system::kind_node("void/opening")));
    assert_eq!(w.graph.edges_at(&window, Some(super::scan::kinds::CHECKED_BY)).unwrap()[0].role("person"), Some(dft.person));

    let (after, notes) = w.draft.build_scan(&dft, scan.summary.id, Some(saved.revision)).unwrap();
    assert!(notes[0].starts_with("Built"), "{notes:?}");
    let sys = things_of(&w, &eng, project);
    let takeoff = sys.model.things.iter().find(|t| t.kind.as_str() == crate::scan::TAKEOFF_KIND).unwrap();
    let inside: Vec<&ses_system::Thing> = sys.model.things.iter().filter(|t| t.id != takeoff.id && sys.model.within(&t.id, &takeoff.id)).collect();
    let count = |k: &str| inside.iter().filter(|t| t.kind.as_str() == k).count();
    assert_eq!(count("floor"), 1);
    assert_eq!(count("wall"), 5);
    assert_eq!(count("void/opening"), 1, "the window, now a void; the stair was rejected");
    assert_eq!(count("filler/door"), 1);
    // Walls are placed on the floor by dimensions, not coordinates.
    let floor = inside.iter().find(|t| t.kind.as_str() == "floor").unwrap();
    assert!(inside.iter().filter(|t| t.kind.as_str() == "wall").all(|t| t.place.as_ref().is_some_and(|p| p.on == floor.id && p.face == "top")));
    let dto = w.draft.get_scan(&eng, scan.summary.id).unwrap();
    assert_eq!(dto.built.as_deref(), Some(takeoff.id.as_str()));
    let made_wall = dto.views[0].finds.iter().find(|f| f.key == "W1").unwrap().made.clone().unwrap();

    // Uncheck the door, build again: the door goes, W1 keeps its thing.
    let mut review = after.review.clone();
    let door_pick = review.finds.iter_mut().find(|f| f.id == door.id).unwrap();
    door_pick.status = Status::Unchecked;
    let saved = w.draft.save_review(&dft, scan.summary.id, Some(after.revision), review).unwrap();
    w.draft.build_scan(&dft, scan.summary.id, Some(saved.revision)).unwrap();
    let sys = things_of(&w, &eng, project);
    assert_eq!(sys.model.things.iter().filter(|t| t.kind.as_str() == crate::scan::TAKEOFF_KIND).count(), 1);
    assert!(!sys.model.things.iter().any(|t| t.kind.as_str() == "filler/door"));
    let dto = w.draft.get_scan(&eng, scan.summary.id).unwrap();
    assert_eq!(dto.views[0].finds.iter().find(|f| f.key == "W1").unwrap().made.as_deref(), Some(made_wall.as_str()));
    assert!(dto.views[0].finds.iter().find(|f| f.id == door.id).unwrap().made.is_none());

    // Deleting the set keeps what it built.
    w.draft.delete_scan(&dft, scan.summary.id).unwrap();
    assert!(w.draft.list_scans(&eng, project).unwrap().is_empty());
    assert!(things_of(&w, &eng, project).model.things.iter().any(|t| t.kind.as_str() == crate::scan::TAKEOFF_KIND));
}

/// ADR 0052: the structure is proposed from the plans as checked, kept as
/// finds a person checks like any other, proposed again without losing
/// what was checked, built (footings) and drawn as structural sheets.
#[test]
fn a_read_set_proposes_its_structure_and_draws_sheets() {
    use crate::scan::{LAYOUT_TITLE, Status};
    let w = world();
    let (eng, dft, project) = job(&w);
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let scan = w.draft.create_scan(&dft, project, "Sample set", &pdf).unwrap();
    let id = scan.summary.id;
    let r = w.draft.get_review(&dft, id).unwrap();
    // A stale revision is refused.
    assert!(matches!(w.draft.frame_scan(&dft, id, Some(r.revision + 3)), Err(SesError::Conflict(_))));
    let (r, notes) = w.draft.frame_scan(&dft, id, Some(r.revision)).unwrap();
    assert!(notes[0].starts_with("Proposed"), "{notes:?}");
    let dto = w.draft.get_scan(&eng, id).unwrap();
    let layout = dto.views.iter().find(|v| v.title == LAYOUT_TITLE).unwrap();
    let keys: Vec<&str> = layout.finds.iter().map(|f| f.key.as_str()).collect();
    assert!(keys.iter().any(|k| k.starts_with("FTG")), "{keys:?}");
    assert!(keys.contains(&"R1") && keys.contains(&"R2"), "{keys:?}");
    assert!(keys.iter().any(|k| k.starts_with('H')), "headers over the openings: {keys:?}");
    // A footing links to the wall it is under.
    let ftg = layout.finds.iter().find(|f| f.key == "FTG1").unwrap();
    assert!(ftg.host.is_some_and(|h| dto.views[0].finds.iter().any(|f| f.id == h)));

    // Check the floor, FTG1, and call R1 a truss; propose again: all kept.
    let mut review = r.review.clone();
    let d = dto.views[0].finds.iter().find(|f| f.key == "D").unwrap().id;
    review.finds.iter_mut().find(|p| p.id == d).unwrap().status = Status::Confirmed;
    let pick = review.finds.iter_mut().find(|p| p.id == ftg.id).unwrap();
    pick.status = Status::Confirmed;
    let r1 = layout.finds.iter().find(|f| f.key == "R1").unwrap().id;
    let p1 = review.finds.iter_mut().find(|p| p.id == r1).unwrap();
    p1.kind = "member/truss".into();
    p1.status = Status::Confirmed;
    let saved = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    let (again, _) = w.draft.frame_scan(&dft, id, Some(saved.revision)).unwrap();
    let kept = again.review.finds.iter().find(|p| p.id == ftg.id).unwrap();
    assert_eq!(kept.status, Status::Confirmed);
    let kept = again.review.finds.iter().find(|p| p.id == r1).unwrap();
    assert_eq!((kept.status, kept.kind.as_str()), (Status::Confirmed, "member/truss"));
    assert_eq!(w.draft.get_scan(&eng, id).unwrap().views.iter().filter(|v| v.title == LAYOUT_TITLE).count(), 1);

    // Build: the checked footing is a thing under the floor.
    let (_, notes) = w.draft.build_scan(&dft, id, Some(again.revision)).unwrap();
    // The checked truss bay is built too, on the walls that carry it (ADR 0065).
    assert!(notes.iter().any(|n| n.contains("bays are built on the walls that carry them")), "{notes:?}");
    let sys = things_of(&w, &eng, project);
    assert!(sys.model.things.iter().any(|t| t.kind.as_str() == "member/truss" && t.props.get("scan.key").map(String::as_str) == Some("R1")));
    let f = sys.model.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some("FTG1")).unwrap();
    assert_eq!(f.kind.as_str(), "support/footing");
    assert_eq!(f.place.as_ref().unwrap().face, "bottom");

    // The sheets are made from the drawing (ADR 0066): foundation, roof
    // framing, schedules; the stair was not checked, so not built, so it
    // has no sheet; R2 was not built, so the roof sheet does not show it.
    let sheets = w.draft.scan_sheets(&eng, id, false).unwrap();
    let names: Vec<&str> = sheets.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(names, vec!["FOUNDATION PLAN", "ROOF FRAMING", "SCHEDULES & NOTES"]);
    assert!(sheets[0].svg.contains("FTG1<") || sheets[0].svg.contains(">FTG1"), "a built footing carries no ?");
    assert!(sheets[1].svg.contains(">R1<"), "the built truss bay is drawn");
    assert!(!sheets[1].svg.contains(">R2"), "R2 is not in the drawing, so not on the sheet");
    assert!(sheets[0].svg.contains("DRAWN FROM AN OLDER COPY"));
}

/// aj 2026-12-15: the sheets are made from the drawing, and a person draws
/// the joists, rafters, trusses and the beams that hold them up.
#[test]
fn framing_is_drawn_by_hand_and_the_sheets_follow_the_drawing() {
    use crate::scan::{AddFind, FindShape, LAYOUT_TITLE, Status};
    let w = world();
    let (eng, dft, project) = job(&w);
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let scan = w.draft.create_scan(&dft, project, "Sample set", &pdf).unwrap();
    let id = scan.summary.id;
    let plan = &scan.views[0];
    // Nothing built yet: no sheets, and it says why.
    let err = w.draft.scan_sheets(&eng, id, false).unwrap_err();
    assert!(format!("{err:?}").contains("not drawn in the 3D model yet"), "{err:?}");
    let r = w.draft.get_review(&dft, id).unwrap();
    let bay = AddFind { view: plan.id, kind: "member/beam/rafter".into(), host: None, shape: FindShape::Rect { x0: 1.0, y0: 1.0, x1: 9.0, y1: 21.0 }, plan: Some("roof".into()), props: vec![] };
    let (r, _) = w.draft.frame_scan(&dft, id, Some(r.revision)).unwrap();
    // Rafters and a beam drawn on the plan go to the structural layout.
    let r = w.draft.add_find(&dft, id, Some(r.revision), bay).unwrap();
    let beam = AddFind { view: plan.id, kind: "member/beam".into(), host: None, shape: FindShape::Line { a: [1.0, 11.0], b: [9.0, 11.0], width: 5.25 / 12.0 }, plan: Some(format!("walls:{}", plan.title)), props: vec![] };
    let r = w.draft.add_find(&dft, id, Some(r.revision), beam).unwrap();
    let dto = w.draft.get_scan(&eng, id).unwrap();
    let layout = dto.views.iter().find(|v| v.title == LAYOUT_TITLE).unwrap();
    let rn = layout.finds.iter().find(|f| f.key == "RN1").expect("the rafters drawn by hand");
    assert_eq!(rn.prop("span"), Some("x"), "rafters span the short way");
    assert!(rn.prop("pitch").is_some() && rn.prop("spacing_in") == Some("24"));
    let off = plan.offset;
    assert!((rn.shape.bounds()[0] - (1.0 + off[0])).abs() < 1e-9, "moved into the layout's frame");
    assert!(layout.finds.iter().any(|f| f.key == "BN1" && f.prop("plan").is_some_and(|p| p.starts_with("walls:"))));
    // Proposing again keeps what was drawn by hand.
    let (r, _) = w.draft.frame_scan(&dft, id, Some(r.revision)).unwrap();
    let dto = w.draft.get_scan(&eng, id).unwrap();
    let layout = dto.views.iter().find(|v| v.title == LAYOUT_TITLE).unwrap();
    assert!(layout.finds.iter().any(|f| f.key == "RN1") && layout.finds.iter().any(|f| f.key == "BN1"));
    // Check the plan and the hand-drawn framing only; build; the sheets
    // show those and none of the unchecked proposal.
    let mut review = r.review.clone();
    let mine: Vec<_> = plan.finds.iter().map(|f| f.id).chain(layout.finds.iter().filter(|f| f.key == "RN1" || f.key == "BN1").map(|f| f.id)).collect();
    for p in review.finds.iter_mut() {
        p.status = if mine.contains(&p.id) { Status::Confirmed } else { Status::Unchecked };
    }
    let saved = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    w.draft.build_scan(&dft, id, Some(saved.revision)).unwrap();
    let sys = things_of(&w, &eng, project);
    assert!(sys.model.things.iter().any(|t| t.props.get("scan.key").map(String::as_str) == Some("RN1") && t.kind.as_str() == "member/beam/rafter"));
    assert!(sys.model.things.iter().any(|t| t.props.get("scan.key").map(String::as_str) == Some("BN1") && t.kind.as_str() == "member/beam"));
    let sheets = w.draft.scan_sheets(&eng, id, false).unwrap();
    let all: String = sheets.iter().map(|s| s.svg.as_str()).collect();
    assert!(all.contains(">RN1<") && all.contains(">BN1<"), "what was drawn is on the sheets");
    assert!(!all.contains(">R1<") && !all.contains("FTG1"), "unchecked proposals are not in the drawing, so not on the sheets");
    // The scene draws the rafters one by one.
    let scene = w.draft.scan_scene(&eng, id).unwrap();
    assert!(scene.nodes.iter().any(|n| n.pieces.len() > 3), "members at their spacing");
}

/// aj 2026-12-14: walls marked bearing, shear or not structural; a wall end
/// moved; the roof overhang typed; stairs framed; shear walls brace the
/// roof for lateral; the takeoff drawn as nested nodes.
#[test]
fn wall_roles_moves_overhangs_stairs_and_the_takeoff_scene() {
    use crate::scan::{FindShape, LAYOUT_TITLE, Roles, Status};
    let w = world();
    let (eng, dft, project) = job(&w);
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let scan = w.draft.create_scan(&dft, project, "Sample set", &pdf).unwrap();
    let id = scan.summary.id;
    let plan = &scan.views[0];
    let r = w.draft.get_review(&dft, id).unwrap();
    // Tick everything on the plan; the interior partition is not
    // structural, one exterior wall is made shorter by 1 ft.
    let mut review = r.review.clone();
    for p in review.finds.iter_mut() {
        p.status = Status::Confirmed;
    }
    let walls: Vec<&crate::scan::FindDto> = plan.finds.iter().filter(|f| f.proposed == "wall").collect();
    let inner = walls.iter().find(|f| f.prop("exterior") == Some("false")).expect("an interior wall");
    review.finds.iter_mut().find(|p| p.id == inner.id).unwrap().roles = Some(Roles::NONE);
    let outer = walls.iter().find(|f| f.prop("exterior") == Some("true")).unwrap();
    let FindShape::Line { a, b, width } = outer.shape.clone() else { panic!() };
    let runs_x = (a[1] - b[1]).abs() < 1e-6;
    let moved = if runs_x { FindShape::Line { a, b: [b[0] - 1.0, b[1]], width } } else { FindShape::Line { a, b: [b[0], b[1] - 1.0], width } };
    review.finds.iter_mut().find(|p| p.id == outer.id).unwrap().moved = Some(moved.clone());
    let saved = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    let back = saved.review.finds.iter().find(|p| p.id == inner.id).unwrap();
    assert_eq!(back.roles, Some(Roles::NONE));
    assert_eq!(saved.review.finds.iter().find(|p| p.id == outer.id).unwrap().moved, Some(moved));
    // The read shape stays on the find.
    assert_eq!(w.draft.get_scan(&eng, id).unwrap().views[0].finds.iter().find(|f| f.id == outer.id).unwrap().shape, outer.shape);

    // Propose: the stair gets stringers (and a footing at its foot on this
    // one-storey set); type a 2 ft eave on R1 and propose again.
    let (r, _) = w.draft.frame_scan(&dft, id, Some(saved.revision)).unwrap();
    let dto = w.draft.get_scan(&eng, id).unwrap();
    let layout = dto.views.iter().find(|v| v.title == LAYOUT_TITLE).unwrap();
    let keys: Vec<&str> = layout.finds.iter().map(|f| f.key.as_str()).collect();
    assert!(keys.contains(&"STR1") && keys.contains(&"FTG-S1"), "{keys:?}");
    let r1 = layout.finds.iter().find(|f| f.key == "R1").unwrap();
    let before = r1.shape.bounds();
    let mut review = r.review.clone();
    review.finds.iter_mut().find(|p| p.id == r1.id).unwrap().set = vec![("eave_ft".into(), "3".into())];
    let saved = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    let (r, _) = w.draft.frame_scan(&dft, id, Some(saved.revision)).unwrap();
    let dto = w.draft.get_scan(&eng, id).unwrap();
    let r1b = dto.views.iter().find(|v| v.title == LAYOUT_TITLE).unwrap().finds.iter().find(|f| f.key == "R1").unwrap();
    let after = r1b.shape.bounds();
    let grew = ((after[2] - after[0]) * (after[3] - after[1])) > ((before[2] - before[0]) * (before[3] - before[1]));
    assert!(grew, "a 3 ft eave makes the rafter bay bigger: {before:?} -> {after:?}");
    assert_eq!(r.review.finds.iter().find(|p| p.id == r1b.id).unwrap().value("eave_ft"), Some("3"));

    // Check the headers and lintels too, so they are built in their walls.
    let mut review = r.review.clone();
    let heads: Vec<ses_ports::NodeRef> = dto.views.iter().find(|v| v.title == LAYOUT_TITLE).unwrap().finds.iter().filter(|f| f.key.starts_with('H')).map(|f| f.id).collect();
    assert!(!heads.is_empty());
    for p in review.finds.iter_mut().filter(|p| heads.contains(&p.id)) {
        p.status = Status::Confirmed;
    }
    let r = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();

    // Build: roles on the walls, the moved length, shear walls brace a
    // roof diaphragm on lettered and numbered lines.
    let (_, notes) = w.draft.build_scan(&dft, id, Some(r.revision)).unwrap();
    let sys = things_of(&w, &eng, project);
    let key = |k: &str| sys.model.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(k)).unwrap_or_else(|| panic!("{k} built: {notes:?}"));
    let part = key(&inner.key);
    assert_eq!((part.props.get("bearing").map(String::as_str), part.props.get("shear").map(String::as_str)), (Some("false"), Some("false")));
    let ext = key(&outer.key);
    assert_eq!(ext.props.get("shear").map(String::as_str), Some("true"));
    let FindShape::Line { a, b, .. } = &outer.shape else { panic!() };
    let read_len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    let built_len = ext.body.sizes()[if runs_x { 0 } else { 1 }].to_ft_f64();
    assert!((built_len - (read_len - 1.0)).abs() < 0.1, "built {built_len} from a {read_len} ft wall moved 1 ft shorter");
    let roof = sys.model.things.iter().find(|t| t.kind.as_str() == "roof").expect("a roof diaphragm to brace");
    let braces: Vec<&ses_system::Constraint> = sys.model.things.iter().flat_map(|t| &t.rels).filter(|c| c.meaning == ses_system::Meaning::Braces).collect();
    assert!(braces.len() >= 4 && braces.iter().all(|c| c.to == roof.id), "{braces:?}");
    assert!(braces.iter().any(|c| c.face == "A") && braces.iter().any(|c| c.face == "1"));
    // Lateral sees one flow from the roof to its shear walls.
    let flows = ses_system::derive_flows(&sys.model, &ses_system::builtin_flow_rules().unwrap());
    assert!(flows.iter().any(|f| f.from.thing == roof.id), "{flows:?}");

    // The drafting window: the takeoff as nested nodes, braces as wires.
    let scene = w.draft.scan_scene(&eng, id).unwrap();
    assert_eq!(scene.nodes[0].level, ses_view::scene::Level::System);
    let wall_node = scene.nodes.iter().position(|n| n.key == ext.id.as_str()).unwrap();
    let parent = scene.nodes[wall_node].parent.unwrap() as usize;
    assert_eq!(scene.nodes[parent].level, ses_view::scene::Level::Assembly, "a wall sits in its storey");
    assert!(scene.links.iter().any(|l| l.label.starts_with("Braces at")), "{:?}", scene.links);

    // Headers and lintels are things inside their walls, over openings.
    let over: Vec<&ses_system::Thing> = sys.model.things.iter().filter(|t| t.kind.as_str().contains("header") || t.kind.as_str().contains("lintel")).collect();
    assert!(!over.is_empty(), "{notes:?}");
    let hdr = over[0];
    let host = hdr.parent.clone().unwrap();
    assert!(sys.model.things.iter().any(|t| t.id == host && t.kind.as_str() == "wall"), "a header sits in a wall");
    // In 3D the wall is cut through at each opening and stays shut until
    // close; then its header shows (and a lintel's bars, closer still).
    let wn = scene.nodes.iter().position(|n| n.key == host.as_str()).unwrap();
    assert!(scene.nodes[wn].pieces.iter().any(|p| p.cut), "the wall has its openings cut");
    assert!(scene.open_px.iter().any(|(i, _)| *i as usize == wn));
    let hn = scene.nodes.iter().position(|n| n.key == hdr.id.as_str()).unwrap();
    let (lo, hi) = scene.extent().unwrap();
    let mid = (lo + hi) / 2.0;
    let ft = |v: f64| v * ses_units::length::Q_PER_FT as f64;
    let cam = |d: f64, at: glam::DVec3| {
        ses_view::camera::Camera::looking_at(
            ses_view::lvec::LVec3::from_q(at + glam::DVec3::new(0.0, -ft(d), ft(d) * 0.4)),
            ses_view::lvec::LVec3::from_q(at),
            glam::DVec3::Z,
            ses_view::camera::Projection::Perspective { fov_y: 45f64.to_radians() },
            (1000.0, 800.0),
        )
    };
    let far = scene.visible(&cam(120.0, mid));
    assert!(far.contains(&wn), "from across the site the wall is drawn whole");
    assert!(!far.contains(&hn));
    let hf = scene.nodes[hn].frame.pos.q();
    let near = scene.visible(&cam(2.0, hf));
    assert!(near.contains(&hn) && !near.contains(&wn), "up close the wall opens to its header");
}

/// ADR 0059: a set is measured when read and linked to an office; its
/// answers teach the learner; the next set from the same office is linked
/// without asking, and the learner proposes what the person answered last
/// time (a rejected wall, a changed kind), with reasons; the sheets are
/// drawn in the office's pens; deleting a set forgets its style.
#[test]
fn the_learner_remembers_an_office() {
    use crate::learn::{EditProfile, NONE, SetProfile};
    use crate::scan::Status;
    let w = world();
    let (_eng, dft, project) = job(&w);
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let one = w.draft.create_scan(&dft, project, "Set one", &pdf).unwrap().summary.id;
    let l = w.draft.learned(&dft, one).unwrap();
    assert_eq!(l.profile, None, "no office yet");
    let style = l.style.clone().expect("a CAD set is measured");
    assert!(style.pens_in[0] > 0.0 && !style.text_in.is_empty(), "{style:?}");
    assert!(style.layers.iter().any(|(n, _)| n == "A-WALL"), "{:?}", style.layers);
    assert_eq!(l.lessons, 0);
    assert!(l.finds.iter().all(|f| f.agrees), "with no lessons the learner agrees with the reader");

    let l = w.draft.set_scan_profile(&dft, one, SetProfile { profile: None, new_name: Some("Anderson Architects".into()) }).unwrap();
    let office = l.profile.expect("linked");
    assert_eq!(l.profile_name, "Anderson Architects");

    // The person answers each set: the same wall rejected, the rest ticked.
    let dto = w.draft.get_scan(&dft, one).unwrap();
    let wall = dto.views[0].finds.iter().filter(|f| f.proposed == "wall").max_by_key(|f| f.key.clone()).unwrap().clone();
    let answer = |id| {
        let keys: std::collections::BTreeMap<_, _> = w.draft.get_scan(&dft, id).unwrap().views[0].finds.iter().map(|f| (f.id, f.key.clone())).collect();
        let r = w.draft.get_review(&dft, id).unwrap();
        let mut review = r.review.clone();
        for p in &mut review.finds {
            p.status = if keys[&p.id] == wall.key { Status::Rejected } else { Status::Confirmed };
        }
        w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    };
    answer(one);
    let per_set = dto.views[0].finds.len();

    // Set two, same office: linked by its look.
    let two = w.draft.create_scan(&dft, project, "Set two", &pdf).unwrap().summary.id;
    let l = w.draft.learned(&dft, two).unwrap();
    assert_eq!(l.profile, Some(office), "linked by likeness {:?}", l.likely);
    assert_eq!(l.likely[0].0, office);
    assert!(l.likely[0].2 > 0.99);
    assert!(l.lessons < 10 && l.finds.iter().all(|f| f.agrees), "still learning");
    answer(two);

    // Set three: the learner remembers.
    let two = w.draft.create_scan(&dft, project, "Set three", &pdf).unwrap();
    let l = w.draft.learned(&dft, two.summary.id).unwrap();
    let answered = 2 * per_set;
    assert_eq!(l.lessons, answered);
    assert_eq!(l.profile_lessons, answered);
    let twin = two.views[0].finds.iter().find(|f| f.key == wall.key).unwrap();
    let said = l.find(twin.id).unwrap();
    assert_eq!(said.label, NONE, "{said:?}");
    assert!(!said.agrees);
    assert!(said.reasons.iter().any(|r| r.starts_with("Like ")), "{:?}", said.reasons);
    // The rejected twin is the least sure (it disagrees with the reader).
    assert_eq!(l.order[0], twin.id, "{:?}", l.finds);
    let other = two.views[0].finds.iter().find(|f| f.key != wall.key && f.proposed == "wall").unwrap();
    assert!(l.find(other.id).unwrap().agrees);

    // The profile page: lessons, what was answered, the look.
    let profiles = w.draft.list_profiles(&dft).unwrap();
    assert_eq!(profiles.len(), 1);
    let pr = &profiles[0];
    assert_eq!((pr.sets, pr.lessons), (3, answered));
    assert!(pr.answers.iter().any(|(g, a, n)| g == "wall" && a == NONE && *n == 2), "{:?}", pr.answers);
    assert!(pr.style.is_some());

    // Sheets are drawn in the office's pens.
    let pen = format!("stroke-width: {:.4}", style.pens_in[2]);
    // (Sheets are made from the drawing: build it first.)
    let r = w.draft.get_review(&dft, two.summary.id).unwrap();
    let mut review = r.review.clone();
    for p in review.finds.iter_mut() {
        p.status = Status::Confirmed;
    }
    let saved = w.draft.save_review(&dft, two.summary.id, Some(r.revision), review).unwrap();
    w.draft.build_scan(&dft, two.summary.id, Some(saved.revision)).unwrap();
    let sheets = w.draft.scan_sheets(&dft, two.summary.id, false).unwrap();
    assert!(!sheets.is_empty() && sheets[0].svg.contains(&pen), "{pen}");
    let pr = w.draft.edit_profile(&dft, office, None, EditProfile { name: Some("Anderson".into()), ours: Some(true) }).unwrap();
    assert!(pr.ours && pr.name == "Anderson");
    assert_eq!(w.draft.learned(&dft, two.summary.id).unwrap().writes_as.as_deref(), Some("Anderson"));

    // Deleting a set takes its measured style with it.
    let styles = |w: &World| w.graph.list(ses_ports::spaces::READ_STYLE).unwrap().len();
    assert_eq!(styles(&w), 3);
    w.draft.delete_scan(&dft, one).unwrap();
    assert_eq!(styles(&w), 2);
    assert_eq!(w.draft.list_profiles(&dft).unwrap()[0].sets, 2);
}

/// ADR 0173: what the reader missed is added with its mark, a misread mark
/// is put right everywhere, a wall splits on its line with its openings and
/// joins back, and the original sheet lies behind it all.
#[test]
fn a_person_adds_splits_and_corrects_what_was_read() {
    use crate::scan::add::{self, Plans, TOOLS};
    use crate::scan::{FindDto, FindPick, FindShape, SplitFind, Status};
    let mut w = world();
    let files = std::sync::Arc::new(MemFiles::default());
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone()).with_files(files.clone());
    let (eng, dft, project) = job(&w);
    let cad = ses_plan_read::sample::cad_plan_pdf();
    let scan = w.draft.create_scan(&dft, project, "Sample set", &cad).unwrap();
    let id = scan.summary.id;
    let view = scan.views[0].id;
    let all = || -> Vec<(FindDto, FindPick)> {
        let r = w.draft.get_review(&dft, id).unwrap().review;
        w.draft.get_scan(&eng, id).unwrap().views[0].finds.iter().map(|f| (f.clone(), r.finds.iter().find(|p| p.id == f.id).unwrap().clone())).collect()
    };
    let rev = || w.draft.get_review(&dft, id).unwrap().revision;
    let named = |key: &str| all().into_iter().find(|(f, _)| f.key == key).unwrap_or_else(|| panic!("no {key}"));

    // One of everything, each where a drag or a click puts it. With no
    // structure proposed, framing goes on the plan itself.
    let title = scan.views[0].title.clone();
    let plans = Plans { over: "roof".into(), walls: format!("walls:{title}") };
    let wall = all().into_iter().filter(|(f, _)| f.proposed == "wall" && f.shape.runs_x() == Some(true) && all().iter().any(|(o, _)| o.host == Some(f.id))).max_by(|a, b| { let l = |x: &(FindDto, FindPick)| { let b = x.0.shape.bounds(); b[2] - b[0] }; l(a).total_cmp(&l(b)) }).unwrap().0;
    let gap = all().into_iter().find(|(o, _)| o.host == Some(wall.id)).unwrap().0;
    let g = gap.shape.bounds();
    let on_gap = [(g[0] + g[2]) / 2.0, (g[1] + g[3]) / 2.0];
    for t in TOOLS {
        let (a, b) = match t.label {
            "Header" => (on_gap, on_gap),
            _ => ([on_gap[0], on_gap[1]], [on_gap[0] + 6.0, on_gap[1] + if t.draws == add::Draws::Area { 6.0 } else { 0.0 }]),
        };
        let body = add::make(t, view, a, b, "M7", &plans, &all()).unwrap();
        w.draft.add_find(&dft, id, Some(rev()), body).unwrap_or_else(|e| panic!("{}: {e}", t.label));
    }
    let beam = named("BN1");
    assert_eq!((beam.0.prop("mark"), beam.0.prop("plan"), beam.1.status), (Some("M7"), None, Status::Confirmed));
    assert_eq!((named("PN1").0.prop("size"), named("HN1").0.prop("product"), named("LN1").0.host), (Some("M7"), Some("M7"), Some(gap.id)));
    assert!(named("TN1").0.prop("span").is_some());
    // The trial floor, walls and roof go: the rest of this is about one wall.
    let mut r = w.draft.get_review(&dft, id).unwrap();
    for p in r.review.finds.iter_mut() {
        let k = all().into_iter().find(|(f, _)| f.id == p.id).unwrap().0.key;
        let trial = ["DN", "RDN", "WN", "KN", "OP", "FN"].iter().any(|x| k.starts_with(x)) || k.contains(".O") && k != gap.key;
        p.status = if trial { Status::Rejected } else { Status::Confirmed };
        if k == "BN1" {
            p.set.push(("mark".into(), "M9".into()));
        }
    }
    w.draft.save_review(&dft, id, Some(r.revision), r.review).unwrap();

    // Not through a door; beside it, the door goes with its side.
    let b = wall.shape.bounds();
    let y = (b[1] + b[3]) / 2.0;
    let e = w.draft.split_find(&dft, id, Some(rev()), SplitFind { find: wall.id, at: [on_gap[0], y], across_x: false }).unwrap_err();
    assert!(e.to_string().contains(&gap.key), "{e}");
    let cut = g[0] - 1.0;
    assert!(cut > b[0] + 1.0, "room for a piece west of the opening");
    assert!(w.draft.split_find(&dft, id, Some(rev() - 1), SplitFind { find: wall.id, at: [cut, y], across_x: false }).is_err());
    w.draft.split_find(&dft, id, Some(rev()), SplitFind { find: wall.id, at: [cut, y], across_x: false }).unwrap();
    let (one, two) = (named(&wall.key), named(&format!("{}b", wall.key)));
    assert!((one.1.moved.as_ref().unwrap().bounds()[2] - cut).abs() < 1e-6 && (two.0.shape.bounds()[0] - cut).abs() < 1e-6);
    assert_eq!(named(&gap.key).0.host, Some(two.0.id));
    assert_eq!(two.1.roles, one.1.roles);

    // Its plate steps; the build follows, on one shear line.
    let mut r = w.draft.get_review(&dft, id).unwrap();
    r.review.finds.iter_mut().find(|p| p.id == two.0.id).unwrap().set.push(("plate_ft".into(), "12".into()));
    w.draft.save_review(&dft, id, Some(r.revision), r.review).unwrap();
    w.draft.build_scan(&dft, id, None).unwrap();
    let model = w.draft.system().load(&dft, project).unwrap().model;
    let thing = |key: &str| model.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(key)).unwrap_or_else(|| panic!("{key} is not built"));
    assert_eq!(thing(&two.0.key).body.sizes()[2].to_ft_f64(), 12.0);
    assert_ne!(thing(&one.0.key).body.sizes()[2].to_ft_f64(), 12.0);
    // The short piece is under the least shear wall on its own; it counts as
    // the wall it was split from.
    assert!(thing(&one.0.key).props.contains_key("line"));
    assert_eq!(thing(&two.0.key).props.get("line"), thing(&one.0.key).props.get("line"));
    assert!(thing("BN1").name.contains("M9"), "{}", thing("BN1").name);
    let sheets = w.draft.scan_sheets(&dft, id, false).unwrap();
    assert!(sheets.iter().any(|s| s.svg.contains("M9")), "the corrected mark is on the sheets");
    assert!(!sheets.iter().any(|s| s.svg.contains(">M7<") && s.title.contains("BEAM")));

    // And back as one, with its opening.
    w.draft.join_find(&dft, id, Some(rev()), two.0.id).unwrap();
    assert!(all().iter().all(|(f, _)| f.id != two.0.id));
    let whole = named(&wall.key);
    assert!(whole.1.moved.is_none(), "as it was read: {:?}", whole.1.moved);
    assert_eq!(named(&gap.key).0.host, Some(wall.id));
    assert!(w.draft.join_find(&dft, id, Some(rev()), wall.id).is_err());

    // A floor splits by a cut across it.
    let floor = all().into_iter().find(|(f, p)| f.proposed == "floor" && p.status == Status::Confirmed).unwrap().0;
    w.draft.split_find(&dft, id, Some(rev()), SplitFind { find: floor.id, at: [12.0, 5.0], across_x: true }).unwrap();
    let east = named(&format!("{}b", floor.key));
    assert!(matches!(east.0.shape, FindShape::Rect { x0, .. } if x0 == 12.0));

    // The sheet itself, where the view is on it.
    let pics = w.draft.view_sheets(&eng, id, view).unwrap();
    assert_eq!(pics.len(), 1);
    assert!(pics[0].src.starts_with("data:image/png;base64,") && pics[0].at[0] < 0.0 && pics[0].at[2] > scan.views[0].size[0]);
    // The same plan off a second PDF joins this view: both sheets are there,
    // each from its own PDF's page.
    w.draft.add_pdf(&dft, id, None, "more.pdf", &ses_plan_read::sample::flat_plan_pdf(), Default::default()).unwrap();
    let dto = w.draft.get_scan(&eng, id).unwrap();
    assert!(dto.views[0].sheet.contains(" + "), "{}", dto.views[0].sheet);
    assert_eq!(w.draft.view_sheets(&eng, id, view).unwrap().len(), 2);
}

/// aj 2026-12-14: add an opening the reader missed; the plans read as the
/// framing plans of what their walls carry, every joist drawn.
#[test]
fn an_added_opening_gets_a_header_and_plans_carry_their_framing() {
    use crate::scan::{AddFind, FindShape, LAYOUT_TITLE, Status, frame};
    let w = world();
    let (eng, dft, project) = job(&w);
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let scan = w.draft.create_scan(&dft, project, "Sample set", &pdf).unwrap();
    let id = scan.summary.id;
    let plan = &scan.views[0];
    let wall = plan.finds.iter().filter(|f| f.proposed == "wall" && f.prop("exterior") == Some("true")).max_by(|a, b| {
        let l = |f: &&crate::scan::FindDto| { let b = f.shape.bounds(); (b[2] - b[0]).max(b[3] - b[1]) };
        l(a).total_cmp(&l(b))
    }).unwrap();
    let FindShape::Line { a, b, width } = wall.shape.clone() else { panic!() };
    let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let runs_x = (a[1] - b[1]).abs() < 1e-6;
    let (p0, p1) = if runs_x { ([m[0] - 1.5, m[1]], [m[0] + 1.5, m[1]]) } else { ([m[0], m[1] - 1.5], [m[0], m[1] + 1.5]) };
    let r = w.draft.get_review(&dft, id).unwrap();
    let r = w.draft.add_find(&dft, id, Some(r.revision), AddFind { view: plan.id, kind: "filler/window".into(), host: Some(wall.id), shape: FindShape::Line { a: p0, b: p1, width }, plan: None, props: vec![] }).unwrap();
    let dto = w.draft.get_scan(&eng, id).unwrap();
    let added = dto.views[0].finds.iter().find(|f| f.prop("added") == Some("true")).expect("the added window");
    assert!(added.key.starts_with(&format!("{}.O", wall.key)), "{}", added.key);
    assert_eq!(added.host, Some(wall.id));
    assert_eq!(r.review.finds.iter().find(|p| p.id == added.id).unwrap().status, Status::Confirmed);
    // A stale revision is refused.
    assert!(w.draft.add_find(&dft, id, Some(r.revision - 1), AddFind { view: plan.id, kind: "void/opening".into(), host: None, shape: FindShape::Rect { x0: 1.0, y0: 1.0, x1: 3.0, y1: 3.0 }, plan: None, props: vec![] }).is_err());

    // Propose: the new window gets its header, carried by this plan.
    let mut review = r.review.clone();
    for p in review.finds.iter_mut() {
        p.status = Status::Confirmed;
    }
    let saved = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    w.draft.frame_scan(&dft, id, Some(saved.revision)).unwrap();
    let dto = w.draft.get_scan(&eng, id).unwrap();
    let layout = dto.views.iter().find(|v| v.title == LAYOUT_TITLE).unwrap();
    let hdr = layout.finds.iter().find(|f| f.host == Some(added.id)).expect("a header over the added window");
    let review = w.draft.get_review(&dft, id).unwrap().review;
    let st = frame::storeys(&dto.views, &review, &dto.facts);
    assert_eq!(frame::carried_by(&st, hdr.prop("plan").unwrap()), Some(0), "the plan whose wall holds it shows it");
    assert_eq!(frame::carried_by(&st, "roof"), Some(st.len() - 1));
    assert_eq!(frame::carried_by(&st, "foundation"), None);
    // Every rafter drawn on the roof framing sheet, once built.
    let r = w.draft.get_review(&dft, id).unwrap();
    let mut review = r.review.clone();
    for p in review.finds.iter_mut() {
        p.status = Status::Confirmed;
    }
    let saved = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    w.draft.build_scan(&dft, id, Some(saved.revision)).unwrap();
    let sheets = w.draft.scan_sheets(&eng, id, false).unwrap();
    let roof = sheets.iter().find(|s| s.title == "ROOF FRAMING").unwrap();
    assert!(roof.svg.matches("class=\"rafter\"").count() + roof.svg.matches("class=\"truss\"").count() > 10, "members drawn one by one");
}

/// Files kept in memory, for the drawing-set tests (the library suite is
/// the real store).
#[derive(Default)]
struct MemFiles {
    kept: std::sync::Mutex<Vec<(NodeRef, String, Vec<String>, Vec<u8>)>>,
}

impl ses_ports::ProjectFiles for MemFiles {
    fn keep(&self, _: &Principal, _: NodeRef, filename: &str, _: &str, tags: &[String], bytes: Vec<u8>) -> ses_ports::SesResult<ses_ports::KeptFile> {
        let mut k = self.kept.lock().unwrap();
        let doc = NodeRef::new(spaces::PERSON.id, 90_000 + k.len() as u128);
        k.push((doc, filename.into(), tags.to_vec(), bytes));
        Ok(ses_ports::KeptFile { doc, edition: doc, filing: doc })
    }
    fn bytes(&self, _: &Principal, _: NodeRef, doc: NodeRef) -> ses_ports::SesResult<Vec<u8>> {
        self.kept.lock().unwrap().iter().find(|k| k.0 == doc).map(|k| k.3.clone()).ok_or_else(|| SesError::NotFound("no such file".into()))
    }
    fn about(&self, _: &Principal, _: NodeRef, _: NodeRef) -> ses_ports::SesResult<ses_ports::FileAbout> {
        unimplemented!("a drawing set reads whole files")
    }
    fn part(&self, _: &Principal, _: NodeRef, _: NodeRef, _: u64, _: u64) -> ses_ports::SesResult<Vec<u8>> {
        unimplemented!("a drawing set reads whole files")
    }
}

/// ADR 0064: a PDF printed through a print driver (no layers) still reads;
/// each PDF read is kept in the project's files tagged "drawing set" and
/// the project's code; a second PDF reads into the same set, its plans
/// joining and the first set's checks staying; a PDF with no plans adds
/// what it says; the same name twice is refused.
#[test]
fn several_pdfs_read_into_one_set_and_are_kept_in_the_project_files() {
    use crate::scan::Status;
    let mut w = world();
    let files = Arc::new(MemFiles::default());
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone()).with_files(files.clone());
    let (_eng, dft, project) = job(&w);

    let flat = ses_plan_read::sample::flat_plan_pdf();
    let scan = w.draft.create_scan_from(&dft, project, "Sample set", "C:\\jobs\\plans-printed.pdf", &flat, Default::default()).unwrap();
    let id = scan.summary.id;
    assert_eq!(scan.views.len(), 1);
    assert!(scan.views[0].notes.iter().any(|n| n.contains("no drawing layers")), "{:?}", scan.views[0].notes);
    assert_eq!(scan.files.len(), 1);
    assert_eq!(scan.files[0].name, "plans-printed.pdf");
    assert!(scan.files[0].doc.is_some());
    {
        let k = files.kept.lock().unwrap();
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].1, "plans-printed.pdf");
        assert_eq!(k[0].2, vec!["drawing set".to_string(), "RL100".to_string()]);
    }

    // Check one find, then read a second PDF into the set.
    let mut r = w.draft.get_review(&dft, id).unwrap();
    r.review.finds[0].status = Status::Confirmed;
    let r = w.draft.save_review(&dft, id, Some(r.revision), r.review).unwrap();
    let cad = ses_plan_read::sample::cad_plan_pdf();
    assert!(matches!(w.draft.add_pdf(&dft, id, Some(r.revision - 1), "layers.pdf", &cad, Default::default()), Err(SesError::Conflict(_))));
    let two = w.draft.add_pdf(&dft, id, Some(r.revision), "layers.pdf", &cad, Default::default()).unwrap();
    // The same plan in both: one drawing (ADR 0068), its walls once.
    assert_eq!(two.views.len(), 1, "{:?}", two.views.iter().map(|v| (&v.sheet, &v.title)).collect::<Vec<_>>());
    assert!(two.views[0].sheet.contains(" + "), "{}", two.views[0].sheet);
    assert!(two.views[0].file.contains("layers.pdf"), "{}", two.views[0].file);
    assert!(two.views[0].notes.iter().any(|n| n.starts_with("One drawing from several sheets")), "{:?}", two.views[0].notes);
    let walls = |v: &crate::scan::ScanViewDto| v.finds.iter().filter(|f| f.proposed == "wall").count();
    let cad_walls = ses_plan_read::read_sets(&[("x.pdf", cad.as_slice())]).unwrap().views[0].finds.iter().filter(|f| f.kind == "wall").count();
    assert_eq!(walls(&two.views[0]), cad_walls, "each wall once");
    assert!(two.views[0].finds.iter().filter(|f| f.proposed == "wall").all(|f| f.prop("also_on").is_some() || f.prop("from_sheet").is_some()), "each wall says where else it is drawn");
    assert_eq!(two.summary.confirmed, 1, "the first file's checks stay");
    assert_eq!(two.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["plans-printed.pdf", "layers.pdf"]);
    assert_eq!(files.kept.lock().unwrap().len(), 2);
    // Its finds are reviewable with the rest.
    assert_eq!(w.draft.get_review(&dft, id).unwrap().review.finds.len(), two.views.iter().map(|v| v.finds.len()).sum::<usize>());

    // A PDF with no plans is read for what it says, and adds no views.
    let three = w.draft.add_pdf(&dft, id, None, "cover.pdf", &ses_plan_read::sample::blank_pdf(), Default::default()).unwrap();
    assert_eq!(three.views.len(), 1);
    assert_eq!(three.files.len(), 3);
    // The same file name twice is refused.
    assert!(matches!(w.draft.add_pdf(&dft, id, None, "layers.pdf", &cad, Default::default()), Err(SesError::Invalid(_))));

    // With no file store the read still works; the PDF is just not kept.
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone());
    let alone = w.draft.create_scan(&dft, project, "No store", &cad).unwrap();
    assert_eq!(alone.files.len(), 1);
    assert!(alone.files[0].doc.is_none());
}

/// The review's storey rule and the reader's agree (ADR 0065).
#[test]
fn storey_rules_agree() {
    for t in ["FOUNDATION PLAN", "MAIN FLOOR PLAN", "SECOND FLOOR PLAN", "ROOF PLAN", "MAIN FLOOR FRAMING PLAN", "SECOND FLOOR FRAMING PLAN", "ROOF FRAMING", "LOFT FRAMING", "FOOTING & FOUNDATION PLAN", "UPPER LEVEL", "LOFT FLOOR PLAN", "PLAN"] {
        assert_eq!(crate::scan::storey_of(t), ses_plan_read::takeoff::storey_of(t), "{t}");
    }
}

/// A wall added by hand is WN1, checked, with its thickness and length, and
/// is built like any wall; a wall marked not there is not built (ADR 0065).
#[test]
fn walls_are_added_and_deleted_by_hand() {
    use crate::scan::{AddFind, FindShape, Status};
    let w = world();
    let (_eng, dft, project) = job(&w);
    let scan = w.draft.create_scan(&dft, project, "Sample set", &ses_plan_read::sample::cad_plan_pdf()).unwrap();
    let id = scan.summary.id;
    let plan = &scan.views[0];
    let r = w.draft.get_review(&dft, id).unwrap();
    let r = w.draft.add_find(&dft, id, Some(r.revision), AddFind { view: plan.id, kind: "wall".into(), host: None, shape: FindShape::Line { a: [5.0, 10.0], b: [15.0, 10.0], width: 5.5 / 12.0 }, plan: None, props: vec![] }).unwrap();
    let dto = w.draft.get_scan(&dft, id).unwrap();
    let new = dto.views[0].finds.iter().find(|f| f.key == "WN1").expect("the new wall");
    assert_eq!(new.prop("thickness_in"), Some("5.5"));
    assert_eq!(new.prop("length_ft"), Some("10.00"));
    // Check the outline and the new wall; delete (not there) one read wall.
    let gone = dto.views[0].finds.iter().find(|f| f.proposed == "wall" && f.key != "WN1").unwrap().id;
    let mut review = r.review.clone();
    for p in review.finds.iter_mut() {
        p.status = if p.id == gone { Status::Rejected } else if p.kind == "floor" || p.id == new.id { Status::Confirmed } else { p.status };
    }
    let r = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    w.draft.build_scan(&dft, id, Some(r.revision)).unwrap();
    let dto = w.draft.get_scan(&dft, id).unwrap();
    let made = |fid| dto.views[0].finds.iter().find(|f| f.id == fid).and_then(|f| f.made.clone());
    assert!(made(new.id).is_some(), "the added wall is built");
    assert!(made(gone).is_none(), "the deleted wall is not");
}

/// A real architect's set and its structural set, read one after the
/// other into one drawing (ADR 0068). The PDFs are a client's, so they are
/// not in the repository: `SES_ARCH_PDF=a.pdf SES_STRUCT_PDF=s.pdf cargo
/// test -p suite-draft --features server -- --ignored arch_and_structural`.
#[test]
#[ignore]
fn arch_and_structural_sets_make_one_drawing() {
    let (Ok(a), Ok(s)) = (std::env::var("SES_ARCH_PDF"), std::env::var("SES_STRUCT_PDF")) else { return };
    let w = world();
    let (_eng, dft, project) = job(&w);
    let arch = std::fs::read(a).unwrap();
    let st = std::fs::read(s).unwrap();
    let one = w.draft.create_scan_from(&dft, project, "Set", "arch.pdf", &arch, Default::default()).unwrap();
    let id = one.summary.id;
    let two = w.draft.add_pdf(&dft, id, None, "structural.pdf", &st, Default::default()).unwrap();
    for v in &two.views {
        let walls = v.finds.iter().filter(|f| f.proposed == "wall" || f.proposed == "support/stem-wall").count();
        let doors = v.finds.iter().filter(|f| f.proposed == "filler/door").count();
        let windows = v.finds.iter().filter(|f| f.proposed == "filler/window").count();
        let both = v.finds.iter().filter(|f| f.prop("also_on").is_some()).count();
        let only = v.finds.iter().filter(|f| f.prop("from_sheet").is_some()).count();
        println!("{} | {} | {walls} walls, {doors} doors, {windows} windows; {both} on both, {only} only on the other", v.sheet, v.title);
        println!("   {}", v.notes.first().cloned().unwrap_or_default());
    }
    // What the notes say (ADR 0082), and what they cover, once the
    // structure is proposed (framing labels go to the framing).
    w.draft.frame_scan(&dft, id, None).unwrap();
    let two = w.draft.get_scan(&dft, id).unwrap();
    println!("{} general notes read; {} notes and labels say what something is built of", two.notes_read, two.notes.len());
    for n in &two.notes {
        let covers = two.views.iter().flat_map(|v| &v.finds).filter(|f| f.props.iter().any(|(k, v)| k.ends_with(".from") && v.contains(&n.text.chars().take(40).collect::<String>()))).count();
        println!("  {} {} [{}] {:?} -> {covers} finds | {}", n.sheet, n.number, n.scope, n.values, n.text.chars().take(80).collect::<String>());
    }
}

/// The set's general notes become note nodes; a note about exterior walls
/// gives their studs, one about interior walls theirs, and Build carries
/// them onto the things (ADR 0082). A discarded note covers nothing.
#[test]
fn general_notes_say_what_walls_are_built_of() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    let set = w.draft.create_scan_from(&dft, project, "Set", "plan.pdf", &ses_plan_read::sample::cad_plan_pdf(), Default::default()).unwrap();
    let id = set.summary.id;
    assert_eq!(set.notes_read, 2, "{:?}", set.notes);
    assert_eq!(set.notes.len(), 2, "{:?}", set.notes);
    let ext = set.notes.iter().find(|n| n.scope == "exterior wall").unwrap();
    assert_eq!(ext.number, "1");
    assert!(ext.values.contains(&("stud_depth_in".to_string(), "5.5".to_string())));
    assert!(ext.values.contains(&("sheathing".to_string(), "7/16\" OSB".to_string())));
    let walls: Vec<&crate::scan::FindDto> = set.views[0].finds.iter().filter(|f| f.proposed == "wall").collect();
    let outside = walls.iter().find(|f| f.prop("exterior") == Some("true")).unwrap();
    let inside = walls.iter().find(|f| f.prop("exterior") == Some("false")).unwrap();
    assert_eq!(outside.prop("stud_depth_in"), Some("5.5"));
    assert!(outside.prop("stud_depth_in.from").unwrap().contains("wood framing note 1"), "{:?}", outside.prop("stud_depth_in.from"));
    assert_eq!(inside.prop("stud_depth_in"), Some("3.5"));

    // Discard the interior note: the partition no longer has studs from it.
    let mut r = w.draft.get_review(&dft, id).unwrap();
    let int_note = set.notes.iter().find(|n| n.scope == "interior wall").unwrap().id;
    r.review.notes.iter_mut().find(|n| n.id == int_note).unwrap().status = crate::scan::Status::Rejected;
    // Accept the exterior one: Build makes it a type (step 4).
    r.review.notes.iter_mut().find(|n| n.id == ext.id).unwrap().status = crate::scan::Status::Confirmed;
    for f in r.review.finds.iter_mut() {
        f.status = crate::scan::Status::Confirmed;
    }
    let r = w.draft.save_review(&dft, id, Some(r.revision), r.review).unwrap();
    assert_eq!(r.review.notes.iter().find(|n| n.id == int_note).unwrap().status, crate::scan::Status::Rejected);
    let again = w.draft.get_scan(&dft, id).unwrap();
    let inside = again.views[0].finds.iter().find(|f| f.id == inside.id).unwrap();
    assert_eq!(inside.prop("stud_depth_in"), None);

    // Build carries the exterior wall's studs onto its thing.
    let (_, built_notes) = w.draft.build_scan(&dft, id, None).unwrap();
    assert!(built_notes.iter().any(|n| n.contains("accepted assemblies")), "{built_notes:?}");
    let saved = things_of(&w, &dft, project);
    let t = saved.model.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(outside.key.as_str())).unwrap();
    assert_eq!(t.props.get("stud_depth_in").map(String::as_str), Some("5.5"));
    assert!(t.props.contains_key("stud_depth_in.from"));
    // It plays the wall role of the exterior wall assembly, a type that
    // starts unchecked; the partition (its note discarded) plays nothing.
    assert_eq!(t.plays.as_deref(), Some("wall"));
    let tid = crate::scan::notes::assembly_type(ext).id;
    let (ty, _) = ses_system_store::types::load_type(w.draft.graph.as_ref(), &tid).unwrap().unwrap();
    assert!(!ty.checked);
    assert!(ty.roles.iter().any(|r| r.name == "wall" && r.makes.contains("stud_depth_in=5.5")));
    let part = saved.model.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(inside.key.as_str())).unwrap();
    assert_eq!(part.plays, None);
}

/// ADR 0086: levels, a wall drawn as a path and a floor as an outline,
/// each drawn in the scene as the members its prototype lays out.
#[test]
fn a_wall_and_a_floor_drawn_from_prototypes_show_their_members() {
    let w = world();
    let (eng, dft, project) = job(&w);
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let library = w.draft.protos().unwrap();
    let wall = library.iter().find(|p| p.id == "wall/wood-2x6-16").unwrap();
    assert_eq!(wall.draw_by, "path");
    assert!(library.iter().any(|p| p.connection), "details are listed too");

    let empty = w.draft.drawn_model(&eng, project).unwrap();
    assert!(empty.model.is_none());
    let one = w
        .draft
        .add_level(
            &dft,
            project,
            NewLevel { revision: empty.revision, name: "Level 1".into(), elevation_in: 0.0 },
        )
        .unwrap();
    let two = w
        .draft
        .add_level(
            &dft,
            project,
            NewLevel { revision: one.revision, name: "Level 2".into(), elevation_in: 109.125 },
        )
        .unwrap();
    assert_eq!(two.levels.len(), 2);
    assert_eq!(two.levels[1].elevation_in, 109.125);
    let (l1, l2) = (two.levels[0].id.clone(), two.levels[1].id.clone());

    // A 24 ft x 16 ft run of wall on level 1: two runs, two walls.
    let walls = w
        .draft
        .draw(
            &dft,
            project,
            DrawRequest {
                revision: two.revision,
                proto: "wall/wood-2x6-16".into(),
                on: l1.clone(),
                outline: false,
                points: vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0]],
                plane: None,
            },
        )
        .unwrap();
    let drawn: Vec<_> = walls.things.iter().filter(|t| t.on.as_deref() == Some(l1.as_str())).collect();
    assert_eq!(drawn.len(), 2);
    assert!(drawn.iter().all(|t| t.proto.as_deref() == Some("wall/wood-2x6-16")));
    // 24 ft at 16": 18 studs + 1 at the end, a sole plate, two top
    // plates; 16 ft: 12 + 1 studs and the plates.
    let mut counts: Vec<usize> = drawn.iter().map(|t| t.members).collect();
    counts.sort();
    assert_eq!(counts, vec![13 + 3, 19 + 3], "{:?}", drawn[0].flags);
    assert!(drawn[0].flags.iter().any(|f| f.contains("OSB")), "{:?}", drawn[0].flags);

    // The floor over it, on level 2.
    let floor = w
        .draft
        .draw(
            &dft,
            project,
            DrawRequest {
                revision: walls.revision,
                proto: "floor/wood-diaphragm".into(),
                on: l2.clone(),
                outline: true,
                points: vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0], [0.0, 192.0]],
                plane: None,
            },
        )
        .unwrap();
    let f = floor.things.iter().find(|t| t.on.as_deref() == Some(l2.as_str())).unwrap();
    // 16 ft at 16": 12 joists + 1 flush with the far edge.
    assert_eq!(f.members, 13, "{:?}", f.flags);

    // What the window's Path tool sent in a browser (ADR 0088): corners
    // on the plane it hooked to level 1's top (zero at the far corner).
    let window: ses_view::Made = serde_json::from_str(
        r#"{"made":"path","on":"LEVEL","plane":{"zero":{"x":11704320,"y":11704320,"z":0},"u":[1.0,0.0,0.0],"v":[0.0,1.0,0.0]},"pts":[[-6827520,-8778240],[-2926080,-8778240],[-2926080,-1950720]]}"#
            .replace("LEVEL", &l1)
            .as_str(),
    )
    .unwrap();
    let ses_view::Made::Path { plane, pts, .. } = window else { panic!() };
    let more = w
        .draft
        .draw(
            &dft,
            project,
            DrawRequest {
                revision: floor.revision,
                proto: "wall/wood-2x6-16".into(),
                on: l1.clone(),
                outline: false,
                points: pts.iter().map(|p| [p[0].to_in_f64(), p[1].to_in_f64()]).collect(),
                plane: Some(plane),
            },
        )
        .unwrap();
    let on1 = more.things.iter().filter(|t| t.on.as_deref() == Some(l1.as_str())).count();
    assert_eq!(on1, 4, "two more walls on level 1");
    // 20 ft and 35 ft runs: 15 + 1 and 27 + 1 studs, and three plates each.
    let mut counts: Vec<usize> = more.things.iter().filter(|t| t.on.as_deref() == Some(l1.as_str())).map(|t| t.members).collect();
    counts.sort();
    assert_eq!(counts, vec![13 + 3, 16 + 3, 19 + 3, 28 + 3]);

    let scene = w.draft.drawn_scene(&eng, project).unwrap();
    // For a browser check of the window: SES_DRAWN_SCENE=<file> keeps it.
    if let Ok(path) = std::env::var("SES_DRAWN_SCENE") {
        std::fs::write(path, serde_json::to_string(&scene).unwrap()).unwrap();
    }
    let node = scene.nodes.iter().find(|n| n.key == f.id).unwrap();
    assert_eq!(node.pieces.len(), 13);
    let wall_node = scene.nodes.iter().find(|n| n.key == drawn[0].id).unwrap();
    assert_eq!(wall_node.pieces.len(), drawn[0].members);
}

/// ADR 0089: where a drawn floor sits on drawn walls, each wall's top
/// meets the floor's edge; the floor-to-wall-top detail (and its
/// variation) is offered there, and connecting marks the junction joined.
#[test]
fn a_floor_on_walls_offers_the_floor_to_wall_detail_and_connects() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    for (name, el) in [("Level 1", 0.0), ("Level 2", 109.125)] {
        d = w
            .draft
            .add_level(&dft, project, NewLevel { revision: d.revision, name: name.into(), elevation_in: el })
            .unwrap();
    }
    let (l1, l2) = (d.levels[0].id.clone(), d.levels[1].id.clone());
    let draw = |rev: u64, proto: &str, level: &str, outline: bool, points: Vec<[f64; 2]>| {
        w.draft
            .draw(
                &dft,
                project,
                DrawRequest { revision: rev, proto: proto.into(), on: level.into(), outline, points, plane: None },
            )
            .unwrap()
    };
    let d = draw(d.revision, "wall/wood-2x6-16", &l1, false, vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0]]);
    // Walls alone: the corner, where one wall's end meets the next one's
    // start, offers the general details (nailing, clips).
    assert_eq!(d.junctions.len(), 1, "{:?}", d.junctions);
    let corner = &d.junctions[0];
    let mut ports = [corner.a_port.as_str(), corner.b_port.as_str()];
    ports.sort();
    assert_eq!(ports, ["end", "start"]);
    assert_eq!([corner.at_in[0], corner.at_in[1]], [288.0, 0.0]);
    assert!(corner.details.iter().any(|x| x.proto == "connection/nailing"));
    let d = draw(
        d.revision,
        "floor/wood-diaphragm",
        &l2,
        true,
        vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0], [0.0, 192.0]],
    );
    let floor = d.things.iter().find(|t| t.on.as_deref() == Some(l2.as_str())).unwrap().id.clone();
    let at_floor: Vec<_> = d.junctions.iter().filter(|j| j.a == floor || j.b == floor).collect();
    assert_eq!(at_floor.len(), 2, "one junction per wall: {:#?}", d.junctions);
    for j in &at_floor {
        let ports = [j.a_port.as_str(), j.b_port.as_str()];
        assert!(ports.contains(&"edge") && ports.contains(&"top"), "{j:?}");
        let offered: Vec<_> = j.details.iter().map(|x| x.proto.as_str()).collect();
        assert!(offered.contains(&"connection/floor-to-wall-top"), "{offered:?}");
        assert!(offered.contains(&"connection/floor-to-wall-top-ltp4"), "{offered:?}");
        assert!(j.connected.is_none());
        // Up at the wall's top.
        assert!((j.at_in[2] - 109.125).abs() < 1.5, "{:?}", j.at_in);
    }
    let j = at_floor[0].clone();
    let joined = w
        .draft
        .connect(
            &dft,
            project,
            ConnectRequest {
                revision: d.revision,
                detail: "connection/floor-to-wall-top".into(),
                a: j.a.clone(),
                a_port: j.a_port.clone(),
                b: j.b.clone(),
                b_port: j.b_port.clone(),
            },
        )
        .unwrap();
    let now: Vec<_> = joined.junctions.iter().filter(|x| x.connected.is_some()).collect();
    assert_eq!(now.len(), 1);
    assert_eq!(now[0].connected.as_ref().unwrap().proto.as_deref(), Some("connection/floor-to-wall-top"));
    // The connection is not drawn as a thing of its own on a level.
    assert!(joined.things.iter().all(|t| t.on.as_deref() != Some(l1.as_str()) || t.proto.as_deref() != Some("connection/floor-to-wall-top")));
    // ADR 0091: the connection plays the detail's own role, so the shear
    // transfer check has a slot for it; each wall plays its shear wall role.
    let slots = ses_system_store::types::expected(&*w.graph, project).unwrap();
    let conn: NodeRef = now[0].connected.as_ref().unwrap().id.parse().unwrap();
    assert!(slots.iter().any(|x| x.thing == conn && x.method == "wood.shear_transfer"), "{slots:?}");
    assert_eq!(slots.iter().filter(|x| x.method == "wood_shearwall").count(), 2, "{slots:?}");

    // ADR 0090: the detail's section, cut across the wall line.
    let q = |j: &JunctionDto| JunctionQuery { a: j.a.clone(), a_port: j.a_port.clone(), b: j.b.clone(), b_port: j.b_port.clone() };
    let joined_here = now[0];
    let s = w.draft.section(&dft, project, q(joined_here)).unwrap();
    if let Ok(path) = std::env::var("SES_SECTION_SVG") {
        std::fs::write(path, &s.svg).unwrap();
    }
    assert_eq!(s.detail.as_deref(), Some("connection/floor-to-wall-top"));
    // The wall's sole and two top plates and one joist (or the rim) cut.
    assert!(s.cut >= 3, "{} cut", s.cut);
    // The blocking is drawn where the joists run into the wall; where the
    // wall runs with the joists, the edge joist takes its place.
    assert!(
        s.svg.contains("2x10 DF-L No. 2 blocking") || s.notes.iter().any(|n| n.starts_with("blocking")),
        "{:?}",
        s.notes
    );
    assert!(s.svg.contains("plate"), "plates are labelled");
    assert!(s.notes.iter().any(|n| n.contains("A35") && n.contains("16")), "{:?}", s.notes);
    assert!(s.notes.iter().any(|n| n.starts_with("Unchecked")));
    // A junction not yet joined is drawn with the first detail that fits.
    let open = joined.junctions.iter().find(|x| x.connected.is_none() && x.details[0].proto == "connection/floor-to-wall-top").unwrap();
    let s2 = w.draft.section(&dft, project, q(open)).unwrap();
    assert!(s2.notes.iter().any(|n| n.starts_with("Not joined yet")));

    // ADR 0092: one permit sheet from the model, as SVG and PDF.
    let sheet = w.draft.sheet(&dft, project).unwrap();
    let pdf = w.draft.sheet_pdf(&dft, project).unwrap();
    if let Ok(dir) = std::env::var("SES_SHEET_DIR") {
        std::fs::write(format!("{dir}/S1.svg"), &sheet).unwrap();
        std::fs::write(format!("{dir}/S1.pdf"), &pdf).unwrap();
    }
    assert!(sheet.contains("LEVEL 2 FRAMING PLAN"), "the plan is of the floor's level");
    assert!(sheet.contains("WOOD FLOOR DIAPHRAGM TO WOOD WALL TOP PLATE"), "the joined detail is drawn");
    assert!(sheet.contains("wood.shear_transfer") && sheet.contains("wood_shearwall"), "checks are listed");
    assert!(sheet.contains("NOT FOR CONSTRUCTION"), "the starters are unchecked");
    assert!(sheet.contains("Block all panel edges"), "the detail's note is a general note");
    assert!(pdf.starts_with(b"%PDF-"));

    // Twice is refused.
    let again_ok = joined.revision;
    let _ = again_ok;
    let again = w.draft.connect(
        &dft,
        project,
        ConnectRequest {
            revision: joined.revision,
            detail: "connection/floor-to-wall-top".into(),
            a: j.a,
            a_port: j.a_port,
            b: j.b,
            b_port: j.b_port,
        },
    );
    assert!(again.is_err());
}

/// ADR 0093: a drawn wall's properties show each value and where it comes
/// from; changing one resizes the wall and its members; reset takes the
/// prototype's back; changing the prototype keeps what fits; a tweak saved
/// as a variation becomes a library prototype the wall is made from.
#[test]
fn a_drawn_walls_values_change_its_size_and_members_and_its_prototype_can_change() {
    let w = world();
    let (eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: "Level 1".into(), elevation_in: 0.0 }).unwrap();
    let l1 = d.levels[0].id.clone();
    let d = w
        .draft
        .draw(&dft, project, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: l1, outline: false, points: vec![[0.0, 0.0], [288.0, 0.0]], plane: None })
        .unwrap();
    let wall = d.things.iter().find(|t| t.proto.is_some()).unwrap().clone();
    assert_eq!(wall.members, 19 + 3);

    let props = w.draft.thing_props(&dft, project, &wall.id).unwrap();
    assert_eq!(props.proto, "wall/wood-2x6-16");
    let height = props.values.iter().find(|v| v.name == "height").unwrap();
    assert_eq!(height.from, "wall/wood-2x6-16");
    let stud_h = props.values.iter().find(|v| v.name == "stud_height").unwrap();
    assert!(stud_h.worth.starts_with("= "), "a formula shows its result: {stud_h:?}");
    let alts: Vec<_> = props.alternatives.iter().map(|a| a.proto.as_str()).collect();
    assert!(alts.contains(&"wall/wood-2x6-24") && alts.contains(&"wall/wood-2x4-16"), "{alts:?}");
    assert!(!alts.iter().any(|a| a.starts_with("floor/")));

    // 24" spacing: 12 + 1 studs.
    let d = w
        .draft
        .set_thing_values(&dft, project, &wall.id, SetValuesRequest { revision: props.revision, set: vec![("spacing".into(), Some("24\"".into())), ("height".into(), Some("10'-1 1/8\"".into()))] })
        .unwrap();
    let now = d.things.iter().find(|t| t.id == wall.id).unwrap();
    assert_eq!(now.members, 13 + 3);
    let props = w.draft.thing_props(&dft, project, &wall.id).unwrap();
    let h = props.values.iter().find(|v| v.name == "height").unwrap();
    assert_eq!((h.from.as_str(), h.default.as_deref()), ("here", Some("9'-1 1/8\"")));
    let scene = w.draft.drawn_scene(&dft, project).unwrap();
    let node = scene.nodes.iter().find(|n| n.key == wall.id).unwrap();
    assert_eq!(node.pieces.len(), 16);

    // Reset spacing; change to 2x4: height is kept (2x4 has it), thickness follows.
    let d = w
        .draft
        .set_thing_values(&dft, project, &wall.id, SetValuesRequest { revision: d.revision, set: vec![("spacing".into(), None)] })
        .unwrap();
    assert_eq!(d.things.iter().find(|t| t.id == wall.id).unwrap().members, 19 + 3);
    let d = w.draft.change_thing_proto(&dft, project, &wall.id, ChangeProtoRequest { revision: d.revision, proto: "wall/wood-2x4-16".into() }).unwrap();
    let props = w.draft.thing_props(&dft, project, &wall.id).unwrap();
    assert_eq!(props.proto, "wall/wood-2x4-16");
    assert_eq!(props.values.iter().find(|v| v.name == "height").unwrap().from, "here");
    assert!(props.family.contains(&"wall/wood-2x6-16".to_string()));
    // A floor prototype is refused.
    assert!(w.draft.change_thing_proto(&dft, project, &wall.id, ChangeProtoRequest { revision: d.revision, proto: "floor/wood-diaphragm".into() }).is_err());

    // Save the tweak as a variation: the wall is made from it, keeps no values.
    let d = w
        .draft
        .save_variation(&dft, project, &wall.id, VariationRequest { revision: d.revision, id: "wall/wood-2x4-16-tall".into(), name: "2x4 wall, 10 ft".into() })
        .unwrap();
    let props = w.draft.thing_props(&dft, project, &wall.id).unwrap();
    assert_eq!(props.proto, "wall/wood-2x4-16-tall");
    assert!(props.values.iter().all(|v| v.from != "here"));
    // The variation is this project's own; the office library never sees
    // it (ADR 0101).
    let mine = w.draft.project_protos(&dft, project).unwrap();
    assert!(mine.iter().any(|p| p.id == "wall/wood-2x4-16-tall" && p.own));
    assert!(mine.iter().any(|p| p.id == "wall/wood-2x4-16" && p.own && p.came_from.as_deref() == Some("office library: wall/wood-2x4-16")));
    assert!(!w.draft.protos().unwrap().iter().any(|p| p.id == "wall/wood-2x4-16-tall"));

    // A variation made in the library, with no drawn thing.
    let lib = w
        .draft
        .new_variation(&eng, project, NewVariation { of: "wall/wood-2x6-16".into(), id: "wall/wood-2x8-16".into(), name: "Wood stud wall, 2x8 @ 16\"".into(), set: vec![("stud".into(), "2x8 DF-L No. 2".into()), ("thickness".into(), "7 15/16\"".into())] })
        .unwrap();
    let v = lib.iter().find(|p| p.id == "wall/wood-2x8-16").unwrap();
    assert_eq!(v.from.as_deref(), Some("wall/wood-2x6-16"));
    assert!(!v.checked);
    assert_eq!(v.values.iter().filter(|x| x.from == "wall/wood-2x8-16").count(), 2);
    assert!(w.draft.new_variation(&eng, project, NewVariation { of: "wall/wood-2x6-16".into(), id: "wall/x".into(), name: String::new(), set: vec![("colour".into(), "red".into())] }).is_err());

    // Stretch it to 30 ft and move it 2 ft in: 23 + 1 studs (360 / 16 = 22.5).
    assert_eq!(props.length_in, Some(288.0));
    let d = w.draft.place_thing(&dft, project, &wall.id, PlaceRequest { revision: d.revision, at_in: Some([24.0, 24.0]), length_in: Some(360.0), turn: None }).unwrap();
    assert_eq!(d.things.iter().find(|t| t.id == wall.id).unwrap().members, 24 + 3);
    let props = w.draft.thing_props(&dft, project, &wall.id).unwrap();
    assert_eq!((props.at_in, props.length_in), ([24.0, 24.0], Some(360.0)));
    // Delete it: nothing drawn is left on the level.
    let d = w.draft.delete_thing(&dft, project, &wall.id, d.revision).unwrap();
    assert!(d.things.iter().all(|t| t.id != wall.id));
    assert!(w.draft.delete_thing(&dft, project, &d.levels[0].id, d.revision).is_err());
}

/// ADR 0093: deleting a wall takes the connection that joins it too.
#[test]
fn deleting_a_joined_wall_takes_its_connection_with_it() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    for (name, el) in [("Level 1", 0.0), ("Level 2", 109.125)] {
        d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: name.into(), elevation_in: el }).unwrap();
    }
    let (l1, l2) = (d.levels[0].id.clone(), d.levels[1].id.clone());
    let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: l1, outline: false, points: vec![[0.0, 0.0], [288.0, 0.0]], plane: None }).unwrap();
    let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "floor/wood-diaphragm".into(), on: l2, outline: true, points: vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0], [0.0, 192.0]], plane: None }).unwrap();
    let j = d.junctions.iter().find(|j| j.details.iter().any(|x| x.proto == "connection/floor-to-wall-top")).unwrap().clone();
    let d = w.draft.connect(&dft, project, ConnectRequest { revision: d.revision, detail: "connection/floor-to-wall-top".into(), a: j.a.clone(), a_port: j.a_port.clone(), b: j.b.clone(), b_port: j.b_port.clone() }).unwrap();
    let conn = d.junctions.iter().find_map(|x| x.connected.clone()).unwrap().id;
    let wall = d.things.iter().find(|t| t.proto.as_deref() == Some("wall/wood-2x6-16")).unwrap().id.clone();
    let d = w.draft.delete_thing(&dft, project, &wall, d.revision).unwrap();
    assert!(d.things.iter().all(|t| t.id != conn), "the connection went with the wall");
    assert!(d.junctions.is_empty());
}

#[test]
fn undo_brings_back_a_deleted_wall_with_its_id_values_and_connection_and_redo_takes_it_again() {
    let w = world();
    let (eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    assert_eq!((d.undo, d.redo), (0, 0));
    assert!(w.draft.undo(&dft, project).is_err(), "nothing to undo yet");
    for (name, el) in [("Level 1", 0.0), ("Level 2", 109.125)] {
        d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: name.into(), elevation_in: el }).unwrap();
    }
    let (l1, l2) = (d.levels[0].id.clone(), d.levels[1].id.clone());
    let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: l1, outline: false, points: vec![[0.0, 0.0], [288.0, 0.0]], plane: None }).unwrap();
    let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "floor/wood-diaphragm".into(), on: l2, outline: true, points: vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0], [0.0, 192.0]], plane: None }).unwrap();
    let j = d.junctions.iter().find(|j| j.details.iter().any(|x| x.proto == "connection/floor-to-wall-top")).unwrap().clone();
    let d = w.draft.connect(&dft, project, ConnectRequest { revision: d.revision, detail: "connection/floor-to-wall-top".into(), a: j.a.clone(), a_port: j.a_port.clone(), b: j.b.clone(), b_port: j.b_port.clone() }).unwrap();
    let conn = d.junctions.iter().find_map(|x| x.connected.clone()).unwrap().id;
    let wall = d.things.iter().find(|t| t.proto.as_deref() == Some("wall/wood-2x6-16")).unwrap().id.clone();
    let d = w.draft.set_thing_values(&dft, project, &wall, SetValuesRequest { revision: d.revision, set: vec![("height".into(), Some("10'".into()))] }).unwrap();
    assert_eq!(d.undo, 6, "two levels, two draws, a join and a value");
    let joined = d.clone();
    let d = w.draft.delete_thing(&dft, project, &wall, d.revision).unwrap();
    assert!(d.things.iter().all(|t| t.id != wall));
    assert_eq!((d.undo, d.redo), (7, 0));

    // Undo: the same wall, its height and its connection.
    let d = w.draft.undo(&dft, project).unwrap();
    assert_eq!((d.undo, d.redo), (6, 1));
    assert_eq!(d.things, joined.things, "every thing back as it was, same ids");
    assert_eq!(d.junctions, joined.junctions);
    assert!(d.junctions.iter().any(|j| j.connected.as_ref().is_some_and(|c| c.id == conn)));
    let props = w.draft.thing_props(&dft, project, &wall).unwrap();
    let h = props.values.iter().find(|v| v.name == "height").unwrap();
    assert_eq!(h.text, "10'");

    // Redo takes it out again; undo twice takes the height back off too.
    let d = w.draft.redo(&dft, project).unwrap();
    assert!(d.things.iter().all(|t| t.id != wall));
    assert_eq!((d.undo, d.redo), (7, 0));
    w.draft.undo(&dft, project).unwrap();
    let d = w.draft.undo(&dft, project).unwrap();
    assert_eq!((d.undo, d.redo), (5, 2));
    let props = w.draft.thing_props(&dft, project, &wall).unwrap();
    assert_ne!(props.values.iter().find(|v| v.name == "height").unwrap().text, "10'");

    // A new edit clears redo.
    let d = w.draft.place_thing(&dft, project, &wall, PlaceRequest { revision: d.revision, at_in: Some([12.0, 0.0]), length_in: None, turn: None }).unwrap();
    assert_eq!((d.undo, d.redo), (6, 0));

    // Someone else's save in between: undo refuses and starts again.
    let o = w.draft.drawn_model(&eng, project).unwrap();
    w.draft.place_thing(&eng, project, &wall, PlaceRequest { revision: o.revision, at_in: Some([24.0, 0.0]), length_in: None, turn: None }).unwrap();
    assert!(matches!(w.draft.undo(&dft, project), Err(SesError::Conflict(_))));
    assert_eq!(w.draft.drawn_model(&dft, project).unwrap().undo, 0);
}

#[test]
fn a_drawn_walls_end_handle_stretches_it_and_its_middle_moves_it() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: "Level 1".into(), elevation_in: 0.0 }).unwrap();
    let l1 = d.levels[0].id.clone();
    let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: l1, outline: false, points: vec![[0.0, 0.0], [288.0, 0.0]], plane: None }).unwrap();
    let wall = d.things.iter().find(|t| t.kind == "wall").unwrap().clone();
    let names: Vec<&str> = wall.handles.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["start", "move", "end"]);
    let (s, e) = (wall.handles[0].at_in, wall.handles[2].at_in);
    let run = ((e[0] - s[0]).powi(2) + (e[1] - s[1]).powi(2)).sqrt();
    assert!((run - 288.0).abs() < 0.01, "{s:?} {e:?}");
    let before = w.draft.thing_props(&dft, project, &wall.id).unwrap().length_in;

    // Drag the end 6 ft further along (and a little off the line).
    let dir = [(e[0] - s[0]) / run, (e[1] - s[1]) / run];
    let to = [e[0] + dir[0] * 72.0 - dir[1] * 10.0, e[1] + dir[1] * 72.0 + dir[0] * 10.0, e[2]];
    let d = w.draft.drag_handle(&dft, project, &wall.id, DragRequest { revision: d.revision, handle: "end".into(), to_in: to }).unwrap();
    let props = w.draft.thing_props(&dft, project, &wall.id).unwrap();
    assert_eq!(props.length_in, Some(360.0), "was {before:?}");
    let moved = d.things.iter().find(|t| t.id == wall.id).unwrap();
    assert!((moved.handles[0].at_in[0] - s[0]).abs() < 0.01 && (moved.handles[0].at_in[1] - s[1]).abs() < 0.01, "the start stays");
    assert!(moved.members > wall.members, "more studs in a longer wall");

    // The middle moves it; undo puts it back.
    let m = moved.handles[1].at_in;
    let d = w.draft.drag_handle(&dft, project, &wall.id, DragRequest { revision: d.revision, handle: "move".into(), to_in: [m[0] + 24.0, m[1] + 48.0, m[2]] }).unwrap();
    let after = d.things.iter().find(|t| t.id == wall.id).unwrap();
    assert!((after.handles[0].at_in[0] - s[0] - 24.0).abs() < 0.01);
    assert!((after.handles[0].at_in[1] - s[1] - 48.0).abs() < 0.01);
    let d = w.draft.undo(&dft, project).unwrap();
    assert_eq!(d.things.iter().find(|t| t.id == wall.id).unwrap().handles, moved.handles);
    // Past the other end is refused.
    assert!(w.draft.drag_handle(&dft, project, &wall.id, DragRequest { revision: d.revision, handle: "end".into(), to_in: s }).is_err());
}

#[test]
fn a_drawing_set_is_proposed_into_the_drawn_model_and_checked_there() {
    use crate::scan::Status;
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let scan = w.draft.create_scan(&dft, project, "Sample set", &ses_plan_read::sample::cad_plan_pdf()).unwrap();
    let v = &scan.views[0];
    let walls: Vec<_> = v.finds.iter().filter(|f| f.proposed == "wall").collect();
    assert!(!walls.is_empty());
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let d = w.draft.propose_scan(&dft, project, ProposeRequest { revision: d.revision, scan: scan.summary.id }).unwrap();
    assert!(d.notes[0].starts_with("Proposed"), "{:?}", d.notes);
    assert_eq!(d.levels.len(), 1);
    assert_eq!(d.undo, 1, "one undo step for the whole proposal");
    let proposed: Vec<_> = d.things.iter().filter(|t| t.proposed.as_deref() == Some("unchecked")).collect();
    let n_walls = proposed.iter().filter(|t| t.kind == "wall").count();
    assert!(n_walls >= 1, "{:?} {:?}", d.things.iter().map(|t| (&t.kind, &t.proposed)).collect::<Vec<_>>(), d.notes);
    assert!(proposed.iter().any(|t| t.kind == "floor"), "{:?}", d.notes);
    assert!(proposed.iter().all(|t| t.proposed_from.as_deref().is_some_and(|f| f.starts_with("Sample set "))));
    // Each wall sits centred on the line read: its run's middle handle is
    // the find's middle, shifted the same for every wall.
    let mut shift: Option<[f64; 2]> = None;
    for t in d.things.iter().filter(|t| t.kind == "wall") {
        let key = t.proposed_from.as_deref().unwrap().trim_start_matches("Sample set ");
        let f = v.finds.iter().find(|f| f.key == key).unwrap();
        let crate::scan::FindShape::Line { a, b, .. } = f.shape else { panic!() };
        let mid = [(a[0] + b[0]) * 6.0, (a[1] + b[1]) * 6.0];
        let m = t.handles.iter().find(|h| h.name == "move").unwrap().at_in;
        let s = [m[0] - mid[0], m[1] - mid[1]];
        match shift {
            None => shift = Some(s),
            Some(s0) => assert!((s[0] - s0[0]).abs() < 0.07 && (s[1] - s0[1]).abs() < 0.07, "{key}: {s:?} vs {s0:?}"),
        }
    }
    // The plan's lines lie on the level, around the walls.
    let under = w.draft.drawn_underlay(&dft, project).unwrap();
    assert_eq!(under.len(), v.lines.len());
    let top = d.levels[0].elevation_in;
    assert!(under.iter().all(|l| (l[2] - top).abs() < 1e-6 && (l[5] - top).abs() < 1e-6), "on the level's top");
    if let (Some(s), Some(f)) = (shift, v.finds.iter().find(|f| f.key == "W1")) {
        // The find's own line, as the reader read it from those lines, maps
        // with the same shift as the walls.
        let crate::scan::FindShape::Line { a, .. } = f.shape else { panic!() };
        let near = under.iter().any(|l| (l[0] - a[0] * 12.0 - s[0]).abs() < 12.0 && (l[1] - a[1] * 12.0 - s[1]).abs() < 12.0);
        assert!(near, "a plan line within a foot of W1's start");
    }
    // The set hangs in the model: its plan on the level it was read for,
    // as the same lines the underlay draws.
    let sheets = w.draft.drawn_sheets(&dft, project).unwrap();
    let plan = sheets.iter().find(|s| s.kind == "plan").expect("a plan sheet");
    assert_eq!(plan.level, d.levels[0].id);
    assert_eq!(plan.lines.len(), v.lines.len());
    assert!(sheets.iter().all(|s| s.kind == "plan" || s.kind == "elevation"));
    // Nudge it: every line moves by the nudge, relative to where it hung,
    // and the model keeps the nudge.
    let before = plan.lines[0];
    let rev = w.draft.drawn_model(&dft, project).unwrap().revision;
    let moved = w.draft.move_sheet(&dft, project, MoveSheetRequest { revision: rev, sheet: plan.id.clone(), by_in: [12.0, -6.0] }).unwrap();
    let after = moved.iter().find(|s| s.id == plan.id).unwrap().lines[0];
    assert!((after[0] - before[0] - 12.0).abs() < 1e-6 && (after[1] - before[1] + 6.0).abs() < 1e-6, "{before:?} -> {after:?}");
    assert!((after[2] - before[2]).abs() < 1e-6, "stays on its level");
    let again = w.draft.drawn_sheets(&dft, project).unwrap();
    assert_eq!(again.iter().find(|s| s.id == plan.id).unwrap().lines[0], after);
    // Put it back so the rest of the test reads the plan where it was.
    let rev = w.draft.drawn_model(&dft, project).unwrap().revision;
    w.draft.move_sheet(&dft, project, MoveSheetRequest { revision: rev, sheet: plan.id.clone(), by_in: [-12.0, 6.0] }).unwrap();
    let d = w.draft.drawn_model(&dft, project).unwrap();

    let n = d.things.len();
    if std::env::var("SES_PROPOSE_DUMP").is_ok() {
        eprintln!("{:#?}\n{:?}", d.notes, d.things.iter().map(|t| (&t.kind, &t.proto, &t.proposed_from, t.members)).collect::<Vec<_>>());
    }

    // Proposing again adds nothing.
    let d = w.draft.propose_scan(&dft, project, ProposeRequest { revision: d.revision, scan: scan.summary.id }).unwrap();
    assert_eq!(d.things.len(), n);
    assert_eq!(d.levels.len(), 1);

    // Check one wall right, another not there: the review says so too.
    let wall_ids: Vec<String> = d.things.iter().filter(|t| t.kind == "wall").map(|t| t.id.clone()).collect();
    let d = w.draft.check_proposed(&dft, project, &wall_ids[0], true, d.revision).unwrap();
    assert_eq!(d.things.iter().find(|t| t.id == wall_ids[0]).unwrap().proposed.as_deref(), Some("checked"));
    if wall_ids.len() > 1 {
        let d2 = w.draft.check_proposed(&dft, project, &wall_ids[1], false, d.revision).unwrap();
        assert!(d2.things.iter().all(|t| t.id != wall_ids[1]));
        let review = w.draft.get_review(&dft, scan.summary.id).unwrap().review;
        assert!(review.finds.iter().any(|f| f.status == Status::Rejected));
        assert!(review.finds.iter().any(|f| f.status == Status::Confirmed));
        // Undo puts the wall back (the review keeps what was said).
        let d3 = w.draft.undo(&dft, project).unwrap();
        assert!(d3.things.iter().any(|t| t.id == wall_ids[1]));
        // And proposing again takes it out, since its find is rejected.
        let d4 = w.draft.propose_scan(&dft, project, ProposeRequest { revision: d3.revision, scan: scan.summary.id }).unwrap();
        assert!(d4.things.iter().all(|t| t.id != wall_ids[1]));
    }
}

/// A find corrected on its sheet moves its thing in the model, in the
/// systems it was in; a verified one stays, and the note says so (ADR 0190).
#[test]
fn a_correction_on_the_sheet_is_drawn_again_in_the_model() {
    use crate::scan::{FindShape, Status};
    let w = world();
    let (eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let scan = w.draft.create_scan(&dft, project, "Sample set", &ses_plan_read::sample::cad_plan_pdf()).unwrap();
    let id = scan.summary.id;
    let again = |d: &DrawnDto| w.draft.propose_scan(&dft, project, ProposeRequest { revision: d.revision, scan: id }).unwrap();
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    d = again(&d);
    let v = &scan.views[0];
    // The wall furthest left, so the set's own corner moves with it.
    let find = v.finds.iter().filter(|f| f.proposed == "wall").min_by(|a, b| a.shape.bounds()[0].total_cmp(&b.shape.bounds()[0])).unwrap();
    let from = format!("Sample set {}", find.key);
    let of = |d: &DrawnDto, from: &str| d.things.iter().find(|t| t.proposed_from.as_deref() == Some(from)).unwrap().clone();
    let mid = |d: &DrawnDto, from: &str| of(d, from).handles.iter().find(|h| h.name == "move").unwrap().at_in;
    let (was, at) = (of(&d, &from), mid(&d, &from));
    let others: Vec<_> = d.things.iter().filter(|t| t.kind == "wall" && t.id != was.id).map(|t| (t.id.clone(), t.handles.clone())).collect();
    d = w.draft.set_system(&dft, project, SetSystemRequest { revision: d.revision, things: vec![was.id.clone()], function: ses_ports::SystemFunction::lateral(), on: true }).unwrap();
    let sheet = w.draft.drawn_sheets(&dft, project).unwrap()[0].clone();

    let correct = |by: f64| {
        let mut review = w.draft.get_review(&dft, id).unwrap().review;
        let p = review.finds.iter_mut().find(|p| p.id == find.id).unwrap();
        let FindShape::Line { a, b, width } = find.shape else { panic!() };
        p.moved = Some(FindShape::Line { a: [a[0] - by, a[1]], b: [b[0] - by, b[1]], width });
        p.status = Status::Confirmed;
        w.draft.save_review(&dft, id, None, review).unwrap();
    };
    correct(2.0);
    d = again(&d);
    assert!(d.notes.iter().any(|n| n.contains("again as corrected")), "{:?}", d.notes);
    let now = of(&d, &from);
    let to = mid(&d, &from);
    assert!((to[0] - at[0] + 24.0).abs() < 0.1 && (to[1] - at[1]).abs() < 0.1, "{at:?} -> {to:?}");
    assert_eq!(now.proposed.as_deref(), Some("checked"));
    assert_eq!(now.systems, vec![ses_ports::SystemFunction::lateral()], "still in its system");
    // Nothing else moved, and neither did the sheet.
    for (id, h) in &others {
        let t = d.things.iter().find(|t| t.id == *id).unwrap();
        assert_eq!(&t.handles, h, "{}", t.name);
    }
    assert_eq!(w.draft.drawn_sheets(&dft, project).unwrap()[0].lines, sheet.lines);
    // The sheet says where its own zero is.
    let l = v.lines[0];
    let z = sheet.zero_in;
    assert!((z[0] + l[0] as f64 * 12.0 - sheet.lines[0][0]).abs() < 1e-3 && (z[1] + l[1] as f64 * 12.0 - sheet.lines[0][1]).abs() < 1e-3);

    // Asked again with nothing new, it stays the thing it is.
    d = again(&d);
    assert_eq!(of(&d, &from).id, now.id);
    assert!(!d.notes.iter().any(|n| n.contains("again")), "{:?}", d.notes);

    // Verified, it stays where the engineer looked at it.
    d = w.draft.verify_thing(&eng, project, &now.id, VerifyRequest { revision: d.revision, on: true }).unwrap();
    correct(4.0);
    d = again(&d);
    assert_eq!(mid(&d, &from), to);
    assert!(d.notes.iter().any(|n| n.contains("verified in the model, so left as drawn")), "{:?}", d.notes);
}

#[test]
fn the_prototype_people_chose_for_finds_is_proposed_next_time() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let scan = w.draft.create_scan(&dft, project, "First", &pdf).unwrap();
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let mut d = w.draft.propose_scan(&dft, project, ProposeRequest { revision: d.revision, scan: scan.summary.id }).unwrap();
    // This office frames these walls 2x4: change each and check it.
    let walls: Vec<(String, String)> = d.things.iter().filter(|t| t.kind == "wall").map(|t| (t.id.clone(), t.proto.clone().unwrap())).collect();
    assert!(walls.iter().filter(|(_, p)| p == "wall/wood-2x6-16").count() >= 3);
    for (id, proto) in &walls {
        if proto != "wall/wood-2x4-16" {
            d = w.draft.change_thing_proto(&dft, project, id, ChangeProtoRequest { revision: d.revision, proto: "wall/wood-2x4-16".into() }).unwrap();
        }
        d = w.draft.check_proposed(&dft, project, id, true, d.revision).unwrap();
    }
    // The same plan read again: its walls are proposed 2x4 now.
    let again = w.draft.create_scan(&dft, project, "Second", &pdf).unwrap();
    let d2 = w.draft.propose_scan(&dft, project, ProposeRequest { revision: d.revision, scan: again.summary.id }).unwrap();
    let protos: Vec<&str> = d2
        .things
        .iter()
        .filter(|t| t.kind == "wall" && t.proposed_from.as_deref().is_some_and(|f| f.starts_with("Second ")))
        .filter_map(|t| t.proto.as_deref())
        .collect();
    assert_eq!(protos.len(), walls.len());
    assert!(protos.iter().all(|p| *p == "wall/wood-2x4-16"), "{protos:?} {:?}", d2.notes);
    assert!(d2.notes.iter().any(|n| n.contains("as before")), "{:?}", d2.notes);
}

/// ADR 0098: the Phase 4 systems drawn side by side, each pair meeting at
/// ports of its materials, offer the details made for them and not the
/// wood-to-wood one.
#[test]
fn the_new_systems_offer_the_details_made_for_where_they_meet() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    for (name, el) in [
        ("Footings", -10.0),
        ("Level 1", 0.0),
        ("Floor", 96.0),
        ("Level 2", 109.125),
    ] {
        d = w
            .draft
            .add_level(
                &dft,
                project,
                NewLevel {
                    revision: d.revision,
                    name: name.into(),
                    elevation_in: el,
                },
            )
            .unwrap();
    }
    let level = |n: &str| d.levels.iter().find(|l| l.name == n).unwrap().id.clone();
    let (ftg, l1, fl, l2) = (
        level("Footings"),
        level("Level 1"),
        level("Floor"),
        level("Level 2"),
    );
    let mut rev = d.revision;
    let mut draw = |proto: &str, level: &str, outline: bool, points: Vec<[f64; 2]>| {
        let d = w
            .draft
            .draw(
                &dft,
                project,
                DrawRequest {
                    revision: rev,
                    proto: proto.into(),
                    on: level.into(),
                    outline,
                    points,
                    plane: None,
                },
            )
            .unwrap_or_else(|e| panic!("{proto}: {e:?}"));
        rev = d.revision;
        d
    };
    // An ICF wall on a footing, a wood floor hung off its inside face.
    draw(
        "footing/strip-20x10",
        &ftg,
        false,
        vec![[-12.0, -4.375], [300.0, -4.375]],
    );
    draw("wall/icf-6", &l1, false, vec![[0.0, 0.0], [288.0, 0.0]]);
    draw(
        "floor/wood-diaphragm",
        &fl,
        true,
        vec![[0.0, 11.25], [288.0, 11.25], [288.0, 203.25], [0.0, 203.25]],
    );
    // A second ICF wall with a slab on its top.
    draw("wall/icf-6", &l1, false, vec![[400.0, 0.0], [688.0, 0.0]]);
    draw(
        "floor/concrete-slab-6",
        &l2,
        true,
        vec![[400.0, 0.0], [688.0, 0.0], [688.0, 120.0], [400.0, 120.0]],
    );
    // A beam across a wood wall's top.
    draw(
        "wall/wood-2x6-16",
        &l1,
        false,
        vec![[800.0, 0.0], [1000.0, 0.0]],
    );
    draw(
        "beam/lvl-2-1.75x11.875",
        &l2,
        false,
        vec![[900.0, -24.0], [900.0, 96.0]],
    );
    // A deck on a wood wall's outside face, the wall on a footing.
    draw(
        "footing/strip-20x10",
        &ftg,
        false,
        vec![[1188.0, -7.25], [1452.0, -7.25]],
    );
    draw(
        "wall/wood-2x6-16",
        &l1,
        false,
        vec![[1200.0, 0.0], [1440.0, 0.0]],
    );
    let d = draw(
        "deck/wood-2x10-16",
        &fl,
        true,
        vec![
            [1200.0, 5.5],
            [1440.0, 5.5],
            [1440.0, 149.5],
            [1200.0, 149.5],
        ],
    );

    let proto_of = |id: &str| {
        d.things
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.proto.clone())
            .unwrap_or_default()
    };
    let met = |a: &str, b: &str| -> Vec<&JunctionDto> {
        d.junctions
            .iter()
            .filter(|j| {
                let (pa, pb) = (proto_of(&j.a), proto_of(&j.b));
                (pa == a && pb == b) || (pa == b && pb == a)
            })
            .collect()
    };
    let offers = |j: &JunctionDto| {
        j.details
            .iter()
            .map(|x| x.proto.clone())
            .collect::<Vec<_>>()
    };
    let expect = |a: &str, b: &str, detail: &str| {
        let js = met(a, b);
        assert!(
            !js.is_empty(),
            "{a} and {b} do not meet: {:#?}",
            d.junctions
        );
        assert!(
            js.iter().any(|j| offers(j).contains(&detail.to_string())),
            "{a} + {b}: {:?}",
            js.iter().map(|j| offers(j)).collect::<Vec<_>>()
        );
        for j in &js {
            assert!(
                !offers(j).contains(&"connection/floor-to-wall-top".to_string())
                    || a.starts_with("floor/wood") && b.starts_with("wall/wood")
            );
        }
    };
    expect(
        "wall/icf-6",
        "footing/strip-20x10",
        "connection/icf-on-footing",
    );
    expect(
        "floor/wood-diaphragm",
        "wall/icf-6",
        "connection/floor-to-icf-ledger",
    );
    expect(
        "floor/concrete-slab-6",
        "wall/icf-6",
        "connection/slab-on-icf",
    );
    expect(
        "beam/lvl-2-1.75x11.875",
        "wall/wood-2x6-16",
        "connection/beam-on-wood-wall",
    );
    expect(
        "deck/wood-2x10-16",
        "wall/wood-2x6-16",
        "connection/deck-ledger",
    );
    expect(
        "deck/wood-2x10-16",
        "wall/wood-2x6-16",
        "connection/deck-ledger-lateral",
    );
    expect(
        "wall/wood-2x6-16",
        "footing/strip-20x10",
        "connection/wall-on-footing-holdowns",
    );
    // The ICF wall's check is the special wall's; the deck brings its own
    // members' checks.
    let icf = d
        .things
        .iter()
        .find(|t| t.proto.as_deref() == Some("wall/icf-6"))
        .unwrap();
    assert!(icf.members > 20, "core, forms and bars: {:?}", icf.flags);
    let deck = d
        .things
        .iter()
        .find(|t| t.proto.as_deref() == Some("deck/wood-2x10-16"))
        .unwrap();
    assert!(deck.flags.is_empty(), "{:?}", deck.flags);

    // Join the ledger and cut its section.
    let j = met("floor/wood-diaphragm", "wall/icf-6")
        .into_iter()
        .find(|j| offers(j).contains(&"connection/floor-to-icf-ledger".to_string()))
        .unwrap()
        .clone();
    let joined = w
        .draft
        .connect(
            &dft,
            project,
            ConnectRequest {
                revision: d.revision,
                detail: "connection/floor-to-icf-ledger".into(),
                a: j.a.clone(),
                a_port: j.a_port.clone(),
                b: j.b.clone(),
                b_port: j.b_port.clone(),
            },
        )
        .unwrap();
    assert_eq!(
        joined
            .junctions
            .iter()
            .filter(|x| x.connected.is_some())
            .count(),
        1
    );
    let q = |j: &JunctionDto| JunctionQuery {
        a: j.a.clone(),
        a_port: j.a_port.clone(),
        b: j.b.clone(),
        b_port: j.b_port.clone(),
    };
    let s = w.draft.section(&dft, project, q(&j)).unwrap();
    assert_eq!(s.detail.as_deref(), Some("connection/floor-to-icf-ledger"));
    if let Ok(p) = std::env::var("SES_LEDGER_SVG") {
        std::fs::write(p, &s.svg).unwrap();
    }
    assert!(s.svg.contains("ledger"), "{:?}", s.notes);
    // A seat no longer than the wall is thick still cuts a section.
    let seat = met("beam/lvl-2-1.75x11.875", "wall/wood-2x6-16")
        .into_iter()
        .find(|j| offers(j).contains(&"connection/beam-on-wood-wall".to_string()))
        .unwrap()
        .clone();
    let s = w.draft.section(&dft, project, q(&seat)).unwrap();
    assert!(s.cut >= 1, "{} cut", s.cut);
}

/// ADR 0099: nothing has to exist before drawing. A floor drawn free on
/// the work plane, a wall drawn on the floor's top, a second run free on
/// a raised plane; the levels are read off the tops, and they move when
/// the floor does.
#[test]
fn things_draw_on_any_face_or_free_and_levels_come_from_the_drawing() {
    use ses_view::lvec::LVec3;
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let q = ses_units::length::Q_PER_IN as f64;
    let plane = |x: f64, y: f64, z: f64, u: [f64; 3], v: [f64; 3]| ses_view::DrawPlane {
        zero: LVec3::from_q(glam::DVec3::new(x * q, y * q, z * q)),
        u,
        v,
    };
    let flat = |z: f64| plane(0.0, 0.0, z, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let d = w.draft.drawn_model(&dft, project).unwrap();
    assert!(d.levels.is_empty() && d.tops.is_empty());
    // No model yet: the first drawing makes one? It needs a model; ask
    // for it the way the window does, by drawing free.
    let d = w
        .draft
        .draw(
            &dft,
            project,
            DrawRequest {
                revision: d.revision,
                proto: "floor/wood-diaphragm".into(),
                on: String::new(),
                outline: true,
                points: vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0], [0.0, 192.0]],
                plane: Some(flat(1.0 / 16.0)),
            },
        )
        .unwrap();
    let floor = d.things.iter().find(|t| t.proto.as_deref() == Some("floor/wood-diaphragm")).unwrap().clone();
    assert_eq!(d.tops.len(), 1, "{:?}", d.tops);
    let floor_top = d.tops[0].elevation_in;
    assert!((floor_top - 12.59375).abs() < 1e-6, "{floor_top}");
    // A wall on the floor's top: the window hands the floor's face.
    let d = w
        .draft
        .draw(
            &dft,
            project,
            DrawRequest {
                revision: d.revision,
                proto: "wall/wood-2x6-16".into(),
                on: floor.id.clone(),
                outline: false,
                points: vec![[24.0, 24.0], [264.0, 24.0]],
                plane: Some(flat(floor_top + 1.0 / 16.0)),
            },
        )
        .unwrap();
    let wall = d.things.iter().find(|t| t.proto.as_deref() == Some("wall/wood-2x6-16")).unwrap().clone();
    assert_eq!(wall.on.as_deref(), Some(floor.id.as_str()), "placed on the floor");
    let names: Vec<_> = d.tops.iter().map(|t| (t.elevation_in, t.name.clone())).collect();
    assert_eq!(d.tops.len(), 2, "{names:?}");
    assert!((d.tops[1].elevation_in - (floor_top + 109.125)).abs() < 1e-6, "{names:?}");
    assert!(d.tops[1].name.contains("Wall"), "{names:?}");
    // The wall sits on the floor: its run starts 24" in, on the floor's top.
    let start = wall.handles.iter().find(|h| h.name == "start").unwrap().at_in;
    assert!((start[0] - 24.0).abs() < 1e-6 && (start[2] - (floor_top + 1.0 / 16.0)).abs() < 0.1, "{start:?}");
    // Free on a raised plane, 4 ft up: placed off the model, tied to
    // nothing else.
    let d = w
        .draft
        .draw(
            &dft,
            project,
            DrawRequest {
                revision: d.revision,
                proto: "beam/sawn-4x12".into(),
                on: String::new(),
                outline: false,
                points: vec![[0.0, 300.0], [120.0, 300.0]],
                plane: Some(flat(48.0)),
            },
        )
        .unwrap();
    let beam = d.things.iter().find(|t| t.proto.as_deref() == Some("beam/sawn-4x12")).unwrap().clone();
    assert_eq!(beam.on.as_deref(), d.model.as_deref());
    assert!(d.tops.iter().any(|t| (t.elevation_in - (48.0 + 11.25)).abs() < 0.1), "{:?}", d.tops);
    // The wall's end handle drags on the floor's top.
    let d = w
        .draft
        .drag_handle(&dft, project, &wall.id, DragRequest { revision: d.revision, handle: "end".into(), to_in: [276.0, 26.75, floor_top] })
        .unwrap();
    let wall = d.things.iter().find(|t| t.id == wall.id).unwrap();
    let end = wall.handles.iter().find(|h| h.name == "end").unwrap().at_in;
    assert!((end[0] - 276.0).abs() < 1e-6, "{end:?}");
    // Make the floor deeper: the wall rides up, and so does its level.
    let deeper = w
        .draft
        .set_thing_values(&dft, project, &floor.id, SetValuesRequest { revision: d.revision, set: vec![("depth".into(), Some("14\"".into()))] })
        .unwrap();
    let wall_top = deeper.tops.iter().find(|t| t.things.contains(&wall.id)).unwrap().elevation_in;
    assert!((wall_top - (14.0 + 109.125)).abs() < 1e-6, "{:?}", deeper.tops);
    // Started on the floor but on a plane off its faces: drawn free,
    // placed off the model rather than refused.
    let d = w.draft.draw(
        &dft,
        project,
        DrawRequest {
            revision: deeper.revision,
            proto: "wall/wood-2x6-16".into(),
            on: floor.id.clone(),
            outline: false,
            points: vec![[0.0, 0.0], [48.0, 0.0]],
            plane: Some(flat(60.0)),
        },
    )
    .unwrap();
    let loose = d.things.iter().filter(|t| t.proto.as_deref() == Some("wall/wood-2x6-16")).find(|t| t.id != wall.id).unwrap();
    assert_eq!(loose.on.as_deref(), d.model.as_deref());
}

/// ADR 0101: each project owns its library. A system used in one project
/// is that project's copy; another project never sees it until it copies
/// it on purpose; an office change is offered, never pushed.
#[test]
fn each_project_owns_its_library_and_never_sees_anothers() {
    use ses_system_store::library;
    let w = world();
    let (eng, dft, a) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let b = ProjectWork::create_project(
        &*w.project,
        &eng,
        ProjectBasics {
            code: "TST102".into(),
            name: "Other job".into(),
            client: Some(w.project.create_client(&eng, suite_project::dto::NewClient { name: "Other Co".into(), ..Default::default() }).unwrap().id),
            category: "lift plan".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    w.project.add_member(&eng, b, suite_project::dto::NewMember { person: dft.person, manager: false }).unwrap();
    let flat = ses_view::DrawPlane {
        zero: ses_view::lvec::LVec3::from_q(glam::DVec3::new(0.0, 0.0, ses_units::length::Q_PER_IN as f64 / 16.0)),
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    // Nothing is owned until used: the office's are offered.
    let before = w.draft.project_protos(&dft, a).unwrap();
    assert!(before.iter().all(|p| !p.own));
    let d = w.draft.drawn_model(&dft, a).unwrap();
    let d = w
        .draft
        .draw(&dft, a, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: String::new(), outline: false, points: vec![[0.0, 0.0], [240.0, 0.0]], plane: Some(flat) })
        .unwrap();
    let wall = d.things.iter().find(|t| t.proto.as_deref() == Some("wall/wood-2x6-16")).unwrap().clone();
    let mine = w.draft.project_protos(&dft, a).unwrap();
    assert!(mine.iter().any(|p| p.id == "wall/wood-2x6-16" && p.own), "copied in on use");
    // A tweak saved as a variation in a stays in a.
    let d = w
        .draft
        .set_thing_values(&dft, a, &wall.id, SetValuesRequest { revision: d.revision, set: vec![("spacing".into(), Some("12\"".into()))] })
        .unwrap();
    w.draft
        .save_variation(&dft, a, &wall.id, VariationRequest { revision: d.revision, id: "wall/a-only-12".into(), name: "A's wall".into() })
        .unwrap();
    let theirs = w.draft.project_protos(&dft, b).unwrap();
    assert!(theirs.iter().all(|p| p.id != "wall/a-only-12"), "b never sees a's");
    assert!(theirs.iter().all(|p| !p.own));
    assert!(w.draft.protos().unwrap().iter().all(|p| p.id != "wall/a-only-12"), "nor the office");
    // b copies it on purpose, from a.
    let theirs = w
        .draft
        .copy_proto(&dft, b, ProtoAction { proto: "wall/a-only-12".into(), from_project: a.to_string() })
        .unwrap();
    let got = theirs.iter().find(|p| p.id == "wall/a-only-12").unwrap();
    assert!(got.own);
    assert_eq!(got.came_from.as_deref(), Some("another project: wall/a-only-12"));
    // The office changes its wall: a is offered it, nothing moves.
    let (mut office, _) = ses_system_store::protos::load_proto(&*w.graph, &ses_system::ProtoRef::new("wall/wood-2x6-16")).unwrap().unwrap();
    office.name = "Office rev".into();
    ses_system_store::protos::save_proto(&*w.graph, &office).unwrap();
    let mine = w.draft.project_protos(&dft, a).unwrap();
    let wall_proto = mine.iter().find(|p| p.id == "wall/wood-2x6-16").unwrap();
    assert!(wall_proto.office_changed);
    assert_ne!(wall_proto.name, "Office rev");
    let mine = w.draft.take_proto_update(&dft, a, ProtoAction { proto: "wall/wood-2x6-16".into(), ..Default::default() }).unwrap();
    let wall_proto = mine.iter().find(|p| p.id == "wall/wood-2x6-16").unwrap();
    assert!(!wall_proto.office_changed);
    assert_eq!(wall_proto.name, "Office rev");
    // Every thing a drew is made from a's own copies.
    let saved = w.draft.system().load(&dft, a).unwrap();
    for t in &saved.model.things {
        if let Ok(n) = t.id.as_str().parse::<NodeRef>()
            && let Some(m) = ses_system_store::protos::made_from(&*w.graph, n).unwrap()
        {
            assert_eq!(library::owner(&m.proto), Some(a), "{} made from {}", t.name, m.proto);
        }
    }
}

/// ADR 0102: a drawn wall is a bigraph: its studs are one pattern node
/// with a count; one stud split out is a node of its own with its own
/// size, drawn so; the project's wall is changed through its graph and
/// only the project sees it.
#[test]
fn a_wall_is_a_bigraph_whose_studs_are_a_pattern_and_one_can_be_split_out() {
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let flat = ses_view::DrawPlane {
        zero: ses_view::lvec::LVec3::from_q(glam::DVec3::new(0.0, 0.0, ses_units::length::Q_PER_IN as f64 / 16.0)),
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let d = w
        .draft
        .draw(&dft, project, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: String::new(), outline: false, points: vec![[0.0, 0.0], [288.0, 0.0]], plane: Some(flat) })
        .unwrap();
    let wall = d.things.iter().find(|t| t.proto.as_deref() == Some("wall/wood-2x6-16")).unwrap().clone();
    let g = w.draft.thing_graph(&dft, project, &wall.id).unwrap();
    let studs = g.find("pattern:studs").expect("the studs are one pattern node");
    assert_eq!(g.nodes[studs].control, ses_bigraph::PATTERN);
    assert_eq!(g.nodes[studs].fields[ses_bigraph::COUNT], "19");
    // The row reads the wall's spacing.
    let spacing = g.find("value:spacing").unwrap();
    assert!(g.links_at(studs).iter().any(|l| g.links[*l].kind == "reads" && g.links[*l].nodes().contains(&spacing)));
    // Split the third stud out as a 2x8: its own node and its own size.
    let d = w
        .draft
        .split_member(&dft, project, &wall.id, SplitRequest { revision: d.revision, pattern: "studs".into(), index: 2, size: "2x8 DF-L No. 2".into() })
        .unwrap();
    let g = w.draft.thing_graph(&dft, project, &wall.id).unwrap();
    let one = g.find("pattern:studs#2").expect("the split stud is a node");
    assert_eq!(g.nodes[one].fields["size"], "2x8 DF-L No. 2");
    assert_eq!(g.split_members(studs).len(), 1);
    assert_eq!(d.things.iter().find(|t| t.id == wall.id).unwrap().members, 19 + 3, "still one stud each");
    assert!(w.draft.split_member(&dft, project, &wall.id, SplitRequest { revision: d.revision, pattern: "studs".into(), index: 99, size: "2x8".into() }).is_err());
    // Put it back.
    w.draft
        .split_member(&dft, project, &wall.id, SplitRequest { revision: d.revision, pattern: "studs".into(), index: 2, size: String::new() })
        .unwrap();
    assert!(w.draft.thing_graph(&dft, project, &wall.id).unwrap().find("pattern:studs#2").is_none());
    // Change the project's wall through its graph: studs at 12".
    let lib = w
        .draft
        .edit_proto(&dft, project, ProtoEditRequest { proto: "wall/wood-2x6-16".into(), edit: ses_system::bigraph::Edit::SetValue { name: "spacing".into(), text: "12\"".into() } })
        .unwrap();
    assert!(lib.iter().any(|p| p.id == "wall/wood-2x6-16" && p.own && !p.checked));
    let d = w.draft.drawn_model(&dft, project).unwrap();
    assert_eq!(d.things.iter().find(|t| t.id == wall.id).unwrap().members, 25 + 3, "288 / 12 + 1 studs");
    // The office's wall is unchanged.
    let office = w.draft.protos().unwrap();
    let ow = office.iter().find(|p| p.id == "wall/wood-2x6-16").unwrap();
    assert_eq!(ow.values.iter().find(|v| v.name == "spacing").unwrap().text, "16\"");
    // The prototype's own graph reads back.
    let pg = w.draft.proto_graph(&dft, project, "wall/wood-2x6-16", 2).unwrap();
    assert_eq!(pg.nodes[pg.find("value:spacing").unwrap()].fields["text"], "12\"");
    // A kind that is not in the library is refused.
    assert!(w
        .draft
        .edit_proto(&dft, project, ProtoEditRequest { proto: "wall/wood-2x6-16".into(), edit: ses_system::bigraph::Edit::SetPattern { name: "studs".into(), field: "kind".into(), text: "nothing/at-all".into() } })
        .is_err());
}

/// ADR 0110: generic elements drafted first. Two walls, a beam from one
/// wall's top to the other's, a column under the beam: each is a box at
/// the office's default size with no system, and where it lands it is
/// linked. Moving the far wall moves the beam's end with it.
#[test]
fn generic_elements_are_drafted_anywhere_and_what_they_land_on_is_linked() {
    use ses_view::lvec::LVec3;
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let q = ses_units::length::Q_PER_IN as f64;
    let flat = |z: f64| ses_view::DrawPlane { zero: LVec3::from_q(glam::DVec3::new(0.0, 0.0, z * q)), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
    let draw = |rev: u64, proto: &str, on: &str, points: Vec<[f64; 2]>, z: f64| {
        w.draft
            .draw(&dft, project, DrawRequest { revision: rev, proto: proto.into(), on: on.into(), outline: false, points, plane: Some(flat(z)) })
            .unwrap()
    };
    let d = w.draft.drawn_model(&dft, project).unwrap();
    // Two walls 16' apart, free on the ground.
    let d = draw(d.revision, "generic/wall", "", vec![[0.0, 0.0], [0.0, 144.0]], 0.0);
    let a = d.things.iter().find(|t| t.proto.as_deref() == Some("generic/wall")).unwrap().clone();
    assert_eq!(a.members, 0, "generic: no members, only its box");
    let d = draw(d.revision, "generic/wall", "", vec![[192.0, 0.0], [192.0, 144.0]], 0.0);
    let b = d.things.iter().filter(|t| t.proto.as_deref() == Some("generic/wall")).find(|t| t.id != a.id).unwrap().clone();
    let top = d.tops.iter().map(|t| t.elevation_in).fold(0.0, f64::max);
    assert!((top - 108.0).abs() < 0.1, "9' wall by default: {:?}", d.tops);
    // A beam on wall A's top, from near its outer face to 2" short of
    // wall B's outer face (a wall's 6" lies to the left of its path: A
    // is x -6..0, B is 186..192).
    let d = draw(d.revision, "generic/beam", &a.id, vec![[-5.0, 72.0], [190.0, 72.0]], top);
    let beam = d.things.iter().find(|t| t.proto.as_deref() == Some("generic/beam")).unwrap().clone();
    let words: Vec<_> = beam.links.iter().map(|l| (l.word.clone(), l.to.clone())).collect();
    assert!(words.contains(&("Bears on".into(), a.id.clone())), "{words:?}");
    assert!(words.contains(&("Bears on".into(), b.id.clone())), "{words:?}");
    assert!(words.contains(&("Up to".into(), b.id.clone())), "the far end follows wall B: {words:?}");
    let wb = d.things.iter().find(|t| t.id == b.id).unwrap();
    assert!(wb.links.iter().any(|l| l.word == "Carries" && l.to == beam.id), "{:?}", wb.links);
    let end = |d: &DrawnDto| d.things.iter().find(|t| t.id == beam.id).unwrap().handles.iter().find(|h| h.name == "end").unwrap().at_in;
    let e0 = end(&d);
    // Move wall B 2' further out: the beam's end goes with it.
    let mv = d.things.iter().find(|t| t.id == b.id).unwrap().handles.iter().find(|h| h.name == "move").unwrap().at_in;
    let d = w.draft.drag_handle(&dft, project, &b.id, DragRequest { revision: d.revision, handle: "move".into(), to_in: [mv[0] + 24.0, mv[1], mv[2]] }).unwrap();
    let e1 = end(&d);
    assert!((e1[0] - e0[0] - 24.0).abs() < 0.1, "end {e0:?} -> {e1:?}");
    // A column under the beam's middle reaches up to the beam and carries it.
    let d = draw(d.revision, "generic/column", "", vec![[96.0, 72.0]], 0.0);
    let col = d.things.iter().find(|t| t.proto.as_deref() == Some("generic/column")).unwrap().clone();
    assert!(col.links.iter().any(|l| l.word == "Up to" && l.to == beam.id), "{:?}", col.links);
    let beam_now = d.things.iter().find(|t| t.id == beam.id).unwrap();
    assert!(beam_now.links.iter().any(|l| l.word == "Bears on" && l.to == col.id), "{:?}", beam_now.links);
    let colt = d.tops.iter().find(|t| t.things.contains(&col.id)).map(|t| t.elevation_in);
    assert!(colt.is_some_and(|z| (z - top).abs() < 0.1), "column top at the beam's underside: {colt:?} vs {top}");

    // Step 2: link systems to them in the System slot. The beam offers
    // the beam systems (and generic), the column the column systems.
    let props = w.draft.thing_props(&dft, project, &beam.id).unwrap();
    let offered: Vec<&str> = props.alternatives.iter().map(|a| a.proto.as_str()).collect();
    assert!(offered.contains(&"beam/lvl-2-1.75x11.875") && offered.contains(&"beam/steel-w8x18"), "{offered:?}");
    assert!(!offered.iter().any(|p| p.starts_with("wall/") || p.starts_with("column/")), "{offered:?}");
    let d = w.draft.change_thing_proto(&dft, project, &beam.id, ChangeProtoRequest { revision: d.revision, proto: "beam/lvl-2-1.75x11.875".into() }).unwrap();
    let linked = d.things.iter().find(|t| t.id == beam.id).unwrap();
    assert_eq!(linked.proto.as_deref(), Some("beam/lvl-2-1.75x11.875"));
    assert!(linked.members >= 1, "the system's members are laid out");
    assert!(linked.links.iter().any(|l| l.word == "Up to" && l.to == b.id), "links stay: {:?}", linked.links);
    let col_offered: Vec<String> = w.draft.thing_props(&dft, project, &col.id).unwrap().alternatives.into_iter().map(|a| a.proto).collect();
    assert!(col_offered.iter().any(|p| p == "column/wood-6x6") && col_offered.iter().any(|p| p == "column/steel-hss4x4"), "{col_offered:?}");
    let d = w.draft.change_thing_proto(&dft, project, &col.id, ChangeProtoRequest { revision: d.revision, proto: "column/steel-hss4x4".into() }).unwrap();
    assert!(d.things.iter().find(|t| t.id == col.id).unwrap().members >= 1, "an HSS post is drawn");
    // Back to generic: a box again, links kept.
    let d = w.draft.change_thing_proto(&dft, project, &beam.id, ChangeProtoRequest { revision: d.revision, proto: "generic/beam".into() }).unwrap();
    let back = d.things.iter().find(|t| t.id == beam.id).unwrap();
    assert_eq!(back.members, 0);
    assert!(back.links.iter().any(|l| l.word == "Bears on" && l.to == col.id), "{:?}", back.links);
}

/// Building criteria with one floor surface: 15 psf dead, 40 psf live.
struct OneFloor;

impl ses_ports::BuildingSource for OneFloor {
    fn building(&self, _: NodeRef) -> ses_ports::SesResult<Option<serde_json::Value>> {
        Ok(None)
    }
    fn surface_loads(&self, _: NodeRef) -> ses_ports::SesResult<Vec<ses_ports::SurfaceLoads>> {
        Ok(vec![ses_ports::SurfaceLoads { id: "main".into(), kind: "floor".into(), name: "Main floor".into(), psf: vec![("D".into(), 15.0), ("L".into(), 40.0)] }])
    }
}

#[test]
fn a_drafted_floor_loads_what_it_bears_on_by_tributary_width() {
    use ses_view::lvec::LVec3;
    let mut w = world();
    let (eng, dft, project) = job(&w);
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone()).with_building(Arc::new(OneFloor));
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let q = ses_units::length::Q_PER_IN as f64;
    let flat = |z: f64| ses_view::DrawPlane { zero: LVec3::from_q(glam::DVec3::new(0.0, 0.0, z * q)), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
    let draw = |rev: u64, proto: &str, points: Vec<[f64; 2]>, z: f64| {
        w.draft
            .draw(&dft, project, DrawRequest { revision: rev, proto: proto.into(), on: String::new(), outline: proto == "generic/floor", points, plane: Some(flat(z)) })
            .unwrap()
    };
    let d = w.draft.drawn_model(&dft, project).unwrap();
    // Walls A (x -6..0) and B (186..192), 12' long, 9' tall.
    let d = draw(d.revision, "generic/wall", vec![[0.0, 0.0], [0.0, 144.0]], 0.0);
    let a = d.things.iter().find(|t| t.proto.as_deref() == Some("generic/wall")).unwrap().id.clone();
    let d = draw(d.revision, "generic/wall", vec![[192.0, 0.0], [192.0, 144.0]], 0.0);
    let b = d.things.iter().filter(|t| t.proto.as_deref() == Some("generic/wall")).find(|t| t.id != a).unwrap().id.clone();
    // A floor on their tops.
    let d = draw(d.revision, "generic/floor", vec![[-6.0, 0.0], [192.0, 0.0], [192.0, 144.0], [-6.0, 144.0]], 108.0);
    let floor = d.things.iter().find(|t| t.proto.as_deref() == Some("generic/floor")).unwrap().clone();
    assert!(floor.links.iter().any(|l| l.word == "Bears on" && l.to == a), "{:?}", floor.links);
    let la = w.draft.thing_props(&dft, project, &a).unwrap().loads.expect("wall A carries the floor");
    let plf = |l: &crate::dto::ThingLoadsDto, load: &str| l.lines.iter().filter(|x| x.load == load).filter_map(|x| x.plf).sum::<f64>();
    // A's tributary: its 3" outside half plus half the 16' to B = 8'-3".
    assert!((plf(&la, "L") - 40.0 * 99.0 / 12.0).abs() < 1.0, "{la:?}");
    assert!((plf(&la, "D") - 15.0 * 99.0 / 12.0).abs() < 1.0, "{la:?}");
    // A column under the middle of the floor takes a share by area and
    // A's tributary shrinks.
    let d = draw(d.revision, "generic/column", vec![[96.0, 72.0]], 0.0);
    let col = d.things.iter().find(|t| t.proto.as_deref() == Some("generic/column")).unwrap().clone();
    assert!(col.links.iter().any(|l| l.word == "Up to" && l.to == floor.id), "{:?}", col.links);
    let lc = w.draft.thing_props(&dft, project, &col.id).unwrap().loads.expect("the column carries the floor");
    let lb: f64 = lc.lines.iter().filter(|x| x.load == "L").filter_map(|x| x.lb).sum();
    // 8' across (half to each wall) by the floor's 12' = 96 sf.
    assert!((lb - 40.0 * 96.0).abs() < 20.0, "{lc:?}");
    let la = w.draft.thing_props(&dft, project, &a).unwrap().loads.unwrap();
    assert!((plf(&la, "L") - 40.0 * 52.5 / 12.0).abs() < 1.0, "{la:?}");

    // Only an engineer verifies (ADR 0180), and it puts the column in the
    // bearing system.
    let ask = |rev: u64| crate::dto::VerifyRequest { revision: rev, on: true };
    assert!(matches!(w.draft.verify_thing(&dft, project, &col.id, ask(d.revision)), Err(SesError::Forbidden(_))));
    let v = w.draft.verify_thing(&eng, project, &col.id, ask(d.revision)).unwrap();
    let t = v.things.iter().find(|t| t.id == col.id).unwrap();
    assert_eq!(t.systems, [ses_ports::SystemFunction::bearing()]);
    assert_eq!(t.verified.as_ref().map(|v| (v.again.clone(), v.sheets.len())), Some((None, 0)));
    assert!(v.notes[0].contains("has no sheet"), "{:?}", v.notes);
    let d = v;

    // Step 4: the post calculator offers sections for the column's load;
    // keep two as builder options, draw the second.
    let z = w.draft.thing_props(&dft, project, &col.id).unwrap().sizing.expect("a column is sized");
    assert_eq!(z.method, "wood.column");
    assert!(z.offers.len() >= 2, "{z:?}");
    let keep = vec![z.offers[0].clone(), z.offers[1].clone()];
    let d = w.draft.keep_sizes(&dft, project, &col.id, crate::dto::KeepSizesRequest { revision: d.revision, keep: keep.clone(), drawn: 1 }).unwrap();
    let props = w.draft.thing_props(&dft, project, &col.id).unwrap();
    let z = props.sizing.unwrap();
    assert_eq!(z.kept, keep);
    assert_eq!(z.drawn, Some(1));
    assert!(!z.recheck);
    let thick = props.values.iter().find(|v| v.name == "thickness").unwrap();
    assert_eq!(thick.from, "here", "the drawn option sets its box: {:?}", props.values);
    let n = |t: &str| ses_units::parse(t, ses_units::System::Imperial).map(|l| l.to_in_f64()).unwrap_or(0.0);
    assert!((n(&thick.text) - keep[1].width_in).abs() < 0.01, "{} vs {}", thick.text, keep[1].width_in);
    let sheet = w.draft.sheet(&dft, project).unwrap();
    assert!(sheet.contains("Builder") && sheet.contains("as drawn"), "the sheet lists the builder's options");
    // Move wall B out 2': the column's share grows, so it asks for a re-check.
    let mv = d.things.iter().find(|t| t.id == b).unwrap().handles.iter().find(|h| h.name == "move").unwrap().at_in;
    let _d = w.draft.drag_handle(&dft, project, &b, DragRequest { revision: d.revision, handle: "move".into(), to_in: [mv[0] + 24.0, mv[1], mv[2]] }).unwrap();
    let z = w.draft.thing_props(&dft, project, &col.id).unwrap().sizing.unwrap();
    assert!(z.recheck, "{z:?}");
}

/// ADR 0182, 0208: a partition under a floor takes nothing off the walls and
/// beams that hold it until someone says it bears, and then only where it stands.
#[test]
fn a_partition_takes_no_load_off_what_holds_the_floor() {
    use ses_view::lvec::LVec3;
    let mut w = world();
    let (eng, dft, project) = job(&w);
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone()).with_building(Arc::new(OneFloor));
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let q = ses_units::length::Q_PER_IN as f64;
    let flat = |z: f64| ses_view::DrawPlane { zero: LVec3::from_q(glam::DVec3::new(0.0, 0.0, z * q)), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    let mut add = |proto: &str, points: Vec<[f64; 2]>, z: f64| -> String {
        let old: Vec<String> = d.things.iter().map(|t| t.id.clone()).collect();
        d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: proto.into(), on: String::new(), outline: proto == "generic/floor", points, plane: Some(flat(z)) }).unwrap();
        d.things.iter().find(|t| t.proto.as_deref() == Some(proto) && !old.contains(&t.id)).unwrap().id.clone()
    };
    // Outer walls at x = 0 and 384, a beam between them at 192, one
    // partition at 96 the whole way and a short one at 288.
    let wall = |x: f64, to: f64| vec![[x, 0.0], [x, to]];
    let a = add("generic/wall", wall(0.0, 144.0), 0.0);
    add("generic/wall", wall(384.0, 144.0), 0.0);
    let long = add("generic/wall", wall(96.0, 144.0), 0.0);
    let short = add("generic/wall", wall(288.0, 36.0), 0.0);
    let beam = add("generic/beam", wall(192.0, 144.0), 96.125);
    add("generic/floor", vec![[-6.0, 0.0], [384.0, 0.0], [384.0, 144.0], [-6.0, 144.0]], 108.0);
    let live = |id: &str| {
        let l = w.draft.thing_props(&dft, project, id).unwrap().loads.unwrap();
        (l.lines.iter().filter(|x| x.load == "L").filter_map(|x| x.plf).sum::<f64>() * 12.0 / 40.0, l.notes)
    };
    let near = |v: f64, want: f64| assert!((v - want).abs() < 6.0, "{v} in, not {want}");
    // Half way to the outer walls, not to the partitions; and it says so.
    let (b, notes) = live(&beam);
    near(b, 192.0);
    assert!(notes.iter().any(|n| n.contains("nobody marked bearing")), "{notes:?}");
    near(live(&a).0, 99.0);
    // Verifying says an outer wall bears, and does not say so of a partition.
    let ask = |id: &str| {
        let revision = w.draft.drawn_model(&dft, project).unwrap().revision;
        let v = w.draft.verify_thing(&eng, project, id, crate::dto::VerifyRequest { revision, on: true }).unwrap();
        (v.things.iter().find(|t| t.id == id).unwrap().systems.clone(), v.notes)
    };
    assert_eq!(ask(&a).0, [ses_ports::SystemFunction::bearing()]);
    let (systems, notes) = ask(&long);
    assert!(systems.is_empty() && notes[0].contains("may be a partition"), "{notes:?}");
    ask(&beam);
    let again = || w.draft.drawn_model(&dft, project).unwrap().things.into_iter().find(|t| t.id == beam).unwrap().verified.unwrap().again;
    assert_eq!(again(), None);
    near(live(&beam).0, 192.0);
    // Said to bear, the long one halves that side. The short one stands
    // under a part of the beam's length only, and the rest governs.
    let rev = w.draft.drawn_model(&dft, project).unwrap().revision;
    w.draft.set_system(&dft, project, SetSystemRequest { revision: rev, things: vec![long.clone(), short.clone()], function: ses_ports::SystemFunction::bearing(), on: true }).unwrap();
    let (b, notes) = live(&beam);
    near(b, 144.0);
    assert!(!notes.iter().any(|n| n.contains("nobody marked")), "{notes:?}");
    near(live(&a).0, 51.0);
    assert!(again().unwrap().contains("What it carries changed"));
    // Joists that say which way they span go by the same rule: not marked,
    // the long one takes nothing off the beam, and still sees its own share.
    let floor = d.things.iter().find(|t| t.proto.as_deref() == Some("generic/floor")).unwrap().id.clone();
    let saved = w.draft.system().load(&dft, project).unwrap();
    let mut model = saved.model.clone();
    model.things.iter_mut().find(|t| t.id.as_str() == floor).unwrap().props.insert("span".into(), "x".into());
    // They stand on a level, as what comes from a set does.
    let root = model.things.iter().find(|t| t.kind.as_str() == crate::drawn::MODEL).unwrap().clone();
    let mut level = ses_system::Thing::new(ses_system::ThingId::new("new:level"), crate::drawn::LEVEL, ses_system::Level::System);
    level.parent = Some(root.id.clone());
    level.place = Some(ses_system::Place { on: root.id.clone(), face: "top".into(), at: [ses_units::Length::from_quanta(0); 2], gap: ses_units::Length::from_quanta(0), turn: 0, flip: false, locked: false });
    for t in model.things.iter_mut().filter(|t| t.parent.as_ref() == Some(&root.id)) {
        t.place.as_mut().unwrap().on = level.id.clone();
    }
    model.things.push(level);
    w.draft.system().save(&dft, project, saved.revision, saved.root.as_ref(), &model, &saved.flows).unwrap();
    let unmark = |id: &str| {
        let revision = w.draft.drawn_model(&dft, project).unwrap().revision;
        w.draft.set_system(&dft, project, SetSystemRequest { revision, things: vec![id.into()], function: ses_ports::SystemFunction::bearing(), on: false }).unwrap()
    };
    unmark(&short);
    near(live(&beam).0, 144.0);
    unmark(&long);
    let (b, notes) = live(&beam);
    near(b, 192.0);
    assert!(notes.iter().any(|n| n.contains("nobody marked bearing")), "{notes:?}");
    near(live(&a).0, 99.0);
    near(live(&long).0, 96.0);
}

/// Building criteria with a roof (15 psf dead, 40 psf snow) and a floor.
struct RoofAndFloor;

impl ses_ports::BuildingSource for RoofAndFloor {
    fn building(&self, _: NodeRef) -> ses_ports::SesResult<Option<serde_json::Value>> {
        Ok(None)
    }
    fn surface_loads(&self, _: NodeRef) -> ses_ports::SesResult<Vec<ses_ports::SurfaceLoads>> {
        let of = |id: &str, psf: &[(&str, f64)]| ses_ports::SurfaceLoads { id: id.into(), kind: id.into(), name: id.into(), psf: psf.iter().map(|(l, p)| (l.to_string(), *p)).collect() };
        Ok(vec![of("roof", &[("D", 15.0), ("S", 40.0)]), of("floor", &[("D", 12.0), ("L", 30.0)])])
    }
}

/// ADR 0189: a sloped roof drawn on its walls shows its members, and brings
/// them its span, its eaves and the attic room's floor.
#[test]
fn a_sloped_roof_draws_its_members_and_loads_its_walls() {
    use ses_view::lvec::LVec3;
    let mut w = world();
    let (_eng, dft, project) = job(&w);
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone()).with_building(Arc::new(RoofAndFloor));
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let q = ses_units::length::Q_PER_IN as f64;
    let flat = |z: f64| ses_view::DrawPlane { zero: LVec3::from_q(glam::DVec3::new(0.0, 0.0, z * q)), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
    let add = |proto: &str, points: Vec<[f64; 2]>, z: f64| -> String {
        let d = w.draft.drawn_model(&dft, project).unwrap();
        let old: Vec<String> = d.things.iter().map(|t| t.id.clone()).collect();
        let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: proto.into(), on: String::new(), outline: proto.starts_with("roof"), points, plane: Some(flat(z)) }).unwrap();
        d.things.iter().find(|t| t.proto.as_deref() == Some(proto) && !old.contains(&t.id)).unwrap().id.clone()
    };
    // A house 24 ft wide (x) and 40 ft long (y), walls 9 ft.
    let (west, east) = (add("generic/wall", vec![[0.0, 0.0], [0.0, 480.0]], 0.0), add("generic/wall", vec![[288.0, 0.0], [288.0, 480.0]], 0.0));
    let south = add("generic/wall", vec![[0.0, 0.0], [282.0, 0.0]], 0.0);
    let outline = vec![[-6.0, 0.0], [288.0, 0.0], [288.0, 480.0], [-6.0, 480.0]];
    let roof = add("roof/gable-trusses", outline, 108.0);
    let plf = |id: &str, load: &str| {
        let l = w.draft.thing_props(&dft, project, id).unwrap().loads.unwrap_or_default();
        l.lines.iter().filter(|x| x.load == load).filter_map(|x| x.plf).sum::<f64>()
    };
    let near = |v: f64, want: f64| assert!((v - want).abs() < want * 0.02 + 0.5, "{v} plf, not {want}");
    // Half of 24 ft 6 in and the 18 in eave; the gable wall, one 24 in space.
    for wall in [&west, &east] {
        near(plf(wall, "S"), 40.0 * (12.25 + 1.5));
        assert_eq!(plf(wall, "L"), 0.0);
    }
    near(plf(&south, "S"), 40.0 * 2.0);

    // Members show on a slope, up to the peak: 10 in heel and 12.25 ft at 6 in 12.
    let scene = w.draft.drawn_scene(&dft, project).unwrap();
    let node = scene.nodes.iter().find(|n| n.key == roof).unwrap();
    let sloped = node.pieces.iter().filter(|p| matches!(p.prim, ses_view::Prim::Extrusion { .. })).count();
    assert!(sloped > 21 * 4, "{sloped} sloped members");
    let height = |id: &str| w.draft.system().load(&dft, project).unwrap().model.get(&ses_system::ThingId::new(id)).unwrap().body.sizes()[2].to_in_f64();
    assert!((height(&roof) - 83.5).abs() < 0.1, "{}", height(&roof));

    // A pitch typed the way it is said raises the roof.
    let set = |id: &str, name: &str, text: &str| {
        let revision = w.draft.drawn_model(&dft, project).unwrap().revision;
        w.draft.set_thing_values(&dft, project, id, SetValuesRequest { revision, set: vec![(name.into(), Some(text.into()))] }).unwrap()
    };
    set(&roof, "pitch", "8/12");
    assert!((height(&roof) - 108.0).abs() < 0.1, "{}", height(&roof));

    // Ridge the other way: the gable walls carry it now.
    set(&roof, "along", "shorter");
    near(plf(&west, "S"), 40.0 * 2.0);
    assert!(plf(&south, "S") > 40.0 * 20.0);
    set(&roof, "along", "longer");

    // Attic trusses: 11 ft of room, half of its floor to each side wall.
    let revision = w.draft.drawn_model(&dft, project).unwrap().revision;
    w.draft.change_thing_proto(&dft, project, &roof, ChangeProtoRequest { revision, proto: "roof/gable-attic-trusses".into() }).unwrap();
    for wall in [&west, &east] {
        near(plf(wall, "L"), 30.0 * 5.5);
        near(plf(wall, "S"), 40.0 * (12.25 + 1.5));
        near(plf(wall, "D"), 15.0 * (12.25 + 1.5) + 12.0 * 5.5);
    }
    let facts = w.draft.thing_props(&dft, project, &roof).unwrap().facts;
    assert!(facts.iter().any(|f| f.starts_with("Room 11'")), "{facts:?}");
    let issues = |d: &DrawnDto| format!("{:?}", d);
    assert!(issues(&set(&roof, "room_height", "14'")).contains("does not fit under this roof"));
    assert!(w.draft.sheet(&dft, project).unwrap().contains("framing plan"));
    let gone = w.draft.drawn_model(&dft, project).unwrap();
    assert!(gone.things.iter().any(|t| t.id == roof));
}

/// ADR 0194: a hip on trusses brings its walls the span between the girders,
/// half a jack at the ends, and each girder's end as a point load.
#[test]
fn a_hip_on_trusses_lands_its_girders_on_the_side_walls() {
    use ses_view::lvec::LVec3;
    let mut w = world();
    let (_eng, dft, project) = job(&w);
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone()).with_building(Arc::new(RoofAndFloor));
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let q = ses_units::length::Q_PER_IN as f64;
    let flat = |z: f64| ses_view::DrawPlane { zero: LVec3::from_q(glam::DVec3::new(0.0, 0.0, z * q)), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
    let add = |proto: &str, points: Vec<[f64; 2]>, z: f64| -> String {
        let d = w.draft.drawn_model(&dft, project).unwrap();
        let old: Vec<String> = d.things.iter().map(|t| t.id.clone()).collect();
        let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: proto.into(), on: String::new(), outline: proto.starts_with("roof"), points, plane: Some(flat(z)) }).unwrap();
        d.things.iter().find(|t| t.proto.as_deref() == Some(proto) && !old.contains(&t.id)).unwrap().id.clone()
    };
    // 28 ft 5 1/2 in wide (x) and 48 ft long (y), to the outsides of its walls.
    let sides = [add("generic/wall", vec![[0.0, 0.0], [0.0, 576.0]], 0.0), add("generic/wall", vec![[336.0, 0.0], [336.0, 576.0]], 0.0)];
    let roof = add("roof/hip-trusses", vec![[-6.0, 0.0], [336.0, 0.0], [336.0, 576.0], [-6.0, 576.0]], 108.0);
    let ends = [add("generic/wall", vec![[0.0, 0.0], [336.0, 0.0]], 0.0), add("generic/wall", vec![[0.0, 576.0], [336.0, 576.0]], 0.0)];
    let snow = |id: &str| {
        let l = w.draft.thing_props(&dft, project, id).unwrap().loads.unwrap_or_default();
        l.lines.into_iter().filter(|x| x.load == "S").collect::<Vec<_>>()
    };
    let near = |v: f64, want: f64| assert!((v - want).abs() < want * 0.02 + 0.5, "{v}, not {want}");
    let long = |id: &str| w.draft.system().load(&dft, project).unwrap().model.get(&ses_system::ThingId::new(id)).unwrap().body.sizes()[1].to_in_f64();
    assert_eq!(long(&roof), 576.0);
    for wall in &sides {
        let on = snow(wall);
        let plf: Vec<f64> = on.iter().filter_map(|x| x.plf).collect();
        assert_eq!(plf.len(), 3, "{on:?}");
        // Half of an 8 ft jack and the eave in the corners; half its width and
        // the eave between the girders.
        near(plf[0], 40.0 * 5.5);
        near(plf[1], 40.0 * 15.73);
        near(plf[2], 40.0 * 5.5);
        // Half of 49.8 + 42.7 sf, 8 ft in from each end.
        let points: Vec<(f64, f64)> = on.iter().filter_map(|x| Some((x.lb?, x.at_in?))).collect();
        assert_eq!(points.len(), 2, "{on:?}");
        for ((lb, at), want) in points.into_iter().zip([96.0, 480.0]) {
            assert!((lb - 40.0 * 46.25).abs() < 5.0, "{lb}");
            assert!((at - want).abs() < 0.1, "{at}");
        }
    }
    for wall in &ends {
        let on = snow(wall);
        assert!(on.len() == 1 && on[0].lb.is_none(), "{on:?}");
        near(on[0].plf.unwrap(), 40.0 * 5.5);
    }
    let facts = w.draft.thing_props(&dft, project, &roof).unwrap().facts;
    assert!(facts.iter().any(|f| f.contains("46 sf")), "{facts:?}");
    // Too far in for this roof: it says so.
    let revision = w.draft.drawn_model(&dft, project).unwrap().revision;
    let d = w.draft.set_thing_values(&dft, project, &roof, SetValuesRequest { revision, set: vec![("girder_in".into(), Some("15'".into()))] }).unwrap();
    assert!(format!("{d:?}").contains("does not fit a hip"));
}

/// ADR 0189: a shed roof sits on its low wall, and the high wall drawn up
/// under its rafters is linked to it and takes its half.
#[test]
fn a_shed_roof_bears_on_the_high_wall_under_it() {
    use ses_view::lvec::LVec3;
    let mut w = world();
    let (_eng, dft, project) = job(&w);
    w.draft = DraftService::new(w.graph.clone(), w.project.clone(), w.project.clone()).with_building(Arc::new(RoofAndFloor));
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let q = ses_units::length::Q_PER_IN as f64;
    let flat = |z: f64| ses_view::DrawPlane { zero: LVec3::from_q(glam::DVec3::new(0.0, 0.0, z * q)), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
    let add = |proto: &str, points: Vec<[f64; 2]>, z: f64| -> String {
        let d = w.draft.drawn_model(&dft, project).unwrap();
        let old: Vec<String> = d.things.iter().map(|t| t.id.clone()).collect();
        let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: proto.into(), on: String::new(), outline: proto.starts_with("roof"), points, plane: Some(flat(z)) }).unwrap();
        d.things.iter().find(|t| t.proto.as_deref() == Some(proto) && !old.contains(&t.id)).unwrap().id.clone()
    };
    let low = add("generic/wall", vec![[0.0, 0.0], [0.0, 480.0]], 0.0);
    let roof = add("roof/shed-rafters", vec![[-6.0, 0.0], [192.0, 0.0], [192.0, 480.0], [-6.0, 480.0]], 108.0);
    // 16 ft at 3 in 12 up: the high wall is 4 ft taller.
    let high = add("generic/wall", vec![[192.0, 0.0], [192.0, 480.0]], 48.0);
    let props = |id: &str| w.draft.thing_props(&dft, project, id).unwrap();
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let links = &d.things.iter().find(|t| t.id == roof).unwrap().links;
    assert!(links.iter().any(|l| l.word == "Bears on" && l.to == high), "{links:?} {:?}", props(&roof).facts);
    let snow = |id: &str| props(id).loads.unwrap_or_default().lines.iter().filter(|x| x.load == "S").filter_map(|x| x.plf).sum::<f64>();
    for wall in [&low, &high] {
        assert!((snow(wall) - 40.0 * (8.25 + 1.5)).abs() < 8.0, "{}", snow(wall));
    }
    assert!(props(&roof).facts[0].contains("4'"), "{:?}", props(&roof).facts);
}

/// Timing of a drafting session (run with --ignored --nocapture).
#[test]
#[ignore]
fn time_drafting() {
    use ses_view::lvec::LVec3;
    use std::time::Instant;
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let q = ses_units::length::Q_PER_IN as f64;
    let flat = |z: f64| ses_view::DrawPlane { zero: LVec3::from_q(glam::DVec3::new(0.0, 0.0, z * q)), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    for (k, proto) in ["generic/wall", "wall/wood-2x6-16", "generic/beam", "generic/column"].iter().cycle().take(16).enumerate() {
        let x = (k as f64) * 48.0;
        let pts = if proto.ends_with("column") { vec![[x, 300.0]] } else { vec![[x, 0.0], [x, 144.0]] };
        let t = Instant::now();
        d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: (*proto).into(), on: String::new(), outline: false, points: pts, plane: Some(flat(0.0)) }).unwrap();
        let t_draw = t.elapsed();
        let t = Instant::now();
        let _s = w.draft.drawn_scene(&dft, project).unwrap();
        let t_scene = t.elapsed();
        let id = d.things.last().unwrap().id.clone();
        let t = Instant::now();
        let _ = w.draft.thing_props(&dft, project, &id);
        let t_props = t.elapsed();
        eprintln!("#{k:2} {proto:18} things {:3} draw {:>6.0} ms  scene {:>6.0} ms  props {:>6.0} ms", d.things.len(), t_draw.as_secs_f64() * 1e3, t_scene.as_secs_f64() * 1e3, t_props.as_secs_f64() * 1e3);
    }
}

// --- drawings made by pulling (ADR 0128) --------------------------------------

mod pulled {
    use super::*;
    use ses_draw::{Holds, Lens, View, Drawing, FaceId, On, Piece, Shape};
    use ses_units::Length;

    fn piece(shape: &str, pull_ft: i64, on: Option<On>) -> Piece {
        Piece {
            id: 0,
            on,
            over: None,
            at: [Length::ZERO; 2],
            kept: [None; 2],
            upto: None,
            pins: [false; 3],
            lay: on.map(|_| [Length::feet(1), Length::ZERO]),
            shape: Shape::Named(shape.into()),
            pull: Length::feet(pull_ft),
        }
    }

    /// A column with a beam on its end.
    fn frame() -> Drawing {
        let mut d = Drawing::default();
        let c = d.add(piece("W10x22", 9, None));
        d.add(piece("W12x26", 20, Some(On { piece: c, face: FaceId::End })));
        d
    }

    fn save(w: &World, p: &Principal, d: &DrawingDto, drawing: Drawing) -> Result<DrawingDto, SesError> {
        w.draft.save_drawing(
            p,
            d.id,
            SaveDrawing { revision: d.revision, name: d.name.clone(), drawing },
        )
    }

    #[test]
    fn a_drawing_is_stored_a_piece_at_a_time_and_reads_back_the_same() {
        let w = world();
        let (_, dft, project) = job(&w);
        let d = w.draft.create_drawing(&dft, project, NewDrawing::default()).unwrap();
        assert_eq!((d.name.as_str(), d.revision, d.can_edit), ("New drawing", 1, true));
        let d = save(&w, &dft, &d, frame()).unwrap();
        assert_eq!(d.drawing, frame());
        let l = w.draft.list_drawings(&dft, project).unwrap();
        assert_eq!((l.len(), l[0].pieces, l[0].revision), (1, 2, 2));

        // What the beam is on is a relationship, not a field.
        let nodes = w.graph.list(spaces::PULL_PIECE).unwrap();
        for (n, bytes) in &nodes {
            assert!(crate::server::store::raw(bytes).unwrap().get("on").is_none());
            assert_eq!(w.graph.version(n).unwrap(), 1);
        }
        let on = |n| w.graph.edges_at(n, Some(crate::kinds::ON_FACE)).unwrap();
        assert_eq!(on(&nodes[0].0), on(&nodes[1].0));
        assert_eq!(on(&nodes[0].0)[0].attr("face"), Some("end"));

        // A longer column writes the column alone.
        let mut longer = d.drawing.clone();
        longer.pieces[0].pull = Length::feet(12);
        let d = save(&w, &dft, &d, longer.clone()).unwrap();
        assert_eq!(d.drawing, longer);
        let mut v: Vec<u64> = nodes.iter().map(|(n, _)| w.graph.version(n).unwrap()).collect();
        v.sort();
        assert_eq!(v, [1, 2]);
        // Saving the same again is not a change.
        assert_eq!(save(&w, &dft, &d, longer).unwrap().revision, d.revision);
    }

    #[test]
    fn pieces_move_to_other_faces_and_leave_nothing_behind() {
        let w = world();
        let (_, dft, project) = job(&w);
        let d = w.draft.create_drawing(&dft, project, NewDrawing::default()).unwrap();
        let mut three = frame();
        three.add(piece("L4x4x1/4", 1, Some(On { piece: 2, face: FaceId::Side(3) })));
        let d = save(&w, &dft, &d, three.clone()).unwrap();
        assert_eq!(d.drawing, three);
        // The angle moves to the column as the beam goes.
        three.pieces.remove(1);
        three.pieces[1].on = Some(On { piece: 1, face: FaceId::Side(0) });
        let d = save(&w, &dft, &d, three.clone()).unwrap();
        assert_eq!(d.drawing, three);
        // Both go at once.
        let d = save(&w, &dft, &d, Drawing::default()).unwrap();
        assert!(d.drawing.pieces.is_empty());
        assert!(w.graph.list(spaces::PULL_PIECE).unwrap().is_empty());

        let d = save(&w, &dft, &d, frame()).unwrap();
        w.draft.delete_drawing(&dft, d.id).unwrap();
        assert!(w.graph.list(spaces::PULL_PIECE).unwrap().is_empty());
        assert!(w.draft.list_drawings(&dft, project).unwrap().is_empty());
        assert!(matches!(w.draft.get_drawing(&dft, d.id), Err(SesError::NotFound(_))));
    }

    /// ADR 0137: why a piece is where it is belongs to the edge to its face.
    #[test]
    fn what_keeps_a_piece_is_on_the_edge_to_its_face() {
        use ses_draw::Keep;
        let w = world();
        let (_, dft, project) = job(&w);
        let d = w.draft.create_drawing(&dft, project, NewDrawing::default()).unwrap();
        let mut kept = frame();
        kept.pieces[1].kept = [Some(Keep::Share { n: 1, of: 2 }), Some(Keep::Offset { high: true, by: Length::inches(1) })];
        let d = save(&w, &dft, &d, kept.clone()).unwrap();
        assert_eq!(d.drawing, kept);
        let nodes = w.graph.list(spaces::PULL_PIECE).unwrap();
        for (_, bytes) in &nodes {
            assert!(crate::server::store::raw(bytes).unwrap().get("kept").is_none());
        }
        let edge = || w.graph.edges_at(&nodes[0].0, Some(crate::kinds::ON_FACE)).unwrap();
        assert_eq!(edge().len(), 1);
        assert_eq!((edge()[0].attr("across"), edge()[0].attr("along")), (Some("1/2"), Some("high 16256")));
        // Let go one way: the edge says so, and there is still one.
        kept.pieces[1].kept[1] = None;
        let d = save(&w, &dft, &d, kept.clone()).unwrap();
        assert_eq!(d.drawing, kept);
        assert_eq!((edge().len(), edge()[0].attr("along")), (1, None));
        // A share there is no snap for is refused.
        kept.pieces[1].kept[0] = Some(Keep::Share { n: 1, of: 0 });
        assert!(matches!(save(&w, &dft, &d, kept), Err(SesError::Invalid(_))));
    }

    /// ADR 0140: what an end runs up to is an edge to that face.
    #[test]
    fn an_end_that_runs_up_to_a_piece_is_an_edge() {
        let w = world();
        let (_, dft, project) = job(&w);
        let d = w.draft.create_drawing(&dft, project, NewDrawing::default()).unwrap();
        let mut two = frame();
        let col = two.add(Piece { at: [Length::feet(10), Length::ZERO], ..piece("W10x22", 9, None) });
        two.pieces[2].upto = Some(On { piece: 2, face: FaceId::Side(0) });
        let d = save(&w, &dft, &d, two.clone()).unwrap();
        assert_eq!(d.drawing, two);
        let ends = || -> usize {
            let nodes = w.graph.list(spaces::PULL_PIECE).unwrap();
            nodes.iter().map(|(n, _)| w.graph.edges_at(n, Some(crate::kinds::UP_TO)).unwrap().len()).sum()
        };
        assert_eq!(ends(), 2, "one edge, seen from both of its ends");
        // The beam goes and the column stays.
        two.remove(2);
        let d = save(&w, &dft, &d, two.clone()).unwrap();
        assert_eq!((d.drawing.get(col).unwrap().upto, ends()), (None, 0));
        // Nothing is placed by itself.
        two.pieces[0].upto = Some(On { piece: 1, face: FaceId::End });
        assert!(matches!(save(&w, &dft, &d, two), Err(SesError::Invalid(_))));
    }

    /// ADR 0140: lining up is an edge to the other piece, and a row is one
    /// edge with all of its pieces.
    #[test]
    fn lines_and_rows_are_edges_of_the_graph() {
        use ses_draw::{Common, Keep, Part, Set};
        let w = world();
        let (_, dft, project) = job(&w);
        let d = w.draft.create_drawing(&dft, project, NewDrawing::default()).unwrap();
        let mut row = Drawing::default();
        for x in 0..5 {
            row.add(Piece { at: [Length::feet(x * 3), Length::ZERO], ..piece("W10x22", 9, None) });
        }
        let line = |piece| Some(Keep::With { piece, its: Part::Mid, mine: Part::Mid, by: Length::ZERO });
        row.pieces[4].kept = [None, line(1)];
        row.pieces[4].pins[0] = true;
        assert!(row.space_evenly(vec![1, 2, 3, 4, 5]));
        assert!(row.same_length(2, 1));
        row.sets.sort();
        let d = save(&w, &dft, &d, row.clone()).unwrap();
        assert_eq!(d.drawing, row);
        assert_eq!(save(&w, &dft, &d, row.clone()).unwrap().revision, d.revision, "the same again is no change");
        let count = |kind| -> usize {
            let nodes = w.graph.list(spaces::PULL_PIECE).unwrap();
            nodes.iter().map(|(n, _)| w.graph.edges_at(n, Some(kind)).unwrap().len()).sum()
        };
        assert_eq!((count(crate::kinds::EVENLY_SPACED), count(crate::kinds::LINES_UP), count(crate::kinds::SAME_LENGTH)), (5, 2, 2));
        // The last is taken out: the row is one shorter.
        row.remove(5);
        let d = save(&w, &dft, &d, row.clone()).unwrap();
        assert_eq!(d.drawing, row);
        assert_eq!(d.drawing.sets[0], Set { kind: Common::Even, members: vec![1, 2, 3, 4] });
        assert_eq!((count(crate::kinds::EVENLY_SPACED), count(crate::kinds::LINES_UP)), (4, 0));
        // A row of a piece that is not there is refused.
        row.sets[0].members.push(9);
        assert!(matches!(save(&w, &dft, &d, row), Err(SesError::Invalid(_))));
        w.draft.delete_drawing(&dft, d.id).unwrap();
    }

    /// ADR 0134: one detail and a small node for each place, and the graph
    /// answers what a column holds up and where a detail is used.
    #[test]
    fn a_joint_is_stored_as_what_it_joins_and_its_detail() {
        let w = world();
        let (_, dft, project) = job(&w);
        let d = w.draft.create_drawing(&dft, project, NewDrawing::default()).unwrap();
        let mut two = Drawing::default();
        for x in [0, 10] {
            two.add(Piece { at: [Length::feet(x), Length::ZERO], ..piece("W10x22", 9, None) });
        }
        two.add(Piece { at: [Length::feet(-1), Length::ZERO], ..piece("W12x26", 12, Some(On { piece: 1, face: FaceId::End })) });
        let d = save(&w, &dft, &d, two.clone()).unwrap();

        let mut joined = d.drawing.clone();
        assert_eq!(joined.join(0), 2);
        let d = save(&w, &dft, &d, joined.clone()).unwrap();
        assert_eq!(d.drawing, joined.tidy());
        let detail = w.graph.list(spaces::PULL_DETAIL).unwrap()[0].0;
        let uses = |n| w.graph.edges_at(n, Some(crate::kinds::MADE_TO)).unwrap().len();
        assert_eq!(uses(&detail), 2);
        for (n, bytes) in w.graph.list(spaces::PULL_PIECE).unwrap() {
            let raw = crate::server::store::raw(&bytes).unwrap();
            assert!(raw.get("over").is_none() && raw.get("on").is_none(), "{raw} {n}");
        }

        // Its places move to a new version; the old one goes.
        let mut next = d.drawing.clone();
        let thicker = ses_draw::Detail { thick: Length::inches(1), ..next.details[0].clone() };
        next.edit(ses_draw::Edit::Change(thicker)).unwrap();
        let d = save(&w, &dft, &d, next.clone()).unwrap();
        assert_eq!((d.drawing.details.len(), uses(&detail)), (2, 2));
        next = d.drawing.clone();
        next.edit(ses_draw::Edit::Renew(2)).unwrap();
        let d = save(&w, &dft, &d, next.clone()).unwrap();
        assert_eq!(d.drawing, next.tidy());
        assert_eq!(w.graph.list(spaces::PULL_DETAIL).unwrap().len(), 1);

        // Without its joints the beam is on the column again.
        next = d.drawing.clone();
        next.remove(4);
        next.remove(5);
        let d = save(&w, &dft, &d, next).unwrap();
        assert_eq!(d.drawing.pieces, two.pieces);
        w.draft.delete_drawing(&dft, d.id).unwrap();
        assert!(w.graph.list(spaces::PULL_DETAIL).unwrap().is_empty());
        assert!(w.graph.list(spaces::PULL_PIECE).unwrap().is_empty());
    }

    #[test]
    fn stale_saves_strangers_and_nonsense_are_refused() {
        let w = world();
        let (_, dft, project) = job(&w);
        let d = w.draft.create_drawing(&dft, project, NewDrawing { name: " Canopy ".into() }).unwrap();
        assert_eq!(d.name, "Canopy");
        save(&w, &dft, &d, frame()).unwrap();
        assert!(matches!(save(&w, &dft, &d, Drawing::default()), Err(SesError::Conflict(_))));
        let other = person(&w, "Olga", &[Role::Drafter]);
        assert!(matches!(w.draft.get_drawing(&other, d.id), Err(SesError::Forbidden(_))));
        let d = w.draft.get_drawing(&dft, d.id).unwrap();
        let mut bad = d.drawing.clone();
        bad.pieces.remove(0);
        assert!(matches!(save(&w, &dft, &d, bad), Err(SesError::Invalid(_))));
    }

    /// The model has one drawing of its own, and a piece on a wall is tied
    /// to that wall in the graph.
    #[test]
    fn the_model_is_drawn_in_and_pieces_stand_on_its_walls() {
        use ses_view::lvec::LVec3;
        let w = world();
        let (_, dft, project) = job(&w);
        ses_system::import_seeds(&*w.graph).unwrap();
        ses_system_store::protos::seed(&*w.graph).unwrap();
        let d = w.draft.model_drawing(&dft, project).unwrap();
        assert_eq!(w.draft.model_drawing(&dft, project).unwrap().id, d.id);
        assert!(w.draft.list_drawings(&dft, project).unwrap().is_empty());

        let m = w.draft.drawn_model(&dft, project).unwrap();
        let m = w
            .draft
            .draw(
                &dft,
                project,
                DrawRequest {
                    revision: m.revision,
                    proto: "generic/wall".into(),
                    on: String::new(),
                    outline: false,
                    points: vec![[0.0, 0.0], [240.0, 0.0]],
                    plane: Some(ses_view::DrawPlane { zero: LVec3::ZERO, u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] }),
                },
            )
            .unwrap();
        let wall = m.things[0].id.clone();
        let scene = w.draft.drawn_scene(&dft, project).unwrap();
        assert!(scene.nodes.iter().any(|n| n.key == wall), "the window names it as the model does");

        let mut on = Drawing::default();
        let box_ = |k: &str| Piece::of_thing(k, LVec3::ZERO, LVec3::new(Length::feet(20), Length::inches(6), Length::feet(9)));
        let t = on.add(box_(&wall));
        on.add(piece("W10x22", 9, Some(On { piece: t, face: FaceId::End })));
        // One the model does not have is kept, but tied to nothing.
        let far = on.add(box_("20.31e47f0a4c8cb0dc49757e39c772e4d4"));
        on.add(piece("W10x22", 9, Some(On { piece: far, face: FaceId::End })));
        let d = save(&w, &dft, &d, on.clone()).unwrap();
        assert_eq!(d.drawing, on);
        let node: NodeRef = wall.parse().unwrap();
        let ties = || w.graph.edges_at(&node, Some(crate::kinds::STANDS_FOR)).unwrap().len();
        assert_eq!(ties(), 1);

        // The wall goes; the piece stays where it was, and undo ties it again.
        let m = w.draft.drawn_model(&dft, project).unwrap();
        w.draft.delete_thing(&dft, project, &wall, m.revision).unwrap();
        assert_eq!(ties(), 0);
        assert_eq!(w.draft.get_drawing(&dft, d.id).unwrap().drawing, on);
        w.draft.undo(&dft, project).unwrap();
        assert_eq!(ties(), 1);
    }

    /// The save path merges JSON field by field, so pieces go by id.
    #[test]
    fn a_drawing_goes_over_the_wire_by_piece() {
        let body = SaveDrawing { revision: 1, name: "a".into(), drawing: frame() };
        let mut v = serde_json::to_value(&body).unwrap();
        assert!(v["drawing"]["1"].is_object());
        assert_eq!(serde_json::from_value::<SaveDrawing>(v.clone()).unwrap(), body);
        v["drawing"]["2"] = serde_json::Value::Null;
        assert_eq!(serde_json::from_value::<SaveDrawing>(v).unwrap().drawing.pieces.len(), 1);
        let mut d = frame();
        assert_eq!(d.join(0), 1);
        let body = SaveDrawing { revision: 1, name: "a".into(), drawing: d.tidy() };
        let v = serde_json::to_value(&body).unwrap();
        assert!(v["drawing"]["d1"].is_object() && v["drawing"]["3"].is_object());
        assert_eq!(serde_json::from_value::<SaveDrawing>(v).unwrap(), body);
        // Rows and kept views go along, each under its own name.
        for x in [20, 23, 26] {
            d.add(Piece { at: [Length::feet(x), Length::ZERO], ..piece("W10x22", 9, None) });
        }
        assert!(d.space_evenly(vec![4, 5, 6]) && d.same_length(5, 4));
        d.add_view(view(Holds::Detail(1)));
        let body = SaveDrawing { revision: 1, name: "a".into(), drawing: d.tidy() };
        let v = serde_json::to_value(&body).unwrap();
        assert!(v["drawing"]["even4"].is_object() && v["drawing"]["same4"].is_object() && v["drawing"]["v1"].is_object());
        assert_eq!(serde_json::from_value::<SaveDrawing>(v).unwrap(), body);
    }

    fn view(to: Holds) -> View {
        let ft = |x: [i64; 3]| x.map(Length::feet);
        View { id: 0, name: "Joint".into(), to, eye: ft([3, -5, -1]), aim: ft([0, 0, 0]), head: ft([3, -5, 5]), lens: Lens::Angle(30_000_000) }
    }

    /// ADR 0145: a camera is a node, and an edge says what it is held to.
    #[test]
    fn a_kept_view_is_a_node_held_by_an_edge() {
        let w = world();
        let (_, dft, project) = job(&w);
        let d = w.draft.create_drawing(&dft, project, NewDrawing::default()).unwrap();
        let mut two = frame();
        assert_eq!(two.join(0), 1);
        two.add_view(view(Holds::Face(On { piece: 3, face: FaceId::End })));
        two.add_view(view(Holds::Ground));
        let two = two.tidy();
        let d = save(&w, &dft, &d, two.clone()).unwrap();
        assert_eq!(d.drawing.tidy(), two);
        assert_eq!(save(&w, &dft, &d, two.clone()).unwrap().revision, d.revision, "the same again is no change");
        let ends = || -> Vec<(u16, Option<String>)> {
            let nodes = w.graph.list(spaces::PULL_VIEW).unwrap();
            let at = nodes.iter().flat_map(|(n, _)| w.graph.edges_at(n, Some(crate::kinds::LOOKS_AT)).unwrap());
            at.map(|e| (e.role("at").unwrap().space, e.attr("face").map(String::from))).collect()
        };
        assert_eq!(ends(), [(spaces::PULL_PIECE.id, Some("end".into()))]);
        // Now of every place of the detail.
        let mut all = two.clone();
        all.view_everywhere(1).unwrap();
        let d = save(&w, &dft, &d, all.clone()).unwrap();
        assert_eq!(d.drawing.tidy(), all);
        assert_eq!(ends(), [(spaces::PULL_DETAIL.id, None)]);
        // One goes, and one held to nothing there is refused.
        all.drop_view(2).unwrap();
        let d = save(&w, &dft, &d, all.clone()).unwrap();
        assert_eq!((d.drawing.views.len(), w.graph.list(spaces::PULL_VIEW).unwrap().len()), (1, 1));
        all.views[0].to = Holds::Detail(7);
        assert!(matches!(save(&w, &dft, &d, all), Err(SesError::Invalid(_))));
        w.draft.delete_drawing(&dft, d.id).unwrap();
        assert!(w.graph.list(spaces::PULL_VIEW).unwrap().is_empty());
    }

    fn has<'a>(d: &'a DrawnDto, id: &str) -> &'a DrawnThingDto {
        d.things.iter().find(|t| t.id == id).unwrap()
    }

    /// ADR 0188: things, pieces and assemblies are put in systems and
    /// assemblies the same way, to any depth, and undo takes it back.
    #[test]
    fn pieces_and_assemblies_join_like_drawn_things() {
        use ses_ports::{SystemFunction, SystemSource};
        let w = world();
        let (_, dft, project) = job(&w);
        ses_system::import_seeds(&*w.graph).unwrap();
        ses_system_store::protos::seed(&*w.graph).unwrap();
        let strings = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        // Pieces alone, before anything is drawn from the library.
        let model = w.draft.model_drawing(&dft, project).unwrap();
        let model = save(&w, &dft, &model, frame()).unwrap();
        let mut d = w.draft.drawn_model(&dft, project).unwrap();
        assert_eq!((d.words.member.as_str(), d.words.assembly.as_str()), ("Members", "Assemblies"));
        assert_eq!(d.systems.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Bearing", "Lateral"]);
        let (low, high) = (d.pieces.iter().find(|x| x.on.is_none()).unwrap().id.clone(), d.pieces.iter().find(|x| x.on.is_some()).unwrap().clone());
        let bearing = SystemFunction::bearing();
        d = w.draft.set_system(&dft, project, SetSystemRequest { revision: d.revision, things: vec![low.clone()], function: bearing.clone(), on: true }).unwrap();
        assert_eq!(d.pieces.iter().find(|x| x.id == low).unwrap().systems, [bearing.clone()]);

        // A wall, an assembly of it and a piece, and one inside that.
        for (name, el) in [("Level 1", 0.0)] {
            d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: name.into(), elevation_in: el }).unwrap();
        }
        let l1 = d.levels[0].id.clone();
        d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: l1, outline: false, points: vec![[0.0, 0.0], [288.0, 0.0]], plane: None }).unwrap();
        let wall = d.things.iter().find(|t| t.kind == "wall").unwrap().id.clone();
        assert_eq!(has(&d, &wall).kind_name, "Wall");
        let steps = d.undo;
        let make = |rev, name: &str, things: Vec<String>| w.draft.new_assembly(&dft, project, NewDrawnAssembly { revision: rev, name: name.into(), things });
        d = make(d.revision, "Porch", vec![wall.clone(), low.clone(), high.id.clone()]).unwrap();
        let porch = d.assemblies[0].id.clone();
        d = make(d.revision, "Frame", vec![low.clone(), high.id.clone()]).unwrap();
        let frame_id = d.assemblies.iter().find(|a| a.name == "Frame").unwrap().id.clone();
        d = make(d.revision, "Base", vec![low.clone()]).unwrap();
        let base = d.assemblies.iter().find(|a| a.name == "Base").unwrap().clone();
        assert_eq!(base.part_of.as_deref(), Some(frame_id.as_str()), "made from what is in it, so inside it");
        assert_eq!(d.assemblies.iter().find(|a| a.id == frame_id).unwrap().part_of.as_deref(), Some(porch.as_str()));
        assert_eq!(has(&d, &wall).part_of.as_deref(), Some(porch.as_str()));
        assert_eq!(d.undo, steps + 3);
        let into = |rev, things: Vec<String>, into: Option<&str>| w.draft.move_into_assembly(&dft, project, MoveIntoAssembly { revision: rev, things, into: into.map(String::from) });
        assert!(matches!(into(d.revision, vec![porch.clone()], Some(&base.id)), Err(SesError::Invalid(_))), "never inside itself");

        // A system of their own, by the outer assembly: all that is in it.
        d = w.draft.new_system(&dft, project, NewSystem { revision: d.revision, name: "Porch lateral".into(), like: SystemFunction::lateral(), things: vec![porch.clone()], takes_alike: false }).unwrap();
        let own = d.systems[2].clone();
        assert!(own.named() && own.about.starts_with("Works as lateral"));
        assert_eq!(has(&d, &wall).systems, [own.id.clone()]);
        assert!(d.pieces.iter().filter(|x| [&low, &high.id].contains(&&x.id)).all(|x| x.systems.contains(&own.id)));
        let node: NodeRef = wall.parse().unwrap();
        assert_eq!(w.draft.works_as(project, node).unwrap(), [SystemFunction::lateral()].into());
        let seen = super::super::DrawnSystems::new(w.graph.clone()).systems(project).unwrap();
        assert_eq!((seen.len(), seen[2].like.id(), seen[2].things.len()), (3, "lateral", 3));
        assert!(w.draft.new_system(&dft, project, NewSystem { revision: d.revision, name: "bearing".into(), like: bearing.clone(), things: vec![], takes_alike: false }).is_err(), "one of each name");

        // Undo all four and redo them.
        for _ in 0..4 {
            d = w.draft.undo(&dft, project).unwrap();
        }
        assert_eq!((d.assemblies.len(), d.systems.len(), has(&d, &wall).systems.len()), (0, 2, 0));
        assert_eq!(d.pieces.iter().find(|x| x.id == low).unwrap().systems, [bearing.clone()], "from before those steps");
        for _ in 0..4 {
            d = w.draft.redo(&dft, project).unwrap();
        }
        assert_eq!((d.assemblies.len(), d.systems.len()), (3, 3));
        assert_eq!(has(&d, &wall).systems, [own.id.clone()]);
        assert_eq!(d.pieces.iter().find(|x| x.id == low).unwrap().part_of.as_deref(), Some(base.id.as_str()));

        // The wall is deleted and comes back in both.
        w.draft.delete_thing(&dft, project, &wall, d.revision).unwrap();
        d = w.draft.undo(&dft, project).unwrap();
        assert_eq!((has(&d, &wall).part_of.as_deref(), has(&d, &wall).systems.len()), (Some(porch.as_str()), 1));

        // So does a piece the window deletes and saves again.
        let whole = model.drawing.clone();
        let model = save(&w, &dft, &model, Drawing::default()).unwrap();
        assert!(w.draft.drawn_model(&dft, project).unwrap().pieces.is_empty());
        save(&w, &dft, &model, whole).unwrap();
        d = w.draft.drawn_model(&dft, project).unwrap();
        let back = d.pieces.iter().find(|x| x.id == low).unwrap();
        assert_eq!((back.systems.len(), back.part_of.as_deref()), (2, Some(base.id.as_str())));

        // An undo of an older step still knows it.
        d = w.draft.undo(&dft, project).unwrap();
        assert_eq!((d.systems.len(), d.pieces.iter().find(|x| x.id == low).unwrap().part_of.as_deref()), (2, Some(base.id.as_str())));
        d = w.draft.redo(&dft, project).unwrap();
        assert_eq!(d.pieces.iter().find(|x| x.id == low).unwrap().systems.len(), 2);

        // Follow: what sits on the low piece comes first.
        let f = w.draft.follow_system(&dft, project, &bearing).unwrap();
        let at = |id: &str| f.steps.iter().position(|s| s.iter().any(|t| t.id == id)).unwrap();
        assert!(at(&high.id) < at(&low));

        // Deleting an assembly takes the drawn things in it along, and one
        // undo brings all of it back.
        let (n, undo) = (d.assemblies.len(), d.undo);
        d = w.draft.delete_drawn(&dft, project, DeleteDrawn { revision: d.revision, things: vec![porch.clone()] }).unwrap();
        assert!(d.assemblies.is_empty() && d.things.iter().all(|t| t.id != wall));
        assert_eq!((d.undo, d.pieces.len()), (undo + 1, 2), "pieces go in their own drawing");
        d = w.draft.undo(&dft, project).unwrap();
        assert_eq!((d.assemblies.len(), has(&d, &wall).part_of.as_deref()), (n, Some(porch.as_str())));
        assert_eq!(d.pieces.iter().find(|x| x.id == low).unwrap().part_of.as_deref(), Some(base.id.as_str()));

        // Taking the middle assembly away leaves its things in the outer.
        let change = |rev, id: &str, name: Option<&str>| w.draft.change_named(&dft, project, id.parse().unwrap(), ChangeNamed { revision: rev, name: name.map(String::from) });
        d = change(d.revision, &frame_id, None).unwrap();
        assert_eq!(d.assemblies.iter().find(|a| a.id == base.id).unwrap().part_of.as_deref(), Some(porch.as_str()));
        d = change(d.revision, own.id.id(), Some("Porch wind")).unwrap();
        assert_eq!(d.systems[2].name, "Porch wind");
        d = change(d.revision, own.id.id(), None).unwrap();
        assert!(d.systems.len() == 2 && has(&d, &wall).systems.is_empty());
        assert!(change(d.revision, &wall, None).is_err(), "a wall is not one of these");
        d = into(d.revision, strings(&[&wall]), None).unwrap();
        assert_eq!(has(&d, &wall).part_of, None);
        w.draft.undo(&dft, project).unwrap();
    }

    /// The base is right when a machine's systems need data files only.
    #[test]
    fn a_made_up_machine_is_drawn_joined_and_followed_from_data() {
        use ses_system::{Constraint, Level, Meaning, Thing, ThingId};
        ses_system::declare("rel.spins  Spins | Spun by").unwrap();
        let mut w = world();
        let systems = ses_system::parse_systems("words\n  member Parts\n  assembly Modules\nsystem torque\n  name Torque path\n  about Turns the load\n  through all\n  passes rel.spins own>to\n").unwrap();
        w.draft = w.draft.with_systems(systems);
        let (_, dft, project) = job(&w);
        let d = w.draft.add_level(&dft, project, NewLevel { revision: 0, name: "Base".into(), elevation_in: 0.0 }).unwrap();
        let store = ses_system_store::Store::trusted(w.graph.as_ref());
        let saved = store.load(&dft, project).unwrap();
        let mut model = saved.model.clone();
        for (id, to) in [("disk", Some("shaft")), ("shaft", Some("generator")), ("generator", None)] {
            let mut t = Thing::new(id, "thing", Level::Element);
            t.name = id.into();
            t.parent = Some(ThingId::new(d.model.clone().unwrap()));
            t.rels = to.map(|to| Constraint { meaning: Meaning::from_id("rel.spins").unwrap(), own_face: String::new(), to: to.into(), face: String::new(), offset: ses_units::Length::ZERO, locked: false, said: Default::default() }).into_iter().collect();
            model.things.push(t);
        }
        store.save(&dft, project, saved.revision, saved.root.as_ref(), &model, &saved.flows).unwrap();
        let d = w.draft.drawn_model(&dft, project).unwrap();
        assert_eq!((d.words.member.as_str(), d.words.assembly.as_str()), ("Parts", "Modules"));
        let shaft = d.things.iter().find(|t| t.name == "shaft").unwrap();
        let words: Vec<_> = shaft.links.iter().map(|l| (l.word.as_str(), l.to_name.as_str())).collect();
        assert_eq!(words, [("Spins", "generator"), ("Spun by", "disk")]);
        let torque = ses_ports::SystemFunction::new("torque");
        let d = w.draft.set_system(&dft, project, SetSystemRequest { revision: d.revision, things: vec![shaft.id.clone()], function: torque.clone(), on: true }).unwrap();
        assert_eq!(d.things.iter().find(|t| t.name == "shaft").unwrap().systems, [torque.clone()]);
        let f = w.draft.follow_system(&dft, project, &torque).unwrap();
        assert_eq!(f.steps.iter().map(|s| s[0].name.as_str()).collect::<Vec<_>>(), ["disk", "shaft", "generator"]);
        assert_eq!(f.steps.iter().map(|s| s[0].inside).collect::<Vec<_>>(), [false, true, false]);
    }
}

/// ADR 0135: holdowns and straps picked from the maker's table: joined,
/// rated where they are, drawn on the wall, changed for one place and for
/// all, and said to be wrong where they do not fit.
#[test]
fn holdowns_and_straps_come_from_the_makers_table() {
    use crate::dto::{HardwareDto, ProtoEditRequest};
    use ses_system::bigraph::Edit;
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    for (name, el) in [("Base", -24.0), ("One", 0.0), ("Floor low", 12.59375), ("Top", 109.125), ("Two", 121.71875)] {
        d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: name.into(), elevation_in: el }).unwrap();
    }
    let levels = d.levels.clone();
    let mut draw = |proto: &str, level: &str, points: Vec<[f64; 2]>| {
        let on = levels.iter().find(|l| l.name == level).unwrap().id.clone();
        d = w
            .draft
            .draw(&dft, project, DrawRequest { revision: d.revision, proto: proto.into(), on, outline: points.len() > 2, points, plane: None })
            .unwrap_or_else(|e| panic!("{proto}: {e:?}"));
    };
    // Two stories on a stem wall whose outside face lines up with theirs.
    draw("footing/stem-8", "Base", vec![[0.0, 0.0], [144.0, 0.0]]);
    draw("wall/wood-2x6-16", "One", vec![[0.0, 0.0], [144.0, 0.0]]);
    draw("floor/wood-diaphragm", "Top", vec![[0.0, 0.0], [144.0, 0.0], [144.0, 96.0], [0.0, 96.0]]);
    draw("wall/wood-2x6-16", "Two", vec![[0.0, 0.0], [144.0, 0.0]]);
    // A wall on a floor on a stem wall.
    draw("footing/stem-8", "Base", vec![[400.0, 0.0], [544.0, 0.0]]);
    draw("floor/wood-diaphragm", "One", vec![[400.0, 0.0], [544.0, 0.0], [544.0, 96.0], [400.0, 96.0]]);
    draw("wall/wood-2x6-16", "Floor low", vec![[400.0, 0.0], [544.0, 0.0]]);
    assert!(d.hardware.is_empty());

    let mut join = |detail: &str, right: bool| -> HardwareDto {
        let j = d
            .junctions
            .iter()
            .find(|j| j.connected.is_none() && (j.at_in[0] > 300.0) == right && j.details.iter().any(|o| o.proto == detail))
            .unwrap_or_else(|| panic!("{detail} fits nowhere"))
            .clone();
        let had: Vec<String> = d.hardware.iter().map(|h| h.connection.clone()).collect();
        d = w
            .draft
            .connect(&dft, project, ConnectRequest { revision: d.revision, detail: detail.into(), a: j.a, a_port: j.a_port, b: j.b, b_port: j.b_port })
            .unwrap();
        d.hardware.iter().find(|h| !had.contains(&h.connection)).unwrap().clone()
    };
    let cast = join("connection/wall-on-footing-straps", false);
    assert_eq!((cast.wrong.len(), cast.holds_lb, cast.product.as_str()), (0, Some(3500.0), "STHD14"), "{cast:?}");
    let floor = join("connection/wall-on-floor-straps", false);
    assert_eq!((floor.wrong.len(), floor.holds_lb), (0, Some(4225.0)), "{floor:?}");
    assert!((floor.clear_in.unwrap() - 17.09375).abs() < 0.01);
    let rim = join("connection/wall-on-floor-rim-straps", true);
    assert_eq!((rim.wrong.len(), rim.holds_lb), (0, Some(3500.0)), "{rim:?}");

    // Drawn on the wall, as the detail's own steel.
    let scene = w.draft.drawn_scene(&dft, project).unwrap();
    let node = |k: &str| scene.nodes.iter().find(|n| n.key == k).unwrap();
    assert_eq!((node(&floor.connection).pieces.len(), node(&floor.connection).tone), (2, ses_view::scene::Tone::Steel));
    assert!(scene.nodes.iter().any(|n| n.key == format!("{}/posts", floor.connection)));

    // The floor runs back from the walls, so the straps are on their fronts.
    assert!(node(&floor.connection).pieces.iter().all(|p| p.at.pos.y.quanta() < 0));

    // This place takes its own strap; the uplift asked of it is too much.
    let set = |id: &str, name: &str, text: &str| {
        let now = w.draft.drawn_model(&dft, project).unwrap().revision;
        w.draft
            .set_thing_values(&dft, project, id, SetValuesRequest { revision: now, set: vec![(name.into(), Some(text.into()))] })
            .unwrap()
    };
    let of = |d: &DrawnDto, id: &str| d.hardware.iter().find(|h| h.connection == id).unwrap().clone();
    let d2 = set(&floor.connection, "floor_strap", "CS16");
    let h = of(&d2, &floor.connection);
    assert_eq!((h.own, h.holds_lb), (true, Some(1705.0)));
    let d2 = set(&floor.connection, "uplift", "2000 lb");
    let h = of(&d2, &floor.connection);
    assert!(h.wrong[0].contains("2000 lb is asked"), "{h:?}");
    let d2 = set(&floor.connection, "floor_strap", "MSTC28");
    assert_eq!(of(&d2, &floor.connection).holds_lb, Some(1150.0));
    let d2 = set(&floor.connection, "floor_strap", "XYZ99");
    assert!(of(&d2, &floor.connection).wrong[0].contains("not in the maker's table"));

    // The detail changed: every place that has not its own follows.
    w.draft
        .edit_proto(
            &dft,
            project,
            ProtoEditRequest {
                proto: "connection/wall-on-footing-straps".into(),
                edit: Edit::SetValue { name: "cast_strap".into(), text: "STHD10".into() },
            },
        )
        .unwrap();
    let d3 = w.draft.drawn_model(&dft, project).unwrap();
    assert_eq!((of(&d3, &cast.connection).holds_lb, of(&d3, &cast.connection).own), (Some(2175.0), false));
    // No engine flags the maker's product as a member it cannot draw.
    assert!(d3.things.iter().filter(|t| t.kind.starts_with("connection")).all(|t| t.flags.iter().all(|f| !f.contains("HDU"))));
}

#[test]
fn a_wall_is_in_the_bearing_and_the_lateral_system_and_its_record_does_not_change() {
    use ses_ports::{SystemFunction, SystemSource};
    let (bearing, lateral) = (SystemFunction::bearing(), SystemFunction::lateral());
    let w = world();
    let (_eng, dft, project) = job(&w);
    let outsider = person(&w, "Olga", &[Role::Drafter]);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let systems = super::DrawnSystems::new(w.graph.clone());
    let inside = |f: &SystemFunction| -> Vec<String> {
        systems.systems(project).unwrap().into_iter().find(|s| s.function == *f).unwrap().things.into_iter().map(|t| t.thing.to_string()).collect()
    };
    assert!(inside(&bearing).is_empty() && inside(&lateral).is_empty(), "both are there before anything is drawn");

    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    for (name, el) in [("Level 1", 0.0), ("Level 2", 109.125)] {
        d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: name.into(), elevation_in: el }).unwrap();
    }
    let (l1, l2) = (d.levels[0].id.clone(), d.levels[1].id.clone());
    for y in [0.0, 192.0] {
        d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: l1.clone(), outline: false, points: vec![[0.0, y], [288.0, y]], plane: None }).unwrap();
    }
    d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "floor/wood-diaphragm".into(), on: l2, outline: true, points: vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0], [0.0, 192.0]], plane: None }).unwrap();
    let j = d.junctions.iter().find(|j| j.details.iter().any(|x| x.proto == "connection/floor-to-wall-top")).unwrap().clone();
    d = w.draft.connect(&dft, project, ConnectRequest { revision: d.revision, detail: "connection/floor-to-wall-top".into(), a: j.a.clone(), a_port: j.a_port.clone(), b: j.b.clone(), b_port: j.b_port.clone() }).unwrap();
    let conn = d.junctions.iter().find_map(|x| x.connected.clone()).unwrap().id;
    let walls: Vec<String> = d.things.iter().filter(|t| t.kind == "wall").map(|t| t.id.clone()).collect();
    let floor = d.things.iter().find(|t| t.kind.starts_with("floor")).unwrap().id.clone();
    let node: NodeRef = walls[0].parse().unwrap();
    let said = |d: &DrawnDto, id: &str| d.things.iter().find(|t| t.id == id).unwrap().systems.clone();
    let set = |revision, things: &[&String], function: &SystemFunction, on| {
        w.draft.set_system(&dft, project, SetSystemRequest { revision, things: things.iter().map(|s| s.to_string()).collect(), function: function.clone(), on })
    };

    // Two walls and the floor at once, one step to undo; then one wall in both.
    let (version, undo, before) = (w.graph.version(&node).unwrap(), d.undo, d.revision);
    d = set(d.revision, &[&walls[0], &walls[1], &floor], &lateral, true).unwrap();
    assert_eq!(d.undo, undo + 1);
    d = set(d.revision, &[&walls[0]], &bearing, true).unwrap();
    assert_eq!(said(&d, &walls[0]), [bearing.clone(), lateral.clone()]);
    assert_eq!(said(&d, &walls[1]), [lateral.clone()]);
    assert_eq!((inside(&bearing).len(), inside(&lateral).len()), (1, 3));
    assert_eq!(w.graph.version(&node).unwrap(), version, "the wall's record is untouched, so its checks stay good");

    // Again is not a second link, and not a new revision.
    let again = set(d.revision, &[&walls[0]], &bearing, true).unwrap();
    assert_eq!((again.revision, inside(&bearing).len()), (d.revision, 1));

    // Refused: an old revision, a connection, someone not on the project.
    assert!(matches!(set(before, &[&walls[1]], &bearing, true), Err(SesError::Conflict(_))));
    assert!(matches!(set(d.revision, &[&conn], &lateral, true), Err(SesError::Invalid(_))));
    assert!(w.draft.set_system(&outsider, project, SetSystemRequest { revision: d.revision, things: vec![walls[0].clone()], function: lateral.clone(), on: false }).is_err());

    // A drawn wood wall says which method checks it: what the analysis list
    // starts the missing checks from (ADR 0147).
    let slots = ses_system_store::types::expected(&*w.graph, project).unwrap();
    for id in &walls {
        assert!(slots.iter().any(|s| s.thing.to_string() == *id && s.method == "wood_shearwall"), "{id} has no shear wall slot");
    }

    // Changing what it is made of keeps its systems.
    d = w.draft.change_thing_proto(&dft, project, &walls[0], ChangeProtoRequest { revision: d.revision, proto: "wall/wood-2x6-24".into() }).unwrap();
    assert_eq!(said(&d, &walls[0]), [bearing.clone(), lateral.clone()]);

    // Out of one leaves the other; undo puts it back.
    d = set(d.revision, &[&walls[0]], &lateral, false).unwrap();
    assert_eq!(said(&d, &walls[0]), [bearing.clone()]);
    d = w.draft.undo(&dft, project).unwrap();
    assert_eq!(said(&d, &walls[0]), [bearing.clone(), lateral.clone()]);

    // A deleted wall is in nothing, and comes back in both.
    d = w.draft.delete_thing(&dft, project, &walls[0], d.revision).unwrap();
    assert_eq!((inside(&bearing).len(), inside(&lateral).len()), (0, 2));
    assert!(d.things.iter().all(|t| t.id != walls[0]));
    d = w.draft.undo(&dft, project).unwrap();
    assert_eq!(said(&d, &walls[0]), [bearing.clone(), lateral.clone()]);
}

/// ADR 0158: a set with the engineer's own framing plan is drawn from it.
/// Its header, beam and joists are built and drawn under their marks, and
/// nothing is proposed where it shows something.
#[test]
fn an_engineers_framing_plan_is_used_as_drawn() {
    use crate::scan::Status;
    let w = world();
    let (eng, dft, project) = job(&w);
    let scan = w.draft.create_scan(&dft, project, "Framed set", &ses_plan_read::sample::framed_set_pdf()).unwrap();
    let id = scan.summary.id;
    assert_eq!(scan.views.len(), 1, "the roof framing joins the plan whose walls it shows");
    let finds = &scan.views[0].finds;
    let marked = |m: &str| finds.iter().find(|f| f.prop("mark") == Some(m)).unwrap();
    let window = finds.iter().find(|f| f.proposed == "filler/window").unwrap();
    assert_eq!((marked("B2-1").proposed.as_str(), marked("B2-1").host), ("member/beam/header", Some(window.id)));
    assert_eq!((marked("B2-2").proposed.as_str(), marked("B2-2").prop("length_ft")), ("member/beam", Some("14'-0\"")));

    let r = w.draft.get_review(&dft, id).unwrap();
    let (r, notes) = w.draft.frame_scan(&dft, id, Some(r.revision)).unwrap();
    assert!(notes.iter().any(|n| n.contains("used as drawn and no ridge or rafters")), "{notes:?}");
    let dto = w.draft.get_scan(&eng, id).unwrap();
    let layout = dto.views.iter().find(|v| v.title == crate::scan::LAYOUT_TITLE).unwrap();
    assert!(!layout.finds.iter().any(|f| f.key.starts_with('H') || f.key.starts_with('R')), "{:?}", layout.finds);

    let mut review = r.review.clone();
    review.finds.iter_mut().for_each(|p| p.status = Status::Confirmed);
    let r = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    w.draft.build_scan(&dft, id, Some(r.revision)).unwrap();
    let sys = things_of(&w, &eng, project);
    let called = |n: &str| sys.model.things.iter().find(|t| t.name.contains(n)).unwrap_or_else(|| panic!("no {n}"));
    let on = |n: &str| sys.model.things.iter().find(|t| t.id == called(n).place.as_ref().unwrap().on).unwrap().kind.as_str().to_string();
    assert_eq!(on("Header B2-1"), "wall");
    assert_eq!(on("Beam B2-2"), "floor");
    let gap = called("Beam B2-2").place.as_ref().unwrap().gap;
    assert_eq!(gap.to_in_f64(), crate::scan::WALL_HEIGHT * 12.0, "on top of the walls, not on the floor");

    let sheets = w.draft.scan_sheets(&eng, id, false).unwrap();
    let sheet = |t: &str| &sheets.iter().find(|s| s.title == t).unwrap().svg;
    let roof = sheet("ROOF FRAMING");
    assert!(roof.contains(">B2-1<") && roof.contains(">B2-2") && roof.contains("JOISTS @ 24"), "{roof}");
    let schedule = sheet("SCHEDULES & NOTES");
    assert!(schedule.contains("BEAM AND HEADER SCHEDULE") && schedule.contains("NOT SIZED") && schedule.contains("NO CHECK LINKED"));
}

/// aj 2026-12-23: no cut lines. A sheet shows what holds its floor or roof
/// up, a person can show or hide anything, and a piece moved in 3D moves on
/// the sheet (ADR 0171).
#[test]
fn a_person_shows_and_hides_pieces_and_a_moved_one_moves_on_the_sheet() {
    use crate::scan::{OnSheet, SheetPick, SheetSvg, Status};
    let w = world();
    let (eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let id = w.draft.create_scan(&dft, project, "Framed set", &ses_plan_read::sample::framed_set_pdf()).unwrap().summary.id;
    let r = w.draft.get_review(&dft, id).unwrap();
    let (r, _) = w.draft.frame_scan(&dft, id, Some(r.revision)).unwrap();
    let mut review = r.review.clone();
    review.finds.iter_mut().for_each(|p| p.status = Status::Confirmed);
    let r = w.draft.save_review(&dft, id, Some(r.revision), review).unwrap();
    let propose = || {
        let d = w.draft.drawn_model(&dft, project).unwrap();
        w.draft.propose_scan(&dft, project, ProposeRequest { revision: d.revision, scan: id }).unwrap()
    };
    assert!(r.review.finds.iter().all(|p| p.status == Status::Confirmed));

    let roof = |more: bool| -> SheetSvg { w.draft.scan_sheets(&eng, id, more).unwrap().into_iter().find(|s| s.key == "roof").unwrap() };
    let on = |s: &SheetSvg, piece: &str| s.pieces.iter().find(|p| p.id == piece).map(|p| p.on);
    let drawn = |s: &SheetSvg, piece: &str| s.svg.contains(&format!("data-node=\"{piece}\""));
    // What was hidden on the copy an earlier version drew the sheets from is
    // hidden on the ones drawn from the 3D model, and the copy goes (ADR 0192).
    w.draft.build_scan(&dft, id, None).unwrap();
    let old = roof(false).pieces.into_iter().find(|p| p.name.contains("Header B2-1")).unwrap();
    w.draft.pick_on_sheet(&dft, id, &SheetPick { sheet: "roof".into(), piece: old.id.clone(), show: Some(false) }).unwrap();
    let d = propose();
    assert!(d.notes.iter().any(|n| n.contains("came along")) && d.undo == 0, "{:?}", d.notes);
    assert!(!things_of(&w, &eng, project).model.things.iter().any(|t| t.kind.as_str() == crate::scan::TAKEOFF_KIND));
    assert!(!w.draft.list_scans(&eng, project).unwrap()[0].built);

    let first = roof(false);
    assert!(first.svg.contains("DRAWN FROM THE 3D MODEL"));
    assert_eq!(first.missing, 0, "all that was read is in the model");
    let header = first.pieces.iter().find(|p| p.name.contains("Header B2-1")).unwrap_or_else(|| panic!("{:?} {:?}", d.notes, first.pieces)).clone();
    assert_eq!((header.on, header.id == old.id), (OnSheet::Hidden, false));
    assert!(header.why.contains("which is on this sheet"), "{header:?}");
    let pick = |piece: &str, show: Option<bool>| SheetPick { sheet: "roof".into(), piece: piece.into(), show };

    // Hide it, and it stays hidden when the set is proposed again.
    w.draft.pick_on_sheet(&dft, id, &pick(&header.id, Some(false))).unwrap();
    propose();
    let s = roof(false);
    assert_eq!(on(&s, &header.id), Some(OnSheet::Hidden));
    assert!(!drawn(&s, &header.id));
    w.draft.pick_on_sheet(&dft, id, &pick(&header.id, None)).unwrap();
    assert_eq!(on(&roof(false), &header.id), Some(OnSheet::Rule));

    // What the rule leaves off is there to click, and shows when asked for,
    // on that sheet only.
    let ghost = roof(true).svg.split("data-node=\"").skip(1).map(|s| s.split('"').next().unwrap().to_string()).find(|n| on(&first, n).is_none()).unwrap();
    assert!(!drawn(&first, &ghost));
    w.draft.pick_on_sheet(&dft, id, &pick(&ghost, Some(true))).unwrap();
    assert_eq!(on(&roof(false), &ghost), Some(OnSheet::Shown));
    assert!(drawn(&roof(false), &ghost));

    // Only people who can edit, only sheets and pieces of this set.
    let outsider = person(&w, "Olive", &[Role::Engineer]);
    assert!(matches!(w.draft.pick_on_sheet(&outsider, id, &pick(&header.id, None)), Err(SesError::Forbidden(_))));
    assert!(matches!(w.draft.pick_on_sheet(&dft, id, &pick("44.1", Some(true))), Err(SesError::Invalid(_))));
    let nowhere = SheetPick { sheet: "attic".into(), ..pick(&header.id, Some(true)) };
    assert!(matches!(w.draft.pick_on_sheet(&dft, id, &nowhere), Err(SesError::Invalid(_))));

    // Move the beam a foot in the model: the sheet draws it a foot over.
    let beam = first.pieces.iter().find(|p| p.name.contains("Beam B2-2")).unwrap().id.clone();
    let path = |s: &SheetSvg| s.svg.split(&format!("data-node=\"{beam}\"")).nth(1).unwrap().split("</g>").next().unwrap().to_string();
    let before = path(&first);
    let sys = things_of(&w, &eng, project);
    let mut model = sys.model.clone();
    let t = model.things.iter_mut().find(|t| t.id.as_str() == beam).unwrap();
    let place = t.place.as_mut().unwrap();
    place.at = place.at.map(|a| a + ses_units::Length::feet(1));
    ses_system_store::Store::trusted(w.graph.as_ref()).save(&dft, project, sys.revision, sys.root.as_ref(), &model, &sys.flows).unwrap();
    assert_ne!(path(&roof(false)), before);

    // One drawn by hand is on the sheet too, by its own name, and one taken
    // out of the model is off it.
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let on_level = d.levels[0].id.clone();
    let had: Vec<String> = d.things.iter().map(|t| t.id.clone()).collect();
    let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: "wall/wood-2x6-16".into(), on: on_level, outline: false, points: vec![[60.0, 60.0], [60.0, 160.0]], plane: None }).unwrap();
    let new = d.things.iter().find(|t| t.kind == "wall" && !had.contains(&t.id)).unwrap().id.clone();
    let all = |more: bool| w.draft.scan_sheets(&eng, id, more).unwrap().into_iter().map(|s| s.svg).collect::<String>();
    assert!(all(true).contains(&format!("data-node=\"{new}\"")));
    let d = w.draft.delete_thing(&dft, project, &new, d.revision).unwrap();
    assert!(!all(true).contains(&format!("data-node=\"{new}\"")));
    w.draft.delete_thing(&dft, project, &beam, d.revision).unwrap();
    assert_eq!(on(&roof(true), &beam), None);
    assert_eq!(roof(false).missing, 1, "the sheet says that one is not in the model");
    assert!(!all(true).contains(&format!("data-node=\"{beam}\"")));
    assert!(w.draft.undo(&dft, project).is_ok());
    assert!(on(&roof(false), &beam).is_some(), "undo puts it back on the sheet");
}

/// ADR 0178: a picture of a plan is read like a PDF of it, sized by the
/// width typed, and laid over a set it shows where the two disagree.
#[test]
fn a_picture_is_read_as_a_plan_and_laid_over_a_set() {
    use crate::scan::PictureAbout;
    let w = world();
    let (_eng, dft, project) = job(&w);
    let cad = ses_plan_read::sample::cad_plan_pdf();
    let set = w.draft.create_scan(&dft, project, "Structural", &cad).unwrap();
    let plan = &set.views[0];
    let jpg = ses_plan_read::sample::plan_picture(150.0);
    let width = |w: Option<f64>| PictureAbout { size_ft: [w, None], ..Default::default() };

    let pic = w.draft.create_scan_from(&dft, project, "Sketch", "main_floor.jpg", &jpg, width(Some(plan.size[0]))).unwrap();
    assert_eq!(pic.views[0].title, "MAIN FLOOR PLAN");
    assert!((pic.views[0].size[0] - plan.size[0]).abs() < 0.2, "{:?} {:?}", pic.views[0].size, plan.size);
    assert!(pic.views[0].notes.iter().any(|n| n.contains("as typed")), "{:?}", pic.views[0].notes);
    let walls = |v: &crate::scan::ScanViewDto| v.finds.iter().filter(|f| f.proposed == "wall").count();
    assert_eq!(walls(&pic.views[0]), walls(plan));

    // The same plan over the set: every wall agrees, and the set is as it was.
    let before = w.draft.get_review(&dft, set.summary.id).unwrap().revision;
    let over = w.draft.overlay_scan(&dft, set.summary.id, "arch.pdf", &cad, width(None)).unwrap();
    assert!(over.plans[0].mismatches.is_empty() && over.plans[0].agree >= walls(plan), "{over:?}");
    let over = w.draft.overlay_scan(&dft, set.summary.id, "main floor.jpg", &jpg, width(None)).unwrap();
    assert!(over.notes.iter().any(|n| n.contains("No width was typed")), "{:?}", over.notes);
    assert!(over.plans[0].mismatches.iter().all(|m| !m.what.starts_with("Wall")), "{:?}", over.plans[0].mismatches);
    assert_eq!(w.draft.get_review(&dft, set.summary.id).unwrap().revision, before);

    // A wall the engineer dragged is where they put it.
    let mut r = w.draft.get_review(&dft, set.summary.id).unwrap();
    let f = plan.finds.iter().find(|f| f.proposed == "wall" && f.shape.runs_x() == Some(false)).unwrap();
    let p = r.review.finds.iter_mut().find(|p| p.id == f.id).unwrap();
    p.moved = Some(crate::scan::combine::shifted(&f.shape, [0.5, 0.0]));
    w.draft.save_review(&dft, set.summary.id, Some(r.revision), r.review).unwrap();
    let over = w.draft.overlay_scan(&dft, set.summary.id, "arch.pdf", &cad, width(None)).unwrap();
    assert!(over.plans[0].mismatches.iter().any(|m| m.what.contains("6\" further west")), "{:?}", over.plans[0].mismatches);
}

/// ADR 0196: what has a document of its own comes into the model as one
/// assembly, whole.
mod built {
    use super::*;
    use crate::design::{Axis, Body, Design, Face, Part, Repeat, Value};
    use ses_ports::SystemFunction;

    /// A plate with a formula for its thickness, and a repeated lug on it
    /// that hangs over its low side: its low corner is not its zero.
    fn lug() -> Design {
        let mut d = Design { name: "Lug".into(), ..Default::default() };
        d.values.push(Value { name: "t".into(), formula: "3/4\"".into() });
        let part = |id: &str, x: &str, y: &str, z: &str| Part {
            id: id.into(),
            name: id.into(),
            role: String::new(),
            material: String::new(),
            group: None,
            body: Body::Block { x: x.into(), y: y.into(), z: z.into() },
            holes: vec![],
            place: None,
            repeat: None,
            rels: vec![],
        };
        d.parts.push(part("P1", "24\"", "8\"", "t"));
        let mut lug = part("P2", "2\"", "4\"", "t * 8");
        lug.place = Some(crate::design::Place { on: "P1".into(), face: Face::Top, at: ["-3\"".into(), "1\"".into()], gap: String::new(), turn: 0, flip: false, locked: false, source: Default::default() });
        lug.repeat = Some(Repeat { count: 3, spacing: "6\"".into(), along: Axis::X, skip: vec![] });
        d.parts.push(lug);
        d
    }

    /// The parts of `of` in the model, relative to its first one.
    fn seen(s: &ses_view::Scene, of: &str) -> Vec<(String, [i64; 3])> {
        let l: Vec<_> = s.nodes.iter().filter_map(|n| Some((n.key.strip_prefix(&format!("{of}/"))?.to_string(), n.frame.pos.q().to_array().map(|v| v.round() as i64)))).collect();
        let zero = l.iter().find(|n| n.0.starts_with("P1")).unwrap().1;
        l.into_iter().map(|(k, p)| (k, [0, 1, 2].map(|i| p[i] - zero[i]))).collect()
    }

    fn at(s: &ses_view::Scene, key: &str) -> [i64; 3] {
        s.nodes.iter().find(|n| n.key == key).unwrap().frame.pos.q().to_array().map(|v| v.round() as i64)
    }

    fn kinds(w: &World) {
        ses_system::import_seeds(&*w.graph).unwrap();
        ses_system_store::protos::seed(&*w.graph).unwrap();
    }

    #[test]
    fn a_design_comes_into_the_model_whole() {
        let w = world();
        kinds(&w);
        let (eng, dft, project) = job(&w);
        let made = w.draft.create_design(&dft, project, NewDesign { name: "Lug".into(), metric: false }).unwrap();
        let made = w.draft.save_design(&dft, made.id, SaveDesign { revision: made.revision, design: lug() }).unwrap();
        let alone = made.design.scene(&made.design.solve());
        assert!(!w.draft.list_designs(&eng, project).unwrap()[0].in_model);

        // Into a project with no model yet: it makes the model.
        let d = w.draft.drawn_model(&dft, project).unwrap();
        let d = w.draft.bring(&dft, project, Bring { revision: d.revision, id: made.id }).unwrap();
        assert_eq!((d.levels.len(), d.things.len()), (1, 1), "one thing, not its parts");
        let id = d.things[0].id.clone();
        assert_eq!(d.things[0].built, Some(BuiltDto { id: made.id, parts: 2, measured: false, turn: 0 }));
        assert!(d.things[0].can_join);
        assert_eq!(d.things[0].handles.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["move"]);
        assert!(w.draft.list_designs(&eng, project).unwrap()[0].in_model);
        assert!(w.draft.bring(&dft, project, Bring { revision: d.revision, id: made.id }).is_err(), "once");

        // The same document, and the same picture where its box stands.
        assert_eq!(w.draft.get_design(&eng, made.id).unwrap().design, made.design);
        let s = w.draft.drawn_scene(&dft, project).unwrap();
        let zero = alone.nodes.iter().find(|n| n.key.starts_with("P1")).unwrap().frame.pos.q();
        let own: Vec<_> = alone.nodes.iter().map(|n| (n.key.clone(), (n.frame.pos.q() - zero).to_array().map(|v| v.round() as i64))).collect();
        assert_eq!(seen(&s, &id), own);
        assert!(s.nodes.iter().find(|n| n.key == id).unwrap().pieces.is_empty(), "the box is not drawn");

        // It moves and joins like anything drawn.
        let first = s.nodes.iter().find(|n| n.key.starts_with(&format!("{id}/P1"))).unwrap().key.clone();
        let was = at(&s, &first);
        let d = w.draft.place_thing(&dft, project, &id, PlaceRequest { revision: d.revision, at_in: Some([120.0, 60.0]), length_in: None, turn: Some(1) }).unwrap();
        assert!(w.draft.place_thing(&dft, project, &id, PlaceRequest { revision: d.revision, at_in: None, length_in: Some(9.0), turn: None }).is_err());
        let d = w.draft.set_system(&dft, project, SetSystemRequest { revision: d.revision, things: vec![id.clone()], function: SystemFunction::bearing(), on: true }).unwrap();
        assert_eq!(d.things[0].systems, [SystemFunction::bearing()]);
        let there = at(&w.draft.drawn_scene(&dft, project).unwrap(), &first);
        assert_ne!(there, was);

        // Changed inside, on its low side: its plate stays where it stood,
        // it is still in its system, and undo takes the change back.
        let now = w.draft.get_design(&dft, made.id).unwrap();
        let mut more = now.design.clone();
        more.parts[1].place.as_mut().unwrap().at = ["-9\"".into(), "-5\"".into()];
        let saved = w.draft.save_design(&dft, made.id, SaveDesign { revision: now.revision, design: more.clone() }).unwrap();
        assert_eq!(saved.design, more);
        assert_eq!(at(&w.draft.drawn_scene(&dft, project).unwrap(), &first), there);
        let d = w.draft.drawn_model(&dft, project).unwrap();
        assert_eq!(d.things[0].systems, [SystemFunction::bearing()]);
        let d = w.draft.undo(&dft, project).unwrap();
        assert_eq!(w.draft.get_design(&eng, made.id).unwrap().design, now.design);
        assert_eq!(at(&w.draft.drawn_scene(&dft, project).unwrap(), &first), there);

        // Deleted from the model it is only out of it, as it was before.
        let d = w.draft.delete_thing(&dft, project, &id, d.revision).unwrap();
        assert!(d.things.is_empty());
        assert_eq!(w.draft.get_design(&eng, made.id).unwrap().design, now.design);
        assert!(!w.draft.list_designs(&eng, project).unwrap()[0].in_model);
        let d = w.draft.undo(&dft, project).unwrap();
        assert_eq!(d.things[0].systems, [SystemFunction::bearing()]);
        let d = w.draft.redo(&dft, project).unwrap();
        let d = w.draft.bring(&dft, project, Bring { revision: d.revision, id: made.id }).unwrap();
        assert!(d.things[0].systems.is_empty(), "in nothing when it comes again");
    }

    #[test]
    fn one_started_in_the_model_is_drawn_in_and_deleted_with_it() {
        let w = world();
        kinds(&w);
        let (_, dft, project) = job(&w);
        let d = w.draft.drawn_model(&dft, project).unwrap();
        let d = w.draft.new_built(&dft, project, NewBuilt { revision: d.revision, name: String::new() }).unwrap();
        assert_eq!(d.things[0].name, "Built assembly 1");
        let b = d.things[0].built.unwrap();
        assert_eq!(b.parts, 0);
        w.draft.drawn_scene(&dft, project).unwrap();
        let made = w.draft.get_design(&dft, b.id).unwrap();
        w.draft.save_design(&dft, b.id, SaveDesign { revision: made.revision, design: Design { name: "Bracket".into(), ..lug() } }).unwrap();
        let d = w.draft.drawn_model(&dft, project).unwrap();
        assert_eq!((d.things[0].name.as_str(), d.things[0].built.unwrap().parts), ("Bracket", 2));
        // The next stands clear of it.
        let d = w.draft.new_built(&dft, project, NewBuilt { revision: d.revision, name: "Second".into() }).unwrap();
        assert_eq!(d.things.len(), 2);
        let d = w.draft.delete_thing(&dft, project, &b.id.to_string(), d.revision).unwrap();
        assert_eq!(d.things.len(), 1);
        assert_eq!(w.draft.list_designs(&dft, project).unwrap().len(), 1);
    }

    #[test]
    fn a_field_assembly_is_shown_in_the_model_and_follows_its_record() {
        let w = world();
        kinds(&w);
        let (eng, dft, project) = job(&w);
        let a = w.draft.create(&dft, project, NewAssembly { starter: Some(crate::starters::ALL[0].key.into()), assembly: None, name: Some("Bar".into()) }).unwrap();
        let d = w.draft.drawn_model(&dft, project).unwrap();
        let d = w.draft.bring(&dft, project, Bring { revision: d.revision, id: a.summary.id }).unwrap();
        let t = d.things[0].clone();
        assert_eq!((t.name.as_str(), t.built.unwrap().measured, t.built.unwrap().id), ("Bar", true, a.summary.id));
        assert!(w.draft.list(&eng, project).unwrap()[0].in_model);
        let s = w.draft.drawn_scene(&dft, project).unwrap();
        let alone = crate::scene::from_assembly(&a.assembly);
        assert_eq!(s.nodes.iter().filter(|n| n.key.starts_with(&format!("{}/", t.id))).count(), alone.nodes.len());
        let mut more = a.assembly.clone();
        more.name = "Long bar".into();
        w.draft.save(&dft, a.summary.id, SaveAssembly { revision: a.summary.revision, assembly: more }).unwrap();
        let d = w.draft.drawn_model(&dft, project).unwrap();
        assert_eq!(d.things[0].name, "Long bar");
        w.draft.delete_thing(&dft, project, &t.id, d.revision).unwrap();
        let l = w.draft.list(&eng, project).unwrap();
        assert!(l.len() == 1 && !l[0].in_model, "the record itself stays");
    }

    #[test]
    fn a_loose_drawing_comes_in_as_an_assembly_of_its_shapes() {
        use ses_draw::{Drawing, Piece, Shape};
        use ses_units::Length;
        let w = world();
        kinds(&w);
        let (_, dft, project) = job(&w);
        let mut drawing = Drawing::default();
        drawing.add(Piece { id: 0, on: None, over: None, at: [Length::ZERO; 2], kept: [None; 2], upto: None, pins: [false; 3], lay: None, shape: Shape::Named("W10x22".into()), pull: Length::feet(9) });
        let loose = w.draft.create_drawing(&dft, project, NewDrawing { name: "Mock".into() }).unwrap();
        let d = w.draft.drawn_model(&dft, project).unwrap();
        assert!(w.draft.bring(&dft, project, Bring { revision: d.revision, id: loose.id }).is_err(), "nothing in it");
        w.draft.save_drawing(&dft, loose.id, SaveDrawing { revision: loose.revision, name: loose.name.clone(), drawing: drawing.clone() }).unwrap();
        let d = w.draft.bring(&dft, project, Bring { revision: d.revision, id: loose.id }).unwrap();
        assert_eq!((d.pieces.len(), d.assemblies[0].name.as_str()), (1, "Mock"));
        assert_eq!(d.pieces[0].part_of.as_deref(), Some(d.assemblies[0].id.as_str()));
        let one = |w: &World| w.draft.list_drawings(&dft, project).unwrap().into_iter().find(|x| x.id == loose.id).unwrap();
        assert!(one(&w).in_model);
        assert!(w.draft.bring(&dft, project, Bring { revision: d.revision, id: loose.id }).is_err(), "once");
        // Its shapes taken out of the model again, it can come back in.
        let model = w.draft.model_drawing(&dft, project).unwrap();
        w.draft.save_drawing(&dft, model.id, SaveDrawing { revision: model.revision, name: model.name, drawing: Drawing::default() }).unwrap();
        assert!(!one(&w).in_model);
        assert_eq!(w.draft.get_drawing(&dft, loose.id).unwrap().drawing.pieces.len(), 1);
    }
}

/// A floor or a roof a person adds on the plans is filled with its members
/// (ADR 0201): joists the way its bearing walls let them span, trusses at the
/// set's spacing on the walls, and again when what it is made of changes.
#[test]
fn an_added_floor_and_roof_are_filled_with_their_members() {
    use crate::scan::{AddFind, FindShape, assembly};
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let scan = w.draft.create_scan(&dft, project, "Sample set", &ses_plan_read::sample::cad_plan_pdf()).unwrap();
    let id = scan.summary.id;
    let v = &scan.views[0];
    let b = v.finds.iter().find(|f| f.proposed == "floor").unwrap().shape.bounds();
    let shape = FindShape::Rect { x0: b[0] + 0.2, y0: b[1] + 0.2, x1: b[2], y1: b[3] };
    for kind in ["floor", "roof"] {
        w.draft.add_find(&dft, id, None, AddFind { view: v.id, kind: kind.into(), host: None, shape: shape.clone(), plan: None, props: vec![] }).unwrap();
    }
    let dto = w.draft.get_scan(&dft, id).unwrap();
    let review = w.draft.get_review(&dft, id).unwrap().review;
    let key = |k: &str| dto.views[0].finds.iter().find(|f| f.key == k).unwrap().id;
    let filled = assembly::filled(&dto.views, &review, &dto.facts);
    assert_eq!(filled.len(), 2, "only what a person added");
    let (floor, roof) = (&filled[&key("DN1")][0], &filled[&key("RDN1")][0]);
    assert_eq!((floor.proto.as_str(), roof.proto.as_str()), (assembly::JOISTS, assembly::TRUSSES));
    assert_eq!(roof.spacing_in, Some(24.0));
    assert!(floor.why.contains("D is here too"), "{}", floor.why);
    let short_x = b[2] - b[0] <= b[3] - b[1];
    assert_eq!((floor.run_x, roof.run_x), (short_x, short_x), "the short way");

    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    let again = |d: &DrawnDto| w.draft.propose_scan(&dft, project, ProposeRequest { revision: d.revision, scan: id }).unwrap();
    d = again(&d);
    let of = |d: &DrawnDto, k: &str| d.things.iter().find(|t| t.proposed_from.as_deref() == Some(&format!("Sample set {k}"))).unwrap_or_else(|| panic!("no {k}: {:?}", d.notes)).clone();
    let (f, r) = (of(&d, "DN1"), of(&d, "RDN1"));
    assert_eq!((f.proto.as_deref(), r.proto.as_deref()), (Some(assembly::JOISTS), Some(assembly::TRUSSES)));
    // One joist every 16 in along the long side, one truss every 24.
    let long = (b[2] - b[0]).max(b[3] - b[1]) * 12.0;
    assert!(f.members as f64 >= (long / 16.0).floor(), "{} joists in {long} in", f.members);
    assert!(r.members as f64 >= 5.0 * (long / 24.0).floor(), "{} truss members in {long} in", r.members);
    // The roof stands on the walls: they are what bears it.
    let saved = w.draft.system().load(&dft, project).unwrap();
    let model = &saved.model;
    let thing = model.things.iter().find(|t| t.id.as_str() == r.id).unwrap();
    assert!(thing.rels.iter().filter(|r| model.get(&r.to).is_some_and(|t| t.kind.as_str().starts_with("wall"))).count() >= 2, "{:?}", thing.rels);
    // Its joists run the short way in the model as on the plan.
    let vals = ses_system_store::protos::values(&*w.graph, f.id.parse().unwrap(), Some(model.get(&ses_system::ThingId::new(f.id.clone())).unwrap().body.sizes())).unwrap();
    assert_eq!(vals.iter().find(|v| v.name == "along").unwrap().text, "shorter");

    // The roof framing sheet draws them, by their name.
    let sheets = w.draft.scan_sheets(&dft, id, false).unwrap();
    let roof_sheet = sheets.iter().find(|s| s.title.contains("ROOF")).unwrap();
    assert!(roof_sheet.svg.contains(&r.id) && roof_sheet.svg.contains("TRUSSES @ 24"), "{}", roof_sheet.svg);

    // Nothing new said: they stay. Made of something else: drawn again.
    let same = again(&d);
    assert_eq!((of(&same, "DN1").id, of(&same, "RDN1").id), (f.id.clone(), r.id.clone()));
    let say = |k: &str, name: &str, to: &str| {
        let mut review = w.draft.get_review(&dft, id).unwrap().review;
        review.finds.iter_mut().find(|p| p.id == key(k)).unwrap().set.push((name.into(), to.into()));
        w.draft.save_review(&dft, id, None, review).unwrap();
    };
    say("DN1", "members", assembly::SLAB);
    say("RDN1", "members", assembly::RAFTERS);
    say("RDN1", "spacing_in", "12");
    d = again(&same);
    let now = of(&d, "RDN1");
    assert_eq!((of(&d, "DN1").proto.as_deref(), now.proto.as_deref()), (Some(assembly::SLAB), Some(assembly::RAFTERS)));
    assert!(now.members as f64 >= 2.0 * (long / 12.0).floor(), "{}", now.members);

    // On the plan at once: a line for each joist, a tick for each stud.
    let line = FindShape::Line { a: [b[0] + 4.0, b[1] + 3.0], b: [b[0] + 14.0, b[1] + 3.0], width: 5.5 / 12.0 };
    w.draft.add_find(&dft, id, None, AddFind { view: v.id, kind: "wall".into(), host: None, shape: line, plan: None, props: vec![] }).unwrap();
    let dto = w.draft.get_scan(&dft, id).unwrap();
    let key = |k: &str| dto.views[0].finds.iter().find(|f| f.key == k).unwrap().id;
    let review = w.draft.get_review(&dft, id).unwrap().review;
    let marks = assembly::marks(&dto.views[0], &review, &assembly::filled(&dto.views, &review, &dto.facts));
    assert_eq!(marks.len(), 3);
    assert_eq!(marks[&key("WN1")].len(), 9, "ten feet at 16 in, and its end");
    assert!(marks[&key("DN1")].is_empty(), "a slab has none to draw");
    // Its height and stud spacing are the typed ones, now and once changed.
    let say = |name: &str, to: &str| {
        let mut review = w.draft.get_review(&dft, id).unwrap().review;
        let p = review.finds.iter_mut().find(|p| p.id == key("WN1")).unwrap();
        p.set.retain(|s| s.0 != name);
        p.set.push((name.into(), to.into()));
        w.draft.save_review(&dft, id, None, review).unwrap();
    };
    let tall = |d: &DrawnDto| {
        let id = ses_system::ThingId::new(of(d, "WN1").id);
        w.draft.system().load(&dft, project).unwrap().model.get(&id).unwrap().body.sizes()[2].to_in_f64()
    };
    say("plate_ft", "10");
    d = again(&d);
    let first = of(&d, "WN1");
    assert_eq!(tall(&d), 120.0);
    say("plate_ft", "8");
    say("stud_spacing_in", "24");
    d = again(&d);
    assert_eq!(tall(&d), 96.0);
    assert!(of(&d, "WN1").members < first.members, "fewer studs");
}

/// Mirror, array, align, trim and extend (ADR 0202).
mod edits {
    use super::*;
    use crate::drawn::openings;
    use ses_ports::SystemFunction;
    use ses_system::ThingId;

    struct Job {
        w: World,
        p: Principal,
        project: NodeRef,
    }

    impl Job {
        fn new() -> Job {
            let w = world();
            ses_system::import_seeds(&*w.graph).unwrap();
            ses_system_store::protos::seed(&*w.graph).unwrap();
            let (_, p, project) = job(&w);
            Job { w, p, project }
        }

        fn now(&self) -> DrawnDto {
            self.w.draft.drawn_model(&self.p, self.project).unwrap()
        }

        /// Draw flat at `z`; answers the new thing.
        fn add(&self, proto: &str, points: &[[f64; 2]], z: f64) -> String {
            use ses_view::lvec::LVec3;
            let q = ses_units::length::Q_PER_IN as f64;
            let plane = ses_view::DrawPlane { zero: LVec3::from_q(glam::DVec3::new(0.0, 0.0, z * q)), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
            self.drawn(DrawRequest { revision: 0, proto: proto.into(), on: String::new(), outline: proto.starts_with("roof"), points: points.to_vec(), plane: Some(plane) })
        }

        fn drawn(&self, body: DrawRequest) -> String {
            let had = self.now();
            let d = self.w.draft.draw(&self.p, self.project, DrawRequest { revision: had.revision, ..body }).unwrap();
            d.things.iter().find(|t| had.things.iter().all(|o| o.id != t.id)).unwrap().id.clone()
        }

        fn door(&self, wall: &str, along: f64) -> String {
            self.drawn(DrawRequest { revision: 0, proto: "opening/door-3068".into(), on: wall.into(), outline: false, points: vec![[along, 0.0]], plane: None })
        }

        fn edit(&self, things: &[&str], edit: Edit) -> Result<DrawnDto, String> {
            let body = EditRequest { revision: self.now().revision, things: things.iter().map(|s| s.to_string()).collect(), edit };
            self.w.draft.edit_drawn(&self.p, self.project, body).map_err(|e| e.to_string())
        }

        /// The edit, and the ids it made.
        fn made(&self, things: &[&str], edit: Edit) -> (DrawnDto, Vec<String>) {
            let had = self.now();
            let d = self.edit(things, edit).unwrap();
            let new = d.things.iter().filter(|t| had.things.iter().all(|o| o.id != t.id)).map(|t| t.id.clone()).collect();
            (d, new)
        }

        /// Low and high corner of a thing in the model, inches.
        fn at(&self, id: &str) -> ([f64; 3], [f64; 3]) {
            let saved = self.w.draft.system().load(&self.p, self.project).unwrap();
            let sub = crate::drawn::sub_model(&saved.model, &DraftService::model_id(&saved).unwrap());
            let s = ses_system::solve(&sub, &self.w.draft.kind_library());
            assert!(s.flags.is_empty(), "{:?}", s.flags);
            let i = sub.index(&ThingId::new(id)).unwrap();
            let q = ses_units::length::Q_PER_IN as f64;
            let (lo, hi) = crate::drawn::world_box(&s.poses[i], [0.0; 3], s.bodies[i].sizes().map(|l| l.quanta() as f64));
            (lo.map(|v| (v / q * 100.0).round() / 100.0), hi.map(|v| (v / q * 100.0).round() / 100.0))
        }

        fn doors(&self, wall: &str) -> Vec<f64> {
            let saved = self.w.draft.system().load(&self.p, self.project).unwrap();
            openings::in_wall(&saved.model, &ThingId::new(wall)).iter().map(|o| o.x[0].to_in_f64()).collect()
        }

        fn undo(&self) -> DrawnDto {
            self.w.draft.undo(&self.p, self.project).unwrap()
        }
    }

    const WALL: &str = "wall/wood-2x6-16";

    fn thing(id: &str) -> Across {
        Across::Thing(id.into())
    }

    #[test]
    fn a_mirror_image_is_a_wall_of_its_own_with_its_door_the_other_way_round() {
        let j = Job::new();
        let wall = j.add(WALL, &[[0.0, 0.0], [240.0, 0.0]], 0.0);
        j.door(&wall, 40.0);
        let from = j.doors(&wall)[0];
        let party = j.add("generic/wall", &[[300.0, -60.0], [300.0, 200.0]], 0.0);
        let mid = (j.at(&party).0[0] + j.at(&party).1[0]) / 2.0;
        let was = j.at(&wall);
        let p = j.now().revision;
        let set = SetValuesRequest { revision: p, set: vec![("height".into(), Some("10'".into()))] };
        j.w.draft.set_thing_values(&j.p, j.project, &wall, set).unwrap();

        let (d, new) = j.made(&[&wall], Edit::Mirror { across: thing(&party), keep: true });
        assert_eq!(new.len(), 2, "the wall and its door");
        let copy = d.things.iter().find(|t| new.contains(&t.id) && t.proto.as_deref() == Some(WALL)).expect("made from the same type").id.clone();
        let there = j.at(&copy);
        assert!((there.0[0] - (2.0 * mid - was.1[0])).abs() < 0.02 && (there.1[0] - (2.0 * mid - was.0[0])).abs() < 0.02, "{there:?}");
        assert_eq!((there.0[1], there.1[1]), (was.0[1], was.1[1]));
        assert_eq!(there.1[2], 120.0, "its own height came too");
        assert_eq!(j.doors(&copy), [240.0 - from - 38.0]);
        assert_eq!(j.doors(&wall), [from]);
        // On its own: the first can go, and one undo takes back one edit.
        assert!(d.notes[0].contains("mirror"), "{:?}", d.notes);
        assert_eq!(j.undo().things.len(), 3);
        assert_eq!(j.w.draft.redo(&j.p, j.project).unwrap().things.len(), 5);

        // Across a line beside it, moved: the other face out, so the door is
        // still where it was seen.
        let door = |id: &str| j.now().things.iter().find(|t| t.kind == "filler/door" && t.on.as_deref() == Some(id)).map(|t| j.at(&t.id)).unwrap();
        let seen = door(&wall);
        j.edit(&[&wall], Edit::Mirror { across: Across::Line([[0.0, 100.0], [200.0, 101.0]]), keep: false }).unwrap();
        let now = door(&wall);
        assert_eq!((now.0[0], now.1[0]), (seen.0[0], seen.1[0]));
        assert!((j.at(&wall).0[1] - (201.0 - was.1[1])).abs() < 0.02);
        assert!(j.edit(&[&wall], Edit::Mirror { across: thing(&wall), keep: true }).unwrap_err().contains("land on"));
    }

    /// ADR 0207: a system that takes in what is alike takes in copies too,
    /// and one undo takes back both.
    #[test]
    fn copies_join_a_system_that_takes_in_what_is_alike() {
        let j = Job::new();
        let wall = j.add(WALL, &[[0.0, 0.0], [240.0, 0.0]], 0.0);
        let body = NewSystem { revision: j.now().revision, name: "Outer".into(), like: SystemFunction::lateral(), things: vec![wall.clone()], takes_alike: true };
        let d = j.w.draft.new_system(&j.p, j.project, body).unwrap();
        let own = d.systems.iter().find(|s| s.name == "Outer").unwrap().id.clone();
        let held = |d: &DrawnDto| d.things.iter().filter(|t| t.systems.contains(&own)).count();
        assert_eq!(held(&d), 1);
        let (d, new) = j.made(&[&wall], Edit::Array { copies: 2, spacing_in: 120.0, way: Way::Across });
        assert_eq!((new.len(), held(&d)), (2, 3), "{:?}", d.notes);
        assert!(d.notes.iter().any(|n| n.contains("joined Outer")), "{:?}", d.notes);
        let back = j.undo();
        assert_eq!((back.things.len(), held(&back)), (1, 1));
    }

    #[test]
    fn an_array_goes_along_across_and_up_to_the_next_level() {
        let j = Job::new();
        let wall = j.add(WALL, &[[0.0, 0.0], [0.0, 240.0]], 0.0);
        let was = j.at(&wall);
        let (_, new) = j.made(&[&wall], Edit::Array { copies: 3, spacing_in: -48.0, way: Way::Across });
        let mut x: Vec<f64> = new.iter().map(|id| j.at(id).0[0] - was.0[0]).collect();
        x.sort_by(f64::total_cmp);
        assert_eq!(x, [48.0, 96.0, 144.0]);
        assert_eq!(j.undo().things.len(), 1, "one step");

        let rev = j.now().revision;
        let d = j.w.draft.add_level(&j.p, j.project, NewLevel { revision: rev, name: "Second".into(), elevation_in: 120.0 }).unwrap();
        let second = d.levels.iter().find(|l| l.name == "Second").unwrap().id.clone();
        let (_, new) = j.made(&[&wall], Edit::Array { copies: 1, spacing_in: 120.0, way: Way::Up });
        assert_eq!(j.at(&new[0]).0, [was.0[0], was.0[1], 120.0]);
        let _ = second;

        // A door goes along its wall, as far as there is room.
        let door = j.door(&wall, 30.0);
        let first = j.doors(&wall)[0];
        j.edit(&[&door], Edit::Array { copies: 2, spacing_in: 60.0, way: Way::Along }).unwrap();
        assert_eq!(j.doors(&wall), [first, first + 60.0, first + 120.0]);
        assert!(j.edit(&[&door], Edit::Array { copies: 1, spacing_in: 200.0, way: Way::Along }).unwrap_err().contains("past the end"));
        assert!(j.edit(&[&door], Edit::Array { copies: 1, spacing_in: 60.0, way: Way::Up }).is_err());
        assert!(j.edit(&[&wall], Edit::Array { copies: 0, spacing_in: 60.0, way: Way::Up }).is_err());
        assert!(j.edit(&[&wall], Edit::Array { copies: 1, spacing_in: 0.0, way: Way::Up }).is_err());
    }

    #[test]
    fn a_copied_assembly_is_an_assembly_and_what_stands_on_a_copy_stands_on_the_copy() {
        let j = Job::new();
        let wall = j.add(WALL, &[[0.0, 0.0], [120.0, 0.0]], 0.0);
        let top = j.at(&wall).1[2];
        // Drawn on the wall's own top.
        let beam = j.add("generic/beam", &[[0.0, 2.0], [120.0, 2.0]], top);
        let rev = j.now().revision;
        let d = j.w.draft.new_assembly(&j.p, j.project, NewDrawnAssembly { revision: rev, name: "Bay".into(), things: vec![wall.clone(), beam.clone()] }).unwrap();
        let bay = d.assemblies[0].id.clone();
        let (d, new) = j.made(&[&bay], Edit::Array { copies: 2, spacing_in: 144.0, way: Way::Up });
        assert_eq!(new.len(), 4);
        let mut names: Vec<&str> = d.assemblies.iter().map(|a| a.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Bay", "Bay 2", "Bay 3"]);
        for a in &d.assemblies {
            let l: Vec<_> = d.things.iter().filter(|t| t.part_of.as_ref() == Some(&a.id)).collect();
            assert_eq!(l.len(), 2, "{}", a.name);
            let (beam, wall) = (l.iter().find(|t| t.kind.contains("beam")).unwrap(), l.iter().find(|t| t.kind.contains("wall")).unwrap());
            assert!(beam.links.iter().any(|l| l.word == "Bears on" && l.to == wall.id), "{}: {:?}", a.name, beam.links);
        }
        let d = j.undo();
        assert_eq!((d.assemblies.len(), d.things.len()), (1, 2));

        // One of its members stays with the rest.
        let (d, new) = j.made(&[&wall], Edit::Array { copies: 1, spacing_in: 60.0, way: Way::Across });
        assert_eq!(d.things.iter().find(|t| t.id == new[0]).unwrap().part_of.as_deref(), Some(bay.as_str()));
        // And not in a system nobody put it in.
        assert!(d.things.iter().all(|t| !t.systems.contains(&SystemFunction::bearing())));
    }

    #[test]
    fn a_thing_lines_up_and_takes_its_links_as_they_are_there() {
        let j = Job::new();
        let a = j.add(WALL, &[[0.0, 0.0], [240.0, 0.0]], 0.0);
        let b = j.add("generic/wall", &[[0.0, 7.0], [100.0, 7.0]], 0.0);
        j.edit(&[&b], Edit::Align { to: a.clone(), by: Stop::Near, each: false }).unwrap();
        let (wa, wb) = (j.at(&a), j.at(&b));
        assert!(wa.0[1] == wb.0[1] || wa.1[1] == wb.1[1], "{wa:?} {wb:?}");
        assert_eq!(wb.0[0], 0.0, "a wall only goes across itself");
        j.edit(&[&b], Edit::Align { to: a.clone(), by: Stop::Middle, each: false }).unwrap();
        let (wa, wb) = (j.at(&a), j.at(&b));
        assert!((wa.0[1] + wa.1[1] - wb.0[1] - wb.1[1]).abs() < 0.05);
        assert!(j.edit(&[&b], Edit::Align { to: a.clone(), by: Stop::Middle, each: false }).unwrap_err().contains("already"));
        assert!(j.edit(&[&b], Edit::Align { to: b.clone(), by: Stop::Middle, each: false }).is_err());

        // A beam on the wall, lined up with something away from it, is not
        // on the wall any more, and stays as high.
        let beam = j.add("generic/beam", &[[0.0, 2.0], [100.0, 2.0]], wa.1[2]);
        let on = |id: &str| j.now().things.iter().find(|t| t.id == id).unwrap().links.iter().filter(|l| l.own && l.word == "Bears on").map(|l| l.to.clone()).collect::<Vec<_>>();
        assert!(on(&beam).contains(&a));
        let far = j.add("generic/wall", &[[0.0, 400.0], [100.0, 400.0]], 0.0);
        let z = j.at(&beam).0[2];
        j.edit(&[&beam], Edit::Align { to: far.clone(), by: Stop::Middle, each: false }).unwrap();
        assert_eq!(j.at(&beam).0[2], z);
        assert!(!on(&beam).contains(&a), "{:?}", on(&beam));
    }

    #[test]
    fn a_wall_is_cut_back_and_taken_on() {
        let j = Job::new();
        let wall = j.add(WALL, &[[0.0, 0.0], [240.0, 0.0]], 0.0);
        let cross = j.add("generic/wall", &[[180.0, -100.0], [180.0, 100.0]], 0.0);
        let door = j.door(&wall, 120.0);
        let (x0, x1) = (j.at(&cross).0[0], j.at(&cross).1[0]);
        let stands = j.at(&door);
        let (trim, extend) = (|stop, shorter| Edit::Trim { to: cross.clone(), stop, shorter }, |to: &str, stop| Edit::Extend { to: to.into(), stop });

        assert!(j.edit(&[&wall], extend(&cross, None)).unwrap_err().contains("already"));
        assert!(j.edit(&[&wall], trim(None, true)).unwrap_err().contains("cut off"), "the door is on the other side");
        j.edit(&[&wall], trim(None, false)).unwrap();
        assert_eq!((j.at(&wall).0[0], j.at(&wall).1[0]), (0.0, x0));
        assert!(j.edit(&[&wall], trim(Some(Stop::Near), false)).unwrap_err().contains("does not reach"));
        j.edit(&[&wall], extend(&cross, Some(Stop::Far))).unwrap();
        assert_eq!(j.at(&wall).1[0], x1);
        j.undo();

        // From its start: the door stays where it stands.
        let west = j.add("generic/wall", &[[-50.0, -100.0], [-50.0, 100.0]], 0.0);
        j.edit(&[&wall], extend(&west, None)).unwrap();
        assert_eq!((j.at(&wall).0[0], j.at(&wall).1[0]), (j.at(&west).1[0], x0));
        assert_eq!(j.at(&door), stands);
        // A column has no length to take on.
        let post = j.add("generic/column", &[[400.0, 0.0]], 0.0);
        assert!(j.edit(&[&post], extend(&west, None)).unwrap_err().contains("no length"));
    }

    #[test]
    fn a_beam_is_taken_on_over_what_holds_it() {
        let j = Job::new();
        let post = j.add("generic/column", &[[200.0, 0.0]], 0.0);
        let top = j.at(&post).1[2];
        let beam = j.add("generic/beam", &[[0.0, 0.0], [100.0, 0.0]], top);
        j.edit(&[&beam], Edit::Extend { to: post.clone(), stop: None }).unwrap();
        assert_eq!(j.at(&beam).1[0], j.at(&post).1[0], "over it, to bear");
        let d = j.now();
        assert!(d.things.iter().find(|t| t.id == beam).unwrap().links.iter().any(|l| l.word == "Bears on" && l.to == post));
        // Cut back again, it no longer follows the post.
        let short = j.add("generic/wall", &[[60.0, -50.0], [60.0, 50.0]], 0.0);
        j.edit(&[&beam], Edit::Trim { to: short.clone(), stop: Some(Stop::Near), shorter: true }).unwrap();
        assert_eq!((j.at(&beam).0[0], j.at(&beam).1[0]), (0.0, j.at(&short).0[0]));
        assert!(j.now().things.iter().find(|t| t.id == beam).unwrap().links.iter().all(|l| l.to != post), "{:?}", j.at(&beam));
    }

    /// ADR 0212.
    #[test]
    fn several_beams_are_cut_and_taken_on_together() {
        let j = Job::new();
        let beam = |y: f64, x: [f64; 2]| j.add("generic/beam", &[[x[0], y], [x[1], y]], 0.0);
        let l = [beam(0.0, [0.0, 200.0]), beam(48.0, [100.0, 260.0]), beam(96.0, [0.0, 120.0])];
        let cross = j.add("generic/wall", &[[150.0, -50.0], [150.0, 150.0]], 0.0);
        let (x0, x1) = (j.at(&cross).0[0], j.at(&cross).1[0]);
        let ends = || l.iter().map(|b| [j.at(b).0[0], j.at(b).1[0]]).collect::<Vec<_>>();
        let was = ends();
        let undo = j.now().undo;
        let (two, all) = ([l[0].as_str(), &l[1]], [l[0].as_str(), &l[1], &l[2]]);
        let trim = |shorter| Edit::Trim { to: cross.clone(), stop: Some(Stop::Near), shorter };
        let extend = |to: &str, stop| Edit::Extend { to: to.into(), stop: Some(stop) };

        // One cannot: none is cut, and it is named.
        let name = |id: &str| j.now().things.iter().find(|t| t.id == id).unwrap().name.clone();
        let why = j.edit(&all, trim(false)).unwrap_err();
        assert!(why.contains(&name(&l[2])) && why.contains("does not reach"), "{why}");
        assert_eq!((ends(), j.now().undo), (was.clone(), undo));

        // The second is longer past the wall, but all keep one side.
        let d = j.edit(&two, trim(false)).unwrap();
        assert_eq!(ends(), [[0.0, x0], [100.0, x0], was[2]]);
        assert_eq!(d.undo, undo + 1, "one step");
        // Two are there already, so only the third goes on.
        let d = j.edit(&all, extend(&cross, Stop::Near)).unwrap();
        assert_eq!(ends(), [[0.0, x0], [100.0, x0], [0.0, x0]]);
        assert!(d.notes[0].starts_with("Extended 3") && d.notes[0].ends_with("2 of them were there already"), "{:?}", d.notes);
        assert!(j.edit(&all, extend(&cross, Stop::Near)).unwrap_err().contains("already"));
        j.edit(&all, extend(&cross, Stop::Far)).unwrap();
        assert!(ends().iter().all(|e| e[1] == x1));
        assert!(j.edit(&[&l[0], &cross], trim(false)).unwrap_err().contains("Click what to trim"));
        for _ in 0..3 {
            j.undo();
        }
        assert_eq!(ends(), was);
        j.edit(&two, trim(true)).unwrap();
        assert_eq!(ends()[..2], [[x1, 200.0], [x1, 260.0]]);
    }

    /// ADR 0212: a beam that stands on a wall is cut with it, and the wall's
    /// door stays where it stands.
    #[test]
    fn a_wall_and_what_stands_on_it_are_cut_together() {
        let j = Job::new();
        let wall = j.add(WALL, &[[0.0, 0.0], [240.0, 0.0]], 0.0);
        let door = j.door(&wall, 150.0);
        let beam = j.add("generic/beam", &[[0.0, 2.0], [240.0, 2.0]], j.at(&wall).1[2]);
        let cross = j.add("generic/wall", &[[60.0, -50.0], [60.0, 50.0]], 0.0);
        let (x1, stands, up) = (j.at(&cross).1[0], j.at(&door), j.at(&beam).0[2]);
        j.edit(&[&wall, &beam], Edit::Trim { to: cross.clone(), stop: Some(Stop::Near), shorter: false }).unwrap();
        for id in [&wall, &beam] {
            assert_eq!((j.at(id).0[0], j.at(id).1[0]), (x1, 240.0));
        }
        assert_eq!((j.at(&door), j.at(&beam).0[2]), (stands, up));
        let d = j.now();
        assert!(d.things.iter().find(|t| t.id == beam).unwrap().links.iter().any(|l| l.word == "Bears on" && l.to == wall));
    }

    /// ADR 0212.
    #[test]
    fn several_line_up_each_by_itself_or_all_as_one() {
        let j = Job::new();
        let l = [j.add("generic/wall", &[[0.0, 10.0], [100.0, 10.0]], 0.0), j.add("generic/wall", &[[150.0, 25.0], [250.0, 25.0]], 0.0)];
        let to = j.add(WALL, &[[300.0, 0.0], [400.0, 0.0]], 0.0);
        let y = |id: &str| (j.at(id).0[1], j.at(id).1[1]);
        let mid = |id: &str| y(id).0 + y(id).1;
        let apart = y(&l[1]).0 - y(&l[0]).0;
        let undo = j.now().undo;
        let both = [l[0].as_str(), &l[1]];
        let align = |by, each| Edit::Align { to: to.clone(), by, each };
        let d = j.edit(&both, align(Stop::Middle, true)).unwrap();
        assert!(l.iter().all(|w| (mid(w) - mid(&to)).abs() < 0.05), "{:?}", l.iter().map(|w| y(w)).collect::<Vec<_>>());
        assert_eq!(d.undo, undo + 1);
        assert_eq!((j.at(&l[0]).0[0], j.at(&l[1]).0[0]), (0.0, 150.0), "only across themselves");
        assert!(j.edit(&both, align(Stop::Middle, true)).unwrap_err().contains("are lined up"));
        j.undo();
        j.edit(&both, align(Stop::Near, false)).unwrap();
        assert!((y(&l[1]).0 - y(&l[0]).0 - apart).abs() < 0.01, "as far apart as they were");
        j.undo();

        // Side by side they would land on each other.
        let beside = j.add("generic/wall", &[[0.0, 60.0], [100.0, 60.0]], 0.0);
        let e = j.edit(&[&l[0], &beside], align(Stop::Middle, true)).unwrap_err();
        assert!(e.contains("same place") && e.contains("Together"), "{e}");
        j.edit(&[&l[0], &beside], align(Stop::Middle, false)).unwrap();
    }

    /// ADR 0212.
    #[test]
    fn several_are_copied_in_one_step() {
        let j = Job::new();
        // Two short beams side by side in a long row still go by their own
        // way, not by the row's.
        let l = [j.add("generic/beam", &[[0.0, 0.0], [60.0, 0.0]], 0.0), j.add("generic/beam", &[[0.0, 200.0], [60.0, 200.0]], 0.0)];
        let both = [l[0].as_str(), &l[1]];
        let was = j.at(&l[0]);
        let undo = j.now().undo;
        let (d, new) = j.made(&both, Edit::Array { copies: 1, spacing_in: 24.0, way: Way::Across });
        assert_eq!((new.len(), d.undo), (2, undo + 1));
        assert!(new.iter().all(|id| j.at(id).0[0] == was.0[0] && [24.0, 224.0].iter().any(|y| (j.at(id).0[1] - was.0[1] - y).abs() < 0.02)));
        assert_eq!(j.undo().things.len(), 2);

        // Mirrored across the line one of them is on: that one is its own
        // image.
        let party = j.add(WALL, &[[100.0, -20.0], [100.0, 220.0]], 0.0);
        let (d, new) = j.made(&[&l[0], &l[1], &party], Edit::Mirror { across: thing(&party), keep: true });
        assert_eq!(new.len(), 2);
        assert!(d.notes.iter().any(|n| n.contains("right on the mirror line")), "{:?}", d.notes);

        // Doors in two walls, each along its own; and a door picked with its
        // wall goes with it.
        let other = j.add(WALL, &[[400.0, 0.0], [400.0, 240.0]], 0.0);
        let (a, b) = (j.door(&party, 40.0), j.door(&other, 40.0));
        let (x, y) = (j.doors(&party)[0], j.doors(&other)[0]);
        j.edit(&[&a, &b], Edit::Array { copies: 1, spacing_in: 60.0, way: Way::Along }).unwrap();
        assert_eq!((j.doors(&party), j.doors(&other)), (vec![x, x + 60.0], vec![y, y + 60.0]));
        assert!(j.edit(&[&a, &l[0]], Edit::Array { copies: 1, spacing_in: 60.0, way: Way::Up }).unwrap_err().contains("belongs to its wall"));
        let (_, new) = j.made(&[&other, &b], Edit::Array { copies: 1, spacing_in: 60.0, way: Way::Across });
        assert_eq!(new.len(), 3, "the wall and its two doors, once");
    }

    #[test]
    fn a_design_is_copied_with_a_document_of_its_own() {
        let j = Job::new();
        let d = j.w.draft.new_built(&j.p, j.project, NewBuilt { revision: j.now().revision, name: "Lug".into() }).unwrap();
        let id = d.things[0].id.clone();
        let of = d.things[0].built.unwrap().id;
        let mut dto = j.w.draft.get_design(&j.p, of).unwrap();
        for k in 1..=2 {
            let r = crate::design::Part {
                id: format!("P{k}"),
                name: format!("P{k}"),
                role: String::new(),
                material: String::new(),
                group: None,
                body: crate::design::Body::Block { x: "24\"".into(), y: "8\"".into(), z: "2\"".into() },
                holes: vec![],
                place: None,
                repeat: None,
                rels: vec![],
            };
            dto.design.parts.push(r);
        }
        j.w.draft.save_design(&j.p, of, SaveDesign { revision: dto.revision, design: dto.design }).unwrap();
        let (d, new) = j.made(&[&id], Edit::Array { copies: 2, spacing_in: 60.0, way: Way::Along });
        assert_eq!(new.len(), 2);
        let mut names: Vec<String> = d.things.iter().map(|t| t.name.clone()).collect();
        names.sort();
        assert_eq!(names, ["Lug", "Lug 2", "Lug 3"]);
        let was = j.at(&id);
        for t in d.things.iter().filter(|t| new.contains(&t.id)) {
            let b = t.built.unwrap();
            assert!(b.id != of && b.parts == 2, "{b:?}");
            assert_eq!(j.w.draft.get_design(&j.p, b.id).unwrap().design.parts.len(), 2);
            assert!([60.0, 120.0].contains(&(j.at(&t.id).0[0] - was.0[0])));
        }
        assert!(j.edit(&[&id], Edit::Mirror { across: Across::Line([[0.0, 0.0], [0.0, 90.0]]), keep: true }).unwrap_err().contains("part by part"));
    }
}

/// ADR 0205: walls of different types, all changed at once.
#[test]
fn several_things_change_together_and_what_rests_on_them_goes_with_them() {
    use crate::dto::{EditSeveral, NewDrawnAssembly, Several, SeveralChange};
    let w = world();
    let (eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let mut d = w.draft.drawn_model(&dft, project).unwrap();
    for (name, el) in [("One", 0.0), ("Two", 109.125)] {
        d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: name.into(), elevation_in: el }).unwrap();
    }
    let (one, two) = (d.levels[0].id.clone(), d.levels[1].id.clone());
    // Draws one, and answers its id.
    let mut draw = |proto: &str, on: &str, points: Vec<[f64; 2]>| {
        let had: Vec<String> = d.things.iter().map(|t| t.id.clone()).collect();
        d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: proto.into(), on: on.into(), outline: points.len() > 2, points, plane: None }).unwrap();
        d.things.iter().find(|t| !had.contains(&t.id)).unwrap().id.clone()
    };
    let a = draw("wall/wood-2x6-16", &one, vec![[0.0, 0.0], [288.0, 0.0]]);
    let b = draw("wall/wood-2x4-16", &one, vec![[0.0, 186.0], [288.0, 186.0]]);
    // Read from a plan, a floor and the wall on it stand on their level.
    let floor = draw("floor/wood-diaphragm", &two, vec![[0.0, 0.0], [288.0, 0.0], [288.0, 192.0], [0.0, 192.0]]);
    let walls = vec![a, b, draw("wall/wood-2x4-16", &one, vec![[400.0, 0.0], [500.0, 0.0]])];
    // The bottom of the floor and the tops of the first two walls, inches.
    let at = || {
        let m = w.draft.drawn_model(&dft, project).unwrap();
        let sub = w.draft.system().load(&dft, project).unwrap().model;
        let solved = ses_system::solve(&sub, &ses_system::builtin().unwrap());
        let q = ses_units::length::Q_PER_IN as f64;
        let z = |id: &str, top: usize| {
            let i = sub.index(&ses_system::ThingId::new(id)).unwrap();
            let b = crate::drawn::world_box(&solved.poses[i], [0.0; 3], solved.bodies[i].sizes().map(|l| l.quanta() as f64));
            [b.0[2], b.1[2]][top] / q
        };
        (z(&floor, 0), z(&walls[0], 1), z(&walls[1], 1), m.undo)
    };
    let (z, a, b, undo) = at();
    assert_eq!((z, a, b), (109.125, 109.125, 109.125));

    let shared = |things: &[&String]| w.draft.several(&dft, project, Several { things: things.iter().map(|s| s.to_string()).collect() }).unwrap();
    let edit = |who: &Principal, revision, things: &[&String], change| w.draft.edit_several(who, project, EditSeveral { revision, things: things.iter().map(|s| s.to_string()).collect(), change });
    let height = |to: Option<&str>| SeveralChange::Values(vec![("height".into(), to.map(String::from))]);
    let two_walls = [&walls[0], &walls[1]];

    let s = shared(&two_walls);
    let value = |s: &crate::dto::SeveralDto, n: &str| s.values.iter().find(|v| v.name == n).cloned();
    let h = value(&s, "height").unwrap();
    assert_eq!((h.texts.len(), h.here, h.number), (1, 0, true));
    assert_eq!(value(&s, "thickness").unwrap().texts.len(), 2, "a 2x6 and a 2x4 wall");
    assert_eq!(s.made_from.len(), 2);
    assert!(s.alternatives.iter().any(|x| x.proto == "wall/wood-2x6-24"));
    assert!(value(&shared(&[&walls[0], &floor]), "height").is_none(), "a floor has no height");

    // One height for both: the floor, on its level, goes with them.
    d = edit(&dft, d.revision, &two_walls, height(Some("10'"))).unwrap();
    assert_eq!(at(), (120.0, 120.0, 120.0, undo + 1));
    assert!(d.notes[0].contains("went with what it rests on"), "{:?}", d.notes);
    // One more undo step each, not one for each wall.
    d = w.draft.undo(&dft, project).unwrap();
    assert_eq!(at(), (109.125, 109.125, 109.125, undo));
    assert_eq!(value(&shared(&two_walls), "height").unwrap().here, 0);

    // Up by an amount, from what each has.
    d = edit(&dft, d.revision, &[&walls[2]], height(Some("9'"))).unwrap();
    d = edit(&dft, d.revision, &[&walls[0], &walls[1], &walls[2]], height(Some("+6\""))).unwrap();
    assert_eq!(at().0, 115.125);
    // Two of one type now differ in height, and only that is said of them.
    let differs = |d: &DrawnDto, id: &str| d.things.iter().find(|t| t.id == id).map(|t| (t.type_name.clone(), t.differs.clone())).unwrap();
    let said = |h: &str| vec![("height".to_string(), h.to_string())];
    assert_eq!((differs(&d, &walls[1]).1, differs(&d, &walls[2]).1), (said("9'-7 1/8\""), said("9'-6\"")));
    assert_eq!(differs(&d, &walls[0]), ("Wall, 2x6 @ 16".into(), vec![]), "the only one of its type");
    let h = value(&shared(&[&walls[0], &walls[1], &walls[2]]), "height").unwrap();
    assert_eq!(h.texts, [("9'-7 1/8\"".to_string(), 2), ("9'-6\"".to_string(), 1)]);

    // Only one of the two under the floor: it stays, and that is said.
    d = edit(&dft, d.revision, &[&walls[0]], height(Some("+6\""))).unwrap();
    assert_eq!((at().0, at().1), (115.125, 121.125));
    assert!(d.notes.iter().any(|n| n.contains("was left where it is")), "{:?}", d.notes);

    // One of them cannot: none changes, and it is named.
    let why = |r: ses_ports::SesResult<DrawnDto>| match r { Err(SesError::Invalid(why)) => why, o => panic!("{o:?}") };
    let was = w.draft.drawn_model(&dft, project).unwrap();
    let e = why(edit(&dft, d.revision, &[&walls[0], &walls[2]], height(Some("-9'-8\""))));
    let short = &d.things.iter().find(|t| t.id == walls[2]).unwrap().name;
    assert!(e.starts_with(short.as_str()) && e.contains("cannot go down"), "{e}");
    why(edit(&dft, d.revision, &two_walls, height(Some("tall"))));
    // A type that suits the wall and not the floor, which comes second.
    why(edit(&dft, d.revision, &[&walls[0], &floor], SeveralChange::Type("wall/wood-2x6-24".into())));
    let now = w.draft.drawn_model(&dft, project).unwrap();
    assert_eq!((now.things, now.undo), (was.things, was.undo));

    // A type for all of an assembly; back to what the library says.
    d = w.draft.new_assembly(&dft, project, NewDrawnAssembly { revision: now.revision, name: "Porch".into(), things: walls[1..].to_vec() }).unwrap();
    let porch = d.assemblies[0].id.clone();
    assert_eq!(shared(&[&porch, &walls[1]]).things.len(), 2, "once each");
    d = edit(&dft, d.revision, &[&porch], SeveralChange::Type("wall/wood-2x6-24".into())).unwrap();
    assert!(walls[1..].iter().all(|id| d.things.iter().find(|t| t.id == *id).unwrap().proto.as_deref() == Some("wall/wood-2x6-24")));
    d = edit(&dft, d.revision, &[&porch], height(None)).unwrap();
    assert!(walls[1..].iter().all(|id| differs(&d, id).1.is_empty()), "alike again");
    // Typed another way, or typed as its type has it, it is the same height.
    for (one, other) in [("10'", "120\""), ("9'-1 1/8\"", "")] {
        d = edit(&dft, d.revision, &[&walls[1]], height(Some(one))).unwrap();
        d = edit(&dft, d.revision, &[&walls[2]], height(Some(other).filter(|t| !t.is_empty()))).unwrap();
        assert!(walls[1..].iter().all(|id| differs(&d, id).1.is_empty()), "{one} and {other}");
    }
    d = edit(&dft, d.revision, &[&porch], height(None)).unwrap();
    assert_eq!(value(&shared(&[&porch]), "height").unwrap().here, 0);

    // Verified together, by an engineer, in one step.
    assert!(matches!(edit(&dft, d.revision, &[&porch], SeveralChange::Verify(true)), Err(SesError::Forbidden(_))));
    d = edit(&eng, d.revision, &[&porch, &walls[0]], SeveralChange::Verify(true)).unwrap();
    assert!(walls.iter().all(|id| d.things.iter().find(|t| t.id == *id).unwrap().verified.is_some()));
    assert_eq!(d.undo, 1, "the engineer's one step");
}

#[test]
fn a_named_system_takes_in_what_is_alike_and_lets_go_of_what_is_not() {
    use crate::dto::{EditSeveral, NewSystem, SetSystemRequest, SeveralChange, SystemTakes};
    let w = world();
    let (_, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let d = std::cell::RefCell::new(w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: "One".into(), elevation_in: 0.0 }).unwrap());
    let one = d.borrow().levels[0].id.clone();
    let rev = || d.borrow().revision;
    // Draws a wall, and answers its id.
    let draw = |proto: &str, y: f64| {
        let had: Vec<String> = d.borrow().things.iter().map(|t| t.id.clone()).collect();
        let now = w.draft.draw(&dft, project, DrawRequest { revision: rev(), proto: proto.into(), on: one.clone(), outline: false, points: vec![[0.0, y], [120.0, y]], plane: None }).unwrap();
        *d.borrow_mut() = now;
        d.borrow().things.iter().find(|t| !had.contains(&t.id)).unwrap().id.clone()
    };
    let height = |ids: &[&String], to: &str| {
        let change = SeveralChange::Values(vec![("height".into(), Some(to.into()))]);
        let now = w.draft.edit_several(&dft, project, EditSeveral { revision: rev(), things: ids.iter().map(|s| s.to_string()).collect(), change }).unwrap();
        *d.borrow_mut() = now;
    };
    let (a, b, c) = (draw("wall/wood-2x6-16", 0.0), draw("wall/wood-2x6-16", 200.0), draw("wall/wood-2x4-16", 400.0));
    // Made of one, it takes in the other like it, and not the 2x4 wall.
    let now = w.draft.new_system(&dft, project, NewSystem { revision: rev(), name: "Outer".into(), like: ses_ports::SystemFunction::lateral(), things: vec![a.clone()], takes_alike: true }).unwrap();
    *d.borrow_mut() = now;
    let own = d.borrow().systems[2].id.clone();
    let inside = || {
        let d = d.borrow();
        [&a, &b, &c].map(|id| d.things.iter().find(|t| t.id == *id).unwrap().systems.contains(&own))
    };
    let count = || d.borrow().things.iter().filter(|t| t.systems.contains(&own)).count();
    let what = || d.borrow().takes.iter().flat_map(|t| t.what.clone()).collect::<Vec<_>>();
    assert_eq!((inside(), d.borrow().undo), ([true, true, false], 5), "one step with the system");
    assert_eq!(what(), ["Wall, 2x6 @ 16, at the type's own sizes"]);

    // One drawn later joins, and one undo takes both back.
    draw("wall/wood-2x6-16", 600.0);
    assert_eq!(count(), 3);
    assert!(d.borrow().notes.iter().any(|n| n.contains("joined Outer")), "{:?}", d.borrow().notes);
    *d.borrow_mut() = w.draft.undo(&dft, project).unwrap();
    assert_eq!((count(), d.borrow().things.len()), (2, 3));

    // One that changes leaves. Changed back, it is in again.
    height(&[&b], "10'");
    assert_eq!(inside(), [true, false, false]);
    assert!(d.borrow().notes.iter().any(|n| n.contains("left Outer")), "{:?}", d.borrow().notes);
    height(&[&b], "9'-1 1/8\"");
    assert_eq!(inside(), [true, true, false]);
    // When all of them change, the system goes with them.
    height(&[&a, &b], "10'");
    assert_eq!((inside(), what()), ([true, true, false], vec!["Wall, 2x6 @ 16, height 10'-0\"".to_string()]));
    *d.borrow_mut() = w.draft.undo(&dft, project).unwrap();
    assert_eq!((inside(), what()), ([true, true, false], vec!["Wall, 2x6 @ 16, at the type's own sizes".to_string()]));

    // What a person takes out stays out, and what a person puts in stays in.
    let set = |id: &String, on: bool| {
        let now = w.draft.set_system(&dft, project, SetSystemRequest { revision: rev(), things: vec![id.clone()], function: own.clone(), on }).unwrap();
        *d.borrow_mut() = now;
    };
    set(&b, false);
    set(&c, true);
    height(&[&c], "8'");
    draw("wall/wood-2x4-16", 800.0);
    assert_eq!((inside(), count()), ([true, false, true], 2));
    set(&b, true);
    assert_eq!(inside(), [true, true, true]);

    // Renamed, it keeps its rule. In any size, a tall one is in too.
    let node: NodeRef = own.id().parse().unwrap();
    let now = w.draft.change_named(&dft, project, node, crate::dto::ChangeNamed { revision: rev(), name: Some("Shell".into()) }).unwrap();
    *d.borrow_mut() = now;
    assert_eq!(what().len(), 1);
    let takes = |revision, any_size| w.draft.system_takes(&dft, project, node, SystemTakes { revision, any_size });
    let now = takes(rev(), Some(true)).unwrap();
    *d.borrow_mut() = now;
    assert_eq!(what(), ["Wall, 2x6 @ 16, in any size", "Wood stud wall, 2x4 @ 16\", in any size"]);
    assert_eq!(count(), 4, "the other 2x4 wall came in");
    height(&[&a], "12'");
    assert!(inside()[0]);
    // Stopped, what is in it stays and nothing more comes.
    let now = takes(rev(), None).unwrap();
    *d.borrow_mut() = now;
    draw("wall/wood-2x6-16", 1000.0);
    height(&[&a], "9'");
    assert_eq!((count(), what().len()), (4, 0));
    assert!(matches!(takes(rev() - 1, Some(false)), Err(SesError::Conflict(_))));
}

/// A floor's own joists are on its framing plan, hide like any other piece,
/// and bring its load to the walls under them (ADR 0209).
#[test]
fn a_floors_own_joists_are_on_its_framing_sheet() {
    use crate::scan::{OnSheet, SheetPick, assembly, model::joists_id};
    let w = world();
    let (_eng, dft, project) = job(&w);
    ses_system::import_seeds(&*w.graph).unwrap();
    ses_system_store::protos::seed(&*w.graph).unwrap();
    let id = w.draft.create_scan(&dft, project, "Sample set", &ses_plan_read::sample::cad_plan_pdf()).unwrap().summary.id;
    let d = w.draft.drawn_model(&dft, project).unwrap();
    let d = w.draft.propose_scan(&dft, project, ProposeRequest { revision: d.revision, scan: id }).unwrap();
    let sheets = || w.draft.scan_sheets(&dft, id, false).unwrap();
    assert!(!sheets().iter().any(|s| s.title.contains("FLOOR FRAMING")), "a slab on the ground is not framed");

    // A joist floor up on the plan's walls.
    let walls: Vec<ses_system::ThingId> = d.things.iter().filter(|t| t.kind.starts_with("wall")).map(|t| ses_system::ThingId::new(t.id.clone())).collect();
    let saved = w.draft.system().load(&dft, project).unwrap();
    let solved = ses_system::solve(&saved.model, &ses_system::builtin().unwrap());
    let boxes: Vec<_> = walls.iter().map(|t| saved.model.index(t).unwrap()).map(|i| crate::drawn::world_box(&solved.poses[i], [0.0; 3], solved.bodies[i].sizes().map(|l| l.quanta() as f64))).collect();
    let q = ses_units::length::Q_PER_IN as f64;
    let lo = [0, 1, 2].map(|k| boxes.iter().map(|b| b.0[k]).fold(f64::MAX, f64::min) / q);
    let hi = [0, 1, 2].map(|k| boxes.iter().map(|b| b.1[k]).fold(f64::MIN, f64::max) / q);
    let d = w.draft.add_level(&dft, project, NewLevel { revision: d.revision, name: "Upper floor".into(), elevation_in: hi[2] }).unwrap();
    let on = d.levels.iter().find(|l| l.name == "Upper floor").unwrap().id.clone();
    let points = vec![[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
    let d = w.draft.draw(&dft, project, DrawRequest { revision: d.revision, proto: assembly::JOISTS.into(), on, outline: true, points, plane: None }).unwrap();
    let floor = d.things.iter().find(|t| t.proto.as_deref() == Some(assembly::JOISTS)).unwrap().id.clone();
    let joists = joists_id(&ses_system::ThingId::new(floor.clone())).to_string();
    let framing = || sheets().into_iter().find(|s| s.title.contains("FLOOR FRAMING")).expect("the floor has a framing sheet");
    let s = framing();
    let on = |s: &crate::scan::SheetSvg| s.pieces.iter().find(|p| p.id == joists).map(|p| p.on);
    assert_eq!(on(&s), Some(OnSheet::Rule));
    assert!(s.svg.contains("11 7/8&quot; TJI 210 JOISTS @ 16&quot; O.C."), "called by their size");
    assert!(s.pieces.iter().any(|p| walls.iter().any(|w| w.as_str() == p.id) && p.why.contains("holds up Joists of")), "{:?}", s.pieces);

    assert!(s.svg.contains("SPAN 19'-6 1/2"), "between the middles of the walls");

    // What the wall under it carries is that floor, once.
    let long = walls.iter().zip(&boxes).find(|(_, b)| b.1[0] - b.0[0] > 20.0 * 12.0 * q).unwrap().0;
    let saved = w.draft.system().load(&dft, project).unwrap();
    let sub = crate::drawn::sub_model(&saved.model, &super::DraftService::model_id(&saved).unwrap());
    let at = ses_system::solve(&sub, &ses_system::builtin().unwrap());
    let (model, solved) = super::takedown::for_sheets(w.graph.as_ref(), project, &sub, &at).unwrap();
    let on_wall = crate::scan::takedown::Takedown::new(&model, &solved).framing(long, &mut Default::default());
    assert_eq!(on_wall.len(), 1, "{on_wall:?}");
    assert!(on_wall[0].surface == "floor" && (on_wall[0].width - 10.0).abs() < 0.3, "half of 19'-6 1/2 and its bearing: {on_wall:?}");

    // Hidden and put back, and the floor itself stays what it was.
    let pick = |show| w.draft.pick_on_sheet(&dft, id, &SheetPick { sheet: s.key.clone(), piece: joists.clone(), show }).unwrap();
    pick(Some(false));
    assert_eq!(on(&framing()), Some(OnSheet::Hidden));
    pick(None);
    assert_eq!(on(&framing()), Some(OnSheet::Rule));
}
