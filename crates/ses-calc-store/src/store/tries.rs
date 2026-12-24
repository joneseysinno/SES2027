//! What a sheet's sizing table tries (ADR 0080).
//!
//! A wood beam sheet sizes itself: the engineer ticks the families to try
//! (built-up 2x DF-L No.2, a maker's LVL, a glulam combination) and the
//! table checks every section of each. Which families is a relationship,
//! not a list in the sheet's input:
//!
//! * a **family** node (space `size_family`) holds one family's value as
//!   the method defines it, content-addressed by method and value, so
//!   "every sheet that tries Microllam" is a walk of its edges;
//! * a **tries** node (space `calc_tries`), one per sheet,
//!   content-addressed by the sheet, with `tries.of` to the sheet and a
//!   `size.tries` edge (attr `rank`) to each family. Its record is the
//!   families in order, so its version moves exactly when they change.
//!
//! The store does not read the values: what a family is belongs to the
//! method. It keeps them small and few.

use serde_json::Value;
use ses_ports::cbor::Keyed;
use ses_ports::migrate::content_id;
use ses_ports::{Endpoint, ExpectVersion, GraphExt, NewEdge, NodeRef, Op, Principal, Record, SesError, SesResult, Tag, spaces};

use super::{CalcStore, calc_error, check_project_access, engineer, not_issued};
use crate::dto::*;
use crate::kinds;

/// A sheet tries at most this many families.
pub const MAX_TRIES: usize = 8;
/// A family's value is at most this long as JSON.
const MAX_FAMILY_BYTES: usize = 1024;

/// A family node's record. Field numbers are forever.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct FamilyRec {
    #[n(0)]
    method: String,
    #[n(1)]
    value: Keyed<Value>,
}

impl Record for FamilyRec {
    fn tags(&self) -> Vec<Tag> {
        Vec::new()
    }
}

/// A tries node's record: the families' values, in order.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct TriesRec {
    #[n(0)]
    tries: Vec<Keyed<Value>>,
}

impl Record for TriesRec {
    fn tags(&self) -> Vec<Tag> {
        Vec::new()
    }
}

/// The tries node of sheet `calc`.
pub(crate) fn tries_node(calc: NodeRef) -> NodeRef {
    NodeRef::new(spaces::CALC_TRIES.id, content_id(&format!("tries|{calc}")))
}

/// The family node of `value` for `method` (`value` canonical: `serde_json`
/// keeps object keys sorted).
fn family_node(method: &str, value: &Value) -> NodeRef {
    NodeRef::new(spaces::SIZE_FAMILY.id, content_id(&format!("family|{method}|{value}")))
}

impl CalcStore {
    /// The families a sheet tries, ranked.
    pub fn tries(&self, p: &Principal, id: NodeRef) -> SesResult<TriesState> {
        let (project, _) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, false)?;
        self.tries_of(id)
    }

    pub(super) fn tries_of(&self, id: NodeRef) -> SesResult<TriesState> {
        let node = tries_node(id);
        let mut out: Vec<(u32, Value)> = Vec::new();
        for e in self.graph.edges_at(&node, Some(kinds::SIZE_TRIES))? {
            if e.role("tries") != Some(node) {
                continue;
            }
            let Some(family) = e.role("family") else { continue };
            let Some(rec) = self.graph.get_cbor::<FamilyRec>(&family)? else { continue };
            out.push((e.attr("rank").and_then(|r| r.parse().ok()).unwrap_or(u32::MAX), rec.value.0));
        }
        out.sort_by_key(|(rank, _)| *rank);
        Ok(TriesState {
            set: self.graph.get(&node)?.is_some(),
            tries: out.into_iter().map(|(_, v)| v).collect(),
            revision: self.graph.version(&node)?,
        })
    }

    /// Replace the families a sheet tries with `body.tries`, in order (a
    /// repeat is dropped). Refused on an issued sheet.
    pub fn set_tries(&self, p: &Principal, id: NodeRef, body: SetTries, expect: ExpectVersion) -> SesResult<TriesState> {
        engineer(p, "choose what to size")?;
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        not_issued(&rec)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        if method.choice_fields().is_empty() {
            return Err(SesError::Invalid(format!("{} has no sizing table.", method.name())));
        }
        let mut wanted: Vec<Value> = Vec::new();
        for t in body.tries {
            if !t.is_object() || t.to_string().len() > MAX_FAMILY_BYTES {
                return Err(SesError::Invalid("A family to try is a small object.".into()));
            }
            if !wanted.contains(&t) {
                wanted.push(t);
            }
        }
        if wanted.len() > MAX_TRIES {
            return Err(SesError::Invalid(format!("A sheet tries at most {MAX_TRIES} families.")));
        }
        let node = tries_node(id);
        let mut ops: Vec<Op> = expect.op(node).into_iter().collect();
        for e in self.graph.edges_at(&node, Some(kinds::SIZE_TRIES))? {
            ops.push(Op::Unlink(e.id));
        }
        for (rank, v) in wanted.iter().enumerate() {
            let family = family_node(method.id(), v);
            if self.graph.get(&family)?.is_none() {
                ops.push(Op::put_record(family, &FamilyRec { method: method.id().to_string(), value: Keyed(v.clone()) })?);
            }
            ops.push(Op::Link(
                NewEdge::new(kinds::SIZE_TRIES, vec![Endpoint::new("tries", node), Endpoint::new("family", family)]).attr("rank", rank.to_string()),
            ));
        }
        if self.graph.edges_at(&node, Some(kinds::TRIES_OF))?.is_empty() {
            ops.push(Op::Link(NewEdge::new(kinds::TRIES_OF, vec![Endpoint::new("tries", node), Endpoint::new("calc", id)])));
        }
        ops.push(Op::put_record(node, &TriesRec { tries: wanted.iter().cloned().map(Keyed).collect() })?);
        self.graph.apply(ops)?;
        self.record(project, p, &format!("chose {} famil(ies) to size on {}", wanted.len(), rec.title));
        let state = self.tries(p, id)?;
        Ok(state)
    }

    /// The tries node and its edges, for deleting a sheet.
    pub(crate) fn tries_ops(&self, id: NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
        let node = tries_node(id);
        if self.graph.get(&node)?.is_none() {
            return Ok(());
        }
        for e in self.graph.edges_at(&node, None)? {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(Op::Delete { node });
        Ok(())
    }
}
