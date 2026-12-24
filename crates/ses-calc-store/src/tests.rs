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

mod project;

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
    /// A page with one formula, so the node editor can look inside.
    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        use ses_calc::page::{Compute, Page};
        let key = if self.major == 1 { "a" } else { "x" };
        let x = input.get(key)?.as_f64()?;
        let y = outcome.result.get("y")?.as_f64()?;
        let factor = if self.major == 1 { 2.0 } else { 3.0 };
        let mut p = Page::new("test.scale");
        p.pod("all", "Everything");
        p.input("all", "x", "x", "x", x, "").input("all", "factor", "k", "factor", factor, "");
        p.worked("all", "offset", "c", "criteria offset", y - x * factor, "");
        p.compute(Compute::sealed("criteria", "Criteria offset", "all", &["offset"], &[], "Read from the project's criteria."));
        p.worked("all", "y", "y", "y", y, "");
        p.compute(Compute::formula("y", "Scale and offset", "all", "y", &["x", "factor", "offset"], "x*factor + offset"));
        Some(p)
    }
    fn choice_fields(&self) -> &'static [&'static str] {
        if self.major == 1 { &["/a"] } else { &["/x"] }
    }
    fn chosen_label(&self, input: &Value, _: &Outcome) -> Option<String> {
        let key = if self.major == 1 { "a" } else { "x" };
        Some(format!("{key} = {}", input.get(key)?))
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
                let value: Value = match self.0.get(&n)? {
                    Some(b) => ses_ports::cbor::keyed::decode(&b)?,
                    None => json!({}),
                };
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
            .apply(vec![Op::Put {
                node,
                payload: vec![0],
                tags: vec![],
            }])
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
        let mut ops = vec![Op::Put {
            node: project,
            payload: vec![0],
            tags: vec![],
        }];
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
        let mut ops = vec![Op::Put {
            node,
            payload: ses_ports::cbor::keyed::encode(&json!({ "offset": offset, "rev": rev }))
                .unwrap(),
            tags: vec![],
        }];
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
        links: None,
        ..NewNode::default()
    }
}

fn save(input: Value) -> SaveNode {
    SaveNode {
        exprs: Default::default(),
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
fn an_example_is_marked_until_an_engineer_takes_its_values() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let viewer = w.person(&[]);
    let project = w.project(&[&eng, &viewer]);
    let made = store.create(&eng, project, new(json!({ "a": 1.0 }))).unwrap();
    assert!(made.own, "it came with its inputs");

    let blank = NewNode { input: None, ..new(json!({})) };
    let fresh = store.create(&eng, project, blank).unwrap();
    assert!(!fresh.own);
    let copy = |of: &CalcNodeDto| NewNode { copy_of: Some(of.id), ..new(of.input.clone()) };
    assert!(!store.create(&eng, project, copy(&fresh)).unwrap().own, "a copy of an example is one");

    assert!(matches!(store.use_values(&viewer, fresh.id), Err(SesError::Forbidden(_))));
    let own = store.use_values(&eng, fresh.id).unwrap();
    assert!(own.own && own.input == fresh.input && own.result == fresh.result);
    let saved = store.save(&eng, fresh.id, save(fresh.input.clone()), ExpectVersion::default()).unwrap();
    assert!(saved.own && store.get(&eng, fresh.id).unwrap().own);
    assert!(store.create(&eng, project, copy(&own)).unwrap().own);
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
    // Stored as JSON then, and converted by `ses-server migrate` since.
    let run = w.graph.alloc_node(spaces::ANALYSIS_RUN).unwrap();
    let old = json!({
        "calculator": "test.scale", "version": 1, "title": "old",
        "input": { "a": 2.0 }, "result": { "y": 4.0 },
        "author": eng.person, "created_at": 1, "criteria_revision": 4
    });
    let conv = (crate::converters()[0].convert)(run, old.to_string().as_bytes()).unwrap();
    w.graph
        .apply(
            conv.links
                .into_iter()
                .map(Op::Link)
                .chain([Op::Put {
                    node: run,
                    payload: conv.payload,
                    tags: conv.tags,
                }])
                .collect(),
        )
        .unwrap();
    w.graph
        .apply(vec![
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
    assert!(matches!(
        store.schema("test.scale"),
        Err(SesError::NotFound(_))
    ));
    assert!(matches!(store.schema("nope"), Err(SesError::NotFound(_))));
}

// --- links to shared values ------------------------------------------------

/// `y = fc/1000 + load`, both inputs linkable.
struct Footing;

impl Method for Footing {
    fn id(&self) -> &'static str {
        "test.footing"
    }
    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 0, 0)
    }
    fn name(&self) -> &'static str {
        "Footing"
    }
    fn description(&self) -> &'static str {
        "fc over 1000 plus a load"
    }
    fn links(&self) -> &'static [ses_calc::LinkField] {
        const L: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::new("/mat/fc", "f′c", "concrete.fc", "psi"),
            ses_calc::LinkField::new("/load", "Dead load", "load.dead", "psf"),
        ];
        L
    }
    fn blank(&self) -> Value {
        json!({ "mat": { "fc": 4000.0 }, "load": 0.0 })
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let fc = inputs
            .value
            .pointer("/mat/fc")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let load = inputs
            .value
            .pointer("/load")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        Ok(Outcome::new(json!({ "y": fc / 1000.0 + load })))
    }
}

const VALUES: SpaceDecl = spaces::CRITERIA_VALUE;

struct Linked {
    w: World,
    store: CalcStore,
    index: ses_codes::LibraryIndex,
}

impl Linked {
    fn new() -> Self {
        let w = World::new();
        w.graph.declare(&[ses_codes::CODE_LIBRARY, VALUES]).unwrap();
        let (_, index) = ses_codes::seed(w.graph.as_ref(), &ses_codes::LIBRARY).unwrap();
        let registry = Registry::new().with(Footing);
        let store = CalcStore::new(w.graph.clone(), Arc::new(registry), w.feed.clone());
        Linked { w, store, index }
    }

    /// Make the project's values exactly `vals` (key, concept, value, unit).
    fn values(&self, project: NodeRef, vals: &[(&str, &str, f64, &str)]) {
        let wanted: Vec<_> = vals
            .iter()
            .map(|(k, c, v, u)| ses_codes::WantedValue {
                key: (*k).into(),
                label: (*k).into(),
                group: String::new(),
                concept: (*c).into(),
                value: *v,
                unit: (*u).into(),
                source: "entered".into(),
                cites: Vec::new(),
                from: Vec::new(),
            })
            .collect();
        let ops =
            ses_codes::sync_values(self.w.graph.as_ref(), project, VALUES, &self.index, &wanted)
                .unwrap();
        if !ops.is_empty() {
            self.w.graph.apply(ops).unwrap();
        }
    }

    fn value(&self, project: NodeRef, key: &str) -> NodeRef {
        ses_codes::values_of(self.w.graph.as_ref(), &project)
            .unwrap()
            .into_iter()
            .find(|v| v.key == key)
            .unwrap()
            .node
    }
}

fn footing() -> NewNode {
    NewNode {
        method: "test.footing".into(),
        title: String::new(),
        input: None,
        links: None,
        ..NewNode::default()
    }
}

#[test]
fn new_calcs_link_unique_values_and_copy_them_in_converted() {
    let l = Linked::new();
    let eng = l.w.person(&[Role::Engineer]);
    let project = l.w.project(&[&eng]);
    l.values(
        project,
        &[
            ("material/fc", "concrete.fc", 3.0, "ksi"),
            ("surface/roof/dead", "load.dead", 15.0, "psf"),
            ("surface/floor/dead", "load.dead", 10.0, "psf"),
        ],
    );
    let calc = l.store.create(&eng, project, footing()).unwrap();
    // f'c had one candidate: linked, 3 ksi read as 3000 psi.
    assert_eq!(calc.input["mat"]["fc"], json!(3000.0));
    assert_eq!(calc.result["y"], json!(3.0));
    let fc = calc.links.iter().find(|x| x.field == "/mat/fc").unwrap();
    assert_eq!(fc.value, Some(l.value(project, "material/fc")));
    assert_eq!(fc.value_now, Some(3000.0));
    // Two dead loads: ambiguous, left for the engineer.
    assert_eq!(
        calc.links
            .iter()
            .find(|x| x.field == "/load")
            .unwrap()
            .value,
        None
    );
    // The link is also a calc.input edge, so "what reads f'c?" is a walk.
    let deps = crate::dependents(l.w.graph.as_ref(), l.value(project, "material/fc")).unwrap();
    assert_eq!(deps, vec![(calc.id, 1)]);
}

