//! Shared results-page chrome: view switcher and header slots.

use dioxus::prelude::*;
use ses_ui::{Button, Commands, ConfirmButton, ProjectSelect};

use super::page_save::PageSave;
use super::ratios::RatioChip;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResultView {
    OnePage,
    DetailSummary,
    DetailResults,
}

impl ResultView {
    pub fn label(self) -> &'static str {
        match self {
            ResultView::OnePage => "One-page summary",
            ResultView::DetailSummary => "Detail summary",
            ResultView::DetailResults => "Detail results",
        }
    }
}

/// Title field on the left of the analysis header.
#[component]
pub fn AnalysisTitle(save: PageSave) -> Element {
    let mut title = save.title;
    rsx! {
        input {
            class: "page-header-title",
            value: "{title}",
            placeholder: "Page title",
            oninput: move |e| title.set(e.value()),
        }
    }
}

/// Ratio chips for the analysis header center.
#[component]
pub fn RatioChips(chips: Vec<RatioChip>) -> Element {
    if chips.is_empty() {
        return rsx! { span { class: "muted", "—" } };
    }
    rsx! {
        for (i, chip) in chips.iter().enumerate() {
            div {
                key: "{i}",
                class: if chip.bad() { "ratio-chip bad" } else { "ratio-chip" },
                span { class: "label", "{chip.label}" }
                span { class: "value", "{chip.percent()}" }
            }
        }
    }
}

/// New / Duplicate / Delete and save status for the analysis header.
#[component]
pub fn AnalysisCommands(
    save: PageSave,
    on_duplicate: EventHandler<()>,
    #[props(default)] show_project_picker: bool,
) -> Element {
    let status = (save.status)();
    let no_run = (save.run_id)().is_none();
    let busy = save.action().busy();
    let save_new = save.clone();
    let save_del = save.clone();
    rsx! {
        Commands {
            if show_project_picker {
                ProjectSelect { value: save.picked, active_only: true, style: "max-width:180px".to_string() }
            }
            Button { small: true, onclick: move |_| save_new.new_page(), "New" }
            Button {
                small: true,
                disabled: no_run,
                onclick: move |_| on_duplicate.call(()),
                "Duplicate"
            }
            ConfirmButton {
                label: "Delete".to_string(),
                confirm_label: "Delete page".to_string(),
                prompt: Some("Delete this page?".to_string()),
                danger: true,
                small: true,
                busy,
                on_confirm: move |_| save_del.delete_page(),
            }
            if !status.is_empty() {
                span { class: "save-status", "{status}" }
            }
        }
    }
}

/// Three view buttons for the results header center.
#[component]
pub fn ResultViewTabs(view: Signal<ResultView>) -> Element {
    let mut view = view;
    rsx! {
        div { class: "view-tabs",
            for v in [ResultView::OnePage, ResultView::DetailSummary, ResultView::DetailResults] {
                button {
                    key: "{v.label()}",
                    class: if view() == v { "on" } else { "" },
                    onclick: move |_| view.set(v),
                    "{v.label()}"
                }
            }
        }
    }
}

/// Print button for the results header.
#[component]
pub fn PrintCommand(on_print: EventHandler<()>) -> Element {
    rsx! {
        Commands {
            Button { primary: true, small: true, onclick: move |_| on_print.call(()), "Print PDF" }
        }
    }
}
