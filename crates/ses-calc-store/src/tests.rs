//! The store with a toy method and a toy criteria source, so these tests
//! pin the graph rules (versions, staleness, upgrade, issue) rather than
//! any engineering.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use ses_calc::{CalcError, Inputs, Method, MethodVersion, Outcome, Port, PortKind, Registry};
use ses_graph::GraphDb;
use ses_ports::shared::kinds as shared_kinds;
use ses_ports::{
    ActivityLog, Endpoint, ExpectVersion, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, Role,
    SesError, SesResult, SpaceDecl, spaces,
};

use crate::dto::*;
use crate::{CalcStore, PortSource, Resolved, kinds, used_as_input};

const CRITERIA_SPACE: SpaceDecl = spaces::ANALYSIS_CRITERIA;

/// `y = x * factor + criteria.offset`. Version 1 named the input `a`;
/// version 2 renamed it to `x` and migrates.
struct Scale {
    major: u16,
}

impl Method for Scale {
    fn id(&self) -> &'static str {
        "test.scale"
    }
    fn version(&self) -> MethodVersion {
        MethodVersion::new(self.major, 0, 0)
    }
    fn name(&self) -> &'static str {
        "Scale"
    }
    fn description(&self) -> &'static str {
        "x times factor plus the criteria offset"
    }
    fn ports(&self) -> &'static [Port] {
        &[Port::CRITERIA]
    }
    fn blank(&self) -> Value {
        if self.major == 1 {
            json!({ "a": 1.0 })
        } else {
            json!({ "x": 1.0 })
        }
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let key = if self.major == 1 { "a" } else { "x" };
        let x = inputs
            .value
            .get(key)
            .and_then(Value::as_f64)
            .ok_or_else(|| CalcError::Invalid(format!("{key} is required")))?;
        let offset = inputs
            .bound
            .get("criteria")
            .and_then(|c| c.get("offset"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        // Version 2 also changed the formula (a major change).
        let factor = if self.major == 1 { 2.0 } else { 3.0 };
        let y = x * factor + offset;
        Ok(Outcome::new(json!({ "y": y }))
            .governing(vec![ses_calc::Governing::ratio("Y", y / 100.0)])
            .passes(y <= 100.0))
    }
    fn migrate(&self, from: MethodVersion, mut input: Value) -> Result<Value, CalcError> {
        if from.major < 2 {
            if let Some(obj) = input.as_object_mut() {
                if let Some(a) = obj.remove("a") {
                    obj.insert("x".into(), a);
                }
            }
        }
        Ok(input)
    }
}

/// Criteria as `{ "offset": n }` in a node linked from the project.
struct Criteria(Arc<GraphDb>);

const LINK: &str = "test.criteria";

impl PortSource for Criteria {
    fn kind(&self) -> PortKind {
        PortKind::Criteria
    }
    fn resolve(&self, project: NodeRef) -> SesResult<Resolved> {
        match self.0.follow(&project, LINK, "criteria")? {
            None => Ok(Resolved {
                value: json!({}),
                node: None,
                revision: 0,
            }),
            Some(n) => {
                let value: Value = self.0.get_json(&n)?.unwrap_or(json!({}));
                let revision = value.get("rev").and_then(Value::as_u64).unwrap_or(0) as u32;
                Ok(Resolved {
                    value,
                    node: Some(n),
                    revision,
                })
            }
        }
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

struct World {
    graph: Arc<GraphDb>,
    feed: Arc<Feed>,
    _dir: tempfile::TempDir,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
        graph
            .declare(&[spaces::PERSON, spaces::PROJECT, CRITERIA_SPACE])
            .unwrap();
        graph.declare(crate::SPACES).unwrap();
        World {
            graph,
            feed: Arc::new(Feed::default()),
            _dir: dir,
        }
    }

    /// The store as a server running `major` of the method would build it.
    fn store(&self, major: u16) -> CalcStore {
        let registry = Registry::new().with(Scale { major });
        CalcStore::new(self.graph.clone(), Arc::new(registry), self.feed.clone())
            .with_source(Arc::new(Criteria(self.graph.clone())))
    }

    fn person(&self, roles: &[Role]) -> Principal {
        let node = self.graph.alloc_node(spaces::PERSON).unwrap();
        self.graph
            .apply(vec![Op::put_json(node, &json!({})).unwrap()])
            .unwrap();
        Principal {
            person: node,
            name: "n".into(),
            email: "e@x.co".into(),
            roles: roles.to_vec(),
        }
    }

    fn project(&self, members: &[&Principal]) -> NodeRef {
        let project = self.graph.alloc_node(spaces::PROJECT).unwrap();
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
        self.graph.apply(ops).unwrap();
        project
    }

    /// Replace the project's criteria with a new node (a new revision).
    fn set_criteria(&self, project: NodeRef, offset: f64, rev: u32) -> NodeRef {
        let node = self.graph.alloc_node(CRITERIA_SPACE).unwrap();
        let mut ops = vec![Op::put_json(node, &json!({ "offset": offset, "rev": rev })).unwrap()];
        for e in self.graph.edges_at(&project, Some(LINK)).unwrap() {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(Op::Link(NewEdge::new(
            LINK,
            vec![
                Endpoint::new("project", project),
                Endpoint::new("criteria", node),
            ],
        )));
        self.graph.apply(ops).unwrap();
        node
    }
}

fn new(input: Value) -> NewNode {
    NewNode {
        method: "test.scale".into(),
        title: String::new(),
        input: Some(input),
    }
}

fn save(input: Value) -> SaveNode {
    SaveNode {
        title: "t".into(),
        input,
    }
}

#[test]
fn create_reads_the_criteria_through_an_input_edge() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let criteria = w.set_criteria(project, 10.0, 3);

    let node = store
        .create(&eng, project, new(json!({ "a": 5.0 })))
        .unwrap();
    assert_eq!(node.result, json!({ "y": 20.0 }));
    assert_eq!(node.method_version, MethodVersion::new(1, 0, 0));
    assert_eq!(node.title, "Scale");
    assert_eq!(node.criteria_revision(), 3);
    assert_eq!(node.governing[0].label, "Y");
    assert_eq!(node.passes, Some(true));
    assert_eq!(node.fingerprint.len(), 64);
    assert!(!node.stale);

    let edges = w.graph.edges_at(&node.id, Some(kinds::INPUT)).unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].role("source"), Some(criteria));
    assert_eq!(edges[0].attr("port"), Some("criteria"));
    assert!(used_as_input(w.graph.as_ref(), &criteria).unwrap());
}

