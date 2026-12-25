//! The ledger's master key (ADR 0181), and moving a ledger to encryption,
//! back, or to another key.
//!
//! infinite-db encrypts every file under a key it locks with the master key.
//! SES keeps the master key in a small file of its own, outside the data
//! folder, so that a copy or a backup of the data shows nothing without it.
//! A recovery code, printed once and kept on paper, opens the ledger when the
//! key file is lost.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use infinite_db::copy::copy_database;
use infinite_db::encryption::{
    Encryption, MasterKey, RecoverySecret, change_master_key, recover_master_key, set_recovery_key,
};
use infinite_db::{EngineError, StorageError};
use ses_ports::{GraphError, GraphResult};

use crate::{LEDGER_DIR, storage};

/// Holds a finished copy until it takes the ledger's place.
pub(crate) const COPY_DIR: &str = "ledger.copy";
const PREFIX: &str = "ses-key-1:";

/// The master key, read from its file.
#[derive(Clone)]
pub struct LedgerKey {
    master: Arc<MasterKey>,
    encryption: Encryption,
}

impl std::fmt::Debug for LedgerKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LedgerKey(..)")
    }
}

fn invalid(why: impl Into<String>) -> GraphError {
    GraphError::Invalid(why.into())
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(text: &str) -> Option<[u8; 32]> {
    let digits: Option<Vec<u8>> =
        text.chars().map(|c| c.to_digit(16).map(|digit| digit as u8)).collect();
    let digits = digits.filter(|digits| digits.len() == 64)?;
    let mut out = [0; 32];
    for (byte, pair) in out.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = pair[0] << 4 | pair[1];
    }
    Some(out)
}

impl LedgerKey {
    fn new(master: MasterKey) -> Self {
        let master = Arc::new(master);
        Self { encryption: Encryption::new(master.clone()), master }
    }

    /// Make a new key and write it to `path`, which must not exist yet.
    pub fn create(path: &Path) -> GraphResult<Self> {
        let key = MasterKey::generate().map_err(storage)?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let written = options.open(path).and_then(|mut file| {
            writeln!(file, "{PREFIX}{}", to_hex(&key.to_bytes()[..]))?;
            file.sync_all()
        });
        written.map_err(|e| invalid(format!("cannot write a new key to {}: {e}", path.display())))?;
        // Data is about to depend on it: read what the disk holds.
        Self::read(path)
    }

    pub fn read(path: &Path) -> GraphResult<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| invalid(format!("cannot read the key file {}: {e}", path.display())))?;
        let bytes = text.trim().strip_prefix(PREFIX).and_then(from_hex);
        let bytes = bytes.ok_or_else(|| invalid(format!("{} is not an SES key file", path.display())))?;
        Ok(Self::new(MasterKey::from_bytes(bytes)))
    }

    /// This key for a ledger that is about to be made, with the recovery
    /// code that will open it too.
    pub fn with_recovery(&self) -> GraphResult<(Self, RecoveryCode)> {
        let secret = RecoverySecret::generate().map_err(storage)?;
        let mut key = self.clone();
        key.encryption = key.encryption.with_recovery(secret.public());
        Ok((key, RecoveryCode(secret)))
    }

    pub(crate) fn encryption(&self) -> &Encryption {
        &self.encryption
    }
}

/// Opens a ledger whose key file is lost. Shown once and never stored.
pub struct RecoveryCode(RecoverySecret);

impl RecoveryCode {
    /// Sixteen groups of four characters.
    pub fn text(&self) -> String {
        let hex = to_hex(&self.0.to_bytes()[..]);
        let groups: Vec<&str> = (0..hex.len()).step_by(4).map(|at| &hex[at..at + 4]).collect();
        groups.join("-")
    }

    /// Spaces, dashes and capitals do not matter.
    pub fn parse(text: &str) -> GraphResult<Self> {
        let plain: String =
            text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
        from_hex(&plain)
            .map(|bytes| Self(RecoverySecret::from_bytes(bytes)))
            .ok_or_else(|| invalid("a recovery code is 16 groups of 4 characters, 0-9 and a-f"))
    }
}

/// An error of opening the ledger, with what to do about its key.
pub(crate) fn explain(error: EngineError) -> GraphError {
    let EngineError::Storage(cause) = &error else {
        return storage(error);
    };
    match cause {
        StorageError::KeyRequired => {
            invalid("the ledger is encrypted; set SES_KEY_FILE to the file that holds its key")
        }
        StorageError::WrongKey => invalid(
            "the key file does not open this ledger; nothing was changed. If the right key file \
             is lost, make a new one and use the recovery code: ses-server keys recover",
        ),
        StorageError::NotEncrypted => invalid(
            "SES_KEY_FILE is set but the ledger is not encrypted; stop the server and run: \
             ses-server keys encrypt",
        ),
        _ => storage(error),
    }
}

/// Fail when a copy of the ledger was finished and not yet put in place: the
/// ledger's folder is then missing, and opening would start an empty one.
pub(crate) fn check_no_swap_under_way(data_dir: &Path) -> GraphResult<()> {
    if !data_dir.join(LEDGER_DIR).exists() && data_dir.join(COPY_DIR).exists() {
        return Err(invalid(format!(
            "putting a new copy of the ledger in place was interrupted at its last step; \
             run the same command again to finish it ({} holds the ledger)",
            data_dir.join(COPY_DIR).display()
        )));
    }
    Ok(())
}

