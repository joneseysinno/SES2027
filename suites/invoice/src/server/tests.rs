//! The invoice suite is tested against fakes for every port, so these tests
//! also prove it needs nothing from the project crate.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rust_decimal_macros::dec;
use ses_graph::GraphDb;
use ses_ports::{
    ActivityLog, BillableLine, BillableTime, Draw, Edge, EdgeId, Graph, GraphResult, Guard,
    NodeRef, Op, PersonDirectory, Principal, ProjectInfo, ProjectLookup, Role, SesError, SesResult,
    SpaceDecl, SuiteMeta, spaces,
};

use super::{Company, InvoiceService};
use crate::InvoiceSuite;
use crate::dto::*;

// ---- fakes -------------------------------------------------------------

#[derive(Default)]
struct FakeTime {
    entries: Mutex<Vec<(BillableLine, Option<NodeRef>)>>,
    fail_mark: AtomicBool,
    releases: Mutex<Vec<NodeRef>>,
}

impl BillableTime for FakeTime {
    fn approved_unbilled(&self, project: NodeRef) -> SesResult<Vec<BillableLine>> {
        Ok(self
            .entries
            .lock()
            .unwrap()
            .iter()
            .filter(|(l, drawn)| l.project == project && drawn.is_none())
            .map(|(l, _)| l.clone())
            .collect())
    }

    fn mark_drawn(&self, draws: &[Draw]) -> SesResult<()> {
        if self.fail_mark.load(Ordering::SeqCst) {
            return Err(SesError::Conflict(
                "An entry was changed while you were invoicing.".into(),
            ));
        }
        let mut entries = self.entries.lock().unwrap();
        for d in draws {
            let free = entries
                .iter()
                .any(|(l, drawn)| l.entry == d.entry && drawn.is_none());
            if !free {
                return Err(SesError::Conflict("entry not free".into()));
            }
        }
        for d in draws {
            for (l, drawn) in entries.iter_mut() {
                if l.entry == d.entry {
                    *drawn = Some(d.line);
                }
            }
        }
        Ok(())
    }

    fn release(&self, release: &[NodeRef]) -> SesResult<()> {
        let mut entries = self.entries.lock().unwrap();
        for (l, drawn) in entries.iter_mut() {
            if release.contains(&l.entry) {
                *drawn = None;
            }
        }
        self.releases.lock().unwrap().extend_from_slice(release);
        Ok(())
    }
}

struct FakeProjects(HashMap<NodeRef, ProjectInfo>);

impl ProjectLookup for FakeProjects {
    fn project_info(&self, project: NodeRef) -> SesResult<ProjectInfo> {
        self.0
            .get(&project)
            .cloned()
            .ok_or_else(|| SesError::NotFound("project".into()))
    }
}

struct FakePeople;

impl PersonDirectory for FakePeople {
    fn display_name(&self, _: &NodeRef) -> Option<String> {
        Some("Pat Engineer".into())
    }
}

#[derive(Default)]
struct Feed(Mutex<Vec<String>>);

impl ActivityLog for Feed {
    fn record(&self, _: NodeRef, _: NodeRef, summary: &str) -> SesResult<()> {
        self.0.lock().unwrap().push(summary.to_string());
        Ok(())
    }
}

/// A graph that can be told to fail writes, to test compensation.
struct FlakyGraph {
    inner: Arc<GraphDb>,
    fail_apply: AtomicBool,
}

