//! Reading what is inside the files, and searching it (ADR 0223).
//!
//! One file at a time, on a thread of its own, after it is stored: nobody's
//! save waits for it. A reading is kept by the file's hash, so each file is
//! read once however many projects have it. The words are searched in
//! memory; the pages are opened to show the place.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock, Weak};
use std::time::Duration;

use ses_ports::blobs::BlobHash;
use ses_ports::readings::{DerivedStore, FileReader, Reading};
use ses_ports::{GraphExt, NodeRef, Principal, SesError, SesResult, spaces};

use super::service::LibraryService;
use super::store::{EditionNode, OfferNode, Stored};
use super::words::{self, Index};
use crate::dto::*;

/// Files a search lists, and the most it opens to find the places.
const LISTED: usize = 50;
const OPENED: usize = 300;
/// Places shown of one file.
const PLACES: usize = 4;
/// A file that could not be given to its reader is tried again after this,
/// so many times.
const AGAIN: Duration = Duration::from_secs(20);
const TRIES: u32 = 3;

/// The names of what is kept of a file, for the readers of one version.
pub fn kept(version: u32) -> [String; 2] {
    [format!("words-{version}"), format!("picture-{version}")]
}

#[derive(Clone)]
struct Wanted {
    hash: BlobHash,
    media: String,
    size: u64,
    tries: u32,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Wanted>,
    /// In `waiting`, or being read now.
    left: HashSet<BlobHash>,
    stop: bool,
}

/// What of a reading is shown without opening it.
#[derive(Clone)]
struct About {
    pages: u32,
    pixels: Option<[u32; 2]>,
    picture: bool,
    problem: String,
}

pub(super) struct Readings {
    reader: Box<dyn FileReader>,
    derived: Box<dyn DerivedStore>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    index: RwLock<Index>,
    about: RwLock<HashMap<BlobHash, About>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Readings {
    fn drop(&mut self) {
        lock(&self.queue.0).stop = true;
        self.queue.1.notify_all();
    }
}

impl Readings {
    fn ask(&self, wanted: Wanted, first: bool) {
        if !self.reader.reads(&wanted.media) || self.about.read().unwrap_or_else(PoisonError::into_inner).contains_key(&wanted.hash) {
            return;
        }
        let mut queue = lock(&self.queue.0);
        if queue.left.insert(wanted.hash) {
            if first { queue.waiting.push_front(wanted) } else { queue.waiting.push_back(wanted) }
            self.queue.1.notify_all();
        }
    }

    fn reading(&self, hash: &BlobHash) -> SesResult<Option<Reading>> {
        let [words, _] = kept(self.reader.version());
        Ok(self.derived.get(hash, &words)?.and_then(|bytes| minicbor::decode(&bytes).ok()))
    }

    fn picture(&self, hash: &BlobHash) -> SesResult<Option<Vec<u8>>> {
        let [_, picture] = kept(self.reader.version());
        self.derived.get(hash, &picture)
    }

    fn know(&self, hash: BlobHash, reading: &Reading, picture: bool) {
        self.index.write().unwrap_or_else(PoisonError::into_inner).add(hash, reading);
        let about = About { pages: reading.pages, pixels: reading.pixels, picture, problem: reading.problem.clone() };
        self.about.write().unwrap_or_else(PoisonError::into_inner).insert(hash, about);
    }

