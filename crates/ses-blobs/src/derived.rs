//! What was made from stored files, in `<data>/derived`: words, small
//! pictures (ADR 0223). All of it can be made again, so any of it may be
//! deleted, and a backup leaves it out. It says what the files say, so it is
//! sealed when they are.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use ses_ports::SesResult;
use ses_ports::blobs::BlobHash;
use ses_ports::readings::DerivedStore;

use crate::form::Body;
use crate::{FilesKey, SEALED, disk, hash_bytes, open, remove, shelf, subfolders};

/// The folder in the data folder.
pub const DERIVED_DIR: &str = "derived";

pub struct LocalDerived {
    root: PathBuf,
    key: Option<FilesKey>,
}

impl LocalDerived {
    /// Open or make the folder. `key` is the one new files are sealed with.
    pub fn open(data_dir: &Path, key: Option<FilesKey>) -> SesResult<Self> {
        let root = data_dir.join(DERIVED_DIR);
        std::fs::create_dir_all(&root).map_err(|e| disk(&root, e))?;
        // What a stop left half written.
        for entry in std::fs::read_dir(&root).map_err(|e| disk(&root, e))? {
            let path = entry.map_err(|e| disk(&root, e))?.path();
            if path.is_file() {
                remove(&path)?;
            }
        }
        Ok(Self { root, key })
    }

    /// Delete all of it, for when the files get another key or none.
    pub fn forget(data_dir: &Path) -> SesResult<()> {
        let root = data_dir.join(DERIVED_DIR);
        match std::fs::remove_dir_all(&root) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(disk(&root, e)),
            _ => Ok(()),
        }
    }

    fn path(&self, file: &BlobHash, what: &str) -> PathBuf {
        let name = hash_bytes(format!("{what} of {file}").as_bytes());
        match &self.key {
            Some(key) => shelf(&self.root, &key.name(&name)).with_extension(SEALED),
            None => shelf(&self.root, &name.to_string()),
        }
    }

    /// Delete what was made from other files than these, or is not one of
    /// `whats`. Answers how many.
    pub fn keep_only(&self, files: &HashSet<BlobHash>, whats: &[String]) -> SesResult<usize> {
        let known: HashSet<PathBuf> = files.iter().flat_map(|file| whats.iter().map(|what| self.path(file, what))).collect();
        let mut gone = 0;
        for first in subfolders(&self.root)? {
            for second in subfolders(&first)? {
                for entry in std::fs::read_dir(&second).map_err(|e| disk(&second, e))? {
                    let path = entry.map_err(|e| disk(&second, e))?.path();
                    if !known.contains(&path) {
                        remove(&path)?;
                        gone += 1;
                    }
                }
            }
        }
        Ok(gone)
    }
}

impl DerivedStore for LocalDerived {
    fn get(&self, file: &BlobHash, what: &str) -> SesResult<Option<Vec<u8>>> {
        let path = self.path(file, what);
        let read = || -> SesResult<Option<Vec<u8>>> {
            let Some(mut body) = open(&path, self.key.as_ref())? else { return Ok(None) };
            let size = body.size;
            body.read(0, size).map(Some).map_err(|e| disk(&path, e))
        };
        // Damaged is as good as gone: it is made again.
        Ok(read().unwrap_or_else(|e| {
            tracing::warn!("{e}");
            None
        }))
    }

    fn put(&self, file: &BlobHash, what: &str, bytes: &[u8]) -> SesResult<()> {
        let to = self.path(file, what);
        let new = self.root.join(format!("new-{:032x}", rand::random::<u128>()));
        let shelf = to.parent().expect("a file is on a shelf");
        std::fs::create_dir_all(shelf)
            .and_then(|()| OpenOptions::new().read(true).write(true).create_new(true).open(&new))
            .and_then(|made| Body::start(made, self.key.as_ref(), bytes.len() as u64))
            .and_then(|mut body| {
                body.write(0, bytes)?;
                body.sync()
            })
            .and_then(|()| std::fs::rename(&new, &to))
            .map_err(|e| disk(&to, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_made_is_kept_sealed_and_swept() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (hash_bytes(b"one"), hash_bytes(b"two"));
        let store = LocalDerived::open(dir.path(), Some(FilesKey::generate())).unwrap();
        let words = b"allowable uplift ".repeat(20_000);
        store.put(&one, "words-1", &words).unwrap();
        store.put(&one, "words-0", b"old").unwrap();
        store.put(&two, "words-1", b"other").unwrap();
        assert_eq!(store.get(&one, "words-1").unwrap().unwrap(), words);
        assert_eq!(store.get(&one, "picture-1").unwrap(), None);

        let path = store.path(&one, "words-1");
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(9).any(|w| w == b"allowable"));

        assert_eq!(store.keep_only(&HashSet::from([one]), &["words-1".into()]).unwrap(), 2);
        assert!(store.get(&one, "words-1").unwrap().is_some());
        assert!(store.get(&two, "words-1").unwrap().is_none());

        // Damage is not an error: it is made again.
        std::fs::write(&path, &raw[..raw.len() / 2]).unwrap();
        assert_eq!(store.get(&one, "words-1").unwrap(), None);
        LocalDerived::forget(dir.path()).unwrap();
        assert!(!dir.path().join(DERIVED_DIR).exists());
    }
}
