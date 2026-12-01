//! These tests build the project and its membership by hand, through the
//! graph, to show the suite needs nothing from the project crate.

use std::sync::{Arc, Mutex};

use serde_json::json;
use ses_graph::GraphDb;
use ses_ports::shared::kinds as shared_kinds;
use ses_ports::{
    ActivityLog, Endpoint, Graph, NewEdge, NodeRef, Op, Principal, Role, SesError, SesResult,
    SuiteMeta, spaces,
};

use super::AnalysisService;
use crate::AnalysisSuite;
use crate::dto::*;

#[derive(Default)]
struct Feed(Mutex<Vec<(NodeRef, NodeRef, String)>>);

impl ActivityLog for Feed {
    fn record(&self, project: NodeRef, actor: NodeRef, summary: &str) -> SesResult<()> {
        self.0
            .lock()
            .unwrap()
            .push((project, actor, summary.to_string()));
        Ok(())
    }
}

struct World {
    svc: AnalysisService,
    graph: Arc<GraphDb>,
    feed: Arc<Feed>,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON, spaces::PROJECT]).unwrap();
    graph.declare(AnalysisSuite.spaces()).unwrap();
    let feed = Arc::new(Feed::default());
    let svc = AnalysisService::new(graph.clone(), feed.clone());
    World {
        svc,
        graph,
        feed,
        _dir: dir,
    }
}

fn person(w: &World, roles: &[Role]) -> Principal {
    let node = w.graph.alloc_node(spaces::PERSON).unwrap();
    w.graph
        .apply(vec![Op::put_json(node, &json!({})).unwrap()])
        .unwrap();
    Principal {
        person: node,
        name: "n".into(),
        email: "e@x.co".into(),
        roles: roles.to_vec(),
    }
}

fn project_with(w: &World, members: &[&Principal]) -> NodeRef {
    let project = w.graph.alloc_node(spaces::PROJECT).unwrap();
    let mut ops = vec![Op::put_json(project, &json!({ "code": "P" })).unwrap()];
    for m in members {
        ops.push(Op::Link(NewEdge::new(
            shared_kinds::MEMBER,
            vec![
                Endpoint::new("person", m.person),
                Endpoint::new("project", project),
            ],
        )));
    }
    w.graph.apply(ops).unwrap();
    project
}

fn pad_input() -> serde_json::Value {
    json!({
        "outrigger_reaction_kips": 60.0,
        "pad_length_ft": 6.0,
        "pad_width_ft": 6.0,
        "allowable_pressure_psf": 2500.0,
        "pad_self_weight_kips": 3.0
    })
}

fn new_run(title: &str) -> NewRun {
    NewRun {
        calculator: "crane_pad_bearing".into(),
        title: title.into(),
        input: Some(pad_input()),
    }
}

#[test]
fn a_member_engineer_runs_and_the_server_computes_the_result() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);

    let run = w.svc.create_run(&eng, project, new_run("Pad A")).unwrap();
    assert_eq!(run.title, "Pad A");
    assert_eq!(run.version, 1);
    assert_eq!(run.calculator_name, "Crane pad bearing check");
    let pressure = run.result["applied_pressure_psf"].as_f64().unwrap();
    assert!((pressure - 1750.0).abs() < 1e-9, "63 kips / 36 sf");
    assert_eq!(run.result["passes"], json!(true));
    assert_eq!(run.author, eng.person);

    let feed = w.feed.0.lock().unwrap();
    assert_eq!(feed.len(), 1);
    assert_eq!(feed[0].0, project);
    assert!(feed[0].2.contains("Pad A"));
}

#[test]
fn blank_titles_default_to_the_calculator_name() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let run = w.svc.create_run(&eng, project, new_run("   ")).unwrap();
    assert_eq!(run.title, run.calculator_name);
}

#[test]
fn only_engineers_on_the_project_may_run() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let outsider = person(&w, &[Role::Engineer]);
    let drafter = person(&w, &[Role::Drafter]);
    let admin = person(&w, &[Role::Admin]);
    let project = project_with(&w, &[&eng, &drafter]);

    assert!(matches!(
        w.svc.create_run(&drafter, project, new_run("x")),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.create_run(&outsider, project, new_run("x")),
        Err(SesError::Forbidden(_))
    ));
    assert!(w.svc.create_run(&admin, project, new_run("x")).is_ok());
    assert!(w.svc.create_run(&eng, project, new_run("x")).is_ok());
}

