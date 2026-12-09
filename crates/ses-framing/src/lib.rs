//! Framing (ADR 0015). A floor system calls out a template ("F1": 11 7/8"
//! I-joists at 16 in, its layers, details and rules); the floor stores only
//! that call and what it changes. Members, details, checks, the lumber list,
//! the fastener schedule and the framing plan are derived views of
//! [`ses_building::Thing`]s, so an edit anywhere re-frames, re-checks and
//! redraws the floor. A derived header is [`ses_building::Thing::Header`].
//! It is not a second header.

pub mod detail;
pub mod expand;
pub mod rec;
pub mod schedule;
pub mod spec;
pub mod template;
pub mod view;

pub use detail::{Capacity, Connection, DETAILS, Detail, Repeat, detail, details_for};
pub use expand::{DetailUse, Finding, Framing, Level, Member, MemberCheck, MemberKind, Outline, frame};
pub use schedule::{FastenerRow, LumberRow, fasteners, lumber, sheathing_panels};
pub use spec::{Axis, Evidence, FloorSystem, Opening, Support, SupportKind, WallAbove};
pub use template::{FloorTemplate, Layer, LayerKind, Rule, library, template};
pub use view::{DrawingSpec, OFFICE, framing_plan};

#[cfg(test)]
mod tests;