impl Graph for FlakyGraph {
    fn declare(&self, s: &[SpaceDecl]) -> GraphResult<()> {
        self.inner.declare(s)
    }
    fn alloc_node(&self, s: SpaceDecl) -> GraphResult<NodeRef> {
        self.inner.alloc_node(s)
    }
    fn get(&self, n: &NodeRef) -> GraphResult<Option<Vec<u8>>> {
        self.inner.get(n)
    }
    fn version(&self, n: &NodeRef) -> GraphResult<u64> {
        self.inner.version(n)
    }
    fn list(&self, s: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.inner.list(s)
    }
    fn find_tag(&self, s: SpaceDecl, tag: ses_ports::Tag) -> GraphResult<Vec<NodeRef>> {
        self.inner.find_tag(s, tag)
    }
    fn edges_at(&self, n: &NodeRef, k: Option<&str>) -> GraphResult<Vec<Edge>> {
        self.inner.edges_at(n, k)
    }
    fn edge(&self, id: EdgeId) -> GraphResult<Option<Edge>> {
        self.inner.edge(id)
    }
    fn apply(&self, ops: Vec<Op>) -> GraphResult<Vec<EdgeId>> {
        if self.fail_apply.load(Ordering::SeqCst) {
            return Err(ses_ports::GraphError::Storage("disk on fire".into()));
        }
        self.inner.apply(ops)
    }
    fn command(&self) -> Box<dyn Guard + '_> {
        self.inner.command()
    }
    fn pinned(&self) -> GraphResult<Box<dyn Graph + '_>> {
        self.inner.pinned()
    }
    fn higraph(
        &self,
        spec: &ses_ports::lens::HigraphSpec,
    ) -> GraphResult<ses_ports::lens::HigraphView> {
        self.inner.higraph(spec)
    }
}

// ---- world -------------------------------------------------------------

struct World {
    svc: InvoiceService,
    time: Arc<FakeTime>,
    feed: Arc<Feed>,
    graph: Arc<FlakyGraph>,
    project: NodeRef,
    other_project: NodeRef,
    _dir: tempfile::TempDir,
}

fn info(project: NodeRef, code: &str) -> ProjectInfo {
    ProjectInfo {
        project,
        code: code.into(),
        name: format!("Project {code}"),
        client_name: "Acme Steel".into(),
        client_email: "ap@acme.test".into(),
        closed: false,
    }
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(GraphDb::open(dir.path()).unwrap());
    db.declare(&[spaces::PERSON, spaces::PROJECT, spaces::TIME_ENTRY])
        .unwrap();
    db.declare(InvoiceSuite.spaces()).unwrap();
    let graph = Arc::new(FlakyGraph {
        inner: db.clone(),
        fail_apply: AtomicBool::new(false),
    });

    let project = db.alloc_node(spaces::PROJECT).unwrap();
    let other_project = db.alloc_node(spaces::PROJECT).unwrap();
    let projects = FakeProjects(HashMap::from([
        (project, info(project, "2027-001")),
        (other_project, info(other_project, "2027-002")),
    ]));
    let time = Arc::new(FakeTime::default());
    let feed = Arc::new(Feed::default());
    let svc = InvoiceService::new(
        graph.clone(),
        time.clone(),
        Arc::new(projects),
        Arc::new(FakePeople),
        feed.clone(),
        Company::default(),
    );
    World {
        svc,
        time,
        feed,
        graph,
        project,
        other_project,
        _dir: dir,
    }
}

