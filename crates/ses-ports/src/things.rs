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

/// One input of a check slot, as the role's type feeds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotFeed {
    /// The check's input pointer (`/span_ft`).
    pub input: String,
    /// A reading (`span`, `size.z`) or `flow.<quantity>[/<pointer>]`.
    pub source: String,
    /// A smaller number is harder on the check.
    pub low: bool,
}

/// A check slot with what feeds it (step 6, ADR 0049).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub thing: NodeRef,
    pub role: String,
    pub method: String,
    pub feeds: Vec<SlotFeed>,
}

/// What a person calls a thing, and what it is: enough to tell things
/// apart and to say which may share a check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThingAbout {
    pub thing: NodeRef,
    pub name: String,
    pub kind: String,
    pub props: std::collections::BTreeMap<String, String>,
}

/// What the drawing works out for the members of one sheet together (ADR
/// 0161): the value for the input, and every thing it was read from.
#[derive(Clone, Debug, PartialEq)]
pub struct Supplied {
    pub value: serde_json::Value,
    pub from: Vec<NodeRef>,
}

/// The reading of a wall's openings, as a table of `x_ft`, `width_ft`,
/// `sill_ft` and `height_ft` from the wall's start and bottom (ADR 0176).
pub const OPENINGS: &str = "openings";

/// Reads things for checks. The system store implements it.
pub trait ThingReader: Send + Sync {
    fn read(&self, thing: NodeRef, reading: &str) -> SesResult<ThingRead>;

    /// A reading worked out from the drawing round `things`, for the worst
    /// of them (`carried.beam/loads`). `None`: not a reading of that sort.
    fn supply(&self, _things: &[NodeRef], _reading: &str) -> SesResult<Option<Supplied>> {
        Ok(None)
    }

    /// The check slots of `project` (step 6): each thing that plays a role
    /// a method checks, as (thing, role, method).
    fn expected(&self, _project: NodeRef) -> SesResult<Vec<(NodeRef, String, String)>> {
        Ok(Vec::new())
    }

    /// The check slots of `project` with their feeds.
    fn slots(&self, _project: NodeRef) -> SesResult<Vec<Slot>> {
        Ok(Vec::new())
    }

    /// Name, kind and properties of every thing in `project`.
    fn about(&self, _project: NodeRef) -> SesResult<Vec<ThingAbout>> {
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
