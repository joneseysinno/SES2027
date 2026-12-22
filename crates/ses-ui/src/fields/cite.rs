//! A code citation shown in an engineer input or output disclosure.
//! Kept free of `ses-check` so the UI crate stays independent.

use dioxus::prelude::*;

use super::Choice;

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

/// A code table printed in an input's info part (IBC Table 601 beside the
/// construction-type pick): text cells, the picked row or column marked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InfoTable {
    /// `IBC 2024 Table 601`.
    pub cite: String,
    pub title: String,
    /// Still carries aj's `?`: printed with a "verify" mark.
    pub verify: bool,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub mark_rows: Vec<usize>,
    pub mark_col: Option<usize>,
    /// Footnotes.
    pub note: String,
}

#[component]
pub(crate) fn InfoTables(tables: Vec<InfoTable>) -> Element {
    rsx! {
        for (n, t) in tables.into_iter().enumerate() {
            div { key: "{n}", class: "eng-block eng-table",
                h5 {
                    "{t.cite}"
                    if t.verify { em { class: "eng-verify", " verify ?" } }
                }
                p { class: "eng-table-title", "{t.title}" }
                div { class: "eng-table-scroll",
                    table {
                        thead {
                            tr {
                                for (j, h) in t.head.iter().enumerate() {
                                    th { key: "{j}", class: if t.mark_col == Some(j) { "on" } else { "" }, "{h}" }
                                }
                            }
                        }
                        tbody {
                            for (i, r) in t.rows.iter().enumerate() {
                                tr { key: "{i}", class: if t.mark_rows.contains(&i) { "on" } else { "" },
                                    for (j, c) in r.iter().enumerate() {
                                        if j == 0 {
                                            th { key: "{j}", scope: "row", "{c}" }
                                        } else {
                                            td { key: "{j}", class: if t.mark_col == Some(j) { "on" } else { "" }, "{c}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !t.note.is_empty() {
                    p { class: "eng-table-note", "{t.note}" }
                }
            }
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

/// What each option of a dropdown means, the chosen one marked.
#[component]
pub(crate) fn InfoChoices(choices: Vec<Choice>, #[props(default)] chosen: String) -> Element {
    rsx! {
        div { class: "eng-block",
            h5 { "Choices" }
            dl { class: "eng-choices",
                for c in choices {
                    div { key: "{c.id}", class: if c.id == chosen { "on" } else { "" },
                        dt {
                            "{c.label}"
                            if c.id == chosen { em { " (chosen)" } }
                        }
                        dd { if c.about.is_empty() { "—" } else { "{c.about}" } }
                    }
                }
            }
        }
    }
}
