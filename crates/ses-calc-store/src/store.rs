//! The calc node store (feature `server`).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_calc::{
    CalcError, Governing, Method, MethodInfo, MethodVersion, PortKind, Registry, fingerprint,
};
use ses_ports::shared::kinds as shared_kinds;
use ses_ports::{
    ActivityLog, ChangeLog, Endpoint, ExpectVersion, Graph, GraphExt, NewEdge, NodeRef, Op,
    Principal, SesError, SesResult, now_ms, spaces,
};

use crate::dto::*;
use crate::{MAX_INPUT_BYTES, SESSION_GAP_MS, keys, kinds};

/// A port's current value for a project, as the suite that owns it sees it.
pub struct Resolved {
    pub value: Value,
    /// The node the value lives in. `None` means "nothing saved yet": the
    /// method gets `value` (usually the kind's default) and no edge is drawn.
    pub node: Option<NodeRef>,
    /// The revision number people see for the source ("criteria rev 4").
    pub revision: u32,
}

/// Feeds one kind of port. The suite that owns the data implements it
/// (analysis owns design criteria); the composition root hands it to the
/// store. The store never learns the value's Rust type.
pub trait PortSource: Send + Sync {
    fn kind(&self) -> PortKind;

    /// The value a calc in `project` reads now.
    fn resolve(&self, project: NodeRef) -> SesResult<Resolved>;

    /// Only the current node, for staleness checks. Override when
    /// resolving the whole value is expensive.
    fn current(&self, project: NodeRef) -> SesResult<Option<NodeRef>> {
        Ok(self.resolve(project)?.node)
    }
}

/// What a port read, kept in the calc node (and mirrored on the
/// `calc.input` edge so the graph can be walked).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct BindingRec {
    source: Option<NodeRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
    #[serde(default)]
    revision: u32,
}

/// What is stored in a calc node. A superset of the pre-refactor run
/// record: every new field has a default, so old runs load unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Rec {
    /// Method id (named `calculator` for stored-data compatibility).
    calculator: String,
    /// Legacy whole-number version; kept equal to `method_version.major`.
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    method_version: Option<MethodVersion>,
    title: String,
    input: Value,
    result: Value,
    author: NodeRef,
    created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_at: Option<i64>,
    #[serde(default)]
    criteria_revision: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    governing: Vec<Governing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    passes: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    fingerprint: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    bindings: BTreeMap<String, BindingRec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    issued_at: Option<i64>,
}

impl Rec {
    fn stored_version(&self) -> MethodVersion {
        self.method_version
            .unwrap_or_else(|| MethodVersion::legacy(self.version))
    }

    fn apply(&mut self, method: &dyn Method, ev: Evaluated) {
        let v = method.version();
        self.method_version = Some(v);
        self.version = v.major as u32;
        self.criteria_revision = ev.bindings.get("criteria").map(|b| b.revision).unwrap_or(0);
        self.result = ev.outcome.result;
        self.governing = ev.outcome.governing;
        self.passes = ev.outcome.passes;
        self.warnings = ev.outcome.warnings;
        self.fingerprint = ev.fingerprint;
        self.bindings = ev.bindings;
    }
}

struct Evaluated {
    outcome: ses_calc::Outcome,
    bindings: BTreeMap<String, BindingRec>,
    fingerprint: String,
}

/// Current source node per port kind, per project, for one request.
type Currents = HashMap<(NodeRef, PortKind), Option<NodeRef>>;

pub struct CalcStore {
    graph: Arc<dyn Graph>,
    registry: Arc<Registry>,
    sources: Vec<Arc<dyn PortSource>>,
    activity: Arc<dyn ActivityLog>,
    changes: Arc<dyn ChangeLog>,
}

impl CalcStore {
    pub fn new(
        graph: Arc<dyn Graph>,
        registry: Arc<Registry>,
        activity: Arc<dyn ActivityLog>,
    ) -> Self {
        Self {
            graph,
            registry,
            sources: Vec::new(),
            activity,
            changes: Arc::new(ses_ports::NoChanges),
        }
    }

