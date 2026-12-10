//! Reading numbers from things (system-core plan, step 7).
//!
//! A check's input can be a reading of a thing in the system store
//! (`clear_span`, `span`, `size.x`). The store answers the number and every
//! thing it came from; the calc store records each at its version, so the
//! check goes stale when one of them changes. The readings themselves are
//! `ses_system::Reading`.

use crate::{NodeRef, SesResult};

/// A reading's number, in inches, and the things it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct ThingRead {
    pub inches: f64,
    pub from: Vec<NodeRef>,
}

/// One flow between things (step 8): `from` passes `quantity` to every
/// `to`. `share` is the core's word (`each`, `equal`, `tributary`,
/// `stiffness`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowEdge {
    pub quantity: String,
    pub from: NodeRef,
    pub to: Vec<NodeRef>,
    /// Each end's port name, in the order of `to`.
    pub ports: Vec<String>,
    pub share: String,
}

/// Reads things for checks. The system store implements it.
pub trait ThingReader: Send + Sync {
    fn read(&self, thing: NodeRef, reading: &str) -> SesResult<ThingRead>;

    /// The check slots of `project` (step 6): each thing that plays a role
    /// a method checks, as (thing, role, method).
    fn expected(&self, _project: NodeRef) -> SesResult<Vec<(NodeRef, String, String)>> {
        Ok(Vec::new())
    }

    /// The project a thing belongs to.
    fn project_of(&self, _thing: NodeRef) -> SesResult<NodeRef> {
        Err(crate::SesError::Invalid(
            "This store has no projects.".into(),
        ))
    }

    /// Every flow in `project`.
    fn flows(&self, _project: NodeRef) -> SesResult<Vec<FlowEdge>> {
        Ok(Vec::new())
    }
}
