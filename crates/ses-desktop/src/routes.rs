//! The desktop's composition root: one route per suite screen. Adding a suite
//! adds its screens here and its `SuiteMeta` to [`suites`]; nothing else in
//! the shell changes.

use dioxus::prelude::*;
use ses_ports::SuiteMeta;
use suite_analysis::ui::{
    AnalysisPage, CalculatorPage, ProjectCalculatorPage, ProjectEngineeringPage, ProjectRunPage, RunPage,
};
use suite_invoice::ui::{
    InvoicePage, InvoicesPage, ProjectInvoicePage, ProjectInvoicesPage, ProjectRatePage, RatesPage,
};
use suite_project::ui::{
    ApprovalsPage, MyTimePage, ProjectActivityPage, ProjectPage, ProjectTasksPage, ProjectTeamPage, ProjectTimePage,
    ProjectsPage,
};

use crate::account::AccountPage;
use crate::departments::{AccountingPage, DraftingPage};
use crate::people::PeoplePage;
use crate::shell::{Home, NotFound, Shell};

#[derive(Routable, Clone, PartialEq)]
#[rustfmt::skip]
pub enum Route {
    #[layout(Shell)]
        #[route("/")]
        Home {},
        // --- project suite ---
        #[route("/projects")]
        ProjectsPage {},
        // Everything about one project. The shell shows the project tree
        // beside these pages. Fixed segments come before `:calculator`.
        #[nest("/projects/:id")]
            #[route("/")]
            ProjectPage { id: String },
            #[route("/tasks")]
            ProjectTasksPage { id: String },
            #[route("/team")]
            ProjectTeamPage { id: String },
            #[route("/time")]
            ProjectTimePage { id: String },
            #[route("/activity")]
            ProjectActivityPage { id: String },
            #[route("/engineering")]
            ProjectEngineeringPage { id: String },
            #[route("/engineering/runs/:run")]
            ProjectRunPage { id: String, run: String },
            #[route("/engineering/:calculator")]
            ProjectCalculatorPage { id: String, calculator: String },
            #[route("/drafting")]
            DraftingPage { id: String },
            #[route("/accounting")]
            AccountingPage { id: String },
            #[route("/billing")]
            ProjectInvoicesPage { id: String },
            #[route("/billing/rate")]
            ProjectRatePage { id: String },
            #[route("/billing/invoices/:invoice")]
            ProjectInvoicePage { id: String, invoice: String },
        #[end_nest]
        #[route("/time")]
        MyTimePage {},
        #[route("/time/approvals")]
        ApprovalsPage {},
        // --- analysis suite ---
        #[route("/analysis")]
        AnalysisPage {},
        #[route("/analysis/runs/:id")]
        RunPage { id: String },
        #[route("/analysis/:calculator")]
        CalculatorPage { calculator: String },
        // --- invoice suite (rates before :id so "rates" is not read as an id) ---
        #[route("/invoices")]
        InvoicesPage {},
        #[route("/invoices/rates")]
        RatesPage {},
        #[route("/invoices/:id")]
        InvoicePage { id: String },
        // --- shell pages ---
        #[route("/people")]
        PeoplePage {},
        #[route("/account")]
        AccountPage {},
    #[end_layout]
    #[route("/:..segments")]
    NotFound { segments: Vec<String> },
}

/// Every suite the desktop hosts, in sidebar order.
pub fn suites() -> Vec<Box<dyn SuiteMeta>> {
    vec![
        Box::new(suite_project::ProjectSuite),
        Box::new(suite_analysis::AnalysisSuite),
        Box::new(suite_invoice::InvoiceSuite),
    ]
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::Route;

    #[test]
    fn project_paths_parse_to_their_pages() {
        assert!(matches!(Route::from_str("/projects"), Ok(Route::ProjectsPage {})));
        assert!(matches!(Route::from_str("/projects/p1"), Ok(Route::ProjectPage { .. })));
        assert!(matches!(Route::from_str("/projects/p1/tasks"), Ok(Route::ProjectTasksPage { .. })));
        assert!(matches!(Route::from_str("/projects/p1/engineering"), Ok(Route::ProjectEngineeringPage { .. })));
        assert!(matches!(Route::from_str("/projects/p1/engineering/runs/r1"), Ok(Route::ProjectRunPage { .. })));
        assert!(matches!(Route::from_str("/projects/p1/engineering/crane-pad"), Ok(Route::ProjectCalculatorPage { .. })));
        assert!(matches!(Route::from_str("/projects/p1/billing"), Ok(Route::ProjectInvoicesPage { .. })));
        assert!(matches!(Route::from_str("/projects/p1/billing/rate"), Ok(Route::ProjectRatePage { .. })));
        assert!(matches!(Route::from_str("/projects/p1/billing/invoices/i1"), Ok(Route::ProjectInvoicePage { .. })));
        assert!(matches!(Route::from_str("/time"), Ok(Route::MyTimePage {})));
    }
}
