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
    graph.declare(&[spaces::PERSON, spaces::PROJECT, spaces::OFFICE_DEFAULTS, spaces::OFFICE_START]).unwrap();
    graph.declare(AnalysisSuite.spaces()).unwrap();
    graph.declare(ses_calc_store::SPACES).unwrap();
    let feed = Arc::new(Feed::default());
    let calcs = Arc::new(
        ses_calc_store::CalcStore::new(graph.clone(), Arc::new(ses_calcs::registry()), feed.clone())
            .with_source(Arc::new(super::CriteriaSource::new(graph.clone()))),
    );
    let svc = AnalysisService::new(graph.clone(), feed.clone(), calcs);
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
        .apply(vec![Op::Put { node, payload: vec![0], tags: vec![] }])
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
    let mut ops = vec![Op::Put { node: project, payload: vec![0], tags: vec![] }];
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
        ..NewRun::default()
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
                ..NewRun::default()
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
                ..NewRun::default()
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
                ..NewRun::default()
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
                ..NewRun::default()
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
        ses_calcs::registry().find("crane_pad_bearing").unwrap().version().major as u32
    );
}

#[test]
fn the_server_designs_both_kinds_of_retaining_wall() {
    use calc_retaining_wall::{self as rw, WallType};
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);

    for (name, wall) in [
        // The examples carry hand-test sizes; the run checks *your* sizes,
        // so start from the optimizer's (as a new sheet does, ADR 0035).
        ("Cantilever", rw::Inputs::cantilever_example().with_optimized_sizes()),
        ("Basement", rw::Inputs::default().with_optimized_sizes()),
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
                    ..NewRun::default()
                },
            )
            .unwrap();
        assert_eq!(run.calculator_name, "Retaining wall");
        let out: rw::RetainingWallResult = serde_json::from_value(run.result).unwrap();
        assert!(out.designed, "{name}: {}", out.message);
        let opt = out.optimized.as_ref().expect("the optimized design rides along");
        assert!(opt.designed, "{name} optimized: {}", opt.message);
        assert!(!run.governing.is_empty(), "{name}: every method reports governing ratios");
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
                exprs: Default::default(),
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
        exprs: Default::default(),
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
                ..NewRun::default()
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
                exprs: Default::default(),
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
                exprs: Default::default(),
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

#[test]
fn quick_saves_share_one_history_row() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let run = w.svc.create_run(&eng, project, new_run("Pad A")).unwrap();
    for len in [7.0, 8.0, 9.0] {
        let mut input = pad_input();
        input["pad_length_ft"] = json!(len);
        w.svc
            .update_run(&eng, run.id, SaveRun { title: "Pad A".into(), input, exprs: Default::default() })
            .unwrap();
    }
    // Three auto-saves in one sitting: one snapshot of where the session began.
    let hist = w.svc.list_run_history(&eng, run.id).unwrap();
    assert_eq!(hist.len(), 1);
    assert_eq!(hist[0].input["pad_length_ft"], json!(6.0));
    assert_eq!(
        w.svc.get_run(&eng, run.id).unwrap().input["pad_length_ft"],
        json!(9.0)
    );
}

fn save_wind(w: &World, p: &Principal, project: NodeRef, expected: u32, mph: f64) -> SesResult<u32> {
    let mut criteria = w.svc.get_criteria(p, project)?.criteria;
    criteria.wind_site.wind_speed_mph = mph;
    let dto = w.svc.save_criteria(
        p,
        project,
        crate::dto::SaveCriteria {
            expected_revision: expected,
            criteria,
        },
    )?;
    Ok(dto.criteria.revision)
}

#[test]
fn criteria_auto_saves_update_in_place_but_still_check_the_revision() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let other = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng, &other]);

    let r1 = save_wind(&w, &eng, project, 0, 110.0).unwrap();
    let r2 = save_wind(&w, &eng, project, r1, 115.0).unwrap();
    let r3 = save_wind(&w, &eng, project, r2, 120.0).unwrap();
    assert_eq!((r1, r2, r3), (1, 2, 3));
    // Same person, same sitting: one node rewritten in place (no new
    // history node), yet the ledger kept each copy and history lists them.
    assert_eq!(w.graph.list(spaces::ANALYSIS_CRITERIA).unwrap().len(), 1);
    let speeds: Vec<_> = w
        .svc
        .get_criteria(&eng, project)
        .unwrap()
        .history
        .iter()
        .map(|h| h.input["wind_site"]["wind_speed_mph"].clone())
        .collect();
    assert_eq!(speeds, vec![json!(115.0), json!(110.0)]);

    // A stale revision is still refused.
    assert!(matches!(
        save_wind(&w, &eng, project, r1, 125.0),
        Err(SesError::Conflict(_))
    ));

    // Someone else's save starts a new history row.
    let r4 = save_wind(&w, &other, project, r3, 130.0).unwrap();
    let dto = w.svc.get_criteria(&eng, project).unwrap();
    assert_eq!(r4, 4);
    assert_eq!(dto.criteria.wind_site.wind_speed_mph, 130.0);
    assert_eq!(dto.history.len(), 3);
    assert_eq!(dto.history[0].input["wind_site"]["wind_speed_mph"], json!(120.0));

    // A longer chain still ends (history used to loop back on the oldest row).
    let r5 = save_wind(&w, &eng, project, r4, 135.0).unwrap();
    save_wind(&w, &other, project, r5, 140.0).unwrap();
    let speeds: Vec<_> = w
        .svc
        .get_criteria(&eng, project)
        .unwrap()
        .history
        .iter()
        .map(|h| h.input["wind_site"]["wind_speed_mph"].clone())
        .collect();
    assert_eq!(
        speeds,
        vec![json!(135.0), json!(130.0), json!(120.0), json!(115.0), json!(110.0)]
    );
}

#[test]
fn criteria_a_run_used_are_never_changed_in_place() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);

    let r1 = save_wind(&w, &eng, project, 0, 110.0).unwrap();
    // The retaining wall reads the criteria port, so its run links to rev 1.
    let wall = NewRun { calculator: "retaining_wall".into(), title: "Wall A".into(), input: None, ..NewRun::default() };
    let run = w.svc.create_run(&eng, project, wall).unwrap();
    // Same person, same sitting, but a run now points at rev 1: keep it.
    let r2 = save_wind(&w, &eng, project, r1, 120.0).unwrap();
    assert_eq!(r2, 2);
    let dto = w.svc.get_criteria(&eng, project).unwrap();
    assert_eq!(dto.history.len(), 1);
    assert_eq!(dto.history[0].input["wind_site"]["wind_speed_mph"], json!(110.0));
    let again = w.svc.get_run(&eng, run.id).unwrap();
    assert_eq!(again.criteria_revision, 1);
    assert!(again.stale, "the criteria moved on after the run");
}

#[test]
fn runs_that_do_not_read_criteria_do_not_pin_them() {
    // A crane pad never read the criteria (it ignored them before calc
    // nodes, too). It draws no input edge, so criteria stay editable in
    // place and the run never goes stale over them.
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let r1 = save_wind(&w, &eng, project, 0, 110.0).unwrap();
    let run = w.svc.create_run(&eng, project, new_run("Pad A")).unwrap();
    save_wind(&w, &eng, project, r1, 120.0).unwrap();
    // Still one criteria node: the save rewrote it in place.
    assert_eq!(w.graph.list(spaces::ANALYSIS_CRITERIA).unwrap().len(), 1);
    let again = w.svc.get_run(&eng, run.id).unwrap();
    assert!(!again.stale);
    assert_eq!(again.criteria_revision, 0);
}

#[test]
fn a_run_saved_from_a_stale_copy_is_refused() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let run = w.svc.create_run(&eng, project, new_run("Pad A")).unwrap();
    assert_eq!(run.revision, 1);
    let at = |v: u64| ses_ports::ExpectVersion { version: Some(v) };
    let save = |len: f64| {
        let mut input = pad_input();
        input["pad_length_ft"] = json!(len);
        SaveRun { title: "Pad A".into(), input, exprs: Default::default() }
    };
    let first = w.svc.update_run_at(&eng, run.id, save(7.0), at(1)).unwrap();
    assert_eq!(first.revision, 2);
    assert!(matches!(
        w.svc.update_run_at(&eng, run.id, save(8.0), at(1)),
        Err(SesError::Conflict(_))
    ));
    assert_eq!(w.svc.get_run(&eng, run.id).unwrap().input["pad_length_ft"], json!(7.0));
    assert_eq!(w.svc.update_run_at(&eng, run.id, save(8.0), at(2)).unwrap().revision, 3);
}

fn service_on(dir: &std::path::Path) -> World {
    let graph = Arc::new(GraphDb::open(dir).unwrap());
    graph.declare(&[spaces::PERSON, spaces::PROJECT, spaces::OFFICE_DEFAULTS, spaces::OFFICE_START]).unwrap();
    graph.declare(AnalysisSuite.spaces()).unwrap();
    graph.declare(ses_calc_store::SPACES).unwrap();
    let feed = Arc::new(Feed::default());
    let calcs = Arc::new(
        ses_calc_store::CalcStore::new(graph.clone(), Arc::new(ses_calcs::registry()), feed.clone())
            .with_source(Arc::new(super::CriteriaSource::new(graph.clone()))),
    );
    let svc = AnalysisService::new(graph.clone(), feed.clone(), calcs);
    World { svc, graph, feed, _dir: tempfile::tempdir().unwrap() }
}

fn roof(id: &str) -> ses_criteria::BuildingSurface {
    ses_criteria::BuildingSurface {
        id: id.into(),
        name: "Roof".into(),
        kind: ses_criteria::SurfaceKind::Roof,
        dead_psf: 15.0,
        occupancy: ses_criteria::LiveLoadOccupancy::OrdinaryRoof,
        live_override_psf: None,
        serves: None,
        loads: Some(vec![
            ses_criteria::SurfaceLoad::derived(ses_criteria::LoadType::Snow),
            ses_criteria::SurfaceLoad { load: ses_criteria::LoadType::Ice, psf: Some(3.0) },
            ses_criteria::SurfaceLoad { load: ses_criteria::LoadType::Rain, psf: Some(5.0) },
        ]),
    }
}

fn save_with(w: &World, p: &Principal, project: NodeRef, f: impl FnOnce(&mut ses_criteria::DesignCriteria)) -> CriteriaDto {
    let mut c = w.svc.get_criteria(p, project).unwrap().criteria;
    let expected = c.revision;
    f(&mut c);
    w.svc
        .save_criteria(p, project, SaveCriteria { expected_revision: expected, criteria: c })
        .unwrap()
}

#[test]
fn criteria_loads_and_materials_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (eng, project) = {
        let w = service_on(dir.path());
        let eng = person(&w, &[Role::Engineer]);
        let project = project_with(&w, &[&eng]);
        save_with(&w, &eng, project, |c| {
            c.site.address = "1 Main".into();
            c.materials.concrete_fc_psi = 3000.0;
            c.surfaces.push(roof("s1"));
        });
        (eng, project)
    };
    let w = service_on(dir.path());
    let c = w.svc.get_criteria(&eng, project).unwrap().criteria;
    assert_eq!(c.site.address, "1 Main");
    assert_eq!(c.materials.concrete_fc_psi, 3000.0);
    assert_eq!(c.surfaces.len(), 1);
    let loads = c.surfaces[0].loads.clone().unwrap();
    assert_eq!(loads.len(), 3);
    assert_eq!(loads[1].psf, Some(3.0));
}

