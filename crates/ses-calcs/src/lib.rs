//! Every method SES ships, in one [`Registry`].
//!
//! Only composition roots (the server, the desktop) and tests call
//! [`registry`]; suites receive the registry they are given. Adding a method:
//! write it in a `calcs/*` crate, add it here, add its golden cases, and give
//! it a screen (or let the generic one show it) in the suite UIs that offer it.

use ses_calc::Registry;

pub use ses_calc;

/// The registry, built fresh. Cheap: methods are unit structs.
pub fn registry() -> Registry {
    use calc_criteria::*;
    Registry::new()
        .with(SiteCriteriaCalc)
        .with(BuildingCriteriaCalc)
        .with(GeometryCriteriaCalc)
        .with(SeismicBuildingCalc)
        .with(SeismicCriteriaCalc)
        .with(SnowCriteriaCalc)
        .with(WindSiteCriteriaCalc)
        .with(WindBuildingCriteriaCalc)
        .with(WindCcCriteriaCalc)
        .with(BuildingLoadsCalc)
        .with(DesignCriteriaCalc)
        .with(calc_crane_pad::CranePad)
        .with(calc_retaining_wall::RetainingWall)
        .with(calc_members::BeamCalc)
        .with(calc_members::ConcreteBeamCalc)
        .with(calc_members::WoodBeamCalc)
        .with(calc_members::ColumnCalc)
        .with(calc_members::WoodColumnCalc)
        .with(calc_members::ConcreteColumnCalc)
        .with(calc_members::FoundationCalc)
        .with(calc_members::FloorJoistCalc)
        .with(calc_members::WallStudCalc)
        .with(calc_members::ShearTransferCalc)
        .with(calc_members::RoofFramingCalc)
        .with(calc_members::ConnectionCalc)
        .with(calc_wood_lateral::WoodDiaphragm)
        .with(calc_wood_lateral::WoodShearwall)
        .with(calc_concrete_lateral::SpecialShearwall)
}

#[cfg(test)]
mod books;
#[cfg(test)]
mod citations;
#[cfg(test)]
mod crosscheck;
#[cfg(test)]
mod bailey_beams;
#[cfg(test)]
mod goldens;
#[cfg(test)]
mod examples;
#[cfg(test)]
mod explained;
#[cfg(test)]
mod levels;
#[cfg(test)]
mod load_lists;
#[cfg(test)]
mod pages;
