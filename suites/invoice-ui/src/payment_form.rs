use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::NodeRef;
use ses_ui::{Action, Button, Commands, Field, Fields, NumberField, TextInput, parse_money, today, use_api};

use suite_invoice::client;
use suite_invoice::dto::*;

#[component]
pub(super) fn PaymentForm(
    invoice: NodeRef,
    balance: Decimal,
    action: Action,
    on_done: EventHandler<()>,
) -> Element {
    let api = use_api();
    let amount = use_signal(|| format!("{balance:.2}"));
    let date = use_signal(today);
    let mut method = use_signal(|| "check".to_string());
    let mut reference = use_signal(String::new);

    let record = move |_| {
        let api = api.clone();
        let Some(value) = parse_money(&amount()) else {
            return action.fail("Enter the amount as a number such as 1500 or 1500.00.");
        };
        let body = NewPayment {
            amount: value,
            date: date(),
            method: method(),
            reference: reference(),
        };
        action.run(async move {
            client::record_payment(&api, invoice, &body).await?;
            reference.set(String::new());
            on_done.call(());
            Ok(())
        });
    };

    rsx! {
        h3 { style: "margin-top:16px", "Record a payment" }
        Fields {
            NumberField { label: "Amount", value: amount }
            TextInput { label: "Date received", value: date, kind: "date" }
            Field { label: "Method",
                select { value: "{method}", onchange: move |e| method.set(e.value()),
                    for (id, label) in PAYMENT_METHODS.iter() {
                        option { key: "{id}", value: "{id}", "{label}" }
                    }
                }
            }
            TextInput { label: "Reference", value: reference, placeholder: "Check number, transfer id…" }
        }
        Commands {
            Button { primary: true, busy: action.busy(), onclick: record, "Record payment" }
        }
    }
}
