//! The office catalog: documents any project can file.

use dioxus::html::FileData;
use dioxus::prelude::*;
use ses_ports::client::ApiError;
use ses_ui::{
    Badge, Button, Commands, EmptyState, EngineerInput, Page, Pod, Table, Tone, files, reload,
    show, use_action, use_api, use_get,
};

use suite_library::client;
use suite_library::dto::*;

use crate::files::{matches_doc, media_of, send, size_of};

#[component]
pub fn LibraryPage() -> Element {
    let api = use_api();
    let action = use_action();
    let docs = use_get::<Vec<DocDto>>(|| client::docs(""));
    let mut title = use_signal(String::new);
    let mut tags = use_signal(String::new);
    let mut query = use_signal(String::new);
    let mut picked = use_signal(|| None::<FileData>);
    let sent = use_signal(|| None::<u64>);

    let mut read_files = move |list: Vec<FileData>| {
        if let Some(file) = list.into_iter().next() {
            picked.set(Some(file));
        }
    };

    let upload = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let Some(file) = picked.peek().clone() else {
                action.fail("Choose a file first.");
                return;
            };
            let name = file.name();
            let meta = UploadMeta {
                media: media_of(&name).to_string(),
                filename: name,
                title: title.peek().clone(),
                shared: true,
                tags: tags.peek().clone(),
                file_tags: String::new(),
                note: String::new(),
            };
            action.run(async move {
                let transfer = send(&api, &file, sent).await?;
                client::upload_shared(&api, &meta, &transfer).await?;
                picked.set(None);
                title.set(String::new());
                tags.set(String::new());
                reload(docs);
                Ok(())
            });
        }
    };

    rsx! {
        Page { title: "Documents",
            subtitle: "Manufacturer catalogs and other files live here once. A project files the same document instead of keeping its own copy.".to_string(),
            {action.error()}
            Pod { title: "Add a catalog",
                p { class: "muted", "Any kind of file, up to 1 GB. The file is shared, so any project can file it and size from its products." }
                EngineerInput { label: "Title", text: title(),
                    placeholder: "Uses the file name if you leave this blank",
                    on_text: move |t| title.set(t) }
                EngineerInput { label: "Tags", text: tags(),
                    placeholder: "Simpson, hanger",
                    on_text: move |t| tags.set(t) }
                Commands {
                    input { r#type: "file",
                        onchange: move |e| read_files(e.files()) }
                    if let Some(file) = picked() {
                        span { class: "muted", "{file.name()} · {size_of(file.size())}" }
                    }
                    if let Some(percent) = sent() {
                        span { class: "muted", "Sending, {percent}%" }
                    }
                    Button { primary: true, busy: action.busy(), onclick: upload, "Add to library" }
                }
            }
            Pod { title: "Library",
                EngineerInput { label: "Filter", kind: "search", compact: true, class: "search",
                    text: query(),
                    placeholder: "Tag, manufacturer, or file name",
                    on_text: move |t| query.set(t) }
                {show(docs, move |list| {
                    let q = query();
                    let shown: Vec<DocDto> = list.iter().filter(|d| matches_doc(d, &q)).cloned().collect();
                    if shown.is_empty() {
                        return rsx! { EmptyState { message: "No documents match.".to_string() } };
                    }
                    let api = api.clone();
                    rsx! {
                        Table {
                            head: rsx! { tr { th { "Document" } th { "Tags" } th { "Size" } th {} } },
                            body: rsx! {
                                for doc in shown {
                                    DocumentRow { key: "{doc.id}", doc: doc.clone(), api: api.clone() }
                                }
                            }
                        }
                    }
                })}
            }
        }
    }
}

#[component]
fn DocumentRow(doc: DocDto, api: ses_ui::ApiClient) -> Element {
    let action = use_action();
    let id = doc.id;
    let name = doc.filename.clone();
    let api_for_open = api.clone();
    let open = move |_| {
        let api = api_for_open.clone();
        let name = name.clone();
        action.run(async move {
            let bytes = client::open_doc(&api, id).await?;
            files::save_and_open("SES Files", &name, &bytes)
                .map_err(|message| ApiError { status: 0, message })?;
            Ok(())
        });
    };
    rsx! {
        tr {
            td { "{doc.title}" }
            td {
                if doc.shared {
                    Badge { text: "Shared".to_string(), tone: Tone::Info }
                    " "
                }
                "{doc.tags.join(\", \")}"
            }
            td { "{size_of(doc.byte_len)}" }
            td {
                Button { small: true, busy: action.busy(), onclick: open, "Open" }
                {action.error()}
            }
        }
    }
}
