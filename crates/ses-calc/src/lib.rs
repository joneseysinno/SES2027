//! The calculator contract every SES calculation is written against.
//!
//! A *method* is a pure, versioned function from inputs to an [`Outcome`].
//! It never touches storage, HTTP or UI, so the same code runs on the
//! server (the saved, authoritative result), in the desktop for live
//! preview, and later on web and mobile. Methods live in `calcs/*` crates,
//! outside every suite, so any suite may use any method.
//!
//! What this crate gives a method:
//!
//! * [`MethodVersion`]: semver. Major = numbers or meaning change, minor =
//!   new optional inputs or outputs, patch = fixes that the golden tests
//!   prove change nothing.
//! * [`Port`]: a named input slot filled either by the method's own literal
//!   inputs or by a link to another node in the graph (design criteria,
//!   case loads from a member above).
//! * [`Outcome`]: the same shape for every method, so ratio chips, QC and
//!   reports are written once.
//! * [`Method::migrate`]: how inputs saved by an older version are brought
//!   forward, one tested step at a time.
//! * [`fingerprint`]: a hash of everything a result depends on.
//! * [`golden`]: the shared golden-test runner.
//! * [`schema`]: what each input *is* (unit, limits, symbol, group, when it
//!   applies, governing clause, sketch item, checks it drives), so screens
//!   and reports are generated from the method instead of written by hand.
//! * [`sketch`]: a parametric drawing computed from the inputs.
//! * [`fbd`]: free body diagrams as data (nodes, members, actions), drawn
//!   one way on every sheet, with equilibrium and V/M diagrams.
//! * [`work`]: worked steps in one shape, and where an input is used.
//! * [`page`]: the page as a bigraph (pods, values, compute nodes) that the
//!   node editor opens (ADR 0100).
//!
//! See `docs/architecture/calculations.md`.

pub mod fbd;
pub mod fingerprint;
pub mod gives;
pub mod golden;
pub mod loads;
mod method;
mod outcome;
pub mod own;
pub mod own_form;
pub mod recent;
pub mod page;
pub mod page_sheet;
pub mod continuous;
pub mod evaluate;
pub mod example;
pub mod exprs;
mod port;
mod registry;
pub mod schema;
pub mod sketch;
pub mod stiffness;
pub mod units;
mod version;
pub mod work;

pub use gives::{Give, Gives};
pub use fingerprint::{canonical, fingerprint};
pub use method::{Inputs, Method, MethodInfo, pick_fields};
pub use outcome::{Governing, Outcome, finite};
pub use port::{LinkField, LinkFieldInfo, Pass, Port, PortInfo, PortKind};
pub use registry::{MethodSource, Registry};
pub use schema::Schema;
pub use sketch::Sketch;
pub use ses_check::CalcError;
pub use version::MethodVersion;
pub use work::{StepCheck, Usage, WorkStep, usage};
