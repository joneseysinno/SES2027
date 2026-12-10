//! Special structural wall (ACI 318-19 Chapter 18.10).

mod describe;
mod shearwall;

pub use describe::{detail_views, schedule, schema, views};
pub use shearwall::{
    Curtains, EndInput, ID, LoadSource, OpeningInput, SpecialShearwall, SpecialWallInput,
    SpecialWallResult, Step, VERSION, evaluate, governing,
};
