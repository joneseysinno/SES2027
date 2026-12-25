//! A project's files: what it has filed, and the products those documents state.

use dioxus::html::FileData;
use dioxus::prelude::*;
use ses_ports::client::ApiError;
use ses_ports::{CatalogProduct, NodeRef};
use ses_ui::{
    Badge, Banner, Button, Commands, ConfirmButton, Doc, DocSpec, EmptyState, EngineerInput, Page,
    Pod, Stored, Table, Tone, files, reload, show, use_action, use_api, use_doc, use_doc_form,
    use_get,
};

use suite_library::client;
use suite_library::dto::*;
use suite_library::filter::query_matches;
use suite_library::keys;

/// Send a picked file and answer its transfer. `sent` shows the percentage.
pub(crate) async fn send(api: &ses_ui::ApiClient, file: &FileData, mut sent: Signal<Option<u64>>) -> Result<String, ApiError> {
    let size = file.size();
    sent.set(Some(0));
    let done = client::send_file(
        api,
        size,
        async |offset, len| {
            files::read_piece(file, offset, len).await.map_err(|message| ApiError { status: 0, message })
        },
        ses_ui::time::sleep,
        |held| sent.set(Some(held * 100 / size.max(1))),
    )
    .await;
    sent.set(None);
    done
}

