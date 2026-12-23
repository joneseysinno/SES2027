//! Workflows on a real ledger: versions, proof, approval stops, reactions.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use ses_graph::GraphDb;
use ses_ports::{
    ExpectVersion, Graph, LogTime, NodeRef, Op, Piece, Principal, ProjectBasics, ProjectWork, Proof,
    RequestDecl, RequestTarget, Role, SesError, SesResult, SignalDecl, SignalSource, SignalState,
    SuiteMeta, spaces,
};
use suite_project::ProjectSuite;
use suite_project::server::ProjectService;

use super::PlanService;
use crate::PlanSuite;
use crate::dto::*;
use crate::flow::{Clause, Fact, Gate, Mode, Moment, Need, StepRule, Test, Then, asks};

/// Another suite, as far as a workflow can tell.
#[derive(Default)]
struct Other {
    issued: Mutex<SignalState>,
    drafts: AtomicU32,
    refuse: Mutex<bool>,
}

impl SignalSource for Other {
    fn signals(&self) -> Vec<SignalDecl> {
        vec![SignalDecl::new("t.issued", "Test", "calculations are issued").items().stamped()]
    }
    fn read(&self, _: NodeRef, _: &str, _: &str) -> SesResult<SignalState> {
        Ok(self.issued.lock().unwrap().clone())
    }
    fn pieces(&self, _: NodeRef) -> SesResult<Vec<Piece>> {
        Ok(self.issued.lock().unwrap().proof.iter().map(|p| Piece {
            node: p.node,
            version: p.version,
            group: "Calculations".into(),
            title: p.title.clone(),
            says: "issued".into(),
            worry: false,
            ratio: None,
            open: "engineering".into(),
        }).collect())
    }
    fn changes(&self, _: NodeRef, version: u64) -> SesResult<Option<Vec<String>>> {
        Ok(Some(vec![format!("moved on from {version}")]))
    }
}

impl RequestTarget for Other {
    fn requests(&self) -> Vec<RequestDecl> {
        vec![RequestDecl::new("t.draft", "Test", "prepare a draft")]
    }
    fn ask(&self, _: &Principal, _: NodeRef, _: &str) -> SesResult<String> {
        if *self.refuse.lock().unwrap() {
            return Err(SesError::Conflict("no rate is set".into()));
        }
        self.drafts.fetch_add(1, Ordering::SeqCst);
        Ok("Draft made".into())
    }
}

struct World {
    plan: Arc<PlanService>,
    project: Arc<ProjectService>,
    graph: Arc<GraphDb>,
    other: Arc<Other>,
    eng: Principal,
    boss: Principal,
    client: NodeRef,
    _dir: tempfile::TempDir,
}

fn person(graph: &GraphDb, name: &str, roles: &[Role]) -> Principal {
    let node = graph.alloc_node(spaces::PERSON).unwrap();
    graph.apply(vec![Op::Put { node, payload: vec![0], tags: vec![] }]).unwrap();
    Principal { person: node, name: name.into(), email: format!("{name}@example.com"), roles: roles.to_vec() }
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON]).unwrap();
    graph.declare(ProjectSuite.spaces()).unwrap();
    graph.declare(PlanSuite.spaces()).unwrap();
    let project = Arc::new(ProjectService::new(graph.clone()));
    let other = Arc::new(Other::default());
    let plan = PlanService::new(graph.clone(), project.clone(), project.clone())
        .with_source(other.clone())
        .with_target(other.clone());
    let eng = person(&graph, "Erin", &[Role::Engineer]);
    let boss = person(&graph, "Bo", &[Role::Admin]);
    let client = project
        .create_client(&eng, suite_project::dto::NewClient { name: "Heritage".into(), ..Default::default() })
        .unwrap()
        .id;
    World { plan: Arc::new(plan), project, graph, other, eng, boss, client, _dir: dir }
}

fn step(name: &str, after: &[&str], rule: StepRule) -> TemplateTask {
    TemplateTask {
        key: name.into(),
        name: name.into(),
        phase: "p".into(),
        department: "Engineering".into(),
        days: 1,
        hours: 4,
        depends_on: after.iter().map(|s| s.to_string()).collect(),
        billable: true,
        rule: rule.into(),
        ..Default::default()
    }
}

fn flow(tasks: Vec<TemplateTask>) -> TemplateBody {
    TemplateBody { name: "Flow".into(), phases: vec![Phase::new("p", "Design")], tasks, ..Default::default() }
}

fn stop(stamp: bool, back_to: &str) -> StepRule {
    StepRule { gate: Some(Gate { stamp, back_to: back_to.into() }), ..Default::default() }
}

