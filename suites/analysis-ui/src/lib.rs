//! Desktop screens for the analysis suite. Each screen is written once and
//! asks `ses_ui::use_project_scope` whether it is shown inside a project.

mod calculator;
mod crane_pad;
mod history;
mod run;
mod tree;

pub use calculator::{CalculatorPage, ProjectCalculatorPage};
pub use history::{AnalysisPage, ProjectEngineeringPage};
pub use run::{ProjectRunPage, RunPage};
pub use tree::EngineeringTree;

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
