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
//! * `design`: parts and elements made from scratch in the drafting
//!   window, placed by relationships (ADR 0027).
//! * `server::drawing`: drawings made by pulling (`ses_draw`, ADR 0128),
//!   one node per piece.
//! * `scan`: drawings read from a PDF (CAD or scanned), checked by a
//!   person, built as things placed by dimensions (ADR 0051).
//! * `learn`: what the learner (`ses_learn`) sees of a find, the rules
//!   it starts from, and the style the structural sheets are drawn in
//!   (ADR 0059).
//! * `starters`: example assemblies (the 100 t tapered spreader bar).
//!
//! Everything outside `server` and `client` is pure Rust with no I/O, so
//! the server, the desktop and tests all use it as is.

pub mod beside;
pub mod cloud;
pub mod design;
pub mod drawn;
pub mod dto;
pub mod expr;
pub mod fingerprint;
pub mod geom;
pub mod index;
pub mod learn;
mod meta;
pub mod model;
pub mod relate;
pub mod scan;
pub mod scene;
pub mod sdf;
pub mod slice;
pub mod starters;
pub mod tree;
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
    /// A project's building tree (ADR 0018).
    pub fn tree(project: impl std::fmt::Display) -> String {
        format!("draft/tree/{project}")
    }
    pub const LIBRARY: &str = "draft/library";
    /// A design made from scratch in the drafting window (ADR 0027).
    pub fn design(id: impl std::fmt::Display) -> String {
        format!("draft/design/{id}")
    }
    /// A drawing made by pulling (ADR 0128).
    pub fn drawing(id: impl std::fmt::Display) -> String {
        format!("draft/drawing/{id}")
    }
    /// The review of one scanned drawing set (ADR 0051).
    pub fn scan(id: impl std::fmt::Display) -> String {
        format!("draft/scan/{id}")
    }
}