fn who(w: &World, roles: &[Role]) -> Principal {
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

fn add_entry(w: &World, project: NodeRef, date: &str, minutes: u32) -> NodeRef {
    let entry = NodeRef::new(
        spaces::TIME_ENTRY.id,
        1000 + w.time.entries.lock().unwrap().len() as u128,
    );
    w.time.entries.lock().unwrap().push((
        BillableLine {
            entry,
            person: NodeRef::new(spaces::PERSON.id, 1),
            task: NodeRef::new(spaces::TASK.id, 1),
            project,
            date: date.into(),
            minutes,
            note: format!("work on {date}"),
            rate_class: String::new(),
            item_label: String::new(),
        },
        None,
    ));
    entry
}

fn new_invoice(project: NodeRef) -> NewInvoice {
    NewInvoice {
        project,
        through: None,
        notes: String::new(),
    }
}

fn rate(w: &World, billing: &Principal, project: NodeRef, dollars: rust_decimal::Decimal) {
    w.svc
        .set_rate(
            billing,
            project,
            SetRate {
                hourly_rate: dollars,
                ..Default::default()
            },
        )
        .unwrap();
}

fn pay(amount: rust_decimal::Decimal) -> NewPayment {
    let d = time::OffsetDateTime::now_utc().date();
    let date = format!("{:04}-{:02}-{:02}", d.year(), d.month() as u8, d.day());
    NewPayment {
        amount,
        date,
        method: "check".into(),
        reference: "1042".into(),
    }
}

fn issue_on(date: &str) -> IssueInvoice {
    IssueInvoice {
        issue_date: Some(date.into()),
        terms_days: None,
    }
}

// ---- rates -------------------------------------------------------------

#[test]
fn rates_are_set_by_billing_validated_and_the_latest_wins() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    let accountant = who(&w, &[Role::Accountant]);
    let drafter = who(&w, &[Role::Drafter]);

    assert!(matches!(
        w.svc.set_rate(
            &accountant,
            w.project,
            SetRate {
                hourly_rate: dec!(100),
                ..Default::default()
            }
        ),
        Err(SesError::Forbidden(_))
    ));
    for bad in [dec!(0), dec!(-5), dec!(100.005), dec!(99999)] {
        assert!(
            matches!(
                w.svc
                    .set_rate(&billing, w.project, SetRate { hourly_rate: bad, ..Default::default() }),
                Err(SesError::Invalid(_))
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        w.svc.set_rate(
            &billing,
            NodeRef::new(spaces::PROJECT.id, 999),
            SetRate {
                hourly_rate: dec!(100),
                ..Default::default()
            }
        ),
        Err(SesError::NotFound(_))
    ));

    assert!(w.svc.get_rate(&billing, w.project).unwrap().is_none());
    rate(&w, &billing, w.project, dec!(125));
    std::thread::sleep(std::time::Duration::from_millis(3));
    rate(&w, &billing, w.project, dec!(140.50));
    rate(&w, &billing, w.other_project, dec!(90));

    assert_eq!(
        w.svc
            .get_rate(&accountant, w.project)
            .unwrap()
            .unwrap()
            .hourly_rate,
        dec!(140.50)
    );
    let all = w.svc.list_rates(&billing).unwrap();
    assert_eq!(all.len(), 2);
    assert!(matches!(
        w.svc.list_rates(&drafter),
        Err(SesError::Forbidden(_))
    ));
}

// ---- drafting ----------------------------------------------------------

#[test]
fn a_draft_needs_a_rate_and_time_and_totals_the_lines() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);

    add_entry(&w, w.project, "2027-03-01", 90);
    assert!(
        matches!(w.svc.create_draft(&billing, new_invoice(w.project)), Err(SesError::Conflict(m)) if m.contains("rate"))
    );
    assert!(matches!(
        w.svc.create_draft(&billing, new_invoice(w.other_project)),
        Err(SesError::Conflict(_))
    ));

    rate(&w, &billing, w.project, dec!(100));
    add_entry(&w, w.project, "2027-03-02", 20);
    let draft = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();

    assert_eq!(draft.summary.status, InvoiceStatus::Draft);
    assert_eq!(draft.summary.number, None);
    assert_eq!(draft.lines.len(), 2);
    assert_eq!(draft.lines[0].date, "2027-03-01");
    assert_eq!(draft.lines[0].amount, dec!(150.00));
    assert_eq!(draft.lines[1].amount, dec!(33.33), "20 minutes at $100/h");
    assert_eq!(draft.summary.total, dec!(183.33));
    assert_eq!(draft.summary.balance, dec!(0), "a draft owes nothing yet");
    assert_eq!(draft.summary.client_name, "Acme Steel");
    assert_eq!(draft.lines[0].person_name, "Pat Engineer");

    // The hours are now spoken for.
    let err = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap_err();
    assert!(matches!(err, SesError::Conflict(m) if m.contains("no approved")));
}

#[test]
fn the_cutoff_date_limits_what_is_drawn() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(100));
    add_entry(&w, w.project, "2027-03-01", 60);
    add_entry(&w, w.project, "2027-03-20", 60);

    let bad = NewInvoice {
        through: Some("March".into()),
        ..new_invoice(w.project)
    };
    assert!(matches!(
        w.svc.create_draft(&billing, bad),
        Err(SesError::Invalid(_))
    ));

    let first = NewInvoice {
        through: Some("2027-03-15".into()),
        ..new_invoice(w.project)
    };
    let draft = w.svc.create_draft(&billing, first).unwrap();
    assert_eq!(draft.lines.len(), 1);
    let rest = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();
    assert_eq!(rest.lines[0].date, "2027-03-20");
}

