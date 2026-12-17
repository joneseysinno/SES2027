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
//! * [`outline`], [`document`], [`diff`], [`resolve`]: the **design-code
//!   library** (ADR 0006). One `codes/*.code` file per edition (ASCE 7-16/-22,
//!   ACI 318-19, AISC 360-16/-22, NDS 2018/2024, SDPWS 2021, IBC 2021/2024)
//!   becomes provision nodes in a `code.contains` tree, formula and lookup
//!   interiors ([`expr`] evaluates them against golden cases), computed
//!   `code.supersedes` diffs and adoption bundles. [`verify`] writes the
//!   check list aj works through.
//!
//! * [`master`], [`ids`], [`higraph`], [`export`] (ADR 0007): the database
//!   is the master copy. Ids are content addresses, the whole library reads
//!   back from records and edges, [`higraph::CodeHigraph`] reads it as a
//!   higraph (nesting, adoption and notation regions, links), and the
//!   `.code` text is an import and export format.
//!
//! Licensing (plan §0): only identifiers, short paraphrased names and our
//! own encoding. No code text.

pub mod browse;
pub mod cells;
pub mod checks;
pub mod combos;
pub mod diff;
pub mod document;
pub mod export;
pub mod expr;
pub mod higraph;
pub mod ids;
pub mod library;
pub mod master;
pub mod material;
pub mod outline;
pub mod page_check;
pub mod picks;
pub mod registry;
pub mod resolve;
pub mod store;
pub mod values;
pub mod verify;

pub use document::{CodeIndex, seed_document};
pub use library::{Edition, LIBRARY, Library, Quantity, Report, Symbol};
pub use outline::catalog;
pub use store::{LibraryCache, LibraryIndex, seed};
pub use values::{
    SharedValue, WantedValue, adopt_ops, adoption_of, cites_of, from_of, on_edge, on_of, on_ops, owner_of, read_value,
    sync_values, sync_values_keyed, values_of, values_on,
};

/// The shared code library (editions, quantities, symbols).
pub const CODE_LIBRARY: ses_ports::SpaceDecl = ses_ports::spaces::CODE_LIBRARY;
