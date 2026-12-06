//! Opening a screen in a window of its own (a node editor beside the
//! drawings, on a second monitor).
//!
//! A suite asks for a window with [`use_windows`]; the shell provides how
//! one opens ([`provide_windows`]). The desktop opens a real OS window that
//! carries the same sign-in and its own document store (edits reach the
//! other windows through the change feed, like edits from another
//! person). Where no shell provides windows (a web build, a test), the
//! suite shows the screen in place instead.
//!
//! Windows also share a small amount of state that is not a document: the
//! node picked in one window lights up in the others ([`shared_pick`]).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Mutex;

use dioxus::prelude::*;

/// What to show in a new window.
#[derive(Clone)]
pub struct WindowRequest {
    pub title: String,
    pub width: f64,
    pub height: f64,
    /// The window's content. It runs under the shell's providers (API
    /// client, signed-in person, document store, stylesheet).
    pub body: Rc<dyn Fn() -> Element>,
}

impl PartialEq for WindowRequest {
    fn eq(&self, o: &Self) -> bool {
        self.title == o.title && Rc::ptr_eq(&self.body, &o.body)
    }
}

/// How the shell opens a window.
#[derive(Clone)]
pub struct Windows(pub Rc<dyn Fn(WindowRequest)>);

impl Windows {
    pub fn open(&self, req: WindowRequest) {
        (self.0)(req)
    }
}

/// Called by the shell.
pub fn provide_windows(open: impl Fn(WindowRequest) + 'static) -> Windows {
    use_context_provider(|| Windows(Rc::new(open)))
}

/// `None` where windows cannot open (show the screen in place).
pub fn use_windows() -> Option<Windows> {
    try_use_context::<Windows>()
}

/// What is picked in one window, by channel (a project's building):
/// a counter that moves on every pick, and the node.
static PICKS: Mutex<Option<HashMap<String, (u64, String)>>> = Mutex::new(None);

/// Tell every window that `node` is picked on `channel`.
pub fn share_pick(channel: &str, node: &str) {
    if let Ok(mut m) = PICKS.lock() {
        let m = m.get_or_insert_with(HashMap::new);
        let n = m.get(channel).map(|(n, _)| n + 1).unwrap_or(1);
        m.insert(channel.to_string(), (n, node.to_string()));
    }
}

/// The last pick on `channel` and its counter (0 = none yet).
pub fn shared_pick(channel: &str) -> (u64, String) {
    PICKS
        .lock()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.get(channel).cloned()))
        .unwrap_or((0, String::new()))
}

/// A signal that follows the picks other windows make on `channel`
/// (checked a few times a second).
pub fn use_shared_pick(channel: String) -> Signal<String> {
    let mut picked = use_signal(String::new);
    use_future(move || {
        let channel = channel.clone();
        async move {
            let mut seen = 0;
            loop {
                let (n, node) = shared_pick(&channel);
                if n != seen {
                    seen = n;
                    if *picked.peek() != node {
                        picked.set(node);
                    }
                }
                crate::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
    });
    picked
}