#[test]
fn only_billing_staff_manage_invoices_and_others_cannot_even_look() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    let accountant = who(&w, &[Role::Accountant]);
    let engineer = who(&w, &[Role::Engineer]);
    rate(&w, &billing, w.project, dec!(100));
    add_entry(&w, w.project, "2027-03-01", 60);

    assert!(matches!(
        w.svc.create_draft(&accountant, new_invoice(w.project)),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.create_draft(&engineer, new_invoice(w.project)),
        Err(SesError::Forbidden(_))
    ));
    let draft = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();

    assert!(w.svc.get_invoice(&accountant, draft.summary.id).is_ok());
    assert!(matches!(
        w.svc.get_invoice(&engineer, draft.summary.id),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.list_invoices(&engineer, None),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.pdf(&engineer, draft.summary.id),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc
            .issue(&accountant, draft.summary.id, issue_on("2027-03-31")),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc.discard_draft(&accountant, draft.summary.id),
        Err(SesError::Forbidden(_))
    ));
}

#[test]
fn when_the_hours_cannot_be_locked_no_invoice_is_left_behind() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(100));
    add_entry(&w, w.project, "2027-03-01", 60);

    w.time.fail_mark.store(true, Ordering::SeqCst);
    assert!(matches!(
        w.svc.create_draft(&billing, new_invoice(w.project)),
        Err(SesError::Conflict(_))
    ));
    assert!(w.svc.list_invoices(&billing, None).unwrap().is_empty());

    w.time.fail_mark.store(false, Ordering::SeqCst);
    assert!(w.svc.create_draft(&billing, new_invoice(w.project)).is_ok());
}

#[test]
fn when_the_invoice_cannot_be_written_the_hours_are_given_back() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(100));
    let entry = add_entry(&w, w.project, "2027-03-01", 60);

    w.graph.fail_apply.store(true, Ordering::SeqCst);
    assert!(
        w.svc
            .create_draft(&billing, new_invoice(w.project))
            .is_err()
    );
    w.graph.fail_apply.store(false, Ordering::SeqCst);

    assert_eq!(w.time.releases.lock().unwrap().as_slice(), &[entry]);
    assert_eq!(
        w.time.approved_unbilled(w.project).unwrap().len(),
        1,
        "available again"
    );
    assert!(w.svc.create_draft(&billing, new_invoice(w.project)).is_ok());
}

#[test]
fn discarding_a_draft_returns_its_hours_and_removes_it() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(100));
    add_entry(&w, w.project, "2027-03-01", 60);
    let draft = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();
    let id = draft.summary.id;

    w.svc.discard_draft(&billing, id).unwrap();
    assert!(w.svc.list_invoices(&billing, None).unwrap().is_empty());
    assert!(matches!(
        w.svc.get_invoice(&billing, id),
        Err(SesError::NotFound(_))
    ));
    assert!(
        w.graph
            .edges_at(&w.project, None)
            .unwrap()
            .iter()
            .all(|e| e.kind != crate::kinds::BILLS)
    );
    let again = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();
    assert_eq!(again.lines.len(), 1);

    let issued = w
        .svc
        .issue(&billing, again.summary.id, issue_on("2027-03-31"))
        .unwrap();
    assert!(matches!(
        w.svc.discard_draft(&billing, issued.summary.id),
        Err(SesError::Conflict(_))
    ));
}

// ---- issuing and voiding -----------------------------------------------

#[test]
fn issuing_numbers_invoices_per_year_and_sets_the_due_date() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(100));

    let mut numbers = Vec::new();
    for (date, issue) in [
        ("2027-03-01", "2027-03-31"),
        ("2027-04-01", "2027-04-30"),
        ("2027-05-01", "2028-01-02"),
    ] {
        add_entry(&w, w.project, date, 60);
        let draft = w
            .svc
            .create_draft(&billing, new_invoice(w.project))
            .unwrap();
        let issued = w
            .svc
            .issue(&billing, draft.summary.id, issue_on(issue))
            .unwrap();
        numbers.push(issued.summary.number.clone().unwrap());
        assert_eq!(issued.summary.status, InvoiceStatus::Issued);
        assert_eq!(issued.summary.balance, issued.summary.total);
        if issue == "2027-03-31" {
            assert_eq!(issued.summary.issue_date.as_deref(), Some("2027-03-31"));
            assert_eq!(
                issued.summary.due_date.as_deref(),
                Some("2027-04-30"),
                "net 30"
            );
        }
    }
    assert_eq!(numbers, ["INV-2027-0001", "INV-2027-0002", "INV-2028-0001"]);
    assert!(
        w.feed
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|s| s == "issued invoice INV-2027-0001")
    );
}

