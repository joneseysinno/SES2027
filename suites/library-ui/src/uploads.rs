//! Files dropped on a project, on their way to it.
//!
//! A drop asks nothing: each file goes in the folder that is open, below the
//! folders it was dropped with, under its own name. Only a file whose name is
//! in that folder already, with other contents, waits for a person: it can be
//! a new edition or another file. One that fails stops none of the others.
//! The list sits above the router, so leaving the page stops nothing.

use std::collections::HashSet;

use dioxus::core::Runtime;
use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ports::client::ApiError;
use ses_ui::files::Found;
use ses_ui::{ApiClient, Banner, Button, Commands, Tone, files, use_api};
use sha2::{Digest, Sha256};
use suite_library::client::{self, Sent};
use suite_library::dto::*;
use suite_library::{PIECE_BYTES, folder};

/// So many are sent at once. A large file does not hold up small ones.
const LANES: usize = 3;

/// The file of that name that is in the folder already.
#[derive(Clone, Debug, PartialEq)]
struct Had {
    filing: NodeRef,
    edition: NodeRef,
    sha256: String,
    size: u64,
    /// It takes no new edition.
    frozen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// Look first if it is the one that is there already.
    Look,
    Add,
    Edition,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Waiting(How),
    /// Percent.
    Sending(How, u64),
    Added,
    /// Kept as an edition, but not the one the project is at: someone else
    /// changed the file since, or is editing it.
    Beside,
    /// The project had this very file.
    Here,
    /// A person says what it is.
    Ask,
    Failed(How, String),
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: u64,
    project: NodeRef,
    folder: String,
    file: Found,
    had: Option<Had>,
    state: State,
}

impl Row {
    fn new(id: u64, project: NodeRef, open: &str, file: Found, list: &FileList) -> Self {
        let folder = folder::join(open, &file.folder);
        let had = list.files.iter().find(|f| {
            f.edition.set.is_empty() && folder::same(&f.folder, &folder) && f.edition.filename.to_lowercase() == file.name.to_lowercase()
        });
        let had = had.map(|f| Had { filing: f.filing, edition: f.edition.id, sha256: f.edition.sha256.clone(), size: f.edition.byte_len, frozen: f.frozen.is_some() });
        let state = match &had {
            None => State::Waiting(How::Add),
            Some(had) if had.size == file.size => State::Waiting(How::Look),
            Some(_) => State::Ask,
        };
        Self { id, project, folder, file, had, state }
    }