/// The model of a house with one gable roof, as drafting sends it.
struct DrawnHouse;

impl ses_ports::ShapeSource for DrawnHouse {
    fn shape(&self, _: NodeRef) -> SesResult<Option<serde_json::Value>> {
        let ring = [[10.0, 5.0, 50.0, 5.5], [10.0, 32.5, 50.0, 33.0], [10.0, 5.0, 10.5, 33.0], [49.5, 5.0, 50.0, 33.0]];
        let walls: Vec<_> = ring.iter().map(|p| json!({ "plan": p, "bottom": 1.5, "top": 10.5 })).collect();
        let slope = json!({ "form": "gable", "pitch": 6.0, "ridge": "x", "heel": 0.75, "eave": 2.0, "rake": 1.0 });
        Ok(Some(json!({ "roofs": [{ "id": "44.ab", "name": "Main roof", "plan": [10.0, 5.0, 50.0, 33.0], "bottom": 10.5, "slope": slope }], "walls": walls })))
    }
}

/// ADR 0218: the model's sizes are read by who may read the criteria, saved
/// like typed ones, and are the same sizes the next time.
#[test]
fn the_models_sizes_are_saved_with_the_criteria() {
    use ses_criteria::parts::drawn::{Said, differences, propose};
    let mut w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    assert!(w.svc.drawn_shape(&eng, project).unwrap().roofs.is_empty(), "nothing is drawn");
    w.svc = w.svc.with_shapes(Arc::new(DrawnHouse));
    let outsider = person(&w, &[Role::Engineer]);
    assert!(w.svc.drawn_shape(&outsider, project).is_err());
    let shape = w.svc.drawn_shape(&eng, project).unwrap();
    save_with(&w, &eng, project, |c| c.building = propose(&shape, &Said::default(), &c.building).building);
    let kept = w.svc.get_criteria(&eng, project).unwrap().criteria.building;
    let b = &kept.blocks[0];
    assert_eq!((b.name.as_str(), b.length, b.width, b.eave_ft, b.overhang.south), ("Main roof", 40.0, 28.0, 11.25, 2.0));
    let again = propose(&shape, &Said::default(), &kept);
    assert_eq!(differences(&kept, &again.building), Vec::<String>::new());
    assert_eq!(again.building, kept);
}

#[test]
fn every_auto_save_can_be_restored_from_history() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    save_with(&w, &eng, project, |c| c.site.address = "1 Main".into());
    // An accidental wipe in the same sitting rewrites the node in place...
    save_with(&w, &eng, project, |c| c.site.address.clear());
    // ...but the ledger kept the copy before it, and history lists it.
    let dto = w.svc.get_criteria(&eng, project).unwrap();
    assert_eq!(dto.criteria.site.address, "");
    assert_eq!(dto.history.len(), 1);
    assert_eq!(dto.history[0].input["site"]["address"], json!("1 Main"));
    assert_eq!(dto.history[0].title, "Revision 1");
}

#[test]
fn an_old_criteria_copy_shows_the_surfaces_it_had_then() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    save_with(&w, &eng, project, |c| {
        c.surfaces.push(roof("s1"));
    });
    save_with(&w, &eng, project, |c| {
        c.surfaces.clear();
        c.surfaces.push(roof("s2"));
    });
    let dto = w.svc.get_criteria(&eng, project).unwrap();
    assert_eq!(dto.criteria.surfaces[0].id, "s2");
    assert_eq!(dto.history.len(), 1);
    let old = dto.history[0].input["surfaces"].as_array().unwrap();
    assert_eq!(old.len(), 1);
    assert_eq!(old[0]["id"], json!("s1"));
}

#[test]
fn criteria_values_are_shared_nodes_and_only_changed_ones_move() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    save_with(&w, &eng, project, |c| {
        c.wind_site.wind_speed_mph = 110.0;
        c.surfaces.push(roof("s1"));
    });
    let before = w.svc.criteria_values(&eng, project).unwrap();
    let by_key = |vs: &[CriteriaValueDto], k: &str| vs.iter().find(|v| v.key == k).cloned().unwrap();
    let fc = by_key(&before, "material/fc");
    assert_eq!(fc.value, 2500.0, "office default f'c");
    assert_eq!(fc.concept.as_deref(), Some("concrete.fc"));
    assert!(fc.symbols.iter().any(|s| s == "ACI 318-19 f′c"));
    assert_eq!(by_key(&before, "surface/s1/ice").value, 3.0);
    let wind = by_key(&before, "wind/v");

    save_with(&w, &eng, project, |c| c.wind_site.wind_speed_mph = 120.0);
    let after = w.svc.criteria_values(&eng, project).unwrap();
    let wind2 = by_key(&after, "wind/v");
    assert_eq!(wind2.id, wind.id, "same node, new revision");
    assert_eq!(wind2.value, 120.0);
    assert!(wind2.version > wind.version);
    assert_eq!(by_key(&after, "material/fc").version, fc.version, "f'c untouched");

    // Removing the surface removes its value nodes.
    save_with(&w, &eng, project, |c| c.surfaces.clear());
    let gone = w.svc.criteria_values(&eng, project).unwrap();
    assert!(gone.iter().all(|v| !v.key.starts_with("surface/")));
    assert!(w.graph.get(&by_key(&before, "surface/s1/ice").id).unwrap().is_none());
}

#[test]
fn values_cite_the_adopted_edition_and_the_project_adopts_it() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    save_with(&w, &eng, project, |c| {
        c.adoption = ses_criteria::Adoption::Ibc2021;
        c.site.risk_category = ses_criteria::RiskCategory::III;
        c.snow.ground_snow_psf = 40.0;
        c.snow.snow_is = 1.1;
    });
    let by_key = |vs: &[CriteriaValueDto], k: &str| vs.iter().find(|v| v.key == k).cloned();
    let v16 = w.svc.criteria_values(&eng, project).unwrap();
    assert_eq!(by_key(&v16, "snow/pg").unwrap().cites, ["ASCE 7-16 7.2"]);
    assert_eq!(by_key(&v16, "snow/is").unwrap().value, 1.1);
    let pf16 = by_key(&v16, "snow/pf").unwrap();
    assert!((pf16.value - 0.7 * 1.1 * 40.0).abs() < 1e-9);
    assert_eq!(pf16.cites, ["ASCE 7-16 Eq. 7.3-1"]);
    assert_eq!(by_key(&v16, "soil/qlat").unwrap().cites, ["IBC 2021 Table 1806.2"]);
    assert_eq!(
        ses_codes::adoption_of(w.graph.as_ref(), &project).unwrap(),
        Some(ses_codes::ids::bundle("IBC 2021 adoption"))
    );

    // IBC 2024: same pg node, now citing 7-22; Is is gone; pf has no Is.
    save_with(&w, &eng, project, |c| c.adoption = ses_criteria::Adoption::Ibc2024);
    let v22 = w.svc.criteria_values(&eng, project).unwrap();
    let pg = by_key(&v22, "snow/pg").unwrap();
    assert_eq!(pg.id, by_key(&v16, "snow/pg").unwrap().id);
    assert_eq!(pg.cites, ["ASCE 7-22 7.2"]);
    assert!(by_key(&v22, "snow/is").is_none());
    // 0.7 pg = 28 psf; the 7-22 minimum min(pg, pm,max = 35 for RC III) governs.
    assert_eq!(by_key(&v22, "snow/pf").unwrap().value, 35.0);
    assert_eq!(by_key(&v22, "snow/pm").unwrap().cites, ["ASCE 7-22 7.3.3"]);
    assert_eq!(
        ses_codes::adoption_of(w.graph.as_ref(), &project).unwrap(),
        Some(ses_codes::ids::bundle("IBC 2024 adoption"))
    );
    assert_eq!(
        w.graph.edges_at(&project, Some(ses_codes::registry::kinds::PROJECT_ADOPTS)).unwrap().len(),
        1
    );
}

#[test]
fn every_linkable_input_names_a_library_quantity_in_a_matching_unit() {
    let registry = ses_calcs::registry();
    for m in registry.iter() {
        for f in m.links() {
            if f.is_pick() {
                let c = ses_criteria::definitions::library()
                    .criterion(f.concept)
                    .unwrap_or_else(|| panic!("{} {}: unknown criterion {}", m.id(), f.path, f.concept));
                let frame = ses_criteria::DesignCriteria::default().frame();
                for o in c.options_in(&frame) {
                    assert!(f.choice_for(&o.id).is_some(), "{} {}: no choice for {}", m.id(), f.path, o.id);
                }
                continue;
            }
            // The seed library, or the document library (`quantities.code`).
            let dim = match ses_codes::LIBRARY.quantity(f.concept) {
                Some(q) => q.dim(),
                None => ses_codes::catalog()
                    .quantities
                    .iter()
                    .find(|q| q.id == f.concept)
                    .map(|q| ses_calc::units::dim_of(&q.unit))
                    .unwrap_or_else(|| panic!("{} {}: unknown concept {}", m.id(), f.path, f.concept)),
            };
            assert_eq!(
                ses_calc::units::dim_of(f.unit),
                dim,
                "{} {}: unit {} does not fit {}",
                m.id(),
                f.path,
                f.unit,
                f.concept
            );
        }
    }
}

#[test]
fn a_new_retaining_wall_reads_f_c_from_the_project_criteria() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    // Never saved: the office default (2500 psi) is published on demand.
    let run = w
        .svc
        .create_run(&eng, project, NewRun { calculator: calc_retaining_wall::ID.into(), title: "RW-1".into(), input: None, ..NewRun::default() })
        .unwrap();
    assert_eq!(run.input["wall"]["fc"], json!(2500.0));

    save_with(&w, &eng, project, |c| c.materials.concrete_fc_psi = 3000.0);
    let calc = w.svc.calcs.get(&eng, run.id).unwrap();
    assert!(calc.stale, "f'c moved under it");
    let fc = calc.links.iter().find(|l| l.field == "/wall/fc").unwrap();
    assert!(fc.stale);
    assert_eq!(fc.value_now, Some(3000.0));
}

#[test]
fn a_criteria_input_shows_the_calcs_that_read_what_it_moves() {
    // ADR 0062: f'c is published as a value node; the retaining wall links
    // to it. Asking where the f'c input goes finds the value, then the calc,
    // along graph links. Ground snow moves values no calc reads.
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let run = w
        .svc
        .create_run(&eng, project, NewRun { calculator: calc_retaining_wall::ID.into(), title: "RW-1".into(), input: None, ..NewRun::default() })
        .unwrap();
    let q = |field: &str, choices: Option<&str>| crate::dto::UsedByQuery {
        field: Some(field.into()),
        choices: choices.map(str::to_string),
        pick: None,
    };
    let tree = w.svc.criteria_used_by(&eng, project, q("/materials/concrete_fc_psi", None)).unwrap();
    let fc = tree
        .children
        .iter()
        .find(|v| v.title.contains("f′c") || v.title.to_lowercase().contains("concrete"))
        .unwrap_or_else(|| panic!("f'c value under the input: {tree:#?}"));
    assert_eq!(fc.via, "is published as");
    let wall = fc.children.iter().find(|c| c.node == Some(run.id)).expect("the wall reads it");
    assert!(wall.via.contains("/wall/fc"), "{}", wall.via);
    assert_eq!(wall.title, "RW-1");

    // The calc store answers the same from the value node itself.
    let from_value = w.svc.calcs.used_by_tree(&eng, fc.node.unwrap()).unwrap();
    assert_eq!(from_value.kind, "Shared value");
    assert!(from_value.children.iter().any(|c| c.node == Some(run.id)));

    // A dropdown is tried against its other options.
    let risk = w
        .svc
        .criteria_used_by(&eng, project, q("/site/risk_category", Some("I,II,III,IV")))
        .unwrap();
    assert!(!risk.children.is_empty(), "risk category moves importance factors");
    assert!(risk.children.iter().all(|v| v.via == "works out" || v.via == "is published as"));

    // Someone off the project cannot ask.
    let other = person(&w, &[Role::Engineer]);
    assert!(w.svc.criteria_used_by(&other, project, q("/snow/ground_snow_psf", None)).is_err());
}

