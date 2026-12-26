//! The right edge of every page in a project (ADR 0229): what the open item
//! is, and what it is connected to in the other suites. The left edge and the
//! dock along the bottom belong to the suite; this belongs to the item, so it
//! is the same on every suite.
//!
//! The item is the one the page says is picked ([`ses_ui::Pick`]), else the
//! one in the page's address (an analysis sheet, an invoice, a file), else
//! the project. What it is and its links come from the graph
//! (`GET /api/graph/projects/{id}/around/{node}`): each suite describes its
//! own nodes, and a suite this person may not see says nothing.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ports::describe::{Around, NearLink, Tone};
use ses_ui::{Badge, Icon, use_api, use_doc_store, use_route_path};

/// How many of one suite's links are listed before "Show all".
const FEW: usize = 8;

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Properties,
    Connections,
}

impl Panel {
    const ALL: [Panel; 2] = [Panel::Properties, Panel::Connections];

    fn name(self) -> &'static str {
        match self {
            Panel::Properties => "Properties",
            Panel::Connections => "Connections",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Panel::Properties => "properties",
            Panel::Connections => "graph",
        }
    }
}

/// Which panel is open. Kept for the whole window: a new page makes this
/// again, and following a link should leave the panel open on the next item.
static PANEL: GlobalSignal<Option<Panel>> = Signal::global(|| None);