#[test]
fn only_the_linked_value_moving_makes_the_calc_stale() {
    let l = Linked::new();
    let eng = l.w.person(&[Role::Engineer]);
    let project = l.w.project(&[&eng]);
    let vals = |fc: f64, v: f64| {
        l.values(
            project,
            &[
                ("material/fc", "concrete.fc", fc, "psi"),
                ("wind/v", "wind.basic_speed", v, "mph"),
            ],
        )
    };
    vals(2500.0, 110.0);
    let calc = l.store.create(&eng, project, footing()).unwrap();
    assert!(!calc.stale);

    vals(2500.0, 120.0); // wind moved; this calc never read it
    assert!(!l.store.get(&eng, calc.id).unwrap().stale);

    vals(3000.0, 120.0); // f'c moved
    let now = l.store.get(&eng, calc.id).unwrap();
    assert!(now.stale);
    assert!(
        now.links
            .iter()
            .find(|x| x.field == "/mat/fc")
            .unwrap()
            .stale
    );
    assert_eq!(
        now.input["mat"]["fc"],
        json!(2500.0),
        "the calc keeps what it read"
    );

    // Saving re-reads the linked value, whatever the form sent for it.
    let saved = l
        .store
        .save(
            &eng,
            calc.id,
            SaveNode {
                exprs: Default::default(),
                title: String::new(),
                input: json!({ "mat": { "fc": 1.0 }, "load": 2.0 }),
            },
            ExpectVersion::default(),
        )
        .unwrap();
    assert!(!saved.stale);
    assert_eq!(saved.input["mat"]["fc"], json!(3000.0));
    assert_eq!(saved.input["load"], json!(2.0));
}

#[test]
fn links_are_typed_by_concept_and_kept_inside_the_project() {
    let l = Linked::new();
    let eng = l.w.person(&[Role::Engineer]);
    let project = l.w.project(&[&eng]);
    let other = l.w.project(&[&eng]);
    l.values(
        project,
        &[
            ("wind/v", "wind.basic_speed", 110.0, "mph"),
            ("surface/roof/dead", "load.dead", 15.0, "psf"),
            ("surface/floor/dead", "load.dead", 10.0, "psf"),
        ],
    );
    l.values(other, &[("surface/roof/dead", "load.dead", 99.0, "psf")]);
    let calc = l.store.create(&eng, project, footing()).unwrap();
    let set = |field: &str, value: Option<NodeRef>| {
        l.store.set_links(
            &eng,
            calc.id,
            SetLinks {
                links: vec![LinkChoice {
                    field: field.into(),
                    value,
                }],
            },
            ExpectVersion::default(),
        )
    };
    // A wind speed is not an f'c.
    assert!(matches!(
        set("/mat/fc", Some(l.value(project, "wind/v"))),
        Err(SesError::Invalid(_))
    ));
    // Another project's value is not this project's.
    assert!(matches!(
        set("/load", Some(l.value(other, "surface/roof/dead"))),
        Err(SesError::Invalid(_))
    ));
    // An input the method never declared.
    assert!(matches!(set("/nope", None), Err(SesError::Invalid(_))));

    // Picking one of the two dead loads works and recomputes.
    let floor = l.value(project, "surface/floor/dead");
    let linked = set("/load", Some(floor)).unwrap();
    assert_eq!(linked.input["load"], json!(10.0));
    assert_eq!(
        linked
            .links
            .iter()
            .find(|x| x.field == "/load")
            .unwrap()
            .value,
        Some(floor)
    );
    // Unlinking keeps the last number as a plain input.
    let unlinked = set("/load", None).unwrap();
    assert_eq!(unlinked.input["load"], json!(10.0));
    assert!(unlinked.links.iter().all(|x| x.value.is_none()));
}

#[test]
fn a_removed_value_shows_its_link_as_broken() {
    let l = Linked::new();
    let eng = l.w.person(&[Role::Engineer]);
    let project = l.w.project(&[&eng]);
    l.values(project, &[("surface/roof/dead", "load.dead", 15.0, "psf")]);
    let calc = l.store.create(&eng, project, footing()).unwrap();
    assert_eq!(calc.input["load"], json!(15.0));
    l.values(project, &[]); // the surface was deleted from the criteria
    let now = l.store.get(&eng, calc.id).unwrap();
    assert!(now.stale);
    assert_eq!(now.input["load"], json!(15.0));
}

#[test]
fn calcs_are_a_part_of_the_graph_view() {
    use ses_ports::describe::GraphSource;

    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let criteria = w.set_criteria(project, 10.0, 3);
    let node = store
        .create(&eng, project, new(json!({ "a": 5.0 })))
        .unwrap();
    let part = store.part(&eng, project).unwrap();
    let info = &part.nodes[&node.id];
    assert_eq!(info.suite, "analysis");
    assert_eq!(info.axes["check_status"].label, "OK");
    assert_eq!(info.axes["flow_order"].rank, 0);
    assert_eq!(part.links.len(), 1);
    assert_eq!(part.links[0].role("source"), Some(criteria));
    assert!(
        store
            .link_kinds()
            .iter()
            .any(|d| d.covers(&part.links[0].kind))
    );
}

/// Reads whatever JSON was bound to the diaphragm port.
struct Echo;

const ECHO_PORTS: &[Port] = &[Port::optional("diaphragm", PortKind::Json, "Diaphragm")];

impl Method for Echo {
    fn id(&self) -> &'static str {
        "test.echo"
    }
    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 0, 0)
    }
    fn name(&self) -> &'static str {
        "Echo"
    }
    fn description(&self) -> &'static str {
        "Reads a named diaphragm calc"
    }
    fn ports(&self) -> &'static [Port] {
        ECHO_PORTS
    }
    fn blank(&self) -> Value {
        json!({ "load_source": "point", "diaphragm_id": "" })
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let reaction = inputs
            .bound
            .get("diaphragm")
            .and_then(|v| v.get("reaction"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        Ok(Outcome::new(json!({ "reaction": reaction })))
    }
}

/// Stands in for a wood diaphragm: the store accepts this id as the source.
struct Source;

impl Method for Source {
    fn id(&self) -> &'static str {
        "wood_diaphragm"
    }
    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 0, 0)
    }
    fn name(&self) -> &'static str {
        "Diaphragm"
    }
    fn description(&self) -> &'static str {
        "A stand-in diaphragm result"
    }
    fn blank(&self) -> Value {
        json!({ "reaction": 0.0 })
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let reaction = inputs
            .value
            .get("reaction")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        Ok(Outcome::new(json!({
            "reaction": reaction,
            "lines": [{ "label": "A", "reaction_lb": reaction, "governing": "0.7E (flexible)" }]
        })))
    }
}

#[test]
fn a_named_diaphragm_is_read_and_the_wall_goes_stale_when_it_changes() {
    let w = World::new();
    let registry = Registry::new().with(Echo).with(Source);
    let store = CalcStore::new(w.graph.clone(), Arc::new(registry), w.feed.clone())
        .with_source(Arc::new(Criteria(w.graph.clone())));
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);

    let source = store
        .create(
            &eng,
            project,
            NewNode {
                method: "wood_diaphragm".into(),
                title: "Roof".into(),
                input: Some(json!({ "reaction": 12.0 })),
                links: None,
                ..NewNode::default()
            },
        )
        .unwrap();
    let wall = store
        .create(
            &eng,
            project,
            NewNode {
                method: "test.echo".into(),
                title: "Wall".into(),
                input: Some(json!({
                    "load_source": "diaphragm",
                    "diaphragm_id": source.id.to_string(),
                })),
                links: None,
                ..NewNode::default()
            },
        )
        .unwrap();
    assert_eq!(wall.result["reaction"], json!(12.0));
    let binding = wall
        .bindings
        .iter()
        .find(|b| b.port == "diaphragm")
        .unwrap();
    assert_eq!(binding.source, Some(source.id));
    assert!(!wall.stale);
    assert!(used_as_input(w.graph.as_ref(), &source.id).unwrap());

    store
        .save(
            &eng,
            source.id,
            SaveNode {
                exprs: Default::default(),
                title: "Roof".into(),
                input: json!({ "reaction": 20.0 }),
            },
            ExpectVersion::default(),
        )
        .unwrap();
    let stale = store.get(&eng, wall.id).unwrap();
    assert!(stale.stale);

    let fresh = store
        .save(
            &eng,
            wall.id,
            SaveNode {
                exprs: Default::default(),
                title: "Wall".into(),
                input: json!({
                    "load_source": "diaphragm",
                    "diaphragm_id": source.id.to_string(),
                }),
            },
            ExpectVersion::default(),
        )
        .unwrap();
    assert_eq!(fresh.result["reaction"], json!(20.0));
    assert!(!fresh.stale);
}

