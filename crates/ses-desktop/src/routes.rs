//! The desktop's composition root: one route per suite screen. Adding a suite
//! adds its screens here and its `SuiteMeta` to [`suites`]; nothing else in
//! the shell changes.

use dioxus::prelude::*;
use ses_calc_ui::ComponentLab;
use ses_ports::SuiteMeta;
use ses_ui::{
    Ribbon, RibbonGroup, RibbonLink, Stage, Suite, UiGallery, is_active_path, use_principal,
    use_route_path,
};
use suite_analysis_ui::{
    AnalysisPage, CalculatorPage, CodeEditionPage, CodeItemPage,
    CodeLibraryPage, EngineeringTree, OfficeDefaultsPage, TextbookListPage, TextbookPage, ProjectCalculatorPage, ProjectEngineeringPage,
    ProjectRunPage, RunPage, provide_analysis_tree_tick, provide_history_open,
    provide_history_restore,
};
use suite_draft_ui::{DraftTree, ProjectDraftingPage, ProjectDraftingViewPage};
use suite_invoice_ui::{
    BillingFrame, BillingTree, InvoicePage, InvoicesPage, ProjectInvoicePage, ProjectInvoicesPage,
    ProjectRatePage, RatesPage,
};
use suite_library_ui::{
    CitedPage, FilesFrame, FilesTree, LibraryPage, ProjectFilesPage, SheetPage, SubmittalPage,
};
use suite_plan_ui::{
    MyWorkPage, NewFromTemplatePage, NewPlannedProjectPage, PlanFrame, PlanTree, PlanningFrame,
    ProjectPlanPage, ReviewDeskPage, ReviewPage, TemplatePage, TemplatesPage,
};
use suite_project_ui::{
    ApprovalsPage, ContactPage, ContactsPage, ImportContactsPage, MyTimePage, OverviewFrame,
    OverviewTree, ProjectActivityPage, ProjectPage, ProjectTasksPage, ProjectTeamPage,
    ProjectTimePage, ProjectsFrame, ProjectsPage,
};

use crate::account::AccountPage;
use crate::departments::AccountingPage;
use crate::home::Home;
use crate::people::PeoplePage;
use crate::shell::{NotFound, Shell};

