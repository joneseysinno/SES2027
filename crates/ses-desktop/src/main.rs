mod account;
mod corner;
mod departments;
mod home;
mod login;
mod look;
mod people;
mod project_tree;
mod routes;
mod settings;
mod shell;
mod spacemouse;
mod title_bar;
mod vault;
mod windows;

use std::time::Duration;

use dioxus::desktop::tao::event::{Event, WindowEvent};
use dioxus::desktop::{Config, LogicalSize, WindowBuilder, WindowCloseBehaviour};
use dioxus::prelude::*;
use ses_ports::Principal;
use ses_ports::auth::TokenPair;
use ses_ports::client::ApiClient;

use routes::Route;

/// How long closing the window or signing out waits for open documents to
/// reach the server.
pub const SAVE_BEFORE_LEAVING: Duration = Duration::from_secs(5);

#[derive(Clone, PartialEq)]
pub enum AuthState {
    /// Trying the stored sign-in.
    Starting,
    SignedOut {
        notice: Option<String>,
    },
    SignedIn(Principal),
}

fn main() {
    spacemouse::start();
    // No system frame: `title_bar` draws it, with the project in the center.
    #[allow(unused_mut)]
    let mut window = WindowBuilder::new()
        .with_title("SES")
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1320.0, 872.0));
    #[cfg(windows)]
    {
        // Keeps the shadow, and resizing by the left, right and bottom edges.
        use dioxus::desktop::tao::platform::windows::WindowBuilderExtWindows;
        window = window.with_undecorated_shadow(true);
    }
    dioxus::LaunchBuilder::desktop()
        .with_cfg(base_config().with_window(window))
        .launch(App);
}

/// What every SES window shares (the main one and the node editor's).
///
/// On Windows the app page is served as `http://dioxus.index.html`, which
/// WebView2 does not count as a secure context, so it hides WebGPU
/// (`navigator.gpu`) and the drafting window cannot start (ADR 0025). The
/// page is our own, served from memory, so we tell WebView2 to treat that
/// one origin as secure. WebView2 replaces its default arguments when any
/// are given, so wry's defaults are repeated here. All windows must use
/// the same arguments: they share one WebView2 environment.
pub(crate) fn base_config() -> Config {
    Config::new().with_menu(None).with_windows_browser_args(concat!(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection ",
        "--unsafely-treat-insecure-origin-as-secure=http://dioxus.index.html"
    ))
}

