//! A calculator page's saved run, kept in the shared document store.
//!
//! The workbench keeps its own input signals and calls [`PageSave::track`]
//! from an effect. Every change goes into the run's [`ses_ui::Doc`], which
//! saves on its own after a quiet moment, at once on page focus-out
//! ([`PageSave::commit`]), and keeps going when you leave the page.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use ses_calc::exprs::ProjectValue;
use ses_calc_ui::{ExprStore, FromProject};
use serde_json::Value;
use ses_ports::NodeRef;
use ses_ports::client::ApiClient;
use ses_ui::{
    Action, Doc, DocSpec, SaveState, Stored, use_action, use_api, use_doc, use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::{CriteriaValueDto, NewRun, RunDto, SaveRun};

use super::tree::{AnalysisTreeTick, bump_analysis_tree};
use super::{calculator_path, engineering_path, run_path};

/// What a saved run stores from the page: its title, inputs, and the
/// expressions typed into its number inputs (by path). The server works
/// the expressions in and computes the result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunDraft {
    pub title: String,
    pub input: Value,
    #[serde(default)]
    pub exprs: BTreeMap<String, String>,
}

impl From<RunDto> for RunDraft {
    fn from(r: RunDto) -> Self {
        Self {
            title: r.title,
            input: r.input,
            exprs: r.exprs,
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
                Ok(Stored {
                    doc: run.into(),
                    revision,
                })
            }
        },
        move |api, draft: RunDraft, rev| {
            let id = id.clone();
            async move {
                let body = SaveRun {
                    title: draft.title,
                    input: draft.input,
                    exprs: draft.exprs,
                };
                // Refused (409) if someone else saved the run first; the
                // store then reloads and merges.
                let run = client::update_run_at(&api, &id, rev, &body).await?;
                let revision = run.revision;
                Ok(Stored {
                    doc: run.into(),
                    revision,
                })
            }
        },
    )
}

/// The project's values: read, never saved from here.
fn values_spec(project: String) -> DocSpec<Vec<CriteriaValueDto>> {
    DocSpec::new(
        move |api| {
            let project = project.clone();
            async move {
                let doc: Vec<CriteriaValueDto> = api.get(&client::project_criteria_values(project)).await?;
                Ok(Stored { doc, revision: 0 })
            }
        },
        |_, doc, revision| async move { Ok(Stored { doc, revision }) },
    )
}

/// The values of a project a sheet may name: all but its own (`own`).
fn from_project(list: &[CriteriaValueDto], own: Option<&str>) -> Vec<FromProject> {
    list.iter()
        .filter_map(|v| {
            let sheet = v.calc.map(|c| c.to_string());
            if sheet.is_some() && sheet.as_deref() == own {
                return None;
            }
            let source = match (&sheet, v.calc_title.trim()) {
                (None, _) => "Design criteria".to_string(),
                (Some(_), "") => "Untitled sheet".to_string(),
                (Some(_), t) => t.to_string(),
            };
            Some(FromProject {
                value: ProjectValue { key: v.key.clone(), label: v.label.clone(), value: v.value, unit: v.unit.clone(), typed: v.concept.is_some() },
                group: v.group.clone(),
                source,
                sheet,
            })
        })
        .collect()
}

/// The page's inputs are the member's own, even where they match the example
/// (ADR 0166). Read by the page's result document.
#[derive(Clone, Copy)]
pub struct OwnValues(pub Signal<bool>);