#[derive(Routable, Clone, PartialEq)]
#[rustfmt::skip]
pub enum Route {
    #[layout(Shell)]
        #[layout(HomeLayout)]
            #[route("/")]
            Home {},
        #[end_layout]
        // --- project suite ---
        #[layout(ProjectsLayout)]
            #[route("/projects")]
            ProjectsPage {},
            #[route("/time")]
            MyTimePage {},
            #[route("/time/approvals")]
            ApprovalsPage {},
            // `import` before `:id` so it is not read as a contact id.
            #[route("/contacts")]
            ContactsPage {},
            #[route("/contacts/import")]
            ImportContactsPage {},
            #[route("/contacts/:id")]
            ContactPage { id: String },
        #[end_layout]
        // Everything about one project. The shell shows the project tree
        // beside these pages. Fixed segments come before `:calculator`.
        #[nest("/projects/:id")]
            #[layout(ProjectLayout)]
                #[layout(OverviewLayout)]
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
                #[end_layout]
                #[layout(ProjectPlanLayout)]
                    #[route("/plan")]
                    ProjectPlanPage { id: String },
                #[end_layout]
                #[layout(ProjectFilesLayout)]
                    #[route("/files")]
                    ProjectFilesPage { id: String },
                    // The page of a catalog that a calculation names.
                    #[route("/files/cited?:code&:page&:sheet")]
                    CitedPage { id: String, code: String, page: String, sheet: String },
                    #[route("/files/submittal")]
                    SubmittalPage { id: String },
                    #[route("/files/:filing?:page")]
                    SheetPage { id: String, filing: String, page: u32 },
                #[end_layout]
                #[route("/engineering")]
                ProjectEngineeringPage { id: String },
                #[route("/engineering/runs/:run")]
                ProjectRunPage { id: String, run: String },
                #[route("/engineering/:calculator")]
                ProjectCalculatorPage { id: String, calculator: String },
                #[route("/drafting")]
                ProjectDraftingPage { id: String },
                // The building's sizes moved beside the sheets that read them
                // (ADR 0210).
                #[redirect("/drafting/parts", |id: String| Route::ProjectCalculatorPage { id, calculator: "building_geometry".into() })]
                // Every other drafting screen, opened from the project tree
                // (`suite_draft_ui::DraftView`).
                #[route("/drafting/:view")]
                ProjectDraftingViewPage { id: String, view: String },
                #[layout(AccountingLayout)]
                    #[route("/accounting")]
                    AccountingPage { id: String },
                #[end_layout]
                #[layout(ProjectBillingLayout)]
                    #[route("/billing")]
                    ProjectInvoicesPage { id: String },
                    #[route("/billing/rate")]
                    ProjectRatePage { id: String },
                    #[route("/billing/invoices/:invoice")]
                    ProjectInvoicePage { id: String, invoice: String },
                #[end_layout]
            #[end_layout]
        #[end_nest]
        // --- planning suite (fixed segments before :id / :template) ---
        #[layout(PlanningLayout)]
            #[route("/planning")]
            TemplatesPage {},
            #[route("/planning/my-work")]
            MyWorkPage {},
            #[route("/planning/review")]
            ReviewDeskPage {},
            #[route("/planning/review/:task")]
            ReviewPage { task: String },
            #[route("/planning/new")]
            NewPlannedProjectPage {},
            #[route("/planning/new/:template")]
            NewFromTemplatePage { template: String },
            #[route("/planning/templates/:id")]
            TemplatePage { id: String },
        #[end_layout]
        // --- analysis suite ---
        #[layout(LibraryLayout)]
            #[route("/library")]
            LibraryPage {},
        #[end_layout]
        #[route("/analysis")]
        AnalysisPage {},
        // The code library's verify screen (fixed `codes` before `:calculator`).
        #[route("/analysis/codes")]
        CodeLibraryPage {},
        #[route("/analysis/codes/:edition")]
        CodeEditionPage { edition: String },
        #[route("/analysis/codes/:edition/:item")]
        CodeItemPage { edition: String, item: String },
        // The audit textbook (fixed `textbook` before `:calculator`).
        #[route("/analysis/textbook")]
        TextbookListPage {},
        #[route("/analysis/textbook/:method")]
        TextbookPage { method: String },
        // What new projects start with (fixed `office` before `:calculator`).
        #[route("/analysis/office")]
        OfficeDefaultsPage {},
        #[route("/analysis/runs/:id")]
        RunPage { id: String },
        #[route("/analysis/:calculator")]
        CalculatorPage { calculator: String },
        // --- invoice suite (rates before :id so "rates" is not read as an id) ---
        #[layout(BillingLayout)]
            #[route("/invoices")]
            InvoicesPage {},
            #[route("/invoices/rates")]
            RatesPage {},
            #[route("/invoices/:id")]
            InvoicePage { id: String },
        #[end_layout]
        // --- shell pages ---
        #[layout(AdminLayout)]
            #[route("/people")]
            PeoplePage {},
            #[route("/account")]
            AccountPage {},
            // Every shared ses-ui component on one page (linked in debug builds).
            #[route("/dev/ui")]
            UiGallery {},
            // The sheet components on a sample sheet, to try as they are built.
            #[route("/dev/components")]
            ComponentLab {},
        #[end_layout]
    #[end_layout]
    #[route("/:..segments")]
    NotFound { segments: Vec<String> },
}

/// Wraps every `/projects/:id/...` page. Screens read the project from this
/// scope (`ses_ui::use_project_scope`), so one screen serves both the global
/// and the in-project route and follows the route when it changes.
#[component]
fn ProjectLayout(id: ReadSignal<String>) -> Element {
    ses_ui::provide_project_scope(id);
    ses_ui::provide_pick();
    provide_analysis_tree_tick();
    provide_history_open();
    provide_history_restore();
    // Keyed by the project: moving to another project makes every screen
    // again, so nothing one project showed (an open assembly, a 3D scene,
    // a captured id) is carried into the next (aj 2026-12-17).
    rsx! {
        for p in std::iter::once(id()) {
            ProjectPages { key: "{p}" }
        }
    }
}