#[test]
fn issuing_validates_and_cannot_be_repeated() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(100));
    add_entry(&w, w.project, "2027-03-01", 60);
    let draft = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();
    let id = draft.summary.id;

    assert!(matches!(
        w.svc.issue(&billing, id, issue_on("soon")),
        Err(SesError::Invalid(_))
    ));
    assert!(matches!(
        w.svc.issue(
            &billing,
            id,
            IssueInvoice {
                issue_date: None,
                terms_days: Some(9999)
            }
        ),
        Err(SesError::Invalid(_))
    ));
    let issued = w
        .svc
        .issue(
            &billing,
            id,
            IssueInvoice {
                issue_date: Some("2027-03-31".into()),
                terms_days: Some(0),
            },
        )
        .unwrap();
    assert_eq!(issued.summary.due_date.as_deref(), Some("2027-03-31"));
    assert!(matches!(
        w.svc.issue(&billing, id, issue_on("2027-04-01")),
        Err(SesError::Conflict(_))
    ));
}

#[test]
fn voiding_frees_the_hours_keeps_the_number_and_needs_no_payments() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(100));
    add_entry(&w, w.project, "2027-03-01", 60);
    let draft = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();
    let id = draft.summary.id;

    assert!(
        matches!(
            w.svc.void(&billing, id, VoidInvoice { reason: "x".into() }),
            Err(SesError::Conflict(_))
        ),
        "drafts are discarded"
    );
    w.svc.issue(&billing, id, issue_on("2027-03-31")).unwrap();
    assert!(matches!(
        w.svc.void(
            &billing,
            id,
            VoidInvoice {
                reason: "  ".into()
            }
        ),
        Err(SesError::Invalid(_))
    ));

    w.svc.record_payment(&billing, id, pay(dec!(10))).unwrap();
    assert!(matches!(
        w.svc.void(
            &billing,
            id,
            VoidInvoice {
                reason: "mistake".into()
            }
        ),
        Err(SesError::Conflict(_))
    ));
    let payment = w.svc.get_invoice(&billing, id).unwrap().payments[0].id;
    w.svc.reverse_payment(&billing, id, payment).unwrap();

    let voided = w
        .svc
        .void(
            &billing,
            id,
            VoidInvoice {
                reason: "wrong client".into(),
            },
        )
        .unwrap();
    assert_eq!(voided.summary.status, InvoiceStatus::Void);
    assert_eq!(voided.summary.number.as_deref(), Some("INV-2027-0001"));
    assert_eq!(voided.void_reason.as_deref(), Some("wrong client"));
    assert_eq!(voided.summary.balance, dec!(0));
    assert!(matches!(
        w.svc.void(
            &billing,
            id,
            VoidInvoice {
                reason: "again".into()
            }
        ),
        Err(SesError::Conflict(_))
    ));
    assert!(matches!(
        w.svc.record_payment(&billing, id, pay(dec!(1))),
        Err(SesError::Conflict(_))
    ));

    // The hours can be invoiced again, and the next number does not reuse the voided one.
    let redo = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();
    let reissued = w
        .svc
        .issue(&billing, redo.summary.id, issue_on("2027-04-02"))
        .unwrap();
    assert_eq!(reissued.summary.number.as_deref(), Some("INV-2027-0002"));
}

// ---- payments ----------------------------------------------------------

fn issued_invoice(w: &World, billing: &Principal, minutes: u32) -> NodeRef {
    let rate_set = w.svc.get_rate(billing, w.project).unwrap();
    if rate_set.is_none() {
        rate(w, billing, w.project, dec!(100));
    }
    add_entry(w, w.project, "2027-03-01", minutes);
    let draft = w.svc.create_draft(billing, new_invoice(w.project)).unwrap();
    w.svc
        .issue(billing, draft.summary.id, issue_on("2027-03-31"))
        .unwrap()
        .summary
        .id
}

