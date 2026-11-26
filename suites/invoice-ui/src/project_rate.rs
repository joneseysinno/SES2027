use dioxus::prelude::*;
use ses_ui::{
    Button, Commands, EmptyState, Page, Pod, Stat, fmt_money, parse_money, reload, show,
    use_action, use_api, use_get, use_principal,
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
    let mut text = use_signal(String::new);
    let rate = use_get::<Option<RateDto>>(move || client::project_rate(id()));

    let save = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let id = id();
            let Some(value) = parse_money(&text()) else {
                return action.fail("Enter the rate as a number such as 125 or 125.50.");
            };
            action.run(async move {
                client::set_rate(&api, id, &SetRate { hourly_rate: value }).await?;
                text.set(String::new());
                reload(rate);
                Ok(())
            });
        }
    };

    rsx! {
        Page {
            title: "Hourly rate",
            subtitle: "New invoices for this project use the current rate".to_string(),
            notices: rsx! { {action.error()} },
            Pod {
                {show(rate, |current| match current {
                    Some(r) => rsx! { Stat { label: "Current rate", value: format!("{} / h", fmt_money(r.hourly_rate)) } },
                    None => rsx! { EmptyState { message: "No rate set yet." } },
                })}
                if me.can_manage_billing() {
                    Commands {
                        input { style: "width:140px", inputmode: "decimal", value: "{text}", placeholder: "0.00", oninput: move |e| text.set(e.value()) }
                        Button { primary: true, busy: action.busy(), onclick: save, "Set rate" }
                    }
                }
            }
        }
    }
}