pub(crate) fn media_of(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "tif" | "tiff" => "image/tiff",
        "heic" => "image/heic",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "doc" => "application/msword",
        "xls" => "application/vnd.ms-excel",
        "dwg" => "image/vnd.dwg",
        "dxf" => "image/vnd.dxf",
        "ifc" => "application/x-step",
        "eml" => "message/rfc822",
        "msg" => "application/vnd.ms-outlook",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

pub(crate) fn size_of(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub(crate) fn matches_doc(doc: &DocDto, query: &str) -> bool {
    let hay = format!("{} {} {}", doc.title, doc.filename, doc.tags.join(" "));
    query_matches(&hay, query)
}

fn matches_file(file: &ProjectFile, query: &str) -> bool {
    let hay = format!(
        "{} {} {} {} {}",
        file.doc.title,
        file.doc.filename,
        file.note,
        file.doc.tags.join(" "),
        file.tags.join(" ")
    );
    query_matches(&hay, query)
}

fn filing_spec(id: NodeRef) -> DocSpec<FilingDraft> {
    DocSpec::new(
        move |api| async move {
            let file: ProjectFile = api.get(&client::filing(id)).await?;
            Ok(Stored {
                revision: file.version,
                doc: FilingDraft {
                    tags: file.tags.join(", "),
                    note: file.note,
                },
            })
        },
        move |api, draft, version| async move {
            let file = client::update_filing(&api, id, version, &draft).await?;
            Ok(Stored {
                revision: file.version,
                doc: FilingDraft {
                    tags: file.tags.join(", "),
                    note: file.note,
                },
            })
        },
    )
}

fn doc_spec(id: NodeRef) -> DocSpec<DocDraft> {
    DocSpec::new(
        move |api| async move {
            let doc: DocDto = api.get(&client::doc(id)).await?;
            Ok(Stored {
                revision: doc.version,
                doc: DocDraft {
                    title: doc.title,
                    tags: doc.tags.join(", "),
                    shared: doc.shared,
                },
            })
        },
        move |api, draft, version| async move {
            let doc = client::update_doc(&api, id, version, &draft).await?;
            Ok(Stored {
                revision: doc.version,
                doc: DocDraft {
                    title: doc.title,
                    tags: doc.tags.join(", "),
                    shared: doc.shared,
                },
            })
        },
    )
}

#[component]
pub fn ProjectFilesPage(id: ReadSignal<String>) -> Element {
    let api = use_api();
    let action = use_action();
    let files_of = use_get::<FileList>(move || client::project_files(id()));
    let mut query = use_signal(String::new);
    let mut generation = use_signal(|| 0u64);
    let mut selected = use_signal(|| None::<NodeRef>);
    let mut title = use_signal(String::new);
    let mut library_tags = use_signal(String::new);
    let mut file_tags = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut shared = use_signal(|| false);
    let mut picked = use_signal(|| None::<FileData>);
    let sent = use_signal(|| None::<u64>);

    let Ok(project) = id().parse::<NodeRef>() else {
        return rsx! {
            BannerMissing {}
        };
    };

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
                shared: shared(),
                tags: library_tags.peek().clone(),
                file_tags: file_tags.peek().clone(),
                note: note.peek().clone(),
            };
            action.run(async move {
                let transfer = send(&api, &file, sent).await?;
                let filed = client::upload_to_project(&api, project, &meta, &transfer).await?;
                picked.set(None);
                title.set(String::new());
                library_tags.set(String::new());
                file_tags.set(String::new());
                note.set(String::new());
                selected.set(Some(filed.filing));
                let next = *generation.peek() + 1;
                generation.set(next);
                reload(files_of);
                Ok(())
            });
        }
    };

    rsx! {
        Page { title: "Files",
            subtitle: "Documents filed on this project. A shared catalog is the same file on every project that uses it. Tags narrow the list.".to_string(),
            {action.error()}
            {show(files_of, move |list| {
                let q = query();
                let shown: Vec<ProjectFile> = list.files.iter().filter(|f| matches_file(f, &q)).cloned().collect();
                let open = selected().and_then(|id| list.files.iter().find(|f| f.filing == id).cloned());
                let filed: Vec<NodeRef> = list.files.iter().map(|f| f.doc.id).collect();
                rsx! {
                    Pod { title: "Add a file",
                        p { class: "muted", "Any kind of file, up to 1 GB. Leave the catalog box unchecked and the file stays on this project. Check it when other projects should be able to file the same one." }
                        if list.can_work {
                            EngineerInput { label: "Title", text: title(),
                                placeholder: "Uses the file name if you leave this blank",
                                on_text: move |t| title.set(t) }
                            EngineerInput { label: "Library tags", text: library_tags(),
                                placeholder: "Simpson, hanger",
                                on_text: move |t| library_tags.set(t) }
                            EngineerInput { label: "Project tags", text: file_tags(),
                                placeholder: "roof, bid set",
                                on_text: move |t| file_tags.set(t) }
                            EngineerInput { label: "Note", text: note(),
                                on_text: move |t| note.set(t) }
                            label { class: "field",
                                input { r#type: "checkbox", checked: shared(),
                                    onchange: move |e| shared.set(e.checked()) }
                                " Every project can file this"
                            }
                            Commands {
                                input { r#type: "file",
                                    onchange: move |e| read_files(e.files()) }
                                if let Some(file) = picked() {
                                    span { class: "muted", "{file.name()} · {size_of(file.size())}" }
                                }
                                if let Some(percent) = sent() {
                                    span { class: "muted", "Sending, {percent}%" }
                                }
                                Button { primary: true, busy: action.busy(), onclick: upload, "Add to this project" }
                            }
                        } else {
                            p { class: "muted", "You can read this project's files." }
                        }
                    }
                    Pod { title: "This project",
                        EngineerInput { label: "Filter", kind: "search", compact: true, class: "search",
                            text: query(),
                            placeholder: "Tag, manufacturer, or file name",
                            on_text: move |t| query.set(t) }
                        if shown.is_empty() {
                            EmptyState { message: "No files match.".to_string() }
                        } else {
                            Table {
                                head: rsx! { tr { th { "Document" } th { "Tags" } th { "Size" } th {} } },
                                body: rsx! {
                                    for file in shown {
                                        FileRow {
                                            key: "{file.filing}",
                                            file: file.clone(),
                                            selected: selected() == Some(file.filing),
                                            on_select: move |_| selected.set(Some(file.filing)),
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if list.can_work {
                        CatalogPick {
                            generation,
                            filed,
                            project,
                            on_filed: move |filing| {
                                selected.set(Some(filing));
                                let next = *generation.peek() + 1;
                                generation.set(next);
                                reload(files_of);
                            },
                        }
                    }
                    if let Some(file) = open {
                        FileDetail {
                            key: "{file.filing}",
                            file,
                            can_work: list.can_work,
                            on_changed: move |_| reload(files_of),
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn BannerMissing() -> Element {
    rsx! { Page { title: "Files",
        Banner { tone: Tone::Bad, message: "That project address is not valid.".to_string() }
    } }
}

#[component]
fn FileRow(file: ProjectFile, selected: bool, on_select: EventHandler<()>) -> Element {
    let label = if selected { "Open" } else { "Details" };
    let project = ses_ui::use_project_scope().map(|p| p()).unwrap_or_default();
    rsx! {
        tr {
            td { "{file.doc.title}" }
            td {
                if file.doc.shared {
                    Badge { text: "Shared".to_string(), tone: Tone::Info }
                    " "
                }
                "{file.tags.join(\", \")}"
                if !file.doc.tags.is_empty() {
                    span { class: "muted", " · {file.doc.tags.join(\", \")}" }
                }
            }
            td { "{size_of(file.doc.byte_len)}" }
            td {
                if file.doc.media == "application/pdf" {
                    Link { class: "btn small primary", to: crate::sheet::path(&project, file.filing), "Mark up" }
                    " "
                }
                Button { small: true, primary: selected, onclick: move |_| on_select.call(()),
                    "{label}"
                }
            }
        }
    }
}

#[component]
fn CatalogPick(
    generation: Signal<u64>,
    filed: Vec<NodeRef>,
    project: NodeRef,
    on_filed: EventHandler<NodeRef>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut tags = use_signal(String::new);
    let catalog = use_get::<Vec<DocDto>>(move || {
        let _ = generation();
        client::docs("")
    });
    rsx! {
        Pod { title: "File a library document",
            p { class: "muted", "The same bytes stay in the library. This project gets its own tags." }
            {action.error()}
            EngineerInput { label: "Project tags", text: tags(),
                placeholder: "roof",
                on_text: move |t| tags.set(t) }
            {show(catalog, move |docs| {
                let available: Vec<DocDto> = docs.iter().filter(|d| !filed.contains(&d.id)).cloned().collect();
                if available.is_empty() {
                    return rsx! { EmptyState { message: "Every library document you can see is already filed here.".to_string() } };
                }
                let api = api.clone();
                let tags = tags();
                rsx! {
                    Table {
                        head: rsx! { tr { th { "Document" } th { "Tags" } th {} } },
                        body: rsx! {
                            for doc in available {
                                FileExisting {
                                    key: "{doc.id}",
                                    doc: doc.clone(),
                                    api: api.clone(),
                                    project,
                                    tags: tags.clone(),
                                    on_filed,
                                }
                            }
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn FileExisting(
    doc: DocDto,
    api: ses_ui::ApiClient,
    project: NodeRef,
    tags: String,
    on_filed: EventHandler<NodeRef>,
) -> Element {
    let action = use_action();
    let id = doc.id;
    let api_for_file = api.clone();
    let file_it = move |_| {
        let api = api_for_file.clone();
        let tags = tags.clone();
        action.run(async move {
            let filed = client::file_on(
                &api,
                project,
                &FileOn {
                    doc: id,
                    tags,
                    note: String::new(),
                },
            )
            .await?;
            on_filed.call(filed.filing);
            Ok(())
        });
    };
    rsx! {
        tr {
            td { "{doc.title}" }
            td { "{doc.tags.join(\", \")}" }
            td { Button { small: true, busy: action.busy(), onclick: file_it, "File here" } }
        }
    }
}

#[component]
fn FileDetail(file: ProjectFile, can_work: bool, on_changed: EventHandler<()>) -> Element {
    let filing = use_doc(Some(keys::filing(file.filing)), move || {
        filing_spec(file.filing)
    });
    let document = use_doc(Some(keys::doc(file.doc.id)), move || doc_spec(file.doc.id));
    let Some(filing) = filing else { return rsx! {} };
    let Some(document) = document else {
        return rsx! {};
    };
    let revision = filing.revision();
    let mut seen = use_signal(|| None::<u64>);
    use_effect(use_reactive!(|revision| {
        let before = *seen.peek();
        seen.set(Some(revision));
        if before.is_some() && before != Some(revision) {
            on_changed.call(());
        }
    }));
    let api = use_api();
    let action = use_action();
    let name = file.doc.filename.clone();
    let doc_id = file.doc.id;
    let api_for_open = api.clone();
    let open = move |_| {
        let api = api_for_open.clone();
        let name = name.clone();
        action.run(async move {
            let bytes = client::open_doc(&api, doc_id).await?;
            files::save_and_open("SES Files", &name, &bytes)
                .map_err(|message| ApiError { status: 0, message })?;
            Ok(())
        });
    };
    let filing_id = file.filing;
    let api_for_unfile = api.clone();
    let unfile = move |_| {
        let api = api_for_unfile.clone();
        let version = filing.revision();
        action.run(async move {
            client::unfile(&api, filing_id, version).await?;
            on_changed.call(());
            Ok(())
        });
    };
    rsx! {
        Pod { title: file.doc.title.clone(),
            Commands {
                Button { small: true, busy: action.busy(), onclick: open, "Open original" }
                if can_work {
                    ConfirmButton { label: "Remove from project".to_string(),
                        confirm_label: "Remove".to_string(),
                        prompt: Some("The library keeps the file. This project stops listing it.".to_string()),
                        danger: true, small: true, busy: action.busy(),
                        on_confirm: unfile }
                }
                {action.error()}
            }
            p { class: "muted", "{file.doc.filename} · {size_of(file.doc.byte_len)}" }
            if can_work {
                h3 { "On this project" }
                {filing.status_bar()}
                if filing.get().is_some() {
                    FilingFields { doc: filing }
                }
            }
            if file.doc.can_edit {
                h3 { "In the library" }
                {document.status_bar()}
                if document.get().is_some() {
                    DocFields { doc: document }
                }
            }
            Products { doc_id, can_edit: file.doc.can_edit }
        }
    }
}

#[component]
fn FilingFields(doc: Doc<FilingDraft>) -> Element {
    let mut form = use_doc_form(doc);
    rsx! {
        EngineerInput { label: "Project tags", text: form.value.read().tags.clone(),
            placeholder: "roof, bid set",
            on_text: move |t| form.value.write().tags = t,
            on_commit: move |_| form.commit() }
        EngineerInput { label: "Note", text: form.value.read().note.clone(), multiline: true,
            on_text: move |t| form.value.write().note = t,
            on_commit: move |_| form.commit() }
    }
}

#[component]
fn DocFields(doc: Doc<DocDraft>) -> Element {
    let mut form = use_doc_form(doc);
    rsx! {
        EngineerInput { label: "Title", text: form.value.read().title.clone(),
            on_text: move |t| form.value.write().title = t,
            on_commit: move |_| form.commit() }
        EngineerInput { label: "Library tags", text: form.value.read().tags.clone(),
            placeholder: "Simpson, hanger",
            on_text: move |t| form.value.write().tags = t,
            on_commit: move |_| form.commit() }
        label { class: "field",
            input { r#type: "checkbox", checked: form.value.read().shared,
                onchange: move |e| {
                    form.value.write().shared = e.checked();
                    form.commit();
                } }
            " Every project can file this"
        }
    }
}

#[component]
fn Products(doc_id: NodeRef, can_edit: bool) -> Element {
    let api = use_api();
    let action = use_action();
    let products = use_get::<Vec<CatalogProduct>>(move || client::doc_products(doc_id));
    let mut designation = use_signal(String::new);
    let mut kind = use_signal(String::new);
    let mut page = use_signal(String::new);
    let mut lines = use_signal(String::new);

    let add = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let quantities = match parse_quantities(&lines.peek().clone()) {
                Ok(q) => q,
                Err(message) => {
                    action.fail(message);
                    return;
                }
            };
            let body = ProductBody {
                designation: designation.peek().clone(),
                page: page.peek().clone(),
                kind: kind.peek().clone(),
                quantities,
            };
            action.run(async move {
                client::create_product(&api, doc_id, &body).await?;
                designation.set(String::new());
                kind.set(String::new());
                page.set(String::new());
                lines.set(String::new());
                reload(products);
                Ok(())
            });
        }
    };

    rsx! {
        h3 { "Products for sizing" }
        p { class: "muted", "A member check reads these numbers from the library. Open the original when you need the sheet they came from." }
        {action.error()}
        {show(products, |list| {
            if list.is_empty() {
                rsx! { EmptyState { message: "No products recorded on this document yet.".to_string() } }
            } else {
                rsx! {
                    Table {
                        head: rsx! { tr { th { "Designation" } th { "Kind" } th { "Page" } th { "Quantities" } th {} } },
                        body: rsx! {
                            for product in list.iter() {
                                ProductRow { key: "{product.id}", product: product.clone(), can_edit, api: api.clone(),
                                    on_removed: move |_| reload(products) }
                            }
                        }
                    }
                }
            }
        })}
        if can_edit {
            EngineerInput { label: "Designation", text: designation(),
                placeholder: "TJI 230",
                on_text: move |t| designation.set(t) }
            EngineerInput { label: "Kind", text: kind(),
                placeholder: "member/joist",
                on_text: move |t| kind.set(t) }
            EngineerInput { label: "Page", text: page(),
                placeholder: "42",
                on_text: move |t| page.set(t) }
            EngineerInput { label: "Quantities", text: lines(), multiline: true,
                placeholder: "depth 9.5 in\nmoment 4000 lb-ft",
                on_text: move |t| lines.set(t) }
            Commands {
                Button { small: true, primary: true, busy: action.busy(), onclick: add, "Add product" }
            }
        }
    }
}

#[component]
fn ProductRow(
    product: CatalogProduct,
    can_edit: bool,
    api: ses_ui::ApiClient,
    on_removed: EventHandler<()>,
) -> Element {
    let action = use_action();
    let id = product.id;
    let version = product.version;
    let api_for_remove = api.clone();
    let remove = move |_| {
        let api = api_for_remove.clone();
        action.run(async move {
            client::delete_product(&api, id, version).await?;
            on_removed.call(());
            Ok(())
        });
    };
    let numbers = product
        .quantities
        .iter()
        .map(|q| format!("{} {} {}", q.name, q.amount, q.unit))
        .collect::<Vec<_>>()
        .join(", ");
    rsx! {
        tr {
            td { "{product.designation}" }
            td { "{product.kind}" }
            td { "{product.page}" }
            td { "{numbers}" }
            td {
                if can_edit {
                    Button { small: true, danger: true, busy: action.busy(), onclick: remove, "Remove" }
                }
            }
        }
    }
}

fn parse_quantities(text: &str) -> Result<Vec<QuantityInput>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        let Some(amount) = parts.next() else {
            return Err(format!("Line {}: {name} needs a number", n + 1));
        };
        let unit = parts.next().unwrap_or("").to_string();
        if parts.next().is_some() {
            return Err(format!(
                "{name}: write \"name number unit\", with one unit such as lb-ft"
            ));
        }
        out.push(QuantityInput {
            name: name.to_string(),
            amount: amount.to_string(),
            unit,
        });
    }
    Ok(out)
}
