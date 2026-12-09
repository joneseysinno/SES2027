use std::collections::HashMap;

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::{NodeRef, ProjectSummary};
use ses_ui::{
    Action, Badge, Button, Commands, Doc, DocForm, DocSpec, EngineerInput, Page, Pod, ProjectLabel,
    RequireRole, Stored, Table, Tone, fmt_money, parse_money, reload, show, use_action, use_api,
    use_doc, use_doc_form, use_get, use_principal, use_projects,
};

use suite_invoice::client;
use suite_invoice::dto::*;

#[component]
pub fn RatesPage() -> Element {
    let me = use_principal();
    rsx! {
        RequireRole { allowed: me.can_manage_billing(), message: "Only billing staff set rates.",
            RatesList {}
        }
    }
}

#[component]
fn RatesList() -> Element {
    let action = use_action();
    let projects = use_projects();
    let rates = use_get::<Vec<RateDto>>(client::rates);

    rsx! {
        Page {
            title: "Rates",
            subtitle: "Rates by type of work, and each project's default rate. New invoices price every line from these.".to_string(),
            notices: rsx! { {action.error()} },
            RateSchedulePod {}
            Pod { title: "Project default rates",
                {show(projects, |list| {
                    let current: HashMap<NodeRef, Decimal> = match &*rates.read() {
                        Some(Ok(r)) => r.iter().map(|r| (r.project, r.hourly_rate)).collect(),
                        _ => HashMap::new(),
                    };
                    rsx! {
                        Table {
                            empty: list.is_empty(),
                            empty_message: "There are no projects yet.".to_string(),
                            head: rsx! {
                                tr { th { "Project" } th { "Status" } th { class: "num", "Default rate" } th { "Set new rate ($/h)" } }
                            },
                            body: rsx! {
                                for p in list.iter() {
                                    RateRow {
                                        key: "{p.id}",
                                        project: p.clone(),
                                        current: current.get(&p.id).copied(),
                                        action,
                                        on_saved: move |_| reload(rates),
                                    }
                                }
                            },
                        }
                    }
                })}
            }
        }
    }
}

#[component]
fn RateRow(
    project: ProjectSummary,
    current: Option<Decimal>,
    action: Action,
    on_saved: EventHandler<()>,
) -> Element {
    let api = use_api();
    let mut text = use_signal(String::new);
    let id = project.id;

    let save = move |_| {
        let api = api.clone();
        let Some(rate) = parse_money(&text()) else {
            return action.fail("Enter the rate as a number such as 125 or 125.50.");
        };
        action.run(async move {
            client::set_rate(
                &api,
                id,
                &SetRate {
                    hourly_rate: rate,
                    ..Default::default()
                },
            )
            .await?;
            text.set(String::new());
            on_saved.call(());
            Ok(())
        });
    };

    rsx! {
        tr {
            td { ProjectLabel { code: project.code.clone(), name: project.name.clone() } }
            td {
                if project.is_active() {
                    Badge { text: "Active", tone: Tone::Ok }
                } else {
                    Badge { text: "Closed" }
                }
            }
            td { class: "num",
                match current {
                    Some(rate) => rsx! { "{fmt_money(rate)}" },
                    None => rsx! { span { class: "muted", "not set" } },
                }
            }
            td {
                Commands {
                    EngineerInput { compact: true, style: "width:120px", text: text(), placeholder: "0.00", on_text: move |t: String| text.set(t) }
                    Button { small: true, busy: action.busy(), onclick: save, "Save" }
                }
            }
        }
    }
}

/// How the office schedule loads and saves through the shared store. The
/// stored copy's bookkeeping (`version`, `updated_at`) is kept out of the
/// draft so it never looks like an edit.
fn schedule_spec() -> DocSpec<RateSchedule> {
    fn bare(mut s: RateSchedule) -> Stored<RateSchedule> {
        let revision = s.version;
        s.version = 0;
        s.updated_at = 0;
        Stored { doc: s, revision }
    }
    DocSpec::new(
        |api| async move { Ok(bare(api.get(&client::rate_schedule()).await?)) },
        |api, s: RateSchedule, version| async move {
            Ok(bare(client::set_rate_schedule_at(&api, version, &s).await?))
        },
    )
}