    /// Feed ports of `source.kind()` from `source`.
    pub fn with_source(mut self, source: Arc<dyn PortSource>) -> Self {
        self.sources.retain(|s| s.kind() != source.kind());
        self.sources.push(source);
        self
    }

    pub fn with_changes(mut self, changes: Arc<dyn ChangeLog>) -> Self {
        self.changes = changes;
        self
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn methods(&self) -> Vec<MethodInfo> {
        self.registry.infos()
    }

    /// How a method's inputs are described, for generated screens.
    pub fn schema(&self, method: &str) -> SesResult<ses_calc::Schema> {
        let m = self.registry.find(method).map_err(calc_error)?;
        m.schema().ok_or_else(|| {
            SesError::NotFound(format!("{} has no input description yet.", m.name()))
        })
    }

    /// The method's sketch of `input` (for clients that do not run methods
    /// locally). Nothing is stored.
    pub fn sketch(&self, method: &str, input: &Value) -> SesResult<ses_calc::Sketch> {
        let m = self.registry.find(method).map_err(calc_error)?;
        check_input(input)?;
        m.sketch(input)
            .ok_or_else(|| SesError::NotFound(format!("{} draws no sketch.", m.name())))
    }

    // --- commands --------------------------------------------------------

    /// Run a method for a project and keep the result as a new calc node.
    pub fn create(&self, p: &Principal, project: NodeRef, new: NewNode) -> SesResult<CalcNodeDto> {
        engineer(p, "run analyses")?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        let method = self.registry.find(&new.method).map_err(calc_error)?;
        let input = new.input.unwrap_or_else(|| method.blank());
        check_input(&input)?;
        let ev = self.evaluate(method.as_ref(), project, &input)?;
        let title = title(method.as_ref(), &new.title)?;

        let mut rec = Rec {
            calculator: method.id().to_string(),
            version: 0,
            method_version: None,
            title,
            input,
            result: Value::Null,
            author: p.person,
            created_at: now_ms(),
            updated_at: None,
            criteria_revision: 0,
            governing: Vec::new(),
            passes: None,
            warnings: Vec::new(),
            fingerprint: String::new(),
            bindings: BTreeMap::new(),
            issued_at: None,
        };
        rec.apply(method.as_ref(), ev);

        let node = self.graph.alloc_node(spaces::ANALYSIS_RUN)?;
        let mut ops = vec![
            Op::put_json(node, &rec)?,
            Op::Link(NewEdge::new(
                kinds::ABOUT,
                vec![
                    Endpoint::new("run", node),
                    Endpoint::new("project", project),
                ],
            )),
        ];
        input_links(node, &rec.bindings, &mut ops);
        self.graph.apply(ops)?;
        self.record(project, p, &format!("ran {}: {}", method.name(), rec.title));
        self.dto(node, project, &rec, &mut Currents::new())
    }

    /// Recompute with new inputs and overwrite the node in place. Refused
    /// when the node is issued, or was made by a different major version
    /// of the method (upgrade it first).
    pub fn save(
        &self,
        p: &Principal,
        id: NodeRef,
        save: SaveNode,
        expect: ExpectVersion,
    ) -> SesResult<CalcNodeDto> {
        engineer(p, "run analyses")?;
        let (project, mut rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        not_issued(&rec)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        pinned(method.as_ref(), &rec)?;
        check_input(&save.input)?;
        let ev = self.evaluate(method.as_ref(), project, &save.input)?;
        let title = title(method.as_ref(), &save.title)?;

        let changed = rec.title != title || rec.input != save.input;
        // Pages save on their own every few seconds. Keep one history row
        // per editing session: snapshot the prior state on the first edit
        // after creation, or when the last save is older than the gap.
        let now = now_ms();
        let new_session = rec
            .updated_at
            .is_none_or(|last| now - last >= SESSION_GAP_MS);
        let mut ops: Vec<Op> = expect.op(id).into_iter().collect();
        if changed && new_session {
            self.snapshot(id, &rec, &mut ops)?;
        }
        rec.title = title;
        rec.input = save.input;
        rec.updated_at = Some(now);
        rec.apply(method.as_ref(), ev);
        ops.push(Op::put_json(id, &rec)?);
        self.unlink_inputs(id, &mut ops)?;
        input_links(id, &rec.bindings, &mut ops);
        self.graph.apply(ops)?;
        let dto = self.dto(id, project, &rec, &mut Currents::new())?;
        self.changes.changed(&keys::node(id), dto.revision);
        Ok(dto)
    }

    /// Remove a calc and its history. Issued calcs must be reopened first.
    pub fn delete(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        engineer(p, "delete analyses")?;
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        not_issued(&rec)?;
        let mut ops: Vec<Op> = Vec::new();
        for edge in self.graph.edges_at(&id, Some(kinds::HISTORY))? {
            if let Some(rev) = edge.role("revision") {
                for e in self.graph.edges_at(&rev, None)? {
                    ops.push(Op::Unlink(e.id));
                }
                ops.push(Op::Delete { node: rev });
            }
        }
        for edge in self.graph.edges_at(&id, None)? {
            ops.push(Op::Unlink(edge.id));
        }
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        self.record(
            project,
            p,
            &format!("deleted {}: {}", rec.calculator, rec.title),
        );
        Ok(())
    }

    /// What moving a calc to the server's method version would change.
    pub fn upgrade_preview(&self, p: &Principal, id: NodeRef) -> SesResult<UpgradePreviewDto> {
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        let (input, ev) = self.upgraded(method.as_ref(), project, &rec)?;
        Ok(UpgradePreviewDto {
            id,
            from: rec.stored_version(),
            to: method.version(),
            input,
            before: rec.governing.clone(),
            after: ev.outcome.governing.clone(),
            passes_before: rec.passes,
            passes_after: ev.outcome.passes,
            result_changes: ev.outcome.result != rec.result,
            result: ev.outcome.result,
        })
    }

    /// Accept the upgrade: the old save goes to history, the node moves to
    /// the current version with migrated inputs and a fresh result.
    pub fn upgrade(
        &self,
        p: &Principal,
        id: NodeRef,
        expect: ExpectVersion,
    ) -> SesResult<CalcNodeDto> {
        engineer(p, "upgrade analyses")?;
        let (project, mut rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        not_issued(&rec)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        let from = rec.stored_version();
        let (input, ev) = self.upgraded(method.as_ref(), project, &rec)?;
        let mut ops: Vec<Op> = expect.op(id).into_iter().collect();
        self.snapshot(id, &rec, &mut ops)?;
        rec.input = input;
        rec.updated_at = Some(now_ms());
        rec.apply(method.as_ref(), ev);
        ops.push(Op::put_json(id, &rec)?);
        self.unlink_inputs(id, &mut ops)?;
        input_links(id, &rec.bindings, &mut ops);
        self.graph.apply(ops)?;
        self.record(
            project,
            p,
            &format!(
                "upgraded {} from {from} to {}: {}",
                method.name(),
                method.version(),
                rec.title
            ),
        );
        let dto = self.dto(id, project, &rec, &mut Currents::new())?;
        self.changes.changed(&keys::node(id), dto.revision);
        Ok(dto)
    }

    /// Freeze (`issued: true`) or reopen a calc. Only a current calc can be
    /// issued: not stale, not waiting on an upgrade. Only admins reopen.
    pub fn issue(&self, p: &Principal, id: NodeRef, body: IssueBody) -> SesResult<CalcNodeDto> {
        engineer(p, "issue analyses")?;
        let (project, mut rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        let current = self.dto(id, project, &rec, &mut Currents::new())?;
        if body.issued == rec.issued_at.is_some() {
            return Ok(current);
        }
        if body.issued {
            if current.needs_upgrade {
                return Err(SesError::Invalid(
                    "Upgrade this calculation to the current method before issuing it.".into(),
                ));
            }
            if current.stale {
                return Err(SesError::Invalid(
                    "Its inputs changed after it was run. Open and save it again before issuing it."
                        .into(),
                ));
            }
            rec.issued_at = Some(now_ms());
        } else {
            if !p.is_admin() {
                return Err(SesError::Forbidden(
                    "Only an administrator can reopen an issued calculation.".into(),
                ));
            }
            rec.issued_at = None;
        }
        self.graph.apply(vec![Op::put_json(id, &rec)?])?;
        let verb = if body.issued { "issued" } else { "reopened" };
        self.record(project, p, &format!("{verb} {}", rec.title));
        let dto = self.dto(id, project, &rec, &mut Currents::new())?;
        self.changes.changed(&keys::node(id), dto.revision);
        Ok(dto)
    }

    // --- queries ---------------------------------------------------------

    pub fn get(&self, p: &Principal, id: NodeRef) -> SesResult<CalcNodeDto> {
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, false)?;
        self.dto(id, project, &rec, &mut Currents::new())
    }

    /// A project's calcs, most recently saved first.
    pub fn list(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<CalcNodeDto>> {
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let mut currents = Currents::new();
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::ABOUT))? {
            let Some(id) = edge.role("run") else { continue };
            if let Some(rec) = self.graph.get_json::<Rec>(&id)? {
                out.push(self.dto(id, project, &rec, &mut currents)?);
            }
        }
        out.sort_by(|a, b| {
            let a_t = a.updated_at.unwrap_or(a.created_at);
            let b_t = b.updated_at.unwrap_or(b.created_at);
            b_t.cmp(&a_t).then(b.id.cmp(&a.id))
        });
        Ok(out)
    }

    /// Prior saves, newest first.
    pub fn history(&self, p: &Principal, id: NodeRef) -> SesResult<Vec<HistoryEntryDto>> {
        let (project, _) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&id, Some(kinds::HISTORY))? {
            let Some(rev) = edge.role("revision") else {
                continue;
            };
            let Some(rec) = self.graph.get_json::<Rec>(&rev)? else {
                continue;
            };
            out.push(HistoryEntryDto {
                id: rev,
                title: rec.title.clone(),
                saved_at: rec.updated_at.unwrap_or(rec.created_at),
                method_version: Some(rec.stored_version()),
                input: rec.input,
            });
        }
        out.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(b.id.cmp(&a.id)));
        Ok(out)
    }

