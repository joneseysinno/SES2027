//! The strip under a calc page's header that says whether its stored result
//! can still be trusted, and offers the one action that fixes it:
//!
//! * **Issued**: frozen. Admins may reopen.
//! * **Needs upgrade**: made by an older major version of the method.
//!   Preview what the current version gives, then accept (the old save goes
//!   to history).
//! * **Stale**: an input it read (the design criteria) changed after it was
//!   saved. Recompute with the current values.
//! * Otherwise engineers can **issue** it.
//!
//! The rules live on the server (`ses-calc-store`); this only shows them.
//! Every action goes through the page's `Doc` as a command, so it lands in
//! order with the page's own saves.

use dioxus::prelude::*;
use ses_calc::Governing;
use ses_calc_store::client as calc;
use ses_calc_store::dto::{CalcNodeDto, UpgradePreviewDto};
use ses_ui::{
    ApiClient, Banner, Doc, Stored, Tone, stamp, use_action, use_api, use_get_when, use_principal,
};
use suite_analysis::client;
use suite_analysis::dto::{HistoryEntryDto, RunDto, SaveRun};

use super::history::HistoryRestore;
use super::page_save::{PageSave, RunDraft};

const CSS: &str = r#"
.calc-status { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin: -6px 0 14px; font-size: 13px; color: var(--muted, #666); }
.calc-status .banner { margin: 0; flex: 1 1 320px; }
.calc-upgrade { margin: 0 0 14px; }
.calc-upgrade table { border-collapse: collapse; width: 100%; max-width: 560px; font-size: 13px; }
.calc-upgrade th, .calc-upgrade td { border-bottom: 1px solid var(--line, #ddd); padding: 4px 8px; text-align: left; }
.calc-upgrade td.r { text-align: right; font-variant-numeric: tabular-nums; }
.calc-upgrade td.bad { color: var(--bad); font-weight: 600; }
.calc-upgrade .row { display: flex; gap: 8px; margin-top: 10px; }
"#;

fn stored(run: RunDto) -> Stored<RunDraft> {
    let revision = run.revision;
    Stored {
        doc: run.into(),
        revision,
    }
}

fn node(n: CalcNodeDto) -> Stored<RunDraft> {
    stored(n.into())
}

#[component]
pub fn CalcStatus(save: PageSave) -> Element {
    let me = use_principal();
    let api = use_api();
    let action = use_action();
    let restore = try_use_context::<HistoryRestore>();
    let doc = save.doc;
    let run_id = save.run_id;
    let mut preview = use_signal(|| None::<UpgradePreviewDto>);

    // Refetch whenever the page's document moves (a save, a command, or
    // someone else's change arriving on the feed).
    let run = use_get_when::<RunDto>(move || {
        let id = run_id()?;
        let _ = doc.map(|d| d.revision());
        Some(client::run(id))
    });

    let Some(Ok(Some(r))) = run.read().clone() else {
        return rsx! {};
    };
    let Some(doc) = doc else {
        return rsx! {};
    };
    let id = r.id.to_string();
    let engineer = me.can_run_analysis();
    let from = r
        .method_version
        .map(|v| v.to_string())
        .unwrap_or_else(|| r.version.to_string());

    let strip = if let Some(at) = r.issued_at {
        let message = format!(
            "Issued {}. This calculation is frozen; duplicate it to change anything.",
            stamp(at)
        );
        rsx! {
            Banner { tone: Tone::Info, message }
            if me.is_admin() {
                button {
                    class: "btn small",
                    r#type: "button",
                    onclick: {
                        let id = id.clone();
                        move |_| set_issued(doc, id.clone(), false)
                    },
                    "Reopen"
                }
            }
        }
    } else if r.needs_upgrade {
        let message = format!(
            "Made with {} {from}. This version of SES calculates it differently, so edits are paused until you review the upgrade.",
            r.calculator_name
        );
        rsx! {
            Banner { tone: Tone::Warn, message }
            if engineer {
                button {
                    class: "btn small",
                    r#type: "button",
                    disabled: action.busy(),
                    onclick: {
                        let id = id.clone();
                        let api = api.clone();
                        move |_| load_preview(api.clone(), action, preview, id.clone())
                    },
                    "Preview upgrade"
                }
            }
        }
    } else if r.stale {
        let message = if r.criteria_revision > 0 {
            format!(
                "The design criteria changed after this was saved (it used revision {}). The result shown is from then.",
                r.criteria_revision
            )
        } else {
            "Design criteria were added after this was saved. The result shown used the defaults."
                .to_string()
        };
        rsx! {
            Banner { tone: Tone::Warn, message }
            if engineer {
                button {
                    class: "btn small primary",
                    r#type: "button",
                    onclick: {
                        let id = id.clone();
                        move |_| recompute(doc, id.clone())
                    },
                    "Recompute with current criteria"
                }
            }
        }
    } else if engineer {
        rsx! {
            span { "Current. Not issued." }
            button {
                class: "btn small",
                r#type: "button",
                title: "Freeze this calculation as issued. Only an administrator can reopen it.",
                onclick: {
                    let id = id.clone();
                    move |_| set_issued(doc, id.clone(), true)
                },
                "Issue"
            }
        }
    } else {
        rsx! {}
    };

    rsx! {
        style { {CSS} }
        div { class: "calc-status", {strip} }
        if let Some(p) = preview() {
            UpgradePanel {
                preview: p,
                on_accept: {
                    let id = id.clone();
                    move |_| {
                        preview.set(None);
                        accept_upgrade(doc, restore, id.clone());
                    }
                },
                on_cancel: move |_| preview.set(None),
            }
        }
        {action.error()}
    }
}

#[component]
fn UpgradePanel(
    preview: UpgradePreviewDto,
    on_accept: EventHandler<()>,
    on_cancel: EventHandler<()>,
) -> Element {
    let rows = compare(&preview.before, &preview.after);
    let verdict = match (preview.passes_before, preview.passes_after) {
        (Some(true), Some(false)) => "It passed before and FAILS with the current version.",
        (Some(false), Some(true)) => "It failed before and passes with the current version.",
        _ if !preview.result_changes => "The numbers do not change.",
        _ => "The numbers change; review them before accepting.",
    };
    rsx! {
        div { class: "banner info calc-upgrade",
            strong { "Upgrade from {preview.from} to {preview.to}. " }
            "{verdict} Nothing is saved until you accept; the current save goes to history."
            if !rows.is_empty() {
                table {
                    tr { th { "Check" } th { "Before" } th { "After" } }
                    for (label, before, after) in rows {
                        tr {
                            td { "{label}" }
                            td { class: "r", "{pct(before)}" }
                            td {
                                class: if after.map(|a| a > 1.0).unwrap_or(false) { "r bad" } else { "r" },
                                "{pct(after)}"
                            }
                        }
                    }
                }
            }
            div { class: "row",
                button { class: "btn small primary", r#type: "button", onclick: move |_| on_accept.call(()), "Accept upgrade" }
                button { class: "btn small", r#type: "button", onclick: move |_| on_cancel.call(()), "Cancel" }
            }
        }
    }
}

/// Worst ratio per label, before and after, in first-seen order.
fn compare(before: &[Governing], after: &[Governing]) -> Vec<(String, Option<f64>, Option<f64>)> {
    let worst = |list: &[Governing], label: &str| {
        list.iter()
            .filter(|g| g.label == label)
            .map(|g| g.ratio)
            .fold(None, |acc: Option<f64>, r| {
                Some(acc.map_or(r, |a| a.max(r)))
            })
    };
    let mut labels: Vec<&str> = Vec::new();
    for g in before.iter().chain(after) {
        if !labels.contains(&g.label.as_str()) {
            labels.push(&g.label);
        }
    }
    labels
        .into_iter()
        .map(|l| (l.to_string(), worst(before, l), worst(after, l)))
        .collect()
}

fn pct(r: Option<f64>) -> String {
    match r {
        Some(r) if r.is_finite() && r < 1e98 => format!("{:.0}%", r * 100.0),
        Some(_) => "—".into(),
        None => "".into(),
    }
}

fn load_preview(
    api: ApiClient,
    action: ses_ui::Action,
    mut preview: Signal<Option<UpgradePreviewDto>>,
    id: String,
) {
    action.run(async move {
        let p = calc::preview_upgrade(&api, &id).await?;
        preview.set(Some(p));
        Ok(())
    });
}

fn recompute(doc: Doc<RunDraft>, id: String) {
    let Some(draft) = doc.peek() else { return };
    doc.command(move |api, rev| {
        let id = id.clone();
        let body = SaveRun {
            title: draft.title.clone(),
            input: draft.input.clone(),
        };
        async move { Ok(stored(client::update_run_at(&api, &id, rev, &body).await?)) }
    });
}

fn set_issued(doc: Doc<RunDraft>, id: String, issued: bool) {
    doc.command(move |api, _rev| {
        let id = id.clone();
        async move { Ok(node(calc::set_issued(&api, &id, issued).await?)) }
    });
}

/// Accept, then hand the migrated inputs to the workbench (the same path a
/// history restore takes) so its fields show what was stored.
fn accept_upgrade(doc: Doc<RunDraft>, restore: Option<HistoryRestore>, id: String) {
    doc.command(move |api, rev| {
        let id = id.clone();
        async move {
            let n = calc::accept_upgrade(&api, &id, rev).await?;
            if let Some(HistoryRestore(mut pending)) = restore {
                pending.set(Some(HistoryEntryDto {
                    id: n.id,
                    title: n.title.clone(),
                    saved_at: n.updated_at.unwrap_or(n.created_at),
                    input: n.input.clone(),
                }));
            }
            Ok(node(n))
        }
    });
}