#[test]
fn the_code_library_reads_for_everyone_and_only_engineers_check_it() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let viewer = person(&w, &[Role::Accountant]);
    let engineer = person(&w, &[Role::Engineer]);

    let lib = w.svc.code_library().unwrap();
    assert!(lib.problems.is_empty());
    let nds = lib.editions.iter().find(|e| e.id == "NDS 2018").unwrap();
    let flagged = w.svc.code_flagged(Some(&nds.key)).unwrap();
    let first = flagged.first().expect("NDS 2018 has items to check");
    let view = w.svc.code_item(first.node).unwrap();
    assert_eq!(view.edition, "NDS 2018");

    let input = CheckInput {
        target: CheckTarget::Title,
        note: "printed copy".into(),
        title: None,
        values: None,
        version: Some(view.version),
    };
    assert!(matches!(
        w.svc.check_code_item(&viewer, first.node, input.clone()),
        Err(SesError::Forbidden(_))
    ));
    let rec = w.svc.check_code_item(&engineer, first.node, input.clone()).unwrap();
    assert_eq!(rec.by, "n");
    // A second check from the same stale view is refused, not lost.
    assert!(w.svc.check_code_item(&engineer, first.node, input).is_err());
    assert_eq!(w.svc.code_item(first.node).unwrap().checks.len(), 1);
    // Not a library node.
    assert!(w.svc.code_item(engineer.person).is_err());
}

#[test]
fn building_blocks_are_part_nodes_and_a_roof_step_is_an_adjoins_edge() {
    use ses_criteria::{Block, RoofForm};
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let flat = |id: &str, x: f64, len: f64, eave: f64| Block {
        x,
        length: len,
        width: 30.0,
        eave_ft: eave,
        roof: RoofForm::Flat,
        ..Block::new(id, id)
    };
    save_with(&w, &eng, project, |c| {
        c.building.blocks = vec![flat("b1", 0.0, 40.0, 20.0), flat("b2", 40.0, 60.0, 10.0)];
    });
    let read = w.svc.get_criteria(&eng, project).unwrap();
    assert_eq!(read.criteria.building.blocks.len(), 2);
    assert_eq!(read.criteria.building.blocks[1].id, "b2", "entry order kept");

    let parts = building_parts(&w, project);
    // Each block: foundation, floor, four walls, roof (ADR 0013).
    assert_eq!(parts.len(), 14);
    let upper = parts
        .values()
        .copied()
        .find(|n| w.graph.edges_at(n, Some(crate::kinds::ADJOINS)).unwrap().iter().any(|e| e.role("upper") == Some(*n)))
        .unwrap();
    let adj = w.graph.edges_at(&upper, Some(crate::kinds::ADJOINS)).unwrap();
    assert_eq!(adj.len(), 1);
    assert_eq!(adj[0].attr("height"), Some("10"));
    assert_eq!(adj[0].attr("lu_lower"), Some("60"));

    let vs = w.svc.criteria_values(&eng, project).unwrap();
    let h = vs.iter().find(|v| v.key == "step/b1-b2/height").unwrap();
    assert_eq!(h.value, 10.0);

    let b = &read.criteria.building;
    assert_eq!(ses_criteria::Structure::from_blocks(&b.parts.blocks().0), b.parts);
    assert!(b.block_editable());
    // Raising the low block removes the step. Every part keeps its node
    // (system-core step 5): only the changed ones get a new version.
    let before: Vec<u64> = parts.values().map(|n| w.graph.version(n).unwrap()).collect();
    save_with(&w, &eng, project, |c| c.building.blocks[1].eave_ft = 20.0);
    let after = building_parts(&w, project);
    assert_eq!(after, parts, "a criteria save keeps every part's node");
    assert!(w.graph.edges_at(&upper, Some(crate::kinds::ADJOINS)).unwrap().is_empty());
    let moved = parts
        .values()
        .zip(&before)
        .filter(|(n, v)| w.graph.version(n).unwrap() != **v)
        .count();
    assert!(moved > 0 && moved < parts.len(), "{moved} of {} parts changed", parts.len());
    let vs = w.svc.criteria_values(&eng, project).unwrap();
    assert!(vs.iter().all(|v| !v.key.starts_with("step/")));
}

#[test]
fn a_house_typed_as_blocks_has_the_same_wind_after_a_save() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let typed = ses_criteria::examples::bailey();
    let sent = typed.building.clone();
    save_with(&w, &eng, project, move |c| c.building = sent);
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria.building;
    // The open front porch stays open: with walls it would take wind.
    assert!(typed.building.blocks.iter().any(|b| b.porch));
    assert_eq!(read.blocks, typed.building.blocks);
    let shear = |g| ses_criteria::evaluate_wind_building(&ses_criteria::DesignCriteria { building: g, ..typed.clone() }).unwrap().blocks;
    assert_eq!(shear(read), shear(typed.building.clone()));
}

#[test]
fn the_building_is_stored_as_parts_and_a_porch_survives_a_round_trip() {
    use ses_criteria::{Block, Link, Part, PartKind, RoofForm, Side, Structure};
    use ses_ports::GraphExt;
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    // A house from a block, then a porch roof on its south wall.
    let house = Block { length: 40.0, width: 28.0, eave_ft: 9.0, pitch: 6.0, ..Block::new("b1", "House") };
    let mut parts = Structure::from_blocks(&[house]);
    parts.parts.push(Part {
        id: "p1".into(),
        name: "Porch".into(),
        kind: PartKind::Roof { form: RoofForm::Mono, pitch: 3.0, ridge: ses_criteria::Axis::X, reversed: false, heel_ft: 0.0, overhang: Default::default(), surface: None, open: false },
    });
    parts.parts.push(Part { id: "posts".into(), name: "Porch posts".into(), kind: PartKind::posts(2) });
    parts.links.push(Link::Attached { part: "p1".into(), host: "b1/w1s".into(), below_eave_ft: 1.0, depth_ft: 8.0, from_ft: 10.0, width_ft: 20.0 });
    parts.links.push(Link::Held { part: "p1".into(), support: "posts".into() });
    if let PartKind::Roof { overhang, .. } = &mut parts.parts.iter_mut().find(|p| p.id == "b1").unwrap().kind {
        overhang.set(Side::South, 2.0);
    }
    let sent = parts.clone();
    save_with(&w, &eng, project, move |c| {
        c.building.parts = sent;
        c.building.parts_edited();
    });

    let read = w.svc.get_criteria(&eng, project).unwrap().criteria.building;
    assert_eq!(read.parts, parts, "parts and relationships come back as saved");
    assert_eq!(read.blocks.len(), 2);
    let porch = &read.blocks[1];
    assert_eq!((porch.id.as_str(), porch.y, porch.width, porch.eave_ft), ("p1", -8.0, 8.0, 6.0));

    // Parts are things; relationships are core edges; the porch step is
    // derived.
    let node = w.graph.follow(&project, crate::kinds::CRITERIA, "criteria").unwrap().unwrap();
    assert!(w.graph.edges_at(&node, Some(crate::kinds::PART)).unwrap().is_empty());
    assert!(w.graph.edges_at(&node, Some(crate::kinds::BLOCK)).unwrap().is_empty());
    let things = building_parts(&w, project);
    assert_eq!(things.len(), parts.parts.len());
    let roof = things["p1"];
    let att = &w.graph.edges_at(&roof, Some("rel.attached")).unwrap()[0];
    assert_eq!(att.role("to"), Some(things["b1/w1s"]));
    // The post line supports the porch roof.
    let held = w.graph.edges_at(&things["posts"], Some("rel.supports")).unwrap();
    assert_eq!(held[0].role("to"), Some(roof));
    // Force flows follow the relationships: the porch roof passes its load
    // to the wall it hangs on, and the post line holding it gets it too.
    let flows = w.graph.edges_at(&roof, Some("flow.force")).unwrap();
    let from_roof = flows.iter().find(|e| e.role("from") == Some(roof)).unwrap();
    let ends: Vec<_> = from_roof.endpoints.iter().filter(|e| e.role == "to").map(|e| e.node).collect();
    assert!(ends.contains(&things["b1/w1s"]) && ends.contains(&things["posts"]), "{ends:?}");
    assert_eq!(from_roof.attr("share"), Some("each"));
    let adj = w.graph.edges_at(&roof, Some(crate::kinds::ADJOINS)).unwrap();
    assert_eq!(adj.len(), 1, "the house wall above the porch is a roof step");
    assert_eq!(adj[0].attr("height"), Some("1"));
    let vs = w.svc.criteria_values(&eng, project).unwrap();
    assert!(vs.iter().any(|v| v.key == "step/b1-p1/height" && v.value == 1.0));

    // A client that only edits blocks cannot drop the porch.
    save_with(&w, &eng, project, |c| c.building.blocks.truncate(1));
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria.building;
    assert_eq!(read.blocks.len(), 2);
}

#[test]
fn ajs_house_with_footing_beams_and_posts_saves_and_reads_back() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let house = ses_criteria::parts::starters::two_story_with_porches();
    let sent = house.clone();
    save_with(&w, &eng, project, move |c| {
        c.building.parts = sent;
        c.building.parts_edited();
    });
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria.building;
    assert_eq!(read.parts, house);
    assert_eq!(read.blocks.len(), 3);
    assert!(!read.block_editable());
}

#[test]
fn rickert_with_post_spacing_and_screws_saves_and_reads_back() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let house = ses_criteria::parts::starters::rickert();
    let sent = house.clone();
    save_with(&w, &eng, project, move |c| {
        c.building.parts = sent;
        c.building.parts_edited();
    });
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria.building;
    assert_eq!(read.parts, house);
    assert_eq!(read.blocks.len(), 3);
    // The main floor's framing system came back with it (ADR 0015), and a
    // change to it saves like any other edit.
    assert_eq!(read.parts.systems.len(), 1);
    let main = read.parts.systems[0].part.clone();
    let mut edited = read.parts.clone();
    edited.edit_system(&main, |s| s.spacing_in = Some(12.0));
    let sent = edited.clone();
    save_with(&w, &eng, project, move |c| {
        c.building.parts = sent;
        c.building.parts_edited();
    });
    let again = w.svc.get_criteria(&eng, project).unwrap().criteria.building;
    assert_eq!(again.parts.systems, edited.systems);
    let f = again.parts.framings();
    assert_eq!(f[0].framing.spacing_in, 12.0);
}