// --- checks of things (system-core step 7) ---------------------------------

/// A method that reads one span, ft.
struct Span;

impl Method for Span {
    fn id(&self) -> &'static str {
        "test.span"
    }
    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 0, 0)
    }
    fn name(&self) -> &'static str {
        "Span"
    }
    fn description(&self) -> &'static str {
        "Reads a span"
    }
    fn blank(&self) -> Value {
        json!({ "span_ft": 0.0 })
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let span = inputs.value["span_ft"].as_f64().unwrap_or(0.0);
        Ok(Outcome::new(json!({ "span_ft": span })).passes(span < 20.0))
    }
}

fn ft(v: f64) -> ses_units::Length {
    ses_units::Length::from_in_f64(v * 12.0)
}

/// A wall with a 6' and a 3' opening, a header over each with 3" bearing.
/// Each thing's `key` property names it for the test.
fn two_openings(w: &World, eng: &Principal, project: NodeRef) -> ses_system_store::Saved {
    use ses_system::{Body, Constraint, Level, Meaning, Model, Thing, ThingId};
    use ses_units::Length;
    let mut wall = Thing::new("new:wall", "wall", Level::System);
    wall.body = Body::new_box(ft(20.0), Length::inches(6), ft(9.0));
    let mut things = vec![wall];
    for (k, width) in [("1", 6.0), ("2", 3.0)] {
        let mut gap = Thing::new(
            ThingId::new(format!("new:o{k}")),
            "void/opening",
            Level::Element,
        );
        gap.parent = Some(ThingId::new("new:wall"));
        gap.body = Body::new_box(ft(width), Length::inches(6), ft(7.0));
        let mut over = Thing::new(
            ThingId::new(format!("new:h{k}")),
            "member/beam/header",
            Level::Element,
        );
        over.parent = Some(ThingId::new("new:wall"));
        over.props.insert("bearing".into(), "3\"".into());
        over.rels.push(Constraint {
            meaning: Meaning::Along,
            own_face: String::new(),
            to: ThingId::new(format!("new:o{k}")),
            face: String::new(),
            offset: Length::ZERO,
            locked: false,
            said: Default::default(),
        });
        things.push(gap);
        things.push(over);
    }
    for t in &mut things {
        let key = t.id.as_str().trim_start_matches("new:").to_string();
        t.props.insert("key".into(), key);
    }
    let model = Model { things };
    let root = ThingId::new("new:wall");
    ses_system_store::Store::new(w.graph.as_ref())
        .save(eng, project, 0, Some(&root), &model, &[])
        .unwrap()
}

#[test]
fn a_header_span_is_its_opening_plus_bearing_and_only_its_check_goes_stale() {
    let w = World::new();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let saved = two_openings(&w, &eng, project);
    let node = |key: &str| -> NodeRef {
        saved
            .model
            .things
            .iter()
            .find(|t| t.props["key"] == key)
            .unwrap()
            .id
            .as_str()
            .parse()
            .unwrap()
    };
    let (h1, h2) = (node("h1"), node("h2"));
    let store = CalcStore::new(
        w.graph.clone(),
        Arc::new(Registry::new().with(Span)),
        w.feed.clone(),
    )
    .with_things(Arc::new(ses_system_store::SystemGraph::new(
        w.graph.clone(),
        "drafting",
    )));
    let check = |header: NodeRef| {
        store
            .create_check(
                &eng,
                project,
                NewCheck {
                    method: "test.span".into(),
                    title: String::new(),
                    input: None,
                    of: vec![CheckOf {
                        thing: header,
                        role: "header".into(),
                    }],
                    reads: vec![ThingInput {
                        field: "/span_ft".into(),
                        thing: header,
                        reading: "span".into(),
                        unit: "ft".into(),
                        low: false,
                    }],
                },
            )
            .unwrap()
    };
    let c1 = check(h1);
    let c2 = check(h2);
    // Span = opening + bearing: 6' + 3" and 3' + 3".
    assert_eq!(c1.input["span_ft"], json!(6.25));
    assert_eq!(c2.input["span_ft"], json!(3.25));
    assert!(!c1.stale && !c2.stale);
    // Each header finds its own check.
    let of1 = store.checks_of(&eng, h1).unwrap();
    assert_eq!(of1.iter().map(|c| c.id).collect::<Vec<_>>(), vec![c1.id]);

    // Widen the first opening: only the first header's check goes stale.
    let mut model = saved.model.clone();
    let o1 = model
        .things
        .iter_mut()
        .find(|t| t.props["key"] == "o1")
        .unwrap();
    o1.body = ses_system::Body::new_box(ft(8.0), ses_units::Length::inches(6), ft(7.0));
    ses_system_store::Store::new(w.graph.as_ref())
        .save(
            &eng,
            project,
            saved.revision,
            saved.root.as_ref(),
            &model,
            &[],
        )
        .unwrap();
    assert!(store.get(&eng, c1.id).unwrap().stale);
    assert!(!store.get(&eng, c2.id).unwrap().stale);
    // Saving it again reads the new span and is current.
    let again = store
        .save(
            &eng,
            c1.id,
            save(c1.input.clone()),
            ExpectVersion::default(),
        )
        .unwrap();
    assert_eq!(again.input["span_ft"], json!(8.25));
    assert!(!again.stale);
}

#[test]
fn applying_a_type_makes_a_check_slot_that_a_check_fills() {
    let w = World::new();
    w.graph.declare(&[spaces::KIND_LIBRARY]).unwrap();
    ses_system::import_seeds(w.graph.as_ref()).unwrap();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let saved = two_openings(&w, &eng, project);
    let id = |key: &str| {
        saved
            .model
            .things
            .iter()
            .find(|t| t.props["key"] == key)
            .unwrap()
            .id
            .clone()
    };
    let t = ses_system::Type {
        id: "wall-test".into(),
        name: "Wall".into(),
        stand_ins: vec![],
        roles: vec![ses_system::Role {
            name: "$header".into(),
            kind: ses_system::KindRef::new("member/beam"),
            makes: String::new(),
            checked_by: Some("test.span".into()),
            feeds: vec![],
        }],
        checked: false,
    };
    ses_system_store::types::save_type(w.graph.as_ref(), &t).unwrap();
    let store_sys = ses_system_store::Store::new(w.graph.as_ref());
    ses_system_store::types::apply(
        &store_sys,
        w.graph.as_ref(),
        &eng,
        project,
        saved.revision,
        "wall-test",
        &id("wall"),
        &[(id("h1"), "$header".into())],
    )
    .unwrap();
    let store = CalcStore::new(
        w.graph.clone(),
        Arc::new(Registry::new().with(Span)),
        w.feed.clone(),
    )
    .with_things(Arc::new(ses_system_store::SystemGraph::new(
        w.graph.clone(),
        "drafting",
    )));
    let h1: NodeRef = id("h1").as_str().parse().unwrap();
    let slots = store.slots(&eng, project).unwrap();
    assert_eq!(slots.len(), 1, "only h1 plays a checked role");
    assert_eq!((slots[0].thing, slots[0].check), (h1, None));
    let c = store
        .create_check(
            &eng,
            project,
            NewCheck {
                method: "test.span".into(),
                title: String::new(),
                input: None,
                of: vec![CheckOf {
                    thing: h1,
                    role: "$header".into(),
                }],
                reads: vec![ThingInput {
                    field: "/span_ft".into(),
                    thing: h1,
                    reading: "span".into(),
                    unit: "ft".into(),
                    low: false,
                }],
            },
        )
        .unwrap();
    let slots = store.slots(&eng, project).unwrap();
    assert_eq!((slots[0].check, slots[0].stale), (Some(c.id), false));
}

