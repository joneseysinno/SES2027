//! Special structural wall (ACI 318-19 Chapter 18.10).

mod describe;
mod shearwall;

pub use describe::{schema, views};
pub use shearwall::{
    Curtains, DemandRow, EndInput, ID, SpecialShearwall, SpecialWallInput, SpecialWallResult, Step,
    VERSION, evaluate, governing,
};
