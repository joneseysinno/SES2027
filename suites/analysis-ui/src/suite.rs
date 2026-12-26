//! The analysis suite frame: a ribbon of category menus (each opens its
//! sheets), and a stage that shows the selected sheet beside its result
//! when there is room, or with the result on a tab at the right when there
//! is not.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Banner, EmptyState, Page, ProjectSelect, RequireRole, Ribbon, RibbonGroup, RibbonLink,
    RibbonMenu, RibbonMenuItem, Stage, Suite, Tone, show, use_action, use_api, use_get,
    use_get_when, use_principal, use_project_scope,
};

use crate::groups::SheetGroup;
use suite_analysis::client;
use suite_analysis::dto::*;

use super::building_criteria::BuildingCriteriaWorkbench;
use super::concrete_beam::ConcreteBeamWorkbench;
use super::concrete_column::ConcreteColumnWorkbench;
use super::foundation::FootingWorkbench;
use super::crane_pad::CranePadWorkbench;
use super::design_criteria::{
    BuildingLoadsWorkbench, SiteCriteriaWorkbench, SnowCriteriaWorkbench,
};
use super::geometry_criteria::GeometryCriteriaWorkbench;
use super::retaining_wall::RetainingWallWorkbench;
use super::seismic_criteria::SeismicBuildingWorkbench;
use super::special_shearwall::SpecialShearwallWorkbench;
use super::wind_criteria::{WindBuildingCriteriaWorkbench, WindCcCriteriaWorkbench};
use super::floor_joist::FloorJoistWorkbench;
use super::wood_beam::WoodBeamWorkbench;
use super::roof_framing::RoofFramingWorkbench;
use super::wall_stud::WallStudWorkbench;
use super::wood_column::WoodColumnWorkbench;
use super::wood_connection::ConnectionWorkbench;
use super::wood_diaphragm::WoodDiaphragmWorkbench;
use super::wood_shearwall::WoodShearwallWorkbench;
use super::{calculator_path, run_path};

/// What the route asked for.
#[derive(Clone, PartialEq)]
pub(crate) enum Selection {
    /// Engineering / Analysis home: nothing open yet.
    None,
    /// A calculator by id (design criteria, or a legacy blank route).
    Calculator(String),
    /// A saved run by id.
    Run(String),
}

/// Global Analysis home.
#[component]
pub fn AnalysisPage() -> Element {
    rsx! { AnalysisSuite { selection: Selection::None } }
}

/// Engineering home inside a project.
#[component]
pub fn ProjectEngineeringPage(id: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { AnalysisSuite { selection: Selection::None } }
}

/// One calculator's screen.
#[component]
pub fn CalculatorPage(calculator: ReadSignal<String>) -> Element {
    let selection = Selection::Calculator(calculator());
    rsx! { AnalysisSuite { selection } }
}

/// The same screen inside a project.
#[component]
pub fn ProjectCalculatorPage(id: ReadSignal<String>, calculator: ReadSignal<String>) -> Element {
    let _ = id;
    let selection = Selection::Calculator(calculator());
    rsx! { AnalysisSuite { selection } }
}

/// A saved run.
#[component]
pub fn RunPage(id: ReadSignal<String>) -> Element {
    let selection = Selection::Run(id());
    rsx! { AnalysisSuite { selection } }
}

/// One saved run inside a project.
#[component]
pub fn ProjectRunPage(id: ReadSignal<String>, run: ReadSignal<String>) -> Element {
    let _ = id;
    let selection = Selection::Run(run());
    rsx! { AnalysisSuite { selection } }
}

