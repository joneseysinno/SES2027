//! Create a page as soon as a calculator opens, then debounce in-place saves.

use dioxus::prelude::*;
use serde_json::Value;
use ses_ports::client::ApiClient;
use ses_ports::NodeRef;
use ses_ui::{Action, use_action, use_api, use_project_scope};
use suite_analysis::client;
use suite_analysis::dto::{NewRun, RunDto, SaveRun};

use super::{calculator_path, engineering_path, run_path};

const DEBOUNCE_MS: u64 = 1200;

/// Auto-save state for one analysis page.
#[derive(Clone)]
pub struct PageSave {
    pub title: Signal<String>,
    pub status: Signal<String>,
    pub run_id: Signal<Option<String>>,
    /// Project picker when the workbench is outside a project.
    pub picked: Signal<String>,
    last_saved: Signal<Option<(String, Value)>>,
    save_gen: Signal<u64>,
    ready: Signal<bool>,
    creating: Signal<bool>,
    calculator: &'static str,
    api: ApiClient,
    action: Action,
    scope: Option<ReadSignal<String>>,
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
    /// Call from a `use_effect` that reads the live inputs (and `title`).
    /// `input` is `None` when the form is not ready to save.
    pub fn sync(&self, input: Option<Value>) {
        let mut last_saved = self.last_saved;
        let mut ready = self.ready;
        let mut save_gen = self.save_gen;
        let mut status = self.status;
        let title = (self.title)();

        if !ready() {
            if let Some(ref v) = input {
                last_saved.set(Some((title.clone(), v.clone())));
            }
            ready.set(true);
            self.maybe_create(input);
            return;
        }

        let Some(input) = input else {
            return;
        };

        if (self.run_id)().is_none() {
            self.maybe_create(Some(input));
            return;
        }

        let snapshot = (title.clone(), input);
        if last_saved.read().as_ref() == Some(&snapshot) {
            return;
        }

        let ticket = {
            let g = save_gen() + 1;
            save_gen.set(g);
            g
        };
        status.set("Unsaved changes…".into());

        let api = self.api.clone();
        let action = self.action;
        let run_id = self.run_id;
        spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(DEBOUNCE_MS)).await;
            if *save_gen.peek() != ticket {
                return;
            }
            let Some(id) = run_id.peek().clone() else {
                return;
            };
            if last_saved.peek().as_ref() == Some(&snapshot) {
                return;
            }
            let body = SaveRun {
                title: snapshot.0.clone(),
                input: snapshot.1.clone(),
            };
            status.set("Saving…".into());
            match client::update_run(&api, &id, &body).await {
                Ok(_) => {
                    if *save_gen.peek() != ticket {
                        return;
                    }
                    last_saved.set(Some(snapshot));
                    status.set("Saved".into());
                    action.clear();
                }
                Err(e) => {
                    status.set("Save failed".into());
                    action.fail(e.to_string());
                }
            }
        });
    }

    fn maybe_create(&self, input: Option<Value>) {
        let mut creating = self.creating;
        let mut status = self.status;
        let mut last_saved = self.last_saved;
        let mut run_id = self.run_id;

        if run_id().is_some() || creating() {
            return;
        }
        let Some(input) = input else {
            return;
        };
        let Some(project) = self.project_id() else {
            return;
        };
        creating.set(true);
        status.set("Saving…".into());

        let api = self.api.clone();
        let action = self.action;
        let nav = navigator();
        let scope = self.scope;
        let calculator = self.calculator;
        let title = (self.title)();
        spawn(async move {
            let body = NewRun {
                calculator: calculator.to_string(),
                title: title.clone(),
                input: input.clone(),
            };
            match client::create_run(&api, project, &body).await {
                Ok(run) => {
                    last_saved.set(Some((
                        if run.title.is_empty() {
                            title
                        } else {
                            run.title.clone()
                        },
                        input,
                    )));
                    run_id.set(Some(run.id.to_string()));
                    status.set("Saved".into());
                    creating.set(false);
                    action.clear();
                    nav.push(run_path(scope, &run.id.to_string()));
                }
                Err(e) => {
                    creating.set(false);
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
        let nav = navigator();
        nav.push(calculator_path(self.scope, self.calculator));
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
        status.set("Saving…".into());
        action.run(async move {
            let body = NewRun {
                calculator: calculator.to_string(),
                title,
                input,
            };
            let run = client::create_run(&api, project, &body).await?;
            status.set("Saved".into());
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
        action.run(async move {
            client::delete_run(&api, &id).await?;
            status.set(String::new());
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
    let mut title = use_signal(|| default_title.to_string());
    let mut status = use_signal(String::new);
    let mut run_id = use_signal(|| None::<String>);
    let picked = use_signal(String::new);
    let mut last_saved = use_signal(|| None::<(String, Value)>);
    let save_gen = use_signal(|| 0u64);
    let mut ready = use_signal(|| false);
    let mut creating = use_signal(|| false);
    // None = calculator route; Some(id) = seeded from that run.
    let mut seeded_key = use_signal(|| None::<Option<String>>);

    let seed_id = seed.map(|r| r.id.to_string());
    if *seeded_key.peek() != Some(seed_id.clone()) {
        if let Some(run) = seed {
            title.set(run.title.clone());
            run_id.set(seed_id.clone());
            last_saved.set(Some((run.title.clone(), run.input.clone())));
            status.set("Saved".into());
        } else {
            title.set(default_title.to_string());
            run_id.set(None);
            last_saved.set(None);
            status.set(String::new());
        }
        ready.set(false);
        creating.set(false);
        seeded_key.set(Some(seed_id));
    }

    PageSave {
        title,
        status,
        run_id,
        picked,
        last_saved,
        save_gen,
        ready,
        creating,
        calculator,
        api,
        action,
        scope,
    }
}
