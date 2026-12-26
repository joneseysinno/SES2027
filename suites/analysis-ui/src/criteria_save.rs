//! Project design criteria as a shared, auto-saving document.
//!
//! Every criteria page (Site, Seismic, Snow, Wind, Building loads) and every
//! calculator that reads criteria opens the same [`ses_ui::Doc`] for the
//! project, so they share one copy: an edit on Site shows on the retaining
//! wall at once, and moving between pages never cancels a save. Saving,
//! retries and conflicts are handled by `ses_ui::doc`; the server keeps the
//! rules (who may edit, what is valid, revision check).

use dioxus::prelude::*;
use ses_criteria::DesignCriteria;
use ses_ui::{Doc, DocSpec, Stored, use_doc, use_project_scope};
use suite_analysis::client;
use suite_analysis::dto::SaveCriteria;

/// The store key for a project's criteria.
pub fn criteria_key(project: &str) -> String {
    suite_analysis::keys::criteria(project)
}

/// How criteria load and save. The revision lives inside the document too,
/// so the spec stamps it.
pub fn criteria_spec(project: String) -> DocSpec<DesignCriteria> {
    let load_project = project.clone();
    DocSpec::new(
        move |api| {
            let project = load_project.clone();
            async move {
                let dto = client::get_criteria(&api, project).await?;
                let revision = dto.criteria.revision as u64;
                Ok(Stored {
                    doc: dto.criteria,
                    revision,
                })
            }
        },
        move |api, mut criteria, revision| {
            let project = project.clone();
            async move {
                criteria.revision = revision as u32;
                let body = SaveCriteria {
                    expected_revision: revision as u32,
                    criteria,
                };
                let dto = client::save_criteria(&api, project, &body).await?;
                let revision = dto.criteria.revision as u64;
                Ok(Stored {
                    doc: dto.criteria,
                    revision,
                })
            }
        },
    )
    .with_stamp(|c, rev| c.revision = rev as u32)
}

/// Open a project's criteria from the shared store (`None` until a project is known).
pub fn use_criteria_doc(project: Option<String>) -> Option<Doc<DesignCriteria>> {
    let key = project.as_deref().filter(|p| !p.is_empty()).map(criteria_key);
    let project = project.unwrap_or_default();
    use_doc(key, move || criteria_spec(project))
}

/// The ASCE 7 edition key (`asce-7-22`) the open project's design criteria
/// adopt, for a calculator's live preview; the server sets the same from
/// the linked criteria when it saves. Outside a project: the SES default.
pub fn use_project_asce7() -> Memo<String> {
    let scope = use_project_scope();
    let project = scope.map(|s| s()).unwrap_or_default();
    let doc = use_criteria_doc((!project.is_empty()).then_some(project));
    use_memo(move || {
        doc.as_ref()
            .and_then(|d| d.get())
            .map(|c| c.asce7_key())
            .unwrap_or_else(|| "asce-7-22".to_string())
    })
}

/// Puts the open project's wood on a sheet that follows it (ADR 0218), as
/// the server does when it runs the sheet. `with` answers the sheet with
/// that wood on it.
pub fn use_project_wood<I: Clone + PartialEq + 'static>(mut inp: Signal<I>, generation: Signal<u64>, with: fn(&I, &ses_wood::WoodStock) -> I) {
    let scope = use_project_scope();
    let project = scope.map(|s| s()).unwrap_or_default();
    let doc = use_criteria_doc((!project.is_empty()).then_some(project));
    let wood = use_memo(move || doc.as_ref().and_then(|d| d.get()).map(|c| c.materials.wood));
    use_effect(move || {
        let now = inp();
        let Some(next) = wood().map(|w| with(&now, &w)).filter(|n| *n != now) else { return };
        inp.set(next);
        ses_ui::bump_generation(generation);
    });
}

/// What a criteria page holds: the shared document plus the project picker
/// used outside a project.
#[derive(Clone, Copy, PartialEq)]
pub struct ProjectCriteriaSave {
    pub picked: Signal<String>,
    scope: Option<ReadSignal<String>>,
    doc: Option<Doc<DesignCriteria>>,
}

impl ProjectCriteriaSave {
    pub fn project_id(&self) -> String {
        match self.scope {
            Some(id) => id(),
            None => (self.picked)(),
        }
    }

    /// Where the number at `field` (a JSON pointer in the criteria) goes
    /// across the project, for an input's graph button (ADR 0062). `None`
    /// until a project is chosen.
    pub fn uses(&self, field: &str) -> Option<String> {
        self.used_by(field, &[], "")
    }

    /// [`Self::uses`] for a dropdown: each other option is tried.
    pub fn uses_choice(&self, field: &str, choices: &[ses_ui::Choice]) -> Option<String> {
        let ids: Vec<String> = choices.iter().map(|c| c.id.clone()).collect();
        self.used_by(field, &ids, "")
    }

    /// [`Self::uses_choice`] for a building criterion, whose pick is also a
    /// graph node calcs link to.
    pub fn uses_pick(&self, field: &str, criterion: &str, choices: &[ses_ui::Choice]) -> Option<String> {
        let ids: Vec<String> = choices.iter().map(|c| c.id.clone()).collect();
        self.used_by(field, &ids, criterion)
    }

    fn used_by(&self, field: &str, choices: &[String], pick: &str) -> Option<String> {
        let project = self.project_id();
        if project.is_empty() {
            return None;
        }
        Some(suite_analysis::client::criteria_used_by(project, field, choices, pick))
    }

    /// The live criteria (defaults until loaded). Subscribes the caller.
    pub fn criteria(&self) -> DesignCriteria {
        self.doc.and_then(|d| d.get()).unwrap_or_default()
    }

    /// True once the stored criteria have arrived.
    pub fn loaded(&self) -> bool {
        self.doc.map(|d| d.get().is_some()).unwrap_or(false)
    }

    /// Change the criteria; saving follows on its own.
    pub fn edit(&self, change: impl FnOnce(&mut DesignCriteria)) {
        if let Some(doc) = self.doc {
            doc.edit(change);
        }
    }

    /// Replace the criteria (a preset, a restored revision). Saved like any edit.
    pub fn set(&self, value: DesignCriteria) {
        if let Some(doc) = self.doc {
            doc.set(value);
        }
    }

    /// Send now (page focus-out, the Save button, after a lookup).
    pub fn save_now(&self) {
        if let Some(doc) = self.doc {
            doc.flush();
        }
    }

    /// Status chip and Save button for the page header.
    pub fn status_bar(&self) -> Element {
        match self.doc {
            Some(doc) => doc.status_bar(),
            None => rsx! { span { class: "save-status muted", "Choose a project" } },
        }
    }
}

/// Open the project's criteria for a criteria page.
pub fn use_project_criteria() -> ProjectCriteriaSave {
    // An entry that cannot be read stops the sheet (see `ResultsPage`).
    ses_ui::use_unread_inputs();
    let scope = use_project_scope();
    let picked = use_signal(String::new);
    let project = match scope {
        Some(id) => id(),
        None => picked(),
    };
    let doc = use_criteria_doc(Some(project));
    ProjectCriteriaSave { picked, scope, doc }
}
