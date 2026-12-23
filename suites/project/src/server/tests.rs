use std::sync::Arc;

use ses_graph::GraphDb;
use ses_ports::{
    BillableTime, Draw, Graph, NodeRef, Op, Principal, Role, SesError, SesResult, SuiteMeta, spaces,
};

use super::ProjectService;
use crate::ProjectSuite;
use crate::dto::*;

struct World {
    svc: ProjectService,
    graph: Arc<GraphDb>,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON]).unwrap();
    graph.declare(ProjectSuite.spaces()).unwrap();
    graph.declare(&[spaces::INVOICE_LINE]).unwrap();
    let svc = ProjectService::new(graph.clone());
    World {
        svc,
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

fn today() -> String {
    let d = time::OffsetDateTime::now_utc().date();
    format!("{:04}-{:02}-{:02}", d.year(), d.month() as u8, d.day())
}

fn start_project(w: &World, owner: &Principal) -> (ProjectDto, TaskDto) {
    let client = w
        .svc
        .create_client(
            owner,
            NewClient {
                name: "Acme".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let project = w
        .svc
        .create_project(
            owner,
            NewProject {
                code: "2027-001".into(),
                name: "Crane pad".into(),
                description: String::new(),
                client: client.id,
                site: ProjectSite::default(),
            },
        )
        .unwrap();
    let task = w
        .svc
        .create_task(
            owner,
            project.id,
            NewTask {
                name: "Calcs".into(),
                description: String::new(),
                assignee: None,
            },
        )
        .unwrap();
    (project, task)
}

fn entry(task: NodeRef, minutes: u32) -> NewTimeEntry {
    NewTimeEntry {
        task,
        date: today(),
        minutes,
        note: "work".into(),
        billable: true,
        tag: Default::default(),
    }
}

#[test]
fn creator_becomes_manager_and_drafters_cannot_start_projects() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let drafter = person(&w, "dft", &[Role::Drafter]);
    let (project, _) = start_project(&w, &eng);

    let detail = w.svc.project_detail(&eng, project.id).unwrap();
    assert!(detail.can_manage && detail.can_work);
    assert_eq!(detail.members.len(), 1);
    assert!(detail.members[0].manager);
    assert_eq!(detail.project.client_name, "Acme");

    let err = w
        .svc
        .create_project(
            &drafter,
            NewProject {
                code: "X".into(),
                name: "X".into(),
                description: String::new(),
                client: project.client,
                site: ProjectSite::default(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Forbidden(_)));

    let dup = w
        .svc
        .create_project(
            &eng,
            NewProject {
                code: "2027-001".into(),
                name: "Again".into(),
                description: String::new(),
                client: project.client,
                site: ProjectSite::default(),
            },
        )
        .unwrap_err();
    assert!(matches!(dup, SesError::Conflict(_)));
}

#[test]
fn visibility_follows_membership_except_for_billing_roles() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let other = person(&w, "other", &[Role::Drafter]);
    let billing = person(&w, "bill", &[Role::Billing]);
    let (project, _) = start_project(&w, &eng);

    assert_eq!(w.svc.list_projects(&eng).unwrap().len(), 1);
    assert!(w.svc.list_projects(&other).unwrap().is_empty());
    assert_eq!(w.svc.list_projects(&billing).unwrap().len(), 1);

    assert!(matches!(
        w.svc.project_detail(&other, project.id),
        Err(SesError::Forbidden(_))
    ));
    let detail = w.svc.project_detail(&billing, project.id).unwrap();
    assert!(!detail.can_manage && !detail.can_work);

    w.svc
        .add_member(
            &eng,
            project.id,
            NewMember {
                person: other.person,
                manager: false,
            },
        )
        .unwrap();
    assert_eq!(w.svc.list_projects(&other).unwrap().len(), 1);
    assert!(w.svc.project_detail(&other, project.id).unwrap().can_work);
    assert!(!w.svc.project_detail(&other, project.id).unwrap().can_manage);
}

#[test]
fn members_cannot_manage_and_the_last_manager_cannot_leave() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let dft = person(&w, "dft", &[Role::Drafter]);
    let (project, _) = start_project(&w, &eng);
    w.svc
        .add_member(
            &eng,
            project.id,
            NewMember {
                person: dft.person,
                manager: false,
            },
        )
        .unwrap();

    assert!(matches!(
        w.svc.add_member(
            &dft,
            project.id,
            NewMember {
                person: dft.person,
                manager: true
            }
        ),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc
            .set_project_status(&dft, project.id, ProjectStatus::Closed),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.remove_member(&eng, project.id, eng.person),
        Err(SesError::Conflict(_))
    ));
    assert!(matches!(
        w.svc.add_member(
            &eng,
            project.id,
            NewMember {
                person: eng.person,
                manager: false
            }
        ),
        Err(SesError::Conflict(_))
    ));

    w.svc
        .add_member(
            &eng,
            project.id,
            NewMember {
                person: dft.person,
                manager: true,
            },
        )
        .unwrap();
    let members = w.svc.remove_member(&dft, project.id, eng.person).unwrap();
    assert_eq!(members.len(), 1);
}

#[test]
fn tasks_assign_to_members_only() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let dft = person(&w, "dft", &[Role::Drafter]);
    let stranger = person(&w, "str", &[Role::Drafter]);
    let (project, task) = start_project(&w, &eng);
    w.svc
        .add_member(
            &eng,
            project.id,
            NewMember {
                person: dft.person,
                manager: false,
            },
        )
        .unwrap();

    let t = w.svc.assign_task(&dft, task.id, Some(dft.person)).unwrap();
    assert_eq!(t.assignee, Some(dft.person));
    assert!(matches!(
        w.svc.assign_task(&eng, task.id, Some(stranger.person)),
        Err(SesError::Invalid(_))
    ));
    let cleared = w.svc.assign_task(&eng, task.id, None).unwrap();
    assert_eq!(cleared.assignee, None);

    let done = w
        .svc
        .set_task_status(&eng, task.id, TaskStatus::Done)
        .unwrap();
    assert_eq!(done.status, TaskStatus::Done);
    let detail = w.svc.project_detail(&eng, project.id).unwrap();
    assert_eq!(detail.tasks[0].status, TaskStatus::Done);
}

