//! Project files that are open in Word, Excel, Bluebeam or CAD (ADR 0225).
//!
//! *Edit* takes the hold, puts the file in a folder of its own and opens it
//! in its program. SES looks at that file every other second. Once a save is
//! finished it offers it as the next edition. Nothing goes to the project
//! before the person says so. The list is kept on this computer, so work goes
//! on after SES or the computer was closed.

use std::path::PathBuf;
use std::time::Duration;

use dioxus::core::Runtime;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use ses_ports::client::ApiError;
use ses_ports::{NodeRef, now_ms};
use ses_ui::kept::Kept;
use ses_ui::{ApiClient, Button, Commands, ConfirmButton, TextEntry, files, use_api, use_principal};
use sha2::{Digest, Sha256};
use suite_library::client::{self, Sent};
use suite_library::dto::*;
use suite_library::PIECE_BYTES;

const LOOK_EVERY: Duration = Duration::from_secs(2);
/// The server lets a hold run out after ten minutes without a word.
const SAY_SO_EVERY: i64 = 60_000;
/// Without a save for this long the file is let go: it was likely forgotten.
const FORGOTTEN: i64 = 4 * 60 * 60_000;

/// Size and time of change. `None`: not there at this moment, as while a
/// program puts a new version in its place.
type Look = Vec<Option<(u64, i64)>>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Part {
    path: String,
    /// Of the contents the project has.
    sha256: String,
}

/// What is kept on this computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Work {
    filing: NodeRef,
    project: NodeRef,
    title: String,
    /// The edition the contents came from.
    from: NodeRef,
    /// Its name on the project. On the disk it may be written plainer.
    filename: String,
    folder: String,
    /// The project's file stays as it is, and this becomes one beside it.
    copy: bool,
    set: bool,
    dir: PathBuf,
    /// The main one is first.
    parts: Vec<Part>,
}

impl Work {
    fn at(&self, n: usize) -> PathBuf {
        self.dir.join(&self.parts[n].path)
    }

    fn look(&self) -> Look {
        (0..self.parts.len()).map(|n| files::look(&self.at(n))).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// As the project has it.
    Same,
    Changed,
    /// Percent.
    Sending(u64),
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// Its name among what is kept.
    key: String,
    work: Work,
    state: State,
    /// As it was when its contents were last compared.
    compared: Option<Look>,
    last: Look,
    /// When it was opened or last changed, and when the server last heard.
    active: i64,
    told: i64,
    /// What a person should know: what became of the last save, or a refusal.
    says: String,
}

impl Row {
    fn new(key: String, work: Work) -> Self {
        Self { key, work, state: State::Same, compared: None, last: Vec::new(), active: now_ms(), told: 0, says: String::new() }
    }

    /// Whether to compare the contents now: something is different, and has
    /// come to rest since the last look.
    fn rested(&mut self, now: &Look) -> bool {
        let rests = self.last == *now;
        self.last.clone_from(now);
        rests && self.compared.as_ref() != Some(now) && now.iter().all(Option::is_some)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Editing {
    rows: Signal<Vec<Row>>,
    kept: CopyValue<Option<Kept>>,
    api: CopyValue<ApiClient>,
    scope: ScopeId,
}

/// Call once, above the router, for the signed-in person.
pub fn provide_editing() {
    let api = use_api();
    let me = use_principal().person;
    let kept = use_hook(|| CopyValue::new(Kept::open(&["editing", &api.base_url(), &me.to_string()])));
    let editing = Editing {
        rows: use_signal(|| {
            let all = kept.peek().as_ref().map(Kept::all).unwrap_or_default();
            all.into_iter().filter_map(|(key, bytes)| Some(Row::new(key, serde_json::from_slice(&bytes).ok()?))).collect()
        }),
        kept,
        api: use_hook(|| CopyValue::new(api)),
        scope: dioxus::core::current_scope_id(),
    };
    use_context_provider(|| editing);
    use_future(move || async move {
        loop {
            let keys: Vec<String> = editing.rows.peek().iter().map(|r| r.key.clone()).collect();
            for key in keys {
                editing.compare(&key).await;
                editing.tell(&key).await;
            }
            ses_ui::sleep(LOOK_EVERY).await;
        }
    });
}

pub(crate) fn use_editing() -> Editing {
    use_context()
}

fn failed(message: String) -> ApiError {
    ApiError { status: 0, message }
}

/// The hashes of all files, or `None` when one cannot be read now, or changed
/// meanwhile.
async fn hashes(work: &Work, seen: &Look) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(work.parts.len());
    for n in 0..work.parts.len() {
        let mut hash = Sha256::new();
        let mut at = 0;
        loop {
            let piece = files::read_path(&work.at(n), at, PIECE_BYTES).ok()?;
            if piece.is_empty() {
                break;
            }
            at += piece.len() as u64;
            hash.update(&piece);
            // The window goes on being drawn meanwhile.
            ses_ui::sleep(Duration::ZERO).await;
        }
        out.push(format!("{:x}", hash.finalize()));
    }
    (work.look() == *seen).then_some(out)
}

fn with_copy(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} (copy).{ext}"),
        _ => format!("{filename} (copy)"),
    }
}

