//! The system core.
//!
//! The app knows things, kinds, relationships, flows, types, roles, checks
//! and views. Whether a thing is one domain or another is data in a library,
//! never a type in this crate. Suites own views of things. They do not own
//! the things.
//!
//! What lives here is pure: no storage, no HTTP, no UI. The store is a later
//! step. See `docs/architecture/system.md` and decision 0037.

mod flow;
mod kind;
mod level;
mod place;
mod spec;
mod thing;
mod vocab;

pub use flow::{Flow, Port, Quantity, Share, WavePlan, waves};
pub use kind::{Kind, KindRef, Library, RECT_FACES};
pub use level::Level;
pub use place::{I3, M3, Pose, Solved, solve};
pub use spec::{Feed, Role, Type, ViewQuery, select};
pub use thing::{Body, Constraint, Flag, Model, Place, Thing, ThingId};
pub use vocab::{Legacy, Meaning, legacy, lookup};
