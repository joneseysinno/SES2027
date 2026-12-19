//! The node editor's scene (ADR 0038).
//!
//! The node editor draws **lenses, not suites**. A lens
//! ([`ses_ports::lens::HigraphView`]) says what nests in what (bigraph
//! place), which blobs enclose what (higraph membership, with regions) and
//! which links join things. Each suite says how its own nodes look
//! ([`NodeInfo`]) and which links it draws ([`LinkDecl`]). This crate puts
//! the two together into a [`GraphScene`]: cards, wires, hubs, portals,
//! blobs and planes, laid out by the axes the person picked ([`AxisMap`]).
//!
//! Nothing here is stored. A scene is view state, rebuilt from the graph;
//! only pins and the view itself (lens, axes, pins) are kept, by the
//! suite that owns the view. A scene never holds a position of a thing in
//! the world, only where its card sits on the editor's own canvas.
//!
//! No GPU, no UI, no domain words: the same rules as `ses-view` and
//! `ses-system`. A test reads the source and fails if a domain word
//! appears.

mod around;
mod assemble;
mod axis;
mod build;
pub mod controls;
mod decl;
pub mod draw;
pub mod views;
mod hub;
mod layout;
pub mod model;
mod scene;
#[cfg(test)]
mod tests;

pub use around::around;
pub use views::register_documents;
pub use assemble::{Assembled, assemble};
pub use axis::{AxisMap, AxisValue, SUITE_AXIS};
pub use build::{Input, build};
pub use decl::{
    AxisDecl, Badge, GraphPart, GraphSource, LinkDecl, NodeInfo, PortInfo, Tone, offer,
};
pub use hub::{DrawnLink, GraphHub, SceneReply, SceneRequest};
pub use scene::{
    BlobMember, Card, Flag, GraphScene, Hub, Plane, Portal, Rect, SceneBlob, Wire, WireEnd,
};

/// Canvas units are pixels at zoom 1.
pub mod metrics {
    /// A closed card's width.
    pub const CARD_W: f64 = 220.0;
    /// A card's title bar.
    pub const HEADER_H: f64 = 30.0;
    /// One port row.
    pub const PORT_H: f64 = 18.0;
    /// Padding inside a card around its ports or children.
    pub const PAD: f64 = 10.0;
    /// Space between two columns.
    pub const COL_GAP: f64 = 80.0;
    /// Space between two cards in a column.
    pub const ROW_GAP: f64 = 24.0;
    /// Space between two stacked planes (the stacked view's depth step).
    pub const PLANE_GAP: f64 = 400.0;
}
