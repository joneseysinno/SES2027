//! Running a button's work in the background with one error slot and a busy
//! flag, so every form gets the same error display and double-click guard.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;

use dioxus::prelude::*;
use ses_ports::client::ApiError;

/// A page's (or form's) action state. `Copy`, so it can be handed to child
/// cards and captured by many closures.
#[derive(Clone, Copy, PartialEq)]
pub struct Action {
    error: Signal<Option<String>>,
    busy: Signal<bool>,
    queue: CopyValue<VecDeque<Work>>,
    draining: Signal<bool>,
    /// The component that made this action: queued work runs there, so it
    /// survives a child (a side panel, say) closing.
    owner: ScopeId,
}

type Work = Pin<Box<dyn Future<Output = Result<(), ApiError>>>>;

/// A fresh [`Action`] for this component.
pub fn use_action() -> Action {
    Action {
        error: use_signal(|| None),
        busy: use_signal(|| false),
        queue: use_hook(|| CopyValue::new(VecDeque::new())),
        draining: use_signal(|| false),
        owner: dioxus::core::current_scope_id(),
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

    /// Run `work` after everything queued before it, never dropping it.
    ///
    /// Use this for edits sent as you make them (a field's `onchange`): two
    /// quick changes both reach the server, in order. [`Action::run`] is for
    /// buttons, where a second click while busy should do nothing.
    pub fn queue<F>(self, work: F)
    where
        F: Future<Output = Result<(), ApiError>> + 'static,
    {
        let mut queue = self.queue;
        queue.write().push_back(Box::pin(work));
        let mut draining = self.draining;
        if *draining.peek() {
            return;
        }
        draining.set(true);
        let mut busy = self.busy;
        let mut error = self.error;
        busy.set(true);
        dioxus::core::Runtime::current().spawn(self.owner, async move {
            loop {
                let next = queue.write().pop_front();
                let Some(work) = next else { break };
                match work.await {
                    Ok(()) => error.set(None),
                    Err(e) => error.set(Some(e.to_string())),
                }
            }
            draining.set(false);
            busy.set(false);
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