impl World {
    fn job(&self, code: &str, t: NodeRef, leads: Vec<Lead>) -> PlanDto {
        self.plan
            .create_project(&self.eng, NewPlannedProject {
                project: ProjectBasics {
                    code: code.into(),
                    name: format!("Job {code}"),
                    client: Some(self.client),
                    category: "House".into(),
                    ..Default::default()
                },
                template: Some(t),
                start: Some("2027-01-04".into()),
                leads,
            })
            .unwrap()
    }
    fn start(&self, tasks: Vec<TemplateTask>) -> (TemplateDto, PlanDto) {
        let t = self.plan.create_template(&self.eng, flow(tasks)).unwrap();
        let plan = self.job("J1", t.id, vec![]);
        (t, plan)
    }
    fn stage(&self, id: NodeRef, stage: Stage) -> SesResult<PlanDto> {
        self.plan.edit_task(&self.eng, id, EditPlanTask { stage: Some(stage), ..Default::default() })
    }
    fn assign(&self, id: NodeRef, to: &Principal) -> PlanDto {
        self.plan
            .edit_task(&self.eng, id, EditPlanTask { assignee: Some(Some(to.person)), ..Default::default() })
            .unwrap()
    }
    fn decide(&self, p: &Principal, id: NodeRef, decision: Decision, reason: &str) -> SesResult<PlanDto> {
        self.plan.decide(p, id, Decide { decision, reason: reason.into(), seen: None }, ExpectVersion::default())
    }
    fn issue(&self, title: &str, version: u64, met: bool) -> NodeRef {
        let node = self.graph.alloc_node(spaces::PERSON).unwrap();
        self.graph.apply(vec![Op::Put { node, payload: vec![1], tags: vec![] }]).unwrap();
        let mut s = self.other.issued.lock().unwrap();
        s.met = met;
        s.says = format!("{} issued", s.proof.len() + 1);
        s.proof.push(Proof { node, version, title: title.into() });
        node
    }
}

fn card<'a>(p: &'a PlanDto, name: &str) -> &'a PlanTaskDto {
    p.tasks.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn an_approval_holds_everything_after_it() {
    let w = world();
    let (_, plan) = w.start(vec![
        step("design", &[], StepRule::default()),
        step("review", &["design"], stop(false, "design")),
        step("plot", &["review"], StepRule::default()),
        step("send", &["plot"], StepRule::default()),
    ]);
    let id = |n: &str| card(&plan, n).id;
    assert_eq!(card(&plan, "send").flow.held_by, [id("review")]);
    assert!(matches!(w.stage(id("send"), Stage::Doing), Err(SesError::Conflict(_))));
    assert!(matches!(w.stage(id("review"), Stage::Done), Err(SesError::Conflict(_))));
    // Ticking the approval's task on the Tasks list is not an approval.
    w.project.set_task_status(&w.eng, id("review"), suite_project::dto::TaskStatus::Done).unwrap();
    let plan = w.plan.plan(&w.eng, plan.project.id).unwrap();
    assert!(!card(&plan, "review").done());
    assert_eq!(card(&plan, "plot").flow.held_by, [id("review")]);

    // Early approval needs a reason; after the work it does not.
    assert!(matches!(w.decide(&w.boss, id("review"), Decision::Approve, ""), Err(SesError::Invalid(_))));
    w.stage(id("design"), Stage::Done).unwrap();
    let plan = w.decide(&w.boss, id("review"), Decision::Approve, "").unwrap();
    assert!(card(&plan, "review").done());
    assert!(card(&plan, "plot").flow.ready);
    let log = &card(&plan, "review").flow.log;
    assert_eq!((log[0].kind.as_str(), log[0].by), ("approved", Some(w.boss.person)));

    // Sent back: the design opens again and the count goes up.
    let plan = w.decide(&w.boss, id("review"), Decision::SendBack, "wrong wind speed").unwrap();
    assert!(!card(&plan, "design").done());
    assert_eq!(card(&plan, "design").stage, Stage::Doing);
    assert_eq!(card(&plan, "review").flow.round, 1);
    assert!(!card(&plan, "plot").flow.held_by.is_empty());

    // Overridden, with a reason that stays.
    assert!(w.decide(&w.eng, id("review"), Decision::Override, " ").is_err());
    let plan = w.decide(&w.eng, id("review"), Decision::Override, "client in a hurry").unwrap();
    assert_eq!(card(&plan, "review").flow.passed, Passed::Overridden);
    assert!(card(&plan, "send").flow.held_by.is_empty());
}

