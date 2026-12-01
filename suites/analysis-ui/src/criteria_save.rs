//! Load and save project design criteria.
//!
//! Auto-saves whenever the live model differs from the last successful write.
//! Sheets also expose an explicit Save button.

use dioxus::prelude::*;
use ses_criteria::DesignCriteria;
use ses_ports::client::ApiClient;
use ses_ports::NodeRef;
use ses_ui::{use_api, use_get_when, use_project_scope};
use suite_analysis::client;
use suite_analysis::dto::{CriteriaDto, SaveCriteria};

use super::tree::{bump_analysis_tree, bump_criteria, AnalysisTreeTick, CriteriaTick};

/// Live project criteria for every design-criteria sheet.
#[derive(Clone, Copy)]
pub struct ProjectCriteriaSave {
    pub criteria: Signal<DesignCriteria>,
    pub revision: Signal<u32>,
    pub status: Signal<String>,
    pub picked: Signal<String>,
    pub busy: Signal<bool>,
    last_saved: Signal<Option<DesignCriteria>>,
    seeded: Signal<Option<String>>,
    save_gen: Signal<u64>,
    debounce_gen: Signal<u64>,
    api: Signal<ApiClient>,
    scope: Option<ReadSignal<String>>,
    tree_tick: Option<Signal<u64>>,
    criteria_tick: Option<Signal<u64>>,
}

impl PartialEq for ProjectCriteriaSave {
    fn eq(&self, other: &Self) -> bool {
        (self.revision)() == (other.revision)()
            && (self.status)() == (other.status)()
            && (self.picked)() == (other.picked)()
            && (self.busy)() == (other.busy)()
    }
}

impl ProjectCriteriaSave {
    pub fn project_id(&self) -> String {
        match self.scope {
            Some(id) => id(),
            None => (self.picked)(),
        }
    }

    pub fn dirty(&self) -> bool {
        match (self.last_saved)() {
            Some(saved) => saved != (self.criteria)(),
            None => false,
        }
    }

    /// Apply a history revision into the live form without writing.
    pub fn restore(&self, mut next: DesignCriteria) {
        next.revision = (self.revision)();
        let mut criteria = self.criteria;
        let mut last_saved = self.last_saved;
        let mut status = self.status;
        criteria.set(next.clone());
        last_saved.set(Some(next));
        status.set("Restored".into());
    }

    /// Write the live criteria to the server if dirty.
    pub fn save_now(&self) {
        let project = self.project_id();
        let Ok(project_ref) = project.parse::<NodeRef>() else {
            let mut status = self.status;
            status.set("Choose a project before saving.".into());
            return;
        };

        let current = (self.criteria)();
        let mut last_saved = self.last_saved;
        if last_saved.read().as_ref() == Some(&current) {
            let mut status = self.status;
            if status().starts_with("Save failed") || status().is_empty() {
                status.set("Saved".into());
            }
            return;
        }

        let mut save_gen = self.save_gen;
        let mut status = self.status;
        let mut busy = self.busy;
        let ticket = {
            let g = save_gen() + 1;
            save_gen.set(g);
            g
        };
        busy.set(true);
        status.set("Saving…".into());

        let expected = (self.revision)();
        let mut body_criteria = current.clone();
        body_criteria.revision = expected;
        let body = SaveCriteria {
            expected_revision: expected,
            criteria: body_criteria,
        };

        let api = (self.api)().clone();
        let mut revision = self.revision;
        let mut seeded = self.seeded;
        let mut criteria = self.criteria;
        let tree_tick = self.tree_tick;
        let criteria_tick = self.criteria_tick;

        spawn(async move {
            let result = client::save_criteria(&api, project_ref, &body).await;
            if *save_gen.peek() != ticket {
                // A newer save is in flight; still adopt a higher revision if the
                // server accepted this write so the next attempt does not conflict.
                if let Ok(dto) = result {
                    let new_rev = dto.criteria.revision;
                    if new_rev > *revision.peek() {
                        revision.set(new_rev);
                        criteria.with_mut(|c| c.revision = new_rev);
                    }
                }
                return;
            }
            busy.set(false);
            match result {
                Ok(dto) => {
                    let new_rev = dto.criteria.revision;
                    revision.set(new_rev);
                    seeded.set(Some(project_ref.to_string()));

                    let mut saved = current;
                    saved.revision = new_rev;
                    last_saved.set(Some(saved));
                    criteria.with_mut(|c| c.revision = new_rev);

                    status.set("Saved".into());
                    bump_analysis_tree(tree_tick);
                    bump_criteria(criteria_tick);
                }
                Err(e) => {
                    status.set(format!("Save failed: {e}"));
                }
            }
        });
    }
}

/// Load project criteria and auto-save whenever the live model is dirty.
pub fn use_project_criteria() -> ProjectCriteriaSave {
    let api = use_api();
    let scope = use_project_scope();
    let tree_tick = try_use_context::<AnalysisTreeTick>().map(|t| t.0);
    let criteria_tick = try_use_context::<CriteriaTick>().map(|t| t.0);
    let picked = use_signal(String::new);
    let mut criteria = use_signal(DesignCriteria::default);
    let mut revision = use_signal(|| 0u32);
    let mut status = use_signal(String::new);
    let mut last_saved = use_signal(|| None::<DesignCriteria>);
    let mut seeded = use_signal(|| None::<String>);
    let save_gen = use_signal(|| 0u64);
    let debounce_gen = use_signal(|| 0u64);
    let busy = use_signal(|| false);
    let api_sig = use_signal(|| api.clone());

    let project_id = {
        let picked = picked;
        move || match scope {
            Some(id) => id(),
            None => picked(),
        }
    };

    let loaded = use_get_when::<CriteriaDto>(move || {
        let id = project_id();
        (!id.is_empty()).then(|| client::project_criteria(id))
    });

    // Seed once per project from the server.
    use_effect(move || {
        let id = project_id();
        if id.is_empty() {
            return;
        }
        if seeded() == Some(id.clone()) {
            return;
        }
        match &*loaded.read() {
            Some(Ok(Some(dto))) => {
                criteria.set(dto.criteria.clone());
                revision.set(dto.criteria.revision);
                last_saved.set(Some(dto.criteria.clone()));
                seeded.set(Some(id));
                status.set("Saved".into());
            }
            Some(Ok(None)) => {}
            Some(Err(e)) => {
                status.set(format!("Load failed: {e}"));
            }
            None => {}
        }
    });

    let save = ProjectCriteriaSave {
        criteria,
        revision,
        status,
        picked,
        busy,
        last_saved,
        seeded,
        save_gen,
        debounce_gen,
        api: api_sig,
        scope,
        tree_tick,
        criteria_tick,
    };

    // Auto-save whenever the live model diverges from last_saved.
    {
        let save = save;
        use_effect(move || {
            let _live = (save.criteria)();
            let _picked = (save.picked)();
            if (save.seeded)().is_none() {
                return;
            }
            if save.project_id().is_empty() {
                return;
            }
            if !save.dirty() {
                return;
            }

            let mut debounce_gen = save.debounce_gen;
            let ticket = {
                let g = debounce_gen() + 1;
                debounce_gen.set(g);
                g
            };
            let save = save;
            spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                if *save.debounce_gen.peek() != ticket {
                    return;
                }
                save.save_now();
            });
        });
    }

    save
}
