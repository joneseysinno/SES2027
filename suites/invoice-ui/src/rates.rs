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
            subtitle: "Hourly rate per project. New invoices use the current rate.".to_string(),
            notices: rsx! { {action.error()} },
            Pod {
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
                                tr { th { "Project" } th { "Status" } th { class: "num", "Current rate" } th { "Set new rate ($/h)" } }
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
            client::set_rate(&api, id, &SetRate { hourly_rate: rate }).await?;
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
