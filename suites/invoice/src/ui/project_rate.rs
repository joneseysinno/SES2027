use dioxus::prelude::*;
use ses_ui::{fmt_money, parse_money, reload, show, use_action, use_api, use_get, use_principal, EmptyState, PageHeader, Stat};

use super::BASE;
use crate::dto::*;

/// This project's hourly rate: everyone with billing access sees it, billing
/// staff can change it.
#[component]
pub fn ProjectRatePage(id: ReadSignal<String>) -> Element {
    let api = use_api();
    let me = use_principal();
    let action = use_action();
    let mut text = use_signal(String::new);
    let rate = use_get::<Option<RateDto>>(move || format!("{BASE}/projects/{}/rate", id()));

    let save = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let id = id();
            let Some(value) = parse_money(&text()) else {
                return action.fail("Enter the rate as a number such as 125 or 125.50.");
            };
            action.run(async move {
                let _: RateDto = api.put(&format!("{BASE}/projects/{id}/rate"), &SetRate { hourly_rate: value }).await?;
                text.set(String::new());
                reload(rate);
                Ok(())
            });
        }
    };

    rsx! {
        PageHeader { title: "Hourly rate", subtitle: "New invoices for this project use the current rate" }
        {action.error()}
        div { class: "card",
            {show(rate, |current| match current {
                Some(r) => rsx! { Stat { label: "Current rate", value: format!("{} / h", fmt_money(r.hourly_rate)) } },
                None => rsx! { EmptyState { message: "No rate set yet." } },
            })}
            if me.can_manage_billing() {
                div { class: "actions",
                    input { style: "width:140px", inputmode: "decimal", value: "{text}", placeholder: "0.00", oninput: move |e| text.set(e.value()) }
                    button { class: "btn primary", disabled: action.busy(), onclick: save, "Set rate" }
                }
            }
        }
    }
}
