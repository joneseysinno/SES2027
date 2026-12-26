//! The office's defaults: one record everyone in the office shares, and the
//! copy each project was started with (ADR 0218).

use ses_criteria::OfficeDefaults;
use ses_ports::cbor::Keyed;
use ses_ports::office::{self, defaults_node};
use ses_ports::{Endpoint, ExpectVersion, Graph, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms};

use super::AnalysisService;
use crate::dto::OfficeDefaultsDto;
use crate::kinds;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct OfficeRec {
    #[n(0)]
    updated_at: i64,
    #[n(1)]
    defaults: Keyed<OfficeDefaults>,
    /// The name of who last changed them, as it was.
    #[n(2)]
    by: String,
}

impl ses_ports::Record for OfficeRec {}

fn decode(bytes: &[u8]) -> SesResult<OfficeRec> {
    ses_ports::cbor::decode(bytes).map_err(|e| SesError::Internal(format!("the office defaults could not be read: {e}")))
}

/// What the office started `project` with; what SES ships with for a
/// project made before the office set anything.
pub(super) fn started_with(graph: &dyn Graph, project: NodeRef) -> SesResult<OfficeDefaults> {
    Ok(match office::started_with(graph, project)? {
        Some(b) => decode(&b)?.defaults.0,
        None => OfficeDefaults::default(),
    })
}

impl AnalysisService {
    /// What the next new project starts with.
    pub fn office_defaults(&self) -> SesResult<OfficeDefaultsDto> {
        let node = defaults_node();
        let (defaults, by, updated_at) = match self.graph.get(&node)? {
            Some(b) => {
                let r = decode(&b)?;
                (r.defaults.0, r.by, r.updated_at)
            }
            None => Default::default(),
        };
        Ok(OfficeDefaultsDto { defaults, by, updated_at, version: self.graph.version(&node)? })
    }

    /// Set them, for projects made from now on. Refused with 409 when
    /// someone else changed them since the caller read them.
    pub fn save_office_defaults(&self, p: &Principal, defaults: OfficeDefaults, expect: ExpectVersion) -> SesResult<OfficeDefaultsDto> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden("Only engineers set the office's defaults.".into()));
        }
        if let Some(why) = defaults.problem() {
            return Err(SesError::Invalid(why));
        }
        let _lock = self.graph.command();
        let node = defaults_node();
        let mut ops: Vec<Op> = expect.op(node).into_iter().collect();
        ops.push(Op::put_cbor(node, &OfficeRec { updated_at: now_ms(), defaults: Keyed(defaults), by: p.name.clone() })?);
        for e in self.graph.edges_at(&node, Some(kinds::OFFICE_SET_BY))? {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(Op::Link(NewEdge::new(kinds::OFFICE_SET_BY, vec![Endpoint::new("defaults", node), Endpoint::new("person", p.person)])));
        self.graph.apply(ops)?;
        self.office_defaults()
    }
}