#[test]
fn bad_input_and_unknown_calculators_are_rejected_without_saving() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);

    let mut zero = pad_input();
    zero["pad_length_ft"] = json!(0.0);
    let err = w
        .svc
        .create_run(
            &eng,
            project,
            NewRun {
                calculator: "crane_pad_bearing".into(),
                title: String::new(),
                input: Some(zero),
            },
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Invalid(_)));

    let err = w
        .svc
        .create_run(
            &eng,
            project,
            NewRun {
                calculator: "nope".into(),
                title: String::new(),
                input: Some(pad_input()),
            },
        )
        .unwrap_err();
    assert!(matches!(err, SesError::NotFound(_)));

    let err = w
        .svc
        .create_run(
            &eng,
            project,
            NewRun {
                calculator: "crane_pad_bearing".into(),
                title: String::new(),
                input: Some(json!([1, 2])),
            },
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Invalid(_)));

    let long = "x".repeat(121);
    assert!(matches!(
        w.svc.create_run(&eng, project, new_run(&long)),
        Err(SesError::Invalid(_))
    ));

    assert!(w.svc.list_runs(&eng, project).unwrap().is_empty());
    assert!(w.feed.0.lock().unwrap().is_empty());
}

#[test]
fn a_client_cannot_smuggle_in_its_own_result() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let mut input = pad_input();
    input["demand_capacity_ratio"] = json!(0.01);
    input["passes"] = json!(true);
    input["outrigger_reaction_kips"] = json!(500.0);
    let run = w
        .svc
        .create_run(
            &eng,
            project,
            NewRun {
                calculator: "crane_pad_bearing".into(),
                title: String::new(),
                input: Some(input),
            },
        )
        .unwrap();
    assert_eq!(run.result["passes"], json!(false));
    assert!(run.result["demand_capacity_ratio"].as_f64().unwrap() > 1.0);
}

#[test]
fn history_is_newest_first_and_follows_project_visibility() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let drafter = person(&w, &[Role::Drafter]);
    let stranger = person(&w, &[Role::Drafter]);
    let accountant = person(&w, &[Role::Accountant]);
    let project = project_with(&w, &[&eng, &drafter]);
    let other = project_with(&w, &[&eng]);

    let first = w.svc.create_run(&eng, project, new_run("first")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    let second = w.svc.create_run(&eng, project, new_run("second")).unwrap();
    w.svc.create_run(&eng, other, new_run("elsewhere")).unwrap();

    let runs = w.svc.list_runs(&drafter, project).unwrap();
    assert_eq!(
        runs.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["second", "first"]
    );
    assert_eq!(w.svc.get_run(&drafter, first.id).unwrap().project, project);
    assert_eq!(w.svc.list_runs(&accountant, project).unwrap().len(), 2);

    assert!(matches!(
        w.svc.list_runs(&stranger, project),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.get_run(&stranger, second.id),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc
            .get_run(&eng, NodeRef::new(spaces::ANALYSIS_RUN.id, 999)),
        Err(SesError::NotFound(_))
    ));
    assert!(matches!(
        w.svc.get_run(&eng, project),
        Err(SesError::NotFound(_))
    ));
    assert!(matches!(
        w.svc.list_runs(&eng, NodeRef::new(spaces::PROJECT.id, 999)),
        Err(SesError::NotFound(_))
    ));
}

#[test]
fn runs_keep_their_calculator_version() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let run = w.svc.create_run(&eng, project, new_run("v")).unwrap();
    let again = w.svc.get_run(&eng, run.id).unwrap();
    assert_eq!(again, run);
    assert_eq!(
        again.version,
        crate::find("crane_pad_bearing").unwrap().version()
    );
}

#[test]
fn the_server_designs_both_kinds_of_retaining_wall() {
    use crate::retaining_wall::{self as rw, WallType};
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);

    for (name, wall) in [
        ("Cantilever", rw::Inputs::cantilever_example()),
        ("Basement", rw::Inputs::default()),
    ] {
        let input = serde_json::to_value(&wall).unwrap();
        let run = w
            .svc
            .create_run(
                &eng,
                project,
                NewRun {
                    calculator: rw::ID.into(),
                    title: name.into(),
                    input: Some(input),
                },
            )
            .unwrap();
        assert_eq!(run.calculator_name, "Retaining wall");
        let out: rw::RetainingWallResult = serde_json::from_value(run.result).unwrap();
        assert!(out.designed, "{name}: {}", out.message);
        assert_eq!(out.wall.kind == WallType::Cantilever, name == "Cantilever");
    }
}