#[test]
fn a_roof_step_publishes_its_drift_as_a_cited_value() {
    use ses_criteria::{Block, RoofForm};
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let flat = |id: &str, x: f64, len: f64, eave: f64| Block {
        x,
        length: len,
        width: 30.0,
        eave_ft: eave,
        roof: RoofForm::Flat,
        pitch: 0.0,
        ..Block::new(id, id)
    };
    save_with(&w, &eng, project, |c| {
        c.adoption = ses_criteria::Adoption::Ibc2021;
        c.snow.ground_snow_psf = 30.0;
        c.building.blocks = vec![flat("b1", 0.0, 100.0, 20.0), flat("b2", 100.0, 50.0, 10.0)];
    });
    let vs = w.svc.criteria_values(&eng, project).unwrap();
    let pd = vs.iter().find(|v| v.key == "step/b1-b2/pd").expect("drift value");
    let hd = 0.43 * 100f64.powf(1.0 / 3.0) * 40f64.powf(0.25) - 1.5;
    assert!((pd.value - 17.9 * hd).abs() < 1e-6);
    assert_eq!(pd.cites, ["ASCE 7-16 7.7.1"]);
    assert!(vs.iter().any(|v| v.key == "snow/gamma" && v.cites == ["ASCE 7-16 Eq. 7.7-1"]));
}

#[test]
fn a_utah_address_keeps_ibc_adoption_and_overlays_amendments() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    save_with(&w, &eng, project, |c| {
        c.adoption = ses_criteria::Adoption::Ibc2024;
        c.site.address = "100 Main St, Logan, UT".into();
        c.site.elevation_ft = Some(7000.0);
    });
    let read = w.svc.get_criteria(&eng, project).unwrap();
    assert_eq!(read.criteria.adoption, ses_criteria::Adoption::Ibc2024);
    assert!(read.criteria.frame().utah);
    let pws = read
        .criteria
        .frame()
        .eval_output("pws", &[("pf", 70.0), ("A", 7.0)])
        .unwrap();
    assert!((pws.value - 12.74).abs() < 1e-9);
    assert_eq!(pws.cite.edition, "Utah IBC 2024");
    save_with(&w, &eng, project, |c| {
        c.adoption = ses_criteria::Adoption::Ibc2021;
        c.site.address = "100 Main St, Boise, ID".into();
    });
    let read = w.svc.get_criteria(&eng, project).unwrap();
    assert_eq!(read.criteria.adoption, ses_criteria::Adoption::Ibc2021);
    assert!(!read.criteria.frame().utah);
}

#[test]
fn the_seismic_building_sheet_saves_its_choices_and_publishes_base_shear() {
    use ses_criteria::{Block, BuildingSurface, LiveLoadOccupancy, RoofForm, SurfaceKind};
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let surface = |id: &str, kind: SurfaceKind, dead: f64| BuildingSurface {
        id: id.into(),
        name: id.into(),
        kind,
        dead_psf: dead,
        occupancy: LiveLoadOccupancy::NoLive,
        live_override_psf: None,
        serves: None,
        loads: Some(vec![]),
    };
    save_with(&w, &eng, project, |c| {
        c.seismic = Some(ses_criteria::SeismicSnapshot {
            ss: 1.5, s1: 0.6, sds: 1.0, sd1: 0.6, sms: 1.5, sm1: 0.9, sdc: "D".into(), pgam: 0.6, tl: 8.0, ts: 0.6, t0: 0.12,
            request_url: String::new(), response_date: String::new(), typed: None,
        });
        c.surfaces = vec![surface("roof", SurfaceKind::Roof, 15.0), surface("wall", SurfaceKind::Wall, 10.0)];
        c.building.blocks = vec![Block { length: 40.0, width: 30.0, eave_ft: 10.0, roof: RoofForm::Flat, pitch: 0.0, ..Block::new("b1", "Main") }];
        c.seismic_building.use_simplified = true;
    });
    let read = w.svc.get_criteria(&eng, project).unwrap();
    assert!(read.criteria.seismic_building.use_simplified);
    let vs = w.svc.criteria_values(&eng, project).unwrap();
    let v = vs.iter().find(|v| v.key == "seismic_building/v").expect("base shear");
    // One story: W = 15 x 1200 + 10 x 140 x 5 = 25 kips; V = 1.0 x 1.0 x 25 / 6.5.
    assert!((v.value - 25.0 / 6.5).abs() < 1e-9);
    assert_eq!(v.cites, ["ASCE 7-22 12.14.8.1"]);
}

#[test]
fn the_story_table_is_level_and_row_nodes_linked_to_their_surface() {
    use ses_criteria::{BuildingSurface, LiveLoadOccupancy, StoryItem, StoryLevel, SurfaceKind, WeightFrom};
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let surface = |id: &str, kind: SurfaceKind, dead: f64| BuildingSurface {
        id: id.into(),
        name: id.into(),
        kind,
        dead_psf: dead,
        occupancy: LiveLoadOccupancy::NoLive,
        live_override_psf: None,
        serves: None,
        loads: Some(vec![]),
    };
    let row = |id: &str, level: &str, surface: Option<&str>, area: f64| StoryItem {
        id: id.into(),
        level: level.into(),
        surface: surface.map(String::from),
        psf: surface.is_none().then_some(8.0),
        area_ft2: Some(area),
        name: format!("row {id}"),
        storage: false,
    };
    save_with(&w, &eng, project, |c| {
        c.seismic = Some(ses_criteria::SeismicSnapshot {
            ss: 1.5, s1: 0.6, sds: 1.0, sd1: 0.6, sms: 1.5, sm1: 0.9, sdc: "D".into(), pgam: 0.6, tl: 8.0, ts: 0.6, t0: 0.12,
            request_url: String::new(), response_date: String::new(), typed: None,
        });
        c.surfaces = vec![surface("roof", SurfaceKind::Roof, 15.0), surface("veneer", SurfaceKind::Wall, 30.0)];
        let sb = &mut c.seismic_building;
        sb.weight_from = WeightFrom::Stories;
        sb.levels = vec![StoryLevel { id: "l1".into(), name: "Roof".into(), elevation_ft: Some(10.0) }];
        sb.items = vec![row("i1", "l1", Some("roof"), 600.0), row("i2", "l1", Some("veneer"), 135.0), row("i3", "l1", None, 50.0)];
    });
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria;
    assert_eq!(read.seismic_building.weight_from, WeightFrom::Stories);
    assert_eq!(read.seismic_building.levels.len(), 1);
    assert_eq!(read.seismic_building.items.iter().map(|i| i.surface.clone()).collect::<Vec<_>>(), [Some("roof".into()), Some("veneer".into()), None]);
    assert_eq!(read.seismic_building.items[2].psf, Some(8.0));
    // The relationships are edges, the record holds only what was typed.
    let item = super::criteria::stories_item_node(project, "i1");
    let uses = w.graph.edges_at(&item, Some(crate::kinds::STORY_USES)).unwrap();
    assert_eq!(uses.len(), 1);
    let at = w.graph.edges_at(&item, Some(crate::kinds::STORY_AT)).unwrap();
    assert_eq!(at[0].role("level"), Some(super::criteria::stories_level_node(project, "l1")));
    // W = 15 x 600 + 30 x 135 + 8 x 50 = 13,450 lb, published.
    let vs = w.svc.criteria_values(&eng, project).unwrap();
    let wv = vs.iter().find(|v| v.key == "seismic_building/w").expect("W");
    assert!((wv.value - 13.45).abs() < 1e-9, "{}", wv.value);
    assert!(vs.iter().any(|v| v.key == "seismic_building/level/1/w"));
    let version = w.graph.version(&item).unwrap();
    // A quick second save rewrites surfaces in place: the row keeps its node
    // and record, and its link moves to the new surface node.
    save_with(&w, &eng, project, |c| {
        c.seismic_building.items.retain(|i| i.id != "i3");
        c.seismic_building.items[1].area_ft2 = Some(270.0);
    });
    assert_eq!(w.graph.version(&item).unwrap(), version, "unchanged row, unchanged node");
    let uses2 = w.graph.edges_at(&item, Some(crate::kinds::STORY_USES)).unwrap();
    assert_eq!(uses2.len(), 1);
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria;
    assert_eq!(read.seismic_building.items.len(), 2);
    assert_eq!(read.seismic_building.items[0].surface.as_deref(), Some("roof"));
    assert_eq!(read.seismic_building.items[1].area_ft2, Some(270.0));
    assert!(w.graph.get(&super::criteria::stories_item_node(project, "i3")).unwrap().is_none(), "a removed row's node is gone");
    // Removing the level removes its rows.
    save_with(&w, &eng, project, |c| c.seismic_building.levels.clear());
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria;
    assert!(read.seismic_building.levels.is_empty() && read.seismic_building.items.is_empty());
    assert!(w.graph.get(&item).unwrap().is_none());
}

#[test]
fn the_wind_building_sheet_saves_its_choices_and_publishes_cited_pressures() {
    use ses_criteria::{Block, RoofForm};
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    save_with(&w, &eng, project, |c| {
        c.wind_site.wind_speed_mph = 115.0;
        c.building.blocks = vec![Block { length: 60.0, width: 40.0, eave_ft: 12.0, roof: RoofForm::Flat, pitch: 0.0, ..Block::new("b1", "Main") }];
        c.wind_building.enclosure = "partially_enclosed".into();
        c.wind_building.cc_area_ft2 = 20.0;
    });
    let read = w.svc.get_criteria(&eng, project).unwrap();
    assert_eq!(read.criteria.wind_building.enclosure, "partially_enclosed");
    assert_eq!(read.criteria.wind_building.cc_area_ft2, 20.0);
    let vs = w.svc.criteria_values(&eng, project).unwrap();
    let r3 = vs.iter().find(|v| v.key == "wind_cc/b1/roof_cladding/3").expect("corner uplift");
    assert!(r3.value < 0.0);
    assert_eq!(r3.cites, ["ASCE 7-22 Fig. 30.3-2A"]);
    assert!(vs.iter().any(|v| v.key == "wind_building/v_ns" && v.value > 0.0));
}

/// The outside services, faked: a geocoder, the USGS elevation point
/// service, and a 3DEP terrain image of an escarpment 100 ft high that faces
/// west, its crest running north-south through the site.
struct FakeUsgs;

const SITE: (f64, f64) = (40.5, -111.5);

static USU_DOWNLOADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A piece of the USU grid around the site, in the published layout:
/// 7 x 7 points 0.01° apart, 40 psf rising 4 psf per row south and 1 psf
/// per column east; elevations 1350 m.
fn fake_usu(elev: bool) -> String {
    let mut rows = Vec::new();
    for i in 0..7 {
        let lat = SITE.0 + 0.03 - 0.01 * i as f64;
        let cols: Vec<String> = (0..7)
            .map(|j| {
                let lon = SITE.1 - 0.03 + 0.01 * j as f64;
                let v = if elev { 1350.0 } else { 40.0 + 4.0 * i as f64 + j as f64 };
                format!("\"{lon}\": {v}")
            })
            .collect();
        rows.push(format!("\"{lat}\": {{{}}}", cols.join(", ")));
    }
    let name = if elev { "elevationMatrix" } else { "snowloadMatrix" };
    format!("{{\"{name}\": {{{}}}}}", rows.join(", "))
}