#[test]
fn a_new_criteria_revision_makes_the_calc_stale_until_saved() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let old = w.set_criteria(project, 10.0, 1);
    let node = store
        .create(&eng, project, new(json!({ "a": 5.0 })))
        .unwrap();

    w.set_criteria(project, 20.0, 2);
    let got = store.get(&eng, node.id).unwrap();
    assert!(got.stale, "criteria moved on");
    assert_eq!(
        got.result,
        json!({ "y": 20.0 }),
        "stale is a flag; nothing recomputes on read"
    );

    let deps = store.dependents_of(&eng, old).unwrap();
    assert_eq!(deps.len(), 1);
    assert_eq!(deps[0].id, node.id);
    assert!(deps[0].stale);

    let saved = store
        .save(
            &eng,
            node.id,
            save(json!({ "a": 5.0 })),
            ExpectVersion {
                version: Some(got.revision),
            },
        )
        .unwrap();
    assert!(!saved.stale);
    assert_eq!(saved.result, json!({ "y": 30.0 }));
    assert_eq!(saved.criteria_revision(), 2);
    assert!(store.dependents_of(&eng, old).unwrap().is_empty());
}

#[test]
fn criteria_added_after_a_calc_also_make_it_stale() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let node = store
        .create(&eng, project, new(json!({ "a": 1.0 })))
        .unwrap();
    assert!(!node.stale);
    w.set_criteria(project, 1.0, 1);
    assert!(store.get(&eng, node.id).unwrap().stale);
}

#[test]
fn a_newer_major_never_recomputes_silently() {
    let w = World::new();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let v1 = w
        .store(1)
        .create(&eng, project, new(json!({ "a": 5.0 })))
        .unwrap();

    // The server is upgraded to version 2 of the method.
    let store = w.store(2);
    let got = store.get(&eng, v1.id).unwrap();
    assert!(got.needs_upgrade);
    assert_eq!(
        got.result,
        json!({ "y": 10.0 }),
        "the stored evidence is unchanged"
    );

    let err = store.save(
        &eng,
        v1.id,
        save(json!({ "x": 5.0 })),
        ExpectVersion::default(),
    );
    assert!(matches!(err, Err(SesError::Invalid(m)) if m.contains("upgrade")));

    let preview = store.upgrade_preview(&eng, v1.id).unwrap();
    assert_eq!(preview.from, MethodVersion::new(1, 0, 0));
    assert_eq!(preview.to, MethodVersion::new(2, 0, 0));
    assert_eq!(preview.input, json!({ "x": 5.0 }), "migrated");
    assert_eq!(preview.result, json!({ "y": 15.0 }));
    assert!(preview.result_changes);
    assert_eq!(
        store.get(&eng, v1.id).unwrap().revision,
        got.revision,
        "preview saves nothing"
    );

    let up = store
        .upgrade(
            &eng,
            v1.id,
            ExpectVersion {
                version: Some(got.revision),
            },
        )
        .unwrap();
    assert!(!up.needs_upgrade);
    assert_eq!(up.method_version, MethodVersion::new(2, 0, 0));
    assert_eq!(up.result, json!({ "y": 15.0 }));
    let history = store.history(&eng, v1.id).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].method_version, Some(MethodVersion::new(1, 0, 0)));
    assert_eq!(history[0].input, json!({ "a": 5.0 }));

    // An older server refuses what a newer one saved.
    let old = w.store(1);
    let err = old.save(
        &eng,
        v1.id,
        save(json!({ "a": 1.0 })),
        ExpectVersion::default(),
    );
    assert!(matches!(err, Err(SesError::Invalid(m)) if m.contains("newer")));
}

