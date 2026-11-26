use dioxus::prelude::*;
use ses_ports::auth::SetPassword;
use ses_ports::Principal;
use ses_ui::{act, show_error, use_api, Banner, PageHeader};

#[component]
pub fn AccountPage() -> Element {
    let api = use_api();
    let me = use_context::<Principal>();
    let error = use_signal(|| None::<String>);
    let mut done = use_signal(|| false);
    let mut first = use_signal(String::new);
    let mut second = use_signal(String::new);

    let person = me.person;
    let change = move |event: FormEvent| {
        event.prevent_default();
        done.set(false);
        if first() != second() {
            let mut error = error;
            error.set(Some("The two passwords do not match.".into()));
            return;
        }
        let api = api.clone();
        let password = first();
        act(error, async move {
            api.post_unit(&format!("/api/people/{person}/password"), &SetPassword { password }).await?;
            first.set(String::new());
            second.set(String::new());
            done.set(true);
            Ok(())
        });
    };

    rsx! {
        PageHeader { title: "Account", subtitle: "{me.name} · {me.email}" }
        {show_error(error)}
        div { class: "card", style: "max-width:460px",
            h2 { "Change password" }
            if done() {
                Banner { kind: "ok", message: "Password changed. Your other sign-ins were ended." }
            }
            form { onsubmit: change,
                label { class: "field", span { "New password (at least 10 characters)" }
                    input { r#type: "password", value: "{first}", autocomplete: "new-password", oninput: move |e| first.set(e.value()) } }
                label { class: "field", span { "Repeat it" }
                    input { r#type: "password", value: "{second}", autocomplete: "new-password", oninput: move |e| second.set(e.value()) } }
                button { class: "btn primary", r#type: "submit", "Change password" }
            }
        }
    }
}