impl super::HttpGet for FakeUsgs {
    fn get(&self, url: &str) -> SesResult<String> {
        if url.contains("geocoding.geo.census.gov") {
            return Ok(format!(
                r#"{{"result":{{"addressMatches":[{{"matchedAddress":"1 CREST RD, TOWN, UT","coordinates":{{"x":{},"y":{}}}}}]}}}}"#,
                SITE.1, SITE.0
            ));
        }
        if url.contains("epqs.nationalmap.gov") {
            return Ok(r#"{"location":{"x":-111.5,"y":40.5},"locationId":0,"value":4428.4,"rasterId":1,"resolution":1}"#.into());
        }
        Err(SesError::Internal(format!("no fake for {url}")))
    }

    fn get_bytes(&self, url: &str) -> SesResult<Vec<u8>> {
        if url.contains("utahsnowload") {
            USU_DOWNLOADS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return Ok(fake_usu(url.contains("elevMat")).into_bytes());
        }
        // Tiles are down: the coarse grid falls back to the 3DEP image.
        if url.contains("elevation-tiles-prod") {
            return Err(SesError::Internal("Lookup returned HTTP 503".into()));
        }
        let bbox = url.split("bbox=").nth(1).unwrap().split('&').next().unwrap();
        let b: Vec<f64> = bbox.split(',').map(|v| v.parse().unwrap()).collect();
        let (w, s, e, n) = (b[0], b[1], b[2], b[3]);
        let size = 201;
        // Metres: 1350 m on the plateau east of the site, falling 100 ft
        // (30.48 m) over the 400 ft west of it.
        let ft_per_deg_lon = 111_319.488 * SITE.0.to_radians().cos() * 3.280_839_895;
        let mut data = Vec::new();
        for row in 0..size {
            let _ = row;
            for col in 0..size {
                let lon = w + (col as f64 + 0.5) / size as f64 * (e - w);
                let east_ft = (lon - SITE.1) * ft_per_deg_lon;
                let up = ((east_ft + 400.0) / 400.0).clamp(0.0, 1.0);
                data.push((1350.0 - 30.48 + 30.48 * up) as f32);
            }
        }
        Ok(super::site_data::tiff::write_f32(size, size, &data, (w, s, e, n)))
    }
}

#[test]
fn site_data_is_proposed_from_the_address_and_accepted_values_link_to_it() {
    let w = world();
    let svc = AnalysisService::new(
        w.graph.clone(),
        w.feed.clone(),
        Arc::new(ses_calc_store::CalcStore::new(w.graph.clone(), Arc::new(ses_calcs::registry()), w.feed.clone())),
    )
    .with_http(Arc::new(FakeUsgs));
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    assert!(svc.site_data(&eng, project, SiteDataQuery::default()).unwrap().sheet.is_none());

    let q = SiteDataQuery { exposure: Some("C".into()) };
    let body = SiteFillRequest { address: "1 Crest Rd, Town, UT".into(), latitude: None, longitude: None };
    let sheet = svc.fill_site_data(&eng, project, body, q.clone()).unwrap().sheet.unwrap();
    assert!(sheet.problems.is_empty(), "{:?}", sheet.problems);
    assert_eq!(sheet.matched_address, "1 CREST RD, TOWN, UT");
    let elev = sheet.proposals.iter().find(|p| p.key == "site/elevation").unwrap();
    assert_eq!(elev.value, 4428.0);
    assert!(elev.source.starts_with("USGS 3DEP (EPQS)"));
    let topo = sheet.topo.as_ref().unwrap();
    assert_eq!(topo.governing, Some(ses_criteria::Compass::W), "{:#?}", topo.directions.iter().map(|d| &d.note).collect::<Vec<_>>());
    let kzt = sheet.proposals.iter().find(|p| p.key == "wind/kzt").unwrap();
    assert!(kzt.value > 1.3 && !kzt.accepted, "{kzt:?}");
    assert_eq!(sheet.views.len(), 8);

    // Utah: the ground snow load from the study's grid (ADR 0071). The
    // site is a grid point (row 3, column 3): 40 + 12 + 3 = 55 psf. The
    // project is IBC 2024, so the value is for reference only.
    let pg = sheet.proposals.iter().find(|p| p.key == "snow/pg").unwrap();
    assert_eq!(pg.value, 55.0);
    assert!(pg.reference_only && pg.notes[0].starts_with("For reference only"), "{pg:?}");
    assert_eq!(USU_DOWNLOADS.load(std::sync::atomic::Ordering::SeqCst), 2, "two files, once");
    let grids = w.graph.list(spaces::HAZARD_GRID).unwrap();
    assert_eq!(grids.len(), 1);
    let obs = w.graph.edges_at(&grids[0].0, Some(crate::kinds::OBSERVATION_READ)).unwrap();
    assert!(!obs.is_empty(), "snow observations link to the library grid");

    // Exposure B needs a 60 ft hill: this one is 100 ft, so still a speed-up,
    // but with B's smaller K1.
    let b = svc.site_data(&eng, project, SiteDataQuery { exposure: Some("B".into()) }).unwrap().sheet.unwrap();
    let kzt_b = b.proposals.iter().find(|p| p.key == "wind/kzt").unwrap().value;
    assert!(kzt_b > 1.0 && kzt_b < kzt.value);

    // Accept everything and save: the value nodes say where the numbers
    // came from and link to the evidence.
    let mut c = svc.get_criteria(&eng, project).unwrap().criteria;
    c.wind_site.wind_exposure = ses_criteria::WindExposure::C;
    for p in &sheet.proposals {
        assert!(ses_criteria::site_data::accept(&mut c, &p.key, p.value));
    }
    svc.save_criteria(&eng, project, SaveCriteria { expected_revision: c.revision, criteria: c.clone() }).unwrap();
    let values = ses_codes::values_of(w.graph.as_ref(), &project).unwrap();
    let elev_v = values.iter().find(|v| v.key == "site/elevation").unwrap_or_else(|| panic!("{:?}", values.iter().map(|v| &v.key).collect::<Vec<_>>()));
    assert!(elev_v.source.starts_with("USGS 3DEP (EPQS)"), "{}", elev_v.source);
    let from = ses_codes::from_of(w.graph.as_ref(), &elev_v.node).unwrap();
    assert_eq!(from.len(), 1);
    assert_eq!(from[0].space, spaces::SITE_OBSERVATION.id);
    let kzt_v = values.iter().find(|v| v.key == "wind/kzt").unwrap();
    let from = ses_codes::from_of(w.graph.as_ref(), &kzt_v.node).unwrap();
    assert_eq!(from.len(), 2, "both terrain grids");
    assert!(from.iter().all(|n| n.space == spaces::TERRAIN_GRID.id));

    // The engineer types a different elevation: the link goes, the source
    // says entered.
    let mut c = svc.get_criteria(&eng, project).unwrap().criteria;
    c.site.elevation_ft = Some(4500.0);
    svc.save_criteria(&eng, project, SaveCriteria { expected_revision: c.revision, criteria: c }).unwrap();
    let values = ses_codes::values_of(w.graph.as_ref(), &project).unwrap();
    let elev_v = values.iter().find(|v| v.key == "site/elevation").unwrap();
    assert!(ses_codes::from_of(w.graph.as_ref(), &elev_v.node).unwrap().is_empty());
    assert!(elev_v.source.starts_with("entered"), "{}", elev_v.source);

    // A second fill replaces the first survey (one survey per project).
    let body = SiteFillRequest { address: String::new(), latitude: Some(SITE.0), longitude: Some(SITE.1) };
    svc.fill_site_data(&eng, project, body, q).unwrap();
    let surveys = w.graph.edges_at(&project, Some(crate::kinds::SITE_SURVEY)).unwrap();
    assert_eq!(surveys.len(), 1);
    // The snow grid stays in the library and is read offline.
    assert_eq!(USU_DOWNLOADS.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(w.graph.list(spaces::HAZARD_GRID).unwrap().len(), 1);

    // An IRC home on the same site: the study's value is the code value
    // (Utah R301.6) and an accepted value links to the observation.
    let mut c = svc.get_criteria(&eng, project).unwrap().criteria;
    c.code = ses_criteria::BuildingCode::Irc;
    c.snow.ground_snow_psf = 55.0;
    svc.save_criteria(&eng, project, SaveCriteria { expected_revision: c.revision, criteria: c }).unwrap();
    let sheet = svc.site_data(&eng, project, SiteDataQuery::default()).unwrap().sheet.unwrap();
    let pg = sheet.proposals.iter().find(|p| p.key == "snow/pg").unwrap();
    assert!(!pg.reference_only && pg.accepted, "{pg:?}");
    assert!(pg.notes[0].contains("Utah IRC 2024 R301.6"), "{:?}", pg.notes);
    let values = ses_codes::values_of(w.graph.as_ref(), &project).unwrap();
    let pg_v = values.iter().find(|v| v.key == "snow/pg").unwrap();
    let from = ses_codes::from_of(w.graph.as_ref(), &pg_v.node).unwrap();
    assert_eq!(from.len(), 1, "{:?}", pg_v.source);
    assert_eq!(from[0].space, spaces::SITE_OBSERVATION.id);

    // Only engineers fetch.
    let viewer = person(&w, &[]);
    let project2 = project_with(&w, &[&viewer]);
    let body = SiteFillRequest { address: "x".into(), latitude: None, longitude: None };
    assert!(matches!(svc.fill_site_data(&viewer, project2, body, SiteDataQuery::default()), Err(SesError::Forbidden(_))));
}

/// The building's parts as the system store keeps them: part id to node.
/// A takeoff says itself which pad is under which post (ADR 0164). Saving
/// the criteria writes the building again and must leave that alone.
#[test]
fn saving_the_criteria_keeps_a_drawn_post_on_its_pad() {
    use ses_system::{Flow, Level, Port, Quantity, Share, Thing, ThingId};
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let store = ses_system_store::Store::trusted(w.graph.as_ref());
    let (post, pad) = (ThingId::new("new:post"), ThingId::new("new:pad"));
    let model = ses_system::Model {
        things: vec![Thing::new("new:root", "project", Level::System), Thing::new(post.as_str(), "member/column", Level::Element), Thing::new(pad.as_str(), "support/footing", Level::Element)],
    };
    let flow = Flow { quantity: Quantity::new("force"), from: Port::new(post, "out"), to: vec![Port::new(pad, "in")], share: Share::Each };
    let saved = store.save(&eng, project, 0, Some(&ThingId::new("new:root")), &model, &[flow]).unwrap();
    assert_eq!(saved.flows.len(), 1);
    for dead in [15.0, 20.0] {
        save_with(&w, &eng, project, |c| {
            c.building.blocks = vec![ses_criteria::Block::new("b1", "House")];
            c.surfaces.iter_mut().for_each(|s| s.dead_psf = dead);
        });
        let now = store.load(&eng, project).unwrap();
        assert!(now.flows.contains(&saved.flows[0]), "{:?}", now.flows);
    }
}

fn building_parts(w: &World, project: NodeRef) -> std::collections::BTreeMap<String, NodeRef> {
    use ses_ports::GraphExt;
    let criteria = w.graph.follow(&project, crate::kinds::CRITERIA, "criteria").unwrap().unwrap();
    let building = w.graph.follow(&criteria, crate::kinds::BUILDING, "building").unwrap().unwrap();
    let saved = ses_system_store::Store::trusted(w.graph.as_ref())
        .load(&ses_ports::Principal {
            person: NodeRef::new(ses_ports::spaces::PERSON.id, 0),
            name: String::new(),
            email: String::new(),
            roles: vec![],
        }, project)
        .unwrap();
    ses_criteria::parts::things::marks(&ses_system::ThingId::new(building.to_string()), &saved.model)
        .into_iter()
        .map(|(mark, id)| (mark, id.as_str().parse().unwrap()))
        .collect()
}

#[test]
fn building_criteria_picks_are_edges_and_numbers_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (eng, project) = {
        let w = service_on(dir.path());
        let eng = person(&w, &[Role::Engineer]);
        let project = project_with(&w, &[&eng]);
        save_with(&w, &eng, project, |c| {
            c.building_criteria.picks.insert("roof_diaphragm".into(), "rigid".into());
            c.building_criteria.numbers.insert("stories".into(), 2.0);
        });
        (eng, project)
    };
    let w = service_on(dir.path());
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let c = w.svc.get_criteria(&eng, project).unwrap().criteria;
    assert_eq!(c.building_criteria.picks.get("roof_diaphragm").map(String::as_str), Some("rigid"));
    assert_eq!(c.building_criteria.number("stories"), Some(2.0));
    assert!(!c.building_criteria.picks.contains_key("floor_diaphragm"), "a default is not a choice");

    // The pick is a node of the project, pointing at the option's library node.
    let picks = ses_codes::picks::picks_of(w.graph.as_ref(), &project).unwrap();
    let roof = picks.iter().find(|p| p.criterion == "roof_diaphragm").unwrap();
    assert_eq!(
        ses_ports::GraphExt::follow(w.graph.as_ref() as &dyn ses_ports::Graph, &roof.node, ses_codes::registry::kinds::PICK_IS, "option").unwrap(),
        Some(ses_codes::picks::option_node("roof_diaphragm", "rigid"))
    );
    let floor = picks.iter().find(|p| p.criterion == "floor_diaphragm").unwrap();
    assert!(floor.by_default);
    // The older seismic sheet's system is carried as a chosen pick.
    assert!(picks.iter().any(|p| p.criterion == "seismic_system" && p.option == "A.15_light_frame_wood_wsp" && !p.by_default));

    // Moving the pick moves only that pick's version.
    let v = roof.version;
    let fv = floor.version;
    save_with(&w, &eng, project, |c| {
        c.building_criteria.picks.insert("roof_diaphragm".into(), "flexible".into());
    });
    let picks = ses_codes::picks::picks_of(w.graph.as_ref(), &project).unwrap();
    let roof2 = picks.iter().find(|p| p.criterion == "roof_diaphragm").unwrap();
    assert_eq!((roof2.node, roof2.option.as_str()), (roof.node, "flexible"));
    assert!(roof2.version > v);
    assert_eq!(picks.iter().find(|p| p.criterion == "floor_diaphragm").unwrap().version, fv);

    // Stories is a shared value calcs can link to.
    let values = w.svc.criteria_values(&eng, project).unwrap();
    let stories = values.iter().find(|v| v.key == "building/stories").unwrap();
    assert_eq!((stories.value, stories.concept.as_deref()), (2.0, Some("building.stories")));
}

#[test]
fn a_pick_outside_the_library_is_refused() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let mut c = w.svc.get_criteria(&eng, project).unwrap().criteria;
    c.building_criteria.picks.insert("seismic_system".into(), "Z.9_made_up".into());
    let err = w.svc.save_criteria(&eng, project, SaveCriteria { expected_revision: c.revision, criteria: c.clone() });
    assert!(matches!(err, Err(SesError::Invalid(_))));
    c.building_criteria.picks.clear();
    c.building_criteria.numbers.insert("stories".into(), 1.5);
    let err = w.svc.save_criteria(&eng, project, SaveCriteria { expected_revision: c.revision, criteria: c });
    assert!(matches!(err, Err(SesError::Invalid(_))));
}

