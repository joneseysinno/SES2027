//! Running a button's work in the background with one error slot and a busy
//! flag, so every form gets the same error display and double-click guard.

use std::future::Future;

use dioxus::prelude::*;
use ses_ports::client::ApiError;

/// A page's (or form's) action state. `Copy`, so it can be handed to child
/// cards and captured by many closures.
#[derive(Clone, Copy, PartialEq)]
pub struct Action {
    error: Signal<Option<String>>,
    busy: Signal<bool>,
}

/// A fresh [`Action`] for this component.
pub fn use_action() -> Action {
    Action {
        error: use_signal(|| None),
        busy: use_signal(|| false),
    }
}

impl Action {
    /// Run `work` unless an earlier run is still going. A failure lands in the
    /// error slot; success clears it.
    pub fn run<F>(self, work: F)
    where
        F: Future<Output = Result<(), ApiError>> + 'static,
    {
        let mut busy = self.busy;
        let mut error = self.error;
        if *busy.peek() {
            return;
        }
        busy.set(true);
        spawn(async move {
            let result = work.await;
            busy.set(false);
            match result {
                Ok(()) => error.set(None),
                Err(e) => error.set(Some(e.to_string())),
            }
        });
    }

    /// Show a message without running anything (failed validation, say).
    pub fn fail(self, message: impl Into<String>) {
        let mut error = self.error;
        error.set(Some(message.into()));
    }

    /// Clear any message.
    pub fn clear(self) {
        let mut error = self.error;
        error.set(None);
    }

    /// True while a run is in flight: use it for `disabled:`.
    pub fn busy(self) -> bool {
        (self.busy)()
    }

    /// The current message, if any.
    pub fn message(self) -> Option<String> {
        (self.error)()
    }

    /// The error banner, or nothing.
    pub fn error(self) -> Element {
        crate::show_error(self.error)
    }
}
