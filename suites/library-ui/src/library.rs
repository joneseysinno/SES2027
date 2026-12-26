//! The office catalog: documents any project can file.

use dioxus::html::FileData;
use dioxus::prelude::*;
use ses_ui::{
    Button, Commands, EmptyState, EngineerInput, Page, Pod, Table, TextEntry, reload, show,
    use_action, use_api, use_doc, use_get, use_principal,
};

use suite_library::client;
use suite_library::dto::*;

use suite_library::keys;

use crate::editions::{EditionForm, EditionList, SendTo, open_file};
use crate::files::{DocFields, Products, doc_spec, matches_doc, media_of, send, size_of};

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
    let mut edition = use_signal(String::new);
    let offers = use_get::<Vec<OfferDto>>(client::offers);
    let keeper = use_principal().keeps_library();
    let mut open = use_signal(|| None::<ses_ports::NodeRef>);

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
                edition: edition.peek().clone(),
                ..Default::default()
            };
            action.run(async move {
                let transfer = send(&api, &file, sent).await?;
                if keeper {
                    client::upload_shared(&api, &meta, &transfer).await?;
                } else {
                    let UploadMeta { filename, title, media, tags, edition: name, .. } = meta;
                    let offer = NewOffer { filename, title, media, tags, name, ..Default::default() };
                    client::offer(&api, &offer, &transfer).await?;
                }
                picked.set(None);
                title.set(String::new());
                tags.set(String::new());
                edition.set(String::new());
                reload(offers);
                reload(docs);
                Ok(())
            });
        }
    };

    rsx! {
        Page { title: "Documents",
            subtitle: "Manufacturer catalogs and other files for every project. A project copies a document and stays at that edition until it takes a newer one.".to_string(),
            {action.error()}
            {show(offers, move |list| {
                if list.is_empty() {
                    return rsx! {};
                }
                rsx! {
                    Pod { title: "Offered to the library",
                        for offer in list.iter().cloned() {
                            OfferCard { key: "{offer.id}", offer, keeper,
                                on_answered: move |_| { reload(offers); reload(docs); } }
                        }
                    }
                }
            })}
            Pod { title: if keeper { "Add a document" } else { "Offer a document" },
                p { class: "muted",
                    "Any kind of file, up to 1 GB. "
                    if keeper {
                        "Every project can copy it and size from its products."
                    } else {
                        "A library keeper looks at it first. An admin names keepers under People."
                    }
                }
                EngineerInput { label: "Title", text: title(),
                    placeholder: "Uses the file name if you leave this blank",
                    on_text: move |t| title.set(t) }
                EngineerInput { label: "Tags", text: tags(),
                    placeholder: "Simpson, hanger",
                    on_text: move |t| tags.set(t) }
                TextEntry { label: "Edition", text: edition(), placeholder: "C-C-2024",
                    on_text: move |t| edition.set(t) }
                Commands {
                    input { r#type: "file",
                        onchange: move |e| read_files(e.files()) }
                    if let Some(file) = picked() {
                        span { class: "muted", "{file.name()} · {size_of(file.size())}" }
                    }
                    if let Some(percent) = sent() {
                        span { class: "muted", "Sending, {percent}%" }
                    }
                    Button { primary: true, busy: action.busy(), onclick: upload,
                        if keeper { "Add to library" } else { "Offer to the library" }
                    }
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
                    rsx! {
                        Table {
                            head: rsx! { tr { th { "Document" } th { "Edition" } th { "Tags" } th { "Size" } th {} } },
                            body: rsx! {
                                for doc in shown {
                                    DocumentRow { key: "{doc.id}", doc: doc.clone(), selected: open() == Some(doc.id),
                                        on_select: move |_| {
                                            let shown = *open.peek() == Some(doc.id);
                                            open.set((!shown).then_some(doc.id));
                                        } }
                                }
                            }
                        }
                    }
                })}
            }
            {show(docs, move |list| {
                let Some(doc) = open().and_then(|id| list.iter().find(|d| d.id == id).cloned()) else {
                    return rsx! {};
                };
                // A loop of one: another document starts afresh.
                rsx! {
                    for doc in [doc] {
                        DocumentDetail { key: "{doc.id}", doc, keeper,
                            on_changed: move |_| { reload(docs); reload(offers); } }
                    }
                }
            })}
        }
    }
}

