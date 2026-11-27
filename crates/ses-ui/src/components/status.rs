use dioxus::prelude::*;

use super::{Badge, Tone};

/// A status that knows how to show itself as a badge. The implementing type
/// has to live in the same crate as the impl, so a suite UI crate wraps its
/// DTO enum rather than implementing this on the DTO itself.
pub trait Status: Copy {
    fn label(self) -> &'static str;
    fn tone(self) -> Tone;
}

/// The badge for a [`Status`].
pub fn status_badge(status: impl Status) -> Element {
    rsx! { Badge { text: status.label(), tone: status.tone() } }
}
