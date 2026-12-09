use dioxus::prelude::*;
use ses_ports::client::ApiClient;
use ses_ui::{Banner, EngineerInput, Tone};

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
                    settings::save_server_url(api.base_url());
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
                EngineerInput {
                    label: "Email", kind: "email", autofocus: true, text: email(),
                    autocomplete: "username",
                    on_text: move |t: String| email.set(t),
                }
                EngineerInput {
                    label: "Password", kind: "password", text: password(),
                    autocomplete: "current-password",
                    on_text: move |t: String| password.set(t),
                }
                if show_server() {
                    EngineerInput { label: "Server address", text: server(), on_text: move |t: String| server.set(t) }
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