#[test]
fn time_goes_draft_submitted_approved_and_locks_when_billed() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let dft = person(&w, "dft", &[Role::Drafter]);
    let (project, task) = start_project(&w, &eng);
    w.svc
        .add_member(
            &eng,
            project.id,
            NewMember {
                person: dft.person,
                manager: false,
            },
        )
        .unwrap();

    let e = w.svc.create_time(&dft, entry(task.id, 90)).unwrap();
    assert_eq!(e.status, TimeStatus::Draft);
    assert_eq!(e.project, project.id);

    // Draft time is not billable and cannot be approved.
    assert!(w.svc.approved_unbilled(project.id).unwrap().is_empty());
    assert!(matches!(
        w.svc.approve_time(&eng, e.id),
        Err(SesError::Conflict(_))
    ));

    // Only the owner edits; edits keep it a draft.
    assert!(matches!(
        w.svc.update_time(
            &eng,
            e.id,
            UpdateTimeEntry {
                date: today(),
                minutes: 30,
                note: String::new(),
                billable: true,
                rate_class: None,
                why: None,
            }
        ),
        Err(SesError::Forbidden(_))
    ));
    let edited = w
        .svc
        .update_time(
            &dft,
            e.id,
            UpdateTimeEntry {
                date: today(),
                minutes: 120,
                note: "more".into(),
                billable: true,
                rate_class: None,
                why: None,
            },
        )
        .unwrap();
    assert_eq!(edited.minutes, 120);

    let submitted = w.svc.submit_time(&dft, e.id).unwrap();
    assert_eq!(submitted.status, TimeStatus::Submitted);
    assert!(matches!(
        w.svc.update_time(
            &dft,
            e.id,
            UpdateTimeEntry {
                date: today(),
                minutes: 5,
                note: String::new(),
                billable: true,
                rate_class: None,
                why: None,
            }
        ),
        Err(SesError::Conflict(_))
    ));

    // Members cannot approve their own time; the manager can.
    assert!(matches!(
        w.svc.approve_time(&dft, e.id),
        Err(SesError::Forbidden(_))
    ));
    assert_eq!(w.svc.pending_approvals(&eng).unwrap().len(), 1);
    assert!(w.svc.pending_approvals(&dft).unwrap().is_empty());
    let approved = w.svc.approve_time(&eng, e.id).unwrap();
    assert_eq!(approved.status, TimeStatus::Approved);
    assert!(w.svc.pending_approvals(&eng).unwrap().is_empty());

    let billable = w.svc.approved_unbilled(project.id).unwrap();
    assert_eq!(billable.len(), 1);
    assert_eq!(billable[0].minutes, 120);
    assert_eq!(billable[0].person, dft.person);

    // Billing locks the entry.
    let line = NodeRef::new(spaces::INVOICE_LINE.id, 77);
    w.svc.mark_drawn(&[Draw { entry: e.id, line }]).unwrap();
    assert!(w.svc.approved_unbilled(project.id).unwrap().is_empty());
    assert!(w.svc.my_time(&dft).unwrap()[0].billed);
    assert!(matches!(
        w.svc.delete_time(&dft, e.id),
        Err(SesError::Conflict(_))
    ));
    assert!(matches!(
        w.svc.mark_drawn(&[Draw { entry: e.id, line }]),
        Err(SesError::Conflict(_))
    ));

    // Releasing returns it to the pool.
    w.svc.release(&[e.id]).unwrap();
    assert_eq!(w.svc.approved_unbilled(project.id).unwrap().len(), 1);
    w.svc.release(&[e.id]).unwrap();
}

