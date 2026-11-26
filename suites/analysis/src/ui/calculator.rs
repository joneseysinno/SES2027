use dioxus::prelude::*;
use ses_ui::{use_principal, Banner, PageHeader};

use super::crane_pad::CranePadScreen;

/// One calculator's screen. Each calculator brings its own form; this picks
/// it by id. Adding a calculator means one more arm here.
#[component]
pub fn CalculatorPage(calculator: ReadSignal<String>) -> Element {
    rsx! { CalculatorView { calculator, project: None } }
}

/// The same screen inside a project: the project is fixed, not picked.
#[component]
pub fn ProjectCalculatorPage(id: ReadSignal<String>, calculator: ReadSignal<String>) -> Element {
    rsx! { CalculatorView { calculator, project: Some(id()) } }
}

#[component]
fn CalculatorView(calculator: ReadSignal<String>, project: Option<String>) -> Element {
    let me = use_principal();
    if !me.can_run_analysis() {
        return rsx! { Banner { kind: "error", message: "Only engineers can run analyses." } };
    }
    match calculator().as_str() {
        ses_calc::crane_pad::ID => rsx! { CranePadScreen { project } },
        other => rsx! {
            PageHeader { title: "Unknown calculator" }
            Banner { kind: "error", message: format!("There is no screen for '{other}'.") }
        },
    }
}