/// Copy the ledger, from under one key to under another, and put the copy in
/// its place. Returns where the old one is kept.
fn replace(
    data_dir: &Path,
    from: Option<&LedgerKey>,
    to: Option<&LedgerKey>,
    kept_as: &str,
) -> GraphResult<PathBuf> {
    let (ledger, copy) = clear_for_copy(data_dir)?;
    copy_database(
        &ledger,
        from.map(LedgerKey::encryption),
        &copy,
        to.map(LedgerKey::encryption),
    )
    .map_err(|e| invalid(format!("nothing changed: {e}")))?;
    swap_in(data_dir, kept_as)
}

/// The ledger, and where a copy of it goes, with nothing there.
pub(crate) fn clear_for_copy(data_dir: &Path) -> GraphResult<(PathBuf, PathBuf)> {
    let ledger = data_dir.join(LEDGER_DIR);
    if !ledger.exists() {
        return Err(invalid(format!("no database at {}", ledger.display())));
    }
    let copy = data_dir.join(COPY_DIR);
    for left in [copy.clone(), data_dir.join(format!("{COPY_DIR}.partial"))] {
        // Left by a run that was stopped; the ledger is in its place, so
        // this was never in use.
        if left.exists() {
            std::fs::remove_dir_all(&left).map_err(storage)?;
        }
    }
    Ok((ledger, copy))
}

/// Put the finished copy in the ledger's place. Returns where the old one is.
pub(crate) fn swap_in(data_dir: &Path, kept_as: &str) -> GraphResult<PathBuf> {
    let (ledger, copy) = (data_dir.join(LEDGER_DIR), data_dir.join(COPY_DIR));
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let kept = data_dir.join(format!("{LEDGER_DIR}.{kept_as}-{time}"));
    std::fs::rename(&ledger, &kept)
        .map_err(|e| invalid(format!("cannot move the old database aside: {e}")))?;
    if let Err(e) = std::fs::rename(&copy, &ledger) {
        // So that the server still starts.
        let _ = std::fs::rename(&kept, &ledger);
        return Err(invalid(format!("cannot move the new database in: {e}")));
    }
    Ok(kept)
}

/// Finish a [`swap_in`] that was stopped between its two renames.
pub(crate) fn finish(data_dir: &Path) -> io::Result<bool> {
    let (ledger, copy) = (data_dir.join(LEDGER_DIR), data_dir.join(COPY_DIR));
    if ledger.exists() || !copy.exists() {
        return Ok(false);
    }
    std::fs::rename(copy, ledger).map(|()| true)
}

/// What [`encrypt`] or [`decrypt`] did.
pub enum Replaced {
    /// The old ledger is kept here. An encrypted one has this new code.
    Done { kept: PathBuf, code: Option<RecoveryCode> },
    /// An earlier run had made the copy and this one put it in place.
    Finished,
}

/// Replace the plain ledger in `data_dir` with an encrypted copy of it. The
/// plain one is kept beside it, and is as readable as before.
pub fn encrypt(data_dir: &Path, key: &LedgerKey) -> GraphResult<Replaced> {
    if finish(data_dir).map_err(storage)? {
        return Ok(Replaced::Finished);
    }
    let (key, code) = key.with_recovery()?;
    let kept = replace(data_dir, None, Some(&key), "plain")?;
    Ok(Replaced::Done { kept, code: Some(code) })
}

/// Replace the encrypted ledger in `data_dir` with a plain copy of it.
pub fn decrypt(data_dir: &Path, key: &LedgerKey) -> GraphResult<Replaced> {
    if finish(data_dir).map_err(storage)? {
        return Ok(Replaced::Finished);
    }
    let kept = replace(data_dir, Some(key), None, "encrypted")?;
    Ok(Replaced::Done { kept, code: None })
}

/// Lock the ledger with `new` in place of `old`. Backups made before still
/// open with `old`.
pub fn change(data_dir: &Path, old: &LedgerKey, new: &LedgerKey) -> GraphResult<()> {
    change_master_key(data_dir.join(LEDGER_DIR), &*old.master, &*new.master)
        .map_err(|e| explain(e.into()))
}

/// Give the ledger a new recovery code. The one before stops working, except
/// on backups made with it.
pub fn new_recovery_code(data_dir: &Path, key: &LedgerKey) -> GraphResult<RecoveryCode> {
    let secret = RecoverySecret::generate().map_err(storage)?;
    set_recovery_key(data_dir.join(LEDGER_DIR), &*key.master, Some(secret.public()))
        .map_err(|e| explain(e.into()))?;
    Ok(RecoveryCode(secret))
}

/// The key file is lost: open the ledger with its code and lock it with `new`.
pub fn recover(data_dir: &Path, code: &RecoveryCode, new: &LedgerKey) -> GraphResult<()> {
    recover_master_key(data_dir.join(LEDGER_DIR), &code.0, &*new.master).map_err(|e| match e {
        StorageError::WrongKey => invalid("the recovery code does not open this ledger"),
        other => explain(other.into()),
    })
}