impl Editing {
    fn row(self, key: &str) -> Option<Row> {
        self.rows.peek().iter().find(|r| r.key == key).cloned()
    }

    fn change(mut self, key: &str, f: impl FnOnce(&mut Row)) {
        self.rows.with_mut(|rows| {
            if let Some(row) = rows.iter_mut().find(|r| r.key == key) {
                f(row);
            }
        });
    }

    /// Whether this computer has the file open to edit.
    pub fn has(self, filing: NodeRef) -> bool {
        self.rows.read().iter().any(|r| r.work.filing == filing && !r.work.copy)
    }

    /// Take the hold and open the project's file in its program. A frozen
    /// one is opened as a copy, which becomes a file of its own.
    pub async fn start(mut self, project: NodeRef, file: &ProjectFile) -> Result<(), ApiError> {
        let copy = file.frozen.is_some();
        let open = self.rows.peek().iter().find(|r| r.work.filing == file.filing && r.work.copy == copy).map(|r| r.work.at(0));
        if let Some(open) = open {
            return files::open_file(&open).map_err(failed);
        }
        let api = self.api.peek().clone();
        // What the project has now, not what the screen showed a while ago.
        let file = if copy { file.clone() } else { client::hold(&api, file.filing).await? };
        match self.fetch(&api, project, &file, copy).await {
            Ok(row) => {
                let main = row.work.at(0);
                self.rows.write().push(row);
                files::open_file(&main).map_err(failed)
            }
            Err(e) => {
                if !copy {
                    let _ = client::let_go(&api, file.filing).await;
                }
                Err(e)
            }
        }
    }

    async fn fetch(self, api: &ApiClient, project: NodeRef, file: &ProjectFile, copy: bool) -> Result<Row, ApiError> {
        let edition = &file.edition;
        let mut all = Vec::new();
        if edition.set.is_empty() {
            all.push((files::safe_name(&edition.filename), client::open_edition(api, edition.id, 0).await?));
        } else {
            for (n, part) in edition.set.iter().enumerate() {
                all.push((part.path.clone(), client::open_edition(api, edition.id, n).await?));
            }
        }
        let parts = all.iter().map(|(path, bytes)| Part { path: path.clone(), sha256: format!("{:x}", Sha256::digest(bytes)) }).collect();
        let stem = edition.filename.rsplit_once('.').map_or(edition.filename.as_str(), |(stem, _)| stem);
        let work = Work {
            filing: file.filing,
            project,
            title: file.doc.title.clone(),
            from: edition.id,
            filename: edition.filename.clone(),
            folder: file.folder.clone(),
            copy,
            set: !edition.set.is_empty(),
            dir: files::place_to_edit(stem, &all).map_err(failed)?,
            parts,
        };
        let row = Row { told: now_ms(), ..Row::new(format!("{:020}-{:08x}", now_ms(), rand::random::<u32>()), work) };
        self.keep(&row.key, &row.work).map_err(failed)?;
        Ok(row)
    }

