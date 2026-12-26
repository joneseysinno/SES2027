//! The list of a project's files: folders, dropping files on it, and putting
//! several in a folder at once.

use dioxus::html::{FileData, HasFileData as _};
use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Button, Commands, EmptyState, EngineerInput, Icon, Pod, Table, TextEntry, use_action, use_api};
use suite_library::dto::*;
use suite_library::{client, folder};

use crate::files::{FileRow, matches_file};
use crate::uploads::{UploadPanel, use_uploads};

const CSS: &str = r#"
.lib-drop.over { outline: 2px dashed var(--accent); outline-offset: -2px; border-radius: 10px; background: var(--info-tint); }
.lib-pick { display: inline-flex; gap: 8px; }
.lib-tools { margin-bottom: 10px; }
.lib-pick input { display: none; }
.lib-crumbs { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; margin: 10px 0; }
.lib-crumbs .chip { font-size: 13px; }
.lib-uploads { border: 1px solid var(--line-soft); border-radius: 8px; padding: 8px 12px; margin: 10px 0; }
.lib-uploads .chips { margin: 8px 0; }
.lib-uploads p { margin: 4px 0; overflow-wrap: anywhere; }
.lib-ask { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin: 6px 0; }
.lib-move { position: sticky; bottom: 0; background: var(--card); box-shadow: 0 -4px 12px rgb(0 0 0 / 8%); }
th.lib-narrow { width: 1%; }
tr.lib-folder td { cursor: pointer; font-weight: 600; }
"#;

/// A folder as it was typed, tidied. The server has the last word.
fn tidy(typed: &str) -> String {
    typed.split(['/', '\\']).map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/")
}

/// Which box is open above the list.
#[derive(Clone, Copy, PartialEq)]
enum Typing {
    None,
    NewFolder,
    Rename,
}

/// Files and folders dropped anywhere in here go to the project, in the open
/// folder.
#[component]
pub(crate) fn DropZone(project: NodeRef, list: FileList, open: Signal<String>, children: Element) -> Element {
    let uploads = use_uploads();
    let mut over = use_signal(|| false);
    if !list.can_work {
        return children;
    }
    rsx! {
        div { class: if over() { "lib-drop over" } else { "lib-drop" },
            ondragover: move |e| {
                e.prevent_default();
                if !*over.peek() { over.set(true); }
            },
            ondragleave: move |_| over.set(false),
            ondrop: move |e| {
                e.prevent_default();
                over.set(false);
                uploads.take(project, &open.peek(), &e.files(), &list);
            },
            {children}
        }
    }
}