#[test]
fn a_wall_stud_check_reads_the_stud_height_and_fails_when_the_wall_grows() {
    use ses_system::{Body, Level, Model, Thing, ThingId};
    use ses_units::Length;
    let w = World::new();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let model = |h: f64, ids: Option<(&ThingId, &ThingId)>| {
        let mut wall = Thing::new(ThingId::new("new:wall"), "wall", Level::System);
        wall.body = Body::new_box(ft(20.0), Length::inches(6), ft(h));
        let mut stud = Thing::new(
            ThingId::new("new:stud"),
            "member/column/stud",
            Level::Element,
        );
        stud.parent = Some(ThingId::new("new:wall"));
        stud.body = Body::new_box(Length::inches(2), Length::inches(6), ft(h));
        if let Some((a, b)) = ids {
            wall.id = a.clone();
            stud.id = b.clone();
            stud.parent = Some(a.clone());
        }
        Model {
            things: vec![wall, stud],
        }
    };
    let sys = ses_system_store::Store::new(w.graph.as_ref());
    let root = ThingId::new("new:wall");
    let saved = sys
        .save(&eng, project, 0, Some(&root), &model(9.0, None), &[])
        .unwrap();
    let by_kind = |k: &str| {
        saved
            .model
            .things
            .iter()
            .find(|t| t.kind.as_str() == k)
            .unwrap()
            .id
            .clone()
    };
    let (wall, stud) = (by_kind("wall"), by_kind("member/column/stud"));
    let store = CalcStore::new(
        w.graph.clone(),
        Arc::new(Registry::new().with(calc_members::WallStudCalc)),
        w.feed.clone(),
    )
    .with_things(Arc::new(ses_system_store::SystemGraph::new(
        w.graph.clone(),
        "drafting",
    )));
    let node: NodeRef = stud.as_str().parse().unwrap();
    let c = store
        .create_check(
            &eng,
            project,
            NewCheck {
                method: "wall_stud".into(),
                title: String::new(),
                input: Some(json!({ "sds": 0.0 })),
                of: vec![CheckOf {
                    thing: node,
                    role: "stud".into(),
                }],
                reads: vec![ThingInput {
                    field: "/height_ft".into(),
                    thing: node,
                    reading: "size.z".into(),
                    unit: "ft".into(),
                    low: false,
                }],
            },
        )
        .unwrap();
    assert_eq!(c.input["height_ft"], json!(9.0));
    let tall = c.result["max_height_ft"].as_f64().unwrap();
    assert!(
        c.result["passes"] == json!(true) && tall > 9.0 && tall < 30.0,
        "{}",
        c.result
    );
    // The drafter raises the wall past what a 2x6 can do: the check goes
    // stale, and re-running it reads the new height and fails.
    sys.save(
        &eng,
        project,
        saved.revision,
        saved.root.as_ref(),
        &model(30.0, Some((&wall, &stud))),
        &[],
    )
    .unwrap();
    assert!(store.get(&eng, c.id).unwrap().stale);
    let again = store
        .save(&eng, c.id, save(c.input.clone()), ExpectVersion::default())
        .unwrap();
    assert_eq!(again.input["height_ft"], json!(30.0));
    assert_eq!(again.result["passes"], json!(false));
}

/// A porch: two beams on three posts, each post on a footing. The flows
/// come from the library's rules (bears on makes force flow down).
fn porch(w: &World, eng: &Principal, project: NodeRef) -> std::collections::BTreeMap<String, NodeRef> {
    use ses_system::{Constraint, Level, Meaning, Model, Thing, ThingId};
    use ses_units::Length;
    let on = |to: &str| Constraint {
        meaning: Meaning::BearsOn,
        own_face: String::new(),
        to: ThingId::new(format!("new:{to}")),
        face: String::new(),
        offset: Length::ZERO,
        locked: false,
        said: Default::default(),
    };
    let thing = |key: &str, kind: &str, rests_on: &[&str]| {
        let mut t = Thing::new(ThingId::new(format!("new:{key}")), kind, Level::Element);
        t.parent = Some(ThingId::new("new:porch"));
        t.rels = rests_on.iter().map(|k| on(k)).collect();
        t.props.insert("key".into(), key.into());
        t
    };
    let mut root = Thing::new(ThingId::new("new:porch"), "system", Level::System);
    root.props.insert("key".into(), "porch".into());
    let model = Model {
        things: vec![
            root,
            thing("b1", "member/beam", &["p1", "p2"]),
            thing("b2", "member/beam", &["p2", "p3"]),
            thing("p1", "member/column", &["f1"]),
            thing("p2", "member/column", &["f2"]),
            thing("p3", "member/column", &["f3"]),
            thing("f1", "support/footing", &[]),
            thing("f2", "support/footing", &[]),
            thing("f3", "support/footing", &[]),
        ],
    };
    let flows = ses_system::derive_flows(&model, &ses_system::builtin_flow_rules().unwrap());
    assert_eq!(flows.len(), 5, "two beams and three posts each pass force on");
    let saved = ses_system_store::Store::new(w.graph.as_ref())
        .save(eng, project, 0, Some(&ThingId::new("new:porch")), &model, &flows)
        .unwrap();
    saved
        .model
        .things
        .iter()
        .map(|t| (t.props["key"].clone(), t.id.as_str().parse().unwrap()))
        .collect()
}

fn flow_store(w: &World) -> CalcStore {
    CalcStore::new(
        w.graph.clone(),
        Arc::new(
            Registry::new()
                .with(calc_members::BeamCalc)
                .with(calc_members::ColumnCalc)
                .with(calc_members::FoundationCalc),
        ),
        w.feed.clone(),
    )
    .with_things(Arc::new(ses_system_store::SystemGraph::new(w.graph.clone(), "drafting")))
}

fn loads_in(c: &CalcNodeDto) -> ses_check::CaseLoads {
    serde_json::from_value(c.input["loads"].clone()).unwrap()
}

#[test]
fn a_porch_footing_carries_the_sum_of_its_post_reactions_and_a_snow_change_reruns_in_waves() {
    use calc_members::beam::BeamInput;
    use ses_check::LoadCase;
    let w = World::new();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let at = porch(&w, &eng, project);
    let store = flow_store(&w);
    let check = |key: &str, method: &str, input: Option<Value>, flow: bool| {
        let thing = at[key];
        store
            .create_check(
                &eng,
                project,
                NewCheck {
                    method: method.into(),
                    title: key.into(),
                    input,
                    of: vec![CheckOf { thing, role: key.into() }],
                    reads: if flow {
                        vec![ThingInput {
                            field: "/loads".into(),
                            thing,
                            reading: "flow.force".into(),
                            unit: String::new(),
                            low: false,
                        }]
                    } else {
                        vec![]
                    },
                },
            )
            .unwrap()
    };
    let beam = |span: f64, snow: f64| {
        serde_json::to_value(BeamInput {
            span_ft: span,
            tributary_ft: 8.0,
            dead: 15.0,
            live: 0.0,
            snow,
            roof_live: 0.0,
            unbraced_ft: 0.0,
            line_loads: false,
            asce7: String::new(),
        })
        .unwrap()
    };
    // Upstream first, so each check finds what flows into it.
    let b1 = check("b1", "beam", Some(beam(10.0, 30.0)), false);
    let b2 = check("b2", "beam", Some(beam(14.0, 30.0)), false);
    let p: Vec<_> = ["p1", "p2", "p3"].iter().map(|k| check(k, "column", None, true)).collect();
    let f: Vec<_> = ["f1", "f2", "f3"].iter().map(|k| check(k, "foundation", None, true)).collect();
    let reaction = |c: &CalcNodeDto, case| {
        serde_json::from_value::<ses_check::CaseLoads>(c.result["link"].clone()).unwrap().axial(case)
    };
    // The middle post takes one end of each beam; its footing takes the post.
    let (d1, d2) = (reaction(&b1, LoadCase::Dead), reaction(&b2, LoadCase::Dead));
    assert!((d1 - 15.0 * 8.0 * 10.0 / 2.0).abs() < 1e-9);
    assert!((loads_in(&p[1]).axial(LoadCase::Dead) - (d1 + d2)).abs() < 1e-9);
    assert!((loads_in(&f[1]).axial(LoadCase::Dead) - (d1 + d2)).abs() < 1e-9);
    assert!((loads_in(&f[0]).axial(LoadCase::Dead) - d1).abs() < 1e-9);
    assert!((loads_in(&f[2]).axial(LoadCase::Dead) - d2).abs() < 1e-9);
    assert!(p.iter().chain(&f).all(|c| !c.stale));

    // More snow on the first beam: everything below it is stale, down to
    // the footings, and nothing under the second beam alone.
    store.save(&eng, b1.id, save(beam(10.0, 50.0)), ExpectVersion::default()).unwrap();
    let stale = |c: &CalcNodeDto| store.get(&eng, c.id).unwrap().stale;
    assert!(stale(&p[0]) && stale(&p[1]) && stale(&f[0]) && stale(&f[1]));
    assert!(!stale(&p[2]) && !stale(&f[2]) && !stale(&b2));

    // One run, in waves: posts together, then footings together.
    let run = store.run_flows(&eng, project).unwrap();
    assert!(run.failed.is_empty() && run.loops.is_empty(), "{run:?}");
    let mut posts = vec![p[0].id, p[1].id];
    posts.sort();
    let mut footings = vec![f[0].id, f[1].id];
    footings.sort();
    assert_eq!(run.waves, vec![posts, footings]);
    assert!(p.iter().chain(&f).all(|c| !stale(c)));
    let s1 = reaction(&store.get(&eng, b1.id).unwrap(), LoadCase::Snow);
    let s2 = reaction(&b2, LoadCase::Snow);
    assert!((s1 - 50.0 * 8.0 * 10.0 / 2.0).abs() < 1e-9);
    let f2 = store.get(&eng, f[1].id).unwrap();
    assert!((loads_in(&f2).axial(LoadCase::Snow) - (s1 + s2)).abs() < 1e-9);
    // Nothing left to run.
    assert_eq!(store.run_flows(&eng, project).unwrap().waves, Vec::<Vec<NodeRef>>::new());
}