#[component]
fn ProjectPages() -> Element {
    let project = ses_ui::use_project_scope();
    rsx! {
        Outlet::<Route> {}
        if let Some(project) = project {
            ses_graph_ui::Beside { project }
        }
    }
}

/// Home keeps the navigation beside it: it is what a person came for.
#[component]
fn HomeLayout() -> Element {
    rsx! { Suite { rail: true, docked: true, Stage { Outlet::<Route> {} } } }
}

#[component]
fn ProjectPlanLayout(id: ReadSignal<String>) -> Element {
    rsx! { PlanFrame { project: id, Outlet::<Route> {} } }
}

#[component]
fn ProjectFilesLayout(id: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { FilesFrame { Outlet::<Route> {} } }
}

#[component]
fn LibraryLayout() -> Element {
    rsx! { FilesFrame { Outlet::<Route> {} } }
}

/// No suite of its own yet, so no icons but the menu.
#[component]
fn AccountingLayout(id: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { Suite { rail: true, Stage { Outlet::<Route> {} } } }
}

/// Ribbon for the project list and the person's own time.
#[component]
fn ProjectsLayout() -> Element {
    rsx! { ProjectsFrame { Outlet::<Route> {} } }
}

/// Ribbon for a project's overview pages.
#[component]
fn OverviewLayout(id: ReadSignal<String>) -> Element {
    rsx! { OverviewFrame { project: id, Outlet::<Route> {} } }
}

/// Ribbon for the planning pages outside a project.
#[component]
fn PlanningLayout() -> Element {
    rsx! { PlanningFrame { Outlet::<Route> {} } }
}

/// Ribbon for a project's billing pages (the scope comes from [`ProjectLayout`]).
#[component]
fn ProjectBillingLayout(id: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { BillingFrame { Outlet::<Route> {} } }
}

/// Ribbon for the global invoice pages.
#[component]
fn BillingLayout() -> Element {
    rsx! { BillingFrame { Outlet::<Route> {} } }
}

/// Ribbon for People, Account and the UI gallery.
#[component]
fn AdminLayout() -> Element {
    let me = use_principal();
    let path = use_route_path();

    let mut entries: Vec<(&'static str, &'static str, &'static str)> = Vec::new();
    if me.is_admin() {
        entries.push(("/people", "People", "people"));
    }
    entries.push(("/account", "Account", "person"));
    if cfg!(debug_assertions) {
        entries.push(("/dev/ui", "UI gallery", "parts"));
        entries.push(("/dev/components", "Component lab", "engineering"));
    }
    let all: Vec<String> = entries.iter().map(|(to, _, _)| to.to_string()).collect();

    rsx! {
        Suite { rail: true,
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Administration",
                        for (to, label, icon) in entries.iter() {
                            RibbonLink {
                                key: "{to}",
                                to: to.to_string(),
                                label: label.to_string(),
                                icon: *icon,
                                active: is_active_path(&path, to, &all),
                            }
                        }
                    }
                }
            },
            Stage { Outlet::<Route> {} }
        }
    }
}

/// The project tree's branch for a department, drawn by the suite that owns
/// it. `None` for a department with no suite yet.
pub fn tree_branch(
    section: &str,
    project: ReadSignal<String>,
    current: ReadSignal<String>,
) -> Option<Element> {
    match section {
        "overview" => Some(rsx! { OverviewTree { project, current } }),
        "plan" => Some(rsx! { PlanTree { project, current } }),
        "files" => Some(rsx! { FilesTree { project, current } }),
        "engineering" => Some(rsx! { EngineeringTree { project, current } }),
        "drafting" => Some(rsx! { DraftTree { project, current } }),
        "billing" => Some(rsx! { BillingTree { project, current } }),
        _ => None,
    }
}

