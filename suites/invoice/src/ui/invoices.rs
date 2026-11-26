use dioxus::prelude::*;
use ses_ports::{NodeRef, ProjectSummary};
use ses_ui::{act, reload, show, show_error, use_api, use_principal, Badge, PageHeader};

use super::{status_tone, BASE};
use crate::dto::*;

#[component]
pub fn InvoicesPage() -> Element {
    rsx! { InvoicesView { project: None } }
}

/// The same list inside a project: only that project's invoices, and new
/// drafts are created for it.
#[component]
pub fn ProjectInvoicesPage(id: ReadSignal<String>) -> Element {
    rsx! { InvoicesView { key: "{id}", project: Some(id()) } }
}

#[component]
fn InvoicesView(project: Option<String>) -> Element {
    let api = use_api();
    let me = use_principal();
    let nav = navigator();
    let mut adding = use_signal(|| false);
    let mut filter = use_signal(|| "open".to_string());
    let fixed = project.clone();
    // Where an invoice lives: under the project when there is one.
    let invoice_path = {
        let fixed = project.clone();
        move |id: NodeRef| match &fixed {
            Some(p) => format!("/projects/{p}/billing/invoices/{id}"),
            None => format!("/invoices/{id}"),
        }
    };

    let invoices = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let url = match &project {
                Some(p) => format!("{BASE}/invoices?project={p}"),
                None => format!("{BASE}/invoices"),
            };
            async move { api.get::<Vec<InvoiceSummary>>(&url).await }
        })
    };

    rsx! {
        PageHeader { title: "Invoices", subtitle: "Bills drawn from approved time, and what has been paid",
            select { style: "width:auto", value: "{filter}", onchange: move |e| filter.set(e.value()),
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
            NewInvoiceForm { project: fixed.clone(), on_created: {
                let invoice_path = invoice_path.clone();
                move |id: NodeRef| {
                    adding.set(false);
                    reload(invoices);
                    nav.push(invoice_path(id));
                }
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
                    return rsx! { div { class: "empty", "Nothing to show here." } };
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
                                tr { key: "{i.id}", class: "clickable",
                                    onclick: {
                                        let id = i.id;
                                        let invoice_path = invoice_path.clone();
                                        move |_| { nav.push(invoice_path(id)); }
                                    },
                                    td { class: "mono", "{i.number.clone().unwrap_or_else(|| \"Draft\".to_string())}" }
                                    td { "{i.client_name}" }
                                    td { span { class: "mono", "{i.project_code}" } " {i.project_name}" }
                                    td { "{i.issue_date.clone().unwrap_or_default()}" }
                                    td { "{i.due_date.clone().unwrap_or_default()}" }
                                    td { class: "num", "{fmt_money(i.total)}" }
                                    td { class: "num", "{fmt_money(i.balance)}" }
                                    td {
                                        Badge { text: i.status.label(), tone: status_tone(i.status) }
                                        if i.overdue { " " Badge { text: "Overdue", tone: "bad" } }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "muted right", "Balance shown: {fmt_money(balance)}" }
                }
            })}
        }
    }
}

#[component]
fn NewInvoiceForm(project: Option<String>, on_created: EventHandler<NodeRef>) -> Element {
    let api = use_api();
    let error = use_signal(|| None::<String>);
    let fixed = project.clone();
    let mut project = use_signal(move || project.clone().unwrap_or_default());
    let mut through = use_signal(String::new);
    let mut notes = use_signal(String::new);

    let projects = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<ProjectSummary>>("/api/project/projects").await }
        })
    };

    let create = move |_| {
        let api = api.clone();
        let Ok(project_id) = project().parse::<NodeRef>() else {
            let mut error = error;
            error.set(Some("Choose a project.".into()));
            return;
        };
        let body = NewInvoice {
            project: project_id,
            through: Some(through()).filter(|t| !t.trim().is_empty()),
            notes: notes(),
        };
        act(error, async move {
            let detail: InvoiceDetail = api.post(&format!("{BASE}/invoices"), &body).await?;
            on_created.call(detail.summary.id);
            Ok(())
        });
    };

    rsx! {
        div { class: "card",
            h2 { "New invoice" }
            div { class: "muted", style: "margin-bottom:10px",
                "Draws every approved, billable hour not yet invoiced for the project, at its current rate."
            }
            {show_error(error)}
            div { class: "form-row",
                if fixed.is_none() {
                    label { class: "field", span { "Project" }
                        select { value: "{project}", onchange: move |e| project.set(e.value()),
                            option { value: "", "Select a project…" }
                            if let Some(Ok(list)) = &*projects.read() {
                                for p in list.iter() {
                                    option { key: "{p.id}", value: "{p.id}", "{p.code} · {p.name}" }
                                }
                            }
                        } }
                }
                label { class: "field", span { "Work through (optional)" }
                    input { r#type: "date", value: "{through}", oninput: move |e| through.set(e.value()) } }
            }
            label { class: "field", span { "Notes (printed on the invoice)" }
                textarea { value: "{notes}", oninput: move |e| notes.set(e.value()) } }
            button { class: "btn primary", onclick: create, "Create draft" }
        }
    }
}
