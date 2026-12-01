use std::collections::HashMap;

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::{NodeRef, ProjectSummary};
use ses_ui::{
    Action, Badge, Button, Commands, Page, Pod, ProjectLabel, RequireRole, Table, Tone, fmt_money,
    parse_money, reload, show, use_action, use_api, use_get, use_principal, use_projects,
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
            client::set_rate(&api, id, &SetRate { hourly_rate: rate, ..Default::default() }).await?;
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
                    input { style: "width:120px", inputmode: "decimal", value: "{text}", placeholder: "0.00", oninput: move |e| text.set(e.value()) }
                    Button { small: true, busy: action.busy(), onclick: save, "Save" }
                }
            }
        }
    }
}

/// The office's standard rate for each type of work. Cards and timed time
/// carry a type (by default the card's department); invoices price each line
/// from it.
#[component]
pub(crate) fn RateSchedulePod() -> Element {
    let api = use_api();
    let action = use_action();
    let loaded = use_get::<RateSchedule>(client::rate_schedule);
    // (name, rate text) rows being edited.
    let mut rows = use_signal(Vec::<(String, String)>::new);
    let mut ready = use_signal(|| false);
    use_effect(move || {
        if let Some(Ok(s)) = &*loaded.read()
            && !*ready.peek()
        {
            rows.set(
                s.classes
                    .iter()
                    .map(|c| (c.name.clone(), c.hourly_rate.map(|r| r.to_string()).unwrap_or_default()))
                    .collect(),
            );
            ready.set(true);
        }
    });
    let save = move |_| {
        let api = api.clone();
        let mut classes = Vec::new();
        for (name, text) in rows() {
            let rate = if text.trim().is_empty() {
                None
            } else {
                match parse_money(&text) {
                    Some(r) => Some(r),
                    None => return action.fail(format!("\"{text}\" is not a rate; use a number such as 125 or 125.50.")),
                }
            };
            classes.push(RateClass { name, hourly_rate: rate });
        }
        action.run(async move {
            let saved = client::set_rate_schedule(&api, &RateSchedule { classes, updated_at: 0 }).await?;
            rows.set(
                saved
                    .classes
                    .iter()
                    .map(|c| (c.name.clone(), c.hourly_rate.map(|r| r.to_string()).unwrap_or_default()))
                    .collect(),
            );
            Ok(())
        });
    };
    let list = rows();
    rsx! {
        Pod { title: "Office rates by type of work",
            note: "Each card bills at its type of work (its department unless the card says otherwise). A project can override any of these; time with no rate here uses the project's default rate.".to_string(),
            {action.error()}
            table { class: "compact",
                thead { tr { th { "Type of work" } th { "Rate ($/h)" } th { "" } } }
                tbody {
                    for (i, (name, text)) in list.iter().enumerate() {
                        tr { key: "{i}",
                            td { input { value: "{name}", oninput: move |e| rows.with_mut(|r| r[i].0 = e.value()) } }
                            td { input { style: "width:120px", inputmode: "decimal", placeholder: "project default", value: "{text}",
                                oninput: move |e| rows.with_mut(|r| r[i].1 = e.value()) } }
                            td { Button { small: true, danger: true, onclick: move |_| rows.with_mut(|r| { r.remove(i); }), "Remove" } }
                        }
                    }
                }
            }
            Commands {
                Button { onclick: move |_| rows.with_mut(|r| r.push((String::new(), String::new()))), "Add a type of work" }
                Button { primary: true, busy: action.busy(), onclick: save, "Save office rates" }
            }
        }
    }
}
