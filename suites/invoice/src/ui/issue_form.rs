use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{act, today, use_api};

use super::BASE;
use crate::dto::*;

#[component]
pub(super) fn IssueForm(
    invoice: NodeRef,
    terms: u32,
    error: Signal<Option<String>>,
    on_done: EventHandler<()>,
) -> Element {
    let api = use_api();
    let mut date = use_signal(today);
    let mut days = use_signal(|| terms.to_string());

    let issue = move |_| {
        let api = api.clone();
        let Ok(terms_days) = days().trim().parse::<u32>() else {
            let mut error = error;
            error.set(Some("Terms must be a whole number of days.".into()));
            return;
        };
        let body = IssueInvoice {
            issue_date: Some(date()),
            terms_days: Some(terms_days),
        };
        act(error, async move {
            let _: InvoiceDetail = api
                .post(&format!("{BASE}/invoices/{invoice}/issue"), &body)
                .await?;
            on_done.call(());
            Ok(())
        });
    };

    rsx! {
        div { class: "card",
            h2 { "Issue this invoice" }
            div { class: "muted", style: "margin-bottom:10px",
                "Issuing assigns the invoice number. After that the lines can no longer change."
            }
            div { class: "form-row",
                label { class: "field", span { "Issue date" }
                    input { r#type: "date", value: "{date}", oninput: move |e| date.set(e.value()) } }
                label { class: "field", span { "Terms (days)" }
                    input { value: "{days}", inputmode: "numeric", oninput: move |e| days.set(e.value()) } }
            }
            button { class: "btn primary", onclick: issue, "Issue invoice" }
        }
    }
}
