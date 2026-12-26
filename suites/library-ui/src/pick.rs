//! Picking files to send: one, several, or several that belong together.

use dioxus::html::{FileData, HasFileData as _};
use dioxus::prelude::*;
use ses_ports::client::ApiError;
use ses_ui::{Button, Commands, files};
use suite_library::client::{self, Sent};
use suite_library::dto::{PartDto, SentFile};

use crate::files::size_of;

/// What a form is about to send.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Picked {
    files: Signal<Vec<FileData>>,
    /// Keep them as one item.
    together: Signal<bool>,
    /// The one that opens the others.
    main: Signal<usize>,
    sent: Signal<Option<u64>>,
    /// Counts the clearings. The browser's own input forgets its file only by
    /// being made again.
    round: Signal<u32>,
}

/// One item to send: a file, or a set with the main file first.
pub(crate) struct Item {
    pub filename: String,
    files: Vec<(String, FileData)>,
}

pub(crate) fn use_picked() -> Picked {
    Picked {
        files: use_signal(Vec::new),
        together: use_signal(|| false),
        main: use_signal(|| 0),
        sent: use_signal(|| None),
        round: use_signal(|| 0),
    }
}

/// A drawing or a model is what refers to other files.
fn refers(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    matches!(ext.as_str(), "dwg" | "dxf" | "rvt" | "skp" | "dgn" | "ifc")
}

impl Picked {
    /// Add to what is picked: references are often in another folder, and a
    /// file window shows one folder at a time.
    fn add(mut self, more: Vec<FileData>) {
        let same = |a: &FileData, b: &FileData| a.name() == b.name() && a.path() == b.path();
        let mut all = self.files.peek().clone();
        for file in more {
            if !all.iter().any(|have| same(have, &file)) {
                all.push(file);
            }
        }
        // Drawings are kept together until the person says otherwise.
        if self.files.peek().len() < 2 && all.len() > 1 {
            let drawing = all.iter().position(|f| refers(&f.name()));
            self.together.set(drawing.is_some());
            self.main.set(drawing.unwrap_or(0));
        }
        self.files.set(all);
    }

    pub(crate) fn clear(mut self) {
        self.files.set(Vec::new());
        self.together.set(false);
        self.main.set(0);
        self.round += 1;
    }

    /// The items to send. `one`: they can only be one.
    pub(crate) fn items(&self, one: bool) -> Vec<Item> {
        let mut all = self.files.peek().clone();
        if all.len() < 2 || !(one || *self.together.peek()) {
            return all.into_iter().map(|f| Item { filename: f.name(), files: vec![(f.name(), f)] }).collect();
        }
        let main = all.remove((*self.main.peek()).min(all.len() - 1));
        all.insert(0, main);
        let places = files::places_of(&all);
        vec![Item { filename: all[0].name(), files: places.into_iter().zip(all).collect() }]
    }

    /// Send an item's bytes. The form shows how far it is.
    pub(crate) async fn send(mut self, api: &ses_ui::ApiClient, item: &Item) -> Result<Sent, ApiError> {
        let total: u64 = item.files.iter().map(|(_, f)| f.size()).sum();
        let mut done = 0;
        let mut out = Vec::new();
        self.sent.set(Some(0));
        for (path, file) in &item.files {
            let size = file.size();
            let sent = client::send_file(
                api,
                size,
                async |offset, len| {
                    files::read_piece(file, offset, len).await.map_err(|message| ApiError { status: 0, message })
                },
                ses_ui::time::sleep,
                |held| self.sent.set(Some((done + held) * 100 / total.max(1))),
            )
            .await;
            match sent {
                Ok(transfer) => out.push(SentFile { path: path.clone(), transfer }),
                Err(e) => {
                    self.sent.set(None);
                    return Err(e);
                }
            }
            done += size;
        }
        self.sent.set(None);
        Ok(if out.len() == 1 { Sent::File(out.remove(0).transfer) } else { Sent::Set(out) })
    }
}

/// The picker of a form. `one`: all files go to one item, as an edition's do.
#[component]
pub(crate) fn FilePicker(picked: Picked, #[props(default)] one: bool) -> Element {
    let Picked { files, mut together, mut main, sent, round } = picked;
    let all = files();
    let several = all.len() > 1;
    let as_one = one || together();
    rsx! {
        if several {
            if one {
                p { class: "muted", "These files are kept together as one edition." }
            } else {
                label { class: "field",
                    input { r#type: "checkbox", checked: together(), onchange: move |e| together.set(e.checked()) }
                    " Keep these files together as one item, such as a drawing and its references"
                }
            }
            if as_one {
                p { class: "muted", "Pick the main file. It is the one that opens." }
            }
            for (n, file) in all.iter().enumerate() {
                label { key: "{n}", class: "field",
                    if as_one {
                        input { r#type: "radio", name: "main-file", checked: main() == n, onchange: move |_| main.set(n) }
                    }
                    " {file.name()} · {size_of(file.size())}"
                }
            }
        }
        div {
            // Files dropped on this form are for it, not for the page around it.
            ondragover: move |e| { e.prevent_default(); e.stop_propagation(); },
            ondrop: move |e| { e.prevent_default(); e.stop_propagation(); picked.add(e.files()); },
            Commands {
                for round in [round()] {
                    input { key: "{round}", r#type: "file", multiple: true, onchange: move |e| picked.add(e.files()) }
                }
                if let [file] = all.as_slice() {
                    span { class: "muted", "{file.name()} · {size_of(file.size())}" }
                }
                if !all.is_empty() {
                    Button { small: true, onclick: move |_| picked.clear(), "Clear" }
                }
                if let Some(percent) = sent() {
                    span { class: "muted", "Sending, {percent}%" }
                }
        }
        }
    }
}

/// The files of a set, for its details.
#[component]
pub(crate) fn SetFiles(set: Vec<PartDto>) -> Element {
    if set.is_empty() {
        return rsx! {};
    }
    rsx! {
        details {
            summary { "{set.len()} files kept together" }
            for part in set {
                p { key: "{part.path}", "{part.path} " span { class: "muted", "{suite_library::filetype::says(&part.media)} · {size_of(part.byte_len)}" } }
            }
        }
    }
}