#[test]
fn rejected_time_comes_back_for_edit_and_resubmit() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let (project, task) = start_project(&w, &eng);
    let e = w.svc.create_time(&eng, entry(task.id, 60)).unwrap();
    w.svc.submit_time(&eng, e.id).unwrap();

    assert!(matches!(
        w.svc.reject_time(&eng, e.id, "  "),
        Err(SesError::Invalid(_))
    ));
    let rejected = w.svc.reject_time(&eng, e.id, "wrong task").unwrap();
    assert_eq!(rejected.status, TimeStatus::Rejected);
    assert_eq!(rejected.reject_reason.as_deref(), Some("wrong task"));

    let again = w.svc.submit_time(&eng, e.id).unwrap();
    assert_eq!(again.status, TimeStatus::Submitted);
    assert_eq!(again.reject_reason, None);
    let _ = project;
}

#[test]
fn time_validation_and_all_or_nothing_billing() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let (project, task) = start_project(&w, &eng);

    for bad in [
        NewTimeEntry {
            date: "2027-13-40".into(),
            ..entry(task.id, 60)
        },
        NewTimeEntry {
            date: "2999-01-01".into(),
            ..entry(task.id, 60)
        },
        entry(task.id, 0),
        entry(task.id, 24 * 60 + 1),
    ] {
        assert!(matches!(
            w.svc.create_time(&eng, bad),
            Err(SesError::Invalid(_))
        ));
    }
    w.svc.create_time(&eng, entry(task.id, 20 * 60)).unwrap();
    assert!(matches!(
        w.svc.create_time(&eng, entry(task.id, 5 * 60)),
        Err(SesError::Invalid(_))
    ));

    // mark_drawn changes nothing if any entry in the batch is unavailable.
    let a = w
        .svc
        .create_time(
            &eng,
            NewTimeEntry {
                date: "2026-01-02".into(),
                ..entry(task.id, 60)
            },
        )
        .unwrap();
    let b = w
        .svc
        .create_time(
            &eng,
            NewTimeEntry {
                date: "2026-01-03".into(),
                ..entry(task.id, 60)
            },
        )
        .unwrap();
    for id in [a.id, b.id] {
        w.svc.submit_time(&eng, id).unwrap();
    }
    w.svc.approve_time(&eng, a.id).unwrap(); // b stays submitted
    let line = NodeRef::new(spaces::INVOICE_LINE.id, 5);
    let result = w
        .svc
        .mark_drawn(&[Draw { entry: a.id, line }, Draw { entry: b.id, line }]);
    assert!(result.is_err());
    let unbilled = w.svc.approved_unbilled(project.id).unwrap();
    assert_eq!(unbilled.len(), 1);
    assert_eq!(unbilled[0].entry, a.id);
}

#[test]
fn non_billable_time_never_reaches_invoicing() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let (project, task) = start_project(&w, &eng);
    let e = w
        .svc
        .create_time(
            &eng,
            NewTimeEntry {
                billable: false,
                tag: Default::default(),
                ..entry(task.id, 60)
            },
        )
        .unwrap();
    w.svc.submit_time(&eng, e.id).unwrap();
    w.svc.approve_time(&eng, e.id).unwrap();
    assert!(w.svc.approved_unbilled(project.id).unwrap().is_empty());
}

#[test]
fn project_time_shows_members_only_their_own() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let dft = person(&w, "dft", &[Role::Drafter]);
    let (project, task) = start_project(&w, &eng);
    w.svc
        .add_member(
            &eng,
            project.id,
            NewMember {
                person: dft.person,
                manager: false,
            },
        )
        .unwrap();
    w.svc.create_time(&eng, entry(task.id, 60)).unwrap();
    w.svc.create_time(&dft, entry(task.id, 30)).unwrap();

    assert_eq!(w.svc.project_time(&eng, project.id).unwrap().len(), 2);
    let own = w.svc.project_time(&dft, project.id).unwrap();
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].person, dft.person);
}

