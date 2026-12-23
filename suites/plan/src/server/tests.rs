use std::sync::Arc;

use ses_graph::GraphDb;
use ses_ports::{ExpectVersion, Graph, NodeRef, Op, Principal, ProjectBasics, Role, SesError, SuiteMeta, spaces};
use suite_project::ProjectSuite;
use suite_project::server::ProjectService;

use super::PlanService;
use crate::PlanSuite;
use crate::dto::*;
use crate::schedule::{is_workday, parse_date};

struct World {
    plan: PlanService,
    project: Arc<ProjectService>,
    graph: Arc<GraphDb>,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON]).unwrap();
    graph.declare(ProjectSuite.spaces()).unwrap();
    graph.declare(PlanSuite.spaces()).unwrap();
    let project = Arc::new(ProjectService::new(graph.clone()));
    let plan = PlanService::new(graph.clone(), project.clone(), project.clone());
    plan.seed_starters().unwrap();
    World {
        plan,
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

fn starter(w: &World, p: &Principal, key: &str) -> TemplateDto {
    w.plan
        .list_templates(p, false)
        .unwrap()
        .into_iter()
        .find(|t| t.starter.as_deref() == Some(key))
        .unwrap()
}

fn client(w: &World, p: &Principal) -> NodeRef {
    w.project
        .create_client(
            p,
            suite_project::dto::NewClient {
                name: "Heritage Homes".into(),
                ..Default::default()
            },
        )
        .unwrap()
        .id
}

fn basics(client: NodeRef, code: &str) -> ProjectBasics {
    ProjectBasics {
        code: code.into(),
        name: "Bailey Residence".into(),
        client: Some(client),
        category: "house".into(),
        ..Default::default()
    }
}

/// An engineer opens a Residential Wood job with a drafter and a field lead.
fn wood_job(w: &World) -> (Principal, Principal, Principal, PlanDto) {
    let eng = person(w, "Erin", &[Role::Engineer]);
    let drafter = person(w, "Dana", &[Role::Drafter]);
    let field = person(w, "Cal", &[]);
    let c = client(w, &eng);
    let t = starter(w, &eng, "residential-wood");
    let plan = w
        .plan
        .create_project(
            &eng,
            NewPlannedProject {
                project: basics(c, "HH101"),
                template: Some(t.id),
                // A Friday, so the weekend has to be skipped.
                start: Some("2027-01-01".into()),
                leads: vec![
                    Lead {
                        department: "Drafting".into(),
                        person: drafter.person,
                    },
                    Lead {
                        department: "construction management".into(),
                        person: field.person,
                    },
                    Lead {
                        department: "Engineering".into(),
                        person: eng.person,
                    },
                ],
            },
        )
        .unwrap();
    (eng, drafter, field, plan)
}

fn find<'a>(plan: &'a PlanDto, name: &str) -> &'a PlanTaskDto {
    plan.tasks
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no task {name}"))
}

#[test]
fn starters_are_seeded_once() {
    let w = world();
    let admin = person(&w, "Ada", &[Role::Admin]);
    assert_eq!(w.plan.seed_starters().unwrap(), 0);
    let names: Vec<String> = w
        .plan
        .list_templates(&admin, false)
        .unwrap()
        .into_iter()
        .map(|t| t.body.name)
        .collect();
    assert_eq!(names, ["Residential Wood", "Residential ICF", "BTH", "Lift Plans"]);
}

#[test]
fn duplicates_are_independent() {
    let w = world();
    let eng = person(&w, "Erin", &[Role::Engineer]);
    let wood = starter(&w, &eng, "residential-wood");
    let copy = w.plan.duplicate_template(&eng, wood.id, None, Owner::Company).unwrap();
    assert_eq!(copy.body.name, "Copy of Residential Wood");
    assert_eq!(copy.starter, None);
    assert_eq!(copy.body.tasks.len(), wood.body.tasks.len());
    let again = w.plan.duplicate_template(&eng, wood.id, None, Owner::Company).unwrap();
    assert_eq!(again.body.name, "Copy of Residential Wood (2)");

    let mut body = copy.body.clone();
    body.name = "Wood - big custom home".into();
    body.tasks.retain(|t| t.department != "Construction Support");
    // Drop dependencies on the removed tasks, as the editor does.
    let keys: Vec<String> = body.tasks.iter().map(|t| t.key.clone()).collect();
    for t in body.tasks.iter_mut() {
        t.depends_on.retain(|d| keys.contains(d));
    }
    w.plan.update_template(&eng, copy.id, body).unwrap();
    let original = w.plan.get_template(&eng, wood.id).unwrap();
    assert_eq!(original.body, wood.body);

    // Starters can be archived, not deleted; copies can be deleted.
    assert!(matches!(
        w.plan.delete_template(&eng, wood.id),
        Err(SesError::Conflict(_))
    ));
    w.plan.archive_template(&eng, wood.id, true).unwrap();
    assert_eq!(w.plan.list_templates(&eng, false).unwrap().len(), 5);
    assert_eq!(w.plan.list_templates(&eng, true).unwrap().len(), 6);
    w.plan.delete_template(&eng, again.id).unwrap();
}