#[test]
fn a_check_whose_upstream_is_not_checked_yet_stays_stale() {
    let w = World::new();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let at = porch(&w, &eng, project);
    let store = flow_store(&w);
    let post = store
        .create_check(
            &eng,
            project,
            NewCheck {
                method: "column".into(),
                title: String::new(),
                input: None,
                of: vec![CheckOf { thing: at["p1"], role: "post".into() }],
                reads: vec![ThingInput {
                    field: "/loads".into(),
                    thing: at["p1"],
                    reading: "flow.force".into(),
                    unit: String::new(),
                    low: false,
                }],
            },
        )
        .unwrap();
    assert!(post.stale, "b1 has no check, so p1's load is not known");
    assert_eq!(loads_in(&post).loads, vec![]);
}

#[test]
fn walls_on_a_grid_line_share_its_diaphragm_force_by_length() {
    use calc_wood_lateral::{WoodDiaphragm, WoodDiaphragmInput, WoodShearwall};
    use ses_system::{Body, Constraint, Level, Meaning, Model, Thing, ThingId};
    use ses_units::Length;
    let w = World::new();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    // A roof diaphragm on two grid lines: two walls on A (10 and 20 ft),
    // one on B. Each wall braces the roof at its line.
    let mut house = Thing::new(ThingId::new("new:house"), "building", Level::System);
    house.props.insert("key".into(), "house".into());
    let mut roof = Thing::new(ThingId::new("new:roof"), "roof", Level::System);
    roof.parent = Some(ThingId::new("new:house"));
    roof.props.insert("key".into(), "roof".into());
    let mut things = vec![house, roof];
    for (key, line, len) in [("w1", "A", 10.0), ("w2", "A", 20.0), ("w3", "B", 16.0)] {
        let mut t = Thing::new(ThingId::new(format!("new:{key}")), "wall", Level::System);
        t.parent = Some(ThingId::new("new:house"));
        t.body = Body::new_box(ft(len), Length::inches(6), ft(9.0));
        t.props.insert("key".into(), key.into());
        t.rels.push(Constraint {
            meaning: Meaning::Braces,
            own_face: String::new(),
            to: ThingId::new("new:roof"),
            face: line.into(),
            offset: Length::ZERO,
            locked: false,
            said: Default::default(),
        });
        things.push(t);
    }
    let model = Model { things };
    let flows = ses_system::derive_flows(&model, &ses_system::builtin_flow_rules().unwrap());
    assert_eq!(flows.len(), 1, "one lateral flow, roof to three walls");
    let sys = ses_system_store::Store::new(w.graph.as_ref());
    let saved = sys.save(&eng, project, 0, Some(&ThingId::new("new:house")), &model, &flows).unwrap();
    let at: std::collections::BTreeMap<String, NodeRef> = saved
        .model
        .things
        .iter()
        .map(|t| (t.props["key"].clone(), t.id.as_str().parse().unwrap()))
        .collect();
    let store = CalcStore::new(
        w.graph.clone(),
        Arc::new(Registry::new().with(WoodDiaphragm).with(WoodShearwall)),
        w.feed.clone(),
    )
    .with_things(Arc::new(ses_system_store::SystemGraph::new(w.graph.clone(), "drafting")));
    let check = |key: &str, method: &str, input: Option<Value>, reads: Vec<(&str, &str)>| {
        store
            .create_check(
                &eng,
                project,
                NewCheck {
                    method: method.into(),
                    title: key.into(),
                    input,
                    of: vec![CheckOf { thing: at[key], role: key.into() }],
                    reads: reads
                        .into_iter()
                        .map(|(field, reading)| ThingInput {
                            field: field.into(),
                            thing: at[key],
                            reading: reading.into(),
                            unit: "ft".into(),
                            low: false,
                        })
                        .collect(),
                },
            )
            .unwrap()
    };
    // 120 plf wind and 80 plf seismic over 40 ft, flexible: 2,400 lb wind
    // and 1,600 lb seismic into each line.
    let dia = |p_psf: f64| {
        let mut i = WoodDiaphragmInput::default();
        i.wind[0].p_psf = p_psf;
        serde_json::to_value(i).unwrap()
    };
    let roof = check("roof", "wood_diaphragm", Some(dia(20.0)), vec![]);
    let lateral = vec![
        ("/length_ft", "size.x"),
        ("/wind_lb", "flow.lateral/wind_lb"),
        ("/seismic_lb", "flow.lateral/seismic_lb"),
    ];
    let wall: Vec<_> = ["w1", "w2", "w3"]
        .iter()
        .map(|k| check(k, "wood_shearwall", None, lateral.clone()))
        .collect();
    let num = |c: &CalcNodeDto, f: &str| c.input[f].as_f64().unwrap();
    assert!((num(&wall[0], "wind_lb") - 2400.0 / 3.0).abs() < 1e-6, "{}", wall[0].input);
    assert!((num(&wall[1], "wind_lb") - 2400.0 * 2.0 / 3.0).abs() < 1e-6);
    assert!((num(&wall[2], "wind_lb") - 2400.0).abs() < 1e-6);
    assert!((num(&wall[0], "seismic_lb") - 1600.0 / 3.0).abs() < 1e-6);
    assert_eq!(num(&wall[1], "length_ft"), 20.0);
    assert!(wall.iter().all(|c| !c.stale));

    // Twice the wind on the roof: all three walls are stale, and one run
    // brings them current together.
    store.save(&eng, roof.id, save(dia(40.0)), ExpectVersion::default()).unwrap();
    assert!(wall.iter().all(|c| store.get(&eng, c.id).unwrap().stale));
    let run = store.run_flows(&eng, project).unwrap();
    let mut ids: Vec<_> = wall.iter().map(|c| c.id).collect();
    ids.sort();
    assert_eq!(run.waves, vec![ids]);
    let w3 = store.get(&eng, wall[2].id).unwrap();
    assert!((num(&w3, "wind_lb") - 4800.0).abs() < 1e-6);

    // Lengthening w1 changes how line A splits, so both walls on A go
    // stale and the wall on B does not.
    let mut model = saved.model.clone();
    let w1 = model.things.iter_mut().find(|t| t.props["key"] == "w1").unwrap();
    w1.body = Body::new_box(ft(20.0), Length::inches(6), ft(9.0));
    let flows = saved.flows.clone();
    sys.save(&eng, project, saved.revision, saved.root.as_ref(), &model, &flows).unwrap();
    assert!(store.get(&eng, wall[0].id).unwrap().stale);
    assert!(store.get(&eng, wall[1].id).unwrap().stale);
    assert!(!store.get(&eng, wall[2].id).unwrap().stale);
}

// --- one sheet per group of alike members (ADR 0049) -----------------------

