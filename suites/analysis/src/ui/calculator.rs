use dioxus::prelude::*;
use ses_ui::{use_principal, Banner, PageHeader, RequireRole, Tone};

use super::crane_pad::CranePadScreen;

/// One calculator's screen. Each calculator brings its own form; this picks
/// it by id. Adding a calculator means one more arm here.
#[component]
pub fn CalculatorPage(calculator: ReadSignal<String>) -> Element {
    rsx! { CalculatorView { calculator } }
}

/// The same screen inside a project. The project comes from the project
/// scope the shell provides, so it follows the route.
#[component]
pub fn ProjectCalculatorPage(id: ReadSignal<String>, calculator: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { CalculatorView { calculator } }
}

#[component]
fn CalculatorView(calculator: ReadSignal<String>) -> Element {
    let me = use_principal();
    rsx! {
        RequireRole { allowed: me.can_run_analysis(), message: "Only engineers can run analyses.",
            match calculator().as_str() {
                ses_calc::crane_pad::ID => rsx! { CranePadScreen {} },
                other => rsx! {
                    PageHeader { title: "Unknown calculator" }
                    Banner { tone: Tone::Bad, message: format!("There is no screen for '{other}'.") }
                },
            }
        }
    }
}