#[component]
pub(crate) fn FilesPod(
    project: NodeRef,
    list: FileList,
    /// The open folder.
    open: Signal<String>,
    selected: Option<NodeRef>,
    on_select: EventHandler<NodeRef>,
    on_changed: EventHandler<()>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let uploads = use_uploads();
    let mut query = use_signal(String::new);
    let mut round = use_signal(|| 0u32);
    let mut chosen = use_signal(Vec::<NodeRef>::new);
    let mut typed = use_signal(String::new);
    let mut typing = use_signal(|| Typing::None);
    let at = open();
    let q = query();
    let can_work = list.can_work;

    // Words look in every folder. Without any, the open folder is shown.
    let everywhere = !q.trim().is_empty();
    let shown: Vec<ProjectFile> = list
        .files
        .iter()
        .filter(|f| if everywhere { matches_file(f, &q) } else { folder::same(&f.folder, &at) })
        .cloned()
        .collect();
    let folders = if everywhere { vec![] } else { folder::inside(list.files.iter().map(|f| f.folder.as_str()), &at) };
    let mut all_folders: Vec<String> = Vec::new();
    for f in &list.files {
        if !f.folder.is_empty() && !all_folders.iter().any(|have| folder::same(have, &f.folder)) {
            all_folders.push(f.folder.clone());
        }
    }
    all_folders.sort_by_key(|f| f.to_lowercase());
    // Only what is on the screen can be moved.
    let picked: Vec<NodeRef> = shown.iter().map(|f| f.filing).filter(|id| chosen.read().contains(id)).collect();
    let moving = picked.len();
    let nowhere = tidy(&typed.read()).is_empty();
    let all_picked = !shown.is_empty() && picked.len() == shown.len();
    let ids: Vec<NodeRef> = shown.iter().map(|f| f.filing).collect();
    let is_there = at.is_empty() || list.files.iter().any(|f| folder::below(&f.folder, &at).is_some());

    let taken = list.clone();
    let take = use_callback(move |picked: Vec<FileData>| {
        if !picked.is_empty() {
            uploads.take(project, &open.peek(), &picked, &taken);
            round += 1;
        }
    });
    let mut go = move |to: String| {
        open.set(to);
        chosen.set(Vec::new());
        typing.set(Typing::None);
        typed.set(String::new());
        query.set(String::new());
    };
    let move_api = api.clone();
    let move_them = use_callback(move |files: Vec<NodeRef>| {
        let (api, body) = (move_api.clone(), MoveFiles { files, to: typed.peek().clone() });
        action.run(async move {
            client::move_files(&api, project, &body).await?;
            chosen.set(Vec::new());
            typed.set(String::new());
            on_changed.call(());
            Ok(())
        });
    });
    let rename = move |_| {
        let (api, body) = (api.clone(), MoveFolder { from: open.peek().clone(), to: tidy(&typed.peek()) });
        action.run(async move {
            client::move_folder(&api, project, &body).await?;
            go(body.to);
            on_changed.call(());
            Ok(())
        });
    };
    let make = move |_| {
        let name = tidy(&typed.peek());
        if name.is_empty() {
            return action.fail("Type a name for the folder.");
        }
        action.clear();
        go(folder::join(&open.peek(), &name));
    };

    let mut path = String::new();
    let crumbs: Vec<(String, String)> = at
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| {
            path = folder::join(&path, part);
            (part.to_string(), path.clone())
        })
        .collect();

    rsx! {
        style { {CSS} }
        Pod { title: "This project",
            div { class: "lib-tools",
                if can_work {
                    // The page's dock: made here, where the open folder is.
                    div { class: "page-dock",
                        Commands {
                            for round in [round()] {
                                span { key: "{round}", class: "lib-pick",
                                    label { class: "btn primary", Icon { name: "plus" } "Add files"
                                        input { r#type: "file", multiple: true, onchange: move |e| take.call(e.files()) }
                                    }
                                    label { class: "btn", Icon { name: "import" } "Add a folder"
                                        input { r#type: "file", directory: true, onchange: move |e| take.call(e.files()) }
                                    }
                                }
                            }
                            Button { icon: "folder", onclick: move |_| {
                                typed.set(String::new());
                                typing.set(if *typing.peek() == Typing::NewFolder { Typing::None } else { Typing::NewFolder });
                            }, "New folder" }
                            if !at.is_empty() && is_there {
                                Button { icon: "file", onclick: move |_| {
                                    typed.set(open.peek().clone());
                                    typing.set(if *typing.peek() == Typing::Rename { Typing::None } else { Typing::Rename });
                                }, "Rename folder" }
                            }
                        }
                    }
                    span { class: "muted",
                        "Drop files and whole folders here, or use Add files below. They go in "
                        if at.is_empty() { "this list" } else { "{at}" }
                        "."
                    }
                }
                {action.error()}
                if typing() != Typing::None {
                    div { class: "lib-uploads",
                        if typing() == Typing::NewFolder {
                            TextEntry { label: "New folder", text: typed(), placeholder: "Vendor", on_text: move |t| typed.set(t) }
                            Commands { Button { small: true, primary: true, onclick: make, "Open it" } }
                        } else {
                            TextEntry { label: "Folder", text: typed(), placeholder: "Vendor/Simpson", on_text: move |t| typed.set(t) }
                            p { class: "muted", "All that is in it goes along. A / puts it in another folder." }
                            Commands { Button { small: true, primary: true, busy: action.busy(), onclick: rename, "Rename" } }
                        }
                    }
                }
                UploadPanel { project }
            }
            EngineerInput { label: "Filter", kind: "search", compact: true, class: "search",
                text: query(),
                placeholder: "Tag, manufacturer, file name or folder",
                on_text: move |t| query.set(t) }
            if !everywhere && !at.is_empty() {
                div { class: "lib-crumbs",
                    button { class: "chip", r#type: "button", onclick: move |_| go(String::new()), "All files" }
                    for (name, to) in crumbs {
                        span { key: "{to}", " / "
                            button { class: if to == at { "chip active" } else { "chip" }, r#type: "button",
                                onclick: move |_| go(to.clone()), "{name}" }
                        }
                    }
                }
            }
            if shown.is_empty() && folders.is_empty() {
                EmptyState { message: if everywhere { "No files match.".to_string() }
                    else if at.is_empty() { "No files yet.".to_string() }
                    else { "This folder is empty. It is kept once a file is in it.".to_string() } }
            } else {
                Table {
                    head: rsx! { tr {
                        th { class: "lib-narrow",
                            if can_work && !ids.is_empty() {
                                input { r#type: "checkbox", checked: all_picked, title: "All that are shown",
                                    onchange: move |e| chosen.set(if e.checked() { ids.clone() } else { Vec::new() }) }
                            }
                        }
                        th { class: "lib-narrow" } th { "Document" } th { "Edition" } th { "Tags" } th { "Type" } th {}
                    } },
                    body: rsx! {
                        for (name, count) in folders {
                            {
                                let to = folder::join(&at, &name);
                                rsx! {
                                    tr { key: "folder {name}", class: "lib-folder", onclick: move |_| go(to.clone()),
                                        td {} td { "📁" } td { "{name}" }
                                        td { colspan: "4", class: "muted", if count == 1 { "1 file" } else { "{count} files" } }
                                    }
                                }
                            }
                        }
                        for file in shown {
                            FileRow {
                                key: "{file.filing}",
                                file: file.clone(),
                                selected: selected == Some(file.filing),
                                on_select: move |_| on_select.call(file.filing),
                                show_folder: everywhere,
                                checked: can_work.then(|| chosen.read().contains(&file.filing)),
                                on_check: move |on| {
                                    let mut now = chosen.write();
                                    now.retain(|id| *id != file.filing);
                                    if on {
                                        now.push(file.filing);
                                    }
                                },
                            }
                        }
                    }
                }
            }
            // Below the list, so that ticking a file moves nothing under the hand.
            if !picked.is_empty() && can_work {
                div { class: "lib-uploads lib-move",
                    TextEntry { label: "Folder", text: typed(), placeholder: "Vendor/Simpson. Leave blank for none", on_text: move |t| typed.set(t) }
                    div { class: "chips",
                        for name in all_folders {
                            button { key: "{name}", class: "chip", r#type: "button", onclick: move |_| typed.set(name.clone()), "{name}" }
                        }
                    }
                    Commands {
                        Button { small: true, primary: true, busy: action.busy(), onclick: move |_| move_them.call(picked.clone()),
                            if nowhere { "Take out of the folder" }
                            else if moving == 1 { "Move 1 file" }
                            else { "Move {moving} files" }
                        }
                        Button { small: true, onclick: move |_| chosen.set(Vec::new()), "Choose none" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_typed_folder_is_tidied() {
        assert_eq!(super::tidy(" Vendor \\ Simpson//2024/ "), "Vendor/Simpson/2024");
        assert_eq!(super::tidy(" / "), "");
    }
}