/// The office's standard rate for each type of work. Cards and timed time
/// carry a type (by default the card's department); invoices price each line
/// from it. Each change saves when you leave the field.
#[component]
pub(crate) fn RateSchedulePod() -> Element {
    let doc = use_doc(Some(suite_invoice::keys::rate_schedule()), schedule_spec);
    let Some(doc) = doc else { return rsx! {} };
    rsx! {
        Pod { title: "Office rates by type of work",
            note: "Each card bills at its type of work (its department unless the card says otherwise). A project can override any of these; time with no rate here uses the project's default rate.".to_string(),
            Commands { {doc.status_bar()} }
            if doc.get().is_some() {
                RateScheduleRows { schedule: doc }
            }
        }
    }
}

#[component]
fn RateScheduleRows(schedule: Doc<RateSchedule>) -> Element {
    let form = use_doc_form(schedule);
    let mut value = form.value;
    let mut new_name = use_signal(String::new);
    let count = value.read().classes.len();
    rsx! {
        table { class: "compact",
            thead { tr { th { "Type of work" } th { "Rate ($/h)" } th { "" } } }
            tbody {
                for i in 0..count {
                    RateClassRow { key: "{i}", form, i }
                }
            }
        }
        Commands {
            EngineerInput { compact: true, text: new_name(), placeholder: "New type of work", on_text: move |t: String| new_name.set(t) }
            Button {
                disabled: new_name().trim().is_empty(),
                onclick: move |_| {
                    let name = new_name().trim().to_string();
                    value.with_mut(|s| s.classes.push(RateClass { name, hourly_rate: None }));
                    new_name.set(String::new());
                    form.commit();
                },
                "Add a type of work"
            }
        }
    }
}

/// One type of work. The rate is typed as text and stored once it reads as
/// money, so "12." on the way to "12.50" is never refused mid-typing.
#[component]
fn RateClassRow(form: DocForm<RateSchedule>, i: usize) -> Element {
    let mut value = form.value;
    let class = value.read().classes.get(i).cloned();
    let stored = class
        .as_ref()
        .and_then(|c| c.hourly_rate)
        .map(|r| r.to_string())
        .unwrap_or_default();
    let mut text = use_signal(|| stored.clone());
    let mut wrong = use_signal(|| false);
    use_effect(use_reactive!(|stored| {
        text.set(stored);
        wrong.set(false);
    }));
    let Some(class) = class else { return rsx! {} };
    rsx! {
        tr {
            td { EngineerInput { compact: true, text: class.name.clone(),
                on_text: move |t: String| value.with_mut(|s| if let Some(c) = s.classes.get_mut(i) { c.name = t }),
                on_commit: move |_| form.commit() } }
            td {
                EngineerInput { compact: true, style: "width:120px", placeholder: "project default", text: text(),
                    class: if wrong() { "bad" } else { "" },
                    on_text: move |t: String| text.set(t),
                    on_commit: move |_| {
                        let t = text();
                        let rate = if t.trim().is_empty() { Some(None) } else { parse_money(&t).map(Some) };
                        match rate {
                            Some(r) => {
                                wrong.set(false);
                                value.with_mut(|s| if let Some(c) = s.classes.get_mut(i) { c.hourly_rate = r });
                                form.commit();
                            }
                            None => wrong.set(true),
                        }
                    } }
                if wrong() { div { class: "muted", "Use a number such as 125 or 125.50." } }
            }
            td { Button { small: true, danger: true,
                onclick: move |_| {
                    value.with_mut(|s| { if i < s.classes.len() { s.classes.remove(i); } });
                    form.commit();
                },
                "Remove" } }
        }
    }
}