pub mod kinds {
    /// assembly (tail) - project.
    pub const ASSEMBLY_OF: &str = "draft.assembly_of";
    /// building tree (tail) - project.
    pub const TREE_OF: &str = "draft.tree_of";
    /// tree node (tail) - its tree (attr order).
    pub const NODE_IN: &str = "draft.node_in";
    /// tree node (tail) - its parent tree node (containment only, never
    /// position). A node under an assembly names the part id instead.
    pub const CHILD_OF: &str = "draft.child_of";
    /// A relationship: `placed` (tail) and the tree nodes whose faces it
    /// names (roles a, b, face, from, up_to, with, on). Attrs: `rel`, each
    /// face as `node@face` (a part id or a node id), its numbers, and
    /// locked / source / touches_only.
    pub const REL: &str = "draft.rel";
    /// tree node (tail) - the company template it came from.
    pub const PLACED_FROM: &str = "draft.placed_from";
    /// A higraph region (tail, role `region`) and its members that are tree
    /// nodes (role `member`). Attr `members`: every member id, assemblies
    /// (part ids) included.
    pub const REGION: &str = "draft.region";
    /// A value link: the node or function node whose formula reads a value
    /// (`reader`, tail) and the node or function node it reads (`source`).
    /// Attrs `key` (the reader's field) and `name`. Written from the
    /// formulas on every save; the formulas are the record.
    pub const READS: &str = "draft.reads";
    /// A detail node (tail, role `detail`) and the members it joins that
    /// are tree nodes (role `member`). Attr `at`: every member id.
    pub const DETAIL_AT: &str = "draft.detail_at";
    /// design (tail) - project.
    pub const DESIGN_OF: &str = "draft.design_of";
    /// design part or element (tail, role `node`) - its design. Attr
    /// `order`.
    pub const IN_DESIGN: &str = "draft.in_design";
    /// A part's place (ADR 0027): the part placed (`placed`, tail) and the
    /// part whose face it sits on (`on`). Attrs `face`, `at` ("u v" as
    /// two lengths separated by `|`), `gap`, `turn`, `flip`, `locked`,
    /// `source`.
    pub const SITS_ON: &str = "draft.sits_on";
    /// A part or group (`member`, tail) - the group it is in (`group`).
    /// ADR 0027 designs used roles `part` and `element`.
    pub const MEMBER_OF: &str = "draft.member_of";
    /// A relationship after a part's place (ADR 0029): the part (`part`,
    /// tail) and the part it relates to (`to`). Attrs `kind` (flush,
    /// up_to, centred), `own` and `face` (face names), `offset`, `order`,
    /// `locked`, `source`.
    pub const RELATES: &str = "draft.relates";
    /// drawing made by pulling (tail, role `drawing`) - project (ADR 0128).
    pub const PULLED_FOR: &str = "draft.pulled_for";
    /// A drawing's piece (tail, role `piece`) - its drawing.
    pub const PIECE_OF: &str = "draft.piece_of";
    /// A piece (tail, role `piece`) - the piece it sits on (role `on`).
    /// Attr `face`: `start`, `end` or `side-3`. Attrs `across` and `along`:
    /// what keeps it there each way along the face (`ses_draw::Keep`): a
    /// share (`1/2`), or quanta from an edge (`low 97536`, `high 0`).
    pub const ON_FACE: &str = "draft.on_face";
    /// A piece (tail, role `piece`) - the piece its end runs up to (role
    /// `to`), which says how long it is (ADR 0140). Attr `face`.
    pub const UP_TO: &str = "draft.up_to";
    /// A piece (tail, role `piece`) - the one it lines up with (role `with`),
    /// ADR 0140. Attr `way`: `across` or `along`. Attrs `its` and `mine`:
    /// the part of each that meets (`low`, `mid`, `high`). Attr `by`: quanta
    /// past that.
    pub const LINES_UP: &str = "draft.lines_up";
    /// Pieces with something in common (each a `member`), ADR 0140: a row
    /// with equal gaps, or all of one length. Attr `order`: the members' own
    /// numbers in the drawing, in order.
    pub const EVENLY_SPACED: &str = "draft.evenly_spaced";
    pub const SAME_LENGTH: &str = "draft.same_length";
    /// A joint (tail, role `piece`) - the piece whose face it joins to what
    /// it sits on (role `over`). Attr `face`, as on `draft.on_face`.
    pub const JOINS_FACE: &str = "draft.joins_face";
    /// A joint (tail, role `piece`) - the detail it is made to (`detail`).
    pub const MADE_TO: &str = "draft.made_to";
    /// A detail (tail, role `detail`) - its drawing (ADR 0134).
    pub const DETAIL_OF: &str = "draft.detail_of";
    /// A kept view (tail, role `view`) - its drawing (ADR 0145).
    pub const VIEW_OF: &str = "draft.view_of";
    /// A kept view (tail, role `view`) - what it is held to (role `at`): a
    /// piece, with attr `face`, or a detail, for every place it is used.
    pub const LOOKS_AT: &str = "draft.looks_at";
    /// A drawing's piece that is a thing of the project's model (a wall
    /// something was drawn on): `piece` stands for `thing`.
    pub const STANDS_FOR: &str = "draft.stands_for";
    /// One of a project's systems (tail, role `system`) - its project (ADR
    /// 0144).
    pub const SYSTEM_OF: &str = "draft.system_of";
    /// A drawn thing or a pulled piece (tail, role `thing`) - a system it is
    /// in (`system`). One per system, so a wall may be in several.
    pub const IN_SYSTEM: &str = "draft.in_system";
    /// An assembly a person made (tail, role `assembly`) - its project (ADR
    /// 0188).
    pub const DRAWN_ASSEMBLY_OF: &str = "draft.drawn_assembly_of";
    /// A drawn thing, a pulled piece or an assembly (tail, role `thing`) -
    /// the assembly it is part of (`assembly`). One at most.
    pub const IN_ASSEMBLY: &str = "draft.in_assembly";
    /// A drawn thing (tail, role `thing`) - the engineer who verified it
    /// (role `person`), ADR 0180. Attrs `by` (their name), and `shape` and
    /// `loads`: what it was and what it carried then.
    pub const VERIFIED: &str = "draft.verified";
    /// A drawn thing, or an opening for its header (role `thing`), in its
    /// project (role `project`): which members may share its sheet, in attr
    /// `like`.
    pub const SIZED_AS: &str = "draft.sized_as";
}

#[cfg(test)]
mod tests;
