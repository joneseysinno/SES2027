//! The drafting suite: an assembly is a set of signed distance fields.
//!
//! * `sdf`: the field language (primitives, combinators, projection).
//! * `model`: parts, weld beads and zones, each owning a field.
//! * `cloud`: point clouds sampled from a field (views, never the truth).
//! * `relate`: contacts, joint forms, welds, bores and zone clearances, all
//!   derived from the fields.
//! * `fingerprint`: vectors for parts and joints, for similarity search.
//! * `index`: the `ShapeIndex` port a vector store (ruvector) plugs into.
//! * `slice`: planar sections through the field, for viewing.
//! * `view`: clouds and sections packed for the screens.
//! * `starters`: example assemblies (the 100 t tapered spreader bar).
//!
//! Everything outside `server` and `client` is pure Rust with no I/O, so
//! the server, the desktop and tests all use it as is.

pub mod cloud;
pub mod drawing;
pub mod dto;
pub mod fingerprint;
pub mod geom;
pub mod index;
mod meta;
pub mod model;
pub mod relate;
pub mod sdf;
pub mod slice;
pub mod starters;
pub mod view;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use meta::{DraftSuite, drafts};

/// Relationship kinds this suite writes.
/// Document keys for the shared save path (see `suite_analysis::keys`).
pub mod keys {
    pub fn assembly(id: impl std::fmt::Display) -> String {
        format!("draft/assembly/{id}")
    }
    pub fn drawing(id: impl std::fmt::Display) -> String {
        format!("draft/drawing/{id}")
    }
    pub const LIBRARY: &str = "draft/library";
}

pub mod kinds {
    /// assembly (tail) - project.
    pub const ASSEMBLY_OF: &str = "draft.assembly_of";
    /// drawing (tail) - project.
    pub const DRAWING_OF: &str = "draft.drawing_of";
    /// item (tail) - drawing.
    pub const PLACED_IN: &str = "draft.placed_in";
    /// upper item (tail) - one or more lower items: the load path down.
    pub const SITS_ON: &str = "draft.sits_on";
    /// item (tail) - the library item it was placed from (attr revision).
    pub const PLACED_FROM: &str = "draft.placed_from";
}

#[cfg(test)]
mod tests;
