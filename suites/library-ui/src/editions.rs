//! The editions of a document: the list, and sending a new one.

use dioxus::html::FileData;
use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ports::client::ApiError;
use ses_ui::{
    ApiClient, Badge, Button, Commands, DocSpec, Stored, Table, TextEntry, Tone, files, show,
    use_action, use_api, use_doc, use_doc_form, use_get,
};
use suite_library::client;
use suite_library::dto::*;
use suite_library::keys;

use crate::files::{media_of, send, size_of};

/// Put a stored file in the person's folder and open it.
pub(crate) fn open_file(name: &str, bytes: &[u8]) -> Result<(), ApiError> {
    files::save_and_open("SES Files", name, bytes).map(|_| ()).map_err(|message| ApiError { status: 0, message })
}

fn edition_spec(id: NodeRef) -> DocSpec<EditionDraft> {
    let stored = |e: EditionDto| Stored { revision: e.version, doc: EditionDraft { name: e.name, issued: e.issued } };
    DocSpec::new(
        move |api: ApiClient| async move { Ok(stored(api.get(&client::edition(id)).await?)) },
        move |api: ApiClient, draft: EditionDraft, version| async move {
            Ok(stored(client::update_edition(&api, id, version, &draft).await?))
        },
    )
}

/// The editions at `path`, newest first. `on_use` offers to fix the project's
/// file to another one. `changed` going up reads the list again.
#[component]
pub(crate) fn EditionList(
    path: String,
    in_use: Option<NodeRef>,
    #[props(default)] on_use: Option<EventHandler<NodeRef>>,
    changed: u64,
) -> Element {
    let mut asked = use_signal(|| (path.clone(), changed));
    use_effect(use_reactive!(|path, changed| asked.set((path, changed))));
    let list = use_get::<Vec<EditionDto>>(move || asked().0);
    let mut naming = use_signal(|| None::<NodeRef>);
    rsx! {
        {show(list, move |list| rsx! {
            Table {
                head: rsx! { tr { th { "Edition" } th { "Issued" } th { "File" } th { "Size" } th {} } },
                body: rsx! {
                    for edition in list.iter().cloned() {
                        EditionRow { key: "{edition.id}", edition: edition.clone(),
                            in_use: in_use == Some(edition.id),
                            on_use,
                            on_name: move |_| {
                                let open = *naming.peek() == Some(edition.id);
                                naming.set((!open).then_some(edition.id));
                            } }
                        if naming() == Some(edition.id) {
                            tr { td { colspan: "5", EditionName { key: "{edition.id}", id: edition.id } } }
                        }
                    }
                }
            }
        })}
    }
}

#[component]
fn EditionRow(edition: EditionDto, in_use: bool, on_use: Option<EventHandler<NodeRef>>, on_name: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let id = edition.id;
    let name = edition.filename.clone();
    let open = move |_| {
        let (api, name) = (api.clone(), name.clone());
        action.run(async move { open_file(&name, &client::open_edition(&api, id).await?) });
    };
    rsx! {
        tr {
            td {
                "{edition.label()} "
                if in_use { Badge { text: "Used here".to_string(), tone: Tone::Info } }
            }
            td { "{edition.issued}" }
            td { "{edition.filename}" }
            td { "{size_of(edition.byte_len)}" }
            td {
                Commands {
                    Button { small: true, busy: action.busy(), onclick: open, "Open" }
                    if let Some(on_use) = on_use.filter(|_| !in_use) {
                        Button { small: true, onclick: move |_| on_use.call(id), "Use here" }
                    }
                    if edition.can_edit {
                        Button { small: true, onclick: move |_| on_name.call(()), "Name" }
                    }
                }
                {action.error()}
            }
        }
    }
}

#[component]
fn EditionName(id: NodeRef) -> Element {
    let doc = use_doc(Some(keys::edition(id)), move || edition_spec(id));
    let Some(doc) = doc else { return rsx! {} };
    let mut form = use_doc_form(doc);
    rsx! {
        {doc.status_bar()}
        if doc.get().is_some() {
            TextEntry { label: "Edition", text: form.value.read().name.clone(), placeholder: "C-C-2024",
                on_text: move |t| form.value.write().name = t,
                on_commit: move |_| form.commit() }
            TextEntry { label: "Issued", text: form.value.read().issued.clone(), placeholder: "January 2024",
                on_text: move |t| form.value.write().issued = t,
                on_commit: move |_| form.commit() }
        }
    }
}

/// Where a new edition goes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SendTo {
    /// The document, for every project. Library keepers, or whoever may
    /// change a private one.
    Document(NodeRef),
    /// A keeper decides.
    Offer(NodeRef),
    /// This project's file, made from the edition it is fixed to.
    Project { filing: NodeRef, from: NodeRef },
}

#[component]
pub(crate) fn EditionForm(to: SendTo, on_sent: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut name = use_signal(String::new);
    let mut issued = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut copy_products = use_signal(|| true);
    let mut picked = use_signal(|| None::<FileData>);
    let sent = use_signal(|| None::<u64>);
    let offer = matches!(to, SendTo::Offer(_));
    let send_it = move |_| {
        let api = api.clone();
        let Some(file) = picked.peek().clone() else {
            action.fail("Choose a file first.");
            return;
        };
        let filename = file.name();
        let mut meta = NewEdition {
            media: media_of(&filename).to_string(),
            filename,
            name: name.peek().clone(),
            issued: issued.peek().clone(),
            from: None,
            copy_products: copy_products(),
        };
        let note_now = note.peek().clone();
        action.run(async move {
            let transfer = send(&api, &file, sent).await?;
            match to {
                SendTo::Document(doc) => {
                    client::add_edition(&api, doc, &meta, &transfer).await?;
                }
                SendTo::Project { filing, from } => {
                    meta.from = Some(from);
                    client::save_edition(&api, filing, &meta, &transfer).await?;
                }
                SendTo::Offer(doc) => {
                    let NewEdition { filename, media, name, issued, .. } = meta;
                    let offer = NewOffer { doc: Some(doc), filename, media, name, issued, note: note_now, ..Default::default() };
                    client::offer(&api, &offer, &transfer).await?;
                }
            }
            picked.set(None);
            for mut text in [name, issued, note] {
                text.set(String::new());
            }
            on_sent.call(());
            Ok(())
        });
    };
    rsx! {
        {action.error()}
        TextEntry { label: "Edition", text: name(), placeholder: "C-C-2024", on_text: move |t| name.set(t) }
        TextEntry { label: "Issued", text: issued(), placeholder: "January 2024", on_text: move |t| issued.set(t) }
        if offer {
            TextEntry { label: "Note to the library keeper", text: note(), on_text: move |t| note.set(t) }
        } else {
            label { class: "field",
                input { r#type: "checkbox", checked: copy_products(), onchange: move |e| copy_products.set(e.checked()) }
                " Start with the products of the edition before. Check their numbers against the new file."
            }
        }
        Commands {
            input { r#type: "file", onchange: move |e| picked.set(e.files().into_iter().next()) }
            if let Some(file) = picked() {
                span { class: "muted", "{file.name()} · {size_of(file.size())}" }
            }
            if let Some(percent) = sent() {
                span { class: "muted", "Sending, {percent}%" }
            }
            Button { small: true, primary: true, busy: action.busy(), onclick: send_it,
                if offer { "Offer this edition" } else { "Add this edition" }
            }
        }
    }
}
