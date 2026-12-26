//! Marks another program left in the PDF, and the PDF with ours in it.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ports::client::ApiError;
use ses_ui::{Button, use_action, use_api, use_doc_store, use_get};
use suite_library::client;
use suite_library::markup::{Came, InPdf};

use crate::outbox::{Standing, use_outbox};

/// Who drew a mark that was in the PDF, as the PDF says.
pub(super) fn drew(came: &Came) -> String {
    if came.author.is_empty() { "someone not named in the PDF".into() } else { came.author.clone() }
}

fn marks(n: usize) -> String {
    if n == 1 { "1 mark".into() } else { format!("{n} marks") }
}

/// Offers the marks in the PDF until they are brought in.
#[component]
pub(super) fn InPdfBar(filing: NodeRef, edition: NodeRef, can_work: bool, on_page: EventHandler<u32>) -> Element {
    let api = use_api();
    let action = use_action();
    let store = use_doc_store();
    // Asked again after each save while there are some, as someone else may
    // have brought them in.
    let mut some = use_signal(|| true);
    let found = use_get::<InPdf>(move || {
        if some() {
            let _ = store.changes();
        }
        client::in_pdf(filing, edition)
    });
    use_effect(move || {
        if let Some(Ok(f)) = &*found.read() {
            let now = f.total() > 0;
            if *some.peek() != now {
                some.set(now);
            }
        }
    });
    let mut done = use_signal(|| None::<(usize, InPdf)>);
    let mut told = use_signal(|| false);
    let now = done.read().as_ref().map(|(_, now)| now.clone()).or_else(|| found.read().as_ref()?.as_ref().ok().cloned());
    let Some(now) = now else { return rsx! {} };
    let left = now.left.iter().map(|(name, n)| format!("{name} ({n})")).collect::<Vec<_>>().join(", ");
    let total = now.total();
    let first = now.waiting.first().map(|(p, _)| *p);
    rsx! {
        {action.error()}
        if total > 0 && can_work && !told() {
            div { class: "sh-in-pdf",
                span { "This PDF already has {marks(total)} from another program, on {sheets(now.waiting.len())}. Bring them in to change them here, with everyone. The filed PDF stays as it is." }
                Button { small: true, primary: true, disabled: action.busy(),
                    onclick: move |_| {
                        let api = api.clone();
                        action.run(async move {
                            let after: InPdf = api.post_empty(&client::in_pdf(filing, edition)).await?;
                            done.set(Some((total, after)));
                            if let Some(p) = first {
                                on_page.call(p);
                            }
                            Ok(())
                        });
                    },
                    if action.busy() { "Bringing them in…" } else { "Bring them in" } }
                Button { small: true, disabled: action.busy(), onclick: move |_| told.set(true), "Not now" }
            }
        } else if let Some((n, _)) = &*done.read() && !told() {
            div { class: "sh-in-pdf",
                span {
                    "Brought in {marks(*n)}. Each says who drew it."
                    if !left.is_empty() { " These stay as they are in the PDF, because SES cannot draw them: {left}." }
                }
                Button { small: true, onclick: move |_| told.set(true), "Close" }
            }
        }
    }
}

fn sheets(n: usize) -> String {
    if n == 1 { "1 sheet".into() } else { format!("{n} sheets") }
}

/// Saves a copy of the PDF with every mark in it, and opens it.
#[component]
pub(super) fn SaveMarked(filing: NodeRef, edition: NodeRef, filename: String) -> Element {
    let api = use_api();
    let action = use_action();
    let outbox = use_outbox();
    // The server writes it, so what it has not heard of yet would be missing.
    let sent = matches!(outbox.standing(), Standing::Saved);
    rsx! {
        if let Some(why) = action.message() {
            span { class: "save-status bad", "{why}" }
        }
        Button { small: true, disabled: action.busy() || !sent,
            onclick: move |_| {
                let api = api.clone();
                let stem = filename.strip_suffix(".pdf").or_else(|| filename.strip_suffix(".PDF")).unwrap_or(&filename);
                let name = format!("{stem} with marks.pdf");
                action.run(async move {
                    let pdf = api.get_bytes(&client::marked(filing, edition)).await?;
                    ses_ui::files::save_and_open("SES Files", &name, &pdf).map_err(|message| ApiError { status: 0, message })?;
                    Ok(())
                });
            },
            if action.busy() { "Saving…" } else { "Save PDF with marks" } }
    }
}