    fn keep(self, key: &str, work: &Work) -> Result<(), String> {
        let kept = self.kept.peek();
        let kept = kept.as_ref().ok_or("SES has no folder on this computer to keep track of the file in")?;
        let bytes = serde_json::to_vec(work).map_err(|e| e.to_string())?;
        kept.put(key, &bytes).map_err(|e| format!("Could not keep track of the file: {e}"))
    }

    /// See if the person saved something.
    async fn compare(self, key: &str) {
        let Some(mut row) = self.row(key).filter(|r| !matches!(r.state, State::Sending(_))) else { return };
        let now = row.work.look();
        let known = row.last == now;
        let rested = row.rested(&now);
        if !known {
            self.change(key, |r| r.last = now.clone());
        }
        if !rested {
            return;
        }
        let Some(hashes) = hashes(&row.work, &now).await else { return };
        let differs = row.work.parts.iter().zip(&hashes).any(|(part, hash)| part.sha256 != *hash);
        self.change(key, |r| {
            // Saved to the project meanwhile: look again.
            if r.work != row.work || matches!(r.state, State::Sending(_)) {
                return;
            }
            r.compared = Some(now);
            r.state = if differs { State::Changed } else { State::Same };
            if differs {
                r.active = now_ms();
                r.says.clear();
            }
        });
    }

    /// Tell the server that the person still edits the file.
    async fn tell(self, key: &str) {
        let now = now_ms();
        let Some(row) = self.row(key).filter(|r| !r.work.copy && now - r.told >= SAY_SO_EVERY) else { return };
        let forgotten = now - row.active > FORGOTTEN;
        self.change(key, |r| r.told = now);
        if forgotten {
            // Said once. A save takes the hold again.
            if row.told - row.active <= FORGOTTEN {
                let api = self.api.peek().clone();
                let _ = client::let_go(&api, row.work.filing).await;
                self.change(key, |r| r.says = "Nothing was saved for four hours, so others can edit it too.".into());
            }
            return;
        }
        let api = self.api.peek().clone();
        // Out of reach is no news: it is asked again in a minute.
        if let Err(e) = client::hold(&api, row.work.filing).await
            && matches!(e.status, 403 | 404 | 409)
        {
            self.change(key, |r| r.says = e.message);
        }
    }

    /// Save what is in the folder to the project: as the next edition, or as
    /// a file of its own.
    fn save(self, key: String, name: String, copy: bool) {
        self.change(&key, |r| {
            r.state = State::Sending(0);
            r.says.clear();
        });
        Runtime::current().spawn(self.scope, async move {
            let done = self.send(&key, name, copy).await;
            self.change(&key, |r| {
                // The next look finds out how it stands.
                (r.state, r.compared) = (State::Changed, None);
                r.says = match done {
                    Ok(says) => {
                        r.state = State::Same;
                        says
                    }
                    Err(e) => format!("Not saved to the project: {}", e.message),
                };
            });
        });
    }

