//! Wood lateral methods: structural panel diaphragms and shear walls
//! (SDPWS 2021 / NDS 2024). The provisions live in `ses-wood`; these are the
//! versioned methods built on them.

pub mod diaphragm;
pub mod shearwall;

pub use diaphragm::{WoodDiaphragm, WoodDiaphragmInput, WoodDiaphragmResult, evaluate_wood_diaphragm};
pub use shearwall::{WoodShearwall, WoodShearwallInput, WoodShearwallResult, evaluate_wood_shearwall};
