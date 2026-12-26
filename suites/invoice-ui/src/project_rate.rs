use dioxus::prelude::*;
use ses_ui::{
    Action, Button, Commands, EmptyState, EngineerInput, InputButton, Page, Pod, Stat, fmt_money, parse_money,
    reload, show, use_action, use_api, use_get, use_principal,
};

use suite_invoice::client;
use suite_invoice::dto::*;

/// This project's hourly rate: everyone with billing access sees it, billing
/// staff can change it.
#[component]
pub fn ProjectRatePage(id: ReadSignal<String>) -> Element {
    let api = use_api();
    let me = use_principal();
    let action = use_action();
    let rate = use_get::<Option<RateDto>>(move || client::project_rate(id()));

    let save = {
        let api = api.clone();
        move |typed: String| {
            let api = api.clone();
            let id = id();
            let Some(value) = parse_money(&typed) else {
                return action.fail("Enter the rate as a number such as 125 or 125.50.");
            };
            action.run(async move {
                client::set_rate(
                    &api,
                    id,
                    &SetRate {
                        hourly_rate: value,
                        ..Default::default()
                    },
                )
                .await?;
                reload(rate);
                Ok(())
            });
        }
    };

    rsx! {
        Page {
            title: "Rates",
            subtitle: "How this project's time is priced on new invoices".to_string(),
            commands: rsx! {
                if me.can_manage_billing() {
                    Commands {
                        InputButton { label: "Set default rate", icon: "rate", confirm_label: "Set rate", placeholder: "$ per hour, such as 125", busy: action.busy(), on_submit: save }
                    }
                }
            },
            notices: rsx! { {action.error()} },
            Pod {
                {show(rate, |current| match current {
                    Some(r) => rsx! { Stat { label: "Default rate", value: format!("{} / h", fmt_money(r.hourly_rate)) } },
                    None => rsx! { EmptyState { message: "No rate set yet." } },
                })}
            }
            ClassRates { id: id(), action, on_change: move |_| reload(rate) }
        }
    }
}

/// Rates by type of work: the office's, this project's own, and what an
/// invoice will charge.
#[component]
fn ClassRates(id: String, action: Action, on_change: EventHandler<()>) -> Element {
    let me = use_principal();
    let pid = id.clone();
    let rates = use_get::<ProjectRates>(move || client::project_rates(&pid));
    let manage = me.can_manage_billing();
    rsx! {
        Pod { title: "By type of work",
            note: "Each line of an invoice uses this project's rate for its type of work, else the office rate, else the default rate above.".to_string(),
            {show(rates, move |r| rsx! {
                table { class: "compact",
                    thead { tr { th { "Type of work" } th { class: "num", "Office" } th { class: "num", "This project" } th { class: "num", "Invoices charge" } if manage { th { "Override ($/h)" } } } }
                    tbody {
                        for line in r.classes.iter() {
                            ClassRow { key: "{line.class}", id: id.clone(), line: line.clone(), manage, action, on_change: move |_| { reload(rates); on_change.call(()); } }
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn ClassRow(
    id: String,
    line: ProjectRateLine,
    manage: bool,
    action: Action,
    on_change: EventHandler<()>,
) -> Element {
    let api = use_api();
    let mut text = use_signal(String::new);
    let class = line.class.clone();
    let (id1, id2, class1, class2) = (id.clone(), id.clone(), class.clone(), class.clone());
    let api2 = api.clone();
    let money = |r: Option<rust_decimal::Decimal>| r.map(fmt_money).unwrap_or_else(|| "—".into());
    rsx! {
        tr {
            td { "{line.class}" }
            td { class: "num muted", "{money(line.office)}" }
            td { class: "num", "{money(line.project)}" }
            td { class: "num", b { "{money(line.effective)}" } }
            if manage {
                td {
                    Commands {
                        EngineerInput { compact: true, style: "width:100px", placeholder: "0.00", text: text(), on_text: move |t: String| text.set(t) }
                        Button { small: true, busy: action.busy(),
                            onclick: move |_| {
                                let Some(value) = parse_money(&text()) else {
                                    return action.fail("Enter the rate as a number such as 125 or 125.50.");
                                };
                                let api = api.clone();
                                let (id, class) = (id1.clone(), class1.clone());
                                action.run(async move {
                                    client::set_rate(&api, &id, &SetRate { hourly_rate: value, class }).await?;
                                    text.set(String::new());
                                    on_change.call(());
                                    Ok(())
                                });
                            },
                            "Set"
                        }
                        if line.project.is_some() {
                            Button { small: true, busy: action.busy(),
                                onclick: move |_| {
                                    let api = api2.clone();
                                    let (id, class) = (id2.clone(), class2.clone());
                                    action.run(async move {
                                        client::clear_class_rate(&api, &id, &class).await?;
                                        on_change.call(());
                                        Ok(())
                                    });
                                },
                                "Use office rate"
                            }
                        }
                    }
                }
            }
        }
    }
}
