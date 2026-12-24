//! How the analysis suite organises methods: which category menu and tree
//! group a method sits in, and which workbench opens it.
//!
//! This is the suite's own view. Methods (`calcs/*`) know nothing about it,
//! so another suite (drafting, planning) can group the same methods its
//! own way. A method that is not listed here still runs and saves; it just
//! has no workbench in this suite yet.

use serde::{Deserialize, Serialize};

/// Where a method's sheets appear: one ribbon menu, and a group in the
/// engineering tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetGroup {
    DesignCriteria,
    Gravity,
    Lateral,
    Foundation,
}

impl SheetGroup {
    pub const ALL: [SheetGroup; 4] = [
        SheetGroup::DesignCriteria,
        SheetGroup::Gravity,
        SheetGroup::Lateral,
        SheetGroup::Foundation,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SheetGroup::DesignCriteria => "Design criteria",
            SheetGroup::Gravity => "Gravity",
            SheetGroup::Lateral => "Lateral",
            SheetGroup::Foundation => "Foundation",
        }
    }

    /// Stroke icon on the category button (`ses_ui` icon names).
    pub fn icon(self) -> &'static str {
        match self {
            SheetGroup::DesignCriteria => "criteria",
            SheetGroup::Gravity => "gravity",
            SheetGroup::Lateral => "lateral",
            SheetGroup::Foundation => "foundation",
        }
    }
}

/// One row per method this suite shows: (method id, group, has a workbench).
const PLACES: &[(&str, SheetGroup, bool)] = &[
    (ses_criteria::SITE_ID, SheetGroup::DesignCriteria, true),
    // Seismic and site wind are pods of the site sheet now; their old ids
    // open it.
    (ses_criteria::SEISMIC_ID, SheetGroup::DesignCriteria, false),
    (
        ses_criteria::BUILDING_CRITERIA_ID,
        SheetGroup::DesignCriteria,
        true,
    ),
    // Building parts are edited under Drafting now; the old id still opens them.
    (ses_criteria::GEOMETRY_ID, SheetGroup::DesignCriteria, false),
    (ses_criteria::SNOW_ID, SheetGroup::DesignCriteria, true),
    (
        ses_criteria::SEISMIC_BUILDING_ID,
        SheetGroup::DesignCriteria,
        true,
    ),
    (
        ses_criteria::WIND_SITE_ID,
        SheetGroup::DesignCriteria,
        false,
    ),
    (
        ses_criteria::WIND_BUILDING_ID,
        SheetGroup::DesignCriteria,
        true,
    ),
    (ses_criteria::WIND_CC_ID, SheetGroup::DesignCriteria, true),
    (
        ses_criteria::BUILDING_LOADS_ID,
        SheetGroup::DesignCriteria,
        true,
    ),
    // The combined criteria id redirects to the site sheet; not a ribbon button.
    (ses_criteria::ID, SheetGroup::DesignCriteria, false),
    (calc_members::beam::ID, SheetGroup::Gravity, false),
    (calc_members::concrete_beam::ID, SheetGroup::Gravity, true),
    (calc_members::roof_framing::ID, SheetGroup::Gravity, true),
    (calc_members::joist::ID, SheetGroup::Gravity, true),
    (calc_members::wood_beam::ID, SheetGroup::Gravity, true),
    (calc_members::wood_column::ID, SheetGroup::Gravity, true),
    (calc_members::stud::ID, SheetGroup::Gravity, true),
    (calc_members::concrete_column::ID, SheetGroup::Gravity, true),
    (calc_members::connection::ID, SheetGroup::Gravity, true),
    (calc_members::column::ID, SheetGroup::Gravity, false),
    (calc_wood_lateral::diaphragm::ID, SheetGroup::Lateral, true),
    (calc_wood_lateral::shearwall::ID, SheetGroup::Lateral, true),
    (calc_concrete_lateral::ID, SheetGroup::Lateral, true),
    (calc_crane_pad::ID, SheetGroup::Foundation, true),
    (calc_retaining_wall::ID, SheetGroup::Foundation, true),
    (calc_members::foundation::ID, SheetGroup::Foundation, false),
];

pub fn group_of(method: &str) -> Option<SheetGroup> {
    PLACES
        .iter()
        .find(|(id, ..)| *id == method)
        .map(|(_, g, _)| *g)
}

/// The suite has a workbench for this method (it is a row in the category menu).
pub fn has_screen(method: &str) -> bool {
    PLACES
        .iter()
        .any(|(id, _, screen)| *id == method && *screen)
}

#[cfg(test)]
mod tests {
    use super::SheetGroup;

    #[test]
    fn every_category_names_its_ribbon_icon() {
        assert_eq!(SheetGroup::DesignCriteria.icon(), "criteria");
        assert_eq!(SheetGroup::Gravity.icon(), "gravity");
        assert_eq!(SheetGroup::Lateral.icon(), "lateral");
        assert_eq!(SheetGroup::Foundation.icon(), "foundation");
    }
}