#[test]
fn issued_calcs_are_frozen_and_only_admins_reopen() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let admin = w.person(&[Role::Admin, Role::Engineer]);
    let project = w.project(&[&eng]);
    let node = store
        .create(&eng, project, new(json!({ "a": 1.0 })))
        .unwrap();

    let issued = store
        .issue(&eng, node.id, IssueBody { issued: true })
        .unwrap();
    assert!(issued.issued_at.is_some());
    assert!(matches!(
        store.save(
            &eng,
            node.id,
            save(json!({ "a": 2.0 })),
            ExpectVersion::default()
        ),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        store.delete(&eng, node.id),
        Err(SesError::Forbidden(_))
    ));
    assert!(matches!(
        store.issue(&eng, node.id, IssueBody { issued: false }),
        Err(SesError::Forbidden(_))
    ));
    let reopened = store
        .issue(&admin, node.id, IssueBody { issued: false })
        .unwrap();
    assert!(reopened.issued_at.is_none());
    store
        .save(
            &eng,
            node.id,
            save(json!({ "a": 2.0 })),
            ExpectVersion::default(),
        )
        .unwrap();
}

#[test]
fn a_stale_calc_cannot_be_issued() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let node = store
        .create(&eng, project, new(json!({ "a": 1.0 })))
        .unwrap();
    w.set_criteria(project, 1.0, 1);
    assert!(matches!(
        store.issue(&eng, node.id, IssueBody { issued: true }),
        Err(SesError::Invalid(m)) if m.contains("changed")
    ));
}

#[test]
fn runs_saved_before_the_refactor_still_load() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let criteria = w.set_criteria(project, 0.0, 4);

    // Exactly what the analysis suite wrote before calc nodes existed.
    let run = w.graph.alloc_node(spaces::ANALYSIS_RUN).unwrap();
    w.graph
        .apply(vec![
            Op::put_json(
                run,
                &json!({
                    "calculator": "test.scale", "version": 1, "title": "old",
                    "input": { "a": 2.0 }, "result": { "y": 4.0 },
                    "author": eng.person, "created_at": 1, "criteria_revision": 4
                }),
            )
            .unwrap(),
            Op::Link(NewEdge::new(
                kinds::ABOUT,
                vec![Endpoint::new("run", run), Endpoint::new("project", project)],
            )),
            Op::Link(NewEdge::new(
                kinds::LEGACY_USED,
                vec![
                    Endpoint::new("run", run),
                    Endpoint::new("criteria", criteria),
                ],
            )),
        ])
        .unwrap();

    let got = store.get(&eng, run).unwrap();
    assert_eq!(got.method_version, MethodVersion::new(1, 0, 0));
    assert_eq!(got.criteria_revision(), 4);
    assert_eq!(got.bindings[0].source, Some(criteria));
    assert!(!got.stale);
    assert!(used_as_input(w.graph.as_ref(), &criteria).unwrap());
    assert_eq!(store.dependents_of(&eng, criteria).unwrap().len(), 1);

    // Saving moves it onto the new edge and drops the legacy one.
    store
        .save(
            &eng,
            run,
            save(json!({ "a": 3.0 })),
            ExpectVersion::default(),
        )
        .unwrap();
    assert!(
        w.graph
            .edges_at(&run, Some(kinds::LEGACY_USED))
            .unwrap()
            .is_empty()
    );
    assert_eq!(w.graph.edges_at(&run, Some(kinds::INPUT)).unwrap().len(), 1);
}

#[test]
fn equal_inputs_give_equal_fingerprints() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let a = store
        .create(&eng, project, new(json!({ "a": 1.0 })))
        .unwrap();
    let b = store
        .create(&eng, project, new(json!({ "a": 1.0 })))
        .unwrap();
    let c = store
        .create(&eng, project, new(json!({ "a": 2.0 })))
        .unwrap();
    assert_eq!(a.fingerprint, b.fingerprint);
    assert_ne!(a.fingerprint, c.fingerprint);
    assert_eq!(store.list(&eng, project).unwrap().len(), 3);
    assert_eq!(w.feed.0.lock().unwrap().len(), 3);
}

#[test]
fn methods_without_a_description_say_so() {
    let w = World::new();
    let store = w.store(1);
    assert!(matches!(store.schema("test.scale"), Err(SesError::NotFound(_))));
    assert!(matches!(store.schema("nope"), Err(SesError::NotFound(_))));
}