#[test]
fn closed_projects_take_no_new_tasks_or_time() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let (project, task) = start_project(&w, &eng);
    w.svc
        .set_project_status(&eng, project.id, ProjectStatus::Closed)
        .unwrap();
    assert!(matches!(
        w.svc.create_time(&eng, entry(task.id, 60)),
        Err(SesError::Conflict(_))
    ));
    assert!(matches!(
        w.svc.create_task(
            &eng,
            project.id,
            NewTask {
                name: "n".into(),
                description: String::new(),
                assignee: None
            }
        ),
        Err(SesError::Conflict(_))
    ));
    w.svc
        .set_project_status(&eng, project.id, ProjectStatus::Active)
        .unwrap();
    w.svc.create_time(&eng, entry(task.id, 60)).unwrap();
}

#[test]
fn activity_feed_records_what_colleagues_did() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let (project, task) = start_project(&w, &eng);
    let e = w.svc.create_time(&eng, entry(task.id, 60)).unwrap();
    w.svc.submit_time(&eng, e.id).unwrap();
    w.svc.approve_time(&eng, e.id).unwrap();

    let feed = w.svc.project_activity(&eng, project.id).unwrap();
    let text: Vec<&str> = feed.iter().map(|a| a.summary.as_str()).collect();
    assert!(text.iter().any(|t| t.starts_with("started project")));
    assert!(text.iter().any(|t| t.contains("added task")));
    assert!(text.iter().any(|t| t.contains("submitted 1h")));
    assert!(text.iter().any(|t| t.contains("approved 1h")));
    assert!(feed.windows(2).all(|w| w[0].at >= w[1].at), "newest first");

    let outsider = person(&w, "out", &[Role::Drafter]);
    assert!(matches!(
        w.svc.project_activity(&outsider, project.id),
        Err(SesError::Forbidden(_))
    ));
}

#[test]
fn deleting_a_draft_removes_its_edges() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let (_, task) = start_project(&w, &eng);
    let e = w.svc.create_time(&eng, entry(task.id, 60)).unwrap();
    assert_eq!(w.svc.my_time(&eng).unwrap().len(), 1);
    w.svc.delete_time(&eng, e.id).unwrap();
    assert!(w.svc.my_time(&eng).unwrap().is_empty());
    assert!(
        w.graph
            .edges_at(&task.id, Some(crate::kinds::TIME_LOGS))
            .unwrap()
            .is_empty()
    );
}

fn contact(name: &str, person: &str, email: &str) -> ContactFields {
    ContactFields {
        name: name.into(),
        contact_person: person.into(),
        email: email.into(),
        ..Default::default()
    }
}

#[test]
fn old_json_records_convert_to_cbor_with_their_references_as_edges() {
    // Records written before ADR 0036 are converted by `ses-server migrate`.
    let convs = super::converters();
    let conv = |space: u16| convs.iter().find(|c| c.space.id == space).unwrap().convert;
    // A contact from before contacts had more than a name, email and notes.
    let old = br#"{"name":"Old Client","email":"old@x.com","notes":"","created_at":1}"#;
    let out = conv(spaces::CLIENT.id)(NodeRef::new(spaces::CLIENT.id, 1), old).unwrap();
    let body: super::store::ClientBody = ses_ports::cbor::decode(&out.payload).unwrap();
    assert_eq!(body.info.name, "Old Client");
    assert_eq!(body.info.role, ContactRole::Client);
    assert!(out.payload.len() < old.len());
    // A time entry's approver and invoice line become edges.
    let p = NodeRef::new(spaces::PERSON.id, 5);
    let line = NodeRef::new(spaces::INVOICE_LINE.id, 6);
    let entry = NodeRef::new(spaces::TIME_ENTRY.id, 7);
    let json = format!(
        r#"{{"project":"4.1","task":"5.1","person":"{p}","date":"2027-01-02","minutes":30,"note":"","billable":true,"status":"approved","reject_reason":null,"drawn":"{line}","approved_by":"{p}","updated_at":3,"item":"","item_label":"","rate_class":"Engineering"}}"#
    );
    let out = conv(spaces::TIME_ENTRY.id)(entry, json.as_bytes()).unwrap();
    let kinds: Vec<&str> = out.links.iter().map(|l| l.kind.as_str()).collect();
    assert_eq!(kinds, vec!["time.drawn", "time.approved_by"]);
    let raw = String::from_utf8_lossy(&out.payload);
    assert!(!raw.contains("approved_by") && !raw.contains("rate_class"));
}

