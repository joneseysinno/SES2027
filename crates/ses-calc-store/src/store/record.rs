//! How a calc node is stored (ADR 0036).
//!
//! The store works with [`Rec`], which carries who made the calc and which
//! node each port read. In the graph those are relationships, not fields:
//!
//! | `Rec` field                 | Stored as                                       |
//! |-----------------------------|-------------------------------------------------|
//! | `author`                    | `calc.author` (calc, person)                    |
//! | `bindings[port].source`     | `calc.input` (consumer, source), attr `port`    |
//! | `bindings[port].version`    | that edge's attr `source_version`               |
//! | the same, on a snapshot     | `calc.was_input` (consumer, source): history     |
//! |                             | keeps what a prior save read, but is not walked  |
//! |                             | as a live dependency                            |
//!
//! Everything else is a numbered-field CBOR body. The input and the result
//! are method-defined shapes, so they are keyed CBOR
//! ([`ses_ports::cbor::Keyed`]): binary, each key name once per record.
//! Results are stored, not recomputed on read: a calc made by an older
//! major version of its method must keep showing the numbers that version
//! gave (upgrade review compares them), and an issued calc is evidence.

use std::collections::BTreeMap;

use serde_json::Value;
use ses_calc::{Governing, MethodVersion};
use ses_ports::cbor::Keyed;
use ses_ports::{Edge, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Record, SesError, SesResult, Tag};

use super::{BindingRec, Rec};

/// Edge kinds that replace reference fields.
pub(crate) mod refs {
    /// calc or snapshot (role `calc`) - person (role `person`).
    pub const AUTHOR: &str = "calc.author";
    /// snapshot (role `consumer`) - what that save read (role `source`),
    /// attrs `port`, `source_version`. History only.
    pub const WAS_INPUT: &str = "calc.was_input";
}

/// Tag keys.
pub(crate) mod tag {
    use ses_ports::Tag;
    pub const METHOD: u32 = Tag::FIRST_KEY;
    pub const ISSUED: u32 = Tag::FIRST_KEY + 1;
}

#[derive(Debug, Clone, Copy, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(crate) struct Ver {
    #[n(0)]
    major: u16,
    #[n(1)]
    minor: u16,
    #[n(2)]
    patch: u16,
}

impl From<MethodVersion> for Ver {
    fn from(v: MethodVersion) -> Self {
        Ver { major: v.major, minor: v.minor, patch: v.patch }
    }
}

impl From<Ver> for MethodVersion {
    fn from(v: Ver) -> Self {
        MethodVersion { major: v.major, minor: v.minor, patch: v.patch }
    }
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(crate) struct Gov {
    #[n(0)]
    label: String,
    #[n(1)]
    ratio: f64,
    #[n(2)]
    ok: bool,
}

/// What one port read. Its source and version are the edge's.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(crate) struct PortRead {
    #[n(0)]
    port: String,
    #[n(1)]
    revision: u32,
    /// False when nothing was saved yet (the port got its default).
    #[n(2)]
    bound: bool,
}

/// A calc node's body. Field numbers are forever.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(crate) struct CalcBody {
    #[n(0)]
    method: String,
    /// Legacy whole-number version (kept equal to the major).
    #[n(1)]
    version: u32,
    #[n(2)]
    method_version: Option<Ver>,
    #[n(3)]
    title: String,
    #[n(4)]
    input: Keyed<Value>,
    #[n(5)]
    result: Keyed<Value>,
    #[n(6)]
    created_at: i64,
    #[n(7)]
    updated_at: Option<i64>,
    #[n(8)]
    criteria_revision: u32,
    #[n(9)]
    governing: Vec<Gov>,
    #[n(10)]
    passes: Option<bool>,
    #[n(11)]
    warnings: Vec<String>,
    #[n(12)]
    fingerprint: String,
    #[n(13)]
    ports: Vec<PortRead>,
    #[n(14)]
    issued_at: Option<i64>,
    /// Expressions typed into number inputs: (input path, expression).
    #[n(15)]
    exprs: Option<Vec<(String, String)>>,
    /// The inputs are the member's own, not the example's.
    #[n(16)]
    own: Option<bool>,
    /// Input paths still at the number the sheet started with (ADR 0170).
    #[n(17)]
    starts: Option<Vec<String>>,
}

impl Record for CalcBody {
    fn tags(&self) -> Vec<Tag> {
        vec![
            Tag::text(tag::METHOD, &self.method),
            Tag::flag(tag::ISSUED, self.issued_at.is_some()),
        ]
    }
}

