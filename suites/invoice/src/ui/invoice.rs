use std::str::FromStr;

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::NodeRef;
use ses_ui::{act, person_name, reload, show, show_error, today, use_api, use_directory, Banner, Badge, PageHeader};

use super::open::save_and_open;
use super::{status_tone, BASE};
use crate::dto::*;

#[component]
pub fn InvoicePage(id: ReadSignal<String>) -> Element {
    rsx! { InvoiceView { id, project: None } }
}

/// One invoice, opened from inside a project.
#[component]
pub fn ProjectInvoicePage(id: ReadSignal<String>, invoice: ReadSignal<String>) -> Element {
    rsx! { InvoiceView { id: invoice, project: Some(id()) } }
}

#[component]
fn InvoiceView(id: ReadSignal<String>, project: Option<String>) -> Element {
    let api = use_api();
    let nav = navigator();
    let directory = use_directory();
    let error = use_signal(|| None::<String>);
    let mut notice = use_signal(|| None::<String>);

    let detail = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let id = id();
            async move { api.get::<InvoiceDetail>(&format!("{BASE}/invoices/{id}")).await }
        })
    };

    rsx! {
        {show_error(error)}
        if let Some(message) = notice() {
            Banner { kind: "ok", message }
        }
        {show(detail, |d| {
            let s = d.summary.clone();
            let invoice_id = s.id;
            let title = s.number.clone().unwrap_or_else(|| "Draft invoice".to_string());
            let is_draft = s.status == InvoiceStatus::Draft;
            let can_void = d.can_manage && matches!(s.status, InvoiceStatus::Issued) && d.payments.is_empty();
            let can_discard = d.can_manage && is_draft;
            let can_pay = d.can_pay && matches!(s.status, InvoiceStatus::Issued | InvoiceStatus::Partial);

            let pdf_name = match &s.number {
                Some(number) => format!("{number}.pdf"),
                None => format!("draft-{}.pdf", s.project_code),
            };
            let download = {
                let api = api.clone();
                move |_| {
                    let api = api.clone();
                    let name = pdf_name.clone();
                    act(error, async move {
                        let bytes = api.get_bytes(&format!("{BASE}/invoices/{invoice_id}/pdf")).await?;
                        match save_and_open(&name, &bytes) {
                            Ok(path) => notice.set(Some(format!("Saved {}", path.display()))),
                            Err(message) => notice.set(Some(message)),
                        }
                        Ok(())
                    });
                }
            };

            rsx! {
                PageHeader {
                    title: title.clone(),
                    subtitle: format!("{} · {} {}", s.client_name, s.project_code, s.project_name),
                    Badge { text: s.status.label(), tone: status_tone(s.status) }
                    if s.overdue { Badge { text: "Overdue", tone: "bad" } }
                    button { class: "btn", onclick: download, "PDF" }
                }
                if let Some(reason) = &d.void_reason {
                    Banner { kind: "warn", message: format!("Voided: {reason}") }
                }
                div { class: "stats",
                    div { class: "stat", div { class: "label", "Total" } div { class: "value", "{fmt_money(s.total)}" } }
                    div { class: "stat", div { class: "label", "Paid" } div { class: "value", "{fmt_money(s.paid)}" } }
                    div { class: "stat", div { class: "label", "Balance due" } div { class: "value", "{fmt_money(s.balance)}" } }
                    div { class: "stat",
                        div { class: "label", "Issued / due" }
                        div { class: "value", style: "font-size:15px",
                            "{s.issue_date.clone().unwrap_or_else(|| \"-\".into())} / {s.due_date.clone().unwrap_or_else(|| \"-\".into())}"
                        }
                    }
                }

                if is_draft && d.can_manage {
                    IssueForm { invoice: invoice_id, terms: d.terms_days, error, on_done: move |_| reload(detail) }
                }
                if can_discard {
                    div { class: "actions", style: "margin-bottom:16px",
                        DiscardButton { invoice: invoice_id, error, on_done: {
                            let back = match &project {
                                Some(p) => format!("/projects/{p}/billing"),
                                None => "/invoices".to_string(),
                            };
                            move |_| { nav.push(back.clone()); }
                        } }
                    }
                }
                if can_void {
                    VoidForm { invoice: invoice_id, error, on_done: move |_| reload(detail) }
                }

                div { class: "card",
                    h2 { "Work billed" }
                    table {
                        thead { tr {
                            th { "Date" } th { "Who" } th { "Description" } th { class: "num", "Hours" }
                            th { class: "num", "Rate" } th { class: "num", "Amount" }
                        } }
                        tbody {
                            for l in d.lines.iter() {
                                tr { key: "{l.id}",
                                    td { "{l.date}" }
                                    td { "{l.person_name}" }
                                    td { "{l.description}" }
                                    td { class: "num", "{fmt_hours(l.minutes)}" }
                                    td { class: "num", "{fmt_money(l.rate)}" }
                                    td { class: "num", "{fmt_money(l.amount)}" }
                                }
                            }
                        }
                    }
                    if !d.notes.is_empty() {
                        div { class: "muted", style: "margin-top:10px", "Notes: {d.notes}" }
                    }
                }

                div { class: "card",
                    h2 { "Payments" }
                    if d.payments.is_empty() {
                        div { class: "empty", "No payments recorded." }
                    } else {
                        table {
                            thead { tr {
                                th { "Date" } th { "Method" } th { "Reference" } th { "Recorded by" }
                                th { class: "num", "Amount" } th { "" }
                            } }
                            tbody {
                                for p in d.payments.iter() {
                                    {
                                        let pid = p.id;
                                        let api = api.clone();
                                        let method = PAYMENT_METHODS.iter().find(|(m, _)| *m == p.method).map(|(_, l)| *l).unwrap_or("Other");
                                        rsx! {
                                            tr { key: "{p.id}",
                                                td { "{p.date}" }
                                                td { "{method}" }
                                                td { "{p.reference}" }
                                                td { "{person_name(&directory, &p.recorded_by)}" }
                                                td { class: "num", "{fmt_money(p.amount)}" }
                                                td { class: "right",
                                                    if d.can_manage && s.status != InvoiceStatus::Void {
                                                        button { class: "btn small danger",
                                                            onclick: move |_| {
                                                                let api = api.clone();
                                                                act(error, async move {
                                                                    let _: InvoiceDetail = api
                                                                        .delete_json(&format!("{BASE}/invoices/{invoice_id}/payments/{pid}"))
                                                                        .await?;
                                                                    reload(detail);
                                                                    Ok(())
                                                                });
                                                            },
                                                            "Reverse"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if can_pay {
                        PaymentForm { invoice: invoice_id, balance: s.balance, error, on_done: move |_| reload(detail) }
                    }
                }
            }
        })}
    }
}

#[component]
fn IssueForm(invoice: NodeRef, terms: u32, error: Signal<Option<String>>, on_done: EventHandler<()>) -> Element {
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
        let body = IssueInvoice { issue_date: Some(date()), terms_days: Some(terms_days) };
        act(error, async move {
            let _: InvoiceDetail = api.post(&format!("{BASE}/invoices/{invoice}/issue"), &body).await?;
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

#[component]
fn DiscardButton(invoice: NodeRef, error: Signal<Option<String>>, on_done: EventHandler<()>) -> Element {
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

#[component]
fn VoidForm(invoice: NodeRef, error: Signal<Option<String>>, on_done: EventHandler<()>) -> Element {
    let api = use_api();
    let mut open = use_signal(|| false);
    let mut reason = use_signal(String::new);

    let confirm = move |_| {
        let api = api.clone();
        let body = VoidInvoice { reason: reason() };
        act(error, async move {
            let _: InvoiceDetail = api.post(&format!("{BASE}/invoices/{invoice}/void"), &body).await?;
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

#[component]
fn PaymentForm(invoice: NodeRef, balance: Decimal, error: Signal<Option<String>>, on_done: EventHandler<()>) -> Element {
    let api = use_api();
    let mut amount = use_signal(|| format!("{balance:.2}"));
    let mut date = use_signal(today);
    let mut method = use_signal(|| "check".to_string());
    let mut reference = use_signal(String::new);

    let record = move |_| {
        let api = api.clone();
        let Ok(value) = Decimal::from_str(amount().trim().trim_start_matches('$').replace(',', "").as_str()) else {
            let mut error = error;
            error.set(Some("Enter the amount as a number such as 1500 or 1500.00.".into()));
            return;
        };
        let body = NewPayment { amount: value, date: date(), method: method(), reference: reference() };
        act(error, async move {
            let _: InvoiceDetail = api.post(&format!("{BASE}/invoices/{invoice}/payments"), &body).await?;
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