    /// Every calc that read `source`, directly or through other calcs, that
    /// `p` may see. Nearest first.
    pub fn dependents_of(&self, p: &Principal, source: NodeRef) -> SesResult<Vec<DependentDto>> {
        let mut currents = Currents::new();
        let mut out = Vec::new();
        for (id, depth) in dependents(self.graph.as_ref(), source)? {
            let Ok((project, rec)) = self.load(id) else {
                continue;
            };
            if check_project_access(self.graph.as_ref(), p, project, false).is_err() {
                continue;
            }
            let dto = self.dto(id, project, &rec, &mut currents)?;
            out.push(DependentDto {
                id,
                project,
                method: dto.method,
                title: dto.title,
                depth,
                stale: dto.stale,
            });
        }
        Ok(out)
    }

    // --- internals -------------------------------------------------------

    fn evaluate(
        &self,
        method: &dyn Method,
        project: NodeRef,
        input: &Value,
    ) -> SesResult<Evaluated> {
        let mut values = BTreeMap::new();
        let mut bindings = BTreeMap::new();
        for port in method.ports() {
            let Some(source) = self.sources.iter().find(|s| s.kind() == port.kind) else {
                continue;
            };
            let r = source.resolve(project)?;
            let version = match r.node {
                Some(n) => Some(self.graph.version(&n)?),
                None => None,
            };
            values.insert(port.name.to_string(), r.value);
            bindings.insert(
                port.name.to_string(),
                BindingRec {
                    source: r.node,
                    version,
                    revision: r.revision,
                },
            );
        }
        let outcome = self
            .registry
            .evaluate(method.id(), input, &values)
            .map_err(calc_error)?;
        let fingerprint = fingerprint(method.id(), method.version(), input, &values);
        Ok(Evaluated {
            outcome,
            bindings,
            fingerprint,
        })
    }

