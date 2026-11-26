mod account;
mod departments;
mod login;
mod people;
mod project_tree;
mod routes;
mod settings;
mod shell;
mod vault;

use std::time::Duration;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::prelude::*;
use ses_ports::client::ApiClient;
use ses_ports::Principal;

use routes::Route;

#[derive(Clone, PartialEq)]
pub enum AuthState {
    /// Trying the stored sign-in.
    Starting,
    SignedOut { notice: Option<String> },
    SignedIn(Principal),
}

fn main() {
    let window = WindowBuilder::new()
        .with_title("SES Suite")
        .with_inner_size(LogicalSize::new(1320.0, 840.0));
    dioxus::LaunchBuilder::desktop()
        .with_cfg(Config::new().with_window(window).with_menu(None))
        .launch(App);
}

#[component]
fn App() -> Element {
    let api = use_context_provider(|| {
        let api = ApiClient::new(settings::load().server_url);
        // Keep the refresh token in the OS credential store, and only there.
        api.on_tokens_changed(|tokens| match tokens {
            Some(t) if !t.refresh.is_empty() => vault::save(&t.refresh),
            _ => vault::clear(),
        });
        api
    });
    let mut auth = use_context_provider(|| Signal::new(AuthState::Starting));

    // On launch, try to pick up the stored sign-in.
    use_future({
        let api = api.clone();
        move || {
            let api = api.clone();
            async move {
                let Some(refresh) = vault::load() else {
                    auth.set(AuthState::SignedOut { notice: None });
                    return;
                };
                match api.resume(refresh).await {
                    Ok(principal) => auth.set(AuthState::SignedIn(principal)),
                    Err(e) => {
                        // A network failure keeps the stored sign-in for next time.
                        let notice = (e.status == 0).then_some(e.message);
                        auth.set(AuthState::SignedOut { notice });
                    }
                }
            }
        }
    });

    // If the server ends our session mid-use, send the person back to sign-in.
    use_future({
        let api = api.clone();
        move || {
            let api = api.clone();
            async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    if matches!(auth(), AuthState::SignedIn(_)) && api.tokens().is_none() {
                        auth.set(AuthState::SignedOut {
                            notice: Some("Your session ended. Please sign in again.".into()),
                        });
                    }
                }
            }
        }
    });

    rsx! {
        style { "{ses_ui::CSS}" }
        match auth() {
            AuthState::Starting => rsx! { div { class: "login-wrap", div { class: "login-card", "Starting…" } } },
            AuthState::SignedOut { notice } => rsx! { login::LoginPage { notice } },
            AuthState::SignedIn(principal) => rsx! { SignedIn { key: "{principal.person}", principal } },
        }
    }
}

/// Everything that needs a signed-in person lives under here.
#[component]
fn SignedIn(principal: Principal) -> Element {
    use_context_provider(|| principal.clone());
    rsx! { Router::<Route> {} }
}
