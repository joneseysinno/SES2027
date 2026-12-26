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
/// sheet keeps it (ADR 0180).
fn keep_typed(input: &mut serde_json::Value, path: &str, choice: &[&str]) {
    if choice.contains(&path) && input.get("follow").is_some() {
        input["follow"] = false.into();
    }
}

/// The wood of the project the sheet is in, when its criteria are bound.
fn project_stock(inputs: &ses_calc::Inputs<'_>) -> Option<ses_wood::WoodStock> {
    inputs.bound.get("criteria").filter(|c| !c.is_null())?;
    Some(inputs.port::<ses_criteria::DesignCriteria>("criteria").ok()?.materials.wood)
}

/// Whether the project's wood differs from what the sheet had stored.
fn restocked<T: serde::Serialize>(inputs: &ses_calc::Inputs<'_>, now: &T) -> bool {
    let now = serde_json::to_value(now).unwrap_or_default();
    now["wood_from"] == "project" && ses_wood::stock::STOCK_FIELDS.iter().chain(&["/ridge_stock"]).any(|p| now.pointer(p) != inputs.value.pointer(p))
}

/// Species, grade, glulam or LVL typed on a sheet that followed its
/// project's is the sheet's own (ADR 0215).
fn own_wood(input: &mut serde_json::Value, path: &str) {
    if ses_wood::stock::STOCK_FIELDS.contains(&path) && input.get("wood_from").is_some() {
        input["wood_from"] = "sheet".into();
    }
}

/// `next`, `input` with another choice on it, holding on to that choice's
/// wood where it is not what the sheet took from its project.
fn hold_wood(input: &serde_json::Value, mut next: serde_json::Value, choice: &serde_json::Value, stock: &[&str]) -> serde_json::Value {
    if stock.iter().any(|p| choice.pointer(p).is_some_and(|v| Some(v) != input.pointer(p))) {
        own_wood(&mut next, stock[0]);
    }
    next
}

/// `input` with `choice` in the fields `fields` names.
fn put_choice(fields: &[&str], input: &serde_json::Value, choice: &serde_json::Value) -> serde_json::Value {
    let mut v = input.clone();
    for path in fields {
        if let Some(x) = choice.pointer(path) {
            ses_calc::schema::set(&mut v, path, x.clone());
        }
    }
    v
}

/// The spec of the choice between the project's wood and the sheet's.
fn wood_from(group: &str) -> ses_calc::schema::InputSpec {
    ses_calc::schema::InputSpec::new("/wood_from", "Wood", group, ses_calc::schema::Kind::choice(&[("project", "The project's"), ("sheet", "This sheet's own")]))
        .help("The project's species and grade are on Building criteria, under Materials. Change them there and every sheet that follows them is checked again.")
        .example("This sheet's own for a No.1 beam in a No.2 house. Picking a species or grade here sets it for you.")
        .basis("The engineer's choice.")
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
