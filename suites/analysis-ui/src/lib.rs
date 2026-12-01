//! Desktop screens for the analysis suite. Each screen is written once and
//! asks `ses_ui::use_project_scope` whether it is shown inside a project.

mod crane_pad;
mod criteria_save;
mod design_criteria;
mod history;
mod page_save;
mod print;
mod ratios;
mod retaining_wall;
mod result_views;
mod suite;
mod tree;
mod wood_diaphragm;

pub use history::{
    HistoryRestore, HistoryToggle, HistoryTree, provide_history_open, provide_history_restore,
};
pub use suite::{
    AnalysisPage, CalculatorPage, ProjectCalculatorPage, ProjectEngineeringPage, ProjectRunPage,
    RunPage,
};
pub use tree::{
    CriteriaTick, EngineeringTree, bump_analysis_tree, bump_criteria, provide_analysis_tree_tick,
    provide_criteria_tick,
};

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