#[test]
fn a_stamp_can_change_hands_but_not_be_got_around() {
    let w = world();
    let (_, plan) = w.start(vec![
        step("design", &[], StepRule::default()),
        step("stamp", &["design"], stop(true, "")),
        step("check", &["stamp"], StepRule::default()),
        step("issue", &["check"], StepRule::default()),
    ]);
    let id = |n: &str| card(&plan, n).id;
    w.stage(id("design"), Stage::Done).unwrap();
    assert!(matches!(w.decide(&w.eng, id("stamp"), Decision::Override, "late"), Err(SesError::Forbidden(_))));
    assert!(matches!(w.decide(&w.eng, id("stamp"), Decision::Approve, ""), Err(SesError::Forbidden(_))));
    // Not by deleting it.
    assert!(matches!(w.plan.remove_task(&w.eng, id("stamp")), Err(SesError::Conflict(_))));
    // Not by rewiring what waits for it.
    let loose = EditPlanTask { depends_on: Some(vec![]), ..Default::default() };
    assert!(matches!(w.plan.edit_task(&w.eng, id("check"), loose), Err(SesError::Conflict(_))));
    // Taking out a step between keeps the wait.
    let plan = w.plan.remove_task(&w.eng, id("check")).unwrap();
    assert_eq!(card(&plan, "issue").flow.held_by, [id("stamp")]);

    let plan = w.assign(id("stamp"), &w.boss);
    let log = &card(&plan, "stamp").flow.log[0];
    assert_eq!((log.kind.as_str(), log.whom), ("reassigned", Some(w.boss.person)));
    assert!(w.decide(&w.eng, id("stamp"), Decision::Approve, "").is_err());
    let plan = w.decide(&w.boss, id("stamp"), Decision::Approve, "").unwrap();
    assert!(card(&plan, "issue").flow.ready);
}

#[test]
fn a_finish_remembers_what_proved_it() {
    let w = world();
    let rule = StepRule { done_when: vec![Need::new("t.issued", "")], ..Default::default() };
    let (_, plan) = w.start(vec![step("calc", &[], rule)]);
    let calc = card(&plan, "calc").id;
    assert!(!card(&plan, "calc").flow.proven);
    // Finishing early is allowed, and said.
    let plan = w.stage(calc, Stage::Done).unwrap();
    assert!(card(&plan, "calc").flow.log[0].says.contains("calculations are issued"));
    w.stage(calc, Stage::Doing).unwrap();

    let node = w.issue("Beam B1", 1, true);
    assert!(card(&w.plan.plan(&w.eng, plan.project.id).unwrap(), "calc").flow.proven);
    let plan = w.stage(calc, Stage::Done).unwrap();
    assert!(card(&plan, "calc").flow.changed.is_empty());

    w.other.issued.lock().unwrap().proof[0].version = 2;
    let plan = w.plan.plan(&w.eng, plan.project.id).unwrap();
    assert_eq!(card(&plan, "calc").flow.changed, ["Beam B1 changed since"]);
    assert!(w.decide(&w.eng, calc, Decision::Accept, "").is_err());
    let plan = w.decide(&w.eng, calc, Decision::Accept, "typo in the title").unwrap();
    assert!(card(&plan, "calc").flow.changed.is_empty());

    // Deleted for good: its link goes with it, the count does not.
    let ops = w.graph.edges_at(&node, None).unwrap().into_iter().map(|e| Op::Unlink(e.id));
    w.graph.apply(ops.chain([Op::Delete { node }]).collect()).unwrap();
    w.other.issued.lock().unwrap().proof.clear();
    let plan = w.plan.plan(&w.eng, plan.project.id).unwrap();
    assert_eq!(card(&plan, "calc").flow.changed, ["1 record it rested on was deleted"]);
}

#[test]
fn conditions_options_and_repeats() {
    let w = world();
    let when = |v: &str| vec![Clause { fact: Fact::Category, test: Test::Is, value: v.into() }];
    let (_, plan) = w.start(vec![
        step("start", &[], stop(false, "")),
        step("icf", &["start"], StepRule { when: when("ICF"), ..Default::default() }),
        step("rfi", &["icf"], StepRule { mode: Mode::Optional, ..Default::default() }),
        step("review", &["start"], StepRule { repeat: Some(Need::new("t.issued", "")), ..Default::default() }),
        step("close", &["icf", "rfi", "review"], StepRule::default()),
    ]);
    assert!(!card(&plan, "icf").flow.needed);
    assert_eq!(plan.tasks.len(), 3);
    // The approval still holds what follows a step that is not needed.
    assert_eq!(card(&plan, "close").flow.held_by, [card(&plan, "start").id]);
    let names = |p: &PlanDto| p.offers.iter().map(|o| o.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&plan), ["rfi"]);

    w.issue("Beam", 1, true);
    w.issue("Wall", 1, true);
    let mut plan = w.plan.plan(&w.eng, plan.project.id).unwrap();
    assert_eq!(names(&plan), ["rfi", "review: Beam", "review: Wall"]);
    for o in plan.offers.clone() {
        plan = w.plan.take_offer(&w.eng, plan.project.id, TakeOffer { run: o.run, step: o.step, each: o.each }).unwrap();
    }
    // An optional step can be added again; each item has its one card.
    assert_eq!(names(&plan), ["rfi"]);
    let close = card(&plan, "close");
    for n in ["review: Beam", "review: Wall", "rfi"] {
        assert!(close.depends_on.contains(&card(&plan, n).id), "{n}");
    }
}