/// A wall with an opening per width (ft), a header over each with 3"
/// bearing, named H1, H2, ... The headers play `$header`, which
/// `test.span` checks, fed `/span_ft` from `span`.
fn headers(w: &World, eng: &Principal, project: NodeRef, widths: &[f64]) -> Vec<NodeRef> {
    use ses_system::{Body, Constraint, Level, Meaning, Model, Thing, ThingId};
    use ses_units::Length;
    w.graph.declare(&[spaces::KIND_LIBRARY]).unwrap();
    ses_system::import_seeds(w.graph.as_ref()).unwrap();
    let mut wall = Thing::new("new:wall", "wall", Level::System);
    wall.body = Body::new_box(ft(60.0), Length::inches(6), ft(9.0));
    let mut things = vec![wall];
    for (k, width) in widths.iter().enumerate() {
        let k = k + 1;
        let mut gap = Thing::new(ThingId::new(format!("new:o{k}")), "void/opening", Level::Element);
        gap.parent = Some(ThingId::new("new:wall"));
        gap.body = Body::new_box(ft(*width), Length::inches(6), ft(7.0));
        let mut over = Thing::new(ThingId::new(format!("new:h{k}")), "member/beam/header", Level::Element);
        over.name = format!("H{k}");
        over.parent = Some(ThingId::new("new:wall"));
        over.props.insert("bearing".into(), "3\"".into());
        over.props.insert("mark".into(), format!("H{k}"));
        over.rels.push(Constraint {
            meaning: Meaning::Along,
            own_face: String::new(),
            to: ThingId::new(format!("new:o{k}")),
            face: String::new(),
            offset: Length::ZERO,
            locked: false,
            said: Default::default(),
        });
        things.push(gap);
        things.push(over);
    }
    let model = Model { things };
    let sys = ses_system_store::Store::new(w.graph.as_ref());
    let saved = sys
        .save(eng, project, 0, Some(&ThingId::new("new:wall")), &model, &[])
        .unwrap();
    let t = ses_system::Type {
        id: "wall-test".into(),
        name: "Wall".into(),
        stand_ins: vec![],
        roles: vec![ses_system::Role {
            name: "$header".into(),
            kind: ses_system::KindRef::new("member/beam"),
            makes: String::new(),
            checked_by: Some("test.span".into()),
            feeds: vec![ses_system::Feed {
                input: "/span_ft".into(),
                source: "span".into(),
                worst: ses_system::Worst::High,
            }],
        }],
        checked: false,
    };
    ses_system_store::types::save_type(w.graph.as_ref(), &t).unwrap();
    let by_name = |name: &str| {
        saved
            .model
            .things
            .iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
            .clone()
    };
    let wall_id = saved
        .model
        .things
        .iter()
        .find(|t| t.kind.as_str() == "wall")
        .unwrap()
        .id
        .clone();
    let plays: Vec<_> = (1..=widths.len())
        .map(|k| (by_name(&format!("H{k}")), "$header".to_string()))
        .collect();
    ses_system_store::types::apply(&sys, w.graph.as_ref(), eng, project, saved.revision, "wall-test", &wall_id, &plays)
        .unwrap();
    (1..=widths.len())
        .map(|k| by_name(&format!("H{k}")).as_str().parse().unwrap())
        .collect()
}

fn sheet_store(w: &World) -> CalcStore {
    CalcStore::new(w.graph.clone(), Arc::new(Registry::new().with(Span)), w.feed.clone()).with_things(
        Arc::new(ses_system_store::SystemGraph::new(w.graph.clone(), "drafting")),
    )
}

/// Set the width of opening `k` (1-based).
fn widen(w: &World, eng: &Principal, project: NodeRef, k: usize, width: f64) {
    let sys = ses_system_store::Store::new(w.graph.as_ref());
    let saved = sys.load(eng, project).unwrap();
    let mut model = saved.model.clone();
    // Openings are the things the k-th header runs along.
    let header = model.things.iter().find(|t| t.name == format!("H{k}")).unwrap().clone();
    let gap = header.rels[0].to.clone();
    let o = model.things.iter_mut().find(|t| t.id == gap).unwrap();
    o.body = ses_system::Body::new_box(ft(width), ses_units::Length::inches(6), ft(7.0));
    sys.save(eng, project, saved.revision, saved.root.as_ref(), &model, &saved.flows)
        .unwrap();
}

#[test]
fn alike_members_share_one_sheet_fed_the_worst_span() {
    let w = World::new();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    // Spans with bearing: 6.25, 6.0, 3.25, 3.25, 5.0 ft.
    let h = headers(&w, &eng, project, &[6.0, 5.75, 3.0, 3.0, 4.75]);
    let store = sheet_store(&w);

    let plan = store.sheet_plan(&eng, project).unwrap();
    let groups: Vec<Vec<NodeRef>> = plan
        .sheets
        .iter()
        .map(|s| s.members.iter().map(|m| m.thing).collect())
        .collect();
    // 10%: 6.25 covers 6.0 (4% less) but not 5.0 (20% less).
    assert_eq!(groups, vec![vec![h[0], h[1]], vec![h[4]], vec![h[2], h[3]]]);
    assert!(plan.sheets.iter().all(|s| s.change == SheetChange::New));
    assert_eq!(plan.sheets[0].envelope[0].value, 6.25);
    assert_eq!(plan.sheets[0].envelope[0].governing, h[0]);
    assert_eq!(plan.sheets[0].envelope[0].unit, "ft");
    assert_eq!(plan.sheets[0].title, "header: H1, H2");

    let run = store.make_sheets(&eng, project).unwrap();
    assert_eq!((run.created.len(), run.passes), (3, 1));
    // Every slot is filled, and each member finds its group's sheet.
    let slots = store.slots(&eng, project).unwrap();
    assert!(slots.iter().all(|s| s.check.is_some() && !s.stale));
    let sheet = store.checks_of(&eng, h[1]).unwrap();
    assert_eq!(sheet.len(), 1);
    assert_eq!(sheet[0].input["span_ft"], json!(6.25), "H2's sheet is fed H1's span");
    assert_eq!(store.checks_of(&eng, h[0]).unwrap()[0].id, sheet[0].id);
    // The sheet lists what it covers, governing first.
    let covers = store.covers(&eng, sheet[0].id).unwrap();
    assert!(covers.grouped);
    let names: Vec<_> = covers.members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, vec!["H1", "H2"]);
    assert_eq!(covers.members[0].governs, vec!["/span_ft".to_string()]);
    // Nothing more to do.
    assert!(store.sheet_plan(&eng, project).unwrap().settled());
    assert_eq!(store.make_sheets(&eng, project).unwrap().passes, 0);

    // H2 grows past H1: the shared sheet goes stale (it reads H2 too), and
    // H2 now governs it, at 7.25 ft; H1 is more than 10% shorter and
    // leaves for a sheet of its own, which starts from the old inputs.
    widen(&w, &eng, project, 2, 7.0);
    assert!(store.get(&eng, sheet[0].id).unwrap().stale);
    let plan = store.sheet_plan(&eng, project).unwrap();
    let first = &plan.sheets[0];
    assert_eq!(first.members.iter().map(|m| m.thing).collect::<Vec<_>>(), vec![h[1]]);
    assert_eq!((first.change, first.check), (SheetChange::Change, Some(sheet[0].id)));
    let run = store.make_sheets(&eng, project).unwrap();
    assert_eq!((run.created.len(), run.changed.len(), run.retired.len()), (1, 1, 0));
    let moved = store.get(&eng, sheet[0].id).unwrap();
    assert_eq!(moved.input["span_ft"], json!(7.25));
    assert_eq!(moved.title, "header: H2", "an automatic title follows its members");
    assert!(!moved.stale);
    let h1 = store.checks_of(&eng, h[0]).unwrap();
    assert_eq!(h1.len(), 1);
    assert_ne!(h1[0].id, sheet[0].id);
    assert_eq!(h1[0].input["span_ft"], json!(6.25));
}