#[test]
fn update_rewrites_the_same_run_in_place() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let first = w.svc.create_run(&eng, project, new_run("Pad A")).unwrap();
    assert!(first.updated_at.is_none());

    let mut wider = pad_input();
    wider["pad_length_ft"] = json!(8.0);
    wider["pad_width_ft"] = json!(8.0);
    std::thread::sleep(std::time::Duration::from_millis(3));
    let updated = w
        .svc
        .update_run(
            &eng,
            first.id,
            SaveRun {
                title: "Pad A wider".into(),
                input: wider,
            },
        )
        .unwrap();

    assert_eq!(updated.id, first.id);
    assert_eq!(updated.project, project);
    assert_eq!(updated.title, "Pad A wider");
    assert_eq!(updated.author, first.author);
    assert_eq!(updated.created_at, first.created_at);
    assert!(updated.updated_at.is_some());
    assert!(updated.updated_at.unwrap() >= first.created_at);
    let pressure = updated.result["applied_pressure_psf"].as_f64().unwrap();
    assert!((pressure - 984.375).abs() < 1e-6, "63 kips / 64 sf");

    let listed = w.svc.list_runs(&eng, project).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, first.id);
    assert_eq!(listed[0].title, "Pad A wider");
}

#[test]
fn only_engineers_on_the_project_may_update_or_delete() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let outsider = person(&w, &[Role::Engineer]);
    let drafter = person(&w, &[Role::Drafter]);
    let project = project_with(&w, &[&eng, &drafter]);
    let run = w.svc.create_run(&eng, project, new_run("Pad A")).unwrap();
    let body = SaveRun {
        title: "x".into(),
        input: pad_input(),
    };

    assert!(matches!(
        w.svc.update_run(&drafter, run.id, body.clone()),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.update_run(&outsider, run.id, body.clone()),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.delete_run(&drafter, run.id),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.delete_run(&outsider, run.id),
        Err(SesError::Forbidden(_))
    ));
    assert!(w.svc.update_run(&eng, run.id, body).is_ok());
}

#[test]
fn delete_removes_the_run_from_the_project() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let run = w.svc.create_run(&eng, project, new_run("Pad A")).unwrap();
    w.svc.delete_run(&eng, run.id).unwrap();

    assert!(w.svc.list_runs(&eng, project).unwrap().is_empty());
    assert!(matches!(
        w.svc.get_run(&eng, run.id),
        Err(SesError::NotFound(_))
    ));
    let feed = w.feed.0.lock().unwrap();
    assert!(feed.iter().any(|(_, _, s)| s.contains("deleted")));
}

#[test]
fn blank_create_uses_the_calculator_defaults() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let run = w
        .svc
        .create_run(
            &eng,
            project,
            NewRun {
                calculator: "crane_pad_bearing".into(),
                title: String::new(),
                input: None,
            },
        )
        .unwrap();
    assert_eq!(run.title, "Crane pad bearing check");
    assert!(run.input.is_object());
    assert_eq!(run.result["passes"], json!(true));
}

#[test]
fn update_snapshots_the_prior_save_into_history() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let first = w.svc.create_run(&eng, project, new_run("Pad A")).unwrap();
    assert!(w.svc.list_run_history(&eng, first.id).unwrap().is_empty());

    let mut wider = pad_input();
    wider["pad_length_ft"] = json!(8.0);
    wider["pad_width_ft"] = json!(8.0);
    w.svc
        .update_run(
            &eng,
            first.id,
            SaveRun {
                title: "Pad A wider".into(),
                input: wider,
            },
        )
        .unwrap();

    let hist = w.svc.list_run_history(&eng, first.id).unwrap();
    assert_eq!(hist.len(), 1);
    assert_eq!(hist[0].title, "Pad A");
    assert_eq!(hist[0].input["pad_length_ft"], json!(6.0));

    // Same content again does not add another history row.
    let again = w.svc.get_run(&eng, first.id).unwrap();
    w.svc
        .update_run(
            &eng,
            first.id,
            SaveRun {
                title: again.title.clone(),
                input: again.input.clone(),
            },
        )
        .unwrap();
    assert_eq!(w.svc.list_run_history(&eng, first.id).unwrap().len(), 1);

    w.svc.delete_run(&eng, first.id).unwrap();
    assert!(matches!(
        w.svc.list_run_history(&eng, first.id),
        Err(SesError::NotFound(_))
    ));
}