    /// Take up one file: what is kept of it, or a new reading.
    fn take(&self, library: &LibraryService, wanted: &Wanted) -> SesResult<()> {
        if let Some(reading) = self.reading(&wanted.hash)? {
            let picture = self.picture(&wanted.hash)?.is_some();
            self.know(wanted.hash, &reading, picture);
            return Ok(());
        }
        let file = library.open_stored(wanted.hash, &wanted.media, wanted.size)?;
        let (reading, picture) = self.reader.read(&wanted.media, wanted.size, &mut |at, len| library.read_part(&file, at, len))?;
        let [words, small] = kept(self.reader.version());
        // The words last: they say that all of it is there.
        if !picture.is_empty() {
            self.derived.put(&wanted.hash, &small, &picture)?;
        }
        let bytes = minicbor::to_vec(&reading).map_err(|e| SesError::Internal(e.to_string()))?;
        self.derived.put(&wanted.hash, &words, &bytes)?;
        self.know(wanted.hash, &reading, !picture.is_empty());
        Ok(())
    }
}

/// Read file after file until the library is gone.
fn work(library: Weak<LibraryService>, queue: Arc<(Mutex<Queue>, Condvar)>) {
    loop {
        let mut wanted = {
            let mut held = lock(&queue.0);
            loop {
                if held.stop {
                    return;
                }
                if let Some(next) = held.waiting.pop_front() {
                    break next;
                }
                held = queue.1.wait(held).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Some(library) = library.upgrade() else { return };
        let Some(readings) = library.readings.get() else { return };
        let outcome = readings.take(&library, &wanted);
        let mut held = lock(&queue.0);
        match outcome {
            Ok(()) => {
                held.left.remove(&wanted.hash);
            }
            Err(e) => {
                wanted.tries += 1;
                tracing::warn!("a file was not read: {e}");
                if wanted.tries >= TRIES {
                    // The next start tries again.
                    held.left.remove(&wanted.hash);
                } else {
                    let alone = held.waiting.is_empty();
                    held.waiting.push_back(wanted);
                    if alone && !held.stop {
                        drop(library);
                        drop(queue.1.wait_timeout(held, AGAIN));
                    }
                }
            }
        }
    }
}

impl LibraryService {
    /// Begin to read what is inside the files: those kept already, then each
    /// new one. Called once, by the server.
    pub fn read_files(self: &Arc<Self>, reader: Box<dyn FileReader>, derived: Box<dyn DerivedStore>) -> SesResult<()> {
        let queue = Arc::<(Mutex<Queue>, Condvar)>::default();
        let readings = Arc::new(Readings { reader, derived, queue: queue.clone(), index: RwLock::default(), about: RwLock::default() });
        if self.readings.set(readings.clone()).is_err() {
            return Err(SesError::Internal("the files are being read already".into()));
        }
        // By edition and offer, never by blob: an old one holds a whole file.
        let editions = self.graph.list_records::<EditionNode>(spaces::LIBRARY_EDITION)?.into_iter().map(|(_, e)| e.stored());
        let offers = self.graph.list_records::<OfferNode>(spaces::LIBRARY_OFFER)?.into_iter();
        for stored in editions.chain(offers.map(|(_, o)| Stored::of(&o.sha256, o.byte_len, &o.media, &o.set))) {
            for (sha256, media, size) in stored?.files() {
                readings.ask(Wanted { hash: sha256.parse()?, media, size, tries: 0 }, false);
            }
        }
        let library = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("file readings".into())
            .spawn(move || work(library, queue))
            .map_err(|e| SesError::Internal(format!("the file reader did not start: {e}")))?;
        Ok(())
    }

    /// Read new files before the ones that wait.
    pub(super) fn read_soon(&self, stored: &Stored) {
        let Some(readings) = self.readings.get() else { return };
        for (sha256, media, size) in stored.files().into_iter().rev() {
            if let Ok(hash) = sha256.parse() {
                readings.ask(Wanted { hash, media, size, tries: 0 }, true);
            }
        }
    }

    pub(super) fn read_of(&self, media: &str, sha256: &str) -> ReadDto {
        let (Some(readings), Ok(hash)) = (self.readings.get(), sha256.parse::<BlobHash>()) else { return ReadDto::default() };
        if let Some(a) = readings.about.read().unwrap_or_else(PoisonError::into_inner).get(&hash).cloned() {
            return ReadDto { waiting: false, pages: a.pages, pixels: a.pixels, picture: a.picture, problem: a.problem };
        }
        ReadDto { waiting: readings.reader.reads(media) && lock(&readings.queue.0).left.contains(&hash), ..Default::default() }
    }

    /// What was read out of a file, if it was.
    pub(super) fn reading_of(&self, sha256: &str) -> SesResult<Option<Reading>> {
        self.readings.get().map_or(Ok(None), |r| r.reading(&sha256.parse()?))
    }

    /// The small picture of an edition's main file.
    pub fn picture(&self, p: &Principal, id: NodeRef) -> SesResult<Vec<u8>> {
        let sha256 = self.edition_for(p, id)?.node.sha256;
        let picture = match self.readings.get() {
            Some(readings) => readings.picture(&sha256.parse()?)?,
            None => None,
        };
        picture.ok_or_else(|| SesError::NotFound("There is no picture of this file".into()))
    }

    /// Search inside the files of a project, at the editions it is at, or
    /// inside the latest edition of every document the person may read. Only
    /// files from those lists are looked at, so nobody hears of another.
    pub fn search(&self, p: &Principal, project: Option<NodeRef>, asked: &str) -> SesResult<SearchDto> {
        let items: Vec<(NodeRef, Option<NodeRef>, String, EditionDto)> = match project {
            Some(project) => self.files_of(p, project, "", "")?.files.into_iter().map(|f| (f.doc.id, Some(f.filing), f.doc.title, f.edition)).collect(),
            None => self.docs(p, "")?.into_iter().map(|d| (d.id, None, d.title, d.edition)).collect(),
        };
        let Some(readings) = self.readings.get() else { return Ok(SearchDto::default()) };
        let asked: Vec<String> = words::words(asked).map(|(_, w)| w).collect();
        if asked.is_empty() {
            return Err(SesError::Invalid("Type a word to search for".into()));
        }
        let with = readings.index.read().unwrap_or_else(PoisonError::into_inner).with(&asked);
        let left = lock(&readings.queue.0).left.clone();
        let (mut out, mut opened, mut waiting) = (SearchDto::default(), 0, HashSet::new());
        let mut found = Vec::new();
        for (doc, filing, title, edition) in items {
            let (mut places, mut pages) = (Vec::new(), 0);
            for (file, hash) in self.files_in(&edition)? {
                if left.contains(&hash) {
                    waiting.insert(hash);
                }
                if !with.contains(&hash) {
                    continue;
                }
                if opened == OPENED {
                    out.more = true;
                    break;
                }
                opened += 1;
                let Some(reading) = readings.reading(&hash)? else { continue };
                for (n, page) in reading.words.iter().enumerate() {
                    let Some(hit) = words::find(&page.words, &asked) else { continue };
                    pages += 1;
                    // Slides and sheets count as well as pages do.
                    let number = if reading.pages > 0 || reading.words.len() > 1 { n as u32 + 1 } else { 0 };
                    let place = PlaceDto { file: file.clone(), page: number, name: page.name.clone(), before: hit.before, hit: hit.hit, after: hit.after };
                    places.push((!hit.together, place));
                }
            }
            if places.is_empty() {
                continue;
            }
            // Stable, so pages stay in order.
            places.sort_by_key(|(apart, _)| *apart);
            let apart = places[0].0;
            let places = places.into_iter().take(PLACES).map(|(_, place)| place).collect();
            found.push((apart, FoundDto { doc, filing, title, edition, places, pages }));
        }
        found.sort_by_key(|(apart, f)| (*apart, std::cmp::Reverse(f.pages)));
        out.more |= found.len() > LISTED;
        out.found = found.into_iter().take(LISTED).map(|(_, f)| f).collect();
        out.waiting = waiting.len();
        Ok(out)
    }

    /// The files of an edition, each with its place in the set. The main one
    /// has none.
    fn files_in(&self, edition: &EditionDto) -> SesResult<Vec<(String, BlobHash)>> {
        let mut out = vec![(String::new(), edition.sha256.parse()?)];
        if !edition.set.is_empty() {
            let node: EditionNode = self.graph.get_record(&edition.id)?.ok_or_else(|| SesError::NotFound("No such edition".into()))?;
            for part in node.set.unwrap_or_default().into_iter().skip(1) {
                out.push((part.path, part.sha256.parse()?));
            }
        }
        Ok(out)
    }

    /// Files still to be read.
    pub fn left_to_read(&self) -> usize {
        self.readings.get().map_or(0, |r| lock(&r.queue.0).left.len())
    }
}
