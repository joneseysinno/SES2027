//! Screens in windows of their own (ADR 0018: the node editor).
//!
//! A suite asks through [`ses_ui::use_windows`]; this opens a real OS
//! window. The new window gets the same API client (so the same sign-in)
//! and the same person, but its own document store: its edits reach the
//! main window through the change feed, the way another person's edits do.
//! Closing the main window, or signing out, closes the windows it opened;
//! each sends its own open documents first.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use dioxus::desktop::{LogicalSize, WindowBuilder};
use dioxus::prelude::*;
use ses_ports::Principal;
use ses_ports::client::ApiClient;
use ses_ui::WindowRequest;

/// Moves each time the main window asks its windows to close. A window
/// cannot reach another window's document store, so each one watches this,
/// sends its own edits, then closes itself.
static CLOSE: AtomicU64 = AtomicU64::new(0);

/// The windows the main window opened, closed with it.
#[derive(Clone, Default)]
pub struct Opened;

impl Opened {
    pub fn close_all(&self) {
        CLOSE.fetch_add(1, Ordering::SeqCst);
    }
}

/// Called once under the signed-in shell.
pub fn provide(principal: Principal) -> Opened {
    let api = use_context::<ApiClient>();
    let opened = use_hook(Opened::default);
    {
        ses_ui::provide_windows(move |req: WindowRequest| {
            let window = WindowBuilder::new()
                .with_title(req.title.clone())
                .with_inner_size(LogicalSize::new(req.width, req.height));
            let dom = VirtualDom::new_with_props(
                WindowRoot,
                WindowRootProps {
                    api: api.clone(),
                    principal: principal.clone(),
                    req,
                },
            );
            let _ = dioxus::desktop::window()
                .new_window(dom, crate::base_config().with_window(window));
        });
    }
    {
        let opened = opened.clone();
        use_drop(move || opened.close_all());
    }
    opened
}

#[derive(Props, Clone)]
pub(crate) struct WindowRootProps {
    pub api: ApiClient,
    pub principal: Principal,
    pub req: WindowRequest,
}

impl PartialEq for WindowRootProps {
    fn eq(&self, o: &Self) -> bool {
        self.principal == o.principal && self.req == o.req
    }
}

/// The root of a second window: the shell's providers, then the screen.
#[allow(non_snake_case)]
pub(crate) fn WindowRoot(p: WindowRootProps) -> Element {
    use_context_provider(|| p.api.clone());
    use_context_provider(|| p.principal.clone());
    ses_ui::provide_directory();
    crate::look::as_last_time();
    let docs = ses_ui::provide_doc_store();
    crate::save_before_closing(docs.clone(), None);
    // Close with the main window (or on sign-out), after sending the edits.
    let started = use_hook(|| CLOSE.load(Ordering::SeqCst));
    use_future(move || {
        let docs = docs.clone();
        async move {
            while CLOSE.load(Ordering::SeqCst) == started {
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            if !docs.flush_and_wait(crate::SAVE_BEFORE_LEAVING).await {
                eprintln!("closing a window with unsaved edits: the server could not be reached");
            }
            let w = dioxus::desktop::window();
            w.set_close_behavior(dioxus::desktop::WindowCloseBehaviour::WindowCloses);
            w.close();
        }
    });
    let body = p.req.body.clone();
    rsx! {
        style { "{ses_ui::CSS}" }
        crate::look::FollowLook {}
        {body()}
    }
}
