//! Desktop screens for the analysis suite.

mod calculator;
mod crane_pad;
mod history;
mod project;
mod run;

pub use calculator::{CalculatorPage, ProjectCalculatorPage};
pub use history::AnalysisPage;
pub use project::{ProjectEngineeringPage, ProjectRunPage};
pub use run::RunPage;