#[test]
fn a_sheet_made_by_hand_is_left_alone_and_the_rule_is_adjustable() {
    let w = World::new();
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let h = headers(&w, &eng, project, &[6.0, 5.75, 3.0]);
    let store = sheet_store(&w);
    let hand = store
        .create_check(
            &eng,
            project,
            NewCheck {
                method: "test.span".into(),
                title: "My H1".into(),
                input: None,
                of: vec![CheckOf {
                    thing: h[0],
                    role: "$header".into(),
                }],
                reads: vec![ThingInput {
                    field: "/span_ft".into(),
                    thing: h[0],
                    reading: "span".into(),
                    unit: "ft".into(),
                    low: false,
                }],
            },
        )
        .unwrap();
    let plan = store.sheet_plan(&eng, project).unwrap();
    assert_eq!(plan.pinned.len(), 1);
    assert_eq!((plan.pinned[0].thing, plan.pinned[0].check), (h[0], hand.id));
    store.make_sheets(&eng, project).unwrap();
    assert_eq!(store.checks_of(&eng, h[0]).unwrap().len(), 1, "H1 keeps only its own sheet");

    // The rule starts at 10% and saves with a version check.
    let (rule, v0) = store.sheet_rule(&eng, project).unwrap();
    assert_eq!((rule.percent, rule.absolute), (10.0, 0.0));
    assert!(rule.ignore.contains(&"mark".to_string()));
    // 3.25 joins 6.0 with a 3 ft allowance on spans.
    let mut wide = rule.clone();
    wide.inputs.push(InputToleranceDto {
        input: "/span_ft".into(),
        percent: 0.0,
        absolute: 3.0,
    });
    let (_, v1) = store
        .save_sheet_rule(&eng, project, wide.clone(), ExpectVersion { version: Some(v0) })
        .unwrap();
    assert!(v1 > v0);
    assert!(store
        .save_sheet_rule(&eng, project, wide, ExpectVersion { version: Some(v0) })
        .is_err(), "a stale version is refused");
    let plan = store.sheet_plan(&eng, project).unwrap();
    assert_eq!(plan.sheets.len(), 1);
    assert_eq!(plan.sheets[0].members.len(), 2);
    assert_eq!(plan.sheets[0].change, SheetChange::Change);
    let run = store.make_sheets(&eng, project).unwrap();
    assert_eq!((run.changed.len(), run.retired.len()), (1, 1));
    assert_eq!(store.checks_of(&eng, h[2]).unwrap()[0].input["span_ft"], json!(6.0));
    let bad = SheetRuleDto {
        percent: -1.0,
        ..rule
    };
    assert!(store.save_sheet_rule(&eng, project, bad, ExpectVersion::default()).is_err());
}

#[test]
fn alternates_are_shared_option_nodes_checked_when_read() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    w.set_criteria(project, 0.0, 1);
    let a = store.create(&eng, project, new(json!({ "a": 10.0 }))).unwrap();
    let b = store.create(&eng, project, new(json!({ "a": 12.0 }))).unwrap();

    let body = SetAlternates {
        alternates: vec![json!({ "a": 20.0 }), json!({ "a": 60.0 }), json!({ "a": 10.0 }), json!({ "a": 20.0 })],
    };
    let got = store.set_alternates(&eng, a.id, body, ExpectVersion { version: Some(0) }).unwrap();
    // The sheet's own choice and the repeat are dropped; order is kept.
    let labels: Vec<_> = got.alternates.iter().map(|x| x.label.as_str()).collect();
    assert_eq!(labels, ["a = 20.0", "a = 60.0"]);
    assert!(got.alternates[0].passes);
    assert!(!got.alternates[1].passes, "y = 120 is over 100");
    assert_eq!(got.revision, 1);

    // A stale revision is refused.
    let stale = store.set_alternates(&eng, a.id, SetAlternates::default(), ExpectVersion { version: Some(0) });
    assert!(stale.is_err());

    // The same choice on another sheet is the same option node.
    let other = store
        .set_alternates(&eng, b.id, SetAlternates { alternates: vec![json!({ "a": 20.0 })] }, ExpectVersion::default())
        .unwrap();
    assert_eq!(other.alternates[0].option, got.alternates[0].option);
    let offers = w.graph.edges_at(&got.alternates[0].option.unwrap(), Some(kinds::OFFER_IS)).unwrap();
    assert_eq!(offers.len(), 2);

    // A field that is not a choice is refused.
    let bad = store.set_alternates(&eng, a.id, SetAlternates { alternates: vec![json!({ "b": 1 })] }, ExpectVersion::default());
    assert!(matches!(bad, Err(SesError::Invalid(_))));

    // Checked again on read: a new criteria offset fails the first one too.
    w.set_criteria(project, 70.0, 2);
    let now = store.alternates(&eng, a.id).unwrap();
    assert!(!now.alternates[0].passes, "20×2 + 70 = 110");

    // The schedule lists both sheets with their choice and alternates.
    let sched = store.schedule(&eng, project).unwrap();
    assert_eq!(sched.groups.len(), 1);
    let rows = &sched.groups[0].rows;
    assert_eq!(rows.len(), 2);
    let row_a = rows.iter().find(|r| r.calc == a.id).unwrap();
    assert_eq!(row_a.chosen, "a = 10.0");
    assert_eq!(row_a.alternates.len(), 2);

    // Deleting a sheet removes its offer, not the shared option.
    store.delete(&eng, a.id).unwrap();
    assert!(w.graph.get(&crate::store::offer_node_for_tests(a.id)).unwrap().is_none());
    assert_eq!(w.graph.edges_at(&other.alternates[0].option.unwrap(), Some(kinds::OFFER_IS)).unwrap().len(), 1);
}

#[test]
fn tries_are_shared_family_nodes_in_order() {
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    w.set_criteria(project, 0.0, 1);
    let a = store.create(&eng, project, new(json!({ "a": 10.0 }))).unwrap();
    let b = store.create(&eng, project, new(json!({ "a": 12.0 }))).unwrap();

    let none = store.tries(&eng, a.id).unwrap();
    assert!(!none.set && none.tries.is_empty());
    let lvl = json!({ "family": "scl", "scl": "lvl" });
    let sawn = json!({ "family": "sawn", "species": "Spf" });
    let got = store
        .set_tries(&eng, a.id, SetTries { tries: vec![lvl.clone(), sawn.clone(), lvl.clone()] }, ExpectVersion { version: Some(0) })
        .unwrap();
    assert!(got.set);
    assert_eq!(got.tries, vec![lvl.clone(), sawn.clone()]);
    // A stale revision is refused; an empty list is a choice too.
    assert!(store.set_tries(&eng, a.id, SetTries::default(), ExpectVersion { version: Some(0) }).is_err());
    store.set_tries(&eng, b.id, SetTries { tries: vec![lvl.clone()] }, ExpectVersion::default()).unwrap();
    // One family node, tried by both sheets.
    let family = w.graph.edges_at(&crate::store::tries_node_for_tests(a.id), Some(kinds::SIZE_TRIES)).unwrap();
    let lvl_node = family.iter().find(|e| e.attr("rank") == Some("0")).and_then(|e| e.role("family")).unwrap();
    assert_eq!(w.graph.edges_at(&lvl_node, Some(kinds::SIZE_TRIES)).unwrap().len(), 2);
    assert!(matches!(store.set_tries(&eng, a.id, SetTries { tries: vec![json!(3)] }, ExpectVersion::default()), Err(SesError::Invalid(_))));
    // Deleting a sheet removes its tries, not the shared family.
    store.delete(&eng, a.id).unwrap();
    assert!(w.graph.get(&crate::store::tries_node_for_tests(a.id)).unwrap().is_none());
    assert_eq!(w.graph.edges_at(&lvl_node, Some(kinds::SIZE_TRIES)).unwrap().len(), 1);
}

#[test]
fn a_calc_opens_into_its_page_in_the_node_editor() {
    use ses_ports::describe::GraphSource;
    let w = World::new();
    let store = w.store(2);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    w.set_criteria(project, 5.0, 1);
    let calc = store.create(&eng, project, new(json!({ "x": 4.0 }))).unwrap();
    let page = store.page(&eng, calc.id).unwrap().expect("the toy method has a page");
    assert!(page.page.problems().is_empty(), "{:?}", page.page.problems());
    assert_eq!(page.checks.len(), 1);
    assert!(page.checks[0].agrees, "{:?}", page.checks[0]);
    // Inside the calc's card: one pod, nested in the calc; values and the
    // compute node nested in the pod; wires feed and make.
    let part = store.inside(&eng, project, calc.id).unwrap().expect("a part");
    let pod = crate::view::page_item(calc.id, "pod", "all");
    assert!(part.nests.contains(&(pod, calc.id)));
    let y = crate::view::page_item(calc.id, "value", "y");
    assert!(part.nests.contains(&(y, pod)));
    assert_eq!(part.nodes[&y].title, "y = 17");
    let node = crate::view::page_item(calc.id, "compute", "y");
    assert_eq!(part.nodes[&node].badge.as_ref().unwrap().text, "Formula checks");
    assert_eq!(part.links.iter().filter(|e| e.kind == kinds::PAGE_FEEDS).count(), 3);
    assert!(part.links.iter().any(|e| e.kind == kinds::PAGE_MAKES && e.role("value") == Some(y)));
    // Same ids every time, so pinned cards stay put.
    assert_eq!(store.inside(&eng, project, calc.id).unwrap().unwrap(), part);
    // The 3D editor's model of the page (ADR 0111): every node and link,
    // pods before what they hold, and a bigraph (links cross the pods).
    let all = ses_graphview::assemble(&[part.clone()]);
    let model = ses_graphview::model::model(&all, &store.link_kinds(), Some(calc.id));
    assert!(model.problems().is_empty(), "{:?}", model.problems());
    assert_eq!(model.nodes.len(), part.nodes.len());
    assert_eq!(model.links.len(), part.links.len());
    assert!(model.kinds().contains(&ses_graph3d::GraphKind::Higraph));
    let feeds = model.links.iter().find(|l| l.kind == kinds::PAGE_FEEDS).unwrap();
    assert!(feeds.directed, "feeds runs from the value to the compute node");
    // Someone outside the project sees nothing.
    let other = w.person(&[Role::Engineer]);
    assert!(store.page(&other, calc.id).is_err());
}