#[component]
pub fn Beside(project: ReadSignal<String>) -> Element {
    let api = use_api();
    let store = use_doc_store();
    let path = use_route_path();
    let panel = PANEL.signal();
    let item = ses_ui::use_pick()
        .and_then(|p| p.on(&path))
        .or_else(|| in_address(&path))
        .map(|n| n.to_string())
        .unwrap_or_else(|| project());
    let shown = panel().is_some();
    // Asked for only while a panel is open, and again after any save.
    let around = use_resource(use_reactive!(|(item, shown)| {
        let _ = store.changes();
        let api = api.clone();
        let project = project();
        async move {
            if !shown {
                return None;
            }
            Some(api.get::<Around>(&crate::paths::around(&project, &item)).await.map_err(|e| e.message))
        }
    }));

    let shut = || *PANEL.write() = None;
    let answer = around.read().clone().flatten();
    rsx! {
        div { class: "beside",
            div { class: "dk-rail r",
                for p in Panel::ALL {
                    button { key: "{p.name()}", r#type: "button",
                        class: if panel() == Some(p) { "on" } else { "" },
                        "aria-label": p.name(), "aria-expanded": "{panel() == Some(p)}",
                        onclick: move |_| *PANEL.write() = (panel() != Some(p)).then_some(p),
                        Icon { name: p.icon(), size: 28 }
                        span { class: "tip", {p.name()} }
                    }
                }
            }
            if let Some(p) = panel() {
                div { class: "beside-panel", role: "region", "aria-label": p.name(),
                    onkeydown: move |e| if e.key() == Key::Escape { shut() },
                    match answer {
                        None => rsx! { Head { title: p.name(), subtitle: "Asking the graph…", on_close: move |_| shut() } },
                        Some(Err(why)) => rsx! {
                            Head { title: p.name(), subtitle: "", on_close: move |_| shut() }
                            p { class: "muted", "The graph did not answer: {why}" }
                        },
                        Some(Ok(a)) => rsx! {
                            Head {
                                title: a.info.as_ref().map(|i| i.title.clone()).unwrap_or_else(|| p.name().to_string()),
                                subtitle: a.info.as_ref().map(|i| i.subtitle.clone()).unwrap_or_default(),
                                on_close: move |_| shut(),
                            }
                            match p {
                                Panel::Properties => rsx! { Properties { around: a } },
                                Panel::Connections => rsx! { Connections { key: "{a.node}", around: a } },
                            }
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn Head(title: String, subtitle: String, on_close: EventHandler<()>) -> Element {
    rsx! {
        div { class: "beside-head",
            div {
                h2 { "{title}" }
                if !subtitle.is_empty() { div { class: "sub", "{subtitle}" } }
            }
            button { r#type: "button", "aria-label": "Close", onclick: move |_| on_close.call(()), Icon { name: "close", size: 18 } }
        }
    }
}

#[component]
fn Properties(around: Around) -> Element {
    let Some(info) = around.info else {
        return rsx! { p { class: "muted", "No suite describes this yet." } };
    };
    rsx! {
        dl { class: "beside-facts",
            dt { "Kind" }
            dd { "{heading(&info.suite)}" }
            if let Some(b) = info.badge {
                dt { "Status" }
                dd { Badge { text: b.text, tone: tone(b.tone) } }
            }
            for (label , value) in info.facts.iter() {
                dt { "{label.replace(['_', '.'], \" \")}" }
                dd { "{value}" }
            }
            if let Some(w) = around.within.first().and_then(|w| w.info.as_ref()) {
                dt { "Part of" }
                dd { "{w.title}" }
            }
        }
    }
}

#[component]
fn Connections(around: Around) -> Element {
    let mut all = use_signal(|| false);
    let groups = by_suite(&around.links);
    if groups.is_empty() {
        return rsx! { p { class: "muted", "Nothing is linked to this yet." } };
    }
    rsx! {
        for (suite , links) in groups {
            section { key: "{suite}",
                h3 { "{heading(&suite)} · {links.len()}" }
                for l in links.iter().take(if all() { usize::MAX } else { FEW }) {
                    Row { key: "{l.edge.0}", link: l.clone() }
                }
                if !all() && links.len() > FEW {
                    button { r#type: "button", class: "beside-row", onclick: move |_| all.set(true),
                        span { "Show all {links.len()}" }
                    }
                }
            }
        }
    }
}

#[component]
fn Row(link: NearLink) -> Element {
    let nav = navigator();
    let info = link.other.info.clone();
    let title = info.as_ref().map(|i| i.title.clone()).unwrap_or_else(|| "Something no suite describes".into());
    let open = info.as_ref().and_then(|i| i.open.clone());
    let word = link.label.to_lowercase();
    rsx! {
        button { r#type: "button", class: "beside-row", disabled: open.is_none(),
            title: if open.is_some() { "Open it" } else { "" },
            onclick: move |_| {
                if let Some(to) = open.clone() {
                    nav.push(to);
                }
            },
            // Read from this item's side, with the word its suite declared.
            if link.outgoing {
                span { em { "{word} " } "{title}" }
            } else {
                span { "{title}" em { " {word} this" } }
            }
            if let Some(b) = info.and_then(|i| i.badge) { Badge { text: b.text, tone: tone(b.tone) } }
        }
    }
}

/// The item in a page's address: the last part of it that is a node, other
/// than the project's own.
fn in_address(path: &str) -> Option<NodeRef> {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    if parts.next() != Some("projects") {
        return None;
    }
    parts.skip(1).filter_map(|p| p.parse().ok()).last()
}

/// The links under the suite at their other end, the longest list last so the
/// short ones are not below a hundred files.
fn by_suite(links: &[NearLink]) -> Vec<(String, Vec<NearLink>)> {
    let mut out: Vec<(String, Vec<NearLink>)> = Vec::new();
    for l in links {
        let suite = l.other.info.as_ref().map(|i| i.suite.clone()).unwrap_or_default();
        match out.iter_mut().find(|(s, _)| *s == suite) {
            Some((_, v)) => v.push(l.clone()),
            None => out.push((suite, vec![l.clone()])),
        }
    }
    out.sort_by_key(|(_, v)| v.len());
    out
}

/// A suite's id as a heading. Its first letter is made a capital: the words
/// are the suites' own.
fn heading(suite: &str) -> String {
    let mut c = suite.chars();
    match c.next() {
        Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
        None => "Other".into(),
    }
}

fn tone(t: Tone) -> ses_ui::Tone {
    match t {
        Tone::Good => ses_ui::Tone::Ok,
        Tone::Warn => ses_ui::Tone::Warn,
        Tone::Bad => ses_ui::Tone::Bad,
        Tone::Busy => ses_ui::Tone::Info,
        Tone::Neutral => ses_ui::Tone::Neutral,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_ports::EdgeId;
    use ses_ports::describe::{Near, NodeInfo};

    #[test]
    fn the_item_is_the_last_node_in_the_address() {
        let (p, r) = (NodeRef::new(1, 7), NodeRef::new(2, 9));
        assert_eq!(in_address(&format!("/projects/{p}")), None);
        assert_eq!(in_address(&format!("/projects/{p}/plan")), None);
        assert_eq!(in_address(&format!("/projects/{p}/engineering/wood.beam")), None);
        assert_eq!(in_address(&format!("/projects/{p}/engineering/runs/{r}")), Some(r));
        assert_eq!(in_address(&format!("/projects/{p}/files/{r}?page=3")), Some(r));
        assert_eq!(in_address(&format!("/invoices/{r}")), None);
    }

    #[test]
    fn links_are_under_their_suite_and_the_long_list_is_last() {
        let link = |n: u128, suite: &str| NearLink {
            edge: EdgeId(n),
            kind: "k".into(),
            label: "On".into(),
            outgoing: false,
            other: Near { node: NodeRef::new(3, n), info: Some(NodeInfo::new(format!("n{n}"), suite)) },
        };
        let got = by_suite(&[link(1, "files"), link(2, "files"), link(3, "billing")]);
        assert_eq!(got.iter().map(|(s, v)| (s.as_str(), v.len())).collect::<Vec<_>>(), [("billing", 1), ("files", 2)]);
        assert_eq!(heading("billing"), "Billing");
    }
}