#[test]
fn contacts_are_edited_and_only_unused_ones_removed() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let drafter = person(&w, "dft", &[Role::Drafter]);
    let (project, _) = start_project(&w, &eng);

    let err = w
        .svc
        .create_client(&drafter, contact("Nope", "", ""))
        .unwrap_err();
    assert!(matches!(err, SesError::Forbidden(_)));

    // Two people at one builder are two contacts; the same person twice is not.
    let jim = w
        .svc
        .create_client(&eng, contact("Heritage Homes", "Jim", ""))
        .unwrap();
    w.svc
        .create_client(&eng, contact("Heritage Homes", "Sara", ""))
        .unwrap();
    let dup = w
        .svc
        .create_client(&eng, contact("heritage homes, llc", "jim", ""))
        .unwrap_err();
    assert!(matches!(dup, SesError::Conflict(_)));

    let mut changed = jim.info.clone();
    changed.phone = "8015551234".into();
    changed.code = "hhf".into();
    let jim = w.svc.update_client(&eng, jim.id, changed).unwrap();
    assert_eq!(jim.info.phone, "801-555-1234");
    assert_eq!(jim.info.code, "HHF");

    w.svc.delete_client(&eng, jim.id).unwrap();
    let used = w.svc.delete_client(&eng, project.client).unwrap_err();
    assert!(matches!(used, SesError::Conflict(_)));
    let acme = w.svc.get_client(&eng, project.client).unwrap();
    assert_eq!(acme.projects, 1);
}

#[test]
fn import_previews_then_saves_and_handles_duplicates() {
    let w = world();
    let acct = person(&w, "acct", &[Role::Accountant]);
    w.svc
        .create_client(
            &acct,
            contact("Wagstaff Crane Service", "", "ops@wagstaff.test"),
        )
        .unwrap();

    let rows = vec![
        // Matches the existing contact by email; has a phone to add.
        ContactFields {
            phone: "801-555-0000".into(),
            ..contact("Wagstaff Crane", "", "OPS@wagstaff.test")
        },
        // New, with its email and address in each other's columns.
        ContactFields {
            address: "jamesc@jzw-a.com".into(),
            ..contact("JZW Architects", "James", "135 E Center Street")
        },
        // The same builder listed twice in the file.
        contact("DWF Construction", "Dan", ""),
        ContactFields {
            city: "Garden City".into(),
            ..contact("DWF Construction", "Dan", "")
        },
        // No name at all.
        contact("", "", "x@y.test"),
    ];

    let preview = w
        .svc
        .import_clients(
            &acct,
            ImportContacts {
                rows: rows.clone(),
                on_duplicate: DuplicatePolicy::Merge,
                keep_separate: Vec::new(),
                dry_run: true,
            },
        )
        .unwrap();
    assert_eq!(preview.created, 2);
    assert_eq!(preview.updated, 1);
    assert_eq!(preview.invalid, 1);
    assert_eq!(preview.rows[0].reason, Some(MatchReason::SameEmail));
    assert_eq!(preview.rows[1].contact.email, "jamesc@jzw-a.com");
    assert_eq!(preview.rows[1].contact.address, "135 E Center Street");
    assert_eq!(preview.rows[4].outcome, RowOutcome::Invalid);
    // Nothing saved by a dry run.
    assert_eq!(w.svc.list_clients(&acct).unwrap().len(), 1);

    let done = w
        .svc
        .import_clients(
            &acct,
            ImportContacts {
                rows: rows.clone(),
                on_duplicate: DuplicatePolicy::Merge,
                keep_separate: Vec::new(),
                dry_run: false,
            },
        )
        .unwrap();
    assert_eq!((done.created, done.updated), (2, 1));
    let list = w.svc.list_clients(&acct).unwrap();
    assert_eq!(list.len(), 3);
    let wag = list
        .iter()
        .find(|c| c.info.name == "Wagstaff Crane Service")
        .unwrap();
    assert_eq!(wag.info.phone, "801-555-0000");
    let dwf = list
        .iter()
        .find(|c| c.info.name == "DWF Construction")
        .unwrap();
    assert_eq!(dwf.info.city, "Garden City");
    assert_eq!(done.rows[3].matched_row, Some(2));

    // Importing the same file again with "skip" adds nothing.
    let again = w
        .svc
        .import_clients(
            &acct,
            ImportContacts {
                rows: rows.clone(),
                on_duplicate: DuplicatePolicy::Skip,
                keep_separate: Vec::new(),
                dry_run: false,
            },
        )
        .unwrap();
    assert_eq!(again.created, 0);
    assert_eq!(again.skipped, 4);
    assert_eq!(w.svc.list_clients(&acct).unwrap().len(), 3);

    // The person can say one matching row is really a different contact.
    let split = w
        .svc
        .import_clients(
            &acct,
            ImportContacts {
                rows,
                on_duplicate: DuplicatePolicy::Skip,
                keep_separate: vec![0],
                dry_run: true,
            },
        )
        .unwrap();
    assert_eq!(split.created, 1);
    assert_eq!(split.rows[0].outcome, RowOutcome::Created);
}

