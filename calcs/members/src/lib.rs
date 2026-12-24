//! Structural member modules: beam, wall, column (wood and concrete),
//! diaphragm, foundation.
//!
//! Links between modules carry the full unfactored [`ses_check::CaseLoads`]
//! set. Each calculator applies its own factors and member parameters.

mod own_inputs;
pub mod beam;
pub mod column;
pub mod concrete_beam;
pub mod concrete_column;
pub mod connection;
pub mod diaphragm;
pub mod foundation;
pub mod framing_work;
pub mod joist;
pub mod roof_framing;
pub mod shear_transfer;
pub mod stud;
pub mod wall;
pub mod wood_beam;
pub mod wood_column;

/// A size typed on a sheet that followed its own is the engineer's: the
/// sheet keeps it (ADR 0179).
fn keep_typed(input: &mut serde_json::Value, path: &str, choice: &[&str]) {
    if choice.contains(&path) && input.get("follow").is_some() {
        input["follow"] = false.into();
    }
}

pub use beam::BeamCalc;
pub use column::ColumnCalc;
pub use concrete_beam::ConcreteBeamCalc;
pub use concrete_column::ConcreteColumnCalc;
pub use connection::ConnectionCalc;
pub use foundation::FoundationCalc;
pub use joist::FloorJoistCalc;
pub use roof_framing::RoofFramingCalc;
pub use shear_transfer::ShearTransferCalc;
pub use stud::WallStudCalc;
pub use wood_beam::WoodBeamCalc;
pub use wood_column::WoodColumnCalc;