    async fn send(self, key: &str, name: String, copy: bool) -> Result<String, ApiError> {
        let Some(Row { mut work, .. }) = self.row(key) else { return Err(failed("It is no longer open.".into())) };
        let api = self.api.peek().clone();
        let seen = work.look();
        let busy = || failed("a program is still writing the file. Try again in a moment.".into());
        let hashes = hashes(&work, &seen).await.ok_or_else(busy)?;
        let sizes: Vec<u64> = seen.iter().flatten().map(|(size, _)| *size).collect();
        if sizes.len() != work.parts.len() {
            return Err(busy());
        }
        let total = sizes.iter().sum::<u64>().max(1);
        let (mut before, mut shown, mut out) = (0, 0, Vec::new());
        for (n, size) in sizes.into_iter().enumerate() {
            let path = work.at(n);
            let read = async |offset, len| files::read_path(&path, offset, len).map_err(failed);
            let progress = |held: u64| {
                let percent = (before + held) * 100 / total;
                if percent != shown {
                    shown = percent;
                    self.change(key, |r| r.state = State::Sending(percent));
                }
            };
            let transfer = client::send_file(&api, size, read, ses_ui::sleep, progress).await?;
            out.push(SentFile { path: work.parts[n].path.clone(), transfer });
            before += size;
        }
        // Half of one save and half of the next is no file.
        if work.look() != seen {
            return Err(busy());
        }
        let sent = if work.set { Sent::Set(out) } else { Sent::File(out.remove(0).transfer) };
        let says = if copy {
            let title = format!("{} (copy)", work.title);
            let filename = if work.set { work.filename.clone() } else { with_copy(&work.filename) };
            let meta = UploadMeta { filename: filename.clone(), title: title.clone(), folder: work.folder.clone(), ..Default::default() };
            let filed = client::upload_to_project(&api, work.project, &meta, &sent).await?;
            (work.filing, work.from, work.title, work.filename, work.copy) = (filed.filing, filed.edition.id, title, filename, false);
            format!("Saved to the project as {}.", work.title)
        } else {
            let meta = NewEdition { filename: work.filename.clone(), name, from: Some(work.from), copy_products: true, ..Default::default() };
            let Saved { saved, file } = client::save_edition(&api, work.filing, &meta, &sent).await?;
            work.from = saved.id;
            if saved.id == file.edition.id {
                format!("Saved to the project as {}.", saved.label())
            } else {
                format!("Saved as {}. The project stays at {}, because someone else changed the file or is editing it. Choose one under Editions.", saved.label(), file.edition.label())
            }
        };
        for (part, hash) in work.parts.iter_mut().zip(hashes) {
            part.sha256 = hash;
        }
        // The project has it either way.
        let kept = self.keep(key, &work);
        self.change(key, |r| {
            r.work = work;
            (r.active, r.told) = (now_ms(), 0);
        });
        kept.map_err(failed)?;
        Ok(says)
    }

    /// Stop. The files go when the project has them; a change it does not
    /// have stays in its folder.
    fn finish(mut self, key: String) {
        let Some(row) = self.row(&key) else { return };
        self.rows.with_mut(|rows| rows.retain(|r| r.key != key));
        if let Some(kept) = self.kept.peek().as_ref() {
            kept.remove(&key);
        }
        Runtime::current().spawn(self.scope, async move {
            let api = self.api.peek().clone();
            if !row.work.copy {
                // When this does not arrive, the hold runs out by itself.
                let _ = client::let_go(&api, row.work.filing).await;
            }
            let seen = row.work.look();
            let same = hashes(&row.work, &seen).await.is_some_and(|now| now.iter().zip(&row.work.parts).all(|(hash, part)| *hash == part.sha256));
            if same {
                files::clear_away(&row.work.dir, row.work.parts.iter().map(|p| p.path.as_str()));
            }
        });
    }
}

const CSS: &str = r#"
.lib-editing { position: sticky; top: 0; z-index: 5; background: var(--card); border: 1px solid var(--line-soft); border-radius: 8px; padding: 4px 12px; margin: 0 0 12px; }
.lib-editing .lib-edit { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 6px 0; }
.lib-editing .lib-edit > span { overflow-wrap: anywhere; }
.lib-editing .field { margin: 0; }
"#;

/// The files this person is editing, above every page: they come back from
/// Word to whatever page was open.
#[component]
pub fn EditingBar() -> Element {
    let editing = use_editing();
    let rows = editing.rows.read().clone();
    if rows.is_empty() {
        return rsx! {};
    }
    rsx! {
        style { {CSS} }
        div { class: "lib-editing",
            for row in rows {
                EditingRow { key: "{row.key}", row }
            }
        }
    }
}