#[component]
fn AnalysisSuite(selection: Selection) -> Element {
    let me = use_principal();
    let scope = use_project_scope();
    let api = use_api();
    let action = use_action();
    let picked = use_signal(String::new);

    let calculators = use_get::<Vec<CalculatorInfo>>(client::calculators);

    // The route's selection as a signal. A resource's closure is made once,
    // on the first render: capturing `selection` there kept fetching the
    // first run after the route moved to another one (Duplicate, or a click
    // in the tree), so the page went on showing, and saving into, the run it
    // was opened on while the tree marked the new one.
    let mut fetch_selection = use_signal(|| selection.clone());
    if *fetch_selection.peek() != selection {
        fetch_selection.set(selection.clone());
    }
    let run = use_get_when::<RunDto>(move || match &*fetch_selection.read() {
        Selection::Run(id) => Some(client::run(id.clone())),
        _ => None,
    });

    let active_calculator = match &selection {
        Selection::Calculator(id) => Some(id.clone()),
        Selection::Run(_) => match &*run.read() {
            Some(Ok(Some(r))) => Some(r.calculator.clone()),
            _ => None,
        },
        Selection::None => None,
    };

    let project_id = {
        let picked = picked;
        move || match scope {
            Some(id) => id(),
            None => picked(),
        }
    };

    let open_sheet = {
        let api = api.clone();
        move |calculator: String| {
            let project = project_id();
            if project.is_empty() {
                action.fail("Choose the project this sheet belongs to.");
                return;
            }
            let Ok(project_ref) = project.parse::<NodeRef>() else {
                action.fail("Choose the project this sheet belongs to.");
                return;
            };
            if ses_criteria::is_criteria_sheet(&calculator) {
                let id = if calculator == ses_criteria::ID {
                    ses_criteria::SITE_ID
                } else {
                    calculator.as_str()
                };
                navigator().push(calculator_path(scope, id));
                return;
            }
            let api = api.clone();
            let nav = navigator();
            action.run(async move {
                let body = NewRun {
                    calculator,
                    title: String::new(),
                    input: None,
                    ..NewRun::default()
                };
                let run = client::create_run(&api, project_ref, &body).await?;
                nav.push(run_path(scope, &run.id.to_string()));
                Ok(())
            });
        }
    };

    rsx! {
        Suite {
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Codes".to_string(),
                        RibbonLink { to: "/analysis/codes".to_string(), label: "Code library".to_string(), active: false }
                        RibbonLink { to: "/analysis/textbook".to_string(), label: "Audit textbook".to_string(), active: false }
                    }
                    RibbonGroup { label: "Office".to_string(),
                        RibbonLink { to: crate::office::PATH.to_string(), label: "Office defaults".to_string(), active: false }
                    }
                    if me.can_run_analysis() {
                        {show(calculators, move |list| {
                            let nav = navigator();
                            let sheets: Vec<_> = list.iter().filter(|c| crate::groups::has_screen(&c.id)).cloned().collect();
                            let open_id = active_calculator.clone();
                            rsx! {
                                for group in SheetGroup::ALL {
                                    {
                                        let in_group: Vec<_> = sheets
                                            .iter()
                                            .filter(|c| crate::groups::group_of(&c.id) == Some(group))
                                            .cloned()
                                            .collect();
                                        if in_group.is_empty() {
                                            rsx! {}
                                        } else {
                                            let group_open = open_id.as_deref().and_then(crate::groups::group_of) == Some(group);
                                            rsx! {
                                                RibbonMenu {
                                                    key: "{group:?}",
                                                    label: group.label().to_string(),
                                                    icon: group.icon().to_string(),
                                                    active: group_open,
                                                    for c in in_group.iter() {
                                                        {
                                                            let id = c.id.clone();
                                                            let open = open_sheet.clone();
                                                            let item_open = sheet_is_open(&c.id, open_id.as_deref());
                                                            if ses_criteria::is_criteria_sheet(&c.id) {
                                                                let dest = calculator_path(scope, &c.id);
                                                                let nav = nav.clone();
                                                                rsx! {
                                                                    RibbonMenuItem {
                                                                        key: "{c.id}",
                                                                        label: c.name.clone(),
                                                                        active: item_open,
                                                                        onclick: move |_| { nav.push(dest.clone()); },
                                                                    }
                                                                }
                                                            } else {
                                                                rsx! {
                                                                    RibbonMenuItem {
                                                                        key: "{c.id}",
                                                                        label: c.name.clone(),
                                                                        active: item_open,
                                                                        disabled: action.busy(),
                                                                        onclick: move |_| open(id.clone()),
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        })}
                    }
                }
            },
            {action.error()}
            Stage { dense: true,
                // The project picker is a pod on the page, not a page of its
                // own: a third page beside a sheet's inputs and results made
                // the stage need 1592px, so below that only one page showed
                // (ADR 0062). Criteria sheets carry their own picker.
                match &selection {
                    Selection::None => rsx! {
                        Page {
                            title: if scope.is_some() { "Engineering" } else { "Analysis" },
                            subtitle: "Choose a sheet from the ribbon".to_string(),
                            notices: rsx! { Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() } },
                            if scope.is_none() {
                                PodProjectPicker { picked }
                            }
                            EmptyState { message: "Open a calculator from the ribbon, or pick a sheet in the project tree." }
                        }
                    },
                    Selection::Calculator(id) if id == super::alternates::ID => rsx! {
                        RequireRole { allowed: me.can_run_analysis(), message: "Only engineers can run analyses.",
                            super::alternates::ScheduleWorkbench {}
                        }
                    },
                    Selection::Calculator(id) if id == super::member_sheets::ID => rsx! {
                        RequireRole { allowed: me.can_run_analysis(), message: "Only engineers can run analyses.",
                            super::member_sheets::MemberSheetsWorkbench {}
                        }
                    },
                    Selection::Calculator(id) if ses_criteria::is_criteria_sheet(id) => rsx! {
                        RequireRole { allowed: me.can_run_analysis(), message: "Only engineers can run analyses.",
                            {workbench_for(id, None)}
                        }
                    },
                    Selection::Calculator(_) => rsx! {
                        Page {
                            title: "New sheet",
                            notices: rsx! { Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() } },
                            if scope.is_none() {
                                PodProjectPicker { picked }
                            }
                            EmptyState { message: "Use the ribbon to open a new sheet. Existing sheets are in the project tree." }
                        }
                    },
                    Selection::Run(_) => rsx! {
                        {show(run, |maybe| match maybe {
                            None => rsx! { EmptyState { message: "Loading run…" } },
                            Some(r) => rsx! {
                                super::member_sheets::SheetCovers { key: "{r.id}", id: r.id }
                                {workbench_for(&r.calculator, Some(r))}
                            },
                        })}
                    },
                }
            }
        }
    }
}

#[component]
fn PodProjectPicker(picked: Signal<String>) -> Element {
    rsx! {
        ses_ui::Pod { title: "Project",
            ProjectSelect { value: picked, active_only: true }
        }
    }
}

/// Each saved run gets its own workbench instance. Without a key, opening
/// another run of the same calculator (Duplicate does that) reuses the open
/// workbench: its effects and save handle were made for the first run, so
/// edits and renames on the new page were saved into the old run.
fn run_key(seeded: Option<&RunDto>) -> String {
    seeded
        .map(|r| r.id.to_string())
        .unwrap_or_else(|| "new".into())
}

/// Whether the open sheet is this method. The legacy combined criteria id
/// opens Site criteria, so that row is the one marked.
fn sheet_is_open(method: &str, open: Option<&str>) -> bool {
    match open {
        Some(ses_criteria::ID) => method == ses_criteria::SITE_ID,
        Some(other) => other == method,
        None => false,
    }
}

/// Whether the workbench can read the run's inputs (a new sheet always can).
/// Without this it would open on its starting values and show a result for
/// something nobody entered.
fn opens<T: serde::de::DeserializeOwned>(seeded: Option<&RunDto>) -> bool {
    seeded.is_none_or(|r| serde_json::from_value::<T>(r.input.clone()).is_ok())
}

fn unreadable(seeded: Option<&RunDto>) -> Element {
    let title = seeded.map(|r| r.title.clone()).unwrap_or_default();
    rsx! {
        Page { title,
            notices: rsx! {
                Banner { tone: Tone::Bad, message: "This version of SES cannot read the inputs saved with this sheet, so it shows no result. The saved sheet is unchanged.".to_string() }
            },
        }
        Page { title: "Results",
            EmptyState { message: "Nothing to show." }
        }
    }
}

fn workbench_for(calculator: &str, seeded: Option<&RunDto>) -> Element {
    match calculator {
        ses_criteria::ID
        | ses_criteria::SITE_ID
        | ses_criteria::SEISMIC_ID
        | ses_criteria::WIND_SITE_ID => {
            rsx! { SiteCriteriaWorkbench {} }
        }
        // Older links to Building geometry open the parts editor, which now
        // lives under Drafting (ADR 0047).
        ses_criteria::GEOMETRY_ID => {
            rsx! { GeometryCriteriaWorkbench {} }
        }
        ses_criteria::BUILDING_CRITERIA_ID => {
            rsx! { BuildingCriteriaWorkbench {} }
        }
        ses_criteria::SNOW_ID => {
            rsx! { SnowCriteriaWorkbench {} }
        }
        ses_criteria::SEISMIC_BUILDING_ID => {
            rsx! { SeismicBuildingWorkbench {} }
        }
        ses_criteria::WIND_BUILDING_ID => {
            rsx! { WindBuildingCriteriaWorkbench {} }
        }
        ses_criteria::WIND_CC_ID => {
            rsx! { WindCcCriteriaWorkbench {} }
        }
        ses_criteria::BUILDING_LOADS_ID => {
            rsx! { BuildingLoadsWorkbench {} }
        }
        calc_crane_pad::ID if !opens::<super::crane_pad::CranePadDraft>(seeded) => unreadable(seeded),
        calc_crane_pad::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { CranePadWorkbench { key: "{key}", seed } }
        }
        calc_retaining_wall::ID if !opens::<calc_retaining_wall::Inputs>(seeded) => unreadable(seeded),
        calc_retaining_wall::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { RetainingWallWorkbench { key: "{key}", seed } }
        }
        calc_wood_lateral::diaphragm::ID if !opens::<calc_wood_lateral::diaphragm::WoodDiaphragmInput>(seeded) => unreadable(seeded),
        calc_wood_lateral::diaphragm::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { WoodDiaphragmWorkbench { key: "{key}", seed } }
        }
        calc_wood_lateral::shearwall::ID if !opens::<calc_wood_lateral::shearwall::WoodShearwallInput>(seeded) => unreadable(seeded),
        calc_wood_lateral::shearwall::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { WoodShearwallWorkbench { key: "{key}", seed } }
        }
        calc_concrete_lateral::ID if !opens::<calc_concrete_lateral::SpecialWallInput>(seeded) => unreadable(seeded),
        calc_concrete_lateral::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { SpecialShearwallWorkbench { key: "{key}", seed } }
        }
        calc_members::concrete_beam::ID if !opens::<calc_members::concrete_beam::ConcreteBeamInput>(seeded) => unreadable(seeded),
        calc_members::concrete_beam::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { ConcreteBeamWorkbench { key: "{key}", seed } }
        }
        calc_members::joist::ID if !opens::<calc_members::joist::FloorJoistInput>(seeded) => unreadable(seeded),
        calc_members::joist::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { FloorJoistWorkbench { key: "{key}", seed } }
        }
        calc_members::wood_beam::ID if !opens::<ses_wood::beam::WoodBeamInput>(seeded) => unreadable(seeded),
        calc_members::wood_beam::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { WoodBeamWorkbench { key: "{key}", seed } }
        }
        calc_members::wood_column::ID if !opens::<calc_members::wood_column::WoodColumnInput>(seeded) => unreadable(seeded),
        calc_members::wood_column::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { WoodColumnWorkbench { key: "{key}", seed } }
        }
        calc_members::roof_framing::ID if !opens::<calc_members::roof_framing::RoofInput>(seeded) => unreadable(seeded),
        calc_members::roof_framing::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { RoofFramingWorkbench { key: "{key}", seed } }
        }
        calc_members::stud::ID if !opens::<calc_members::stud::StudInput>(seeded) => unreadable(seeded),
        calc_members::stud::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { WallStudWorkbench { key: "{key}", seed } }
        }
        calc_members::connection::ID if !opens::<calc_members::connection::ConnectionInput>(seeded) => unreadable(seeded),
        calc_members::connection::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { ConnectionWorkbench { key: "{key}", seed } }
        }
        calc_members::concrete_column::ID if !opens::<calc_members::concrete_column::ConcreteColumnInput>(seeded) => unreadable(seeded),
        calc_members::concrete_column::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { ConcreteColumnWorkbench { key: "{key}", seed } }
        }
        calc_members::foundation::ID if !opens::<calc_members::foundation::FootingInput>(seeded) => unreadable(seeded),
        calc_members::foundation::ID => {
            let seed = seeded.cloned();
            let key = run_key(seeded);
            rsx! { FootingWorkbench { key: "{key}", seed } }
        }
        other => rsx! {
            Page { title: "Unknown calculator",
                notices: rsx! {
                    Banner { tone: Tone::Bad, message: format!("There is no screen for '{other}'.") }
                },
                EmptyState { message: "Pick another calculator from the ribbon." }
            }
            Page { title: "Result",
                EmptyState { message: "Nothing to show." }
            }
        },
    }
}
