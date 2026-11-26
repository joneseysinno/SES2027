use std::collections::HashMap;
use std::str::FromStr;

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::{NodeRef, ProjectSummary};
use ses_ui::{act, reload, show, show_error, use_api, use_principal, Banner, PageHeader};

use super::BASE;
use crate::dto::*;

#[component]
pub fn RatesPage() -> Element {
    let api = use_api();
    let me = use_principal();
    let error = use_signal(|| None::<String>);

    let projects = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<ProjectSummary>>("/api/project/projects").await }
        })
    };
    let rates = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<RateDto>>(&format!("{BASE}/rates")).await }
        })
    };

    if !me.can_manage_billing() {
        return rsx! { Banner { kind: "error", message: "Only billing staff set rates." } };
    }

    rsx! {
        PageHeader { title: "Rates", subtitle: "Hourly rate per project. New invoices use the current rate." }
        {show_error(error)}
        div { class: "card",
            {show(projects, |list| {
                let current: HashMap<NodeRef, Decimal> = match &*rates.read() {
                    Some(Ok(r)) => r.iter().map(|r| (r.project, r.hourly_rate)).collect(),
                    _ => HashMap::new(),
                };
                if list.is_empty() {
                    return rsx! { div { class: "empty", "There are no projects yet." } };
                }
                rsx! {
                    table {
                        thead { tr { th { "Project" } th { "Status" } th { class: "num", "Current rate" } th { "Set new rate ($/h)" } } }
                        tbody {
                            for p in list.iter() {
                                RateRow {
                                    key: "{p.id}",
                                    project: p.clone(),
                                    current: current.get(&p.id).copied(),
                                    error,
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
fn RateRow(project: ProjectSummary, current: Option<Decimal>, error: Signal<Option<String>>, on_saved: EventHandler<()>) -> Element {
    let api = use_api();
    let mut text = use_signal(String::new);
    let id = project.id;

    let save = move |_| {
        let api = api.clone();
        let Ok(rate) = Decimal::from_str(text().trim()) else {
            let mut error = error;
            error.set(Some("Enter the rate as a number such as 125 or 125.50.".into()));
            return;
        };
        act(error, async move {
            let _: RateDto = api.put(&format!("{BASE}/projects/{id}/rate"), &SetRate { hourly_rate: rate }).await?;
            text.set(String::new());
            on_saved.call(());
            Ok(())
        });
    };

    rsx! {
        tr {
            td { span { class: "mono", "{project.code}" } " {project.name}" }
            td { "{project.status}" }
            td { class: "num",
                match current {
                    Some(rate) => rsx! { "{fmt_money(rate)}" },
                    None => rsx! { span { class: "muted", "not set" } },
                }
            }
            td {
                div { class: "actions",
                    input { style: "width:120px", inputmode: "decimal", value: "{text}", placeholder: "0.00", oninput: move |e| text.set(e.value()) }
                    button { class: "btn small", onclick: save, "Save" }
                }
            }
        }
    }
}
