use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    fmt_money, reload, show, status_badge, use_action, use_api, use_get, use_principal, use_project_scope, Badge,
    Card, ClickableRow, EmptyState, PageHeader, ProjectLabel, ProjectSelect, TextArea, TextInput, Tone, TotalLine,
};

use super::{invoice_path, BASE};
use crate::dto::*;

#[component]
pub fn InvoicesPage() -> Element {
    rsx! { InvoicesView {} }
}

/// The same list inside a project: only that project's invoices, and new
/// drafts are created for it. Keyed by project so the filter and the form
/// start fresh in each project.
#[component]
pub fn ProjectInvoicesPage(id: ReadSignal<String>) -> Element {
    rsx! { InvoicesView { key: "{id}" } }
}

#[component]
fn InvoicesView() -> Element {
    let me = use_principal();
    let nav = navigator();
    let scope = use_project_scope();
    let mut adding = use_signal(|| false);
    let mut filter = use_signal(|| "open".to_string());

    let invoices = use_get::<Vec<InvoiceSummary>>(move || match scope {
        Some(p) => format!("{BASE}/invoices?project={}", p()),
        None => format!("{BASE}/invoices"),
    });

    rsx! {
        PageHeader { title: "Invoices", subtitle: "Bills drawn from approved time, and what has been paid",
            select { value: "{filter}", onchange: move |e| filter.set(e.value()),
                option { value: "open", "Outstanding" }
                option { value: "draft", "Drafts" }
                option { value: "all", "All" }
            }
            if me.can_manage_billing() {
                button { class: "btn primary", onclick: move |_| adding.toggle(),
                    if adding() { "Cancel" } else { "New invoice" }
                }
            }
        }
        if adding() {
            NewInvoiceForm { on_created: move |id: NodeRef| {
                adding.set(false);
                reload(invoices);
                nav.push(invoice_path(scope, &id.to_string()));
            } }
        }
        div { class: "card",
            {show(invoices, |list| {
                let wanted = filter();
                let shown: Vec<&InvoiceSummary> = list
                    .iter()
                    .filter(|i| match wanted.as_str() {
                        "open" => matches!(i.status, InvoiceStatus::Issued | InvoiceStatus::Partial),
                        "draft" => i.status == InvoiceStatus::Draft,
                        _ => true,
                    })
                    .collect();
                if shown.is_empty() {
                    return rsx! { EmptyState { message: "Nothing to show here." } };
                }
                let balance: rust_decimal::Decimal = shown.iter().map(|i| i.balance).sum();
                rsx! {
                    table {
                        thead { tr {
                            th { "Invoice" } th { "Client" } th { "Project" } th { "Issued" } th { "Due" }
                            th { class: "num", "Total" } th { class: "num", "Balance" } th { "Status" }
                        } }
                        tbody {
                            for i in shown.iter() {
                                ClickableRow { key: "{i.id}", to: invoice_path(scope, &i.id.to_string()),
                                    td { class: "mono", "{i.number.clone().unwrap_or_else(|| \"Draft\".to_string())}" }
                                    td { "{i.client_name}" }
                                    td { ProjectLabel { code: i.project_code.clone(), name: i.project_name.clone() } }
                                    td { "{i.issue_date.clone().unwrap_or_default()}" }
                                    td { "{i.due_date.clone().unwrap_or_default()}" }
                                    td { class: "num", "{fmt_money(i.total)}" }
                                    td { class: "num", "{fmt_money(i.balance)}" }
                                    td {
                                        {status_badge(i.status)}
                                        if i.overdue { " " Badge { text: "Overdue", tone: Tone::Bad } }
                                    }
                                }
                            }
                        }
                    }
                    TotalLine { text: format!("Balance shown: {}", fmt_money(balance)) }
                }
            })}
        }
    }
}

#[component]
fn NewInvoiceForm(on_created: EventHandler<NodeRef>) -> Element {
    let api = use_api();
    let action = use_action();
    let scope = use_project_scope();
    let picked = use_signal(String::new);
    let through = use_signal(String::new);
    let notes = use_signal(String::new);

    let create = move |_| {
        let api = api.clone();
        let project = match scope {
            Some(id) => id(),
            None => picked(),
        };
        let Ok(project_id) = project.parse::<NodeRef>() else {
            return action.fail("Choose a project.");
        };
        let body = NewInvoice {
            project: project_id,
            through: Some(through()).filter(|t| !t.trim().is_empty()),
            notes: notes(),
        };
        action.run(async move {
            let detail: InvoiceDetail = api.post(&format!("{BASE}/invoices"), &body).await?;
            on_created.call(detail.summary.id);
            Ok(())
        });
    };

    rsx! {
        Card { title: "New invoice", note: "Draws every approved, billable hour not yet invoiced for the project, at its current rate.",
            {action.error()}
            div { class: "form-row",
                ProjectSelect { value: picked }
                TextInput { label: "Work through (optional)", value: through, kind: "date" }
            }
            TextArea { label: "Notes (printed on the invoice)", value: notes }
            button { class: "btn primary", disabled: action.busy(), onclick: create, "Create draft" }
        }
    }
}
