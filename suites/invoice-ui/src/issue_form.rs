use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Action, Button, Commands, Fields, NumberField, Pod, TextInput, today, use_api};

use suite_invoice::client;
use suite_invoice::dto::*;

#[component]
pub(super) fn IssueForm(
    invoice: NodeRef,
    terms: u32,
    action: Action,
    on_done: EventHandler<()>,
) -> Element {
    let api = use_api();
    let date = use_signal(today);
    let days = use_signal(|| terms.to_string());

    let issue = move |_| {
        let api = api.clone();
        let Ok(terms_days) = days().trim().parse::<u32>() else {
            return action.fail("Terms must be a whole number of days.");
        };
        let body = IssueInvoice {
            issue_date: Some(date()),
            terms_days: Some(terms_days),
        };
        action.run(async move {
            client::issue_invoice(&api, invoice, &body).await?;
            on_done.call(());
            Ok(())
        });
    };

    rsx! {
        Pod { title: "Issue this invoice", note: "Issuing assigns the invoice number. After that the lines can no longer change.".to_string(),
            Fields {
                TextInput { label: "Issue date", value: date, kind: "date" }
                NumberField { label: "Terms (days)", value: days }
            }
            Commands {
                Button { primary: true, busy: action.busy(), onclick: issue, "Issue invoice" }
            }
        }
    }
}
