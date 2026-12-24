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
//! Below the strip, [`LinkedInputs`] lists the inputs the method can read
//! from the project's shared criteria values (f′c, fy, bearing, a surface's
//! loads) and lets an engineer link or unlink each one.
//!
//! The rules live on the server (`ses-calc-store`); this only shows them.
//! Every action goes through the page's `Doc` as a command, so it lands in
//! order with the page's own saves.

use dioxus::prelude::*;
use ses_calc::Governing;
use ses_calc_store::client as calc;
use ses_calc_store::dto::{CalcNodeDto, LinkChoice, LinkDto, SetLinks, UpgradePreviewDto};
use ses_ui::{
    ApiClient, Banner, Choice, Doc, EngineerInput, Stored, Tone, stamp, use_action, use_api, use_get_when, use_principal,
};
use suite_analysis::client;
use suite_analysis::dto::{CriteriaValueDto, HistoryEntryDto, RunDto, SaveRun};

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
.calc-links { margin: -6px 0 14px; font-size: 13px; }
.calc-links summary { cursor: pointer; color: var(--muted, #666); }
.calc-links table { border-collapse: collapse; margin-top: 6px; }
.calc-links td { padding: 3px 8px; border-bottom: 1px solid var(--line, #ddd); }
.calc-links td.r { text-align: right; font-variant-numeric: tabular-nums; }
.calc-links .stale { color: var(--warn, #a60); font-weight: 600; }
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
    // Tell the input form which inputs the server fills from the project, so
    // they show read only instead of being typed and then replaced on save.
    let locked: Vec<(String, String)> = r
        .links
        .iter()
        .filter(|l| l.value.is_some())
        .map(|l| {
            let from = l.value_label.clone().unwrap_or_else(|| "project value".into());
            (
                l.field.clone(),
                format!(
                    "Linked to the project's {from}. Change it on the criteria sheet, or choose \"Entered on this calc\" under Criteria links to type your own."
                ),
            )
        })
        .collect();
    let mut linked = save.linked;
    if *linked.peek() != locked {
        linked.set(locked);
    }
    // The value each linked input reads is a graph node: its "used by" tree
    // shows on the input's graph button.
    let uses: Vec<(String, String)> = r
        .links
        .iter()
        .filter_map(|l| Some((l.field.clone(), ses_calc_store::client::used_by(l.value?))))
        .collect();
    let mut uses_now = save.uses;
    if *uses_now.peek() != uses {
        uses_now.set(uses);
    }
    let mut paused = save.paused;
    if *paused.peek() != r.needs_upgrade {
        paused.set(r.needs_upgrade);
    }
    let id = r.id.to_string();
    let engineer = me.can_run_analysis();
    let from = r
        .method_version
        .map(|v| v.to_string())
        .unwrap_or_else(|| r.version.to_string());

    let strip = if let Some(at) = r.issued_at {
        let message = format!(
            "Issued {}. This calculation is frozen; duplicate it to change anything.{}",
            stamp(at),
            if r.needs_upgrade { format!(" {}", older(&r, &from)) } else { String::new() }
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
        let message = format!("{} Changes are not saved until you accept the upgrade.", older(&r, &from));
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
        let moved: Vec<String> = r
            .links
            .iter()
            .filter(|l| l.stale)
            .map(|l| match l.value_now {
                Some(v) => format!("{} (now {} {})", l.label, num(v), l.unit),
                None => format!("{} (its value was removed)", l.label),
            })
            .collect();
        let message = if !moved.is_empty() {
            format!(
                "Linked criteria values changed after this was saved: {}. The result shown is from before.",
                moved.join(", ")
            )
        } else if r.criteria_revision > 0 {
            format!(
                "A project value this sheet uses changed after it was saved (design criteria revision {} then). The result shown is from then.",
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

    let links = r.links.clone();
    let project = r.project.to_string();
    let frozen = r.issued_at.is_some() || r.needs_upgrade || !engineer;

    rsx! {
        style { {CSS} }
        div { class: "calc-status",
            {strip}
            // The page as a graph: pods, values and the compute nodes that
            // make them, each formula checked again (ADR 0100).
            ses_graph_ui::OpenGraphButton {
                project: r.project,
                focus: Some(r.id),
                label: Some("Open graph".to_string()),
            }
        }
        if !links.is_empty() {
            LinkedInputs { doc, id: id.clone(), project, links, frozen }
        }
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

/// What a page shows for a calc saved with an older major version.
fn older(r: &RunDto, from: &str) -> String {
    let worst = r.governing.iter().map(|g| g.ratio).filter(|x| x.is_finite()).reduce(f64::max);
    let saved = match (r.passes, worst) {
        (Some(ok), Some(w)) => format!(" The saved result {} at {}.", if ok { "passes" } else { "FAILS" }, pct(Some(w))),
        (Some(ok), None) => format!(" The saved result {}.", if ok { "passes" } else { "FAILS" }),
        _ => String::new(),
    };
    format!(
        "Made with {} {from}.{saved} Below are the same inputs worked with the current version, as a preview.",
        r.calculator_name
    )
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
            exprs: draft.exprs.clone(),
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

fn num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

/// Inputs this calc can read from the project's shared criteria values.
/// A linked input is copied in (unit-converted) on every save, and the calc
/// goes stale when that one value changes, and only then.
#[component]
fn LinkedInputs(
    doc: Doc<RunDraft>,
    id: String,
    project: String,
    links: Vec<LinkDto>,
    frozen: bool,
) -> Element {
    let restore = try_use_context::<HistoryRestore>();
    let values = use_get_when::<Vec<CriteriaValueDto>>({
        let project = project.clone();
        move || {
            // Again when the calc moves: a criteria save that ran it has
            // changed the values too.
            let _ = doc.revision();
            Some(client::project_criteria_values(&project))
        }
    });
    let values: Vec<CriteriaValueDto> = match &*values.read() {
        Some(Ok(Some(v))) => v.clone(),
        _ => Vec::new(),
    };
    let linked = links.iter().filter(|l| l.value.is_some()).count();
    let summary = format!(
        "Criteria links: {linked} of {} inputs read the project's values",
        links.len()
    );
    rsx! {
        details { class: "calc-links", open: linked < links.len(),
            summary { "{summary}" }
            table {
                for l in links.iter().cloned() {
                    {
                        let choices: Vec<CriteriaValueDto> = values
                            .iter()
                            .filter(|v| v.concept.as_deref() == Some(l.concept.as_str()))
                            .cloned()
                            .collect();
                        let selected = l.value.map(|n| n.to_string()).unwrap_or_default();
                        // A link to something else than a number (the building's
                        // diaphragm) goes by its words, never by its id.
                        let other = l
                            .value_label
                            .clone()
                            .filter(|_| !selected.is_empty() && !choices.iter().any(|c| c.id.to_string() == selected))
                            .map(|label| Choice::new(selected.clone(), label));
                        let now = match l.value_now {
                            Some(v) => format!("{} {}", num(v), l.unit),
                            None if l.start && choices.len() > 1 => format!("The project has {} values: pick one", choices.len()),
                            None if l.start && choices.len() == 1 => "The project's value is not worked yet: pick it if it is right".into(),
                            None if l.start => "Follows the project's value once it has one".into(),
                            None => String::new(),
                        };
                        let symbols = choices.first().map(|v| v.symbols.join(" · ")).unwrap_or_default();
                        let field = l.field.clone();
                        let id = id.clone();
                        rsx! {
                            tr { key: "{l.field}",
                                td { title: "{symbols}", "{l.label}" }
                                td {
                                    EngineerInput {
                                        compact: true,
                                        disabled: frozen,
                                        choice: Some(selected),
                                        choices: std::iter::once(Choice::new("", if l.start { "Starting number" } else { "Entered on this calc" }))
                                            .chain(choices.iter().map(|c| Choice::new(c.id.to_string(), format!("{}: {} {}", c.label, num(c.value), c.unit))))
                                            .chain(other)
                                            .collect::<Vec<_>>(),
                                        on_choice: move |v: String| {
                                            let value = v.parse().ok();
                                            set_link(doc, restore, id.clone(), field.clone(), value);
                                        },
                                    }
                                }
                                td { class: if l.stale { "r stale" } else { "r" }, "{now}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Link (or unlink) one input, then hand the recomputed inputs to the
/// workbench so its fields show the linked number.
fn set_link(
    doc: Doc<RunDraft>,
    restore: Option<HistoryRestore>,
    id: String,
    field: String,
    value: Option<ses_ports::NodeRef>,
) {
    doc.command(move |api, rev| {
        let id = id.clone();
        let body = SetLinks {
            links: vec![LinkChoice {
                field: field.clone(),
                value,
            }],
        };
        async move {
            let n = calc::set_links(&api, &id, rev, &body).await?;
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