#[test]
fn payments_move_an_invoice_from_issued_to_partial_to_paid() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    let accountant = who(&w, &[Role::Accountant]);
    let id = issued_invoice(&w, &billing, 120); // $200.00

    let after = w
        .svc
        .record_payment(&accountant, id, pay(dec!(75.25)))
        .unwrap();
    assert_eq!(after.summary.status, InvoiceStatus::Partial);
    assert_eq!(after.summary.paid, dec!(75.25));
    assert_eq!(after.summary.balance, dec!(124.75));
    assert_eq!(after.payments.len(), 1);
    assert_eq!(after.payments[0].recorded_by, accountant.person);

    let over = w
        .svc
        .record_payment(&accountant, id, pay(dec!(124.76)))
        .unwrap_err();
    assert!(
        matches!(&over, SesError::Conflict(m) if m.contains("$124.75")),
        "{over:?}"
    );

    let done = w
        .svc
        .record_payment(&billing, id, pay(dec!(124.75)))
        .unwrap();
    assert_eq!(done.summary.status, InvoiceStatus::Paid);
    assert_eq!(done.summary.balance, dec!(0));
    assert!(matches!(
        w.svc.record_payment(&billing, id, pay(dec!(0.01))),
        Err(SesError::Conflict(_))
    ));

    let list = w.svc.list_invoices(&accountant, None).unwrap();
    assert_eq!(list[0].status, InvoiceStatus::Paid);
    assert!(!list[0].overdue);
}

#[test]
fn payment_input_is_validated() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    let engineer = who(&w, &[Role::Engineer]);
    let id = issued_invoice(&w, &billing, 60);

    assert!(matches!(
        w.svc.record_payment(&engineer, id, pay(dec!(5))),
        Err(SesError::Forbidden(_))
    ));
    for bad in [dec!(0), dec!(-1), dec!(1.234)] {
        assert!(
            matches!(
                w.svc.record_payment(&billing, id, pay(bad)),
                Err(SesError::Invalid(_))
            ),
            "{bad}"
        );
    }
    let mut p = pay(dec!(5));
    p.method = "barter".into();
    assert!(matches!(
        w.svc.record_payment(&billing, id, p),
        Err(SesError::Invalid(_))
    ));
    let mut p = pay(dec!(5));
    p.date = "2999-01-01".into();
    assert!(matches!(
        w.svc.record_payment(&billing, id, p),
        Err(SesError::Invalid(_))
    ));
    let mut p = pay(dec!(5));
    p.date = "yesterday".into();
    assert!(matches!(
        w.svc.record_payment(&billing, id, p),
        Err(SesError::Invalid(_))
    ));
    let mut p = pay(dec!(5));
    p.reference = "x".repeat(101);
    assert!(matches!(
        w.svc.record_payment(&billing, id, p),
        Err(SesError::Invalid(_))
    ));
    assert_eq!(w.svc.get_invoice(&billing, id).unwrap().payments.len(), 0);
}

#[test]
fn drafts_take_no_payments_and_only_billing_reverses_them() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    let accountant = who(&w, &[Role::Accountant]);
    rate(&w, &billing, w.project, dec!(100));
    add_entry(&w, w.project, "2027-03-01", 60);
    let draft = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();
    assert!(matches!(
        w.svc
            .record_payment(&billing, draft.summary.id, pay(dec!(1))),
        Err(SesError::Conflict(_))
    ));

    let id = w
        .svc
        .issue(&billing, draft.summary.id, issue_on("2027-03-31"))
        .unwrap()
        .summary
        .id;
    w.svc
        .record_payment(&accountant, id, pay(dec!(40)))
        .unwrap();
    let payment = w.svc.get_invoice(&billing, id).unwrap().payments[0].id;
    assert!(matches!(
        w.svc.reverse_payment(&accountant, id, payment),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        w.svc
            .reverse_payment(&billing, id, NodeRef::new(spaces::PAYMENT.id, 999)),
        Err(SesError::NotFound(_))
    ));
    let after = w.svc.reverse_payment(&billing, id, payment).unwrap();
    assert!(after.payments.is_empty());
    assert_eq!(after.summary.status, InvoiceStatus::Issued);
    assert_eq!(after.summary.balance, dec!(100));
}

// ---- listing and the PDF ------------------------------------------------