    /// Migrated inputs and the outcome the current version gives them.
    fn upgraded(
        &self,
        method: &dyn Method,
        project: NodeRef,
        rec: &Rec,
    ) -> SesResult<(Value, Evaluated)> {
        let from = rec.stored_version();
        if from > method.version() {
            return Err(newer(method, from));
        }
        let input = self
            .registry
            .migrate(method, from, rec.input.clone())
            .map_err(calc_error)?;
        let ev = self.evaluate(method, project, &input)?;
        Ok((input, ev))
    }

    fn snapshot(&self, id: NodeRef, rec: &Rec, ops: &mut Vec<Op>) -> SesResult<()> {
        let snap = self.graph.alloc_node(spaces::ANALYSIS_REVISION)?;
        ops.push(Op::put_json(snap, rec)?);
        ops.push(Op::Link(NewEdge::new(
            kinds::HISTORY,
            vec![Endpoint::new("run", id), Endpoint::new("revision", snap)],
        )));
        Ok(())
    }

    /// Unlink the edges saying what `id` read (new and legacy form), but
    /// not edges where something else reads `id`.
    fn unlink_inputs(&self, id: NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
        for edge in self.graph.edges_at(&id, Some(kinds::INPUT))? {
            if edge.role("consumer") == Some(id) {
                ops.push(Op::Unlink(edge.id));
            }
        }
        for edge in self.graph.edges_at(&id, Some(kinds::LEGACY_USED))? {
            if edge.role("run") == Some(id) {
                ops.push(Op::Unlink(edge.id));
            }
        }
        Ok(())
    }

