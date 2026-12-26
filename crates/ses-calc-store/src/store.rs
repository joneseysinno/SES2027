//! The calc node store (feature `server`).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_calc::{
    CalcError, Governing, Method, MethodInfo, MethodVersion, PortKind, Registry, fingerprint,
};
use ses_ports::shared::kinds as shared_kinds;
use ses_ports::cite::{Citations, CitingSheet};
use ses_ports::{
    ActivityLog, Endpoint, ExpectVersion, Graph, NewEdge, NodeRef, Op, Principal,
    SesError, SesResult, now_ms, spaces,
};

mod alternates;
mod tries;
mod legacy;
mod project;
mod record;
mod signals;
mod sheets;
mod used_by;

pub use project::ProjectEntry;
pub use sheets::{default_rule, rule_node};

#[cfg(test)]
pub(crate) fn offer_node_for_tests(calc: NodeRef) -> NodeRef {
    alternates::offer_node(calc)
}

#[cfg(test)]
pub(crate) fn tries_node_for_tests(calc: NodeRef) -> NodeRef {
    tries::tries_node(calc)
}

pub use legacy::converters;

use crate::dto::*;
use crate::{MAX_INPUT_BYTES, SESSION_GAP_MS, kinds};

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

    /// Make sure the project's shared value nodes (see `ses_codes::values`)
    /// exist before calcs are linked to them. Sources that publish none
    /// keep the default.
    fn publish_values(&self, _project: NodeRef) -> SesResult<()> {
        Ok(())
    }
}

/// What a port read. The port and the revision people see are in the calc
/// body; the source and its version are the `calc.input` edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct BindingRec {
    source: Option<NodeRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
    #[serde(default)]
    revision: u32,
    /// Read back from the graph: the port was bound, but the edge to its
    /// source is gone (the source was deleted). Always stale.
    #[serde(skip)]
    lost: bool,
}

/// The sheets on a drawn member, read straight from the graph: the drawing's
/// reader needs them before the calc store it feeds exists.
pub struct SheetReader(pub Arc<dyn Graph>);

impl ses_ports::MemberSheets for SheetReader {
    fn sheets_on(&self, thing: NodeRef) -> SesResult<Vec<ses_ports::MemberSheet>> {
        let mut out = Vec::new();
        for edge in self.0.edges_at(&thing, Some(kinds::CHECK_OF))? {
            let Some(sheet) = edge.role("check").filter(|_| edge.role("thing") == Some(thing)) else { continue };
            let rec: Option<Rec> = record::read(self.0.as_ref(), sheet, kinds::INPUT)?;
            out.extend(rec.map(|r| ses_ports::MemberSheet { sheet, method: r.calculator, input: r.input }));
        }
        out.sort_by_key(|s| s.sheet);
        out.dedup_by_key(|s| s.sheet);
        Ok(out)
    }
}

impl SheetReader {
    fn cites_of(&self, sheet: NodeRef) -> SesResult<Option<CitingSheet>> {
        let rec: Option<Rec> = record::read(self.0.as_ref(), sheet, kinds::INPUT)?;
        Ok(rec.map(|r| {
            let mut text = String::new();
            all_text(&r.result, &mut text);
            CitingSheet {
                sheet,
                title: r.title,
                method: r.calculator,
                issued: r.issued_at.is_some(),
                model: r.result.pointer("/hardware/model").and_then(Value::as_str).unwrap_or_default().to_string(),
                cites: ses_ports::cite::cites(&text),
            }
        }))
    }
}

/// Every text in a result, a line each.
fn all_text(value: &Value, out: &mut String) {
    match value {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(all) => all.iter().for_each(|v| all_text(v, out)),
        Value::Object(all) => all.values().for_each(|v| all_text(v, out)),
        _ => {}
    }
}

impl Citations for SheetReader {
    fn citing(&self, project: NodeRef) -> SesResult<Vec<CitingSheet>> {
        let mut out = Vec::new();
        for edge in self.0.edges_at(&project, Some(kinds::ABOUT))? {
            if let Some(sheet) = edge.role("run") {
                out.extend(self.cites_of(sheet)?.filter(|s| !s.cites.is_empty()));
            }
        }
        Ok(out)
    }
}

/// A calc node as the store works with it (stored as a CBOR body plus
/// edges, see `store/record.rs`). The serde shape is the old JSON record,
/// read only by `store/legacy.rs`.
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    exprs: ses_calc::exprs::Exprs,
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
    /// The inputs are this member's, not the example a new sheet opens with
    /// (ADR 0166): it came with inputs, or an engineer said so.
    #[serde(default)]
    own: bool,
    /// The inputs still at the number (or choice) the sheet started with,
    /// by path: they take the project's value once it has one (ADR 0170).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    starts: BTreeSet<String>,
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
    /// The input as evaluated: the caller's, with linked values copied in.
    input: Value,
    outcome: ses_calc::Outcome,
    bindings: BTreeMap<String, BindingRec>,
    /// What its ports read (the criteria), by port.
    ports: BTreeMap<String, Value>,
    fingerprint: String,
}

/// Current source node per port kind, per project, for one request.
type Currents = HashMap<(NodeRef, PortKind), Option<NodeRef>>;

