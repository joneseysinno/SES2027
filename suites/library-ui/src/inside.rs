//! What is inside the files: a small picture of each, and a search through
//! their words (ADR 0223).

use std::time::Duration;

use base64::Engine;
use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Button, Commands, EmptyState, EngineerInput, Pod, show, use_action, use_api, use_get};
use suite_library::client;
use suite_library::dto::*;
use suite_library::filetype;

use crate::editions::open_files;

const CSS: &str = r#"
.lib-thumb { width: 44px; height: 44px; object-fit: contain; display: block; background: #fff; border: 1px solid var(--line-soft); border-radius: 4px; }
.lib-thumb.large { width: 220px; height: 220px; }
div.lib-thumb { background: var(--row-hover); }
.lib-found { display: grid; grid-template-columns: 44px minmax(0, 1fr); gap: 10px; padding: 10px 0; border-bottom: 1px solid var(--line-soft); }
.lib-found p { margin: 2px 0; }
.lib-place { overflow-wrap: anywhere; font-size: 13px; }
.lib-place mark { background: var(--warn-bg, #fde68a); color: inherit; padding: 0 1px; }
"#;

/// Asked again so many times, each wait twice as long, while a file is read.
const ASKED: u32 = 7;

/// The small picture of an edition, or an empty box as large. A file just
/// added gets its picture a moment later.
#[component]
pub(crate) fn Thumb(edition: EditionDto, #[props(default)] large: bool) -> Element {
    let api = use_api();
    let id = edition.id;
    let read = edition.read.clone();
    let picture = use_resource(use_reactive!(|(id, read)| {
        let api = api.clone();
        async move {
            let mut read = read;
            for n in 0..ASKED {
                if !read.waiting {
                    break;
                }
                ses_ui::time::sleep(Duration::from_secs(1 << n)).await;
                read = api.get::<EditionDto>(&client::edition(id)).await.ok()?.read;
            }
            if !read.picture {
                return None;
            }
            let bytes = api.get_bytes(&client::picture(id)).await.ok()?;
            let media = if bytes.starts_with(&[0xFF, 0xD8]) { "jpeg" } else { "png" };
            Some(format!("data:image/{media};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
        }
    }));
    let class = if large { "lib-thumb large" } else { "lib-thumb" };
    let picture = picture.read().clone().flatten();
    rsx! {
        style { {CSS} }
        if let Some(src) = picture {
            img { class, src, alt: "" }
        } else if !large {
            div { class }
        }
    }
}

/// Search inside the files of a project, or of the library.
#[component]
pub(crate) fn SearchInside(project: Option<NodeRef>) -> Element {
    let mut asked = use_signal(String::new);
    rsx! {
        Pod { title: "Search inside files",
            EngineerInput { label: "Words", kind: "search", compact: true, class: "search", live: false,
                text: asked(),
                placeholder: "Words in the files, such as LUS28 uplift, then Enter",
                on_text: move |t: String| asked.set(t.trim().to_string()) }
            // A loop of one: other words are another search.
            for words in Some(asked()).filter(|w| !w.is_empty()) {
                Results { key: "{words}", project, words }
            }
        }
    }
}

#[component]
fn Results(project: Option<NodeRef>, words: String) -> Element {
    let answer = use_get::<SearchDto>(move || client::search(project, &words));
    show(answer, move |all| {
        rsx! {
            if all.waiting > 0 {
                p { class: "muted",
                    if all.waiting == 1 { "One file is still being read, so it may be missing here." }
                    else { "{all.waiting} files are still being read, so some may be missing here." }
                }
            }
            if all.found.is_empty() {
                EmptyState { message: "No file says that. Scans without text cannot be searched.".to_string() }
            }
            for found in all.found.iter().cloned() {
                Found { key: "{found.edition.id}", found }
            }
            if all.more {
                p { class: "muted", "There are more. Add a word to narrow them down." }
            }
        }
    })
}

#[component]
fn Found(found: FoundDto) -> Element {
    let api = use_api();
    let action = use_action();
    let project = ses_ui::use_project_scope().map(|p| p()).unwrap_or_default();
    let edition = found.edition.clone();
    let open = move |_| {
        let (api, e) = (api.clone(), edition.clone());
        action.run(async move { open_files(&e.filename, &e.label(), &e.set, async |n| client::open_edition(&api, e.id, n).await).await });
    };
    let more = found.pages - found.places.len();
    let pdf = found.edition.media == filetype::PDF;
    rsx! {
        div { class: "lib-found",
            Thumb { edition: found.edition.clone() }
            div {
                Commands {
                    strong { "{found.title}" }
                    span { class: "muted", "{found.edition.label()}" }
                    Button { small: true, busy: action.busy(), onclick: open, "Open" }
                    {action.error()}
                }
                for (n, place) in found.places.iter().enumerate() {
                    p { key: "{n}", class: "lib-place",
                        if let (Some(filing), true) = (found.filing, pdf && place.file.is_empty() && place.page > 0) {
                            Link { to: crate::sheet::path(&project, filing, place.page), "{at(place)}" }
                        } else {
                            span { class: "muted", "{at(place)}" }
                        }
                        " {place.before}"
                        mark { "{place.hit}" }
                        "{place.after}"
                    }
                }
                if more > 0 {
                    p { class: "muted", "and {more} more pages" }
                }
            }
        }
    }
}

/// Where a place is, in words.
fn at(place: &PlaceDto) -> String {
    let page = match (place.page, place.name.as_str()) {
        (0, "") => String::new(),
        (n, "") => format!("Page {n}"),
        (_, name) => name.to_string(),
    };
    [place.file.as_str(), &page].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_told_by_file_page_or_sheet() {
        let place = |file: &str, page, name: &str| at(&PlaceDto { file: file.into(), page, name: name.into(), before: String::new(), hit: String::new(), after: String::new() });
        assert_eq!(place("", 12, ""), "Page 12");
        assert_eq!(place("Refs/a.pdf", 2, ""), "Refs/a.pdf, Page 2");
        assert_eq!(place("", 1, "Loads"), "Loads");
        assert_eq!(place("", 0, ""), "");
    }
}
