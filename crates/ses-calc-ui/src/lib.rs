//! Calculator screens generated from a method's description: the input form
//! (`CalcForm`) and the parametric sketch (`SketchView`).
//!
//! A crate of its own so `ses-ui` stays free of the calculation crates; any
//! suite UI that shows a calculator depends on this instead of drawing its
//! own inputs.

mod exprs;
mod form;
mod lab;
mod sketch_view;
mod slices;

pub use exprs::{ExprStore, FromProject, MethodRef, name_values, use_expr_store, use_exprs};
pub use form::{CalcForm, go_to_input};
pub use lab::ComponentLab;
pub use sketch_view::SketchView;
pub use slices::{Parts, SliceEditor, SliceFrame};
