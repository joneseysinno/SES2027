use dioxus::prelude::*;
use ses_ui::files::save_and_open;
use ses_ui::{
    fmt_money, hours_minutes, reload, show, status_badge, use_action, use_api, use_get, use_project_scope, Badge,
    Banner, Card, ConfirmButton, EmptyState, InputButton, PageHeader, PersonName, Stat, Stats, Tone,
};

use super::issue_form::IssueForm;
use super::payment_form::PaymentForm;
use super::{invoices_path, BASE, DOWNLOAD_FOLDER};
use crate::dto::*;

#[component]
pub fn InvoicePage(id: ReadSignal<String>) -> Element {
    rsx! { InvoiceView { id } }
}

/// One invoice, opened from inside a project.
#[component]
pub fn ProjectInvoicePage(id: ReadSignal<String>, invoice: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { InvoiceView { id: invoice } }
}

#[component]
fn InvoiceView(id: ReadSignal<String>) -> Element {
    let api = use_api();
    let nav = navigator();
    let scope = use_project_scope();
    let action = use_action();
    let mut notice = use_signal(|| None::<String>);
    let detail = use_get::<InvoiceDetail>(move || format!("{BASE}/invoices/{}", id()));

    rsx! {
        {action.error()}
        if let Some(message) = notice() {
            Banner { tone: Tone::Ok, message }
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
                    action.run(async move {
                        let bytes = api.get_bytes(&format!("{BASE}/invoices/{invoice_id}/pdf")).await?;
                        match save_and_open(DOWNLOAD_FOLDER, &name, &bytes) {
                            Ok(path) => notice.set(Some(format!("Saved {}", path.display()))),
                            Err(message) => notice.set(Some(message)),
                        }
                        Ok(())
                    });
                }
            };
            let discard = {
                let api = api.clone();
                move |_| {
                    let api = api.clone();
                    action.run(async move {
                        api.delete(&format!("{BASE}/invoices/{invoice_id}")).await?;
                        nav.push(invoices_path(scope));
                        Ok(())
                    });
                }
            };
            let void = {
                let api = api.clone();
                move |reason: String| {
                    let api = api.clone();
                    action.run(async move {
                        let _: InvoiceDetail = api
                            .post(&format!("{BASE}/invoices/{invoice_id}/void"), &VoidInvoice { reason })
                            .await?;
                        reload(detail);
                        Ok(())
                    });
                }
            };

            rsx! {
                PageHeader {
                    title: title.clone(),
                    subtitle: format!("{} · {} {}", s.client_name, s.project_code, s.project_name),
                    {status_badge(s.status)}
                    if s.overdue { Badge { text: "Overdue", tone: Tone::Bad } }
                    button { class: "btn", disabled: action.busy(), onclick: download, "PDF" }
                }
                if let Some(reason) = &d.void_reason {
                    Banner { tone: Tone::Warn, message: format!("Voided: {reason}") }
                }
                Stats {
                    Stat { label: "Total", value: fmt_money(s.total) }
                    Stat { label: "Paid", value: fmt_money(s.paid) }
                    Stat { label: "Balance due", value: fmt_money(s.balance) }
                    Stat {
                        label: "Issued / due",
                        value: format!(
                            "{} / {}",
                            s.issue_date.clone().unwrap_or_else(|| "-".into()),
                            s.due_date.clone().unwrap_or_else(|| "-".into())
                        ),
                        small: true,
                    }
                }

                if is_draft && d.can_manage {
                    IssueForm { invoice: invoice_id, terms: d.terms_days, action, on_done: move |_| reload(detail) }
                }
                if can_discard || can_void {
                    div { class: "actions", style: "margin-bottom:16px",
                        if can_discard {
                            ConfirmButton {
                                label: "Discard draft",
                                prompt: "Discard this draft and free its hours?",
                                confirm_label: "Yes, discard",
                                cancel_label: "Keep",
                                danger: true,
                                busy: action.busy(),
                                on_confirm: discard,
                            }
                        }
                        if can_void {
                            InputButton {
                                label: "Void invoice…",
                                confirm_label: "Void invoice",
                                placeholder: "Why is it being voided?",
                                danger: true,
                                busy: action.busy(),
                                on_submit: void,
                            }
                        }
                    }
                }

                Card { title: "Work billed",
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
                                    td { class: "num", "{hours_minutes(l.minutes)}" }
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

                Card { title: "Payments",
                    if d.payments.is_empty() {
                        EmptyState { message: "No payments recorded." }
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
                                                td { PersonName { id: p.recorded_by } }
                                                td { class: "num", "{fmt_money(p.amount)}" }
                                                td { class: "right",
                                                    if d.can_manage && s.status != InvoiceStatus::Void {
                                                        button { class: "btn small danger", disabled: action.busy(),
                                                            onclick: move |_| {
                                                                let api = api.clone();
                                                                action.run(async move {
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
                        PaymentForm { invoice: invoice_id, balance: s.balance, action, on_done: move |_| reload(detail) }
                    }
                }
            }
        })}
    }
}