pub struct CalcStore {
    graph: Arc<dyn Graph>,
    registry: Arc<Registry>,
    sources: Vec<Arc<dyn PortSource>>,
    activity: Arc<dyn ActivityLog>,
    /// Reads things for checks (system-core step 7). None: a check that
    /// reads a thing is refused.
    things: Option<Arc<dyn ses_ports::ThingReader>>,
    /// Keeps projects up to date behind their saves. None: only when asked.
    refresher: Option<project::Refresher>,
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
            things: None,
            refresher: None,
        }
    }

    /// Read things for checks from `reader` (the system store).
    pub fn with_things(mut self, reader: Arc<dyn ses_ports::ThingReader>) -> Self {
        self.things = Some(reader);
        self
    }

    /// Feed ports of `source.kind()` from `source`.
    pub fn with_source(mut self, source: Arc<dyn PortSource>) -> Self {
        self.sources.retain(|s| s.kind() != source.kind());
        self.sources.push(source);
        self
    }

    pub(crate) fn graph(&self) -> &dyn Graph {
        self.graph.as_ref()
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

    /// The method's named pictures of `input` (empty when it draws none).
    pub fn views(&self, method: &str, input: &Value) -> SesResult<Vec<ses_calc::sketch::View>> {
        let m = self.registry.find(method).map_err(calc_error)?;
        check_input(input)?;
        Ok(m.views(input))
    }

    // --- commands --------------------------------------------------------

    /// Run a method for a project and keep the result as a new calc node.
    pub fn create(&self, p: &Principal, project: NodeRef, new: NewNode) -> SesResult<CalcNodeDto> {
        self.create_with(p, project, new, &[], &[], false)
    }

    /// A check of things (system-core step 7): a calc whose `of` edges say
    /// which things it checks (and as what), and whose `reads` fill inputs
    /// from those things. Each thing a reading came from is recorded at its
    /// version, so the check goes stale when one of them changes.
    pub fn create_check(
        &self,
        p: &Principal,
        project: NodeRef,
        new: NewCheck,
    ) -> SesResult<CalcNodeDto> {
        if new.of.is_empty() {
            return Err(SesError::Invalid(
                "A check is of at least one thing.".into(),
            ));
        }
        let node = NewNode {
            method: new.method,
            title: new.title,
            input: new.input,
            ..NewNode::default()
        };
        self.create_with(p, project, node, &new.of, &new.reads, false)
    }

    /// The checks of `thing`, as `p` may see them.
    pub fn checks_of(&self, p: &Principal, thing: NodeRef) -> SesResult<Vec<CalcNodeDto>> {
        let out = self.checks_on(thing)?;
        for c in &out {
            check_project_access(self.graph.as_ref(), p, c.project, false)?;
        }
        Ok(out)
    }

    /// [`Self::checks_of`] for a suite that has made sure who is asking.
    pub fn checks_on(&self, thing: NodeRef) -> SesResult<Vec<CalcNodeDto>> {
        let mut out = Vec::new();
        let mut currents = Currents::new();
        for edge in self.graph.edges_at(&thing, Some(kinds::CHECK_OF))? {
            let Some(id) = edge.role("check").filter(|_| edge.role("thing") == Some(thing)) else { continue };
            let (project, rec) = self.load(id)?;
            out.push(self.dto(id, project, &rec, &mut currents)?);
        }
        out.sort_by_key(|c| c.id);
        out.dedup_by_key(|c| c.id);
        Ok(out)
    }

    /// Say that a sheet made earlier checks `of.thing` (ADR 0143). Its
    /// inputs stay as they are. Saying it twice changes nothing.
    pub fn cover(&self, p: &Principal, id: NodeRef, of: &CheckOf) -> SesResult<()> {
        let rec = self.may_cover(p, id, of.thing)?;
        if self.covering(id, of.thing)?.is_empty() {
            self.graph.apply(vec![Op::Link(of_edge(id, of, false))])?;
            self.record(rec.0, p, &format!("used {} for one more member", rec.1.title));
        }
        Ok(())
    }

    /// Have a sheet read more inputs from `thing`, which it checks, and run
    /// it once with what they say now. What was typed there gives way.
    pub fn read_also(&self, p: &Principal, id: NodeRef, thing: NodeRef, reads: Vec<ThingInput>) -> SesResult<()> {
        let (project, rec) = self.may_cover(p, id, thing)?;
        not_issued(&rec)?;
        let have = self.reads_of(id)?;
        let more: Vec<Op> = reads.iter().filter(|r| r.thing == thing && !have.contains(r)).map(|r| Op::Link(read_edge(id, r))).collect();
        if more.is_empty() {
            return Ok(());
        }
        let made = self.graph.apply(more)?;
        let version = self.graph.version(&id)?;
        if let Err(e) = self.run_again(id, project, rec, version) {
            // A sheet that cannot run on it keeps what it had.
            self.graph.apply(made.into_iter().map(Op::Unlink).collect())?;
            return Err(e);
        }
        Ok(())
    }

    /// Have a sheet check `thing` as it checks `like`: in the same role and
    /// reading the same of it. A sheet that cannot run on both keeps `like`.
    pub fn cover_like(&self, p: &Principal, id: NodeRef, like: NodeRef, thing: NodeRef) -> SesResult<()> {
        if !self.covering(id, thing)?.is_empty() {
            return Ok(());
        }
        let edges = self.graph.edges_at(&id, Some(kinds::CHECK_OF))?;
        let role = edges.iter().find(|e| e.role("check") == Some(id) && e.role("thing") == Some(like)).and_then(|e| e.attr("role")).unwrap_or_default().to_string();
        let reads: Vec<ThingInput> = self.reads_of(id)?.into_iter().filter(|r| r.thing == like).map(|r| ThingInput { thing, ..r }).collect();
        self.cover(p, id, &CheckOf { thing, role })?;
        self.read_also(p, id, thing, reads).inspect_err(|_| {
            let _ = self.uncover(p, id, thing);
        })
    }

    /// Take `thing` off a sheet, with what the sheet reads from it.
    pub fn uncover(&self, p: &Principal, id: NodeRef, thing: NodeRef) -> SesResult<()> {
        let rec = self.may_cover(p, id, thing)?;
        not_issued(&rec.1)?;
        let mut gone = self.covering(id, thing)?;
        for e in self.graph.edges_at(&id, Some(kinds::READS))? {
            if e.role("check") == Some(id) && e.role("thing") == Some(thing) {
                gone.push(e.id);
            }
        }
        if !gone.is_empty() {
            self.graph.apply(gone.into_iter().map(Op::Unlink).collect())?;
            self.record(rec.0, p, &format!("took a member off {}", rec.1.title));
        }
        Ok(())
    }

    fn may_cover(&self, p: &Principal, id: NodeRef, thing: NodeRef) -> SesResult<(NodeRef, Rec)> {
        engineer(p, "say what a sheet checks")?;
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        if let Some(reader) = &self.things
            && reader.project_of(thing)? != project
        {
            return Err(SesError::Invalid("That sheet belongs to another project.".into()));
        }
        Ok((project, rec))
    }

    fn covering(&self, id: NodeRef, thing: NodeRef) -> SesResult<Vec<ses_ports::EdgeId>> {
        Ok(self
            .graph
            .edges_at(&id, Some(kinds::CHECK_OF))?
            .into_iter()
            .filter(|e| e.role("check") == Some(id) && e.role("thing") == Some(thing))
            .map(|e| e.id)
            .collect())
    }

    /// Every check slot in `project`, each with the check that fills it.
    /// A slot is made when a type is applied; running a check of that
    /// thing, as that role, fills it.
    pub fn slots(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<SlotDto>> {
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let Some(reader) = &self.things else {
            return Ok(Vec::new());
        };
        let mut currents = Currents::new();
        let mut out = Vec::new();
        for (thing, role, method) in reader.expected(project)? {
            let mut check = None;
            let mut stale = false;
            for edge in self.graph.edges_at(&thing, Some(kinds::CHECK_OF))? {
                if edge.role("thing") != Some(thing) || edge.attr("role") != Some(role.as_str()) {
                    continue;
                }
                let Some(id) = edge.role("check") else {
                    continue;
                };
                let (proj, rec) = self.load(id)?;
                if rec.calculator != method {
                    continue;
                }
                stale = self.dto(id, proj, &rec, &mut currents)?.stale;
                check = Some(id);
            }
            out.push(SlotDto {
                thing,
                role,
                method,
                check,
                stale,
            });
        }
        Ok(out)
    }

    fn reads_of(&self, id: NodeRef) -> SesResult<Vec<ThingInput>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&id, Some(kinds::READS))? {
            if edge.role("check") != Some(id) {
                continue;
            }
            let (Some(thing), Some(field), Some(reading), Some(unit)) = (
                edge.role("thing"),
                edge.attr("field"),
                edge.attr("reading"),
                edge.attr("unit"),
            ) else {
                continue;
            };
            out.push(ThingInput {
                field: field.into(),
                thing,
                reading: reading.into(),
                unit: unit.into(),
                low: edge.attr("low") == Some("1"),
            });
        }
        out.sort_by(|a, b| a.field.cmp(&b.field));
        Ok(out)
    }

    fn create_with(
        &self,
        p: &Principal,
        project: NodeRef,
        new: NewNode,
        of: &[CheckOf],
        reads: &[ThingInput],
        grouped: bool,
    ) -> SesResult<CalcNodeDto> {
        engineer(p, "run analyses")?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        let method = self.registry.find(&new.method).map_err(calc_error)?;
        // A blank calc starts from the project's values; one created with
        // inputs (a copy, an import) keeps its numbers unless told to link.
        let blank = new.input.is_none();
        let mut input = new.input.unwrap_or_else(|| method.blank());
        if blank && let Some(started) = self.started(method.as_ref(), project, &input)? {
            input = started;
        }
        check_input(&input)?;
        let links = match &new.links {
            Some(choices) => self.checked_links(method.as_ref(), project, &[], choices)?,
            None if new.copy_of.is_some() => self.links_to_copy(method.as_ref(), project, new.copy_of)?,
            None if blank => self.auto_links(method.as_ref(), project, &[])?,
            None => Vec::new(),
        };
        // A copy of an example is still one.
        let own = match new.copy_of {
            Some(from) => self.load(from)?.1.own,
            None => !blank,
        };
        // A copy goes on from where the other one is.
        let starts = match new.copy_of {
            Some(from) => {
                let from = self.load(from)?.1;
                untouched(&from.starts, &from.input, &input, &new.exprs)
            }
            None if blank && new.links.is_none() => method
                .links()
                .iter()
                .filter(|f| f.follows() && !new.exprs.contains_key(f.path))
                .map(|f| f.path.to_string())
                .collect(),
            None => BTreeSet::new(),
        };
        let links = self.fill_blanks(method.as_ref(), project, &input, &new.exprs, &starts, links, reads)?;
        let ev = self.evaluate(method.as_ref(), project, None, &input, &new.exprs, &links, reads)?;
        let input = ev.input.clone();
        let title = title(method.as_ref(), &new.title)?;

        let mut rec = Rec {
            calculator: method.id().to_string(),
            version: 0,
            method_version: None,
            title,
            input,
            exprs: new.exprs,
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
            own,
            starts: unlinked(starts, &links),
        };
        rec.apply(method.as_ref(), ev);

        let node = self.graph.alloc_node(spaces::ANALYSIS_RUN)?;
        let mut ops = vec![
            record::put(node, &rec)?,
            Op::Link(record::author_edge(node, p.person)),
            Op::Link(NewEdge::new(
                kinds::ABOUT,
                vec![
                    Endpoint::new("run", node),
                    Endpoint::new("project", project),
                ],
            )),
        ];
        input_links(node, &rec.bindings, &mut ops);
        link_edges(node, &links, &mut ops);
        for o in of {
            ops.push(Op::Link(of_edge(node, o, grouped)));
        }
        for r in reads {
            ops.push(Op::Link(read_edge(node, r)));
        }
        self.gives_ops(node, project, method.as_ref(), &rec, &mut ops)?;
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
        let reads = self.reads_of(id)?;
        let had = self.links_of(id)?;
        // A number the engineer changed is theirs from here on.
        let starts = untouched(&rec.starts, &rec.input, &save.input, &save.exprs);
        let links = self.fill_blanks(method.as_ref(), project, &save.input, &save.exprs, &starts, had.clone(), &reads)?;
        let ev = self.evaluate(method.as_ref(), project, Some(id), &save.input, &save.exprs, &links, &reads)?;
        let title = title(method.as_ref(), &save.title)?;

        let changed = rec.title != title || rec.input != ev.input || rec.exprs != save.exprs;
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
        rec.own |= ses_calc::example::start_changed(method.as_ref(), &rec.input, &ev.input);
        rec.input = ev.input.clone();
        rec.exprs = save.exprs;
        rec.starts = unlinked(starts, &links);
        rec.updated_at = Some(now);
        rec.apply(method.as_ref(), ev);
        ops.push(record::put(id, &rec)?);
        link_edges(id, &added(&had, &links), &mut ops);
        self.unlink_inputs(id, &mut ops)?;
        input_links(id, &rec.bindings, &mut ops);
        self.gives_ops(id, project, method.as_ref(), &rec, &mut ops)?;
        self.graph.apply(ops)?;
        let dto = self.dto(id, project, &rec, &mut Currents::new())?;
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
        self.offer_ops(id, &mut ops)?;
        self.tries_ops(id, &mut ops)?;
        // What it gave goes with it: a sheet that used one says so.
        self.ungive_ops(id, &mut ops)?;
        for edge in self.graph.edges_at(&id, None)? {
            if edge.kind != ses_codes::registry::kinds::VALUE_OF {
                ops.push(Op::Unlink(edge.id));
            }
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
        let exprs = method.migrate_exprs(rec.stored_version(), &rec.input, rec.exprs.clone());
        let (input, ev, _) = self.upgraded(method.as_ref(), project, id, &rec, &exprs)?;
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
        let exprs = method.migrate_exprs(from, &rec.input, rec.exprs.clone());
        let (input, ev, new_links) = self.upgraded(method.as_ref(), project, id, &rec, &exprs)?;
        let mut ops: Vec<Op> = expect.op(id).into_iter().collect();
        self.snapshot(id, &rec, &mut ops)?;
        rec.exprs = exprs;
        rec.input = input;
        rec.starts = unlinked(std::mem::take(&mut rec.starts), &new_links);
        rec.updated_at = Some(now_ms());
        rec.apply(method.as_ref(), ev);
        ops.push(record::put(id, &rec)?);
        link_edges(id, &new_links, &mut ops);
        self.unlink_inputs(id, &mut ops)?;
        input_links(id, &rec.bindings, &mut ops);
        self.gives_ops(id, project, method.as_ref(), &rec, &mut ops)?;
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
            let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
            if let Some(why) = method.not_for_issue() {
                return Err(SesError::Invalid(why));
            }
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
        self.graph.apply(vec![record::put(id, &rec)?])?;
        let verb = if body.issued { "issued" } else { "reopened" };
        self.record(project, p, &format!("{verb} {}", rec.title));
        let dto = self.dto(id, project, &rec, &mut Currents::new())?;
        Ok(dto)
    }

    /// An engineer says the example values are this member's own (ADR 0166).
    /// The numbers and the result stay as they are.
    pub fn use_values(&self, p: &Principal, id: NodeRef) -> SesResult<CalcNodeDto> {
        engineer(p, "run analyses")?;
        let (project, mut rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        not_issued(&rec)?;
        if !rec.own {
            rec.own = true;
            self.graph.apply(vec![record::put(id, &rec)?])?;
            self.record(project, p, &format!("took the example values as the member's own: {}", rec.title));
        }
        self.dto(id, project, &rec, &mut Currents::new())
    }

    // --- links to shared values -----------------------------------------

    /// Link (or unlink) inputs to shared values, then recompute and save.
    /// Each value must be the project's own and denote the concept the
    /// input expects: a wind speed cannot feed f′c.
    pub fn set_links(
        &self,
        p: &Principal,
        id: NodeRef,
        body: SetLinks,
        expect: ExpectVersion,
    ) -> SesResult<CalcNodeDto> {
        let (project, rec) = self.load(id)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        let have = self.links_of(id)?;
        let links = self.checked_links(method.as_ref(), project, &have, &body.links)?;
        self.relink(p, id, links, expect)
    }

    /// Link every unlinked automatic input that has exactly one candidate value of
    /// its concept in the project. Inputs with several candidates (a dead
    /// load: which surface?) are left for the engineer to pick.
    pub fn auto_link(
        &self,
        p: &Principal,
        id: NodeRef,
        expect: ExpectVersion,
    ) -> SesResult<CalcNodeDto> {
        let (project, rec) = self.load(id)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        let have = self.links_of(id)?;
        let links = self.auto_links(method.as_ref(), project, &have)?;
        self.relink(p, id, links, expect)
    }

    fn relink(
        &self,
        p: &Principal,
        id: NodeRef,
        links: Vec<(String, NodeRef)>,
        expect: ExpectVersion,
    ) -> SesResult<CalcNodeDto> {
        engineer(p, "link analyses")?;
        let (project, mut rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        not_issued(&rec)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        pinned(method.as_ref(), &rec)?;
        // A linked input is the project's value: an expression typed there
        // before is no longer what it is worked from.
        rec.exprs.retain(|path, _| !links.iter().any(|(field, _)| field == path));
        let ev = self.evaluate(
            method.as_ref(),
            project,
            Some(id),
            &rec.input,
            &rec.exprs,
            &links,
            &self.reads_of(id)?,
        )?;
        let mut ops: Vec<Op> = expect.op(id).into_iter().collect();
        if ev.input != rec.input {
            self.snapshot(id, &rec, &mut ops)?;
        }
        rec.input = ev.input.clone();
        rec.starts = unlinked(std::mem::take(&mut rec.starts), &links);
        rec.updated_at = Some(now_ms());
        rec.apply(method.as_ref(), ev);
        ops.push(record::put(id, &rec)?);
        self.unlink_inputs(id, &mut ops)?;
        for edge in self.graph.edges_at(&id, Some(kinds::LINK))? {
            if edge.role("consumer") == Some(id) {
                ops.push(Op::Unlink(edge.id));
            }
        }
        input_links(id, &rec.bindings, &mut ops);
        link_edges(id, &links, &mut ops);
        self.gives_ops(id, project, method.as_ref(), &rec, &mut ops)?;
        self.graph.apply(ops)?;
        self.record(project, p, &format!("linked inputs of {}", rec.title));
        let dto = self.dto(id, project, &rec, &mut Currents::new())?;
        Ok(dto)
    }

    /// `have` with `choices` applied, each checked.
    fn checked_links(
        &self,
        method: &dyn Method,
        project: NodeRef,
        have: &[(String, NodeRef)],
        choices: &[LinkChoice],
    ) -> SesResult<Vec<(String, NodeRef)>> {
        let mut out: BTreeMap<String, NodeRef> = have.iter().cloned().collect();
        for c in choices {
            let Some(field) = method.links().iter().find(|f| f.path == c.field) else {
                return Err(SesError::Invalid(format!(
                    "{} has no linkable input '{}'.",
                    method.name(),
                    c.field
                )));
            };
            let Some(node) = c.value else {
                out.remove(&c.field);
                continue;
            };
            if field.is_pick() {
                let Some(pick) = ses_codes::picks::read_pick(self.graph.as_ref(), &node)? else {
                    return Err(SesError::Invalid(format!("{} can only follow a project pick.", field.label)));
                };
                let owner = ses_ports::GraphExt::follow(self.graph.as_ref(), &node, ses_codes::registry::kinds::PICK_OF, "owner")?;
                if owner != Some(project) || pick.criterion != field.concept {
                    return Err(SesError::Invalid(format!(
                        "{} follows the project's {}, not {}.",
                        field.label, field.concept, pick.criterion_label
                    )));
                }
                out.insert(c.field.clone(), node);
                continue;
            }
            let Some(v) = ses_codes::read_value(self.graph.as_ref(), &node)? else {
                return Err(SesError::Invalid("That value no longer exists.".into()));
            };
            let owner = match ses_codes::owner_of(self.graph.as_ref(), &node)? {
                Some(calc) if calc.space == spaces::ANALYSIS_RUN.id => Some(self.project_of_calc(calc)?),
                other => other,
            };
            if owner != Some(project) {
                return Err(SesError::Invalid(format!(
                    "{} belongs to another project.",
                    v.label
                )));
            }
            if v.concept.as_deref() != Some(field.concept) {
                return Err(SesError::Invalid(format!(
                    "{} is {}, but {} expects {}.",
                    v.label,
                    v.concept.as_deref().unwrap_or("untyped"),
                    field.label,
                    field.concept
                )));
            }
            out.insert(c.field.clone(), node);
        }
        Ok(out.into_iter().collect())
    }

    /// The links of the calc `from`, for a copy of it in `project`.
    fn links_to_copy(&self, method: &dyn Method, project: NodeRef, from: Option<NodeRef>) -> SesResult<Vec<(String, NodeRef)>> {
        let Some(from) = from else { return Ok(Vec::new()) };
        let (of, rec) = self.load(from)?;
        if of != project || rec.calculator != method.id() {
            return Ok(Vec::new());
        }
        self.links_of(from)
    }

    fn auto_links(
        &self,
        method: &dyn Method,
        project: NodeRef,
        have: &[(String, NodeRef)],
    ) -> SesResult<Vec<(String, NodeRef)>> {
        let mut out: BTreeMap<String, NodeRef> = have.iter().cloned().collect();
        if method.links().is_empty() {
            return Ok(out.into_iter().collect());
        }
        for source in &self.sources {
            source.publish_values(project)?;
        }
        let values = ses_codes::values_of(self.graph.as_ref(), &project)?;
        let picks = ses_codes::picks::picks_of(self.graph.as_ref(), &project)?;
        for field in method.links() {
            if out.contains_key(field.path) || !field.auto {
                continue;
            }
            if field.is_pick() {
                if let Some(p) = picks.iter().find(|p| p.criterion == field.concept) {
                    out.insert(field.path.to_string(), p.node);
                }
                continue;
            }
            if !filled_in(&values, field.concept) {
                continue;
            }
            let mut fits = values
                .iter()
                .filter(|v| v.concept.as_deref() == Some(field.concept));
            if let (Some(only), None) = (fits.next(), fits.next()) {
                out.insert(field.path.to_string(), only.node);
            }
        }
        Ok(out.into_iter().collect())
    }

    /// `links`, with one more for each input that has exactly one value of
    /// its concept in the project and is either blank where the method cannot
    /// do without it ([`ses_calc::LinkField::needed`]) or in `starts`: still
    /// at the number the sheet started with. A number typed, an expression or
    /// a thing in the box is the engineer's and stays.
    #[allow(clippy::too_many_arguments)]
    fn fill_blanks(
        &self,
        method: &dyn Method,
        project: NodeRef,
        input: &Value,
        exprs: &ses_calc::exprs::Exprs,
        starts: &BTreeSet<String>,
        mut links: Vec<(String, NodeRef)>,
        reads: &[ThingInput],
    ) -> SesResult<Vec<(String, NodeRef)>> {
        let open: Vec<&ses_calc::LinkField> = open_inputs(method, input, exprs, starts)
            .filter(|f| !links.iter().any(|(p, _)| p == f.path) && !reads.iter().any(|r| r.field == f.path))
            .collect();
        if open.is_empty() {
            return Ok(links);
        }
        for source in &self.sources {
            source.publish_values(project)?;
        }
        let values = ses_codes::values_of(self.graph.as_ref(), &project)?;
        let picks = ses_codes::picks::picks_of(self.graph.as_ref(), &project)?;
        for field in open {
            if field.is_pick() {
                if let Some(p) = picks.iter().find(|p| p.criterion == field.concept) {
                    links.push((field.path.to_string(), p.node));
                }
                continue;
            }
            if !filled_in(&values, field.concept) {
                continue;
            }
            let mut fits = values.iter().filter(|v| v.concept.as_deref() == Some(field.concept));
            if let (Some(only), None) = (fits.next(), fits.next()) {
                links.push((field.path.to_string(), only.node));
            }
        }
        links.sort();
        Ok(links)
    }

    /// Whether running `rec` again would change what an input nobody typed
    /// reads: the project has its value now, or the run is from before a
    /// blank was told from zero.
    fn blank_moved(&self, id: NodeRef, project: NodeRef, method: &dyn Method, rec: &Rec) -> SesResult<bool> {
        if open_inputs(method, &rec.input, &rec.exprs, &rec.starts).next().is_none() {
            return Ok(false);
        }
        let blank = open_inputs(method, &rec.input, &rec.exprs, &BTreeSet::new()).next().is_some();
        if blank && rec.stored_version() < method.version() {
            return Ok(true);
        }
        let had = self.links_of(id)?;
        let now = self.fill_blanks(method, project, &rec.input, &rec.exprs, &rec.starts, had.clone(), &self.reads_of(id)?)?;
        Ok(now.len() > had.len())
    }

    /// The calc's links, field -> value node.
    fn links_of(&self, id: NodeRef) -> SesResult<Vec<(String, NodeRef)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&id, Some(kinds::LINK))? {
            if edge.role("consumer") != Some(id) {
                continue;
            }
            if let (Some(field), Some(source)) = (edge.attr("field"), edge.role("source")) {
                out.push((field.to_string(), source));
            }
        }
        out.sort();
        Ok(out)
    }

    fn link_dtos(
        &self,
        id: NodeRef,
        method: &dyn Method,
        bindings: &[BindingDto],
        starts: &BTreeSet<String>,
    ) -> SesResult<Vec<LinkDto>> {
        let links = self.links_of(id)?;
        let mut out = Vec::new();
        for f in method.links() {
            let node = links.iter().find(|(p, _)| p == f.path).map(|(_, n)| *n);
            if f.is_pick() {
                let pick = match node {
                    Some(n) => ses_codes::picks::read_pick(self.graph.as_ref(), &n)?,
                    None => None,
                };
                let port = link_port(f.path);
                out.push(LinkDto {
                    field: f.path.to_string(),
                    label: f.label.to_string(),
                    concept: f.concept.to_string(),
                    unit: String::new(),
                    value: node,
                    value_label: pick.as_ref().map(|p| format!("{}: {}", p.criterion_label, p.label)),
                    value_now: None,
                    stale: bindings.iter().any(|b| b.port == port && b.stale)
                        || (node.is_some() && !bindings.iter().any(|b| b.port == port)),
                    start: starts.contains(f.path),
                });
                continue;
            }
            let value = match node {
                Some(n) => ses_codes::read_value(self.graph.as_ref(), &n)?,
                None => None,
            };
            let port = link_port(f.path);
            out.push(LinkDto {
                field: f.path.to_string(),
                label: f.label.to_string(),
                concept: f.concept.to_string(),
                unit: f.unit.to_string(),
                value: node,
                value_label: value.as_ref().map(|v| v.label.clone()),
                value_now: value
                    .as_ref()
                    .and_then(|v| ses_calc::units::convert(v.value, &v.unit, f.unit)),
                stale: bindings.iter().any(|b| b.port == port && b.stale)
                    || (node.is_some() && !bindings.iter().any(|b| b.port == port)),
                start: starts.contains(f.path),
            });
        }
        Ok(out)
    }

    // --- queries ---------------------------------------------------------

    pub fn get(&self, p: &Principal, id: NodeRef) -> SesResult<CalcNodeDto> {
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, false)?;
        self.dto(id, project, &rec, &mut Currents::new())
    }

    /// The calc's page as a bigraph, with every formula on it computed
    /// again (ADR 0100). `None` when its method does not describe its page.
    pub fn page(&self, p: &Principal, id: NodeRef) -> SesResult<Option<crate::dto::PageDto>> {
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let Ok(method) = self.registry.find(&rec.calculator) else {
            return Ok(None);
        };
        let outcome = ses_calc::Outcome::new(rec.result.clone())
            .governing(rec.governing.clone())
            .passes(rec.passes.unwrap_or(true));
        let kernels = method.kernels(&rec.input, &outcome);
        Ok(method.page(&rec.input, &outcome).map(|page| {
            let run = kernels.map(|k| {
                let r = page.run(&k, &Default::default());
                crate::dto::PageRunDto {
                    differs: page.differs(&r).into_iter().map(|d| (d.value, d.run)).collect(),
                    waves: r.waves,
                    failed: r.failed,
                }
            });
            crate::dto::PageDto {
                calc: id,
                checks: ses_codes::page_check::check_page(&page),
                page,
                run,
            }
        }))
    }

    /// A project's calcs, most recently saved first.
    pub fn list(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<CalcNodeDto>> {
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let mut currents = Currents::new();
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::ABOUT))? {
            let Some(id) = edge.role("run") else { continue };
            if let Some(rec) = record::read(self.graph.as_ref(), id, kinds::INPUT)? {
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
            let Some(rec) = record::read(self.graph.as_ref(), rev, record::refs::WAS_INPUT)? else {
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

    /// Re-run the stale checks of `project` along its flows (system-core
    /// step 8): wave by wave, each wave's checks together. A check upstream
    /// runs before every check it feeds, so one pass brings the chain up to
    /// date. Checks of things on a flow loop are not run.
    pub fn run_flows(&self, p: &Principal, project: NodeRef) -> SesResult<FlowRunDto> {
        engineer(p, "run analyses")?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        let reader = self
            .things
            .as_ref()
            .ok_or_else(|| SesError::Invalid("This server cannot read things for checks.".into()))?;
        let flows: Vec<ses_system::Flow> = reader
            .flows(project)?
            .into_iter()
            .map(|f| ses_system::Flow {
                quantity: ses_system::Quantity::new(f.quantity),
                from: ses_system::Port::new(f.from.to_string().as_str(), "out"),
                to: f.to.iter().map(|t| ses_system::Port::new(t.to_string().as_str(), "in")).collect(),
                share: ses_system::Share::Each,
            })
            .collect();
        let plan = ses_system::waves(&flows);
        let node = |id: &ses_system::ThingId| -> SesResult<NodeRef> {
            id.as_str()
                .parse()
                .map_err(|_| SesError::Internal(format!("{id} is not a node")))
        };
        let mut out = FlowRunDto {
            loops: plan.loops.iter().map(node).collect::<SesResult<_>>()?,
            ..Default::default()
        };
        for wave in &plan.waves {
            // Which checks are stale is asked now, after the waves above ran.
            let mut due = Vec::new();
            let mut currents = Currents::new();
            for thing in wave {
                let thing = node(thing)?;
                for edge in self.graph.edges_at(&thing, Some(kinds::CHECK_OF))? {
                    let Some(id) = edge.role("check").filter(|_| edge.role("thing") == Some(thing)) else {
                        continue;
                    };
                    if due.iter().any(|(d, _)| *d == id) {
                        continue;
                    }
                    let (proj, rec) = self.load(id)?;
                    if self.dto(id, proj, &rec, &mut currents)?.stale {
                        due.push((id, rec.input.clone()));
                    }
                }
            }
            if due.is_empty() {
                continue;
            }
            let results: Vec<(NodeRef, SesResult<CalcNodeDto>)> = std::thread::scope(|scope| {
                let jobs: Vec<_> = due
                    .iter()
                    .map(|(id, input)| {
                        let (id, input) = (*id, input.clone());
                        scope.spawn(move || {
                            let (title, exprs) = self.load(id).map(|(_, r)| (r.title, r.exprs)).unwrap_or_default();
                            (id, self.save(p, id, SaveNode { title, input, exprs }, ExpectVersion::default()))
                        })
                    })
                    .collect();
                jobs.into_iter()
                    .map(|j| j.join().expect("a check run panicked"))
                    .collect()
            });
            let mut ran = Vec::new();
            for (id, r) in results {
                match r {
                    Ok(_) => ran.push(id),
                    Err(e) => out.failed.push((id, e.to_string())),
                }
            }
            ran.sort();
            out.waves.push(ran);
        }
        Ok(out)
    }

    /// One input read from one thing: a reading (converted to `r.unit`) or
    /// what flows in. Records where it came from in `bindings`.
    fn read_thing_input(
        &self,
        r: &ThingInput,
        bindings: &mut BTreeMap<String, BindingRec>,
    ) -> SesResult<Value> {
        let reader = self.things.as_ref().ok_or_else(|| {
            SesError::Invalid("This server cannot read things for checks.".into())
        })?;
        if let Some(quantity) = r.reading.strip_prefix(FLOW_READING) {
            return self.flow_in(reader.as_ref(), r, quantity, bindings);
        }
        let got = reader.read(r.thing, &r.reading)?;
        // Feet and inches by division, so 39" reads as exactly 3.25 ft.
        let number = match r.unit.as_str() {
            "in" => Some(got.inches),
            "ft" => Some(got.inches / 12.0),
            unit => ses_calc::units::convert(got.inches, "in", unit),
        }
        .ok_or_else(|| SesError::Invalid(format!("A length cannot be read as {}.", r.unit)))?;
        for (i, n) in got.from.iter().enumerate() {
            bindings.insert(
                format!("{GEO_PREFIX}{}#{i}", r.field),
                BindingRec {
                    lost: false,
                    source: Some(*n),
                    version: Some(self.graph.version(n)?),
                    revision: 0,
                },
            );
        }
        Ok(Value::from(number))
    }

    /// What flows into `r.thing`: the sum of each upstream check's pass of
    /// `quantity`, shared out by the flow. Records each upstream check at
    /// its version, or the upstream thing as lost when it has no check yet.
    ///
    /// `reading` is `<quantity>` or `<quantity>/<pointer>`: the pointer
    /// picks a number out of what is passed (`lateral/wind_lb`). A keyed
    /// pass gives each end the entry named by its port (a grid line); ends
    /// with the same port share that entry. Shares: `each` (whole), `equal`,
    /// `length` (by each end's `size.x`, recorded so a length change stales
    /// the check).
    fn flow_in(
        &self,
        reader: &dyn ses_ports::ThingReader,
        r: &ThingInput,
        reading: &str,
        bindings: &mut BTreeMap<String, BindingRec>,
    ) -> SesResult<Value> {
        let (quantity, sub) = match reading.split_once('/') {
            Some((q, rest)) => (q, Some(format!("/{rest}"))),
            None => (reading, None),
        };
        let project = reader.project_of(r.thing)?;
        let mut loads = ses_check::CaseLoads::default();
        let mut number = 0.0;
        let mut n = 0;
        let mut geo = 0;
        let bind = |bindings: &mut BTreeMap<String, BindingRec>,
                        key: String,
                        source: NodeRef,
                        version: Option<u64>,
                        lost: bool| {
            bindings.insert(
                key,
                BindingRec {
                    lost,
                    source: Some(source),
                    version,
                    revision: 0,
                },
            );
        };
        for flow in reader.flows(project)? {
            if flow.quantity != quantity {
                continue;
            }
            let Some(at) = flow.to.iter().position(|t| *t == r.thing) else {
                continue;
            };
            let port = flow.ports.get(at).cloned().unwrap_or_else(|| "in".into());
            let mut found = false;
            for edge in self.graph.edges_at(&flow.from, Some(kinds::CHECK_OF))? {
                let Some(up) = edge.role("check").filter(|_| edge.role("thing") == Some(flow.from)) else {
                    continue;
                };
                let (_, rec) = self.load(up)?;
                let Some(pass) = self
                    .registry
                    .get(&rec.calculator)
                    .and_then(|m| m.passes().iter().find(|p| p.quantity == quantity).copied())
                else {
                    continue;
                };
                bind(
                    bindings,
                    format!("{FLOW_PREFIX}{}#{n}", r.field),
                    up,
                    Some(self.graph.version(&up)?),
                    false,
                );
                n += 1;
                found = true;
                let mut value = rec.result.pointer(pass.path).cloned().unwrap_or(Value::Null);
                // A keyed pass: this end's own entry; the ends sharing it are
                // the ones with the same port.
                let peers: Vec<usize> = match pass.key {
                    Some(key) => {
                        value = value
                            .as_array()
                            .and_then(|a| a.iter().find(|e| e.get(key).and_then(Value::as_str) == Some(port.as_str())))
                            .cloned()
                            .ok_or_else(|| {
                                SesError::Invalid(format!(
                                    "{} has no {key} \"{port}\" to pass on: check the flow's port against its {key}s.",
                                    rec.calculator
                                ))
                            })?;
                        (0..flow.to.len())
                            .filter(|i| flow.ports.get(*i).map(String::as_str).unwrap_or("in") == port)
                            .collect()
                    }
                    None => (0..flow.to.len()).collect(),
                };
                let fraction = match flow.share.as_str() {
                    "each" => 1.0,
                    "equal" => 1.0 / peers.len() as f64,
                    "length" => {
                        let mut mine = 0.0;
                        let mut all = 0.0;
                        for i in &peers {
                            let got = reader.read(flow.to[*i], "size.x")?;
                            for from in &got.from {
                                bind(
                                    bindings,
                                    format!("{GEO_PREFIX}{}~len#{geo}", r.field),
                                    *from,
                                    Some(self.graph.version(from)?),
                                    false,
                                );
                                geo += 1;
                            }
                            all += got.inches;
                            if *i == at {
                                mine = got.inches;
                            }
                        }
                        if all > 0.0 { mine / all } else { 1.0 / peers.len() as f64 }
                    }
                    other => {
                        return Err(SesError::Invalid(format!(
                            "A {other} share is not worked out yet: use each, equal or length."
                        )));
                    }
                };
                if let Some(sub) = &sub {
                    value = value.pointer(sub).cloned().unwrap_or(Value::Null);
                }
                match (&value, pass.kind, &sub) {
                    (Value::Number(x), _, _) => number += x.as_f64().unwrap_or(0.0) * fraction,
                    (Value::Null, _, _) => {}
                    (_, PortKind::CaseLoads, None) => {
                        let got: ses_check::CaseLoads = serde_json::from_value(value)
                            .map_err(|e| SesError::Internal(format!("{}: {e}", rec.calculator)))?;
                        for l in &got.loads {
                            loads.push(ses_check::CaseLoad::new(
                                l.case,
                                l.axial * fraction,
                                l.shear * fraction,
                                l.moment * fraction,
                            ));
                        }
                    }
                    _ => {
                        return Err(SesError::Invalid(format!(
                            "{} passes {quantity} in a form that cannot be added up: read a number out of it ({quantity}/<field>).",
                            rec.calculator
                        )));
                    }
                }
            }
            if !found {
                // Nothing upstream is checked yet: lost until it is.
                bind(bindings, format!("{FLOW_PREFIX}{}#{n}", r.field), flow.from, None, true);
                n += 1;
            }
        }
        if sub.is_some() {
            return Ok(Value::from(number));
        }
        serde_json::to_value(loads).map_err(|e| SesError::Internal(e.to_string()))
    }

    /// Whether the check `id` (upstream of another) is stale itself.
    fn upstream_stale(&self, id: NodeRef, cache: &mut Currents) -> SesResult<bool> {
        let depth = UPSTREAM_DEPTH.with(|d| d.get());
        if depth > 64 {
            return Ok(true);
        }
        let Ok((project, rec)) = self.load(id) else {
            return Ok(true);
        };
        UPSTREAM_DEPTH.with(|d| d.set(depth + 1));
        let r = self.dto(id, project, &rec, cache).map(|d| d.stale);
        UPSTREAM_DEPTH.with(|d| d.set(depth));
        r
    }

    // --- internals -------------------------------------------------------

    /// A load names a wood-diaphragm calc. That result is bound under
    /// `diaphragm` (one legacy id, or the only id) and `diaphragms` (every
    /// id). The edge makes this calc stale when the diaphragm changes.
    /// Entered loads do not read one.
    fn bind_diaphragm(
        &self,
        method: &dyn Method,
        project: NodeRef,
        input: &Value,
        values: &mut BTreeMap<String, Value>,
        bindings: &mut BTreeMap<String, BindingRec>,
    ) -> SesResult<()> {
        if !method.ports().iter().any(|p| p.name == "diaphragm") {
            return Ok(());
        }
        let ids = ses_calc::loads::diaphragm_ids(input);
        if ids.is_empty() {
            return Ok(());
        }
        let legacy = input
            .get("load_source")
            .and_then(Value::as_str)
            .filter(|s| *s == "diaphragm")
            .and_then(|_| input.get("diaphragm_id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut map = serde_json::Map::new();
        for id in &ids {
            let (node, result, version) = self.diaphragm_result(project, id)?;
            map.insert(id.clone(), result);
            let key = if legacy.as_deref() == Some(id.as_str()) {
                "diaphragm".to_string()
            } else {
                format!("diaphragm:{id}")
            };
            bindings.insert(
                key,
                BindingRec {
                    lost: false,
                    source: Some(node),
                    version: Some(version),
                    revision: 0,
                },
            );
        }
        let primary = legacy
            .as_ref()
            .or_else(|| (ids.len() == 1).then(|| ids.first()).flatten());
        if let Some(id) = primary {
            if let Some(result) = map.get(id) {
                values.insert("diaphragm".into(), result.clone());
                if legacy.is_none() {
                    // The only load-level link still fills the single port.
                    if let Some(b) = bindings.remove(&format!("diaphragm:{id}")) {
                        bindings.insert("diaphragm".into(), b);
                    }
                }
            }
        }
        values.insert("diaphragms".into(), Value::Object(map));
        Ok(())
    }

    fn diaphragm_result(
        &self,
        project: NodeRef,
        id: &str,
    ) -> SesResult<(NodeRef, Value, u64)> {
        let node: NodeRef = id
            .parse()
            .map_err(|_| SesError::Invalid("The diaphragm run id is not a calculation.".into()))?;
        let (owner, rec) = self.load(node)?;
        if owner != project {
            return Err(SesError::Invalid(
                "That diaphragm is on another project.".into(),
            ));
        }
        if rec.calculator != "wood_diaphragm" {
            return Err(SesError::Invalid("Link a wood diaphragm run.".into()));
        }
        let version = self.graph.version(&node)?;
        Ok((node, rec.result, version))
    }

    /// Run `method` on `input` as calc `id` (none: not saved yet), with every
    /// value it reads as it is now: linked inputs, things, expressions, ports.
    #[allow(clippy::too_many_arguments)]
    /// A blank `input` with the project's starting values on it (ADR 0221).
    fn started(&self, method: &dyn Method, project: NodeRef, input: &Value) -> SesResult<Option<Value>> {
        let mut values = BTreeMap::new();
        for port in method.ports().iter().filter(|p| p.name == "criteria") {
            if let Some(s) = self.sources.iter().find(|s| s.kind() == port.kind) {
                values.insert(port.name.to_string(), s.resolve(project)?.value);
            }
        }
        Ok(method.starts_in_project(ses_calc::Inputs::new(input, &values)))
    }

    fn evaluate(
        &self,
        method: &dyn Method,
        project: NodeRef,
        id: Option<NodeRef>,
        input: &Value,
        exprs: &ses_calc::exprs::Exprs,
        links: &[(String, NodeRef)],
        reads: &[ThingInput],
    ) -> SesResult<Evaluated> {
        let mut values = BTreeMap::new();
        let mut bindings = BTreeMap::new();
        // Linked inputs first: copy each value in, in the unit the method
        // reads, and remember which version was read.
        let mut input = input.clone();
        for (path, node) in links {
            let Some(field) = method.links().iter().find(|f| f.path == path) else {
                continue;
            };
            // A pick (ADR 0047): the input takes the choice the picked
            // option maps to, and remembers the pick's version.
            if field.is_pick() {
                let Some(pick) = ses_codes::picks::read_pick(self.graph.as_ref(), node)? else {
                    continue;
                };
                if let Some(choice) = field.choice_for(&pick.option) {
                    set_pointer(&mut input, path, Value::from(choice))?;
                }
                bindings.insert(
                    link_port(path),
                    BindingRec {
                        lost: false,
                        source: Some(*node),
                        version: Some(pick.version),
                        revision: 0,
                    },
                );
                continue;
            }
            let Some(v) = ses_codes::read_value(self.graph.as_ref(), node)? else {
                continue;
            };
            let number =
                ses_calc::units::convert(v.value, &v.unit, field.unit).ok_or_else(|| {
                    SesError::Invalid(format!(
                        "{} is in {}, which cannot be read as {}.",
                        v.label, v.unit, field.unit
                    ))
                })?;
            set_pointer(&mut input, path, Value::from(number))?;
            bindings.insert(
                link_port(path),
                BindingRec {
                    lost: false,
                    source: Some(*node),
                    version: Some(v.version),
                    revision: 0,
                },
            );
        }
        // Inputs read from things: the number, and each thing it came from
        // at its version. A sheet that covers several things reads each
        // input from every one of them and takes the worst (ADR 0049).
        let mut fields: Vec<(&str, Vec<&ThingInput>)> = Vec::new();
        for r in reads {
            match fields.iter_mut().find(|(f, _)| *f == r.field) {
                Some((_, list)) => list.push(r),
                None => fields.push((r.field.as_str(), vec![r])),
            }
        }
        for (field, list) in fields {
            // What the drawing works out, it works out for all of them at
            // once: only it knows which place is the worst (ADR 0164).
            let things: Vec<NodeRef> = list.iter().map(|r| r.thing).collect();
            if let Some(reader) = &self.things
                && let Some(s) = reader.supply(&things, &list[0].reading)?
            {
                for (i, n) in s.from.iter().enumerate() {
                    let version = Some(self.graph.version(n)?);
                    bindings.insert(format!("{GEO_PREFIX}{field}#{i}"), BindingRec { lost: false, source: Some(*n), version, revision: 0 });
                }
                if !method.fill(&mut input, field, s.value) {
                    return Err(SesError::Internal(format!("bad link path '{field}'")));
                }
                continue;
            }
            let many = list.len() > 1;
            let mut got: Option<Value> = None;
            for (k, r) in list.iter().enumerate() {
                // Each member's bindings get their own names, so one
                // member's change, and only that, marks the sheet stale.
                let named;
                let r: &ThingInput = if many {
                    named = ThingInput {
                        field: format!("{}@{k}", r.field),
                        ..(*r).clone()
                    };
                    &named
                } else {
                    r
                };
                let value = self.read_thing_input(r, &mut bindings)?;
                got = Some(match got {
                    None => value,
                    Some(prev) => worst_of(prev, value, r.low)?,
                });
            }
            if let Some(v) = got {
                if !method.fill(&mut input, field, v) {
                    return Err(SesError::Internal(format!("bad link path '{field}'")));
                }
            }
        }
        // Expressions are the truth of the inputs they are typed in: work
        // them out now that every number they may name is in. One that cannot
        // be worked stops the run; the sheet never runs on an old value in
        // its place (aj, 2026-12-21). A linked input is the project's value,
        // whatever was typed there before.
        let typed: ses_calc::exprs::Exprs = exprs
            .iter()
            .filter(|(path, _)| !links.iter().any(|(f, _)| f == *path) && !reads.iter().any(|r| r.field == **path))
            .map(|(p, e)| (p.clone(), e.clone()))
            .collect();
        bindings.extend(self.settle_names(method, project, id, &mut input, &typed)?.bindings);
        let input = &input;
        for port in method.ports() {
            // A diaphragm is one chosen calc, named in the input, not the
            // project's single source of that kind.
            if port.name == "diaphragm" {
                continue;
            }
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
                    lost: false,
                    source: r.node,
                    version,
                    revision: r.revision,
                },
            );
        }
        self.bind_diaphragm(method, project, input, &mut values, &mut bindings)?;
        let taken = method.from_project(ses_calc::Inputs::new(input, &values));
        let input = taken.as_ref().unwrap_or(input);
        let outcome = self
            .registry
            .evaluate(method.id(), input, &values)
            .map_err(calc_error)?;
        let fingerprint = fingerprint(method.id(), method.version(), input, &values);
        Ok(Evaluated {
            input: input.clone(),
            outcome,
            bindings,
            ports: values,
            fingerprint,
        })
    }

    /// Migrated inputs and the outcome the current version gives them.
    fn upgraded(
        &self,
        method: &dyn Method,
        project: NodeRef,
        id: NodeRef,
        rec: &Rec,
        exprs: &ses_calc::exprs::Exprs,
    ) -> SesResult<(Value, Evaluated, Vec<(String, NodeRef)>)> {
        let from = rec.stored_version();
        if from > method.version() {
            return Err(newer(method, from));
        }
        let input = self
            .registry
            .migrate(method, from, rec.input.clone())
            .map_err(calc_error)?;
        let reads = self.reads_of(id)?;
        let had = self.links_of(id)?;
        let links = self.fill_blanks(method, project, &input, exprs, &rec.starts, had.clone(), &reads)?;
        let ev = self.evaluate(method, project, Some(id), &input, exprs, &links, &reads)?;
        Ok((ev.input.clone(), ev, added(&had, &links)))
    }

    fn snapshot(&self, id: NodeRef, rec: &Rec, ops: &mut Vec<Op>) -> SesResult<()> {
        let snap = self.graph.alloc_node(spaces::ANALYSIS_REVISION)?;
        ops.push(record::put(snap, rec)?);
        ops.push(Op::Link(NewEdge::new(
            kinds::HISTORY,
            vec![Endpoint::new("run", id), Endpoint::new("revision", snap)],
        )));
        ops.push(Op::Link(record::author_edge(snap, rec.author)));
        for (port, b) in &rec.bindings {
            ops.extend(record::input_edge(record::refs::WAS_INPUT, snap, port, b).map(Op::Link));
        }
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
        let rec: Rec = record::read(self.graph.as_ref(), id, kinds::INPUT)?.ok_or_else(missing)?;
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
                        lost: false,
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
        let links = self.links_of(id)?;
        let mut out = Vec::new();
        for (port, b) in recorded {
            let now = if port.starts_with(GEO_PREFIX) || port.starts_with(FLOW_PREFIX) || port.starts_with(project::NAME_PREFIX) {
                // A thing read for a check, or a project value named in an
                // expression: current while it is still there at the version
                // read.
                match b.source {
                    Some(n) if self.graph.get(&n)?.is_some() => Some(n),
                    _ => None,
                }
            } else {
                match port.strip_prefix(LINK_PREFIX) {
                    // A linked input is current while the link still points at
                    // the same value node and that node has not moved.
                    Some(path) => links.iter().find(|(f, _)| f == path).map(|(_, n)| *n),
                    None => {
                        // A diaphragm is one chosen calc, not the project's
                        // current source of that port kind. It stays current
                        // while that calc still exists; its version is
                        // compared below.
                        if port == "diaphragm" || port.starts_with("diaphragm:") {
                            match b.source {
                                Some(n) => match self.load(n) {
                                    Ok(_) => Some(n),
                                    Err(_) => None,
                                },
                                None => None,
                            }
                        } else {
                            self.current(project, kind_of(&port), cache)?
                        }
                    }
                }
            };
            let mut stale = if b.lost || now != b.source {
                true
            } else {
                match (now, b.version) {
                    (Some(n), Some(v)) => self.graph.version(&n)? != v,
                    _ => false,
                }
            };
            // A check fed along a flow is stale while anything upstream is.
            if !stale
                && port.starts_with(FLOW_PREFIX)
                && let Some(up) = now
            {
                stale = self.upstream_stale(up, cache)?;
            }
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
        let links = match &method {
            Some(m) => self.link_dtos(id, m.as_ref(), &bindings, &rec.starts)?,
            None => Vec::new(),
        };
        let stale = bindings.iter().any(|b| b.stale)
            || match &method {
                Some(m) => self.blank_moved(id, project, m.as_ref(), rec)?,
                None => false,
            };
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
            exprs: rec.exprs.clone(),
            result: rec.result.clone(),
            governing: rec.governing.clone(),
            passes: rec.passes,
            warnings: rec.warnings.clone(),
            fingerprint: rec.fingerprint.clone(),
            stale,
            bindings,
            links,
            author: rec.author,
            created_at: rec.created_at,
            updated_at: rec.updated_at,
            issued_at: rec.issued_at,
            own: rec.own,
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
        ops.extend(record::input_edge(kinds::INPUT, id, port, b).map(Op::Link));
    }
}

/// `check.of`: the check covers `o.thing` as `o.role`. A sheet the
/// grouper made says so (`by` = `group`), so it may regroup it later; a
/// check made by hand is the engineer's and is never moved (ADR 0049).
fn of_edge(check: NodeRef, o: &CheckOf, grouped: bool) -> NewEdge {
    let e = NewEdge::new(
        kinds::CHECK_OF,
        vec![Endpoint::new("check", check), Endpoint::new("thing", o.thing)],
    )
    .attr("role", o.role.clone());
    if grouped { e.attr("by", BY_GROUP) } else { e }
}

/// `check.reads`: `r.field` is read from `r.thing`.
fn read_edge(check: NodeRef, r: &ThingInput) -> NewEdge {
    let e = NewEdge::new(
        kinds::READS,
        vec![Endpoint::new("check", check), Endpoint::new("thing", r.thing)],
    )
    .attr("field", r.field.clone())
    .attr("reading", r.reading.clone())
    .attr("unit", r.unit.clone());
    if r.low { e.attr("low", "1") } else { e }
}

/// The `by` of a `check.of` edge the grouper wrote.
const BY_GROUP: &str = "group";

/// Bindings of linked inputs are named `field:<json pointer>`.
const LINK_PREFIX: &str = "field:";
/// Bindings of inputs read from things are `geo:<json pointer>#<n>`, one
/// per thing the reading came from.
const GEO_PREFIX: &str = "geo:";
/// Bindings of inputs fed along a flow are `flow:<json pointer>#<n>`, one
/// per upstream check (or per upstream thing that has none: lost).
const FLOW_PREFIX: &str = "flow:";
/// A reading named `flow.<quantity>` is what flows into the thing.
const FLOW_READING: &str = "flow.";

/// The worse of two values read for one input from two things (ADR 0049).
/// Numbers: the bigger, or the smaller when `low`. Case loads: case by
/// case, each of axial, shear and moment takes the one of larger size,
/// sign kept.
fn worst_of(a: Value, b: Value, low: bool) -> SesResult<Value> {
    match (&a, &b) {
        (Value::Null, _) => Ok(b),
        (_, Value::Null) => Ok(a),
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
            Ok(Value::from(if low { x.min(y) } else { x.max(y) }))
        }
        _ => {
            let bad = |e: serde_json::Error| SesError::Invalid(format!("Two members feed this input in forms that cannot be compared: {e}"));
            let x: ses_check::CaseLoads = serde_json::from_value(a).map_err(bad)?;
            let y: ses_check::CaseLoads = serde_json::from_value(b).map_err(bad)?;
            let pick = |p: f64, q: f64| if q.abs() > p.abs() { q } else { p };
            let mut out = x.clone();
            for l in &y.loads {
                match out.loads.iter_mut().find(|o| o.case == l.case) {
                    Some(o) => {
                        o.axial = pick(o.axial, l.axial);
                        o.shear = pick(o.shear, l.shear);
                        o.moment = pick(o.moment, l.moment);
                    }
                    None => out.loads.push(*l),
                }
            }
            serde_json::to_value(out).map_err(|e| SesError::Internal(e.to_string()))
        }
    }
}

thread_local! {
    /// How deep the upstream staleness walk is. Flows are acyclic; a loop
    /// is cut off here and reads as stale.
    static UPSTREAM_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn link_port(path: &str) -> String {
    format!("{LINK_PREFIX}{path}")
}

/// The inputs nobody typed, with no expression in them: those `method`
/// cannot do without that `input` leaves blank, and those in `starts`.
fn open_inputs<'a>(
    method: &'a dyn Method,
    input: &'a Value,
    exprs: &'a ses_calc::exprs::Exprs,
    starts: &'a BTreeSet<String>,
) -> impl Iterator<Item = &'a ses_calc::LinkField> + 'a {
    method
        .links()
        .iter()
        .filter(move |f| {
            let blank = || f.needed && input.pointer(f.path).is_none_or(Value::is_null);
            !exprs.contains_key(f.path) && (starts.contains(f.path) || blank())
        })
}

/// Whether the project has filled in what `concept` is worked from. Until
/// the ground snow is entered every snow load of the project reads zero, and
/// that zero must not go into a sheet by itself. The engineer can link it.
fn filled_in(values: &[ses_codes::SharedValue], concept: &str) -> bool {
    let snow = concept.starts_with("snow.") || concept == "load.snow";
    !snow || !values.iter().any(|v| v.concept.as_deref() == Some("snow.ground") && v.value == 0.0)
}

/// The `starts` that still hold in `now` what they held in `was`, with no
/// expression typed.
fn untouched(starts: &BTreeSet<String>, was: &Value, now: &Value, exprs: &ses_calc::exprs::Exprs) -> BTreeSet<String> {
    // 30 and 30.0 are one number.
    let same = |a: Option<&Value>, b: Option<&Value>| match (a.and_then(Value::as_f64), b.and_then(Value::as_f64)) {
        (Some(a), Some(b)) => a == b,
        _ => a.filter(|v| !v.is_null()) == b.filter(|v| !v.is_null()),
    };
    starts.iter().filter(|p| !exprs.contains_key(*p) && same(was.pointer(p), now.pointer(p))).cloned().collect()
}

/// `starts` without the inputs `links` fills.
fn unlinked(mut starts: BTreeSet<String>, links: &[(String, NodeRef)]) -> BTreeSet<String> {
    starts.retain(|p| !links.iter().any(|(field, _)| field == p));
    starts
}

/// The links of `now` that `had` does not have.
fn added(had: &[(String, NodeRef)], now: &[(String, NodeRef)]) -> Vec<(String, NodeRef)> {
    now.iter().filter(|l| !had.contains(l)).cloned().collect()
}

fn link_edges(id: NodeRef, links: &[(String, NodeRef)], ops: &mut Vec<Op>) {
    for (field, source) in links {
        ops.push(Op::Link(
            NewEdge::new(
                kinds::LINK,
                vec![
                    Endpoint::new("consumer", id),
                    Endpoint::new("source", *source),
                ],
            )
            .attr("field", field.clone()),
        ));
    }
}

/// Write `value` at JSON pointer `path`, creating objects on the way.
fn set_pointer(root: &mut Value, path: &str, value: Value) -> SesResult<()> {
    let bad = || SesError::Internal(format!("bad link path '{path}'"));
    let mut at = root;
    let mut parts = path
        .strip_prefix('/')
        .ok_or_else(bad)?
        .split('/')
        .peekable();
    while let Some(part) = parts.next() {
        let key = part.replace("~1", "/").replace("~0", "~");
        if !at.is_object() {
            *at = Value::Object(Default::default());
        }
        let obj = at.as_object_mut().ok_or_else(bad)?;
        if parts.peek().is_none() {
            obj.insert(key, value);
            return Ok(());
        }
        at = obj
            .entry(key)
            .or_insert_with(|| Value::Object(Default::default()));
    }
    Err(bad())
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
    for e in graph.edges_at(&source, Some(ses_codes::registry::kinds::VALUE_OF))? {
        // A calc is read through its results too. (A project is not a source.)
        if let Some(v) = e.role("value").filter(|_| source.space == spaces::ANALYSIS_RUN.id && e.role("owner") == Some(source)) {
            queue.push_back((v, 0));
        }
    }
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
                // Those who read one of its results read it.
                for e in graph.edges_at(&r, Some(ses_codes::registry::kinds::VALUE_OF))? {
                    if let Some(v) = e.role("value").filter(|v| seen.insert(*v)) {
                        queue.push_back((v, depth + 1));
                    }
                }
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