#[test]
fn listing_filters_by_project_and_flags_overdue() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(100));
    rate(&w, &billing, w.other_project, dec!(100));
    add_entry(&w, w.project, "2020-01-01", 60);
    add_entry(&w, w.other_project, "2020-01-01", 60);
    let a = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap()
        .summary
        .id;
    let b = w
        .svc
        .create_draft(&billing, new_invoice(w.other_project))
        .unwrap()
        .summary
        .id;
    w.svc.issue(&billing, a, issue_on("2020-01-15")).unwrap();
    w.svc
        .issue(
            &billing,
            b,
            IssueInvoice {
                issue_date: Some("2999-01-01".into()),
                terms_days: Some(30),
            },
        )
        .unwrap();

    let all = w.svc.list_invoices(&billing, None).unwrap();
    assert_eq!(all.len(), 2);
    let mine = w.svc.list_invoices(&billing, Some(w.project)).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].project_code, "2027-001");
    assert!(mine[0].overdue, "due 2020-02-14 and unpaid");
    let other = w
        .svc
        .list_invoices(&billing, Some(w.other_project))
        .unwrap();
    assert!(!other[0].overdue);

    w.svc.record_payment(&billing, a, pay(dec!(100))).unwrap();
    assert!(
        !w.svc.list_invoices(&billing, Some(w.project)).unwrap()[0].overdue,
        "paid invoices are not overdue"
    );
}

#[test]
fn the_pdf_renders_for_every_state_including_long_and_odd_invoices() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(137.35));

    for day in 1..=120u32 {
        let entry = add_entry(
            &w,
            w.project,
            &format!("2027-01-{:02}", (day % 28) + 1),
            15 + day,
        );
        if day == 7 {
            let mut entries = w.time.entries.lock().unwrap();
            let rec = entries.iter_mut().find(|(l, _)| l.entry == entry).unwrap();
            rec.0.note = "Caf\u{e9} \u{2014} review of \u{201C}anchor\u{201D} detail \u{1F600} and a very long description that has to wrap onto several lines to prove it does".into();
        }
    }
    let draft = w
        .svc
        .create_draft(
            &billing,
            NewInvoice {
                notes: "Thank you for your business.\nPay by check or ACH.".into(),
                ..new_invoice(w.project)
            },
        )
        .unwrap();
    let id = draft.summary.id;

    let (name, bytes) = w.svc.pdf(&billing, id).unwrap();
    assert!(name.starts_with("draft-"));
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 2_000);

    w.svc.issue(&billing, id, issue_on("2027-03-31")).unwrap();
    w.svc.record_payment(&billing, id, pay(dec!(50))).unwrap();
    let (name, issued_bytes) = w.svc.pdf(&billing, id).unwrap();
    assert_eq!(name, "INV-2027-0001.pdf");
    assert!(issued_bytes.starts_with(b"%PDF-"));
    // 120 lines cannot fit on one page, so the document has several, and it parses back.
    let parsed = printpdf::lopdf::Document::load_mem(&issued_bytes).unwrap();
    assert!(
        parsed.get_pages().len() >= 3,
        "pages: {}",
        parsed.get_pages().len()
    );
}

// ---- rates by type of work ---------------------------------------------

