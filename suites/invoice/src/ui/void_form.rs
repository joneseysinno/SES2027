use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{act, use_api};

use super::BASE;
use crate::dto::*;

#[component]
pub(super) fn VoidForm(
    invoice: NodeRef,
    error: Signal<Option<String>>,
    on_done: EventHandler<()>,
) -> Element {
    let api = use_api();
    let mut open = use_signal(|| false);
    let mut reason = use_signal(String::new);

    let confirm = move |_| {
        let api = api.clone();
        let body = VoidInvoice { reason: reason() };
        act(error, async move {
            let _: InvoiceDetail = api
                .post(&format!("{BASE}/invoices/{invoice}/void"), &body)
                .await?;
            on_done.call(());
            Ok(())
        });
    };

    rsx! {
        div { class: "actions", style: "margin-bottom:16px",
            if open() {
                input { style: "max-width:320px", value: "{reason}", placeholder: "Why is it being voided?", oninput: move |e| reason.set(e.value()) }
                button { class: "btn danger", onclick: confirm, "Void invoice" }
                button { class: "btn", onclick: move |_| open.set(false), "Cancel" }
            } else {
                button { class: "btn danger", onclick: move |_| open.set(true), "Void invoice…" }
            }
        }
    }
}
