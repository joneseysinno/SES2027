use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{act, use_api};

use super::BASE;

#[component]
pub(super) fn DiscardButton(
    invoice: NodeRef,
    error: Signal<Option<String>>,
    on_done: EventHandler<()>,
) -> Element {
    let api = use_api();
    let mut confirming = use_signal(|| false);
    rsx! {
        if confirming() {
            span { class: "muted", "Discard this draft and free its hours?" }
            button { class: "btn small danger",
                onclick: move |_| {
                    let api = api.clone();
                    act(error, async move {
                        api.delete(&format!("{BASE}/invoices/{invoice}")).await?;
                        on_done.call(());
                        Ok(())
                    });
                },
                "Yes, discard"
            }
            button { class: "btn small", onclick: move |_| confirming.set(false), "Keep" }
        } else {
            button { class: "btn danger", onclick: move |_| confirming.set(true), "Discard draft" }
        }
    }
}
