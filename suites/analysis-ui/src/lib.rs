//! Desktop screens for the analysis suite. Each screen is written once and
//! asks `ses_ui::use_project_scope` whether it is shown inside a project.

mod alternates;
mod audit;
mod calc_status;
mod codes;
mod concrete_beam;
mod crane_pad;
mod criteria_save;
mod design_criteria;
mod floor_joist;
mod foundation;
mod framing_panel;
mod building_criteria;
mod geometry_criteria;
mod pictured;
mod parts_editor;
mod groups;
mod history;
mod load_entry;
mod member_sheets;
mod office;
mod options;
mod page_save;
mod print;
mod ratios;
mod report;
mod retaining_wall;
mod roof_framing;
mod seismic_criteria;
mod seismic_stories;
mod site_data_view;
mod result_views;
mod suite;
mod textbook;
mod tree;
mod wind_criteria;
mod wind_inputs;
mod special_shearwall;
mod wall_stud;
mod wood_beam;
mod wood_column;
mod wood_connection;
mod concrete_column;
mod wood_diaphragm;
mod wood_shearwall;

pub use codes::{CodeEditionPage, CodeItemPage, CodeLibraryPage};
pub use office::OfficeDefaultsPage;
pub use textbook::{TextbookListPage, TextbookPage};
pub use geometry_criteria::BuildingPartsPage;
pub use history::{
    HistoryRestore, HistoryToggle, HistoryTree, provide_history_open, provide_history_restore,
};
pub use suite::{
    AnalysisPage, CalculatorPage, ProjectCalculatorPage, ProjectEngineeringPage, ProjectRunPage,
    RunPage,
};
pub use tree::{EngineeringTree, bump_analysis_tree, provide_analysis_tree_tick};

use dioxus::prelude::ReadSignal;
use ses_ui::scoped_path;

/// Where a calculator opens: under the project when there is one.
pub(crate) fn calculator_path(scope: Option<ReadSignal<String>>, calculator: &str) -> String {
    scoped_path(
        scope,
        &format!("engineering/{calculator}"),
        &format!("/analysis/{calculator}"),
    )
}

/// Where a saved run opens.
pub(crate) fn run_path(scope: Option<ReadSignal<String>>, run: &str) -> String {
    scoped_path(
        scope,
        &format!("engineering/runs/{run}"),
        &format!("/analysis/runs/{run}"),
    )
}

/// Engineering / Analysis home for the current scope.
pub(crate) fn engineering_path(scope: Option<ReadSignal<String>>) -> String {
    scoped_path(scope, "engineering", "/analysis")
}