#[test]
fn next_project_code_counts_every_project() {
    let w = world();
    let eng = person(&w, "eng", &[Role::Engineer]);
    let client = w
        .svc
        .create_client(&eng, contact("Wagstaff Crane Service", "", ""))
        .unwrap();
    assert_eq!(w.svc.next_project_code(&eng, "wcs").unwrap().code, "WCS101");
    for code in ["WCS249", "WCS250"] {
        w.svc
            .create_project(
                &eng,
                NewProject {
                    code: code.into(),
                    name: "Lift plan".into(),
                    description: String::new(),
                    client: client.id,
                    site: ProjectSite {
                        category: "lift plan".into(),
                        city: "Mortensen".into(),
                        state: "UT".into(),
                        ..Default::default()
                    },
                },
            )
            .unwrap();
    }
    assert_eq!(w.svc.next_project_code(&eng, "WCS").unwrap().code, "WCS251");
    // The contact had no client code; numbering its project gave it one.
    assert_eq!(w.svc.get_client(&eng, client.id).unwrap().info.code, "WCS");
    let other = person(&w, "eng2", &[Role::Engineer]);
    // Someone who is on none of those projects still gets the next free code.
    assert_eq!(
        w.svc.next_project_code(&other, "WCS").unwrap().code,
        "WCS251"
    );
    // An admin lists every project without relying on membership edges.
    let admin = person(&w, "adm", &[Role::Admin]);
    let projects = w.svc.list_projects(&admin).unwrap();
    assert_eq!(projects[0].site.one_line(), "Mortensen, UT");
}

#[test]
fn a_timer_switches_pauses_and_saves_tagged_time() {
    use ses_ports::{EditTimer, StartTimer, StopTimer, WorkTag};
    let w = world();
    let boss = person(&w, "boss", &[Role::Engineer]);
    let (project, task) = start_project(&w, &boss);
    let other = w
        .svc
        .create_task(
            &boss,
            project.id,
            NewTask {
                name: "Drawings".into(),
                description: String::new(),
                assignee: None,
            },
        )
        .unwrap();
    let start = |task: NodeRef, item: &str| StartTimer {
        task,
        tag: WorkTag {
            item: item.into(),
            item_label: format!("step {item}"),
            rate_class: "Engineering".into(),
        },
        billable: true,
        note: String::new(),
        offset_minutes: -420,
                block_minutes: None,
    };

    assert!(w.svc.my_timer(&boss).unwrap().is_none());
    let first = w.svc.start_timer(&boss, start(task.id, "a")).unwrap();
    assert!(first.timer.as_ref().unwrap().running);
    // A task with a timer on it cannot be deleted.
    assert!(matches!(
        remove_task(&w, &boss, task.id),
        Err(SesError::Conflict(_))
    ));

    // Starting another switches: the first goes away (too short to save).
    let second = w.svc.start_timer(&boss, start(other.id, "")).unwrap();
    assert!(second.saved.is_empty());
    let mine = w.svc.my_timer(&boss).unwrap().unwrap();
    assert_eq!(mine.task, other.id);
    assert_eq!(mine.task_name, "Drawings");

    let paused = w.svc.pause_timer(&boss).unwrap().timer.unwrap();
    assert!(!paused.running);
    let resumed = w.svc.resume_timer(&boss).unwrap().timer.unwrap();
    assert!(resumed.running);
    assert_eq!(resumed.segments.len(), 2);

    // Change the rate while it runs, then stop with the real time.
    w.svc
        .edit_timer(
            &boss,
            EditTimer {
                tag: Some(WorkTag {
                    item: "b".into(),
                    item_label: "Check shear walls".into(),
                    rate_class: "Drafting".into(),
                }),
                billable: Some(false),
                note: None,
                block_minutes: None,
            },
        )
        .unwrap();
    let done = w
        .svc
        .stop_timer(
            &boss,
            StopTimer {
                offset_minutes: -420,
                minutes: Some(45),
                note: Some("checked".into()),
            },
        )
        .unwrap();
    assert!(done.timer.is_none());
    assert_eq!(done.saved.len(), 1);
    assert_eq!(done.saved[0].minutes, 45);
    let mine = w.svc.my_time(&boss).unwrap();
    let e = mine.iter().find(|e| e.id == done.saved[0].entry).unwrap();
    assert_eq!(e.status, TimeStatus::Draft);
    assert!(!e.billable);
    assert_eq!(e.note, "checked");
    assert_eq!(e.tag.item_label, "Check shear walls");
    assert_eq!(e.tag.rate_class, "Drafting");
    assert!(w.svc.my_timer(&boss).unwrap().is_none());

    // A whole day plus is refused, and the timer survives to be corrected.
    w.svc.start_timer(&boss, start(task.id, "")).unwrap();
    assert!(matches!(
        w.svc.stop_timer(
            &boss,
            StopTimer {
                offset_minutes: 0,
                minutes: Some(25 * 60),
                note: None,
            }
        ),
        Err(SesError::Invalid(_))
    ));
    assert!(w.svc.my_timer(&boss).unwrap().is_some());
    w.svc.discard_timer(&boss).unwrap();
    assert!(w.svc.my_timer(&boss).unwrap().is_none());
    // With the timer gone (and no time on it) the task can go.
    remove_task(&w, &boss, task.id).unwrap();
}