    fn load(&self, id: NodeRef) -> SesResult<(NodeRef, Rec)> {
        let missing = || SesError::NotFound("That calculation does not exist.".into());
        if id.space != spaces::ANALYSIS_RUN.id {
            return Err(missing());
        }
        let rec: Rec = self.graph.get_json(&id)?.ok_or_else(missing)?;
        let project = self
            .graph
            .edges_at(&id, Some(kinds::ABOUT))?
            .iter()
            .find_map(|e| e.role("project"))
            .ok_or_else(|| SesError::Internal("calc has no project".into()))?;
        Ok((project, rec))
    }

    fn current(
        &self,
        project: NodeRef,
        kind: PortKind,
        cache: &mut Currents,
    ) -> SesResult<Option<NodeRef>> {
        if let Some(c) = cache.get(&(project, kind)) {
            return Ok(*c);
        }
        let c = match self.sources.iter().find(|s| s.kind() == kind) {
            Some(s) => s.current(project)?,
            None => None,
        };
        cache.insert((project, kind), c);
        Ok(c)
    }

    fn bindings(
        &self,
        id: NodeRef,
        project: NodeRef,
        rec: &Rec,
        method: Option<&dyn Method>,
        cache: &mut Currents,
    ) -> SesResult<Vec<BindingDto>> {
        let mut recorded = rec.bindings.clone();
        // Runs saved before calc.input existed: the criteria they used is
        // the legacy `analysis.used` edge, version unknown.
        if recorded.is_empty() {
            let used = self
                .graph
                .edges_at(&id, Some(kinds::LEGACY_USED))?
                .iter()
                .find(|e| e.role("run") == Some(id))
                .and_then(|e| e.role("criteria"));
            let reads_criteria = method
                .map(|m| m.ports().iter().any(|p| p.kind == PortKind::Criteria))
                .unwrap_or(used.is_some());
            if reads_criteria {
                recorded.insert(
                    "criteria".into(),
                    BindingRec {
                        source: used,
                        version: None,
                        revision: rec.criteria_revision,
                    },
                );
            }
        }
        let kind_of = |port: &str| -> PortKind {
            method
                .and_then(|m| m.ports().iter().find(|p| p.name == port).map(|p| p.kind))
                .unwrap_or(if port == "criteria" {
                    PortKind::Criteria
                } else {
                    PortKind::Json
                })
        };
        let mut out = Vec::new();
        for (port, b) in recorded {
            let now = self.current(project, kind_of(&port), cache)?;
            let stale = if now != b.source {
                true
            } else {
                match (now, b.version) {
                    (Some(n), Some(v)) => self.graph.version(&n)? != v,
                    _ => false,
                }
            };
            out.push(BindingDto {
                port,
                source: b.source,
                source_version: b.version,
                revision: b.revision,
                stale,
            });
        }
        Ok(out)
    }

