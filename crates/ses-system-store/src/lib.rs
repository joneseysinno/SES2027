//! Things on the graph.
//!
//! One node per thing, kept for the life of the thing. A save writes a
//! record only when it changed, so an untouched thing keeps its version.
//!
//! The system as a whole has a revision: the version of its head node
//! (space `system_head`, one per project). A save names the revision it was
//! made from; a save made from an older one is refused (409), so a stale
//! copy can never delete what someone else added. Each save announces
//! [`keys::of_project`] on the change feed at the new revision.
//! A parent, a place, a relationship and a flow are edges. The root's
//! `system.of` edge points at the project. This crate has no domain words.
//!
//! Screens arrive with a later step. The key they will open is
//! [`keys::of_project`].

pub mod library;
pub mod protos;
mod record;
mod store;
pub mod types;
mod view;

pub use store::{Saved, Snapshot, Store, project_of, register_documents, thing_props};
pub use view::{SystemGraph, axes};

use ses_ports::{SpaceDecl, spaces};

/// The graph spaces this crate writes. The composition root declares them.
pub const SPACES: &[SpaceDecl] = &[
    spaces::SYSTEM_THING,
    spaces::SYSTEM_HEAD,
    spaces::TYPE_DEF,
    spaces::TYPE_ROLE,
    spaces::PROTO_DEF,
    spaces::PROTO_ITEM,
    spaces::VALUE_SET,
];

/// Document keys (see `ses_ui::use_doc` and the change feed).
pub mod keys {
    use std::fmt::Display;

    /// The system saved for one project.
    pub fn of_project(project: impl Display) -> String {
        format!("system/project/{project}")
    }
}

/// Edge kinds this crate writes. A relationship's kind is its
/// [`ses_system::Meaning::id`]. A flow's kind is `flow.` plus the quantity.
pub mod kinds {
    /// Root thing (role `root`) to the project (role `project`).
    pub const OF: &str = "system.of";
    /// Every thing (role `thing`) to the project (role `project`).
    pub const HAS: &str = "system.has";
    /// Child thing (role `child`) to the thing that contains it (role `parent`).
    pub const IN: &str = "thing.in";

    pub fn flow(quantity: &str) -> String {
        format!("flow.{quantity}")
    }
}
