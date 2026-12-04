//! Building codes as a graph: the part SES can run today.
//!
//! `docs/CODE_GRAPH_PLAN.md` describes codes as four readers over one claim
//! set (document, concern, computation, applicability). This crate is the
//! first slice of it inside SES, waves C0 and C1:
//!
//! * [`registry`] (CG0): every kind and tag the code graph writes, with the
//!   reader that owns it, and the three "inside" relations kept apart.
//! * [`library`] (CG2, CG3): edition-independent **quantity concepts**
//!   typed by dimension (f′c, fy, pg, V, SDS, dead/snow/wind load…), and
//!   each edition's **symbols** with one `denotes` link to a concept. "Is
//!   ACI f′c the same thing as AISC's f′c?" is answered by the graph (both
//!   denote `concrete.fc`), never by string matching.
//! * [`store`]: writes the library into the graph once per start, as
//!   nodes and hyperedges, idempotently. A changed definition is a new
//!   revision of the same node (the ledger keeps the old one).
//! * [`values`]: **shared value nodes**. A project's f′c = 2500 psi is a
//!   node that denotes `concrete.fc`; calculators link to it instead of
//!   holding a copy, so a change marks exactly the calcs that read it.
//!
//! Licensing (plan §0): only identifiers, short paraphrased names and our
//! own encoding. No code text.

pub mod library;
pub mod registry;
pub mod store;
pub mod values;

pub use library::{Edition, LIBRARY, Library, Quantity, Report, Symbol};
pub use store::{LibraryCache, LibraryIndex, seed};
pub use values::{SharedValue, WantedValue, owner_of, read_value, sync_values, values_of};

/// The shared code library (editions, quantities, symbols).
pub const CODE_LIBRARY: ses_ports::SpaceDecl = ses_ports::spaces::CODE_LIBRARY;
