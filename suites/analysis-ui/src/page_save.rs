//! A calculator page's saved run, kept in the shared document store.
//!
//! The workbench keeps its own input signals and calls [`PageSave::track`]
//! from an effect. Every change goes into the run's [`ses_ui::Doc`], which
//! saves on its own after a quiet moment, at once on page focus-out
//! ([`PageSave::commit`]), and keeps going when you leave the page.

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_ports::client::ApiClient;
use ses_ports::NodeRef;
use ses_ui::{Action, Doc, DocSpec, SaveState, Stored, use_action, use_api, use_doc, use_project_scope};
use suite_analysis::client;
use suite_analysis::dto::{NewRun, RunDto, SaveRun};

use super::tree::{bump_analysis_tree, AnalysisTreeTick};
use super::{calculator_path, engineering_path, run_path};

/// What a saved run stores from the page: its title and inputs. The server
/// computes the result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunDraft {
    pub title: String,
    pub input: Value,
}

impl From<RunDto> for RunDraft {
    fn from(r: RunDto) -> Self {
        Self {
            title: r.title,
            input: r.input,
        }
    }
}

fn run_spec(id: String) -> DocSpec<RunDraft> {
    let load_id = id.clone();
    DocSpec::new(
        move |api| {
            let id = load_id.clone();
            async move {
                let run: RunDto = api.get(&client::run(&id)).await?;
                let revision = run.revision;
                Ok(Stored { doc: run.into(), revision })
            }
        },
        move |api, draft: RunDraft, rev| {
            let id = id.clone();
            async move {
                let body = SaveRun {
                    title: draft.title,
                    input: draft.input,
                };
                // Refused (409) if someone else saved the run first; the
                // store then reloads and merges.
                let run = client::update_run_at(&api, &id, rev, &body).await?;
                let revision = run.revision;
                Ok(Stored { doc: run.into(), revision })
            }
        },
    )
}

/// Save state for one analysis page.
#[derive(Clone)]
pub struct PageSave {
    pub title: Signal<String>,
    pub run_id: Signal<Option<String>>,
    /// Project picker when the workbench is outside a project.
    pub picked: Signal<String>,
    /// Last snapshot handed to [`PageSave::track`].
    live: Signal<Option<Value>>,
    pub(crate) doc: Option<Doc<RunDraft>>,
    calculator: &'static str,
    api: ApiClient,
    action: Action,
    scope: Option<ReadSignal<String>>,
    tree_tick: Option<Signal<u64>>,
}

impl PartialEq for PageSave {
    fn eq(&self, other: &Self) -> bool {
        self.calculator == other.calculator
            && (self.run_id)() == (other.run_id)()
            && (self.title)() == (other.title)()
            && (self.picked)() == (other.picked)()
            && self.doc == other.doc
    }
}

impl PageSave {
    /// Hand the page's current inputs over. Call from a `use_effect` that
    /// reads the inputs and the title. Only a real change is passed on.
    pub fn track(&self, input: Option<Value>) {
        let mut live = self.live;
        if *live.peek() == input {
            if let (Some(doc), Some(input)) = (self.doc, input.as_ref()) {
                // The title alone may have changed.
                let title = self.title.peek().clone();
                if doc.peek().map(|d| d.title != title).unwrap_or(false) {
                    doc.set(RunDraft { title, input: input.clone() });
                }
            }
            return;
        }
        live.set(input.clone());
        if let (Some(doc), Some(input)) = (self.doc, input) {
            let title = self.title.peek().clone();
            doc.set(RunDraft { title, input });
        }
    }

    /// Send now (the input page lost focus).
    pub fn commit(&self) {
        if let Some(doc) = self.doc {
            doc.flush();
        }
    }

    /// Whether the stored result can be trusted (stale, needs upgrade,
    /// issued) and the action that fixes it. Put it in the page's notices.
    pub fn calc_status(&self) -> Element {
        rsx! { super::calc_status::CalcStatus { save: self.clone() } }
    }

    /// Status chip and Save button for the header.
    pub fn status_bar(&self) -> Element {
        match self.doc {
            Some(doc) => doc.status_bar(),
            None => rsx! {},
        }
    }

    fn project_id(&self) -> Option<NodeRef> {
        let raw = match self.scope {
            Some(id) => id(),
            None => (self.picked)(),
        };
        raw.parse().ok()
    }