/// Every suite the desktop hosts, in sidebar order.
pub fn suites() -> Vec<Box<dyn SuiteMeta>> {
    vec![
        Box::new(suite_project::ProjectSuite),
        Box::new(suite_analysis::AnalysisSuite),
        Box::new(suite_invoice::InvoiceSuite),
        Box::new(suite_plan::PlanSuite),
        Box::new(suite_draft::DraftSuite),
        Box::new(suite_library::LibrarySuite),
    ]
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::Route;

    #[test]
    fn code_library_paths_parse_before_the_calculator_route() {
        assert!(matches!(
            Route::from_str("/analysis/codes"),
            Ok(Route::CodeLibraryPage {})
        ));
        assert!(matches!(
            Route::from_str("/analysis/codes/asce-7-22"),
            Ok(Route::CodeEditionPage { edition }) if edition == "asce-7-22"
        ));
        assert!(matches!(
            Route::from_str("/analysis/codes/asce-7-22/21.00ff"),
            Ok(Route::CodeItemPage { item, .. }) if item == "21.00ff"
        ));
        assert!(matches!(
            Route::from_str("/analysis/crane-pad"),
            Ok(Route::CalculatorPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/analysis/office"),
            Ok(Route::OfficeDefaultsPage {})
        ));
        assert!(matches!(
            Route::from_str("/analysis/textbook"),
            Ok(Route::TextbookListPage {})
        ));
        assert!(matches!(
            Route::from_str("/analysis/textbook/wood.beam"),
            Ok(Route::TextbookPage { method }) if method == "wood.beam"
        ));
    }

    #[test]
    fn project_paths_parse_to_their_pages() {
        assert!(matches!(
            Route::from_str("/projects"),
            Ok(Route::ProjectsPage {})
        ));
        assert!(matches!(
            Route::from_str("/projects/p1"),
            Ok(Route::ProjectPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/tasks"),
            Ok(Route::ProjectTasksPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/engineering"),
            Ok(Route::ProjectEngineeringPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/engineering/runs/r1"),
            Ok(Route::ProjectRunPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/engineering/crane-pad"),
            Ok(Route::ProjectCalculatorPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/drafting/parts"),
            Ok(Route::ProjectCalculatorPage { calculator, .. }) if calculator == "building_geometry"
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/drafting/model"),
            Ok(Route::ProjectDraftingViewPage { view, .. }) if view == "model"
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/billing"),
            Ok(Route::ProjectInvoicesPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/billing/rate"),
            Ok(Route::ProjectRatePage { .. })
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/billing/invoices/i1"),
            Ok(Route::ProjectInvoicePage { .. })
        ));
        assert!(matches!(Route::from_str("/time"), Ok(Route::MyTimePage {})));
        assert!(matches!(
            Route::from_str("/projects/p1/files"),
            Ok(Route::ProjectFilesPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/library"),
            Ok(Route::LibraryPage {})
        ));
        assert!(matches!(
            Route::from_str("/projects/p1/plan"),
            Ok(Route::ProjectPlanPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/planning"),
            Ok(Route::TemplatesPage {})
        ));
        assert!(matches!(
            Route::from_str("/planning/my-work"),
            Ok(Route::MyWorkPage {})
        ));
        assert!(matches!(
            Route::from_str("/planning/review"),
            Ok(Route::ReviewDeskPage {})
        ));
        assert!(matches!(
            Route::from_str("/planning/review/5.00000000000001"),
            Ok(Route::ReviewPage { task }) if task == "5.00000000000001"
        ));
        assert!(matches!(
            Route::from_str("/planning/new"),
            Ok(Route::NewPlannedProjectPage {})
        ));
        assert!(matches!(
            Route::from_str("/planning/new/15.00000000000001"),
            Ok(Route::NewFromTemplatePage { .. })
        ));
        assert!(matches!(
            Route::from_str("/planning/templates/15.00000000000001"),
            Ok(Route::TemplatePage { .. })
        ));
        assert!(matches!(
            Route::from_str("/contacts"),
            Ok(Route::ContactsPage {})
        ));
        assert!(matches!(
            Route::from_str("/contacts/import"),
            Ok(Route::ImportContactsPage {})
        ));
        assert!(matches!(
            Route::from_str("/contacts/3.00000000000001"),
            Ok(Route::ContactPage { .. })
        ));
        assert!(matches!(
            Route::from_str("/dev/ui"),
            Ok(Route::UiGallery {})
        ));
        assert!(matches!(
            Route::from_str("/dev/components"),
            Ok(Route::ComponentLab {})
        ));
    }
}
