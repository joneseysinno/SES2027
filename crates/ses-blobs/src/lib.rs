//! The file store: the bytes of outside files, in `<data>/files` beside the
//! ledger (ADR 0198). See `docs/architecture/files.md`.
//!
//! ```text
//! files/lock               held by whoever has the store open
//! files/incoming/<id>      an upload under way, and <id>.about beside it
//! files/ab/cd/<hash>       a plain file, named by its SHA-256
//! files/ab/cd/<name>.ses   a sealed file, named by a keyed hash of it
//! ```
//!
//! A file is never changed. It is written in `incoming`, flushed, read back
//! and hashed, and only then moved to its name, so a crash leaves either the
//! whole file or an upload that can go on.

mod derived;
mod form;

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;
use ses_ports::blobs::{BlobHash, BlobStore, PIECE_UNIT, StoredBlob, UploadId, UploadState, missing};
use ses_ports::{SesError, SesResult};
use sha2::{Digest, Sha256};

pub use derived::{DERIVED_DIR, LocalDerived};
pub use form::FilesKey;
use form::{Body, UNIT};

/// The folder in the data folder.
pub const FILES_DIR: &str = "files";
const INCOMING: &str = "incoming";
const SEALED: &str = "ses";
/// Room left on the disk for the ledger when an upload begins.
const SPARE: u64 = 256 * 1024 * 1024;
/// Bytes read at a time when a whole file is checked or copied.
const STRIDE: u64 = 16 * UNIT;
/// An upload nobody has added to for this long is dropped at the next start.
pub const UPLOAD_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub struct LocalBlobs {
    root: PathBuf,
    key: Option<FilesKey>,
    /// Write new files plain although there is a key.
    plain: bool,
    /// One call at a time for each upload.
    uploads: Mutex<HashMap<UploadId, Arc<Mutex<()>>>>,
    /// One file at a time takes its name.
    naming: Mutex<()>,
    _lock: File,
}

/// A file on the disk under its final name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub sealed: bool,
    /// Bytes on the disk.
    pub len: u64,
    pub modified: SystemTime,
}