    pub fn new_page(&self) {
        if ses_criteria::is_criteria_sheet(self.calculator) {
            let id = if self.calculator == ses_criteria::ID {
                ses_criteria::SITE_ID
            } else {
                self.calculator
            };
            navigator().push(calculator_path(self.scope, id));
            return;
        }
        let Some(project) = self.project_id() else {
            self.action.fail("Choose the project this page belongs to.");
            return;
        };
        let api = self.api.clone();
        let action = self.action;
        let nav = navigator();
        let scope = self.scope;
        let calculator = self.calculator;
        let tree_tick = self.tree_tick;
        action.run(async move {
            let body = NewRun {
                calculator: calculator.to_string(),
                title: String::new(),
                input: None,
            };
            let run = client::create_run(&api, project, &body).await?;
            bump_analysis_tree(tree_tick);
            nav.push(run_path(scope, &run.id.to_string()));
            Ok(())
        });
    }

    pub fn duplicate(&self, input: Value) {
        let Some(project) = self.project_id() else {
            self.action.fail("Choose the project this page belongs to.");
            return;
        };
        let api = self.api.clone();
        let action = self.action;
        let nav = navigator();
        let scope = self.scope;
        let calculator = self.calculator;
        let title = {
            let t = (self.title)();
            if t.trim().is_empty() {
                "Copy".into()
            } else {
                format!("Copy of {t}")
            }
        };
        let tree_tick = self.tree_tick;
        action.run(async move {
            let body = NewRun {
                calculator: calculator.to_string(),
                title,
                input: Some(input),
            };
            let run = client::create_run(&api, project, &body).await?;
            bump_analysis_tree(tree_tick);
            nav.push(run_path(scope, &run.id.to_string()));
            Ok(())
        });
    }

    pub fn delete_page(&self) {
        let Some(id) = (self.run_id)() else {
            self.action.fail("This page has not been saved yet.");
            return;
        };
        let api = self.api.clone();
        let action = self.action;
        let nav = navigator();
        let scope = self.scope;
        let tree_tick = self.tree_tick;
        action.run(async move {
            client::delete_run(&api, &id).await?;
            bump_analysis_tree(tree_tick);
            nav.push(engineering_path(scope));
            Ok(())
        });
    }

    pub fn action(&self) -> Action {
        self.action
    }

    pub fn needs_project(&self) -> bool {
        self.scope.is_none() && (self.run_id)().is_none()
    }

    /// Put a history revision back. It is saved like any other edit.
    pub fn restore_from_history(&self, title: String, input: Value) {
        let mut title_sig = self.title;
        let mut live = self.live;
        title_sig.set(title.clone());
        live.set(Some(input.clone()));
        if let Some(doc) = self.doc {
            doc.set(RunDraft { title, input });
        }
    }
}

/// Wire auto-save for a calculator page. Seeds title and run id from `seed`.
pub fn use_page_save(
    calculator: &'static str,
    default_title: &str,
    seed: Option<&RunDto>,
) -> PageSave {
    let api = use_api();
    let action = use_action();
    let scope = use_project_scope();
    let tree_tick = try_use_context::<AnalysisTreeTick>().map(|t| t.0);
    let mut title = use_signal(|| default_title.to_string());
    let mut run_id = use_signal(|| None::<String>);
    let picked = use_signal(String::new);
    let mut live = use_signal(|| None::<Value>);
    let mut seeded_key = use_signal(|| None::<Option<String>>);

    let seed_id = seed.map(|r| r.id.to_string());
    if *seeded_key.peek() != Some(seed_id.clone()) {
        if let Some(run) = seed {
            title.set(run.title.clone());
            run_id.set(seed_id.clone());
            live.set(Some(run.input.clone()));
        } else {
            title.set(default_title.to_string());
            run_id.set(None);
            live.set(None);
        }
        seeded_key.set(Some(seed_id.clone()));
    }

    let doc = use_doc(
        seed_id.as_ref().map(suite_analysis::keys::run),
        {
            let id = seed_id.clone().unwrap_or_default();
            move || run_spec(id)
        },
    );

    // Refresh the engineering tree after each save (the title may have changed).
    let mut last_state = use_signal(|| None::<SaveState>);
    use_effect(use_reactive!(|doc| {
        let Some(doc) = doc else { return };
        let now = doc.status();
        let was = last_state.peek().clone();
        if now == SaveState::Saved && was == Some(SaveState::Saving) {
            bump_analysis_tree(tree_tick);
        }
        last_state.set(Some(now));
    }));

    PageSave {
        title,
        run_id,
        picked,
        live,
        doc,
        calculator,
        api,
        action,
        scope,
        tree_tick,
    }
}
