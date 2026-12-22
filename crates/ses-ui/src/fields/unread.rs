//! The entries on a page that could not be read.
//!
//! An entry a person has committed (Enter, Tab, a click elsewhere) and that
//! cannot be read stops the whole sheet: results worked from the number it
//! was meant to replace would pass for an answer (aj, 2026-12-21: no "keep
//! the last good value"). Every number box under a page that keeps this
//! list ([`use_unread_inputs`]) puts itself on it, so tables and hand-built
//! pages stop too, not only inputs that keep expressions. Text still being
//! typed is not on it.

use std::collections::BTreeMap;

use dioxus::prelude::*;

/// One entry that could not be read.
#[derive(Debug, Clone, PartialEq)]
pub struct Unread {
    /// The input's label (a table cell's column).
    pub label: String,
    pub typed: String,
    pub why: String,
}

/// The unreadable entries of a page, by the element id of their box.
#[derive(Clone, Copy, PartialEq)]
pub struct UnreadInputs(Signal<BTreeMap<String, Unread>>);

impl UnreadInputs {
    /// The entries now, in the order the boxes were made.
    pub fn list(&self) -> Vec<(String, Unread)> {
        self.0.read().iter().map(|(id, u)| (id.clone(), u.clone())).collect()
    }

    /// Put box `id` on the list, or take it off. The page may be closing,
    /// and then there is no list to change.
    pub(super) fn put(mut self, id: &str, entry: Option<Unread>) {
        if self.0.try_peek().map_or(true, |now| now.get(id) == entry.as_ref()) {
            return;
        }
        if let Ok(mut all) = self.0.try_write() {
            match entry {
                Some(e) => all.insert(id.to_string(), e),
                None => all.remove(id),
            };
        }
    }
}

/// Keep the list of unreadable entries for the page: the one a component
/// above keeps, else a new one for everything below.
pub fn use_unread_inputs() -> UnreadInputs {
    let new = use_signal(BTreeMap::new);
    use_hook(|| try_consume_context::<UnreadInputs>().unwrap_or_else(|| provide_context(UnreadInputs(new))))
}

/// The page's list, for the part that shows its results. Boxes among the
/// results are not the sheet's inputs, so from here down they get a list of
/// their own.
pub fn use_unread_above() -> Option<UnreadInputs> {
    let own = use_signal(BTreeMap::new);
    use_hook(|| {
        let above = try_consume_context::<UnreadInputs>();
        provide_context(UnreadInputs(own));
        above
    })
}

/// "Opening (no value for `Lspan`)", for each entry.
pub fn unread_lines(entries: &[(String, Unread)]) -> Vec<String> {
    entries
        .iter()
        .map(|(_, u)| match u.label.trim() {
            "" => format!("\"{}\" ({})", u.typed, u.why),
            label => format!("{label} \"{}\" ({})", u.typed, u.why),
        })
        .collect()
}
