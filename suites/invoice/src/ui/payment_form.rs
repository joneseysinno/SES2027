use std::str::FromStr;

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::NodeRef;
use ses_ui::{act, today, use_api};

use super::BASE;
use crate::dto::*;

#[component]
pub(super) fn PaymentForm(
    invoice: NodeRef,
    balance: Decimal,
    error: Signal<Option<String>>,
    on_done: EventHandler<()>,
) -> Element {
    let api = use_api();
    let mut amount = use_signal(|| format!("{balance:.2}"));
    let mut date = use_signal(today);
    let mut method = use_signal(|| "check".to_string());
    let mut reference = use_signal(String::new);

    let record = move |_| {
        let api = api.clone();
        let Ok(value) = Decimal::from_str(
            amount()
                .trim()
                .trim_start_matches('$')
                .replace(',', "")
                .as_str(),
        ) else {
            let mut error = error;
            error.set(Some(
                "Enter the amount as a number such as 1500 or 1500.00.".into(),
            ));
            return;
        };
        let body = NewPayment {
            amount: value,
            date: date(),
            method: method(),
            reference: reference(),
        };
        act(error, async move {
            let _: InvoiceDetail = api
                .post(&format!("{BASE}/invoices/{invoice}/payments"), &body)
                .await?;
            reference.set(String::new());
            on_done.call(());
            Ok(())
        });
    };

    rsx! {
        h3 { style: "margin-top:16px", "Record a payment" }
        div { class: "form-row",
            label { class: "field", span { "Amount" }
                input { inputmode: "decimal", value: "{amount}", oninput: move |e| amount.set(e.value()) } }
            label { class: "field", span { "Date received" }
                input { r#type: "date", value: "{date}", oninput: move |e| date.set(e.value()) } }
            label { class: "field", span { "Method" }
                select { value: "{method}", onchange: move |e| method.set(e.value()),
                    for (id, label) in PAYMENT_METHODS.iter() {
                        option { key: "{id}", value: "{id}", "{label}" }
                    }
                } }
            label { class: "field", span { "Reference" }
                input { value: "{reference}", placeholder: "Check number, transfer id…", oninput: move |e| reference.set(e.value()) } }
        }
        button { class: "btn primary", onclick: record, "Record payment" }
    }
}
