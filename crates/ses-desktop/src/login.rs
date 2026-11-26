use dioxus::prelude::*;
use ses_ports::client::ApiClient;
use ses_ui::{Banner, Tone};

use crate::{AuthState, settings};

#[component]
pub fn LoginPage(notice: Option<String>) -> Element {
    let api = use_context::<ApiClient>();
    let mut auth = use_context::<Signal<AuthState>>();
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut server = use_signal(|| api.base_url());
    let mut error = use_signal(|| notice.clone());
    let mut busy = use_signal(|| false);
    let mut show_server = use_signal(|| false);

    let submit = move |event: FormEvent| {
        event.prevent_default();
        if busy() {
            return;
        }
        let api = api.clone();
        let (email_value, password_value, server_value) = (email(), password(), server());
        busy.set(true);
        spawn(async move {
            api.set_base_url(server_value.clone());
            match api.login(&email_value, &password_value).await {
                Ok(principal) => {
                    settings::save(&settings::Settings {
                        server_url: api.base_url(),
                    });
                    password.set(String::new());
                    auth.set(AuthState::SignedIn(principal));
                }
                Err(e) => {
                    error.set(Some(e.message));
                    password.set(String::new());
                }
            }
            busy.set(false);
        });
    };

    rsx! {
        div { class: "login-wrap",
            form { class: "login-card", onsubmit: submit,
                h1 { "SES Suite" }
                div { class: "sub", "Sign in with your company email." }
                if let Some(message) = error() {
                    Banner { tone: Tone::Bad, message }
                }
                label { class: "field", span { "Email" }
                    input {
                        r#type: "email", autofocus: true, value: "{email}",
                        autocomplete: "username",
                        oninput: move |e| email.set(e.value()),
                    } }
                label { class: "field", span { "Password" }
                    input {
                        r#type: "password", value: "{password}",
                        autocomplete: "current-password",
                        oninput: move |e| password.set(e.value()),
                    } }
                if show_server() {
                    label { class: "field", span { "Server address" }
                        input { value: "{server}", oninput: move |e| server.set(e.value()) } }
                }
                button { class: "btn primary", r#type: "submit", disabled: busy(),
                    if busy() { "Signing in…" } else { "Sign in" }
                }
                div { style: "margin-top:12px; text-align:center",
                    a { href: "#", class: "muted",
                        onclick: move |e| { e.prevent_default(); show_server.toggle(); },
                        if show_server() { "Hide server settings" } else { "Server settings" }
                    }
                }
            }
        }
    }
}
