//! The 3D graph editor (plan "3D graph editor: plan and theory", ADR 0111).
//!
//! One model holds every graph SES draws. A graph kind is how much of the
//! model it uses, not a type of its own:
//!
//! * **plain** graph: nodes and links with two ends;
//! * **hypergraph**: links with three or more ends;
//! * **higraph**: the place tree (nesting), and regions inside a node;
//! * **bigraph**: the place tree and links that cross it.
//!
//! The server sends a [`GraphModel`]: what is there, never where it goes.
//! The editor lays it out, travels it and draws it. Keys are the graph's
//! own ids as text, so this crate needs nothing of the server's and runs
//! in the browser too.
//!
//! Pure data and maths, like `ses_view`.

pub mod layout;
pub mod print;
pub mod model;
pub mod travel;
pub use travel::{Step, Trail, Travel, search};
pub use layout::{Hints, Layered, Layout, Layouter, Place, Spacing, lay_out};

pub use model::{Badge, End, GraphKind, GraphModel, Link, Node, Port, Region, Word};
