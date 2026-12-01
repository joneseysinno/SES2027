use std::sync::Arc;

use ses_graph::GraphDb;
use ses_ports::{
    Graph, NodeRef, Op, Principal, ProjectBasics, ProjectWork, Role, SesError, SuiteMeta, spaces,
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
            Op::put_json(node, &serde_json::json!({ "name": name })).unwrap(),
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
    w.project.ensure_member(&eng, project, dft.person).unwrap();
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