#[test]
fn contact_saves_are_versioned_and_announced() {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON]).unwrap();
    graph.declare(ProjectSuite.spaces()).unwrap();
    graph.declare(&[spaces::INVOICE_LINE]).unwrap();
    let svc = ProjectService::new(graph.clone());
    let w = World { svc, graph, _dir: dir };
    let eng = person(&w, "eng", &[Role::Engineer]);
    let other = person(&w, "oth", &[Role::Engineer]);
    // Open screens hear of a contact save from the ledger (ADR 0120).
    let docs = ses_ports::Documents::default();
    crate::server::register_documents(&docs);
    let heard_since = |cursor: &str| {
        let commits = w.graph.commits_after(Some(cursor)).unwrap();
        assert!(!commits.reset);
        docs.changes_of(w.graph.as_ref(), &commits.touched, commits.at_ms)
            .into_iter()
            .map(|c| (c.key, c.revision))
            .collect::<Vec<_>>()
    };

    let jim = w.svc.create_client(&eng, contact("Heritage Homes", "Jim", "")).unwrap();
    assert_eq!(jim.version, 1);
    let at = |v: u64| ses_ports::ExpectVersion { version: Some(v) };

    // Two people open version 1; the first save wins ...
    let mut mine = jim.info.clone();
    mine.phone = "8015551234".into();
    let before = w.graph.commits_after(None).unwrap().cursor;
    let saved = w.svc.update_client_at(&eng, jim.id, mine, at(1)).unwrap();
    assert_eq!(saved.version, 2);
    assert_eq!(heard_since(&before), vec![(crate::keys::contact(jim.id), 2)]);
    let after_first = w.graph.commits_after(None).unwrap().cursor;

    // ... and the second, still at version 1, is refused and changes nothing.
    let mut theirs = jim.info.clone();
    theirs.city = "Ogden".into();
    let err = w.svc.update_client_at(&other, jim.id, theirs.clone(), at(1)).unwrap_err();
    assert!(matches!(err, SesError::Conflict(_)));
    let now = w.svc.get_client(&other, jim.id).unwrap();
    assert_eq!((now.version, now.info.city.as_str()), (2, ""));

    // Reloaded at version 2, it goes through.
    theirs.phone = now.info.phone.clone();
    let after = w.svc.update_client_at(&other, jim.id, theirs, at(2)).unwrap();
    assert_eq!((after.version, after.info.city.as_str()), (3, "Ogden"));
    // The refused save committed nothing, so only the third save is heard.
    assert_eq!(heard_since(&after_first), vec![(crate::keys::contact(jim.id), 3)]);
}

/// Remove a task the way the planning suite does.
fn remove_task(w: &World, p: &Principal, task: NodeRef) -> SesResult<()> {
    use ses_ports::{ProjectWork, TaskChange};
    let project = ProjectWork::task(&w.svc, task)?.project;
    let done = w.svc.prepare(p, project, vec![TaskChange::Remove(task)])?;
    w.graph.apply(done.ops)?;
    Ok(())
}