#[test]
fn only_project_starters_edit_templates() {
    let w = world();
    let drafter = person(&w, "Dana", &[Role::Drafter]);
    let wood = starter(&w, &drafter, "residential-wood");
    assert!(!wood.can_edit);
    assert!(matches!(
        w.plan.duplicate_template(&drafter, wood.id, None, Owner::Company),
        Err(SesError::Forbidden(_))
    ));
}

#[test]
fn bad_templates_are_explained() {
    let w = world();
    let eng = person(&w, "Erin", &[Role::Engineer]);
    let mut body = starter(&w, &eng, "bth").body;
    body.tasks[1].depends_on = vec![body.tasks[2].key.clone()];
    body.tasks[2].depends_on = vec![body.tasks[1].key.clone()];
    let err = w.plan.create_template(&eng, body).unwrap_err();
    assert!(err.message().contains("circle"), "{err}");
}

#[test]
fn a_template_becomes_a_scheduled_staffed_project() {
    let w = world();
    let (eng, drafter, field, plan) = wood_job(&w);
    let template = starter(&w, &eng, "residential-wood");
    assert_eq!(plan.tasks.len(), template.body.tasks.len());
    assert_eq!(plan.phases.len(), template.body.phases.len());
    assert_eq!(plan.templates, ["Residential Wood"]);
    assert_eq!(plan.project.code, "HH101");

    // Departments went to their leads; Office had no lead.
    for t in &plan.tasks {
        let want = match t.department.as_str() {
            "Drafting" => Some(drafter.person),
            // The lead was picked under the old name; it still counts.
            "Construction Support" => Some(field.person),
            "Engineering" => Some(eng.person),
            _ => None,
        };
        assert_eq!(t.assignee, want, "{}", t.name);
        let (s, d) = (t.start.clone().unwrap(), t.due.clone().unwrap());
        assert!(is_workday(parse_date(&s).unwrap()), "{} starts on a weekend", t.name);
        assert!(d >= s);
    }
    // The job starts on the Friday; the next task waits for Monday.
    assert_eq!(find(&plan, "Open job, confirm scope and fee").start.as_deref(), Some("2027-01-01"));
    let collect = find(&plan, "Collect plans and site information");
    assert_eq!(collect.start.as_deref(), Some("2027-01-04"));
    assert_eq!(collect.waiting_on.len(), 1);

    // Leads joined the team, so they can see the job and log time.
    let detail = w.project.project_detail(&eng, plan.project.id).unwrap();
    assert_eq!(detail.members.len(), 3);
    assert!(w.plan.plan(&drafter, plan.project.id).is_ok());
}

#[test]
fn done_follows_the_project_suite() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let open = find(&plan, "Open job, confirm scope and fee").id;
    let after = w
        .plan
        .edit_task(&eng, open, EditPlanTask { stage: Some(Stage::Done), ..Default::default() })
        .unwrap();
    assert!(find(&after, "Open job, confirm scope and fee").done());
    assert!(find(&after, "Collect plans and site information").waiting_on.is_empty());

    // Reopened on the project's own Tasks list: the plan follows.
    w.project
        .set_task_status(&eng, open, suite_project::dto::TaskStatus::Open)
        .unwrap();
    let plan = w.plan.plan(&eng, plan.project.id).unwrap();
    assert_eq!(find(&plan, "Open job, confirm scope and fee").stage, Stage::Todo);

    // In-progress and review are the plan's own.
    let plan = w
        .plan
        .edit_task(&eng, open, EditPlanTask { stage: Some(Stage::Review), ..Default::default() })
        .unwrap();
    assert_eq!(find(&plan, "Open job, confirm scope and fee").stage, Stage::Review);
}

#[test]
fn my_work_lists_my_open_tasks_soonest_first() {
    let w = world();
    let (_, drafter, _, _) = wood_job(&w);
    let mine = w.plan.my_work(&drafter).unwrap();
    assert!(!mine.is_empty());
    assert!(mine.iter().all(|m| m.task.department == "Drafting"));
    let dues: Vec<String> = mine.iter().map(|m| m.task.due.clone().unwrap()).collect();
    let mut sorted = dues.clone();
    sorted.sort();
    assert_eq!(dues, sorted);
    assert_eq!(mine[0].phase, "Drafting");
}