#[component]
fn App() -> Element {
    let api = use_context_provider(|| {
        let api = ApiClient::new(settings::server_url());
        // Keep the refresh token in the OS credential store, and only there.
        api.on_tokens_changed(|tokens| match tokens {
            Some(t) if !t.refresh.is_empty() => vault::save(&t.refresh),
            _ => vault::clear(),
        });
        api
    });
    let mut auth = use_context_provider(|| Signal::new(AuthState::Starting));
    title_bar::provide();
    look::as_last_time();

    // On launch: debug builds auto-sign in (no login UI). Release uses vault / login.
    use_future({
        let api = api.clone();
        move || {
            let api = api.clone();
            async move {
                // Local development: skip the sign-in screen entirely.
                // Uses the server's debug bypass (GET /api/auth/me) — no password.
                if skip_login() {
                    match dev_sign_in(&api).await {
                        Ok(principal) => auth.set(AuthState::SignedIn(principal)),
                        Err(message) => auth.set(AuthState::SignedOut {
                            notice: Some(message),
                        }),
                    }
                    return;
                }

                if let Some(refresh) = vault::load() {
                    match api.resume(refresh).await {
                        Ok(principal) => {
                            auth.set(AuthState::SignedIn(principal));
                            return;
                        }
                        Err(e) => {
                            // A network failure keeps the stored sign-in for next time.
                            if e.status == 0 {
                                auth.set(AuthState::SignedOut {
                                    notice: Some(e.message),
                                });
                                return;
                            }
                        }
                    }
                }

                auth.set(AuthState::SignedOut { notice: None });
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
        div { class: "own-frame",
        title_bar::TitleBar {}
        match auth() {
            AuthState::Starting => rsx! { div { class: "login-wrap", div { class: "login-card", "Starting…" } } },
            AuthState::SignedOut { notice } if skip_login() => rsx! {
                div { class: "login-wrap",
                    div { class: "login-card",
                        h1 { "Waiting for the server" }
                        p { class: "sub muted",
                            "Debug builds sign you in automatically. Start the API, then press r in dx serve or relaunch."
                        }
                        if let Some(message) = notice {
                            ses_ui::Banner { tone: ses_ui::Tone::Bad, message }
                        }
                        p { class: "muted", "In another terminal: cargo run -p ses-server" }
                    }
                }
            },
            AuthState::SignedOut { notice } => rsx! { login::LoginPage { notice } },
            AuthState::SignedIn(principal) => rsx! { SignedIn { key: "{principal.person}", principal } },
        }
        }
    }
}

/// Everything that needs a signed-in person lives under here.
#[component]
fn SignedIn(principal: Principal) -> Element {
    use_context_provider(|| principal.clone());
    // One people directory for every screen (see `ses_ui::use_directory`).
    ses_ui::provide_directory();
    // One store for every document screens edit. It sits above the router, so
    // leaving a page never cancels a save (see docs/architecture/saving.md).
    let docs = ses_ui::provide_doc_store();
    // Screens in windows of their own (the node editor), closed with this one.
    let opened = windows::provide(principal.clone());
    let close = save_before_closing(docs, Some(opened));
    let mut bar = use_context::<title_bar::Bar>();
    use_hook(move || bar.close.set(Some(close)));
    use_drop(move || bar.close.set(None));
    // One timer for the whole app (the server keeps it; see suite-plan-ui).
    suite_plan_ui::provide_timer();
    // Marks on their way to the server, kept on this computer until they
    // arrive (ADR 0199).
    suite_library_ui::provide_outbox();
    // Dropped files go on being sent when the person leaves the page.
    suite_library_ui::provide_uploads();
    // Files open in Word or CAD are watched on every page (ADR 0225).
    suite_library_ui::provide_editing();
    corner::provide(principal);
    rsx! {
        look::FollowLook {}
        Router::<Route> {}
    }
}

/// Closing the window must not lose an edit made in the last half second.
/// While signed in, the close button hides the window instead; the open
/// documents are sent, then the window really closes (after at most
/// `SAVE_BEFORE_LEAVING`, so a dead server cannot keep the app alive).
/// The main window passes the windows it opened, which close with it.
/// Answers the same way of closing, for a close button the app draws.
pub(crate) fn save_before_closing(
    docs: ses_ui::DocStore,
    opened: Option<windows::Opened>,
) -> Callback<()> {
    let window = dioxus::desktop::use_window();
    use_hook({
        let window = window.clone();
        move || window.set_close_behavior(WindowCloseBehaviour::WindowHides)
    });
    {
        let window = window.clone();
        use_drop(move || window.set_close_behavior(WindowCloseBehaviour::WindowCloses));
    }
    let mut closing = use_signal(|| false);
    let id = window.id();
    let close = use_callback(move |()| {
        if *closing.peek() {
            return;
        }
        closing.set(true);
        window.set_visible(false);
        let docs = docs.clone();
        let window = window.clone();
        let opened = opened.clone();
        spawn(async move {
            if let Some(o) = &opened {
                o.close_all();
            }
            if !docs.flush_and_wait(SAVE_BEFORE_LEAVING).await {
                eprintln!("closing with unsaved edits: the server could not be reached");
            }
            window.set_close_behavior(WindowCloseBehaviour::WindowCloses);
            window.close();
        });
    });
    dioxus::desktop::use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            window_id,
            ..
        } = event
            && *window_id == id
        {
            close.call(());
        }
    });
    close
}

/// Debug builds skip the login UI. Override with `SES_AUTH_DISABLED=0` / `1`.
fn skip_login() -> bool {
    match std::env::var("SES_AUTH_DISABLED")
        .ok()
        .as_deref()
        .map(str::trim)
    {
        Some("0") | Some("false") | Some("no") => false,
        Some("1") | Some("true") | Some("yes") => true,
        _ => cfg!(debug_assertions),
    }
}

/// Talk to the server's auth bypass: ask `/api/auth/me` and keep tokens in memory only.
async fn dev_sign_in(api: &ApiClient) -> Result<Principal, String> {
    let mut last = String::new();
    for attempt in 0..20u32 {
        // No bearer / no refresh retry — avoids confusing errors when bypass is on.
        match api.get_public::<Principal>("/api/auth/me").await {
            Ok(principal) => {
                // In-memory only; empty refresh so the OS vault is not polluted.
                api.set_tokens(Some(TokenPair {
                    access: "dev-bypass".into(),
                    refresh: String::new(),
                    access_expires_in_secs: 60 * 60,
                }));
                return Ok(principal);
            }
            Err(e) => {
                last = e.message;
                if attempt + 1 < 20 {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }

    api.set_tokens(None);
    Err(format!(
        "{last}\n\nIs ses-server running at {}?\n  cargo run -p ses-server",
        api.base_url()
    ))
}