impl CalcBody {
    pub(crate) fn of(rec: &Rec) -> Self {
        CalcBody {
            method: rec.calculator.clone(),
            version: rec.version,
            method_version: rec.method_version.map(Ver::from),
            title: rec.title.clone(),
            input: Keyed(rec.input.clone()),
            result: Keyed(rec.result.clone()),
            created_at: rec.created_at,
            updated_at: rec.updated_at,
            criteria_revision: rec.criteria_revision,
            governing: rec
                .governing
                .iter()
                .map(|g| Gov { label: g.label.clone(), ratio: g.ratio, ok: g.ok })
                .collect(),
            passes: rec.passes,
            warnings: rec.warnings.clone(),
            fingerprint: rec.fingerprint.clone(),
            ports: rec
                .bindings
                .iter()
                .map(|(port, b)| PortRead {
                    port: port.clone(),
                    revision: b.revision,
                    bound: b.source.is_some(),
                })
                .collect(),
            issued_at: rec.issued_at,
            exprs: (!rec.exprs.is_empty()).then(|| rec.exprs.clone().into_iter().collect()),
            own: rec.own.then_some(true),
            starts: (!rec.starts.is_empty()).then(|| rec.starts.iter().cloned().collect()),
        }
    }

    /// The view, with `author` and each bound port's source and version
    /// given by the caller (read from edges, or from an old record).
    pub(crate) fn view(
        self,
        author: NodeRef,
        mut source: impl FnMut(&str) -> Option<(Option<NodeRef>, Option<u64>)>,
    ) -> Rec {
        let bindings: BTreeMap<String, BindingRec> = self
            .ports
            .into_iter()
            .map(|p| {
                let found = if p.bound { source(&p.port) } else { Some((None, None)) };
                let lost = found.is_none();
                let (src, version) = found.unwrap_or((None, None));
                (p.port, BindingRec { source: src, version, revision: p.revision, lost })
            })
            .collect();
        Rec {
            calculator: self.method,
            version: self.version,
            method_version: self.method_version.map(MethodVersion::from),
            title: self.title,
            input: self.input.0,
            exprs: self.exprs.unwrap_or_default().into_iter().collect(),
            result: self.result.0,
            author,
            created_at: self.created_at,
            updated_at: self.updated_at,
            criteria_revision: self.criteria_revision,
            governing: self
                .governing
                .into_iter()
                .map(|g| Governing { label: g.label, ratio: g.ratio, ok: g.ok })
                .collect(),
            passes: self.passes,
            warnings: self.warnings,
            fingerprint: self.fingerprint,
            bindings,
            issued_at: self.issued_at,
            own: self.own.unwrap_or_default(),
            starts: self.starts.unwrap_or_default().into_iter().collect(),
        }
    }
}

/// The relationship a binding becomes (`kind` is `calc.input` on a calc,
/// `calc.was_input` on a snapshot).
pub(crate) fn input_edge(kind: &str, id: NodeRef, port: &str, b: &BindingRec) -> Option<NewEdge> {
    let source = b.source?;
    let mut edge = NewEdge::new(
        kind,
        vec![Endpoint::new("consumer", id), Endpoint::new("source", source)],
    )
    .attr("port", port.to_string());
    if let Some(v) = b.version {
        edge = edge.attr("source_version", v.to_string());
    }
    Some(edge)
}

pub(crate) fn author_edge(id: NodeRef, person: NodeRef) -> NewEdge {
    NewEdge::new(
        refs::AUTHOR,
        vec![Endpoint::new("calc", id), Endpoint::new("person", person)],
    )
}

pub(crate) fn put(id: NodeRef, rec: &Rec) -> SesResult<Op> {
    Ok(Op::put_record(id, &CalcBody::of(rec))?)
}

/// The calc as it was at an earlier graph version, without who made it or
/// what its ports read. `None` when the ledger no longer has that copy.
pub(crate) fn at_version(graph: &dyn Graph, id: NodeRef, version: u64) -> SesResult<Option<Rec>> {
    let kept = graph.history(&id)?;
    let Some(bytes) = (version as usize).checked_sub(1).and_then(|n| kept.get(n)) else {
        return Ok(None);
    };
    let body: CalcBody = ses_ports::cbor::decode(bytes)
        .map_err(|e| SesError::Internal(format!("{id} could not be read: {e}")))?;
    Ok(Some(body.view(id, |_| None)))
}

/// Read a calc (`inputs` = `calc.input`) or a snapshot (`calc.was_input`).
pub(crate) fn read(graph: &dyn Graph, id: NodeRef, inputs: &str) -> SesResult<Option<Rec>> {
    let Some(bytes) = graph.get(&id)? else {
        return Ok(None);
    };
    let body: CalcBody = ses_ports::cbor::decode(&bytes)
        .map_err(|e| SesError::Internal(format!("{id} could not be read: {e}")))?;
    let author = graph
        .follow(&id, refs::AUTHOR, "person")?
        .ok_or_else(|| SesError::Internal(format!("{id} has no author")))?;
    let edges: Vec<Edge> = graph
        .edges_at(&id, Some(inputs))?
        .into_iter()
        .filter(|e| e.role("consumer") == Some(id))
        .collect();
    let rec = body.view(author, |port| {
        edges
            .iter()
            .find(|e| e.attrs.get("port").map(String::as_str) == Some(port))
            .map(|e| {
                (
                    e.role("source"),
                    e.attrs.get("source_version").and_then(|v| v.parse().ok()),
                )
            })
    });
    Ok(Some(rec))
}