#[test]
fn edits_are_checked() {
    let w = world();
    let (eng, drafter, _, plan) = wood_job(&w);
    let a = find(&plan, "Gravity design: joists, beams, headers, posts").id;
    let b = find(&plan, "Framing plans").id;
    // b already waits on a; a waiting on b would be a circle.
    let err = w
        .plan
        .edit_task(&eng, a, EditPlanTask { depends_on: Some(vec![b]), ..Default::default() })
        .unwrap_err();
    assert!(err.message().contains("circle"), "{err}");
    let err = w
        .plan
        .edit_task(
            &eng,
            a,
            EditPlanTask {
                start: Some(Some("2027-02-10".into())),
                due: Some(Some("2027-02-01".into())),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(err.message().contains("before"), "{err}");

    // Members tick checklists and change dates; clearing works with null.
    let plan = w
        .plan
        .edit_task(
            &drafter,
            b,
            EditPlanTask {
                due: Some(None),
                checklist: Some(vec![CheckItem { done: true, ..CheckItem::new("Level 1") }]),
                ..Default::default()
            },
        )
        .unwrap();
    let t = find(&plan, "Framing plans");
    assert_eq!(t.due, None);
    assert_eq!(t.checklist.len(), 1);

    // Someone off the project cannot touch it.
    let stranger = person(&w, "Sam", &[Role::Drafter]);
    assert!(matches!(
        w.plan.edit_task(&stranger, b, EditPlanTask::default()),
        Err(SesError::Forbidden(_))
    ));
    // A drafter (not a manager) cannot pull a new person onto the team.
    assert!(matches!(
        w.plan.edit_task(
            &drafter,
            b,
            EditPlanTask { assignee: Some(Some(stranger.person)), ..Default::default() }
        ),
        Err(SesError::Forbidden(_))
    ));
    // The project manager can, and the new person joins the team.
    w.plan
        .edit_task(
            &eng,
            b,
            EditPlanTask { assignee: Some(Some(stranger.person)), ..Default::default() },
        )
        .unwrap();
    assert!(w.plan.plan(&stranger, plan.project.id).is_ok());
}

#[test]
fn rescheduling_keeps_order_and_length() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let before = find(&plan, "Framing plans").clone();
    let moved = w.plan.reschedule(&eng, plan.project.id, "2027-03-01").unwrap();
    let after = find(&moved, "Framing plans");
    assert_eq!(moved.start.as_deref(), Some("2027-03-01"));
    assert!(after.start > before.start);
    let len = |t: &PlanTaskDto| {
        crate::schedule::workdays_between(
            parse_date(t.start.as_deref().unwrap()).unwrap(),
            parse_date(t.due.as_deref().unwrap()).unwrap(),
        )
    };
    assert_eq!(len(after), len(&before));
    for t in &moved.tasks {
        for d in &t.depends_on {
            let dep = moved.task(*d).unwrap();
            assert!(t.start > dep.due, "{} starts before {} ends", t.name, dep.name);
        }
    }
}

#[test]
fn a_second_template_adds_to_the_plan() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let lift = starter(&w, &eng, "lift-plan");
    let both = w
        .plan
        .apply_template(
            &eng,
            plan.project.id,
            ApplyTemplate { template: lift.id, start: None, leads: vec![] },
        )
        .unwrap();
    assert_eq!(both.tasks.len(), plan.tasks.len() + lift.body.tasks.len());
    // "Intake & setup", "Drafting" and "Review & stamp" are shared.
    assert!(both.phases.len() < plan.phases.len() + lift.body.phases.len());
    assert_eq!(both.templates, ["Residential Wood", "Lift Plans"]);
    assert_eq!(w.plan.get_template(&eng, lift.id).unwrap().used, 1);
}

#[test]
fn a_plan_saves_back_as_a_template() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let saved = w
        .plan
        .save_as_template(
            &eng,
            plan.project.id,
            SaveAsTemplate { name: "Bailey as built".into(), ..Default::default() },
        )
        .unwrap();
    assert_eq!(saved.body.tasks.len(), plan.tasks.len());
    let original = starter(&w, &eng, "residential-wood");
    assert_eq!(
        crate::schedule::template_span(&saved.body),
        crate::schedule::template_span(&original.body)
    );
}