#[test]
fn a_job_moves_to_a_new_version_when_asked() {
    let w = world();
    let (t, plan) = w.start(vec![
        step("a", &[], StepRule::default()),
        step("b", &["a"], StepRule::default()),
        step("c", &["b"], StepRule::default()),
        step("old", &["a"], StepRule::default()),
        step("begun", &["a"], StepRule::default()),
    ]);
    assert_eq!((t.version, plan.runs[0].version, plan.runs[0].newer), (1, 1, None));
    let id = |n: &str| card(&plan, n).id;
    w.stage(id("a"), Stage::Done).unwrap();
    w.stage(id("begun"), Stage::Doing).unwrap();
    w.plan.edit_task(&w.eng, id("b"), EditPlanTask { hours: Some(9), ..Default::default() }).unwrap();

    let mut body = t.body.clone();
    body.tasks[0].hours = 40; // a: finished
    body.tasks[1].hours = 6; // b: ours differs
    body.tasks[2].hours = 7; // c: taken
    body.tasks.truncate(3);
    body.tasks.insert(2, step("n", &["b"], StepRule::default()));
    body.tasks[3].depends_on = vec!["n".into()];
    body.tasks.insert(0, step("kickoff", &[], StepRule::default()));
    body.tasks[1].depends_on = vec!["kickoff".into()];
    let t = w.plan.update_template(&w.eng, t.id, body).unwrap();
    assert_eq!(t.version, 2);
    w.plan.set_required(&w.eng, t.id, 2).unwrap();
    let plan = w.plan.plan(&w.eng, plan.project.id).unwrap();
    assert_eq!((plan.runs[0].newer, plan.runs[0].required), (Some(2), true));

    let u = w.plan.run_update(&w.eng, plan.project.id, 0).unwrap();
    let got: Vec<_> = u.changes.iter().map(|c| (c.name.as_str(), c.what)).collect();
    use ChangeKind::*;
    assert_eq!(got, [
        ("kickoff", AddedPast), ("n", Added), ("a", Finished), ("b", Changed), ("c", Changed),
        ("old", Removed), ("begun", Retired),
    ]);
    let take = |to| w.plan.take_run_update(
        &w.eng, plan.project.id, 0, TakeRunUpdate { to, add_past: vec![] }, ExpectVersion::default());
    assert!(matches!(take(3), Err(SesError::Conflict(_))));
    let plan = take(2).unwrap();
    assert_eq!((plan.runs[0].version, plan.runs[0].newer, plan.runs[0].required), (2, None, false));
    assert_eq!(card(&plan, "a").hours, 4);
    assert_eq!(card(&plan, "b").hours, 9);
    assert_eq!(card(&plan, "c").hours, 7);
    assert_eq!(card(&plan, "c").depends_on, [card(&plan, "n").id]);
    assert!(card(&plan, "begun").flow.retired);
    assert!(!plan.tasks.iter().any(|t| t.name == "old" || t.name == "kickoff"));
    assert!(take(2).is_err());
}

#[test]
fn longer_steps_push_what_waits_on_them() {
    let w = world();
    let (t, plan) = w.start(vec![
        step("a", &[], StepRule::default()),
        step("b", &["a"], StepRule::default()),
        step("c", &["b"], StepRule::default()),
    ]);
    let mut body = t.body.clone();
    body.tasks[0].days += 3;
    w.plan.update_template(&w.eng, t.id, body).unwrap();
    let take = TakeRunUpdate { to: 2, add_past: vec![] };
    let now = w.plan.take_run_update(&w.eng, plan.project.id, 0, take, ExpectVersion::default()).unwrap();
    assert!(card(&now, "a").due < card(&now, "b").start, "{:?}", now.tasks);
    assert!(card(&now, "b").due < card(&now, "c").start);
    assert!(card(&now, "c").start > card(&plan, "c").start);
}

#[test]
fn a_new_version_cannot_drop_a_stamp_from_a_job() {
    let w = world();
    let (t, plan) = w.start(vec![
        step("a", &[], StepRule::default()),
        step("stamp", &["a"], stop(true, "")),
        step("z", &["stamp"], StepRule::default()),
    ]);
    let mut body = t.body.clone();
    body.tasks.remove(1);
    body.tasks[1].depends_on = vec!["a".into()];
    w.plan.update_template(&w.eng, t.id, body).unwrap();
    let take = TakeRunUpdate { to: 2, add_past: vec![] };
    let plan = w.plan.take_run_update(&w.eng, plan.project.id, 0, take, ExpectVersion::default()).unwrap();
    assert_eq!(card(&plan, "z").flow.held_by, [card(&plan, "stamp").id]);
}