    fn done(&self) -> bool {
        matches!(self.state, State::Added | State::Beside | State::Here)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Uploads {
    rows: Signal<Vec<Row>>,
    /// What the last drop could not take in, by project.
    trouble: Signal<Option<(NodeRef, String)>>,
    /// Filings known to be there, to tell an added file from one the project had.
    known: CopyValue<HashSet<NodeRef>>,
    last: CopyValue<u64>,
    lanes: CopyValue<usize>,
    api: CopyValue<ApiClient>,
    scope: ScopeId,
}

/// Call once, above the router, for the signed-in person.
pub fn provide_uploads() {
    let api = use_api();
    let uploads = Uploads {
        rows: use_signal(Vec::new),
        trouble: use_signal(|| None),
        known: use_hook(|| CopyValue::new(HashSet::new())),
        last: use_hook(|| CopyValue::new(0)),
        lanes: use_hook(|| CopyValue::new(0)),
        api: use_hook(|| CopyValue::new(api)),
        scope: dioxus::core::current_scope_id(),
    };
    use_context_provider(|| uploads);
}

pub(crate) fn use_uploads() -> Uploads {
    use_context()
}

impl Uploads {
    /// Take in what was dropped or picked while `open` was the open folder.
    pub fn take(mut self, project: NodeRef, open: &str, dropped: &[dioxus::html::FileData], list: &FileList) {
        let (found, missed) = match files::found(dropped) {
            Ok(found) => found,
            Err(why) => return self.trouble.set(Some((project, why))),
        };
        let nothing = found.is_empty() && missed.is_empty() && !dropped.is_empty();
        let trouble = if nothing { Some("There are no files in that folder.".to_string()) } else { (!missed.is_empty()).then(|| format!("Could not read {}", missed.join("; "))) };
        self.trouble.set(trouble.map(|why| (project, why)));
        self.known.write().extend(list.files.iter().map(|f| f.filing));
        self.rows.with_mut(|rows| {
            // What came through before is on the list below by now.
            if rows.iter().all(|r| r.project != project || r.done()) {
                rows.retain(|r| r.project != project);
            }
            for file in found {
                self.last += 1;
                rows.push(Row::new(*self.last.peek(), project, open, file, list));
            }
        });
        self.wake();
    }

    fn set(mut self, id: u64, state: State) {
        self.rows.with_mut(|rows| {
            if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
                row.state = state;
            }
        });
    }

    /// Say what the files are that wait for an answer, or try failed ones again.
    fn go(mut self, ids: &[u64], how: How) {
        self.rows.with_mut(|rows| rows.iter_mut().filter(|r| ids.contains(&r.id)).for_each(|r| r.state = State::Waiting(how)));
        self.wake();
    }

    fn drop_rows(mut self, ids: &[u64]) {
        self.rows.with_mut(|rows| rows.retain(|r| !ids.contains(&r.id)));
    }

    fn wake(mut self) {
        let waiting = self.rows.peek().iter().filter(|r| matches!(r.state, State::Waiting(_))).count();
        while *self.lanes.peek() < LANES.min(waiting) {
            self.lanes += 1;
            Runtime::current().spawn(self.scope, async move {
                while let Some((row, how)) = self.next() {
                    let state = match self.send(&row, how).await {
                        Ok(state) => state,
                        Err(e) => State::Failed(how, e.to_string()),
                    };
                    self.set(row.id, state);
                }
                self.lanes -= 1;
            });
        }
    }

    fn next(self) -> Option<(Row, How)> {
        let found = self.rows.peek().iter().find_map(|r| if let State::Waiting(how) = r.state { Some((r.clone(), how)) } else { None });
        if let Some((row, how)) = &found {
            self.set(row.id, State::Sending(*how, 0));
        }
        found
    }

    async fn send(mut self, row: &Row, how: How) -> Result<State, ApiError> {
        let api = self.api.peek().clone();
        let read = async |offset, len| row.file.read(offset, len).await.map_err(|message| ApiError { status: 0, message });
        if let (How::Look, Some(had)) = (how, &row.had) {
            let mut hash = Sha256::new();
            let mut at = 0;
            while at < row.file.size {
                let piece = read(at, PIECE_BYTES).await?;
                if piece.is_empty() {
                    break;
                }
                at += piece.len() as u64;
                hash.update(&piece);
                // The window goes on being drawn meanwhile.
                ses_ui::sleep(std::time::Duration::ZERO).await;
            }
            return Ok(if format!("{:x}", hash.finalize()) == had.sha256 { State::Here } else { State::Ask });
        }
        let size = row.file.size;
        let mut shown = 0;
        let progress = |held: u64| {
            let percent = held * 100 / size.max(1);
            if percent != shown {
                shown = percent;
                self.set(row.id, State::Sending(how, percent));
            }
        };
        let sent = Sent::File(client::send_file(&api, size, read, ses_ui::sleep, progress).await?);
        let filename = row.file.name.clone();
        if let (How::Edition, Some(had)) = (how, &row.had) {
            let meta = NewEdition { filename, from: Some(had.edition), copy_products: true, ..Default::default() };
            let Saved { saved, file } = client::save_edition(&api, had.filing, &meta, &sent).await?;
            return Ok(if saved.id == file.edition.id { State::Added } else { State::Beside });
        }
        let meta = UploadMeta { filename, folder: row.folder.clone(), ..Default::default() };
        let filed = client::upload_to_project(&api, row.project, &meta, &sent).await?;
        Ok(if self.known.write().insert(filed.filing) { State::Added } else { State::Here })
    }
}

/// How the drop on this project stands.
#[component]
pub(crate) fn UploadPanel(project: NodeRef) -> Element {
    let mut uploads = use_uploads();
    let rows: Vec<Row> = uploads.rows.read().iter().filter(|r| r.project == project).cloned().collect();
    let trouble = uploads.trouble.read().clone().filter(|(on, _)| *on == project).map(|(_, why)| why);
    if rows.is_empty() && trouble.is_none() {
        return rsx! {};
    }
    let ids = |want: fn(&State) -> bool| rows.iter().filter(|r| want(&r.state)).map(|r| r.id).collect::<Vec<_>>();
    let asks = ids(|s| matches!(s, State::Ask));
    let failed = rows.iter().filter(|r| matches!(r.state, State::Failed(..))).cloned().collect::<Vec<_>>();
    let sending = rows.iter().filter(|r| matches!(r.state, State::Sending(..))).cloned().collect::<Vec<_>>();
    let busy = !sending.is_empty();
    let all: Vec<u64> = rows.iter().map(|r| r.id).collect();
    let says = summary(&rows);
    rsx! {
        div { class: "lib-uploads",
            if let Some(message) = trouble {
                Banner { tone: Tone::Warn, message }
            }
            if !says.is_empty() {
                p { "{says}" }
            }
            for row in sending {
                p { key: "{row.id}", class: "muted",
                    "{shown_at(&row)}"
                    if let State::Sending(how, percent) = row.state {
                        if how == How::Look { ", comparing" } else { ", {percent}%" }
                    }
                }
            }
            for row in rows.iter().filter(|r| r.state == State::Ask) {
                {
                    let id = row.id;
                    rsx! {
                        div { key: "{id}", class: "lib-ask",
                            span { "{shown_at(row)} is here already, and this one is different." }
                            if row.had.as_ref().is_some_and(|had| had.frozen) {
                                span { class: "muted", "That one is frozen." }
                            } else {
                                Button { small: true, primary: true, onclick: move |_| uploads.go(&[id], How::Edition), "Save as its new edition" }
                            }
                            Button { small: true, onclick: move |_| uploads.go(&[id], How::Add), "Keep both" }
                            Button { small: true, onclick: move |_| uploads.drop_rows(&[id]), "Leave it out" }
                        }
                    }
                }
            }
            if asks.len() > 1 {
                {
                    let (one, two, three) = (asks.clone(), asks.clone(), asks.clone());
                    rsx! {
                        Commands {
                            span { class: "muted", "For all {asks.len()}:" }
                            Button { small: true, onclick: move |_| uploads.go(&one, How::Edition), "New editions" }
                            Button { small: true, onclick: move |_| uploads.go(&two, How::Add), "Keep both" }
                            Button { small: true, onclick: move |_| uploads.drop_rows(&three), "Leave them out" }
                        }
                    }
                }
            }
            for row in failed {
                if let State::Failed(how, why) = row.state.clone() {
                    div { key: "{row.id}", class: "lib-ask",
                        span { "{shown_at(&row)} was not added: {why}" }
                        Button { small: true, onclick: move |_| uploads.go(&[row.id], how), "Try again" }
                        Button { small: true, onclick: move |_| uploads.drop_rows(&[row.id]), "Leave it out" }
                    }
                }
            }
            if !busy && asks.is_empty() {
                Commands {
                    Button { small: true, onclick: move |_| { uploads.drop_rows(&all); uploads.trouble.set(None); }, "Clear" }
                }
            }
        }
    }
}

fn shown_at(row: &Row) -> String {
    folder::join(&row.folder, &row.file.name)
}

/// The counts, in words.
fn summary(rows: &[Row]) -> String {
    let count = |want: fn(&State) -> bool| rows.iter().filter(|r| want(&r.state)).count();
    let mut says = Vec::new();
    let (added, here, waiting) = (count(|s| *s == State::Added), count(|s| *s == State::Here), count(|s| matches!(s, State::Waiting(_) | State::Sending(..))));
    if waiting > 0 {
        says.push(format!("{waiting} on the way"));
    }
    if added > 0 {
        says.push(format!("{added} added"));
    }
    let beside = count(|s| *s == State::Beside);
    if beside > 0 {
        says.push(format!("{beside} kept as an edition that is not used yet, because someone else changed or is editing the file"));
    }
    if here > 0 {
        says.push(format!("{here} {} on this project already", if here == 1 { "was" } else { "were" }));
    }
    says.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(dir: &str, name: &str, bytes: &[u8]) -> Found {
        let dir = std::env::temp_dir().join(format!("ses-uploads-{}-{dir}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), bytes).unwrap();
        files::found_in(&dir.join(name)).unwrap()
    }

    fn list(folder: &str, filename: &str, byte_len: u64) -> FileList {
        let id = |space| NodeRef::new(space, 1);
        let edition = EditionDto {
            id: id(58), version: 1, number: 1, name: String::new(), issued: String::new(), filename: filename.into(), media: String::new(), byte_len,
            sha256: String::new(), set: vec![], added_at: 0, read: ReadDto::default(), own: false, can_edit: true,
        };
        let doc = DocDto { id: id(55), version: 1, title: String::new(), shared: false, tags: vec![], can_edit: true, edition: edition.clone() };
        let file = ProjectFile { filing: id(57), version: 1, tags: vec![], note: String::new(), folder: folder.into(), held: None, frozen: None, doc, edition, newer: None };
        FileList { can_work: true, can_keep: false, files: vec![file] }
    }

    #[test]
    fn only_another_file_of_the_same_name_in_the_same_folder_asks() {
        let job = NodeRef::new(4, 1);
        let there = list("Vendor", "CAT.pdf", 4);
        let row = |open: &str, name: &str, bytes: &[u8]| Row::new(1, job, open, found("a", name, bytes), &there).state;
        assert_eq!(row("vendor", "cat.pdf", b"longer"), State::Ask);
        assert_eq!(row("vendor", "cat.pdf", b"same"), State::Waiting(How::Look));
        assert_eq!(row("", "cat.pdf", b"longer"), State::Waiting(How::Add));
        assert_eq!(row("vendor", "other.pdf", b"longer"), State::Waiting(How::Add));
    }

    #[test]
    fn the_counts_are_told_in_words() {
        let row = |state| Row { state, ..Row::new(1, NodeRef::new(4, 1), "", found("b", "x.txt", b"x"), &list("", "y", 1)) };
        assert_eq!(summary(&[row(State::Added), row(State::Added), row(State::Here), row(State::Ask)]), "2 added, 1 was on this project already");
        assert_eq!(summary(&[row(State::Waiting(How::Add))]), "1 on the way");
    }
}