#[test]
fn tasks_with_time_cannot_be_removed() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let open = find(&plan, "Open job, confirm scope and fee").id;
    let notes = find(&plan, "General notes and schedules").id;
    let d = time::OffsetDateTime::now_utc().date();
    w.project
        .create_time(
            &eng,
            suite_project::dto::NewTimeEntry {
                task: open,
                date: format!("{:04}-{:02}-{:02}", d.year(), d.month() as u8, d.day()),
                minutes: 30,
                note: String::new(),
                billable: true,
                tag: Default::default(),
            },
        )
        .unwrap();
    assert!(matches!(w.plan.remove_task(&eng, open), Err(SesError::Conflict(_))));
    let after = w.plan.remove_task(&eng, notes).unwrap();
    assert_eq!(after.tasks.len(), plan.tasks.len() - 1);
    assert!(after.tasks.iter().all(|t| !t.depends_on.contains(&notes)));
}

#[test]
fn tasks_added_outside_the_plan_still_show() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    w.project
        .create_task(
            &eng,
            plan.project.id,
            suite_project::dto::NewTask {
                name: "Call the county".into(),
                description: String::new(),
                assignee: None,
            },
        )
        .unwrap();
    let plan = w.plan.plan(&eng, plan.project.id).unwrap();
    let extra = find(&plan, "Call the county");
    assert_eq!(extra.phase, "");
    assert_eq!(plan.tasks.last().unwrap().name, "Call the county");
}

#[test]
fn phases_can_be_renamed_but_not_dropped_while_full() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let mut phases = plan.phases.clone();
    phases[0].name = "Kickoff".into();
    phases.push(Phase::new("", "Warranty"));
    let renamed = w.plan.set_phases(&eng, plan.project.id, phases.clone()).unwrap();
    assert_eq!(renamed.phases[0].name, "Kickoff");
    assert_eq!(renamed.phases.last().unwrap().key, "warranty");
    phases.remove(0);
    assert!(matches!(
        w.plan.set_phases(&eng, plan.project.id, phases),
        Err(SesError::Conflict(_))
    ));
}