    fn dto(
        &self,
        id: NodeRef,
        project: NodeRef,
        rec: &Rec,
        cache: &mut Currents,
    ) -> SesResult<CalcNodeDto> {
        let method = self.registry.get(&rec.calculator);
        let stored = rec.stored_version();
        let (name, current) = match &method {
            Some(m) => (m.name().to_string(), m.version()),
            None => (rec.calculator.clone(), stored),
        };
        let bindings = self.bindings(id, project, rec, method.as_deref(), cache)?;
        Ok(CalcNodeDto {
            id,
            project,
            method: rec.calculator.clone(),
            method_name: name,
            method_version: stored,
            current_version: current,
            needs_upgrade: stored.major < current.major,
            title: rec.title.clone(),
            input: rec.input.clone(),
            result: rec.result.clone(),
            governing: rec.governing.clone(),
            passes: rec.passes,
            warnings: rec.warnings.clone(),
            fingerprint: rec.fingerprint.clone(),
            stale: bindings.iter().any(|b| b.stale),
            bindings,
            author: rec.author,
            created_at: rec.created_at,
            updated_at: rec.updated_at,
            issued_at: rec.issued_at,
            revision: self.graph.version(&id)?,
        })
    }

    fn record(&self, project: NodeRef, p: &Principal, summary: &str) {
        if let Err(e) = self.activity.record(project, p.person, summary) {
            tracing::warn!("could not record calc activity: {e}");
        }
    }
}

fn input_links(id: NodeRef, bindings: &BTreeMap<String, BindingRec>, ops: &mut Vec<Op>) {
    for (port, b) in bindings {
        let Some(source) = b.source else { continue };
        let mut edge = NewEdge::new(
            kinds::INPUT,
            vec![
                Endpoint::new("consumer", id),
                Endpoint::new("source", source),
            ],
        )
        .attr("port", port.clone());
        if let Some(v) = b.version {
            edge = edge.attr("source_version", v.to_string());
        }
        ops.push(Op::Link(edge));
    }
}

/// True when any calc read `node` (new `calc.input` or legacy
/// `analysis.used` edge). A source in that state must not be edited in
/// place: write a new revision so the calc keeps pointing at what it used.
pub fn used_as_input(graph: &dyn Graph, node: &NodeRef) -> SesResult<bool> {
    let new = graph
        .edges_at(node, Some(kinds::INPUT))?
        .iter()
        .any(|e| e.role("source") == Some(*node));
    if new {
        return Ok(true);
    }
    Ok(graph
        .edges_at(node, Some(kinds::LEGACY_USED))?
        .iter()
        .any(|e| e.role("criteria") == Some(*node)))
}

