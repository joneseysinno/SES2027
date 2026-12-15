//! A code citation shown in an engineer input or output disclosure.
//! Kept free of `ses-check` so the UI crate stays independent.

use dioxus::prelude::*;

/// One printed-source citation for the info body.
#[derive(Debug, Clone, PartialEq)]
pub struct Citation {
    pub source: String,
    pub loc: String,
    pub title: String,
    pub confirm: bool,
}

impl Citation {
    pub fn new(
        source: impl Into<String>,
        loc: impl Into<String>,
        title: impl Into<String>,
    ) -> Self {
        Self {
            source: source.into(),
            loc: loc.into(),
            title: title.into(),
            confirm: false,
        }
    }

    pub fn unconfirmed(
        source: impl Into<String>,
        loc: impl Into<String>,
        title: impl Into<String>,
    ) -> Self {
        Self {
            source: source.into(),
            loc: loc.into(),
            title: title.into(),
            confirm: true,
        }
    }
}

/// Shared info body: summary, restrictions, and citations. Empty blocks are omitted.
#[component]
pub(crate) fn EngineerInfoBody(
    summary: String,
    restrictions: String,
    refs: Vec<Citation>,
) -> Element {
    let has_summary = !summary.is_empty();
    let has_restrictions = !restrictions.is_empty();
    let has_refs = !refs.is_empty();
    if !has_summary && !has_restrictions && !has_refs {
        return rsx! {
            p { class: "eng-empty", "No additional information for this quantity." }
        };
    }
    rsx! {
        if has_summary {
            div { class: "eng-block",
                h5 { "Summary" }
                p { "{summary}" }
            }
        }
        if has_restrictions {
            div { class: "eng-block",
                h5 { "Restrictions" }
                p { "{restrictions}" }
            }
        }
        if has_refs {
            div { class: "eng-block",
                h5 { "Code references" }
                ul { class: "eng-refs",
                    for c in refs.iter() {
                        li {
                            span { class: "src", "{c.source}" }
                            span { class: "loc", "{c.loc}" if c.confirm { "†" } }
                            span { class: "title", "{c.title}" }
                        }
                    }
                }
            }
        }
    }
}
