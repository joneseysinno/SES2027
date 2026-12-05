//! Calculator screens generated from a method's description: the input form
//! (`CalcForm`) and the parametric sketch (`SketchView`).
//!
//! A crate of its own so `ses-ui` stays free of the calculation crates; any
//! suite UI that shows a calculator depends on this instead of drawing its
//! own inputs.

mod form;
mod sketch_view;

pub use form::CalcForm;
pub use sketch_view::SketchView;