/// Calcs downstream of `source`, breadth first, each once, with depth.
pub fn dependents(graph: &dyn Graph, source: NodeRef) -> SesResult<Vec<(NodeRef, u32)>> {
    let mut seen = BTreeSet::from([source]);
    let mut queue = VecDeque::from([(source, 0u32)]);
    let mut out = Vec::new();
    while let Some((node, depth)) = queue.pop_front() {
        let mut readers = Vec::new();
        for e in graph.edges_at(&node, Some(kinds::INPUT))? {
            if e.role("source") == Some(node) {
                readers.extend(e.role("consumer"));
            }
        }
        for e in graph.edges_at(&node, Some(kinds::LEGACY_USED))? {
            if e.role("criteria") == Some(node) {
                readers.extend(e.role("run"));
            }
        }
        for r in readers {
            if seen.insert(r) {
                out.push((r, depth + 1));
                queue.push_back((r, depth + 1));
            }
        }
    }
    Ok(out)
}

/// Admins may do anything. Accountants and billing staff may read every
/// project. Everyone else needs to be on the project.
pub fn check_project_access(
    graph: &dyn Graph,
    p: &Principal,
    project: NodeRef,
    writing: bool,
) -> SesResult<()> {
    if project.space != spaces::PROJECT.id || graph.get(&project)?.is_none() {
        return Err(SesError::NotFound("That project does not exist.".into()));
    }
    if p.is_admin() || (!writing && p.sees_all_projects()) {
        return Ok(());
    }
    let member = graph
        .edges_at(&project, Some(shared_kinds::MEMBER))?
        .iter()
        .any(|e| e.role("person") == Some(p.person));
    if member {
        Ok(())
    } else {
        Err(SesError::Forbidden("You are not on that project.".into()))
    }
}

fn engineer(p: &Principal, what: &str) -> SesResult<()> {
    if p.can_run_analysis() {
        Ok(())
    } else {
        Err(SesError::Forbidden(format!("Only engineers can {what}.")))
    }
}

fn check_input(input: &Value) -> SesResult<()> {
    let size = serde_json::to_vec(input)
        .map(|b| b.len())
        .unwrap_or(usize::MAX);
    if !input.is_object() || size > MAX_INPUT_BYTES {
        return Err(SesError::Invalid(
            "The inputs must be a small set of named values.".into(),
        ));
    }
    Ok(())
}

fn title(method: &dyn Method, t: &str) -> SesResult<String> {
    let t = t.trim();
    if t.is_empty() {
        Ok(method.name().to_string())
    } else if t.chars().count() > 120 {
        Err(SesError::Invalid(
            "Keep the title under 120 characters.".into(),
        ))
    } else {
        Ok(t.to_string())
    }
}

/// Issued calcs are evidence: frozen. 403, not 409, so a client's
/// save-and-merge loop does not retry it.
fn not_issued(rec: &Rec) -> SesResult<()> {
    if rec.issued_at.is_some() {
        return Err(SesError::Forbidden(
            "This calculation is issued and frozen. Copy it, or ask an administrator to reopen it."
                .into(),
        ));
    }
    Ok(())
}

/// A stored result belongs to the method version that made it. A
/// different major is a different calculation: never recompute it
/// silently. Same major (minor or patch behind) recomputes and moves up.
fn pinned(method: &dyn Method, rec: &Rec) -> SesResult<()> {
    let stored = rec.stored_version();
    let current = method.version();
    if stored > current {
        return Err(newer(method, stored));
    }
    if !stored.compatible_with(&current) {
        return Err(SesError::Invalid(format!(
            "This calculation was made with {} {stored}; this server runs {current}. \
             Preview the upgrade and accept it before editing.",
            method.name()
        )));
    }
    Ok(())
}

fn newer(method: &dyn Method, stored: MethodVersion) -> SesError {
    SesError::Invalid(format!(
        "This calculation was saved by a newer SES ({} {stored}; this server runs {}).",
        method.name(),
        method.version()
    ))
}

pub(crate) fn calc_error(e: CalcError) -> SesError {
    match e {
        CalcError::Unknown(id) => SesError::NotFound(format!("There is no calculator '{id}'.")),
        CalcError::Invalid(m) => SesError::Invalid(m),
    }
}
