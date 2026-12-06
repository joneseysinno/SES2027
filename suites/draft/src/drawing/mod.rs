//! Building drafting: a library of assemblies, elements and parts described
//! by boundary functions, placed in a drawing and related by "sits on".
//! Every placed item expands to 3D boxes; plans, elevations and the 3D
//! picture are views worked out from them, drawn as SVG.
//!
//! * `expr`: the formula language for sizes and positions.
//! * `item`: library items (assembly > element > part, IFC words).
//! * `builtins`: the office library that ships with SES.
//! * `model`: drawings, placement, elevations from "sits on", storeys.
//! * `views`: discipline views as display lists.
//! * `svg`: display lists as SVG text.

pub mod builtins;
pub mod expr;
pub mod item;
pub mod model;
pub mod svg;
pub mod views;

#[cfg(test)]
mod tests;

pub use item::{Category, Draw, Item, Level, Param, Piece, Repeat, Role};
pub use model::{Drawing, Model, Placed, Resolved, Storey};
pub use views::{Discipline, Face, Sheet, ViewSpec};
