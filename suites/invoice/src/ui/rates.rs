use std::collections::HashMap;

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::{NodeRef, ProjectSummary};
use ses_ui::{
    fmt_money, parse_money, reload, show_list, use_action, use_api, use_get, use_principal, use_projects, Action, Badge,
    PageHeader, ProjectLabel, RequireRole, Tone,
};

use super::BASE;
use crate::dto::*;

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
    let rates = use_get::<Vec<RateDto>>(|| format!("{BASE}/rates"));

    rsx! {
        PageHeader { title: "Rates", subtitle: "Hourly rate per project. New invoices use the current rate." }
        {action.error()}
        div { class: "card",
            {show_list(projects, "There are no projects yet.", |list| {
                let current: HashMap<NodeRef, Decimal> = match &*rates.read() {
                    Some(Ok(r)) => r.iter().map(|r| (r.project, r.hourly_rate)).collect(),
                    _ => HashMap::new(),
                };
                rsx! {
                    table {
                        thead { tr { th { "Project" } th { "Status" } th { class: "num", "Current rate" } th { "Set new rate ($/h)" } } }
                        tbody {
                            for p in list.iter() {
                                RateRow {
                                    key: "{p.id}",
                                    project: p.clone(),
                                    current: current.get(&p.id).copied(),
                                    action,
                                    on_saved: move |_| reload(rates),
                                }
                            }
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn RateRow(project: ProjectSummary, current: Option<Decimal>, action: Action, on_saved: EventHandler<()>) -> Element {
    let api = use_api();
    let mut text = use_signal(String::new);
    let id = project.id;

    let save = move |_| {
        let api = api.clone();
        let Some(rate) = parse_money(&text()) else {
            return action.fail("Enter the rate as a number such as 125 or 125.50.");
        };
        action.run(async move {
            let _: RateDto = api.put(&format!("{BASE}/projects/{id}/rate"), &SetRate { hourly_rate: rate }).await?;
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
                div { class: "actions",
                    input { style: "width:120px", inputmode: "decimal", value: "{text}", placeholder: "0.00", oninput: move |e| text.set(e.value()) }
                    button { class: "btn small", disabled: action.busy(), onclick: save, "Save" }
                }
            }
        }
    }
}