/// Save state for one analysis page.
#[derive(Clone)]
pub struct PageSave {
    pub title: Signal<String>,
    pub run_id: Signal<Option<String>>,
    /// Project picker when the workbench is outside a project.
    pub picked: Signal<String>,
    /// Last snapshot handed to [`PageSave::track`] (or taken from the
    /// document by [`PageSave::use_follow`]).
    live: Signal<Option<Value>>,
    /// Inputs that read a project value (calc links): JSON pointer and why
    /// they cannot be typed on this page. Filled by the calc status strip.
    pub linked: Signal<Vec<(String, String)>>,
    /// Linked inputs and the address of their "used by" graph tree (the
    /// project value they read, and every other sheet reading it).
    pub uses: Signal<Vec<(String, String)>>,
    /// The page's expressions and the ones that cannot be worked. While
    /// any is invalid nothing is saved and the results give way to a
    /// banner naming them (aj, 2026-12-21).
    pub exprs: ExprStore,
    /// The run waits on an upgrade: the page shows its inputs as today's
    /// method reads them, and nothing typed is saved until it is accepted.
    pub paused: Signal<bool>,
    own: Signal<bool>,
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
        if (self.paused)() {
            return;
        }
        let mut live = self.live;
        if *live.peek() == input {
            if let (Some(doc), Some(input)) = (self.doc, input.as_ref()) {
                // The title or an expression alone may have changed.
                let title = self.title.peek().clone();
                let exprs = self.exprs.exprs.peek().clone();
                if doc.peek().map(|d| d.title != title || d.exprs != exprs).unwrap_or(false)
                    && self.exprs.problems.peek().is_empty()
                {
                    doc.set(RunDraft {
                        title,
                        input: input.clone(),
                        exprs,
                    });
                }
            }
            return;
        }
        live.set(input.clone());
        // An expression that cannot be worked stops the sheet: nothing is
        // saved until it is fixed.
        if !self.exprs.problems.peek().is_empty() {
            return;
        }
        if let (Some(doc), Some(input)) = (self.doc, input) {
            let title = self.title.peek().clone();
            let exprs = self.exprs.exprs.peek().clone();
            doc.set(RunDraft { title, input, exprs });
        }
    }

    /// Keep the page's own input copy in step with the saved document.
    ///
    /// A workbench edits its own `inp` signal and hands it over with
    /// [`PageSave::track`]. The document can also move without the page:
    /// the server copies linked project values in on save, someone else
    /// saves, a command (link, upgrade) answers new inputs, or the page was
    /// opened from a copy fetched before the last edit reached the server.
    /// Without this the page would keep showing (and later send back) its
    /// old copy: the "value snaps back" bug. Call once, unconditionally, right
    /// after the `track` effect.
    ///
    /// When the document's input differs from what the page last handed over,
    /// it is folded in with a three-way merge (base = what we last handed
    /// over, mine = the page now, theirs = the document), so a keystroke that
    /// has not been handed over yet is kept.
    ///
    /// It also hands the last edit over when the page closes. Edits reach the
    /// document from an effect (`track`), and effects run after the next
    /// render; leave the page straight after typing and the page is gone
    /// before that render, so the last keystroke was never saved. `to_input`
    /// turns the page's copy into the saved input (`None` while incomplete).
    pub fn use_follow<T>(
        &self,
        mut inp: Signal<T>,
        generation: Signal<u64>,
        to_input: impl Fn(&T) -> Option<Value> + 'static,
    ) where
        T: Clone + PartialEq + Serialize + serde::de::DeserializeOwned + 'static,
    {
        let doc = self.doc;
        let mut live = self.live;
        let paused = self.paused;
        {
            let doc = doc;
            use_drop(move || {
                if paused.try_peek().is_ok_and(|p| *p) {
                    return;
                }
                let Some(doc) = doc else { return };
                let Ok(now) = inp.try_peek() else { return };
                let Some(input) = to_input(&now) else { return };
                drop(now);
                // Compare as the page would write it, so a stored copy that
                // only differs in spelling (a missing default) is not a change.
                let Some(d) = doc.peek() else { return };
                let stored = serde_json::from_value::<T>(d.input.clone())
                    .ok()
                    .and_then(|t| to_input(&t));
                if stored.as_ref() != Some(&input) {
                    doc.set(RunDraft {
                        title: d.title,
                        input,
                        exprs: d.exprs,
                    });
                }
                // Send now rather than after the quiet time: the page is gone.
                doc.flush();
            });
        }
        let mut exprs = self.exprs.exprs;
        let mut seen = use_signal(|| exprs.peek().clone());
        use_effect(use_reactive!(|doc| {
            let Some(doc) = doc else { return };
            let Some(draft) = doc.get() else { return };
            // Expressions follow the document too (another save, a restore),
            // but only when the document's own moved: a number typed just
            // before Enter also lands here, and must not put the old
            // expression back over the one Enter handed in.
            if *seen.peek() != draft.exprs {
                seen.set(draft.exprs.clone());
                if *exprs.peek() != draft.exprs {
                    exprs.set(draft.exprs.clone());
                }
            }
            let Some(theirs) = normalize::<T>(&draft.input) else {
                return;
            };
            let base = live.peek().as_ref().and_then(normalize::<T>);
            if base.as_ref() == Some(&theirs) {
                return;
            }
            let Ok(mine) = serde_json::to_value(&*inp.peek()) else {
                return;
            };
            let merged = match base {
                Some(base) => ses_ui::rebase(&base, &mine, &theirs),
                None => theirs.clone(),
            };
            live.set(Some(theirs));
            if let Ok(next) = serde_json::from_value::<T>(merged) {
                if *inp.peek() != next {
                    inp.set(next);
                    ses_ui::bump_generation(generation);
                }
            }
        }));
    }

    /// The linked inputs as [`ses_calc_ui::CalcForm`] wants them.
    pub fn locked(&self) -> Vec<(String, String)> {
        (self.linked)()
    }

    /// Linked inputs and where their graph tree is read, for
    /// [`ses_calc_ui::CalcForm`]'s `uses` (ADR 0062).
    pub fn uses(&self) -> Vec<(String, String)> {
        (self.uses)()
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

    /// Whether the page still holds the example it opened with (ADR 0166).
    pub fn is_example(&self) -> bool {
        !(self.own)()
            && self.exprs.exprs.read().is_empty()
            && self
                .doc
                .and_then(|d| d.get())
                .map(|d| d.input)
                // Still loading: the inputs the page opened with.
                .or_else(|| (self.live)())
                .is_some_and(|i| super::report::is_example(self.calculator, &i))
    }

    /// The example values are this member's own: the mark goes away.
    pub fn use_values(&self) {
        let (Some(doc), Some(id)) = (self.doc, (self.run_id)()) else { return };
        let mut own = self.own;
        doc.command(move |api, _rev| {
            let id = id.clone();
            async move {
                let n = ses_calc_store::client::use_values(&api, &id).await?;
                own.set(true);
                let revision = n.revision;
                Ok(Stored { doc: RunDto::from(n).into(), revision })
            }
        });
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
                ..NewRun::default()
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
        // The copy follows what this sheet follows.
        let exprs = self.exprs.exprs.peek().clone();
        let copy_of = (self.run_id)().and_then(|id| id.parse::<NodeRef>().ok());
        action.run(async move {
            let body = NewRun {
                calculator: calculator.to_string(),
                title,
                input: Some(input),
                exprs,
                copy_of,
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
            let exprs = doc.peek().map(|d| d.exprs).unwrap_or_default();
            doc.set(RunDraft { title, input, exprs });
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
    let mut own = use_context_provider(|| OwnValues(Signal::new(false))).0;
    let mut run_id = use_signal(|| None::<String>);
    let picked = use_signal(String::new);
    let mut live = use_signal(|| None::<Value>);
    let linked = use_signal(Vec::<(String, String)>::new);
    let uses = use_signal(Vec::<(String, String)>::new);
    let mut paused = use_signal(|| seed.is_some_and(|r| r.needs_upgrade));
    let mut seeded_key = use_signal(|| None::<Option<String>>);
    let mut exprs = ses_calc_ui::use_expr_store();
    // An entry that cannot be read stops the sheet (see `ResultsPage`). It
    // never reached the input, so the other inputs are still saved.
    ses_ui::use_unread_inputs();

    let seed_id = seed.map(|r| r.id.to_string());
    if *seeded_key.peek() != Some(seed_id.clone()) {
        if let Some(run) = seed {
            title.set(run.title.clone());
            run_id.set(seed_id.clone());
            paused.set(run.needs_upgrade);
            own.set(run.own);
            live.set(Some(run.input.clone()));
            exprs.exprs.set(run.exprs.clone());
        } else {
            title.set(default_title.to_string());
            run_id.set(None);
            paused.set(false);
            own.set(false);
            live.set(None);
            exprs.exprs.set(BTreeMap::new());
        }
        exprs.problems.set(Vec::new());
        exprs.loading.set(seed.is_some());
        seeded_key.set(Some(seed_id.clone()));
    }

    let doc = use_doc(seed_id.as_ref().map(suite_analysis::keys::run), {
        let id = seed_id.clone().unwrap_or_default();
        move || run_spec(id)
    });

    // The project's values are names on every sheet: the design criteria's
    // numbers and the other sheets' results (ADR 0163). The change feed
    // brings a value that moves while the page is open.
    let project = seed.map(|r| r.project.to_string());
    let values = use_doc(project.as_ref().map(ses_calc_store::keys::values), {
        let id = project.clone().unwrap_or_default();
        move || values_spec(id)
    });
    use_effect(use_reactive!(|values| {
        // Until they are read, an expression that names one waits.
        let Some(list) = values.and_then(|d| d.get()) else { return };
        let own = run_id();
        exprs.set_project(from_project(&list, own.as_deref()));
    }));

    // An expression typed (or fixed) may not move any number: hand the
    // expressions over on their own.
    use_effect(use_reactive!(|doc| {
        let Some(doc) = doc else { return };
        let now = (exprs.exprs)();
        let bad = !(exprs.problems)().is_empty();
        let Some(d) = doc.peek() else { return };
        if bad || paused() || d.exprs == now {
            return;
        }
        let input = live.peek().clone().unwrap_or(d.input.clone());
        doc.set(RunDraft { title: d.title, input, exprs: now });
    }));

    // Typing over a limit, spacing or dead load the project started the
    // sheet with makes its values the job's, as the server will say too.
    let opened = seed.map(|r| r.input.clone());
    use_effect(use_reactive!(|opened| {
        let (Some(was), Some(now)) = (opened, live()) else { return };
        if !*own.peek() && super::report::start_changed(calculator, &was, &now) {
            own.set(true);
        }
    }));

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
        linked,
        uses,
        exprs,
        paused,
        own,
        doc,
        calculator,
        api,
        action,
        scope,
        tree_tick,
    }
}

/// `value` read as `T` and written back, so two inputs compare equal when
/// they mean the same thing (a missing field that has a default, `2` vs `2.0`).
fn normalize<T>(value: &Value) -> Option<Value>
where
    T: Serialize + serde::de::DeserializeOwned,
{
    let typed: T = serde_json::from_value(value.clone()).ok()?;
    serde_json::to_value(typed).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Wall {
        height: f64,
        fc: f64,
        #[serde(default)]
        cover: f64,
    }

    #[test]
    fn a_server_side_value_is_taken_and_an_unsent_keystroke_kept() {
        // Handed over: fc 3500. Server stored the linked 2500. Meanwhile the
        // person typed a new height that is not handed over yet.
        let base = normalize::<Wall>(&json!({"height": 10.0, "fc": 3500.0})).unwrap();
        let theirs = normalize::<Wall>(&json!({"height": 10.0, "fc": 2500.0})).unwrap();
        let mine = serde_json::to_value(Wall {
            height: 12.0,
            fc: 3500.0,
            cover: 0.0,
        })
        .unwrap();
        let merged: Wall = serde_json::from_value(ses_ui::rebase(&base, &mine, &theirs)).unwrap();
        assert_eq!(
            merged,
            Wall {
                height: 12.0,
                fc: 2500.0,
                cover: 0.0
            }
        );
    }

    #[test]
    fn a_missing_defaulted_field_is_not_a_change() {
        assert_eq!(
            normalize::<Wall>(&json!({"height": 10, "fc": 2500})),
            normalize::<Wall>(&json!({"height": 10.0, "fc": 2500.0, "cover": 0.0})),
        );
    }
}