#[test]
fn a_personal_copy_takes_the_originals_changes() {
    let w = world();
    let (t, _) = w.start(vec![step("a", &[], StepRule::default())]);
    let me = Owner::Person(w.eng.person);
    let copy = w.plan.duplicate_template(&w.eng, t.id, Some("My flow".into()), me).unwrap();
    assert_eq!((copy.owner, copy.came_from.as_ref().unwrap().version), (me, 1));
    let sees = |p: &Principal| w.plan.list_templates(p, false).unwrap().iter().any(|x| x.id == copy.id);
    assert!(sees(&w.eng) && !sees(&w.boss));

    let mut body = t.body.clone();
    body.tasks.push(step("b", &["a"], StepRule::default()));
    w.plan.update_template(&w.eng, t.id, body).unwrap();
    let u = w.plan.template_update(&w.eng, copy.id).unwrap();
    assert_eq!((u.from, u.to, u.changes.len()), (1, 2, 1));
    let copy = w.plan.take_template_update(&w.eng, copy.id, 2, ExpectVersion::default()).unwrap();
    assert_eq!((copy.body.tasks.len(), copy.body.name.as_str(), copy.version), (2, "My flow", 2));
    assert_eq!(copy.came_from.unwrap().version, 2);
    w.plan.set_owner(&w.eng, copy.id, Owner::Company).unwrap();
    assert!(sees(&w.boss));
}

#[test]
fn reactions_happen_once() {
    let w = world();
    let then = |at, ask: &str| Then { at, ask: ask.into() };
    let t = w.plan.create_template(&w.eng, flow(vec![
        step("calc", &[], StepRule {
            done_when: vec![Need::new("t.issued", "")],
            then: vec![then(Moment::Ready, asks::ASSIGN), then(Moment::Proven, asks::FINISH), then(Moment::Done, "t.draft")],
            ..Default::default()
        }),
        step("next", &["calc"], StepRule { then: vec![then(Moment::Ready, asks::REMIND)], ..Default::default() }),
    ])).unwrap();
    let lead = Lead { department: "Engineering".into(), person: w.eng.person };
    let plan = w.job("J1", t.id, vec![lead]);
    let project = plan.project.id;
    assert!(card(&plan, "next").flow.log.is_empty());
    // Something elsewhere proves it: the sweep moves the plan.
    w.issue("Beam", 1, true);
    let who = |_| Some(w.eng.clone());
    w.plan.sweep(&who).unwrap();
    w.plan.sweep(&who).unwrap();
    let plan = w.plan.plan(&w.eng, project).unwrap();
    assert!(card(&plan, "calc").done());
    assert_eq!(w.other.drafts.load(Ordering::SeqCst), 1);
    assert!(card(&plan, "calc").flow.log.iter().any(|e| e.says == "Draft made"));
    let log = &card(&plan, "next").flow.log;
    assert_eq!((log.len(), log[0].kind.as_str()), (1, "reminder"));

    // A refusal is kept on the card, and the plan goes on.
    *w.other.refuse.lock().unwrap() = true;
    let lead = Lead { department: "Engineering".into(), person: w.eng.person };
    let plan = w.job("J2", t.id, vec![lead]);
    assert!(card(&plan, "calc").done());
    assert!(card(&plan, "calc").flow.log.iter().any(|e| e.kind == "refused" && e.says.contains("rate")));
}