/// Rewrite the running timer's instants: `(start, end)` in minutes before now.
fn rewind(w: &World, who: &Principal, runs: &[(i64, Option<i64>)]) {
    use super::store::{Stored, TimerRec};
    let id = w.svc.my_timer(who).unwrap().unwrap().id;
    let mut rec = TimerRec::read(w.svc.graph.as_ref(), id).unwrap().unwrap();
    let now = ses_ports::now_ms();
    rec.segments = runs
        .iter()
        .map(|(a, b)| ses_ports::Segment {
            start: now - a * 60_000,
            end: b.map(|b| now - b * 60_000),
        })
        .collect();
    w.svc.graph.apply(vec![rec.body_op(id).unwrap()]).unwrap();
}

/// An offset that puts now in the middle of the day, so no test here runs
/// across midnight.
fn midday() -> i32 {
    let minute = (ses_ports::now_ms() / 60_000 % 1440) as i32;
    12 * 60 - minute
}

#[test]
fn short_breaks_are_billed_and_blocks_begin_again() {
    use ses_ports::{EditTimer, StartTimer, StopTimer, WorkTag};
    let w = world();
    let boss = person(&w, "boss", &[Role::Engineer]);
    let (project, task) = start_project(&w, &boss);
    let start = |task: NodeRef| StartTimer {
        task,
        tag: WorkTag::default(),
        billable: true,
        note: String::new(),
        offset_minutes: midday(),
        block_minutes: Some(25),
    };
    let stop = StopTimer { offset_minutes: midday(), ..Default::default() };

    // 25 minutes, 5 off, 10 more: the break is on the clock and the entry
    // says so.
    let t = w.svc.start_timer(&boss, start(task.id)).unwrap().timer.unwrap();
    assert_eq!(t.block.unwrap().minutes, 25);
    rewind(&w, &boss, &[(40, Some(15)), (10, None)]);
    let t = w.svc.my_timer(&boss).unwrap().unwrap();
    assert_eq!((t.elapsed_ms / 60_000, t.break_ms / 60_000), (40, 5));
    assert_eq!(t.break_left_ms / 60_000, 10);
    let done = w.svc.stop_timer(&boss, stop.clone()).unwrap();
    assert_eq!(done.saved[0].minutes, 40);
    let mine = w.svc.my_time(&boss).unwrap();
    assert_eq!((mine[0].minutes, mine[0].breaks), (40, 5));

    // The day remembers: 10 of the 15 minutes are left, so 12 off bills 10.
    // The break the timer is stopped on is not billed.
    w.svc.start_timer(&boss, start(task.id)).unwrap();
    rewind(&w, &boss, &[(60, Some(40)), (28, Some(8))]);
    let t = w.svc.my_timer(&boss).unwrap().unwrap();
    assert_eq!((t.elapsed_ms / 60_000, t.break_ms / 60_000), (50, 10));
    assert!(!t.break_is_paid(0));
    // Coming back begins the finished block again.
    let t = w.svc.resume_timer(&boss).unwrap().timer.unwrap();
    assert_eq!(t.block_left(0).unwrap() / 60_000, 25);
    w.svc.pause_timer(&boss).unwrap();
    let done = w.svc.stop_timer(&boss, stop.clone()).unwrap();
    assert_eq!(done.saved[0].minutes, 50);

    // Lunch is not a break, and a block can be dropped.
    w.svc.start_timer(&boss, start(task.id)).unwrap();
    rewind(&w, &boss, &[(90, Some(60)), (30, None)]);
    let t = w.svc
        .edit_timer(&boss, EditTimer { block_minutes: Some(0), ..Default::default() })
        .unwrap()
        .timer
        .unwrap();
    assert_eq!((t.elapsed_ms / 60_000, t.break_ms, t.block), (60, 0, None));
    w.svc.discard_timer(&boss).unwrap();

    // From a break straight to another task: the first task keeps its break.
    let eng = person(&w, "eng", &[Role::Admin]);
    let other = w
        .svc
        .create_task(
            &boss,
            project.id,
            NewTask { name: "Drawings".into(), description: String::new(), assignee: None },
        )
        .unwrap();
    w.svc.start_timer(&eng, start(task.id)).unwrap();
    rewind(&w, &eng, &[(30, Some(5))]);
    let next = w.svc.start_timer(&eng, start(other.id)).unwrap();
    assert_eq!(next.saved[0].minutes, 30);
    assert_eq!(next.timer.unwrap().task, other.id);
    w.svc.discard_timer(&eng).unwrap();

    // Work that is not billed has no billed breaks.
    w.svc
        .start_timer(&eng, StartTimer { billable: false, ..start(task.id) })
        .unwrap();
    rewind(&w, &eng, &[(30, Some(20)), (15, None)]);
    assert_eq!(w.svc.my_timer(&eng).unwrap().unwrap().elapsed_ms / 60_000, 25);
}