#[test]
fn a_new_wood_diaphragm_follows_the_roof_diaphragm_pick() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    save_with(&w, &eng, project, |c| {
        c.building_criteria.picks.insert("roof_diaphragm".into(), "semi_rigid".into());
    });
    let run = w
        .svc
        .create_run(&eng, project, NewRun { calculator: "wood_diaphragm".into(), title: "D-1".into(), input: None, ..NewRun::default() })
        .unwrap();
    assert_eq!(run.input["distribution"], json!("envelope"), "semi-rigid designs for both bounds");

    save_with(&w, &eng, project, |c| {
        c.building_criteria.picks.insert("roof_diaphragm".into(), "rigid".into());
    });
    let calc = w.svc.calcs.get(&eng, run.id).unwrap();
    assert!(calc.stale, "the pick moved under it");
    let link = calc.links.iter().find(|l| l.field == "/distribution").unwrap();
    assert!(link.stale);
    assert_eq!(link.value_label.as_deref(), Some("Roof diaphragm: Rigid"));
    // Cd follows the seismic system.
    let cd = calc.links.iter().find(|l| l.field == "/cd").unwrap();
    assert_eq!(cd.value_now, Some(4.0));
}

#[test]
fn wind_pressures_act_on_the_walls_and_roof_they_load() {
    use ses_criteria::{Block, RoofForm};
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    save_with(&w, &eng, project, |c| {
        c.wind_site.wind_speed_mph = 115.0;
        c.building.blocks = vec![Block { length: 60.0, width: 40.0, eave_ft: 12.0, roof: RoofForm::Flat, ..Block::new("b1", "Main") }];
    });
    let parts = building_parts(&w, project);
    let values = ses_codes::values_of(w.graph.as_ref(), &project).unwrap();
    let value = |key: &str| values.iter().find(|v| v.key == key).unwrap_or_else(|| panic!("no value {key}")).node;
    let on = |key: &str| ses_codes::on_of(w.graph.as_ref(), &value(key)).unwrap();
    let mut walls: Vec<NodeRef> = ["b1/w1n", "b1/w1s", "b1/w1e", "b1/w1w"].iter().map(|m| parts[*m]).collect();
    walls.sort_by_key(|n| (n.space, n.id));
    // C&C: a stud pressure on every wall, a sheathing uplift on the roof.
    assert_eq!(on("wind_cc/b1/wall_framing/5n"), walls);
    assert_eq!(on("wind_cc/b1/roof_cladding/3"), vec![parts["b1"]]);
    // MWFRS: the windward wall for north-south wind on the north and south walls.
    let mut ns = vec![parts["b1/w1n"], parts["b1/w1s"]];
    ns.sort_by_key(|n| (n.space, n.id));
    assert_eq!(on("wind_building/b1/ns/z1"), ns);
    // A member check on the north wall finds its wind loads by the part.
    let north = ses_codes::values_on(w.graph.as_ref(), &parts["b1/w1n"]).unwrap();
    assert!(north.iter().any(|v| v.concept.as_deref() == Some("wind.cc_pressure")));
    assert!(north.iter().any(|v| v.concept.as_deref() == Some("wind.mwfrs_pressure")));
    assert!(north.iter().any(|v| v.concept.as_deref() == Some("wind.internal_pressure")));
    // Taller walls: the edges hold (same parts), the numbers move.
    let before = value("wind_cc/b1/wall_framing/5n");
    save_with(&w, &eng, project, |c| c.building.blocks[0].eave_ft = 14.0);
    let values = ses_codes::values_of(w.graph.as_ref(), &project).unwrap();
    let after = values.iter().find(|v| v.key == "wind_cc/b1/wall_framing/5n").unwrap();
    assert_eq!(after.node, before);
    assert_eq!(ses_codes::on_of(w.graph.as_ref(), &before).unwrap(), walls);
}

#[test]
fn typed_roofs_are_nodes_that_follow_their_drawn_part() {
    use ses_criteria::{Block, RoofForm, RoofMembers, RoofSurface, SnowRoof, Thermal};
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let main = Block { length: 40.0, width: 30.0, eave_ft: 10.0, roof: RoofForm::Gable, pitch: 6.0, ..Block::new("b1", "Main") };
    save_with(&w, &eng, project, |c| {
        c.snow.ground_snow_psf = 40.0;
        c.building.blocks = vec![main.clone()];
        c.roofs = vec![
            SnowRoof { id: "r1".into(), thermal: Thermal::ColdVentilated, surface: RoofSurface::Slippery, members: RoofMembers::Trusses, ..SnowRoof::following(&main) },
            SnowRoof { pitch: Some(3.0), r_value: Some(38.0), ventilated: true, ..SnowRoof::new("r2", "Porch") },
        ];
    });
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria;
    assert_eq!(read.roofs.len(), 2);
    assert_eq!(read.roofs[0].part.as_deref(), Some("b1"), "the part is an edge, read back as its mark");
    assert_eq!(read.roofs[0].thermal, Thermal::ColdVentilated);
    assert_eq!(read.roofs[0].members, RoofMembers::Trusses);
    assert_eq!(read.roofs[1].members, RoofMembers::NotSaid);
    assert_eq!(read.roofs[0].pitch, None, "blank stays blank: read from the drawing");
    assert_eq!(read.roofs[1].name, "Porch");
    assert_eq!(read.roofs[1].r_value, Some(38.0));
    assert!(read.roofs[1].ventilated);
    // ps of each roof is a shared value.
    let vs = w.svc.criteria_values(&eng, project).unwrap();
    assert!(vs.iter().any(|v| v.key == "roof/r1/ps"));
    assert!(vs.iter().any(|v| v.key == "roof/r2/ps"));
    assert!(!vs.iter().any(|v| v.key == "roof/b1/ps"), "the drawn roof is the typed one now");
    // Auto-save in place replaces the roof nodes, no strays.
    save_with(&w, &eng, project, |c| c.roofs.truncate(1));
    let read = w.svc.get_criteria(&eng, project).unwrap().criteria;
    assert_eq!(read.roofs.len(), 1);
    assert_eq!(read.roofs[0].part.as_deref(), Some("b1"));
    assert_eq!(w.graph.list(ses_ports::spaces::SNOW_ROOF).unwrap().len(), 1);
}

#[test]
fn a_roof_added_leaves_the_other_roofs_as_they_were() {
    use ses_criteria::{Block, RoofForm, RoofMembers, RoofSurface, SnowRoof, Thermal};
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    let one = person(&w, &[Role::Engineer]);
    let two = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&one, &two]);
    let main = Block { length: 40.0, width: 30.0, eave_ft: 10.0, roof: RoofForm::Hip, pitch: 8.0, ..Block::new("b1", "Main") };
    let filled = vec![
        SnowRoof { id: "r1".into(), thermal: Thermal::Heated, r_value: Some(38.0), ventilated: true, surface: RoofSurface::Slippery, members: RoofMembers::Trusses, ..SnowRoof::following(&main) },
        SnowRoof { pitch: Some(9.0), eave_to_ridge_ft: Some(22.0), overhang_ft: Some(2.0), ct: Some(1.1), ce: Some(0.9), ..SnowRoof::new("r2", "Porch") },
    ];
    save_with(&w, &one, project, |c| {
        c.snow.ground_snow_psf = 40.0;
        c.building.blocks = vec![main.clone()];
        c.roofs = filled.clone();
    });
    // The same person again (saved in place), then someone else (a new
    // revision with nodes of its own), then back.
    for (n, who) in [&one, &two, &one].into_iter().enumerate() {
        let c = save_with(&w, who, project, |c| {
            let id = SnowRoof::next_id(&c.roofs);
            c.roofs.push(SnowRoof::new(&id, "New"));
        })
        .criteria;
        assert_eq!(c.roofs.len(), 3 + n);
        assert_eq!(c.roofs[..2], filled[..], "save {n}");
        assert_eq!(c.snow.ground_snow_psf, 40.0);
    }
}

