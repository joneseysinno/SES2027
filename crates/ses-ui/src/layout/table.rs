use dioxus::prelude::*;

use crate::{EmptyState, TotalLine};

/// A table with an empty state and an optional total line.
#[component]
pub fn Table(
    head: Element,
    body: Element,
    #[props(default)] empty: bool,
    #[props(default = "Nothing here.".to_string())] empty_message: String,
    #[props(default)] total: Option<String>,
) -> Element {
    if empty {
        return rsx! { EmptyState { message: empty_message } };
    }
    rsx! {
        table {
            thead { {head} }
            tbody { {body} }
        }
        if let Some(text) = total {
            TotalLine { text }
        }
    }
}
