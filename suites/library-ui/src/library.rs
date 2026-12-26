//! The office catalog: documents any project can file.

use dioxus::prelude::*;
use ses_ui::{
    Button, Commands, EmptyState, EngineerInput, Page, Pod, Table, TextEntry, reload, show,
    use_action, use_api, use_doc, use_doc_store, use_get, use_principal,
};

use suite_library::client;
use suite_library::dto::*;

use suite_library::keys;

use crate::cited::Uses;
use crate::editions::{EditionForm, EditionList, SendTo, open_files};
use crate::files::{DocFields, Products, doc_spec, about, matches_doc, size_of};
use crate::inside::{SearchInside, Thumb};
use crate::pick::{FilePicker, SetFiles, use_picked};

#[component]
pub fn LibraryPage() -> Element {
    let api = use_api();
    let action = use_action();
    // Anyone's change to the library shows here.
    let store = use_doc_store();
    let heard = move || store.heard(keys::DOCS);
    let docs = use_get::<Vec<DocDto>>({
        let heard = heard.clone();
        move || {
            let _ = heard();
            client::docs("")
        }
    });
    let mut adding = use_signal(|| false);
    let mut title = use_signal(String::new);
    let mut tags = use_signal(String::new);
    let mut query = use_signal(String::new);
    let picked = use_picked();
    let mut edition = use_signal(String::new);
    let offers = use_get::<Vec<OfferDto>>(move || {
        let _ = heard();
        client::offers()
    });
    let keeper = use_principal().keeps_library();
    let mut open = use_signal(|| None::<ses_ports::NodeRef>);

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
                shared: true,
                tags: tags.peek().clone(),
                edition: edition.peek().clone(),
                ..Default::default()
            };
            action.run(async move {
                for item in items {
                    let sent = picked.send(&api, &item).await?;
                    let meta = UploadMeta { filename: item.filename, ..meta.clone() };
                    if keeper {
                        client::upload_shared(&api, &meta, &sent).await?;
                    } else {
                        let UploadMeta { filename, title, tags, edition: name, .. } = meta;
                        let offer = NewOffer { filename, title, tags, name, ..Default::default() };
                        client::offer(&api, &offer, &sent).await?;
                    }
                }
                picked.clear();
                adding.set(false);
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
            commands: rsx! {
                Commands {
                    Button { primary: true, icon: if adding() { "close" } else { "plus" }, onclick: move |_| adding.toggle(),
                        if adding() { "Cancel" } else if keeper { "Add a document" } else { "Offer a document" }
                    }
                }
            },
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
            if adding() {
                Pod { title: if keeper { "Add a document" } else { "Offer a document" },
                    p { class: "muted",
                        "Any kind of file, up to 1 GB each, one or several. "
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
                    FilePicker { picked }
                    Commands {
                        Button { primary: true, busy: action.busy(), onclick: upload,
                            if keeper { "Add to library" } else { "Offer to the library" }
                        }
                    }
                }
            }
            SearchInside { project: None }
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
                            head: rsx! { tr { th {} th { "Document" } th { "Edition" } th { "Tags" } th { "Type" } th {} } },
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
    let edition = doc.edition.clone();
    let open = move |_| {
        let (api, e) = (api.clone(), edition.clone());
        action.run(async move { open_files(&e.filename, &e.label(), &e.set, async |n| client::open_edition(&api, id, n).await).await });
    };
    rsx! {
        tr {
            td { Thumb { edition: doc.edition.clone() } }
            td {
                "{doc.title}"
                if !doc.shared { span { class: "muted", " · not shared" } }
            }
            td { "{doc.edition.label()}" }
            td { "{doc.tags.join(\", \")}" }
            td { "{about(&doc.edition)}" }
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
            Thumb { edition: doc.edition.clone(), large: true }
            SetFiles { set: doc.edition.set.clone() }
            EditionList { path: client::doc_editions(id), in_use: None, changed: doc.version }
            Uses { path: client::doc_uses(id), now: doc.edition.label(), office: true, changed: doc.version }
            if doc.can_edit || doc.shared {
                Commands {
                    Button { small: true, onclick: move |_| adding.toggle(),
                        if doc.can_edit { "Add an edition" } else { "Offer an edition" }
                    }
                }
            }
            if adding() {
                EditionForm { to: if doc.can_edit { SendTo::Document(id) } else { SendTo::Offer(id) }, before: doc.edition.set.len(),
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
    let (id, version, file) = (offer.id, offer.version, offer.clone());
    let api_for_open = api.clone();
    let open = move |_| {
        let (api, o) = (api_for_open.clone(), file.clone());
        action.run(async move { open_files(&o.filename, &o.name, &o.set, async |n| client::open_offer(&api, id, n).await).await });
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
            "{offer.by} offers {what}: {offer.filename}, {size_of(whole_size(offer.byte_len, &offer.set))}"
            if !offer.name.is_empty() { " · {offer.name}" }
            if !offer.issued.is_empty() { " · {offer.issued}" }
        }
        SetFiles { set: offer.set.clone() }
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