/// A wood beam saved before the table of supports opened as a blank 6 ft
/// beam that passed (2026-12-22): its page could not read `opening_ft`.
#[test]
fn a_sheet_saved_by_an_older_method_opens_with_its_own_inputs() {
    let old: serde_json::Value = serde_json::from_str(include_str!("testdata/wood_beam_5.json")).unwrap();
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    let run = w.svc.create_run(&eng, project, NewRun { calculator: "wood.beam".into(), title: "B1".into(), input: None, ..NewRun::default() }).unwrap();

    let mut node = w.svc.calcs.get(&eng, run.id).unwrap();
    node.method_version = old["version"].as_str().unwrap().parse().unwrap();
    node.needs_upgrade = true;
    node.input = old["input"].clone();
    node.exprs = [("/opening_ft".to_string(), "5'+5'".to_string())].into();
    let shown = super::service::opened(w.svc.calcs.registry(), node.clone());

    assert!(shown.needs_upgrade, "still waiting on the engineer");
    assert_eq!(shown.input["supports"][1]["x_ft"], old["input"]["opening_ft"]);
    assert_eq!(shown.input["loads"].as_array().map(Vec::len), old["input"]["loads"].as_array().map(Vec::len));
    assert!(shown.exprs.contains_key("/supports/1/x_ft"), "{:?}", shown.exprs);
    let again = w.svc.calcs.registry().evaluate("wood.beam", &shown.input, &Default::default()).unwrap();
    let ratio = again.governing.iter().map(|g| g.ratio).fold(0.0, f64::max);
    assert!((ratio - old["ratio"].as_f64().unwrap()).abs() < 1e-9, "{ratio}");

    // One that is current is sent as it was saved.
    node.needs_upgrade = false;
    assert_eq!(super::service::opened(w.svc.calcs.registry(), node.clone()).input, old["input"]);
}

#[test]
fn an_engineers_own_result_view_is_saved_shared_and_refuses_a_stale_save() {
    let w = world();
    let aj = person(&w, &[Role::Engineer]);
    let one = ses_report::Slice::one_page();
    let mut copy = one.clone();
    copy.name = "For the city".into();
    let v = w.svc.create_result_view(&aj, &copy).unwrap();
    assert_eq!((v.slice.clone(), v.by.as_str()), (copy.clone(), "n"));
    // The same name again gets a number; a built-in's name is taken too.
    assert_eq!(w.svc.create_result_view(&aj, &copy).unwrap().slice.name, "For the city 2");
    assert_eq!(w.svc.create_result_view(&aj, &one).unwrap().slice.name, format!("{} 2", one.name));

    let at = |n: u64| ses_ports::ExpectVersion { version: Some(n) };
    let mut next = v.slice.clone();
    next.show.insert(ses_report::slice::Kind::Steps);
    next.hide.insert("tables/Bars".into());
    let saved = w.svc.save_result_view(&aj, v.id, &next, at(v.version)).unwrap();
    assert_eq!(saved.slice, next);
    assert!(matches!(w.svc.save_result_view(&aj, v.id, &copy, at(v.version)), Err(SesError::Conflict(_))));
    let mut clash = next.clone();
    clash.name = "for the city 2".into();
    assert!(matches!(w.svc.save_result_view(&aj, v.id, &clash, at(saved.version)), Err(SesError::Invalid(_))));

    let reader = person(&w, &[]);
    assert_eq!(w.svc.result_views().unwrap().len(), 3);
    assert!(matches!(w.svc.create_result_view(&reader, &copy), Err(SesError::Forbidden(_))));
    w.svc.delete_result_view(&aj, v.id).unwrap();
    assert!(matches!(w.svc.result_view(v.id), Err(SesError::NotFound(_))));
}

#[test]
fn picked_sheets_ask_another_engineer_until_the_calculator_is_proven() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    ses_book::seed(w.graph.as_ref()).unwrap();
    let (aj, kim) = (person(&w, &[Role::Engineer]), person(&w, &[Role::Engineer]));
    let project = project_with(&w, &[&aj, &kim]);
    let mut picked = None;
    for k in 0..60 {
        let run = w.svc.create_run(&aj, project, new_run(&format!("Pad {k}"))).unwrap();
        if ses_book::audit::picked(run.id, &run.calculator) {
            picked = Some(run);
            break;
        }
    }
    let run = picked.expect("one in five is picked");
    let method = run.calculator.clone();
    let mine = |p: &Principal| w.svc.picked_sheets(p).unwrap().into_iter().filter(|s| s.sheet == run.id).collect::<Vec<_>>();
    assert!(mine(&aj)[0].own && !mine(&kim)[0].own);

    let a = w.svc.sheet_audit(&kim, &method, run.id).unwrap();
    let agree = SheetCheckInput { agrees: true, note: String::new(), fingerprint: a.fingerprint };
    assert!(matches!(w.svc.check_sheet(&aj, &method, run.id, agree.clone()), Err(SesError::Forbidden(_))));
    assert!(!w.svc.check_sheet(&kim, &method, run.id, agree).unwrap().wanted());
    assert!(mine(&kim).is_empty());

    // Another input: the check no longer covers it.
    let mut input = pad_input();
    input["pad_length_ft"] = json!(9.0);
    let save = SaveRun { title: run.title.clone(), input, exprs: Default::default() };
    w.svc.update_run(&aj, run.id, save).unwrap();
    assert_eq!(mine(&kim).len(), 1);

    // Two engineers agree on every point, then it is proven: no more asking.
    let on = ProvenInput { on: true, note: String::new() };
    assert!(w.svc.set_proven(&aj, &method, on.clone()).is_err());
    for t in w.svc.book(&method).unwrap().topics {
        for c in &t.checks {
            for p in [&aj, &kim] {
                let m = MarkInput { topic: t.node.unwrap(), point: c.point.clone(), state: "agrees".into(), note: String::new() };
                w.svc.mark_book(p, &method, m).unwrap();
            }
        }
    }
    assert!(w.svc.set_proven(&aj, &method, on).unwrap().proven.is_some());
    assert!(mine(&kim).is_empty());
    assert!(w.svc.sheet_audit(&kim, &method, run.id).unwrap().proven);
}

#[test]
fn a_criteria_sheets_check_is_for_its_own_values() {
    let w = world();
    ses_codes::seed_document(w.graph.as_ref()).unwrap();
    ses_book::seed(w.graph.as_ref()).unwrap();
    let kim = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&kim]);
    save_wind(&w, &kim, project, 0, 110.0).unwrap();
    let at = |m: &str| w.svc.sheet_audit(&kim, m, project).unwrap().fingerprint;
    let (snow, wind) = (at(ses_criteria::SNOW_ID), at(ses_criteria::SITE_ID));
    save_wind(&w, &kim, project, 1, 130.0).unwrap();
    assert_eq!(at(ses_criteria::SNOW_ID), snow);
    assert_ne!(at(ses_criteria::SITE_ID), wind);
    assert!(w.svc.sheet_audit(&kim, "crane_pad", project).is_err());
}

fn both() -> [ses_ports::SystemFunction; 2] {
    [ses_ports::SystemFunction::bearing(), ses_ports::SystemFunction::lateral()]
}

/// One wall in both systems, as drafting would say it.
struct OneWall(NodeRef);

impl ses_ports::SystemSource for OneWall {
    fn systems(&self, _: NodeRef) -> SesResult<Vec<ses_ports::BuildingSystem>> {
        Ok(both()
            .into_iter()
            .map(|function| ses_ports::BuildingSystem {
                name: function.id().into(),
                about: String::new(),
                like: function.clone(),
                function,
                things: vec![ses_ports::SystemThing { thing: self.0, name: "Wall 1".into(), kind: "wall".into() }],
            })
            .collect())
    }
}

#[test]
fn a_shear_wall_check_counts_for_lateral_and_not_for_bearing() {
    let mut w = world();
    let eng = person(&w, &[Role::Engineer]);
    let outsider = person(&w, &[Role::Engineer]);
    let project = project_with(&w, &[&eng]);
    assert!(w.svc.systems(&eng, project).unwrap().is_empty(), "no drawn model, no systems");
    w.graph.declare(&[spaces::SYSTEM_THING]).unwrap();
    let wall = w.graph.alloc_node(spaces::SYSTEM_THING).unwrap();
    w.graph.apply(vec![Op::Put { node: wall, payload: vec![0], tags: vec![] }]).unwrap();
    w.svc.systems = Arc::new(OneWall(wall));

    let run = w.svc.create_run(&eng, project, NewRun { calculator: "wood_shearwall".into(), title: "SW1".into(), input: None, ..NewRun::default() }).unwrap();
    let found = w.svc.systems(&eng, project).unwrap();
    assert!(found.iter().all(|s| s.things[0].checks.is_empty()), "the check does not cover the wall yet");

    let of = ses_ports::NewEdge::new(ses_calc_store::kinds::CHECK_OF, vec![ses_ports::Endpoint::new("check", run.id), ses_ports::Endpoint::new("thing", wall)]).attr("role", "wall");
    w.graph.apply(vec![Op::Link(of)]).unwrap();
    let found = w.svc.systems(&eng, project).unwrap();
    let checks = |f| found.iter().find(|s| s.function == f).unwrap().things[0].checks.iter().map(|c| c.title.clone()).collect::<Vec<_>>();
    assert_eq!(checks(ses_ports::SystemFunction::lateral()), ["SW1"]);
    assert!(checks(ses_ports::SystemFunction::bearing()).is_empty());
    assert!(matches!(w.svc.systems(&outsider, project), Err(SesError::Forbidden(_))));
}

/// Drafting's side of three lateral walls: a and b are wood, c is concrete.
struct ThreeWalls {
    project: NodeRef,
    walls: [NodeRef; 3],
}

impl ses_ports::SystemSource for ThreeWalls {
    fn systems(&self, _: NodeRef) -> SesResult<Vec<ses_ports::BuildingSystem>> {
        let things: Vec<_> = self.walls.iter().map(|w| ses_ports::SystemThing { thing: *w, name: "Wall".into(), kind: "wall".into() }).collect();
        Ok(both().into_iter().map(|function| ses_ports::BuildingSystem { name: function.id().into(), about: String::new(), like: function.clone(), function, things: things.clone() }).collect())
    }
}

impl ses_ports::ThingReader for ThreeWalls {
    fn read(&self, thing: NodeRef, reading: &str) -> SesResult<ses_ports::ThingRead> {
        Ok(ses_ports::ThingRead { inches: if reading == "size.x" { 144.0 } else { 108.0 }, from: vec![thing] })
    }
    fn supply(&self, things: &[NodeRef], reading: &str) -> SesResult<Option<ses_ports::Supplied>> {
        // None of them has an opening.
        Ok((reading == ses_ports::OPENINGS).then(|| ses_ports::Supplied { value: serde_json::json!([]), from: things.to_vec() }))
    }
    fn expected(&self, _: NodeRef) -> SesResult<Vec<(NodeRef, String, String)>> {
        let [a, b, c] = self.walls;
        Ok([(a, "wood_shearwall"), (b, "wood_shearwall"), (c, "concrete.special_shearwall")].map(|(t, m)| (t, "wall".to_string(), m.to_string())).into())
    }
    fn project_of(&self, _: NodeRef) -> SesResult<NodeRef> {
        Ok(self.project)
    }
}