#[test]
fn a_card_splits_its_time_by_step_and_knows_how_long_it_took() {
    use ses_ports::{StartTimer, StopTimer, WorkTag};
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let card = find(&plan, "Lateral design: shear walls, holdowns, diaphragms").clone();
    assert_eq!(card.rate_class, "Engineering");
    assert!(!card.rate_class_set);
    assert!(card.billable);
    assert!(card.checklist.iter().all(|c| !c.key.is_empty()));
    // Opening the job is office overhead in the starters.
    assert!(!find(&plan, "Open job, confirm scope and fee").billable);

    // Bill this card at a different rate, and move it along.
    let edited = w
        .plan
        .edit_task(
            &eng,
            card.id,
            EditPlanTask {
                rate_class: Some("Principal".into()),
                stage: Some(Stage::Doing),
                ..Default::default()
            },
        )
        .unwrap();
    let card2 = edited.task(card.id).unwrap();
    assert_eq!(card2.rate_class, "Principal");
    assert!(card2.started_at.is_some());

    // Time on two steps and on the card as a whole.
    let step = |i: usize| card.checklist[i].clone();
    let timed = |item: &str, label: &str, minutes: u32, billable: bool| {
        w.project
            .start_timer(
                &eng,
                StartTimer {
                    task: card.id,
                    tag: WorkTag {
                        item: item.into(),
                        item_label: label.into(),
                        rate_class: "Principal".into(),
                    },
                    billable,
                    note: String::new(),
                    offset_minutes: 0,
                block_minutes: None,
                },
            )
            .unwrap();
        w.project
            .stop_timer(
                &eng,
                StopTimer {
                    minutes: Some(minutes),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    timed(&step(1).key, &step(1).text, 90, true);
    timed(&step(0).key, &step(0).text, 30, true);
    timed(&step(1).key, &step(1).text, 15, false);
    timed("", "", 20, true);

    // A running timer shows on the card.
    w.project
        .start_timer(
            &eng,
            StartTimer {
                task: card.id,
                tag: WorkTag::default(),
                billable: true,
                note: String::new(),
                offset_minutes: 0,
                block_minutes: None,
            },
        )
        .unwrap();

    let now = w.plan.plan(&eng, plan.project.id).unwrap();
    let c = now.task(card.id).unwrap();
    assert_eq!(c.time.minutes, 155);
    assert_eq!(c.time.billable_minutes, 140);
    assert_eq!(c.time.entries, 4);
    let keys: Vec<&str> = c.time.by_step.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, ["", step(0).key.as_str(), step(1).key.as_str()]);
    let s1 = c.time.step(&step(1).key).unwrap();
    assert_eq!((s1.minutes, s1.billable_minutes), (105, 90));
    assert_eq!(c.time.by_person, vec![(eng.person, 155)]);
    assert_eq!(c.timers.len(), 1);
    assert!(c.timers[0].running);

    // Renaming a step keeps its time with it (keys, not text, link them).
    let mut list = c.checklist.clone();
    list[1].text = "Shear wall lengths, nailing and straps".into();
    list.push(CheckItem::new("Collector at the garage"));
    let renamed = w
        .plan
        .edit_task(&eng, card.id, EditPlanTask { checklist: Some(list), ..Default::default() })
        .unwrap();
    let c = renamed.task(card.id).unwrap();
    assert_eq!(c.checklist[1].key, step(1).key);
    assert_eq!(
        c.time.step(&step(1).key).unwrap().label,
        "Shear wall lengths, nailing and straps"
    );
    assert!(!c.checklist.last().unwrap().key.is_empty());

    // Finishing stamps the time; reopening clears it.
    let done = w
        .plan
        .edit_task(&eng, card.id, EditPlanTask { stage: Some(Stage::Done), ..Default::default() })
        .unwrap();
    assert!(done.task(card.id).unwrap().done_at.is_some());
    let reopened = w
        .plan
        .edit_task(&eng, card.id, EditPlanTask { stage: Some(Stage::Review), ..Default::default() })
        .unwrap();
    assert!(reopened.task(card.id).unwrap().done_at.is_none());
}

#[test]
fn the_plan_is_a_part_of_the_graph_view() {
    use ses_ports::describe::GraphSource;

    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let project = plan.project.id;
    let part = w.plan.part(&eng, project).unwrap();
    assert_eq!(part.nodes.len(), plan.tasks.len());
    let first = &plan.tasks[0];
    let info = &part.nodes[&first.id];
    assert_eq!(info.suite, "planning");
    assert_eq!(info.axes["task_status"].label, "To do");
    assert_eq!(info.axes["schedule"].label, first.start.clone().unwrap());
    let depends: usize = plan.tasks.iter().map(|t| t.depends_on.len()).sum();
    assert!(depends > 0);
    assert_eq!(part.links.len(), depends);
    let decls = w.plan.link_kinds();
    assert!(part.links.iter().all(|e| decls.iter().any(|d| d.covers(&e.kind))));
    // The same plan gives the same link ids.
    assert_eq!(w.plan.part(&eng, project).unwrap().links, part.links);
}

#[test]
fn a_member_wires_a_task_to_what_it_is_about_and_a_stranger_cannot() {
    use ses_ports::describe::GraphSource;

    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let stranger = person(&w, "Sam", &[Role::Engineer]);
    let project = plan.project.id;
    let (first, second) = (plan.tasks[0].id, plan.tasks[1].id);
    // Anything can be what a task is about; here, the project node itself.
    let thing = NodeRef::new(spaces::PROJECT.id, project.id);
    assert!(matches!(
        w.plan.link(&stranger, project, crate::kinds::ABOUT, first, thing),
        Err(SesError::Forbidden(_))
    ));
    w.plan.link(&eng, project, crate::kinds::ABOUT, first, thing).unwrap();
    // Drawn twice is still one link.
    w.plan.link(&eng, project, crate::kinds::ABOUT, first, thing).unwrap();
    let part = w.plan.part(&eng, project).unwrap();
    let abouts: Vec<_> = part.links.iter().filter(|e| e.kind == crate::kinds::ABOUT).collect();
    assert_eq!(abouts.len(), 1);
    assert_eq!(abouts[0].role("about"), Some(thing));
    // Only a task of this plan can be about something.
    assert!(w.plan.link(&eng, project, crate::kinds::ABOUT, thing, first).is_err());
    w.plan.unlink(&eng, project, abouts[0]).unwrap();
    let part = w.plan.part(&eng, project).unwrap();
    assert!(!part.links.iter().any(|e| e.kind == crate::kinds::ABOUT));

    // A wire between two tasks is a dependency, through the task's rule:
    // a circle is refused, taking one away and drawing it again works.
    assert!(w.plan.link(&eng, project, crate::kinds::DEPENDS, second, first).is_err());
    let dep = part
        .links
        .iter()
        .find(|e| e.kind == crate::kinds::DEPENDS)
        .unwrap()
        .clone();
    let (before, after) = (dep.role("before").unwrap(), dep.role("after").unwrap());
    w.plan.unlink(&eng, project, &dep).unwrap();
    let now = w.plan.plan(&eng, project).unwrap();
    assert!(!now.tasks.iter().find(|t| t.id == after).unwrap().depends_on.contains(&before));
    w.plan.link(&eng, project, crate::kinds::DEPENDS, before, after).unwrap();
    let now = w.plan.plan(&eng, project).unwrap();
    assert!(now.tasks.iter().find(|t| t.id == after).unwrap().depends_on.contains(&before));
    let _ = second;
}

#[test]
fn time_is_typed_in_corrected_and_its_history_kept() {
    use ses_ports::{CorrectTime, LogTime, StartTimer, StopTimer, TimeSource, WorkTag};
    let w = world();
    let (eng, drafter, _, plan) = wood_job(&w);
    let card = find(&plan, "Lateral design: shear walls, holdowns, diaphragms").clone();
    let step = card.checklist[0].clone();

    // A timer left running is saved, then corrected by hand.
    w.project
        .start_timer(
            &eng,
            StartTimer {
                task: card.id,
                tag: WorkTag {
                    item: step.key.clone(),
                    item_label: step.text.clone(),
                    rate_class: "Engineering".into(),
                },
                billable: true,
                note: String::new(),
                offset_minutes: 0,
                block_minutes: None,
            },
        )
        .unwrap();
    w.project
        .stop_timer(
            &eng,
            StopTimer {
                minutes: Some(95),
                ..Default::default()
            },
        )
        .unwrap();
    let plan = w.plan.plan(&eng, plan.project.id).unwrap();
    let c = plan.task(card.id).unwrap();
    assert_eq!(c.time.log.len(), 1);
    let saved = c.time.log[0].clone();
    assert_eq!(
        (saved.minutes, saved.source, saved.changes, saved.open),
        (95, TimeSource::Timer, 0, true)
    );

    let plan = w
        .plan
        .correct_time(
            &eng,
            saved.entry,
            CorrectTime {
                minutes: Some(60),
                why: "Left it running over lunch".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let c = plan.task(card.id).unwrap();
    assert_eq!(c.time.minutes, 60, "the totals follow the correction");
    let fixed = &c.time.log[0];
    assert_eq!(fixed.entry, saved.entry, "the same entry, not a new one");
    assert_eq!(
        (fixed.minutes, fixed.source, fixed.changes),
        (60, TimeSource::Corrected, 1)
    );

    // The graph's history of the entry holds every figure, oldest first.
    let history = w.plan.time_history(&eng, saved.entry).unwrap();
    assert_eq!(
        history.iter().map(|r| r.minutes).collect::<Vec<_>>(),
        [95, 60]
    );
    assert_eq!(history[0].source, TimeSource::Timer);
    assert_eq!(history[1].why, "Left it running over lunch");

    // Someone else's time is not theirs to change.
    assert!(matches!(
        w.plan.correct_time(
            &drafter,
            saved.entry,
            CorrectTime {
                minutes: Some(5),
                ..Default::default()
            }
        ),
        Err(SesError::Forbidden(_))
    ));
    // Nonsense is refused.
    assert!(
        w.plan
            .correct_time(
                &eng,
                saved.entry,
                CorrectTime {
                    minutes: Some(0),
                    ..Default::default()
                }
            )
            .is_err()
    );

    // Time typed in by hand on the card as a whole.
    let plan = w
        .plan
        .log_time(
            &eng,
            card.id,
            LogTime {
                date: "2026-12-01".into(),
                minutes: 45,
                billable: true,
                ..Default::default()
            },
        )
        .unwrap();
    let c = plan.task(card.id).unwrap();
    assert_eq!(c.time.minutes, 105);
    let typed = c.time.log.iter().find(|e| e.minutes == 45).unwrap().clone();
    assert_eq!(typed.source, TimeSource::Typed);
    assert_eq!(c.time.step("").map(|s| s.minutes), Some(45));

    // ... moved onto a step, then removed.
    let plan = w
        .plan
        .correct_time(
            &eng,
            typed.entry,
            CorrectTime {
                tag: Some(WorkTag {
                    item: step.key.clone(),
                    item_label: step.text.clone(),
                    rate_class: "Engineering".into(),
                }),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        plan.task(card.id)
            .unwrap()
            .time
            .step(&step.key)
            .map(|s| s.minutes),
        Some(105)
    );
    let plan = w.plan.remove_time(&eng, typed.entry).unwrap();
    assert_eq!(plan.task(card.id).unwrap().time.minutes, 60);
}

#[test]
fn untouched_starters_follow_the_shipped_version_and_edited_ones_stay() {
    use super::service::TemplateRec;
    use super::store::{self, Persist};
    let w = world();
    let eng = person(&w, "Erin", &[Role::Engineer]);
    // Make two stored starters look like an older release: the old
    // department name and an old task, saved by the app and never touched.
    let mut ids = Vec::new();
    for key in ["residential-wood", "lift-plan"] {
        let id = starter(&w, &eng, key).id;
        let mut rec = TemplateRec::read(w.graph.as_ref(), id).unwrap().unwrap();
        for t in rec.body.tasks.iter_mut() {
            if t.department == "Construction Support" {
                t.department = "Construction Management".into();
            }
        }
        rec.body.tasks[0].name = "An older wording".into();
        w.graph
            .apply(store::template_ops(id, &rec).unwrap())
            .unwrap();
        ids.push(id);
    }
    // Someone edits the lift plan starter: from then on it is theirs.
    let mut lift = starter(&w, &eng, "lift-plan");
    lift.body.description = "Our own lift plan".into();
    w.plan
        .update_template(&eng, ids[1], lift.body.clone())
        .unwrap();

    assert!(w.plan.seed_starters().unwrap() > 0);
    let wood = starter(&w, &eng, "residential-wood");
    assert_eq!(
        wood.body,
        crate::starters::residential_wood(),
        "untouched: brought up to date"
    );
    let lift = starter(&w, &eng, "lift-plan");
    assert_eq!(
        lift.body.description, "Our own lift plan",
        "edited: left alone"
    );
    assert_eq!(lift.body.tasks[0].name, "An older wording");
    // ... but its old department name reads as the new one.
    assert!(
        lift.body
            .tasks
            .iter()
            .any(|t| t.department == "Construction Support")
    );
    assert!(
        lift.body
            .tasks
            .iter()
            .all(|t| t.department != "Construction Management")
    );
    assert_eq!(w.plan.seed_starters().unwrap(), 0, "nothing left to do");
}

#[test]
fn a_stale_save_is_refused() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let project = plan.project.id;
    let old = |version| ExpectVersion { version: Some(version) };

    // Two people open one template; the second save does not win silently.
    let t = starter(&w, &eng, "bth");
    let mut mine = t.body.clone();
    mine.description = "mine".into();
    let saved = w.plan.update_template_at(&eng, t.id, mine.clone(), old(t.revision)).unwrap();
    assert!(saved.revision > t.revision);
    mine.description = "theirs".into();
    assert!(matches!(
        w.plan.update_template_at(&eng, t.id, mine, old(t.revision)),
        Err(SesError::Conflict(_))
    ));

    // The same for the plan's shape, and for a card's lists.
    let mut renamed = plan.phases.clone();
    renamed[0].name = "Kickoff".into();
    w.plan.set_phases_at(&eng, project, renamed, old(plan.revision)).unwrap();
    assert!(matches!(
        w.plan.set_phases_at(&eng, project, plan.phases.clone(), old(plan.revision)),
        Err(SesError::Conflict(_))
    ));
    assert!(matches!(
        w.plan.reschedule_at(&eng, project, "2027-02-01", old(plan.revision)),
        Err(SesError::Conflict(_))
    ));
    let card = plan.tasks.iter().find(|t| t.checklist.len() > 1).unwrap();
    let tick = |i: usize| {
        let mut list = card.checklist.clone();
        list[i].done = true;
        EditPlanTask { checklist: Some(list), ..Default::default() }
    };
    w.plan.edit_task_at(&eng, card.id, tick(0), old(card.revision)).unwrap();
    assert!(matches!(
        w.plan.edit_task_at(&eng, card.id, tick(1), old(card.revision)),
        Err(SesError::Conflict(_))
    ));
    let now = w.plan.plan(&eng, project).unwrap();
    assert!(now.task(card.id).unwrap().checklist[0].done);
}

#[test]
fn a_template_is_laid_out_in_one_commit_or_not_at_all() {
    let w = world();
    let eng = person(&w, "Erin", &[Role::Engineer]);
    let c = client(&w, &eng);
    let project = ses_ports::ProjectWork::create_project(w.project.as_ref(), &eng, basics(c, "HH1")).unwrap().id;
    let t = starter(&w, &eng, "residential-wood");
    // A lead who does not exist: nothing of the plan or its tasks is left.
    let nobody = NodeRef::new(spaces::PERSON.id, 77);
    let req = |person| ApplyTemplate {
        template: t.id,
        start: None,
        leads: vec![Lead { department: "Drafting".into(), person }],
    };
    assert!(w.plan.apply_template(&eng, project, req(nobody)).is_err());
    assert!(w.plan.plan(&eng, project).unwrap().tasks.is_empty());

    let before = w.graph.commits_after(None).unwrap().cursor;
    let drafter = person(&w, "Dana", &[Role::Drafter]);
    let plan = w.plan.apply_template(&eng, project, req(drafter.person)).unwrap();
    // The first commit that touches a new task already holds the plan, its
    // cards and the new team member.
    let mut cursor = before;
    loop {
        let c = w.graph.commits_after(Some(&cursor)).unwrap();
        if c.touched.iter().any(|n| n.space == spaces::TASK.id) {
            for t in &plan.tasks {
                assert!(c.touched.contains(&t.id));
            }
            assert!(c.touched.iter().any(|n| n.space == spaces::PLAN.id));
            assert!(c.touched.contains(&drafter.person));
            break;
        }
        assert_ne!(cursor, c.cursor, "no commit made the tasks");
        cursor = c.cursor;
    }
}

#[test]
fn a_deleted_item_leaves_a_lost_link_and_early_finishes_show() {
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let project = plan.project.id;
    let task = plan.tasks.iter().find(|t| !t.waiting_on.is_empty()).unwrap().id;
    w.graph.declare(&[spaces::SHEET_RULE]).unwrap();
    let thing = w.graph.alloc_node(spaces::SHEET_RULE).unwrap();
    w.graph.apply(vec![Op::Put { node: thing, payload: vec![1], tags: vec![] }]).unwrap();
    use ses_ports::describe::GraphSource;
    w.plan.link(&eng, project, crate::kinds::ABOUT, task, thing).unwrap();
    let linked = w.plan.plan(&eng, project).unwrap();
    assert_eq!(linked.task(task).unwrap().about[0].node, Some(thing));

    // Another suite deletes the record, and its links with it.
    let mut ops: Vec<Op> =
        w.graph.edges_at(&thing, None).unwrap().into_iter().map(|e| Op::Unlink(e.id)).collect();
    ops.push(Op::Delete { node: thing });
    w.graph.apply(ops).unwrap();
    let now = w.plan.plan(&eng, project).unwrap();
    let lost: Vec<_> = now.task(task).unwrap().lost_links().collect();
    assert_eq!(lost.len(), 1);
    let cleared = w.plan.unlink_about(&eng, task, &lost[0].key).unwrap();
    assert!(cleared.task(task).unwrap().about.is_empty());

    // Finishing a task that still waits is allowed, and said.
    let done = w
        .plan
        .edit_task(&eng, task, EditPlanTask { stage: Some(Stage::Done), ..Default::default() })
        .unwrap();
    assert!(done.task(task).unwrap().done_early().unwrap().contains("before it still open"));
}

#[test]
fn the_next_card_is_one_that_can_be_worked_on() {
    use crate::next;
    let w = world();
    let (eng, _, _, plan) = wood_job(&w);
    let mut mine = w.plan.my_work(&eng).unwrap();
    // Everything this engineer has waits on the job being opened.
    assert!(mine.iter().all(|m| !next::can_start(&m.task)));
    assert_eq!(next::pick(&mine), None);
    let first = mine[0].clone();
    // What is logged on a step comes with My work: the stretch depends on it.
    let step = first.task.checklist[0].clone();
    w.plan
        .log_time(
            &eng,
            first.task.id,
            ses_ports::LogTime {
                date: "2026-12-01".into(),
                minutes: 30,
                billable: true,
                note: String::new(),
                tag: ses_ports::WorkTag { item: step.key.clone(), ..Default::default() },
            },
        )
        .unwrap();
    let again = w.plan.my_work(&eng).unwrap();
    let seen = again.iter().find(|m| m.task.id == first.task.id).unwrap();
    assert_eq!(next::facts(&seen.task, &step.key).logged_minutes, 30);

    // Its timer is for the first step not ticked, at that step's rate, and a
    // step's estimate is its share of the card's.
    let mut card = find(&plan, "Lateral design: shear walls, holdowns, diaphragms").clone();
    card.checklist[0].done = true;
    card.checklist[1].rate_class = "Drafting".into();
    let tag = next::tag(&card);
    assert_eq!(tag.item, card.checklist[1].key);
    assert_eq!(tag.rate_class, "Drafting");
    let f = next::facts(&card, &tag.item);
    assert_eq!(f.estimate_minutes, card.hours * 60 / card.checklist.len() as u32);
    for s in &mut card.checklist {
        s.done = true;
    }
    assert!(next::tag(&card).item.is_empty());

    // Begun work comes before untouched work; late work before both; work
    // that waits is never offered.
    let mut open = first;
    open.task.waiting_on.clear();
    open.task.flow.held_by.clear();
    open.task.late = false;
    open.task.time.minutes = 0;
    open.task.stage = Stage::Todo;
    let (mut begun, mut late, mut waits) = (open.clone(), open.clone(), open.clone());
    begun.task.time.minutes = 20;
    late.task.late = true;
    waits.task.late = true;
    waits.task.waiting_on = vec![open.task.id];
    mine = vec![waits.clone(), open.clone(), begun.clone()];
    assert_eq!(next::pick(&mine), Some(&begun));
    mine.push(late.clone());
    assert_eq!(next::pick(&mine), Some(&late));
    assert_eq!(next::pick(&[waits]), None);
}
