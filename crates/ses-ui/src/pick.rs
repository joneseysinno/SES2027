//! What a person has picked on a page that shows many things: a task on the
//! plan, a file in a list. The right edge of the page tells about it
//! (`ses_graph_ui::Beside`). A page with one thing in its address needs none
//! of this.

use dioxus::prelude::*;
use ses_ports::NodeRef;

use crate::scope::use_route_path;

/// Kept with the page it was picked on, so another page starts with nothing.
#[derive(Clone, Copy, PartialEq)]
pub struct Pick(Signal<Option<(String, NodeRef)>>);

impl Pick {
    /// What is picked on the page at `path`.
    pub fn on(self, path: &str) -> Option<NodeRef> {
        self.0.read().as_ref().filter(|(p, _)| p == path).map(|(_, n)| *n)
    }
}

/// Called by the shell's project layout.
pub fn provide_pick() {
    use_context_provider(|| Pick(Signal::new(None)));
}

/// `None` outside a project, where no right edge is drawn.
pub fn use_pick() -> Option<Pick> {
    try_use_context::<Pick>()
}

/// Says what is picked on this page now.
pub fn use_beside(node: Option<NodeRef>) {
    let pick = use_pick();
    let path = use_route_path();
    use_effect(use_reactive!(|(node, path)| {
        if let Some(Pick(mut now)) = pick {
            let next = node.map(|n| (path, n));
            if *now.peek() != next {
                now.set(next);
            }
        }
    }));
}
