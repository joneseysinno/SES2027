use std::str::FromStr;

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ui::{act, reload, show, show_error, use_api, use_principal, PageHeader};

use super::BASE;
use crate::dto::*;

/// This project's hourly rate: everyone with billing access sees it, billing
/// staff can change it.
#[component]
pub fn ProjectRatePage(id: ReadSignal<String>) -> Element {
    let api = use_api();
    let me = use_principal();
    let error = use_signal(|| None::<String>);
    let mut text = use_signal(String::new);

    let rate = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let id = id();
            async move { api.get::<Option<RateDto>>(&format!("{BASE}/projects/{id}/rate")).await }
        })
    };

    let save = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let id = id();
            let Ok(value) = Decimal::from_str(text().trim()) else {
                let mut error = error;
                error.set(Some("Enter the rate as a number such as 125 or 125.50.".into()));
                return;
            };
            act(error, async move {
                let _: RateDto = api.put(&format!("{BASE}/projects/{id}/rate"), &SetRate { hourly_rate: value }).await?;
                text.set(String::new());
                reload(rate);
                Ok(())
            });
        }
    };

    rsx! {
        PageHeader { title: "Hourly rate", subtitle: "New invoices for this project use the current rate" }
        {show_error(error)}
        div { class: "card",
            {show(rate, |current| match current {
                Some(r) => rsx! { div { class: "stat", div { class: "label", "Current rate" } div { class: "value", "{fmt_money(r.hourly_rate)} / h" } } },
                None => rsx! { div { class: "empty", "No rate set yet." } },
            })}
            if me.can_manage_billing() {
                div { class: "actions", style: "margin-top:12px",
                    input { style: "width:140px", inputmode: "decimal", value: "{text}", placeholder: "0.00", oninput: move |e| text.set(e.value()) }
                    button { class: "btn primary", onclick: save, "Set rate" }
                }
            }
        }
    }
}
