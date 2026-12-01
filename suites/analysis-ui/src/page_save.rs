//! Track live sheet inputs and save when a changed field loses focus.

use dioxus::prelude::*;
use serde_json::Value;
use ses_ports::client::ApiClient;
use ses_ports::NodeRef;
use ses_ui::{Action, use_action, use_api, use_project_scope};
use suite_analysis::client;
use suite_analysis::dto::{NewRun, RunDto, SaveRun};

use super::tree::{bump_analysis_tree, AnalysisTreeTick};
use super::{calculator_path, engineering_path, run_path};

/// Auto-save state for one analysis page.
#[derive(Clone)]
pub struct PageSave {
    pub title: Signal<String>,
    pub status: Signal<String>,
    pub run_id: Signal<Option<String>>,
    /// Project picker when the workbench is outside a project.
    pub picked: Signal<String>,
    last_saved: Signal<Option<(String, Value)>>,
    /// Latest inputs from the form (updated by [`PageSave::track`]).
    live: Signal<Option<Value>>,
    /// Snapshot taken when a field gained focus.
    focus_at: Signal<Option<(String, Value)>>,
    save_gen: Signal<u64>,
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
            && (self.status)() == (other.status)()
            && (self.picked)() == (other.picked)()
    }
}

impl PageSave {
    /// Keep the live input snapshot current. Call from a `use_effect`.
    pub fn track(&self, input: Option<Value>) {
        let mut live = self.live;
        live.set(input);
    }

    fn snapshot(&self) -> Option<(String, Value)> {
        let input = (self.live)()?;
        Some(((self.title)(), input))
    }

    fn on_focus_in(&self) {
        if let Some(snap) = self.snapshot() {
            let mut focus_at = self.focus_at;
            focus_at.set(Some(snap));
        }
    }

    fn on_focus_out(&self) {
        let Some(before) = (self.focus_at)() else {
            return;
        };
        let Some(after) = self.snapshot() else {
            return;
        };
        if before == after {
            return;
        }
        self.save_now(after);
    }

    /// Write immediately (focus-out, seismic lookup, add/remove surface, …).
    pub fn save_now(&self, snapshot: (String, Value)) {
        let mut last_saved = self.last_saved;
        let mut save_gen = self.save_gen;
        let mut status = self.status;

        if last_saved.read().as_ref() == Some(&snapshot) {
            return;
        }
        let Some(id) = (self.run_id)() else {
            return;
        };

        let ticket = {
            let g = save_gen() + 1;
            save_gen.set(g);
            g
        };
        status.set("Saving…".into());

        let api = self.api.clone();
        let action = self.action;
        let tree_tick = self.tree_tick;
        spawn(async move {
            if *save_gen.peek() != ticket {
                return;
            }
            let body = SaveRun {
                title: snapshot.0.clone(),
                input: snapshot.1.clone(),
            };
            match client::update_run(&api, &id, &body).await {
                Ok(_) => {
                    if *save_gen.peek() != ticket {
                        return;
                    }
                    last_saved.set(Some(snapshot));
                    status.set("Saved".into());
                    bump_analysis_tree(tree_tick);
                    action.clear();
                }
                Err(e) => {
                    status.set("Save failed".into());
                    action.fail(e.to_string());
                }
            }
        });
    }

    fn project_id(&self) -> Option<NodeRef> {
        let raw = match self.scope {
            Some(id) => id(),
            None => (self.picked)(),
        };
        raw.parse().ok()
    }

    pub fn new_page(&self) {
        if self.calculator == ses_criteria::ID {
            navigator().push(calculator_path(self.scope, self.calculator));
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
        let mut status = self.status;
        let tree_tick = self.tree_tick;
        status.set("Saving…".into());
        action.run(async move {
            let body = NewRun {
                calculator: calculator.to_string(),
                title: String::new(),
                input: None,
            };
            let run = client::create_run(&api, project, &body).await?;
            status.set("Saved".into());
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
        let mut status = self.status;
        let tree_tick = self.tree_tick;
        status.set("Saving…".into());
        action.run(async move {
            let body = NewRun {
                calculator: calculator.to_string(),
                title,
                input: Some(input),
            };
            let run = client::create_run(&api, project, &body).await?;
            status.set("Saved".into());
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
        let mut status = self.status;
        let tree_tick = self.tree_tick;
        action.run(async move {
            client::delete_run(&api, &id).await?;
            status.set(String::new());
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

    /// Apply a history revision into the live form without writing.
    pub fn restore_from_history(&self, title: String, input: Value) {
        let mut title_sig = self.title;
        let mut live = self.live;
        let mut last_saved = self.last_saved;
        let mut focus_at = self.focus_at;
        let mut status = self.status;
        title_sig.set(title.clone());
        live.set(Some(input.clone()));
        last_saved.set(Some((title, input)));
        focus_at.set(None);
        status.set("Restored".into());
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
    let mut status = use_signal(String::new);
    let mut run_id = use_signal(|| None::<String>);
    let picked = use_signal(String::new);
    let mut last_saved = use_signal(|| None::<(String, Value)>);
    let mut live = use_signal(|| None::<Value>);
    let mut focus_at = use_signal(|| None::<(String, Value)>);
    let save_gen = use_signal(|| 0u64);
    let mut seeded_key = use_signal(|| None::<Option<String>>);

    let seed_id = seed.map(|r| r.id.to_string());
    if *seeded_key.peek() != Some(seed_id.clone()) {
        if let Some(run) = seed {
            title.set(run.title.clone());
            run_id.set(seed_id.clone());
            last_saved.set(Some((run.title.clone(), run.input.clone())));
            live.set(Some(run.input.clone()));
            status.set("Saved".into());
        } else {
            title.set(default_title.to_string());
            run_id.set(None);
            last_saved.set(None);
            live.set(None);
            status.set(String::new());
        }
        focus_at.set(None);
        seeded_key.set(Some(seed_id));
    }

    PageSave {
        title,
        status,
        run_id,
        picked,
        last_saved,
        live,
        focus_at,
        save_gen,
        calculator,
        api,
        action,
        scope,
        tree_tick,
    }
}

/// Wraps a sheet so focus-in / focus-out on any field can auto-save.
#[component]
pub fn AutoSaveShell(save: PageSave, children: Element) -> Element {
    let save_in = save.clone();
    let save_out = save.clone();
    rsx! {
        div {
            class: "auto-save-shell",
            style: "display:contents",
            onfocusin: move |_| save_in.on_focus_in(),
            onfocusout: move |_| save_out.on_focus_out(),
            {children}
        }
    }
}
