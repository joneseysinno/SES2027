//! The Billing department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get};

use suite_invoice::client;
use suite_invoice::dto::InvoiceSummary;

/// `current` is the open path: it highlights the open row and refetches the
/// list when the person moves around (after creating a draft, say).
#[component]
pub fn BillingTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let invoices = use_get::<Vec<InvoiceSummary>>(move || {
        let _ = current();
        client::invoices_for(project())
    });
    let base = project_path(&project(), "billing");
    let here = current();

    rsx! {
        TreeLeaf { to: base.clone(), label: "All invoices", current: here.clone() }
        TreeLeaf { to: format!("{base}/rate"), label: "Hourly rate", current: here.clone() }
        TreeGroup { label: "Invoices" }
        match &*invoices.read() {
            Some(Ok(list)) if list.is_empty() => rsx! { TreeEmpty { message: "None yet" } },
            Some(Ok(list)) => rsx! {
                for i in list.iter() {
                    TreeLeaf {
                        key: "{i.id}",
                        to: format!("{base}/invoices/{}", i.id),
                        label: format!("{} ({})", i.number.clone().unwrap_or_else(|| "Draft".to_string()), i.status.label()),
                        depth: 1,
                        current: here.clone(),
                    }
                }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load invoices" } },
            None => rsx! { TreeEmpty { message: "Loading…" } },
        }
    }
}
