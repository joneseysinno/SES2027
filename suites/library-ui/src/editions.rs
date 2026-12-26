//! The editions of a document: the list, and sending a new one.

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

use crate::files::about;
use crate::pick::{FilePicker, use_picked};

/// Put a stored file in the person's folder and open it. A set gets a folder
/// of its own, so the main file finds the others. `get` reads file `n`.
pub(crate) async fn open_files(filename: &str, label: &str, set: &[PartDto], get: impl AsyncFn(usize) -> Result<Vec<u8>, ApiError>) -> Result<(), ApiError> {
    const FOLDER: &str = "SES Files";
    let done = if set.is_empty() {
        files::save_and_open(FOLDER, filename, &get(0).await?)
    } else {
        let mut all = Vec::with_capacity(set.len());
        for (n, part) in set.iter().enumerate() {
            all.push((part.path.clone(), get(n).await?));
        }
        let stem = filename.rsplit_once('.').map_or(filename, |(stem, _)| stem);
        files::save_set_and_open(FOLDER, format!("{stem} {label}").trim_end(), &all)
    };
    done.map(|_| ()).map_err(|message| ApiError { status: 0, message })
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
                head: rsx! { tr { th { "Edition" } th { "Issued" } th { "File" } th { "Type" } th {} } },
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
    let shown = edition.clone();
    let open = move |_| {
        let (api, e) = (api.clone(), shown.clone());
        action.run(async move { open_files(&e.filename, &e.label(), &e.set, async |n| client::open_edition(&api, id, n).await).await });
    };
    rsx! {
        tr {
            td {
                "{edition.label()} "
                if in_use { Badge { text: "Used here".to_string(), tone: Tone::Info } }
            }
            td { "{edition.issued}" }
            td { "{edition.filename}" }
            td { "{about(&edition)}" }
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
pub(crate) fn EditionForm(to: SendTo, before: usize, on_sent: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut name = use_signal(String::new);
    let mut issued = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut copy_products = use_signal(|| true);
    let picked = use_picked();
    let offer = matches!(to, SendTo::Offer(_));
    let send_it = move |_| {
        let api = api.clone();
        let Some(item) = picked.items(true).into_iter().next() else {
            action.fail("Choose a file first.");
            return;
        };
        let mut meta = NewEdition {
            filename: item.filename.clone(),
            name: name.peek().clone(),
            issued: issued.peek().clone(),
            from: None,
            copy_products: copy_products(),
        };
        let note_now = note.peek().clone();
        action.run(async move {
            let sent = picked.send(&api, &item).await?;
            match to {
                SendTo::Document(doc) => {
                    client::add_edition(&api, doc, &meta, &sent).await?;
                }
                SendTo::Project { filing, from } => {
                    meta.from = Some(from);
                    client::save_edition(&api, filing, &meta, &sent).await?;
                }
                SendTo::Offer(doc) => {
                    let NewEdition { filename, name, issued, .. } = meta;
                    let offer = NewOffer { doc: Some(doc), filename, name, issued, note: note_now, ..Default::default() };
                    client::offer(&api, &offer, &sent).await?;
                }
            }
            picked.clear();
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
        if before > 1 {
            p { class: "muted", "The edition before is {before} files. Choose all of them again, also those that did not change." }
        }
        FilePicker { picked, one: true }
        Commands {
            Button { small: true, primary: true, busy: action.busy(), onclick: send_it,
                if offer { "Offer this edition" } else { "Add this edition" }
            }
        }
    }
}