impl LocalBlobs {
    /// Open the store in `data_dir`, making it if it is not there. With a
    /// key, new files are sealed; plain ones from before still read.
    pub fn open(data_dir: &Path, key: Option<FilesKey>) -> SesResult<Self> {
        let root = data_dir.join(FILES_DIR);
        std::fs::create_dir_all(root.join(INCOMING)).map_err(|e| disk(&root, e))?;
        let path = root.join("lock");
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| disk(&path, e))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(SesError::Conflict(format!(
                    "stop the server first: the files in {} are in use",
                    root.display()
                )));
            }
            Err(TryLockError::Error(e)) => return Err(disk(&path, e)),
        }
        Ok(Self {
            root,
            key,
            plain: false,
            uploads: Mutex::default(),
            naming: Mutex::default(),
            _lock: lock,
        })
    }

    /// [`Self::open`], writing new files plain: for turning sealed ones back.
    pub fn open_to_unseal(data_dir: &Path, key: FilesKey) -> SesResult<Self> {
        Ok(Self { plain: true, ..Self::open(data_dir, Some(key))? })
    }

    pub fn key(&self) -> Option<&FilesKey> {
        self.key.as_ref()
    }

    /// Whether new files are sealed.
    pub fn seals(&self) -> bool {
        self.key.is_some() && !self.plain
    }

    /// The key new files are written with.
    fn new_key(&self) -> Option<&FilesKey> {
        self.key.as_ref().filter(|_| !self.plain)
    }

    fn sealed_path(&self, hash: &BlobHash) -> Option<PathBuf> {
        let name = self.key.as_ref()?.name(hash);
        Some(shelf(&self.root, &name).with_extension(SEALED))
    }

    fn plain_path(&self, hash: &BlobHash) -> PathBuf {
        shelf(&self.root, &hash.to_string())
    }

    /// Where a new file goes.
    fn new_path(&self, hash: &BlobHash) -> PathBuf {
        self.sealed_path(hash).filter(|_| self.seals()).unwrap_or_else(|| self.plain_path(hash))
    }

    /// The file `hash` and where it is, sealed or plain.
    fn find(&self, hash: &BlobHash) -> SesResult<Option<(PathBuf, Body)>> {
        if let Some(path) = self.sealed_path(hash)
            && let Some(body) = open(&path, self.key.as_ref())?
        {
            return Ok(Some((path, body)));
        }
        let path = self.plain_path(hash);
        Ok(open(&path, None)?.map(|body| (path, body)))
    }

    fn held(&self, hash: &BlobHash) -> SesResult<(PathBuf, Body)> {
        self.find(hash)?.ok_or_else(|| missing(hash))
    }

    fn incoming(&self, id: UploadId) -> PathBuf {
        self.root.join(INCOMING).join(id.to_string())
    }

    fn lock_of(&self, id: UploadId) -> Arc<Mutex<()>> {
        self.uploads.lock().entry(id).or_default().clone()
    }

    fn open_upload(&self, id: UploadId) -> SesResult<(UploadState, Body)> {
        let path = self.incoming(id);
        let gone = || SesError::NotFound("That upload is not here any more. Start it again.".into());
        let about = match std::fs::read_to_string(path.with_extension("about")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(gone()),
            other => other.map_err(|e| disk(&path, e))?,
        };
        let (size, owner) = about.split_once('\n').ok_or_else(gone)?;
        let size: u64 = size.parse().map_err(|_| gone())?;
        let file = match OpenOptions::new().read(true).write(true).open(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(gone()),
            other => other.map_err(|e| disk(&path, e))?,
        };
        let body = Body::open(file, self.new_key(), Some(size)).map_err(|e| match e.kind() {
            // Begun under another key, or cut off in its first write.
            io::ErrorKind::InvalidData => gone(),
            _ => disk(&path, e),
        })?;
        let held = body.held().map_err(|e| disk(&path, e))?;
        Ok((UploadState { owner: owner.to_string(), size, held }, body))
    }

    fn drop_upload(&self, id: UploadId) -> SesResult<()> {
        let path = self.incoming(id);
        // The bytes last: `about` without bytes is an upload that is gone.
        for path in [path.with_extension("about"), path] {
            remove(&path)?;
        }
        self.uploads.lock().remove(&id);
        Ok(())
    }

    /// Drop uploads nobody has added to for `older`. Answers how many.
    pub fn drop_old_uploads(&self, older: Duration) -> SesResult<usize> {
        let dir = self.root.join(INCOMING);
        let mut dropped = 0;
        for entry in std::fs::read_dir(&dir).map_err(|e| disk(&dir, e))? {
            let entry = entry.map_err(|e| disk(&dir, e))?;
            let modified = match entry.metadata().and_then(|m| m.modified()) {
                // An `about` that went with its upload a moment ago.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                other => other.map_err(|e| disk(&dir, e))?,
            };
            if modified.elapsed().unwrap_or_default() < older {
                continue;
            }
            let path = entry.path();
            // `about` is written once, so its own age says nothing.
            if path.extension().is_some() {
                if !path.with_extension("").exists() {
                    remove(&path)?;
                }
                continue;
            }
            remove(&path.with_extension("about"))?;
            remove(&path)?;
            dropped += 1;
        }
        Ok(dropped)
    }

    /// Every file under its final name.
    pub fn found(&self) -> SesResult<Vec<Found>> {
        let mut out = Vec::new();
        for first in subfolders(&self.root)? {
            for second in subfolders(&first)? {
                for entry in std::fs::read_dir(&second).map_err(|e| disk(&second, e))? {
                    let path = entry.map_err(|e| disk(&second, e))?.path();
                    let about = std::fs::metadata(&path).map_err(|e| disk(&path, e))?;
                    if about.is_file() {
                        out.push(Found {
                            sealed: path.extension().is_some_and(|e| e == SEALED),
                            len: about.len(),
                            modified: about.modified().map_err(|e| disk(&path, e))?,
                            path,
                        });
                    }
                }
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    /// Files that are none of `wanted`.
    pub fn unused(&self, wanted: &HashSet<BlobHash>) -> SesResult<Vec<Found>> {
        let known: HashSet<PathBuf> = wanted
            .iter()
            .flat_map(|hash| [Some(self.plain_path(hash)), self.sealed_path(hash)])
            .flatten()
            .collect();
        let mut out = self.found()?;
        out.retain(|found| !known.contains(&found.path));
        Ok(out)
    }

    /// Delete a file [`Self::unused`] answered.
    pub fn delete(&self, found: &Found) -> SesResult<()> {
        remove(&found.path)
    }

    /// Turn every file into the form new files get: sealed, or plain. The
    /// old files go to `keep`. Stopped part way, it goes on when run again.
    /// Answers how many it turned.
    pub fn change_form(&self, keep: &Path) -> SesResult<usize> {
        let mut turned = 0;
        for found in self.found()? {
            if found.sealed == self.seals() {
                continue;
            }
            let key = found.sealed.then_some(self.key.as_ref()).flatten();
            let mut body = open(&found.path, key)?.ok_or_else(|| disk(&found.path, "it is gone"))?;
            let hash = hash_of(&mut body).map_err(|e| disk(&found.path, e))?;
            // Never carry damage over as if it were a new file.
            let named = if found.sealed { self.sealed_path(&hash) } else { Some(self.plain_path(&hash)) };
            if named.as_ref() != Some(&found.path) {
                return Err(damaged(&found.path));
            }
            if !self.is_healthy(&self.new_path(&hash), &hash) {
                let id = self.begin("change of form", body.size)?;
                let mut at = 0;
                while at < body.size {
                    let piece = body.read(at, STRIDE).map_err(|e| disk(&found.path, e))?;
                    at = self.append(id, at, &piece)?.held;
                }
                self.finish(id)?;
                if !self.is_healthy(&self.new_path(&hash), &hash) {
                    return Err(disk(&found.path, "it did not copy the same"));
                }
            }
            drop(body);
            let kept = keep.join(found.path.strip_prefix(&self.root).expect("found in the store"));
            std::fs::create_dir_all(kept.parent().expect("a file is on a shelf"))
                .and_then(|()| std::fs::rename(&found.path, &kept))
                .map_err(|e| disk(&kept, e))?;
            turned += 1;
        }
        Ok(turned)
    }

    /// Copy a file as it lies on the disk into `other`, for a backup or a
    /// restore, and check the copy. A copy that is there already is taken as
    /// good by its length, or with `read_all` by its bytes. Answers whether
    /// anything was copied.
    pub fn copy_into(&self, other: &LocalBlobs, hash: &BlobHash, read_all: bool) -> SesResult<bool> {
        let (from, body) = self.held(hash)?;
        drop(body);
        let to = other.root.join(from.strip_prefix(&self.root).expect("found in the store"));
        let len = |path: &Path| std::fs::metadata(path).map(|m| m.len());
        if len(&to).ok() == len(&from).ok() && (!read_all || other.is_healthy(&to, hash)) {
            return Ok(false);
        }
        self.verify(hash)?;
        let partial = other.incoming(UploadId(rand::random()));
        std::fs::copy(&from, &partial)
            .and_then(|_| OpenOptions::new().write(true).open(&partial)?.sync_all())
            .map_err(|e| disk(&partial, e))?;
        put_on_shelf(&other.root, &partial, &to)?;
        if !other.is_healthy(&to, hash) {
            return Err(damaged(&to));
        }
        Ok(true)
    }

    /// Whether the file at `path` is there and holds what `hash` names.
    fn is_healthy(&self, path: &Path, hash: &BlobHash) -> bool {
        let sealed = path.extension().is_some_and(|e| e == SEALED);
        let key = sealed.then_some(self.key.as_ref()).flatten();
        open(path, key).ok().flatten().is_some_and(|mut body| hash_of(&mut body).is_ok_and(|found| found == *hash))
    }
}

impl BlobStore for LocalBlobs {
    fn begin(&self, owner: &str, size: u64) -> SesResult<UploadId> {
        if size == 0 {
            return Err(SesError::Invalid("The file is empty".into()));
        }
        if let Ok(free) = fs4::available_space(&self.root)
            && size.saturating_add(SPARE) > free
        {
            return Err(SesError::Conflict(format!(
                "The server's disk has no room for this file. It is {} MB and {} MB are free.",
                size.div_ceil(1 << 20),
                free >> 20
            )));
        }
        let id = UploadId(rand::random());
        let path = self.incoming(id);
        let fail = |e| disk(&path, e);
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(&path).map_err(fail)?;
        let body = Body::start(file, self.new_key(), size).map_err(fail)?;
        body.sync().map_err(fail)?;
        // An owner is one line of its own.
        let owner = owner.replace(['\r', '\n'], " ");
        let about = path.with_extension("about");
        File::create(&about)
            .and_then(|mut f| {
                f.write_all(format!("{size}\n{owner}").as_bytes())?;
                f.sync_all()
            })
            .and_then(|()| sync_dir(&self.root.join(INCOMING)))
            .map_err(|e| disk(&about, e))?;
        Ok(id)
    }

    fn upload(&self, id: UploadId) -> SesResult<UploadState> {
        let lock = self.lock_of(id);
        let _one = lock.lock();
        self.open_upload(id).map(|(state, _)| state)
    }

    fn append(&self, id: UploadId, offset: u64, piece: &[u8]) -> SesResult<UploadState> {
        let lock = self.lock_of(id);
        let _one = lock.lock();
        let (mut state, mut body) = self.open_upload(id)?;
        if offset != state.held {
            return Err(SesError::Conflict(format!(
                "The upload goes on at byte {}, not {offset}",
                state.held
            )));
        }
        let end = offset + piece.len() as u64;
        if end > state.size {
            return Err(SesError::Invalid("That is more than the file was said to hold".into()));
        }
        if end != state.size && !end.is_multiple_of(PIECE_UNIT) {
            return Err(SesError::Invalid(format!(
                "Every piece but the last is a whole number of {PIECE_UNIT} bytes"
            )));
        }
        if !piece.is_empty() {
            body.write(offset, piece).map_err(|e| disk(&self.incoming(id), e))?;
        }
        state.held = end;
        Ok(state)
    }

    fn finish(&self, id: UploadId) -> SesResult<StoredBlob> {
        let lock = self.lock_of(id);
        let _one = lock.lock();
        let (state, mut body) = self.open_upload(id)?;
        if state.held != state.size {
            return Err(SesError::Conflict(format!(
                "The upload is not whole: {} of {} bytes are here",
                state.held, state.size
            )));
        }
        let from = self.incoming(id);
        // What the disk holds, not what was sent.
        let hash = hash_of(&mut body).map_err(|e| disk(&from, e))?;
        body.sync().map_err(|e| disk(&from, e))?;
        drop(body);
        let to = self.new_path(&hash);
        let _naming = self.naming.lock();
        // A healthy copy stays. A damaged one is what this upload mends.
        if !self.is_healthy(&to, &hash) {
            put_on_shelf(&self.root, &from, &to)?;
        }
        if let Err(e) = self.drop_upload(id) {
            // The file is in. What is left is swept at a later start.
            tracing::warn!("an upload that is done was not cleared: {e}");
        }
        Ok(StoredBlob { hash, size: state.size })
    }

    fn cancel(&self, id: UploadId) -> SesResult<()> {
        let lock = self.lock_of(id);
        let _one = lock.lock();
        self.drop_upload(id)
    }

    fn size(&self, hash: &BlobHash) -> SesResult<Option<u64>> {
        Ok(self.find(hash)?.map(|(_, body)| body.size))
    }

    fn read(&self, hash: &BlobHash, offset: u64, len: u64) -> SesResult<Vec<u8>> {
        let (path, mut body) = self.held(hash)?;
        body.read(offset, len).map_err(|e| disk(&path, e))
    }

    fn verify(&self, hash: &BlobHash) -> SesResult<StoredBlob> {
        let (path, mut body) = self.held(hash)?;
        let found = hash_of(&mut body).map_err(|e| disk(&path, e))?;
        if found != *hash {
            return Err(damaged(&path));
        }
        Ok(StoredBlob { hash: found, size: body.size })
    }
}

/// Move a flushed file to its name, so that it lasts through a power cut.
fn put_on_shelf(root: &Path, from: &Path, to: &Path) -> SesResult<()> {
    let shelf = to.parent().expect("a file is on a shelf");
    let above = shelf.parent().expect("a shelf is in a folder");
    std::fs::create_dir_all(shelf)
        .and_then(|()| std::fs::rename(from, to))
        .and_then(|()| sync_dir(shelf))
        .and_then(|()| sync_dir(above))
        .and_then(|()| sync_dir(root))
        .map_err(|e| disk(to, e))
}

fn damaged(path: &Path) -> SesError {
    SesError::Internal(format!("{} is damaged: it does not hold the file it is named after", path.display()))
}

fn hash_of(body: &mut Body) -> io::Result<BlobHash> {
    if !body.is_whole()? {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "it has the wrong length"));
    }
    let mut sha = Sha256::new();
    let mut at = 0;
    while at < body.size {
        let part = body.read(at, STRIDE)?;
        at += part.len() as u64;
        sha.update(&part);
    }
    Ok(BlobHash(sha.finalize().into()))
}