#[test]
fn the_watcher_notices_other_suites() {
    let w = world();
    let t = w.plan.create_template(&w.eng, flow(vec![step("calc", &[], StepRule {
        done_when: vec![Need::new("t.issued", "")],
        then: vec![Then { at: Moment::Proven, ask: asks::FINISH.into() }],
        ..Default::default()
    })])).unwrap();
    let plan = w.job("J1", t.id, vec![]);
    let eng = w.eng.clone();
    w.plan.watch(move |_| Some(eng.clone()));
    w.issue("Beam", 1, true);
    w.graph.alloc_node(spaces::PERSON).unwrap();
    let id = card(&plan, "calc").id;
    for _ in 0..100 {
        if w.project.task(id).unwrap().done {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("nobody noticed");
}

#[test]
fn past_jobs_teach_and_files_carry_no_names() {
    let w = world();
    let rule = StepRule { done_when: vec![Need::new("t.issued", "")], ..Default::default() };
    let mut body = flow(vec![step("calc", &[], rule), step("gone", &[], StepRule::default())]);
    body.category = "house".into();
    let t = w.plan.create_template(&w.eng, body.clone()).unwrap();
    for (code, minutes) in [("Q100", 120), ("Q200", 240)] {
        let plan = w.job(code, t.id, vec![]);
        let id = card(&plan, "calc").id;
        w.plan.log_time(&w.eng, id, LogTime { date: "2026-01-05".into(), minutes, ..Default::default() }).unwrap();
        w.plan.remove_task(&w.eng, card(&plan, "gone").id).unwrap();
        w.plan.add_task(&w.eng, plan.project.id, NewPlanTask { name: "site visit".into(), ..Default::default() }).unwrap();
        w.stage(id, Stage::Done).unwrap();
    }
    let ask = TryWorkflow { body, template: Some(t.id) };
    let past = w.plan.replay(&w.eng, ask.clone()).unwrap();
    assert_eq!(past.len(), 2);
    assert_eq!((past[0].matched, past[0].actual_minutes, past[0].planned_minutes), (1, 240, 240));
    assert_eq!((&past[0].extra[..], &past[0].unused[..], &past[0].unproven[..]),
        (&["site visit".to_string()][..], &["gone".to_string()][..], &["calc".to_string()][..]));
    let e = w.plan.estimates(&w.eng, ask).unwrap();
    assert_eq!((e.len(), e[0].jobs, e[0].low, e[0].high), (1, 2, 120, 240));
    assert_eq!(e[0].closest, Some(("Q200".into(), 240)));

    let mut said = t.body.clone();
    said.tasks[0].description = "Do it like q100".into();
    w.plan.update_template(&w.eng, t.id, said).unwrap();
    let mut out = w.plan.export_template(&w.eng, t.id).unwrap();
    assert_eq!(out.mentions, ["Q100 Job Q100"]);
    let text = serde_json::to_string(&out.package).unwrap();
    assert!(!text.contains(&w.eng.person.to_string()) && !text.contains("Erin"));
    out.package.body.tasks[0].rule.done_when[0].signal = "x.unknown".into();
    let got = w.plan.import_template(&w.boss, ImportPackage { package: out.package, owner: Owner::Company }).unwrap();
    assert_eq!(got.missing, ["x.unknown"]);
    assert_eq!((got.template.version, got.template.came_from), (1, None));
}

/// Numbers for `docs/infinite-db/feedback.md`; run with `--ignored`.
#[test]
#[ignore = "a measurement"]
fn how_long_a_large_plan_takes() {
    let w = world();
    let rule = |i: usize| StepRule {
        done_when: vec![Need::new("t.issued", "")],
        then: vec![Then { at: Moment::Ready, ask: asks::REMIND.into() }],
        gate: (i % 10 == 0).then(Gate::default),
        ..Default::default()
    };
    let steps = (0..100)
        .map(|i| step(&format!("s{i}"), &(i > 0).then(|| format!("s{}", i - 1)).iter().map(String::as_str).collect::<Vec<_>>(), rule(i)))
        .collect();
    let t = w.plan.create_template(&w.eng, flow(steps)).unwrap();
    let time = |what: &str, n: u32, f: &mut dyn FnMut()| {
        let at = std::time::Instant::now();
        (0..n).for_each(|_| f());
        eprintln!("{what}: {:?}", at.elapsed() / n);
    };
    let mut project = None;
    time("lay out 100 steps", 1, &mut || project = Some(w.job("BIG", t.id, vec![]).project.id));
    let project = project.unwrap();
    time("open the plan", 20, &mut || { w.plan.plan(&w.eng, project).unwrap(); });
    let who = |_| Some(w.eng.clone());
    time("sweep 1 job", 20, &mut || w.plan.sweep(&who).unwrap());
    for i in 0..19 {
        w.job(&format!("J{i}"), t.id, vec![]);
    }
    time("sweep 20 jobs", 5, &mut || w.plan.sweep(&who).unwrap());
    let mut body = t.body.clone();
    for i in 0..200 {
        body.tasks[0].hours = i + 5;
        w.plan.update_template(&w.eng, t.id, body.clone()).unwrap();
    }
    time("find version 1 among 201", 20, &mut || {
        super::store::body_at(&*w.graph, t.id, 1).unwrap().unwrap();
    });
}

// --- the review desk (ADR 0141) ---------------------------------------------

#[test]
fn a_stamp_notices_what_changed_under_it_and_only_its_engineer_waves_it_through() {
    let w = world();
    let b1 = w.issue("Beam B1", 1, true);
    // The workflow says nothing about calculations.
    let (_, plan) = w.start(vec![step("design", &[], StepRule::default()), step("stamp", &["design"], stop(true, ""))]);
    let (project, stamp) = (plan.project.id, card(&plan, "stamp").id);
    assert_eq!(card(&plan, "stamp").flow.rests.len(), 1);
    assert!(card(&plan, "stamp").flow.needs.is_empty(), "shown, not required");
    w.assign(stamp, &w.boss);
    w.stage(card(&plan, "design").id, Stage::Done).unwrap();
    w.decide(&w.boss, stamp, Decision::Approve, "").unwrap();
    assert!(w.plan.reviews(&w.boss).unwrap().is_empty(), "nothing to do");
    let work = || w.plan.my_work(&w.boss).unwrap();
    assert!(work().is_empty());

    w.other.issued.lock().unwrap().proof[0].version = 2;
    w.issue("Beam B2", 1, true);
    let desk = w.plan.reviews(&w.boss).unwrap();
    assert_eq!(desk[0].group, ReviewGroup::Changed);
    assert_eq!(desk[0].task.flow.changed, ["Beam B1 changed since", "Beam B2 was added since"]);
    assert_eq!(work().len(), 1, "My work shows it too");

    // Erin is on the job, but it is not her stamp.
    assert!(matches!(w.decide(&w.eng, stamp, Decision::Accept, "fine"), Err(SesError::Forbidden(_))));
    let plan = w.decide(&w.boss, stamp, Decision::Accept, "camber note only").unwrap();
    assert!(card(&plan, "stamp").flow.changed.is_empty());
    assert!(w.plan.reviews(&w.boss).unwrap().is_empty());

    // Deleted for good is noticed as well.
    w.other.issued.lock().unwrap().proof.retain(|p| p.node != b1);
    let plan = w.plan.plan(&w.eng, project).unwrap();
    assert_eq!(card(&plan, "stamp").flow.changed, ["Beam B1 no longer counts"]);
}

#[test]
fn the_desk_gathers_every_project_and_orders_them() {
    let w = world();
    let t = w
        .plan
        .create_template(&w.eng, flow(vec![
            step("design", &[], StepRule::default()),
            step("check", &["design"], stop(false, "design")),
            step("issue", &["check"], StepRule::default()),
            step("close", &["issue"], StepRule::default()),
        ]))
        .unwrap();
    let short = w
        .plan
        .create_template(&w.eng, flow(vec![
            step("sketch", &[], StepRule::default()),
            step("look", &["sketch"], stop(true, "")),
        ]))
        .unwrap();
    let boss = |plan: &PlanDto, name: &str| w.assign(card(plan, name).id, &w.boss);
    let a = w.job("A", t.id, vec![]);
    let b = w.job("B", short.id, vec![]);
    let c = w.job("C", t.id, vec![]);
    boss(&a, "check");
    boss(&b, "look");
    boss(&c, "check");
    // An ordinary task of theirs is not a review.
    boss(&c, "design");
    let desk = || -> Vec<(String, ReviewGroup, u32)> {
        w.plan.reviews(&w.boss).unwrap().into_iter().map(|r| (r.project.code, r.group, r.holds_up)).collect()
    };
    assert!(desk().iter().all(|r| r.1 == ReviewGroup::Coming));
    assert_eq!(w.plan.reviews(&w.boss).unwrap()[0].waiting, ["design"]);
    w.stage(card(&b, "sketch").id, Stage::Done).unwrap();
    w.stage(card(&a, "design").id, Stage::Done).unwrap();
    use ReviewGroup::*;
    // Both are due the same way; A holds up two steps, B none.
    assert_eq!(desk(), [("A".into(), Ready, 2), ("B".into(), Ready, 0), ("C".into(), Coming, 2)]);
    w.decide(&w.boss, card(&a, "check").id, Decision::SendBack, "hold-down at grid C").unwrap();
    assert_eq!(desk(), [("B".into(), Ready, 0), ("C".into(), Coming, 2), ("A".into(), SentBack, 2)]);
    let sent = w.plan.reviews(&w.boss).unwrap().pop().unwrap();
    assert_eq!(sent.asked.unwrap().says, "hold-down at grid C");
    assert!(w.plan.reviews(&w.eng).unwrap().is_empty(), "each person has their own");
}

#[test]
fn a_second_look_starts_with_what_changed() {
    let w = world();
    w.issue("Beam B1", 1, true);
    let gone = w.issue("Beam B2", 1, true);
    let (_, plan) = w.start(vec![step("design", &[], StepRule::default()), step("stamp", &["design"], stop(true, ""))]);
    let (design, stamp) = (card(&plan, "design").id, card(&plan, "stamp").id);
    w.assign(stamp, &w.boss);
    // From the step before it, the note lands on the approval.
    let plan = w.plan.tell_reviewer(&w.eng, design, "Least sure about the north step").unwrap();
    assert_eq!(card(&plan, "stamp").flow.log[0].kind, "told");
    w.stage(design, Stage::Done).unwrap();

    let first = w.plan.review(&w.boss, stamp).unwrap();
    assert_eq!((first.looked_at, first.since.len(), first.pieces.len()), (None, 0, 2));
    assert_eq!(first.said[0].says, "Least sure about the north step");
    assert!(first.before[0].done);
    let seen: Vec<Seen> = first.pieces.iter().map(Seen::of).collect();
    w.plan
        .leave_review(&w.boss, stamp, LeaveReview { note: "Next: frost wall".into(), seen: seen.clone() })
        .unwrap();
    let again = w.plan.review(&w.boss, stamp).unwrap();
    assert!(again.looked_at.is_some() && again.since.is_empty());
    assert_eq!(again.note, "Next: frost wall");
    // The note is nobody else's.
    let erin = w.plan.review(&w.eng, stamp).unwrap();
    assert!(erin.note.is_empty() && erin.looked_at.is_none());

    {
        let mut s = w.other.issued.lock().unwrap();
        s.proof[0].version = 3;
        s.proof.retain(|p| p.node != gone);
    }
    w.issue("Beam B3", 1, true);
    let again = w.plan.review(&w.boss, stamp).unwrap();
    let since: Vec<_> = again.since.iter().map(|s| (s.title.as_str(), s.what)).collect();
    assert_eq!(since, [("Beam B1", SinceKind::Changed), ("Beam B3", SinceKind::Added), ("Beam B2", SinceKind::Removed)]);
    assert_eq!(again.since[0].lines, ["moved on from 1"]);
    // Leaving again judges nothing, so the changes are still there after it.
    let now: Vec<Seen> = again.pieces.iter().map(Seen::of).collect();
    w.plan.leave_review(&w.boss, stamp, LeaveReview { note: "Later".into(), seen: now }).unwrap();
    let left = w.plan.review(&w.boss, stamp).unwrap();
    assert_eq!((left.note.as_str(), left.looked_at, left.since.len()), ("Later", again.looked_at, 3));

    // A stamp is for what was on the page, not for what came after.
    let give = |seen: Vec<Seen>| {
        let req = Decide { decision: Decision::Approve, reason: String::new(), seen: Some(seen) };
        w.plan.decide(&w.boss, stamp, req, ExpectVersion::default())
    };
    match give(seen) {
        Err(SesError::Conflict(why)) => assert!(why.contains("Beam B1"), "{why}"),
        other => panic!("expected a conflict, got {other:?}"),
    }
    give(again.pieces.iter().map(Seen::of).collect()).unwrap();
    let done = w.plan.review(&w.boss, stamp).unwrap();
    assert!(done.since.is_empty() && done.note.is_empty());

    // Nor does "it makes no difference" cover a change not on the page.
    let seen: Vec<Seen> = done.pieces.iter().map(Seen::of).collect();
    w.other.issued.lock().unwrap().proof[0].version = 4;
    let req = Decide { decision: Decision::Accept, reason: "note only".into(), seen: Some(seen) };
    assert!(matches!(w.plan.decide(&w.boss, stamp, req, ExpectVersion::default()), Err(SesError::Conflict(_))));
}

#[test]
fn where_i_left_off_is_mine_and_is_the_reviewers_note_too() {
    let w = world();
    w.issue("Beam B1", 1, true);
    let (_, plan) = w.start(vec![step("design", &[], StepRule::default()), step("stamp", &["design"], stop(true, ""))]);
    let (design, stamp) = (card(&plan, "design").id, card(&plan, "stamp").id);
    w.assign(design, &w.eng);
    w.assign(stamp, &w.boss);
    let on_my_work = || w.plan.my_work(&w.eng).unwrap()[0].left_off.note.clone();

    let saved = w.plan.set_left_off(&w.eng, design, "  Checked B1.\nNext: B2 bearing ").unwrap();
    assert_eq!(saved.note, "Checked B1. Next: B2 bearing", "one line");
    assert!(saved.at.is_some());
    assert_eq!(w.plan.left_off(&w.eng, design).unwrap(), saved);
    assert_eq!(on_my_work(), saved.note);
    // Nobody else is given it.
    assert_eq!(w.plan.left_off(&w.boss, design).unwrap(), LeftOff::default());
    // The next one takes its place, and an empty one takes it away.
    w.plan.set_left_off(&w.eng, design, "Bearing done").unwrap();
    assert_eq!(on_my_work(), "Bearing done");
    assert_eq!(w.plan.set_left_off(&w.eng, design, " ").unwrap(), LeftOff::default());
    assert_eq!(on_my_work(), "");

    // On an approval it is the review page's note, and it is not a look.
    w.plan.set_left_off(&w.boss, stamp, "Start with the footings").unwrap();
    let first = w.plan.review(&w.boss, stamp).unwrap();
    assert_eq!((first.note.as_str(), first.looked_at, first.since.len()), ("Start with the footings", None, 0));
    let seen: Vec<Seen> = first.pieces.iter().map(Seen::of).collect();
    w.plan.leave_review(&w.boss, stamp, LeaveReview { note: "Next: frost wall".into(), seen }).unwrap();
    assert_eq!(w.plan.left_off(&w.boss, stamp).unwrap().note, "Next: frost wall");
    // Nor does a later one touch what they had seen.
    let looked = w.plan.review(&w.boss, stamp).unwrap().looked_at;
    w.issue("Beam B2", 1, true);
    w.plan.set_left_off(&w.boss, stamp, "Wall steel").unwrap();
    let again = w.plan.review(&w.boss, stamp).unwrap();
    assert!(looked.is_some());
    assert_eq!((again.note.as_str(), again.looked_at, again.since.len()), ("Wall steel", looked, 1));
}

#[test]
fn a_look_goes_with_its_card() {
    let w = world();
    let (_, plan) = w.start(vec![step("design", &[], StepRule::default()), step("check", &["design"], stop(false, ""))]);
    let check = card(&plan, "check").id;
    w.plan.leave_review(&w.boss, check, LeaveReview { note: "later".into(), seen: vec![] }).unwrap();
    assert_eq!(w.graph.list(spaces::PLAN_LOOK).unwrap().len(), 1);
    w.plan.remove_task(&w.eng, check).unwrap();
    assert!(w.graph.list(spaces::PLAN_LOOK).unwrap().is_empty());
}

#[test]
fn the_starters_end_in_a_real_stamp() {
    for (key, body) in crate::starters::all() {
        let stamps: Vec<_> = body.tasks.iter().filter(|t| t.rule.gate.as_ref().is_some_and(|g| g.stamp)).collect();
        assert_eq!(stamps.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["stamp"], "{key}");
    }
}
