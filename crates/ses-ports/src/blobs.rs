//! Where the bytes of outside files live, apart from the ledger.
//!
//! The ledger holds records: who filed what, and the hash and size of each
//! file. The bytes sit in a store named by that hash (ADR 0198). A suite
//! talks to the store through [`BlobStore`] and never sees a path, a key or
//! a disk layout, so the store can move without a suite changing.
//!
//! Every call here has a plain HTTP twin in the library suite's routes, so a
//! caller in this process can later become a program of its own.

use std::fmt;
use std::str::FromStr;

use crate::error::{SesError, SesResult};

/// Every piece of an upload but the last is a whole number of these. The
/// store seals and checks a file in units of this size.
pub const PIECE_UNIT: u64 = 256 * 1024;

/// SHA-256 of a file's bytes: its name for good.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobHash(pub [u8; 32]);

/// One upload under way. Random, so nobody can guess another person's.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UploadId(pub u128);

/// A file the store holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredBlob {
    pub hash: BlobHash,
    pub size: u64,
}

/// How far an upload has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadState {
    /// Who began it, in the caller's own words. Only they may go on with it.
    pub owner: String,
    /// The size the whole file will have.
    pub size: u64,
    /// Bytes held. The next piece starts here.
    pub held: u64,
}

pub trait BlobStore: Send + Sync {
    /// Start an upload of `size` bytes. Refused when the disk has no room.
    fn begin(&self, owner: &str, size: u64) -> SesResult<UploadId>;

    fn upload(&self, id: UploadId) -> SesResult<UploadState>;

    /// Add `piece` at `offset`, which must be what the store holds so far.
    /// The bytes are on the disk when this returns.
    fn append(&self, id: UploadId, offset: u64, piece: &[u8]) -> SesResult<UploadState>;

    /// Read the whole upload back, hash it and give it its name. The same
    /// bytes stored twice are one file.
    fn finish(&self, id: UploadId) -> SesResult<StoredBlob>;

    /// Drop an upload. One that is gone already is fine.
    fn cancel(&self, id: UploadId) -> SesResult<()>;

    /// The size of a stored file, or `None`.
    fn size(&self, hash: &BlobHash) -> SesResult<Option<u64>>;

    /// `len` bytes from `offset`, fewer at the end of the file.
    fn read(&self, hash: &BlobHash, offset: u64, len: u64) -> SesResult<Vec<u8>>;

    /// Read a stored file from end to end and check it against its name.
    fn verify(&self, hash: &BlobHash) -> SesResult<StoredBlob>;

    /// Store bytes that are in memory already.
    fn put(&self, owner: &str, bytes: &[u8]) -> SesResult<StoredBlob> {
        let id = self.begin(owner, bytes.len() as u64)?;
        let stored = self.append(id, 0, bytes).and_then(|_| self.finish(id));
        if stored.is_err() {
            let _ = self.cancel(id);
        }
        stored
    }

    /// A whole file in memory. For readers that need all of it at once.
    fn read_all(&self, hash: &BlobHash) -> SesResult<Vec<u8>> {
        let size = self.size(hash)?.ok_or_else(|| missing(hash))?;
        self.read(hash, 0, size)
    }
}

pub fn missing(hash: &BlobHash) -> SesError {
    SesError::NotFound(format!(
        "The file {} is not in the file store. Restore it from a backup.",
        &hash.to_string()[..12]
    ))
}

impl fmt::Display for BlobHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for BlobHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BlobHash({self})")
    }
}

impl FromStr for BlobHash {
    type Err = SesError;

    fn from_str(text: &str) -> Result<Self, SesError> {
        let bad = || SesError::Invalid(format!("'{text}' is not a file hash"));
        if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let mut out = [0; 32];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).map_err(|_| bad())?;
        }
        Ok(Self(out))
    }
}

impl fmt::Display for UploadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", self.0)
    }
}

impl fmt::Debug for UploadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "UploadId({self})")
    }
}

impl FromStr for UploadId {
    type Err = SesError;

    fn from_str(text: &str) -> Result<Self, SesError> {
        // Exactly what `Display` writes: it becomes part of a file name.
        let ok = text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        ok.then(|| u128::from_str_radix(text, 16).ok())
            .flatten()
            .map(Self)
            .ok_or_else(|| SesError::NotFound("That upload is not here".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip_and_nothing_else_parses() {
        let hash = BlobHash([0xa5; 32]);
        assert_eq!(hash.to_string().parse::<BlobHash>().unwrap(), hash);
        let id = UploadId(7);
        assert_eq!(id.to_string().parse::<UploadId>().unwrap(), id);
        for bad in ["", "../../etc/passwd", "+0000000000000000000000000000007", &"é".repeat(16)] {
            assert!(bad.parse::<UploadId>().is_err(), "{bad}");
        }
        assert!("é".repeat(32).parse::<BlobHash>().is_err());
    }
}