/// The SHA-256 of bytes in memory: the name the store will give them.
pub fn hash_bytes(bytes: &[u8]) -> BlobHash {
    BlobHash(Sha256::digest(bytes).into())
}

/// `ab/cd/abcd…`: no folder gets so full that it is slow to list.
fn shelf(root: &Path, name: &str) -> PathBuf {
    root.join(&name[..2]).join(&name[2..4]).join(name)
}

fn open(path: &Path, key: Option<&FilesKey>) -> SesResult<Option<Body>> {
    match File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(disk(path, e)),
        Ok(file) => Body::open(file, key, None).map(Some).map_err(|e| disk(path, e)),
    }
}

fn subfolders(dir: &Path) -> SesResult<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| disk(dir, e))? {
        let entry = entry.map_err(|e| disk(dir, e))?;
        let name = entry.file_name();
        let shelf = name.len() == 2 && name.to_string_lossy().bytes().all(|b| b.is_ascii_hexdigit());
        if shelf && entry.path().is_dir() {
            out.push(entry.path());
        }
    }
    Ok(out)
}

fn remove(path: &Path) -> SesResult<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(disk(path, e)),
        _ => Ok(()),
    }
}

/// A new name in a folder lasts through a power cut once the folder is
/// flushed. Windows has no such call and journals names itself.
fn sync_dir(dir: &Path) -> io::Result<()> {
    if cfg!(unix) { File::open(dir)?.sync_all() } else { Ok(()) }
}

fn disk(path: &Path, why: impl std::fmt::Display) -> SesError {
    SesError::Internal(format!("the file store cannot use {}: {why}", path.display()))
}

#[cfg(test)]
mod tests;