// --- expressions typed into number inputs (ADR 0121) -----------------------

/// `half = what was typed`; the span is named `L`.
struct HalfSpan;

impl Method for HalfSpan {
    fn id(&self) -> &'static str {
        "test.span"
    }
    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 0, 0)
    }
    fn name(&self) -> &'static str {
        "Span"
    }
    fn description(&self) -> &'static str {
        "half of a span"
    }
    fn blank(&self) -> Value {
        json!({ "span_ft": 10.0, "half_ft": 0.0 })
    }
    fn schema(&self) -> Option<ses_calc::Schema> {
        use ses_calc::schema::{Group, InputSpec, Kind};
        use ses_calc::units::Dim;
        let mut span = InputSpec::new("/span_ft", "Span", "g", Kind::number(Dim::Length, "ft"));
        span.symbol = Some("L".into());
        Some(ses_calc::Schema {
            groups: vec![Group::new("g", "Span")],
            inputs: vec![span, InputSpec::new("/half_ft", "Half", "g", Kind::number(Dim::Length, "ft"))],
            ..ses_calc::Schema::default()
        })
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let half = inputs.value.pointer("/half_ft").and_then(Value::as_f64).unwrap_or(0.0);
        Ok(Outcome::new(json!({ "half": half })))
    }
}

#[test]
fn a_saved_expression_is_worked_kept_and_an_invalid_one_refused() {
    let w = World::new();
    let store = CalcStore::new(w.graph.clone(), Arc::new(Registry::new().with(HalfSpan)), w.feed.clone());
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let calc = store
        .create(
            &eng,
            project,
            NewNode { method: "test.span".into(), title: String::new(), input: None, links: None, ..NewNode::default() },
        )
        .unwrap();

    // The server works the expression in: the method reads the number.
    let exprs: std::collections::BTreeMap<String, String> =
        [("/half_ft".to_string(), "L/2 + 6\"".to_string())].into_iter().collect();
    let saved = store
        .save(
            &eng,
            calc.id,
            SaveNode { title: "t".into(), input: json!({ "span_ft": 10.0, "half_ft": 0.0 }), exprs: exprs.clone() },
            ExpectVersion::default(),
        )
        .unwrap();
    assert!((saved.input["half_ft"].as_f64().unwrap() - 5.5).abs() < 1e-9);
    assert!((saved.result["half"].as_f64().unwrap() - 5.5).abs() < 1e-9);
    assert_eq!(saved.exprs, exprs);
    // Kept through a reload.
    assert_eq!(store.get(&eng, calc.id).unwrap().exprs, exprs);

    // A name the sheet does not have stops the save; the run keeps its
    // last good state.
    let bad: std::collections::BTreeMap<String, String> =
        [("/half_ft".to_string(), "Lspan/2".to_string())].into_iter().collect();
    let refused = store.save(
        &eng,
        calc.id,
        SaveNode { title: "t".into(), input: json!({ "span_ft": 10.0, "half_ft": 5.5 }), exprs: bad },
        ExpectVersion::default(),
    );
    match refused {
        Err(SesError::Invalid(why)) => assert!(why.contains("Half"), "{why}"),
        other => panic!("expected Invalid, got {other:?}"),
    }
    assert_eq!(store.get(&eng, calc.id).unwrap().exprs, exprs);
}

#[test]
fn a_workflow_waits_for_issued_calcs_that_are_still_current() {
    use ses_ports::SignalSource;
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    w.set_criteria(project, 10.0, 1);
    let read = |signal: &str, detail: &str| store.read(project, signal, detail).unwrap();
    // No calc proves nothing.
    assert!(!read("analysis.issued", "").met);
    let node = store.create(&eng, project, new(json!({ "a": 5.0 }))).unwrap();
    assert_eq!(read("analysis.issued", "").says, "0 of 1 issued");
    store.issue(&eng, node.id, IssueBody { issued: true }).unwrap();
    let s = read("analysis.issued", "");
    assert!(s.met && s.proof[0].node == node.id);
    assert!(!read("analysis.issued", "no such name").met);
    // The criteria move on: issued, but not on today's numbers.
    w.set_criteria(project, 20.0, 2);
    assert!(!read("analysis.issued", "").met);
    assert_eq!(store.title(node.id).unwrap(), Some(node.title));
    assert_eq!(store.title(project).unwrap(), None);
}

#[test]
fn a_reviewer_reads_what_changed_on_a_calc() {
    use ses_ports::SignalSource;
    let w = World::new();
    let store = w.store(1);
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    w.set_criteria(project, 10.0, 1);
    assert!(store.pieces(project).unwrap().is_empty());
    let node = store.create(&eng, project, new(json!({ "a": 5.0 }))).unwrap();
    let before = store.pieces(project).unwrap().remove(0);
    assert_eq!((before.says.as_str(), before.worry), ("not issued, Y at 20%", true));
    assert_eq!(before.ratio, Some(0.2));

    store.save(&eng, node.id, SaveNode { title: "Scale".into(), ..save(json!({ "a": 45.0 })) }, ExpectVersion::default()).unwrap();
    store.issue(&eng, node.id, IssueBody { issued: true }).unwrap();
    // The toy method has no schema, so its inputs have no names to show.
    let lines = store.changes(node.id, before.version).unwrap().unwrap();
    assert_eq!(lines, ["Its inputs changed", "Y: 20%, now 100%", "Issued"]);
    assert!(!store.pieces(project).unwrap()[0].worry);

    // The criteria move on: same record, different standing.
    let issued = store.pieces(project).unwrap().remove(0);
    w.set_criteria(project, 20.0, 2);
    let stale = store.pieces(project).unwrap().remove(0);
    assert_eq!(stale.version, issued.version);
    assert!(stale.worry && stale.says != issued.says);
    assert_eq!(store.changes(project, 1).unwrap(), None);
}

#[test]
fn changed_inputs_go_by_their_names_on_the_sheet() {
    use ses_ports::SignalSource;
    let w = World::new();
    let store = CalcStore::new(w.graph.clone(), Arc::new(Registry::new().with(HalfSpan)), w.feed.clone());
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let node = store.create(&eng, project, NewNode { method: "test.span".into(), title: "Beam".into(), input: None, links: None, ..NewNode::default() }).unwrap();
    let input = json!({ "span_ft": 12.5, "half_ft": 0.0 });
    store.save(&eng, node.id, SaveNode { title: "Beam".into(), ..save(input) }, ExpectVersion::default()).unwrap();
    assert_eq!(store.changes(node.id, node.revision).unwrap().unwrap(), ["Span: 10 ft, now 12.5 ft"]);
}

#[test]
fn a_changed_table_names_the_row_and_the_column() {
    use ses_ports::SignalSource;
    let w = World::new();
    let store = CalcStore::new(w.graph.clone(), Arc::new(Registry::new().with(calc_members::WoodBeamCalc)), w.feed.clone());
    let eng = w.person(&[Role::Engineer]);
    let project = w.project(&[&eng]);
    let node = store.create(&eng, project, NewNode { method: "wood.beam".into(), title: "Header".into(), input: None, links: None, ..NewNode::default() }).unwrap();
    let mut input = node.input.clone();
    input["supports"][1]["x_ft"] = json!(9.5);
    let node2 = store.save(&eng, node.id, save(input.clone()), ExpectVersion::default()).unwrap();
    let lines = store.changes(node.id, node.revision).unwrap().unwrap();
    assert!(lines.contains(&"Supports, row 2, Position: 6 ft, now 9.5 ft".to_string()), "{lines:?}");
    let row = input["supports"][1].clone();
    input["supports"].as_array_mut().unwrap().push(row);
    input["supports"][2]["x_ft"] = json!(15.0);
    store.save(&eng, node.id, save(input), ExpectVersion::default()).unwrap();
    let lines = store.changes(node.id, node2.revision).unwrap().unwrap();
    assert!(lines.iter().any(|l| l == "Supports: 2 rows, now 3 rows"), "{lines:?}");
}