#[test]
fn the_missing_lateral_checks_start_once_for_wood_walls_only_and_say_they_have_no_loads() {
    let [bearing, lateral] = both();
    let mut w = world();
    let eng = person(&w, &[Role::Engineer]);
    let drafter = person(&w, &[Role::Drafter]);
    let project = project_with(&w, &[&eng, &drafter]);
    w.graph.declare(&[spaces::SYSTEM_THING]).unwrap();
    let walls = [0; 3].map(|_| {
        let n = w.graph.alloc_node(spaces::SYSTEM_THING).unwrap();
        w.graph.apply(vec![Op::Put { node: n, payload: vec![0], tags: vec![] }]).unwrap();
        n
    });
    let said = Arc::new(ThreeWalls { project, walls });
    w.svc.systems = said.clone();
    w.svc.calcs = Arc::new(
        ses_calc_store::CalcStore::new(w.graph.clone(), Arc::new(ses_calcs::registry()), w.feed.clone())
            .with_source(Arc::new(super::CriteriaSource::new(w.graph.clone())))
            .with_things(said),
    );
    let of = |f: &ses_ports::SystemFunction| w.svc.systems(&eng, project).unwrap().into_iter().find(|s| s.function == *f).unwrap().things;
    let can = |f: &ses_ports::SystemFunction| of(f).iter().map(|t| t.can_start).collect::<Vec<_>>();
    assert_eq!(can(&lateral), [true, true, false], "a concrete wall is not offered a wood sheet");
    assert_eq!(can(&bearing), [false; 3]);

    assert!(matches!(w.svc.start_lateral_checks(&drafter, project), Err(SesError::Forbidden(_))));
    assert_eq!(w.svc.start_lateral_checks(&eng, project).unwrap().sheets.len(), 2);
    let checked = of(&lateral);
    for t in &checked[..2] {
        assert_eq!(t.checks.len(), 1);
        assert!(t.checks[0].not_ready.as_deref().unwrap().contains("no wind or seismic load"), "no loads is not a pass");
    }
    assert_ne!(checked[0].checks[0].title, checked[1].checks[0].title);
    assert!(checked[2].checks.is_empty());
    assert!(of(&bearing).iter().all(|t| t.checks.is_empty()));
    assert!(w.svc.start_lateral_checks(&eng, project).unwrap().sheets.is_empty(), "a second press starts nothing");
}

// --- the office's defaults (ADR 0220) ----------------------------------------

/// A project made the way the project suite makes one.
fn started_project(w: &World, eng: &Principal) -> NodeRef {
    let project = project_with(w, &[eng]);
    w.graph.apply(ses_ports::office::start_ops(w.graph.as_ref(), project).unwrap()).unwrap();
    project
}

fn hem_fir_office() -> ses_criteria::OfficeDefaults {
    ses_criteria::OfficeDefaults {
        concrete_fc_psi: 3000.0,
        wood: ses_wood::WoodStock { species: ses_wood::Species::HemFir, ..Default::default() },
        ..Default::default()
    }
}

fn save_office(w: &World, p: &Principal, o: ses_criteria::OfficeDefaults) -> OfficeDefaultsDto {
    w.svc.save_office_defaults(p, o, ses_ports::ExpectVersion::default()).unwrap()
}

#[test]
fn the_office_sets_what_new_projects_start_with_and_no_other() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let before = started_project(&w, &eng);
    let shipped = w.svc.office_defaults().unwrap();
    assert_eq!((shipped.version, shipped.by.as_str()), (0, ""));
    assert_eq!(shipped.defaults, Default::default());

    let saved = save_office(&w, &eng, hem_fir_office());
    assert_eq!((saved.defaults.concrete_fc_psi, saved.by.as_str()), (3000.0, "n"));
    let one = started_project(&w, &eng);
    let c = w.svc.load_criteria(one).unwrap();
    assert_eq!((c.materials.concrete_fc_psi, c.materials.wood.species), (3000.0, ses_wood::Species::HemFir));
    assert_eq!(w.svc.load_criteria(before).unwrap(), ses_criteria::DesignCriteria::default(), "made before the office set any");

    // The next change reaches the next project, saved criteria or not.
    save_office(&w, &eng, ses_criteria::OfficeDefaults { concrete_fc_psi: 4000.0, ..hem_fir_office() });
    assert_eq!(w.svc.load_criteria(one).unwrap().materials.concrete_fc_psi, 3000.0);
    assert_eq!(w.svc.load_criteria(started_project(&w, &eng)).unwrap().materials.concrete_fc_psi, 4000.0);

    // The project's own value stands, and it still knows the office's.
    let mut c = w.svc.load_criteria(one).unwrap();
    c.materials.concrete_fc_psi = 3500.0;
    w.svc.save_criteria(&eng, one, SaveCriteria { expected_revision: c.revision, criteria: c }).unwrap();
    let c = w.svc.load_criteria(one).unwrap();
    assert_eq!((c.materials.concrete_fc_psi, c.office.concrete_fc_psi), (3500.0, 3000.0));
}

#[test]
fn only_an_engineer_sets_them_never_below_the_code_nor_over_another() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let drafter = person(&w, &[Role::Drafter]);
    let any = ses_ports::ExpectVersion::default();
    assert!(matches!(w.svc.save_office_defaults(&drafter, hem_fir_office(), any), Err(SesError::Forbidden(_))));
    let weak = ses_criteria::OfficeDefaults { concrete_fc_psi: 2000.0, ..Default::default() };
    assert!(matches!(w.svc.save_office_defaults(&eng, weak, any), Err(SesError::Invalid(_))));
    save_office(&w, &eng, hem_fir_office());
    let stale = ses_ports::ExpectVersion { version: Some(0) };
    assert!(matches!(w.svc.save_office_defaults(&eng, Default::default(), stale), Err(SesError::Conflict(_))));
}

/// What a sheet starts with is written once, when it is made: the project
/// can change it for the sheets still to come, and none that exist moves.
#[test]
fn new_sheets_start_with_the_projects_limits_spacings_and_dead_loads() {
    use ses_wood::SheetStarts;
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    let sheets = SheetStarts {
        floor_live_limit: 480.0,
        joist_spacing_in: 19.2,
        stud_spacing_in: 24.0,
        roof_dead_psf: Some(17.0),
        holdown: ses_wood::shearwall::HoldownKind::Screwed,
        ..SheetStarts::default()
    };
    save_office(&w, &eng, ses_criteria::OfficeDefaults { adoption: ses_criteria::Adoption::Ibc2021, sheets, ..Default::default() });
    let project = started_project(&w, &eng);
    let c = w.svc.load_criteria(project).unwrap();
    // Every calculator reads its load combinations from this.
    assert_eq!((c.adoption, c.asce7_key().as_str()), (ses_criteria::Adoption::Ibc2021, "asce-7-16"));

    let make = |id: &str, input: Option<serde_json::Value>| w.svc.create_run(&eng, project, NewRun { calculator: id.into(), input, ..new_run(id) }).unwrap();
    let beam = make("wood.beam", None);
    assert_eq!(beam.input["live_limit"], 480.0);
    let joist = make("floor_joist", None);
    assert_eq!((joist.input["live_limit"].as_f64(), joist.input["spacing_in"].as_f64()), (Some(480.0), Some(19.2)));
    assert_eq!(make("wall_stud", None).input["spacing_in"], 24.0);
    assert_eq!(make("wood.roof_framing", None).input["dead_psf"], 17.0);
    assert_eq!(make("wood_shearwall", None).input["holdown_kind"], "screwed");

    // Nobody has typed on any of them: each is still marked as the example.
    for id in ["wood.beam", "floor_joist", "wall_stud", "wood.roof_framing", "wood_shearwall"] {
        let method = w.svc.calcs.registry().get(id).unwrap();
        assert!(ses_calc::example::untouched_in_project(method.as_ref(), &make(id, None).input), "{id}");
    }

    // Typing one of the values it started with makes the sheet the job's.
    let joist = make("floor_joist", None);
    assert!(!w.svc.get_run(&eng, joist.id).unwrap().own);
    let mut typed = joist.input.clone();
    typed["live_limit"] = 720.0.into();
    let save = SaveRun { title: joist.title.clone(), input: typed, exprs: Default::default() };
    assert!(w.svc.update_run(&eng, joist.id, save).unwrap().own);

    // A sheet made with its inputs keeps them.
    let typed = serde_json::to_value(ses_wood::beam::WoodBeamInput::default()).unwrap();
    assert_eq!(make("wood.beam", Some(typed)).input["live_limit"], 360.0);

    // The project changes its mind: the next sheet starts so, this one stays.
    save_with(&w, &eng, project, |c| c.sheet_starts.floor_live_limit = 600.0);
    assert_eq!(w.svc.load_criteria(project).unwrap().sheet_starts.floor_live_limit, 600.0);
    assert_eq!(w.svc.get_run(&eng, beam.id).unwrap().input["live_limit"], 480.0);
    assert_eq!(make("wood.beam", None).input["live_limit"], 600.0);

    // Looser than IBC Table 1604.3 never reaches a sheet.
    save_with(&w, &eng, project, |c| c.sheet_starts.floor_live_limit = 120.0);
    assert_eq!(make("wood.beam", None).input["live_limit"], 360.0);
}

/// New sheets take the project's wood, a change to it reaches them, and a
/// sheet with its own wood or saved before there was a choice keeps it.
#[test]
fn sheets_follow_the_projects_wood_until_they_have_their_own() {
    let w = world();
    let eng = person(&w, &[Role::Engineer]);
    save_office(&w, &eng, hem_fir_office());
    let project = started_project(&w, &eng);
    let make = |calculator: &str, title: &str, input: Option<serde_json::Value>| {
        w.svc.create_run(&eng, project, NewRun { calculator: calculator.into(), title: title.into(), input, ..NewRun::default() }).unwrap()
    };
    let mut sheets = Vec::new();
    for m in ["wood.beam", "wood.column", "wall_stud", "floor_joist", "wood.roof_framing"] {
        let blank = w.svc.calcs.registry().find(m).unwrap().blank();
        let follows = make(m, &format!("{m} follows"), Some(blank.clone()));
        let mut own = blank.clone();
        own["wood_from"] = json!("sheet");
        let own = make(m, &format!("{m} own"), Some(own));
        let mut old = blank;
        old.as_object_mut().unwrap().remove("wood_from");
        let old = make(m, &format!("{m} old"), Some(old));
        sheets.push((m, follows.id, own.id, old.id));
    }
    let species = |id| {
        w.svc.calcs.rerun(&eng, id).unwrap();
        w.svc.calcs.get(&eng, id).unwrap().input["species"].as_str().unwrap().to_string()
    };
    for (m, follows, own, old) in &sheets {
        assert_eq!(w.svc.calcs.get(&eng, *follows).unwrap().input["species"], "HemFir", "{m} as it was made");
        assert_eq!(species(*follows), "HemFir", "{m}");
        assert_eq!(species(*own), "DougFirLarch", "{m}");
        assert_eq!(species(*old), "DougFirLarch", "{m} saved before the choice");
    }
    let mut c = w.svc.load_criteria(project).unwrap();
    c.materials.wood.species = ses_wood::Species::SouthernPine;
    w.svc.save_criteria(&eng, project, SaveCriteria { expected_revision: c.revision, criteria: c }).unwrap();
    for (m, follows, own, old) in &sheets {
        assert_eq!(species(*follows), "SouthernPine", "{m}");
        assert_eq!(species(*own), "DougFirLarch", "{m}");
        assert_eq!(species(*old), "DougFirLarch", "{m}");
    }
}