#[test]
fn each_line_is_priced_by_its_type_of_work() {
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    let drafter = who(&w, &[Role::Drafter]);

    // Everyone can read the names; only billing sees or sets money.
    assert_eq!(
        w.svc.rate_class_names().unwrap(),
        ["Office", "Engineering", "Drafting", "Construction Support"]
    );
    assert!(matches!(
        w.svc.rate_schedule(&drafter),
        Err(SesError::Forbidden(_))
    ));

    let tagged = |date: &str, minutes: u32, class: &str, step: &str| {
        let e = add_entry(&w, w.project, date, minutes);
        let mut entries = w.time.entries.lock().unwrap();
        let line = &mut entries.iter_mut().find(|(l, _)| l.entry == e).unwrap().0;
        line.rate_class = class.into();
        line.item_label = step.into();
        line.note = String::new();
    };
    tagged("2027-01-04", 60, "Engineering", "Shear wall check");
    tagged("2027-01-05", 30, "Drafting", "");
    tagged("2027-01-06", 120, "Field visit", "");

    // Nothing priced yet: the error names every missing type at once.
    let err = w.svc.create_draft(&billing, new_invoice(w.project)).unwrap_err();
    let msg = err.message().to_string();
    assert!(msg.contains("Engineering") && msg.contains("Drafting") && msg.contains("Field visit"), "{msg}");

    // Office rates for the standard types, a project default for the rest,
    // and this project's own engineering rate.
    w.svc
        .set_rate_schedule(
            &billing,
            RateSchedule {
                classes: vec![
                    RateClass { name: "Engineering".into(), hourly_rate: Some(dec!(150)) },
                    RateClass { name: "Drafting".into(), hourly_rate: Some(dec!(90)) },
                ],
                ..Default::default()
            },
        )
        .unwrap();
    rate(&w, &billing, w.project, dec!(100));
    w.svc
        .set_rate(
            &billing,
            w.project,
            SetRate { hourly_rate: dec!(175), class: "engineering".into() },
        )
        .unwrap();
    let rates = w.svc.project_rates(&billing, w.project).unwrap();
    assert_eq!(resolve_rate(&rates, "Engineering"), Some(dec!(175)));
    assert_eq!(resolve_rate(&rates, "Drafting"), Some(dec!(90)));
    assert_eq!(resolve_rate(&rates, "Field visit"), Some(dec!(100)));

    let inv = w.svc.create_draft(&billing, new_invoice(w.project)).unwrap();
    let by_date = |d: &str| inv.lines.iter().find(|l| l.date == d).unwrap().clone();
    assert_eq!(by_date("2027-01-04").rate, dec!(175));
    assert_eq!(by_date("2027-01-04").amount, dec!(175));
    assert_eq!(by_date("2027-01-04").description, "Engineering: Shear wall check");
    assert_eq!(by_date("2027-01-05").amount, dec!(45));
    assert_eq!(by_date("2027-01-06").amount, dec!(200));
    assert_eq!(inv.summary.total, dec!(420));

    // Clearing the project's override goes back to the office rate.
    let rates = w.svc.clear_class_rate(&billing, w.project, "Engineering").unwrap();
    assert_eq!(resolve_rate(&rates, "Engineering"), Some(dec!(150)));
}

#[test]
fn a_renamed_type_of_work_keeps_its_rate() {
    // "Construction Management" became "Construction Support" (ADR 0063).
    // A schedule saved under the old name prices time tagged either way,
    // and shows the new name.
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    w.svc
        .set_rate_schedule(
            &billing,
            RateSchedule {
                classes: vec![RateClass {
                    name: "Construction Management".into(),
                    hourly_rate: Some(dec!(120)),
                }],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(w.svc.rate_class_names().unwrap(), ["Construction Support"]);
    let rates = w.svc.project_rates(&billing, w.project).unwrap();
    assert_eq!(
        resolve_rate(&rates, "Construction Support"),
        Some(dec!(120))
    );
    assert_eq!(
        resolve_rate(&rates, "construction management"),
        Some(dec!(120))
    );

    let e = add_entry(&w, w.project, "2027-01-04", 60);
    {
        let mut entries = w.time.entries.lock().unwrap();
        let line = &mut entries.iter_mut().find(|(l, _)| l.entry == e).unwrap().0;
        line.rate_class = "Construction Management".into();
        line.item_label = "RFI 3".into();
        line.note = String::new();
    }
    let inv = w
        .svc
        .create_draft(&billing, new_invoice(w.project))
        .unwrap();
    assert_eq!(inv.lines[0].rate, dec!(120));
    assert_eq!(inv.lines[0].description, "Construction Support: RFI 3");
}

#[test]
fn the_amount_beside_a_timer_uses_invoice_rates_and_the_billing_right() {
    use ses_ports::focus::RateAsk;
    let w = world();
    let billing = who(&w, &[Role::Billing]);
    rate(&w, &billing, w.project, dec!(140));
    w.svc
        .set_rate(
            &billing,
            w.project,
            SetRate { hourly_rate: dec!(95), class: "Drafting".into() },
        )
        .unwrap();
    let asks = [
        RateAsk { project: w.project, class: "Drafting".into() },
        RateAsk { project: w.project, class: String::new() },
        RateAsk { project: w.other_project, class: "Drafting".into() },
    ];
    assert_eq!(
        w.svc.rates_for(&billing, &asks).unwrap(),
        [Some(dec!(95)), Some(dec!(140)), None]
    );
    assert!(matches!(
        w.svc.rates_for(&who(&w, &[Role::Drafter]), &asks),
        Err(SesError::Forbidden(_))
    ));
}