#[component]
fn DocumentRow(doc: DocDto, selected: bool, on_select: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let id = doc.edition.id;
    let name = doc.edition.filename.clone();
    let open = move |_| {
        let (api, name) = (api.clone(), name.clone());
        action.run(async move { open_file(&name, &client::open_edition(&api, id).await?) });
    };
    rsx! {
        tr {
            td {
                "{doc.title}"
                if !doc.shared { span { class: "muted", " · not shared" } }
            }
            td { "{doc.edition.label()}" }
            td { "{doc.tags.join(\", \")}" }
            td { "{size_of(doc.edition.byte_len)}" }
            td {
                Commands {
                    Button { small: true, busy: action.busy(), onclick: open, "Open" }
                    Button { small: true, primary: selected, onclick: move |_| on_select.call(()), "Details" }
                }
                {action.error()}
            }
        }
    }
}

#[component]
fn DocumentDetail(doc: DocDto, keeper: bool, on_changed: EventHandler<()>) -> Element {
    let id = doc.id;
    let fields = use_doc(Some(keys::doc(id)), move || doc_spec(id));
    let revision = fields.as_ref().map(|f| f.revision());
    let mut seen = use_signal(|| None::<u64>);
    use_effect(use_reactive!(|revision| {
        let before = *seen.peek();
        seen.set(revision);
        if before.is_some() && before != revision {
            on_changed.call(());
        }
    }));
    let mut adding = use_signal(|| false);
    rsx! {
        Pod { title: doc.title.clone(),
            EditionList { path: client::doc_editions(id), in_use: None, changed: doc.version }
            if doc.can_edit || doc.shared {
                Commands {
                    Button { small: true, onclick: move |_| adding.toggle(),
                        if doc.can_edit { "Add an edition" } else { "Offer an edition" }
                    }
                }
            }
            if adding() {
                EditionForm { to: if doc.can_edit { SendTo::Document(id) } else { SendTo::Offer(id) },
                    on_sent: move |_| { adding.set(false); on_changed.call(()); } }
            }
            if doc.can_edit {
                if let Some(fields) = fields {
                    {fields.status_bar()}
                    if fields.get().is_some() {
                        DocFields { doc: fields, can_keep: keeper }
                    }
                }
            }
            // A loop of one: another edition is another list.
            for edition in [doc.edition.id] {
                Products { key: "{edition}", edition, can_edit: doc.can_edit }
            }
        }
    }
}

#[component]
fn OfferCard(offer: OfferDto, keeper: bool, on_answered: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut said = use_signal(String::new);
    let (id, version, name) = (offer.id, offer.version, offer.filename.clone());
    let api_for_open = api.clone();
    let open = move |_| {
        let (api, name) = (api_for_open.clone(), name.clone());
        action.run(async move { open_file(&name, &client::open_offer(&api, id).await?) });
    };
    let answer = use_callback(move |accept: bool| {
        let api = api.clone();
        let body = OfferAnswer { accept, answer: said.peek().clone() };
        action.run(async move {
            client::answer_offer(&api, id, version, &body).await?;
            on_answered.call(());
            Ok(())
        });
    });
    let what = if offer.doc.is_some() { "a new edition" } else { "a new document" };
    let state = match offer.state {
        OfferState::Open => "Waiting for a library keeper",
        OfferState::Accepted => "Accepted",
        OfferState::Declined => "Declined",
    };
    let waiting = offer.state == OfferState::Open;
    rsx! {
        h3 { "{offer.title}" }
        p { class: "muted",
            "{offer.by} offers {what}: {offer.filename}, {size_of(offer.byte_len)}"
            if !offer.name.is_empty() { " · {offer.name}" }
            if !offer.issued.is_empty() { " · {offer.issued}" }
        }
        if !offer.note.is_empty() { p { "{offer.note}" } }
        if !(waiting && keeper) {
            p { "{state}" if !offer.answer.is_empty() { ": {offer.answer}" } }
        }
        Commands {
            Button { small: true, busy: action.busy(), onclick: open, "Open" }
            if waiting && keeper {
                Button { small: true, primary: true, busy: action.busy(), onclick: move |_| answer.call(true), "Accept" }
                Button { small: true, busy: action.busy(), onclick: move |_| answer.call(false), "Decline" }
            }
            {action.error()}
        }
        if waiting && keeper {
            TextEntry { label: "Answer", text: said(), placeholder: "Optional", on_text: move |t| said.set(t) }
        }
    }
}