#[component]
fn EditingRow(row: Row) -> Element {
    let editing = use_editing();
    let mut name = use_signal(String::new);
    let mut trouble = use_signal(String::new);
    let Row { key, work, state, says, .. } = row;
    let main = work.at(0);
    let (save_key, beside_key, done_key) = (key.clone(), key.clone(), key.clone());
    let copy = work.copy;
    let changed = state == State::Changed;
    let refused = changed && !says.is_empty();
    rsx! {
        div { class: "lib-edit",
            strong { "{work.title}" }
            span { class: if changed { "" } else { "muted" },
                match state {
                    State::Same if copy => "A copy is open. Save it in its program and SES offers to add it to the project.".to_string(),
                    State::Same => "You are editing it. Save it in its program and SES offers it as a new edition.".to_string(),
                    State::Changed => "You saved a change. The project does not have it yet.".to_string(),
                    State::Sending(percent) => format!("Saving to the project, {percent}%"),
                }
            }
            if changed {
                if !copy {
                    TextEntry { text: name(), placeholder: "Edition name, if it has one", compact: true, on_text: move |t| name.set(t) }
                }
                Button { small: true, primary: true,
                    onclick: move |_| { editing.save(save_key.clone(), name.peek().clone(), copy); name.set(String::new()); },
                    if copy { "Add it to the project" } else { "Save as a new edition" }
                }
                if refused && !copy {
                    Button { small: true, onclick: move |_| editing.save(beside_key.clone(), String::new(), true), "Save as a file of its own" }
                }
            }
            if !matches!(state, State::Sending(_)) {
                Commands {
                    Button { small: true, onclick: move |_| trouble.set(files::open_file(&main).err().unwrap_or_default()), "Open again" }
                    if changed {
                        ConfirmButton { label: "Done".to_string(), confirm_label: "Stop without saving".to_string(), small: true, danger: true,
                            prompt: Some(format!("The project will not have the change. It stays in {}.", work.dir.display())),
                            on_confirm: move |()| editing.finish(done_key.clone()) }
                    } else {
                        Button { small: true, onclick: move |_| editing.finish(done_key.clone()), "Done" }
                    }
                }
            }
            if !says.is_empty() {
                span { class: if refused { "" } else { "muted" }, "{says}" }
            }
            if !trouble.read().is_empty() {
                span { "{trouble}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(dir: &str) -> Row {
        let dir = std::env::temp_dir().join(format!("ses-editing-{}-{dir}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"one").unwrap();
        let id = NodeRef::new(57, 1);
        let part = Part { path: "a.txt".into(), sha256: format!("{:x}", Sha256::digest(b"one")) };
        let work = Work {
            filing: id, project: id, title: "a".into(), from: id, filename: "a.txt".into(), folder: String::new(),
            copy: false, set: false, dir, parts: vec![part],
        };
        Row::new("1".into(), work)
    }

    #[test]
    fn a_save_is_looked_at_once_it_has_come_to_rest() {
        let mut row = row("rest");
        let first: Look = vec![Some((3, 1))];
        assert!(!row.rested(&first), "it may still be being written");
        assert!(row.rested(&first));
        row.compared = Some(first.clone());
        assert!(!row.rested(&first), "nothing new");
        assert!(!row.rested(&vec![None]) && !row.rested(&vec![None]), "Word is putting the new one in its place");
        let next: Look = vec![Some((5, 2))];
        assert!(!row.rested(&next));
        assert!(row.rested(&next));
    }

    #[tokio::test]
    async fn contents_that_change_while_they_are_read_are_not_taken() {
        let row = row("hash");
        let seen = row.work.look();
        assert_eq!(seen[0].unwrap().0, 3);
        assert_eq!(hashes(&row.work, &seen).await.unwrap(), [row.work.parts[0].sha256.clone()]);
        std::fs::write(row.work.at(0), b"other").unwrap();
        assert_eq!(hashes(&row.work, &seen).await, None);
        assert_ne!(hashes(&row.work, &row.work.look()).await.unwrap()[0], row.work.parts[0].sha256);
        std::fs::remove_file(row.work.at(0)).unwrap();
        assert_eq!(hashes(&row.work, &row.work.look()).await, None);
        std::fs::remove_dir_all(&row.work.dir).unwrap();
    }

    #[test]
    fn a_copy_says_that_it_is_one() {
        assert_eq!(with_copy("S-1.v2.dwg"), "S-1.v2 (copy).dwg");
        assert_eq!(with_copy("notes"), "notes (copy)");
    }
}
