use dioxus::prelude::*;
use ses_ui::files::save_and_open;
use ses_ui::{
    Badge, Banner, Button, Commands, ConfirmButton, InputButton, Page, PersonName, Pod, Stat,
    Stats, Table, Tone, fmt_money, hours_minutes, reload, show, use_action, use_api, use_get,
    use_project_scope,
};

use super::issue_form::IssueForm;
use super::payment_form::PaymentForm;
use crate::status_badge;
use suite_invoice::client;
use suite_invoice::dto::*;

use super::{DOWNLOAD_FOLDER, invoices_path};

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
    let detail = use_get::<InvoiceDetail>(move || client::invoice(id()));

    rsx! {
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
                        let bytes = client::invoice_pdf(&api, invoice_id).await?;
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
                        client::discard_invoice(&api, invoice_id).await?;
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
                        client::void_invoice(&api, invoice_id, reason).await?;
                        reload(detail);
                        Ok(())
                    });
                }
            };

            rsx! {
                Page {
                    title: title.clone(),
                    subtitle: format!("{} · {} {}", s.client_name, s.project_code, s.project_name),
                    status: rsx! {
                        {status_badge(s.status)}
                        if s.overdue { Badge { text: "Overdue", tone: Tone::Bad } }
                    },
                    commands: rsx! {
                        Commands {
                            Button { icon: "file", busy: action.busy(), onclick: download, "PDF" }
                            if can_discard {
                                ConfirmButton {
                                    label: "Discard draft",
                                    icon: "trash",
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
                                    icon: "close",
                                    confirm_label: "Void invoice",
                                    placeholder: "Why is it being voided?",
                                    danger: true,
                                    busy: action.busy(),
                                    on_submit: void,
                                }
                            }
                        }
                    },
                    notices: rsx! {
                        {action.error()}
                        if let Some(message) = notice() {
                            Banner { tone: Tone::Ok, message }
                        }
                        if let Some(reason) = &d.void_reason {
                            Banner { tone: Tone::Warn, message: format!("Voided: {reason}") }
                        }
                    },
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

                    Pod { title: "Work billed",
                        Table {
                            head: rsx! {
                                tr {
                                    th { "Date" } th { "Who" } th { "Description" } th { class: "num", "Hours" }
                                    th { class: "num", "Rate" } th { class: "num", "Amount" }
                                }
                            },
                            body: rsx! {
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
                            },
                        }
                        if !d.notes.is_empty() {
                            div { class: "muted", style: "margin-top:10px", "Notes: {d.notes}" }
                        }
                    }

                    Pod { title: "Payments",
                        Table {
                            empty: d.payments.is_empty(),
                            empty_message: "No payments recorded.".to_string(),
                            head: rsx! {
                                tr {
                                    th { "Date" } th { "Method" } th { "Reference" } th { "Recorded by" }
                                    th { class: "num", "Amount" } th { "" }
                                }
                            },
                            body: rsx! {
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
                                                        Button { danger: true, small: true, busy: action.busy(),
                                                            onclick: move |_| {
                                                                let api = api.clone();
                                                                action.run(async move {
                                                                    client::reverse_payment(&api, invoice_id, pid).await?;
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
                            },
                        }
                        if can_pay {
                            PaymentForm { invoice: invoice_id, balance: s.balance, action, on_done: move |_| reload(detail) }
                        }
                    }
                }
            }
        })}
    }
}
