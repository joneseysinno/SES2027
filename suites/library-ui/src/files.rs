//! A project's files: what it has filed, and the products those documents state.

use dioxus::prelude::*;
use ses_ports::{CatalogProduct, NodeRef};
use ses_ui::{
    Badge, Banner, Button, Commands, ConfirmButton, Doc, DocSpec, EmptyState, EngineerInput, Page,
    Pod, Stored, Table, Tone, reload, show, use_action, use_api, use_doc, use_doc_form, use_doc_store,
    use_get, use_principal,
};

use suite_library::client;
use suite_library::dto::*;
use suite_library::filter::query_matches;
use suite_library::keys;

use crate::cited::Uses;
use crate::editing::use_editing;
use crate::editions::{EditionForm, EditionList, SendTo, open_files};
use crate::inside::{SearchInside, Thumb};
use crate::list::{DropZone, FilesPod};
use crate::pick::{FilePicker, SetFiles, use_picked};

pub(crate) fn size_of(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// What an edition is and how large, such as `DWG drawing, 3 files · 2.1 MB`.
pub(crate) fn about(edition: &EditionDto) -> String {
    let says = suite_library::filetype::says(&edition.media);
    let mut size = size_of(whole_size(edition.byte_len, &edition.set));
    match (edition.read.pages, edition.read.pixels) {
        (1, _) => size = format!("1 page · {size}"),
        (2.., _) => size = format!("{} pages · {size}", edition.read.pages),
        (_, Some([w, h])) => size = format!("{w} × {h} · {size}"),
        _ => {}
    }
    if edition.set.is_empty() { format!("{says} · {size}") } else { format!("{says}, {} files · {size}", edition.set.len()) }
}

pub(crate) fn matches_doc(doc: &DocDto, query: &str) -> bool {
    let hay = format!("{} {} {}", doc.title, doc.edition.names(), doc.tags.join(" "));
    query_matches(&hay, query)
}

pub(crate) fn matches_file(file: &ProjectFile, query: &str) -> bool {
    let hay = format!(
        "{} {} {} {} {} {}",
        file.folder,
        file.doc.title,
        file.edition.names(),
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

pub(crate) fn doc_spec(id: NodeRef) -> DocSpec<DocDraft> {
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
    // Anyone's change to the list shows here.
    let store = use_doc_store();
    let files_of = use_get::<FileList>(move || {
        let _ = store.heard(&keys::files(id()));
        client::project_files(id())
    });
    let folder = use_signal(String::new);
    let mut generation = use_signal(|| 0u64);
    let mut selected = use_signal(|| None::<NodeRef>);
    ses_ui::use_beside(selected());
    let mut title = use_signal(String::new);
    let mut library_tags = use_signal(String::new);
    let mut file_tags = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut shared = use_signal(|| false);
    let picked = use_picked();

    let Ok(project) = id().parse::<NodeRef>() else {
        return rsx! {
            BannerMissing {}
        };
    };

    let upload = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let items = picked.items(false);
            if items.is_empty() {
                action.fail("Choose a file first.");
                return;
            }
            let meta = UploadMeta {
                // One title cannot be right for several documents.
                title: if items.len() == 1 { title.peek().clone() } else { String::new() },
                shared: shared(),
                tags: library_tags.peek().clone(),
                file_tags: file_tags.peek().clone(),
                note: note.peek().clone(),
                folder: folder.peek().clone(),
                ..Default::default()
            };
            action.run(async move {
                for item in items {
                    let sent = picked.send(&api, &item).await?;
                    let meta = UploadMeta { filename: item.filename, ..meta.clone() };
                    let filed = client::upload_to_project(&api, project, &meta, &sent).await?;
                    selected.set(Some(filed.filing));
                }
                picked.clear();
                title.set(String::new());
                library_tags.set(String::new());
                file_tags.set(String::new());
                note.set(String::new());
                let next = *generation.peek() + 1;
                generation.set(next);
                reload(files_of);
                Ok(())
            });
        }
    };

    rsx! {
        Page { title: "Files",
            subtitle: "This project's own copies. Each one stays at its edition until someone here takes a newer one.".to_string(),
            {action.error()}
            {show(files_of, move |list| {
                let open = selected().and_then(|id| list.files.iter().find(|f| f.filing == id).cloned());
                let filed: Vec<NodeRef> = list.files.iter().map(|f| f.doc.id).collect();
                rsx! {
                    DropZone { project, list: list.clone(), open: folder,
                        FilesPod {
                            project,
                            list: list.clone(),
                            open: folder,
                            selected: selected(),
                            on_select: move |id| {
                                let shown = *selected.peek() == Some(id);
                                selected.set((!shown).then_some(id));
                            },
                            on_changed: move |_| reload(files_of),
                        }
                        if let Some(file) = open {
                            FileDetail {
                                key: "{file.filing}",
                                file,
                                project,
                                can_work: list.can_work,
                                can_keep: list.can_keep,
                                on_changed: move |_| reload(files_of),
                            }
                        }
                        SearchInside { project: Some(project) }
                        p { Link { to: ses_ui::project_path(&id(), "files/submittal"), "Make a submittal" } " of the makers' pages the calculations use." }
                        Pod { title: "Add files with a title or tags", collapsible: true, closed: true,
                            p { class: "muted", "Also for a drawing and its references, kept together as one item. Any kind of file, up to 1 GB each. It stays on this project unless it is shared." }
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
                                if list.can_keep {
                                    label { class: "field",
                                        input { r#type: "checkbox", checked: shared(),
                                            onchange: move |e| shared.set(e.checked()) }
                                        " Put it in the shared library too"
                                    }
                                }
                                FilePicker { picked }
                                Commands {
                                    Button { primary: true, busy: action.busy(), onclick: upload, "Add to this project" }
                                }
                            } else {
                                p { class: "muted", "You can read this project's files." }
                            }
                        }
                        if list.can_work {
                            CatalogPick {
                                folder,
                                generation,
                                filed,
                                project,
                                on_filed: move |_| {
                                    let next = *generation.peek() + 1;
                                    generation.set(next);
                                    reload(files_of);
                                },
                            }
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

/// `checked` is `None` for someone who can only read the list.
#[component]
pub(crate) fn FileRow(
    file: ProjectFile,
    selected: bool,
    on_select: EventHandler<()>,
    show_folder: bool,
    checked: Option<bool>,
    on_check: EventHandler<bool>,
) -> Element {
    let project = ses_ui::use_project_scope().map(|p| p()).unwrap_or_default();
    let here = project.parse::<NodeRef>().ok();
    let me = use_principal().person;
    let action = use_action();
    let editing = use_editing();
    // A frozen one, or one that someone else edits, is explained in its details.
    let can_edit = checked.is_some() && file.frozen.is_none() && file.held.as_ref().is_none_or(|by| by.person == me);
    let shown = file.clone();
    let edit = move |_| {
        let (project, file) = (here, shown.clone());
        action.run(async move {
            let project = project.ok_or(ses_ports::client::ApiError { status: 0, message: "That project address is not valid.".into() })?;
            editing.start(project, &file).await
        });
    };
    rsx! {
        tr {
            td {
                if let Some(checked) = checked {
                    input { r#type: "checkbox", checked, onchange: move |e| on_check.call(e.checked()) }
                }
            }
            td { Thumb { edition: file.edition.clone() } }
            td {
                "{file.doc.title}"
                if show_folder && !file.folder.is_empty() {
                    div { class: "muted", "in {file.folder}" }
                }
            }
            td {
                "{file.edition.label()} "
                if file.newer.is_some() {
                    Badge { text: "Update available".to_string(), tone: Tone::Warn }
                }
                if file.frozen.is_some() {
                    Badge { text: "Frozen".to_string(), tone: Tone::Info }
                }
                if let Some(by) = &file.held {
                    Badge { text: if by.person == me { "You are editing".to_string() } else { format!("{} is editing", by.name) }, tone: Tone::Info }
                }
            }
            td {
                if file.doc.shared {
                    Badge { text: "Shared".to_string(), tone: Tone::Info }
                    " "
                }
                "{file.tags.join(\", \")}"
                if !file.tags.is_empty() && !file.doc.tags.is_empty() { " · " }
                span { class: "muted", "{file.doc.tags.join(\", \")}" }
            }
            td { "{about(&file.edition)}" }
            td {
                if file.edition.media == suite_library::filetype::PDF {
                    Link { class: "btn small primary", to: crate::sheet::path(&project, file.filing, 1), "Mark up" }
                    " "
                }
                if can_edit {
                    Button { small: true, busy: action.busy(), onclick: edit, "Edit" }
                    " "
                }
                Button { small: true, primary: selected, onclick: move |_| on_select.call(()),
                    "Details"
                }
                {action.error()}
            }
        }
    }
}

#[component]
fn CatalogPick(
    generation: Signal<u64>,
    /// Copies go in the open folder.
    folder: Signal<String>,
    filed: Vec<NodeRef>,
    project: NodeRef,
    on_filed: EventHandler<()>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut tags = use_signal(String::new);
    let mut query = use_signal(String::new);
    let mut chosen = use_signal(Vec::<NodeRef>::new);
    let catalog = use_get::<Vec<DocDto>>(move || {
        let _ = generation();
        client::docs("")
    });
    let copy = move |_| {
        let api = api.clone();
        let body = CopyTo { docs: chosen.peek().clone(), tags: tags.peek().clone(), note: String::new(), folder: folder.peek().clone() };
        action.run(async move {
            client::copy_to_project(&api, project, &body).await?;
            chosen.set(Vec::new());
            on_filed.call(());
            Ok(())
        });
    };
    rsx! {
        Pod { title: "Copy from the library",
            p { class: "muted", "Each copy is fixed to the edition the library has now, with this project's own tags. The disk holds the file once." }
            {action.error()}
            EngineerInput { label: "Filter", kind: "search", compact: true, class: "search",
                text: query(),
                placeholder: "Tag, manufacturer, or file name",
                on_text: move |t| query.set(t) }
            {show(catalog, move |docs| {
                let q = query();
                let available: Vec<DocDto> = docs.iter().filter(|d| !filed.contains(&d.id) && matches_doc(d, &q)).cloned().collect();
                if available.is_empty() {
                    return rsx! { EmptyState { message: "Nothing in the library to copy here.".to_string() } };
                }
                let shown: Vec<NodeRef> = available.iter().map(|d| d.id).collect();
                let all = shown.iter().all(|id| chosen.read().contains(id));
                rsx! {
                    Table {
                        head: rsx! { tr {
                            th { input { r#type: "checkbox", checked: all, title: "All that are shown",
                                onchange: move |e| {
                                    let mut now = chosen.write();
                                    now.retain(|id| !shown.contains(id));
                                    if e.checked() {
                                        now.extend(&shown);
                                    }
                                } } }
                            th { "Document" } th { "Edition" } th { "Tags" } th { "Type" }
                        } },
                        body: rsx! {
                            for doc in available {
                                tr { key: "{doc.id}",
                                    td { input { r#type: "checkbox", checked: chosen.read().contains(&doc.id),
                                        onchange: move |e| {
                                            let mut now = chosen.write();
                                            now.retain(|id| *id != doc.id);
                                            if e.checked() {
                                                now.push(doc.id);
                                            }
                                        } } }
                                    td { "{doc.title}" }
                                    td { "{doc.edition.label()}" }
                                    td { "{doc.tags.join(\", \")}" }
                                    td { "{size_of(doc.edition.byte_len)}" }
                                }
                            }
                        }
                    }
                }
            })}
            EngineerInput { label: "Project tags", text: tags(),
                placeholder: "roof",
                on_text: move |t| tags.set(t) }
            Commands {
                if !chosen.read().is_empty() {
                    Button { primary: true, busy: action.busy(), onclick: copy, "Copy {chosen.read().len()} to this project" }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Mark {
    LetGo,
    Freeze,
    Unfreeze,
}

#[component]
fn FileDetail(file: ProjectFile, project: NodeRef, can_work: bool, can_keep: bool, on_changed: EventHandler<()>) -> Element {
    let filing = use_doc(Some(keys::filing(file.filing)), move || {
        filing_spec(file.filing)
    });
    let document = use_doc(Some(keys::doc(file.doc.id)), move || doc_spec(file.doc.id));
    let Some(filing) = filing else { return rsx! {} };
    let Some(document) = document else {
        return rsx! {};
    };
    // The document too: a new edition of it is news here.
    let revision = (filing.revision(), document.revision());
    let mut seen = use_signal(|| None::<(u64, u64)>);
    use_effect(use_reactive!(|revision| {
        let before = *seen.peek();
        seen.set(Some(revision));
        if before.is_some() && before != Some(revision) {
            on_changed.call(());
        }
    }));
    let api = use_api();
    let action = use_action();
    let edition = file.edition.clone();
    let edition_id = edition.id;
    let api_for_open = api.clone();
    let open = move |_| {
        let api = api_for_open.clone();
        let edition = edition.clone();
        action.run(async move {
            open_files(&edition.filename, &edition.label(), &edition.set, async |n| client::open_edition(&api, edition.id, n).await).await
        });
    };
    let filing_id = file.filing;
    let api_for_use = api.clone();
    let use_edition = use_callback(move |edition: NodeRef| {
        let api = api_for_use.clone();
        let version = filing.revision();
        action.run(async move {
            client::use_edition(&api, filing_id, version, edition).await?;
            on_changed.call(());
            Ok(())
        });
    });
    let mut offered = use_signal(|| false);
    let api_for_offer = api.clone();
    let offer = move |_| {
        let api = api_for_offer.clone();
        action.run(async move {
            client::offer_filing(&api, filing_id, &NewOffer::default()).await?;
            offered.set(true);
            Ok(())
        });
    };
    let me = use_principal();
    let editing = use_editing();
    let here = editing.has(filing_id);
    let frozen = file.frozen.clone();
    let other = file.held.clone().filter(|by| by.person != me.person);
    // Left open on another computer, or by someone else.
    let far = file.held.clone().filter(|by| !here && (by.person == me.person || me.is_admin()));
    let may_unfreeze = frozen.as_ref().is_some_and(|by| by.person == me.person || me.is_admin());
    let shown = file.clone();
    let edit = move |_| {
        let file = shown.clone();
        action.run(async move {
            let done = editing.start(project, &file).await;
            on_changed.call(());
            done
        });
    };
    let api_for_marks = api.clone();
    let mark = use_callback(move |what: Mark| {
        let api = api_for_marks.clone();
        action.run(async move {
            match what {
                Mark::LetGo => client::let_go(&api, filing_id).await?,
                Mark::Freeze => client::freeze(&api, filing_id).await?,
                Mark::Unfreeze => client::unfreeze(&api, filing_id).await?,
            };
            on_changed.call(());
            Ok(())
        });
    });
    let mut adding = use_signal(|| false);
    // A keeper shares the project's own document with the box below.
    let can_offer = can_work && (file.edition.own || !(file.doc.shared || can_keep));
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
                Button { small: true, busy: action.busy(), onclick: open, "Open" }
                if can_work && (frozen.is_some() || other.is_none()) {
                    Button { small: true, primary: true, busy: action.busy(), onclick: edit,
                        if frozen.is_some() { "Edit a copy" } else if here { "Open what you are editing" } else { "Edit" }
                    }
                }
                if can_work && frozen.is_none() {
                    Button { small: true, onclick: move |_| adding.toggle(), "Add an edition" }
                    if other.is_none() && !here {
                        ConfirmButton { label: "Freeze".to_string(), confirm_label: "Freeze".to_string(), small: true, busy: action.busy(),
                            prompt: Some("Such as a sealed drawing. It stays at this edition, and nobody can replace or remove it.".to_string()),
                            on_confirm: move |()| mark.call(Mark::Freeze) }
                    }
                }
                if can_work && may_unfreeze {
                    ConfirmButton { label: "Unfreeze".to_string(), confirm_label: "Unfreeze".to_string(), small: true, busy: action.busy(),
                        prompt: Some("Then it can be replaced again.".to_string()),
                        on_confirm: move |()| mark.call(Mark::Unfreeze) }
                }
                if offered() {
                    span { class: "muted", "Offered. The answer shows under Documents." }
                } else if can_offer {
                    Button { small: true, busy: action.busy(), onclick: offer, "Offer to the library" }
                }
                if can_work && frozen.is_none() {
                    ConfirmButton { label: "Remove from project".to_string(),
                        confirm_label: "Remove".to_string(),
                        prompt: Some("The file is kept. This project stops listing it.".to_string()),
                        danger: true, small: true, busy: action.busy(),
                        on_confirm: unfile }
                }
                {action.error()}
            }
            p { class: "muted", "{file.edition.label()} · {file.edition.filename} · {about(&file.edition)}"
                if !file.folder.is_empty() { " · in {file.folder}" }
            }
            if let Some(by) = &frozen {
                Banner { tone: Tone::Info, message: format!("{} froze this file on {}. It stays at {}.", by.name, ses_ui::stamp(by.at).split(' ').next().unwrap_or_default(), file.edition.label()) }
            }
            if let Some(by) = &other {
                Banner { tone: Tone::Info, message: format!("{} is editing this file. An edition you add is kept beside theirs.", by.name) }
            } else if far.is_some() {
                Banner { tone: Tone::Info, message: "You are editing this file on another computer.".to_string() }
            }
            if can_work && far.is_some() {
                Commands {
                    ConfirmButton { label: "End the editing".to_string(), confirm_label: "End it".to_string(), small: true, busy: action.busy(),
                        prompt: Some("Others can edit the file then. A change saved on that computer later is not lost.".to_string()),
                        on_confirm: move |()| mark.call(Mark::LetGo) }
                }
            }
            Thumb { edition: file.edition.clone(), large: true }
            if !file.edition.read.problem.is_empty() {
                p { class: "muted", "Searching inside: {file.edition.read.problem}" }
            }
            SetFiles { set: file.edition.set.clone() }
            if let Some(newer) = file.newer.clone() {
                Banner { tone: Tone::Warn, message: format!("{} is available. This project stays at {} until someone takes it. Members sized from this file keep their numbers until they are chosen again. Marks stay with the edition they were drawn on.", newer.label(), file.edition.label()) }
                if can_work && frozen.is_none() {
                    Commands {
                        Button { small: true, primary: true, busy: action.busy(),
                            onclick: move |_| use_edition.call(newer.id), "Use {newer.label()}" }
                    }
                }
            }
            if adding() && frozen.is_none() {
                if file.doc.shared {
                    p { class: "muted", "The new edition is for this project only. The library's file stays as it is." }
                }
                EditionForm { to: SendTo::Project { filing: filing_id, from: edition_id }, before: file.edition.set.len(),
                    on_sent: move |_| { adding.set(false); on_changed.call(()); } }
            }
            h3 { "Editions" }
            EditionList { path: client::filing_editions(filing_id), in_use: Some(edition_id),
                on_use: (can_work && frozen.is_none()).then_some(use_edition),
                changed: file.version + file.doc.version }
            Uses { path: client::filing_uses(filing_id), now: file.edition.label(), changed: file.version + file.doc.version }
            if can_work {
                h3 { "On this project" }
                {filing.status_bar()}
                if filing.get().is_some() {
                    FilingFields { doc: filing }
                }
            }
            if file.doc.can_edit {
                h3 { if file.doc.shared { "In the library" } else { "This document" } }
                {document.status_bar()}
                if document.get().is_some() {
                    DocFields { doc: document, can_keep }
                }
            }
            // A loop of one: another edition is another list.
            for edition in [edition_id] {
                Products { key: "{edition}", edition, can_edit: file.edition.can_edit }
            }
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
pub(crate) fn DocFields(doc: Doc<DocDraft>, can_keep: bool) -> Element {
    let mut form = use_doc_form(doc);
    rsx! {
        EngineerInput { label: "Title", text: form.value.read().title.clone(),
            on_text: move |t| form.value.write().title = t,
            on_commit: move |_| form.commit() }
        EngineerInput { label: "Library tags", text: form.value.read().tags.clone(),
            placeholder: "Simpson, hanger",
            on_text: move |t| form.value.write().tags = t,
            on_commit: move |_| form.commit() }
        if can_keep {
            label { class: "field",
                input { r#type: "checkbox", checked: form.value.read().shared,
                    onchange: move |e| {
                        form.value.write().shared = e.checked();
                        form.commit();
                    } }
                " In the shared library, for every project"
            }
        }
    }
}

#[component]
pub(crate) fn Products(edition: NodeRef, can_edit: bool) -> Element {
    let api = use_api();
    let action = use_action();
    let products = use_get::<Vec<CatalogProduct>>(move || client::edition_products(edition));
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
                client::create_product(&api, edition, &body).await?;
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
                rsx! { EmptyState { message: "No products recorded for this edition yet.".to_string() } }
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
