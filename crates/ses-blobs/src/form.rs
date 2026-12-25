//! How one file sits on the disk: as it is, or sealed.
//!
//! A sealed file is a header, then the bytes in units of [`UNIT`], each with
//! its own random nonce and tag:
//!
//! ```text
//! "SESFILE1" | file id (32) | size (8, little endian)
//! nonce (12) | up to 256 KiB, encrypted | tag (16)
//! nonce (12) | …
//! ```
//!
//! Each file has a key of its own, made from the files key and the file id.
//! A tag also covers the unit's place and the file's size, so a unit moved,
//! dropped or taken from another file does not open. Any part can be read by
//! opening only the units it lies in.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use rand::RngCore;
use ses_ports::blobs::{BlobHash, PIECE_UNIT};
use zeroize::Zeroizing;

pub(crate) const UNIT: u64 = PIECE_UNIT;
const MAGIC: &[u8; 8] = b"SESFILE1";
const HEADER: u64 = 48;
const NONCE: usize = 12;
/// What sealing adds to a unit.
const EXTRA: u64 = NONCE as u64 + 16;

/// The key every sealed file hangs on. It lives in the encrypted ledger.
#[derive(Clone)]
pub struct FilesKey(Zeroizing<[u8; 32]>);

impl FilesKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn generate() -> Self {
        let mut bytes = Zeroizing::new([0; 32]);
        rand::rngs::OsRng.fill_bytes(&mut bytes[..]);
        Self(bytes)
    }

    pub fn to_bytes(&self) -> Zeroizing<[u8; 32]> {
        self.0.clone()
    }

    /// The name a sealed file has on the disk. The plain hash would tell
    /// anyone who holds the same file that it is here.
    pub(crate) fn name(&self, hash: &BlobHash) -> String {
        let names = Zeroizing::new(blake3::derive_key("ses files 2026-12-25 names", &self.0[..]));
        blake3::keyed_hash(&names, &hash.0).to_hex().to_string()
    }

    fn cipher(&self, file: &[u8; 32]) -> Aes256Gcm {
        let files = Zeroizing::new(blake3::derive_key("ses files 2026-12-25 contents", &self.0[..]));
        let key = Zeroizing::new(*blake3::keyed_hash(&files, file).as_bytes());
        Aes256Gcm::new((&*key).into())
    }
}

/// One open file and what it takes to read and write it.
pub(crate) struct Body {
    file: File,
    seal: Option<Aes256Gcm>,
    pub(crate) size: u64,
}

fn damaged(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

fn covered(unit: u64, size: u64) -> [u8; 16] {
    let mut out = [0; 16];
    out[..8].copy_from_slice(&unit.to_le_bytes());
    out[8..].copy_from_slice(&size.to_le_bytes());
    out
}

impl Body {
    /// Start a file of `size` bytes in the empty `file`.
    pub(crate) fn start(mut file: File, key: Option<&FilesKey>, size: u64) -> io::Result<Self> {
        let seal = match key {
            None => None,
            Some(key) => {
                let mut id = [0; 32];
                rand::rngs::OsRng.fill_bytes(&mut id);
                file.write_all(MAGIC)?;
                file.write_all(&id)?;
                file.write_all(&size.to_le_bytes())?;
                Some(key.cipher(&id))
            }
        };
        Ok(Self { file, seal, size })
    }

    /// Open a file. `size` is the size it should have, when the caller knows.
    pub(crate) fn open(mut file: File, key: Option<&FilesKey>, size: Option<u64>) -> io::Result<Self> {
        let Some(key) = key else {
            let size = match size {
                Some(size) => size,
                None => file.metadata()?.len(),
            };
            return Ok(Self { file, seal: None, size });
        };
        let mut header = [0; HEADER as usize];
        file.read_exact(&mut header).map_err(|_| damaged("its header is cut short"))?;
        if &header[..8] != MAGIC {
            return Err(damaged("it does not start as a sealed file does"));
        }
        let id: [u8; 32] = header[8..40].try_into().expect("32 bytes");
        let held = u64::from_le_bytes(header[40..].try_into().expect("8 bytes"));
        if size.is_some_and(|size| size != held) {
            return Err(damaged("its size is not the one expected"));
        }
        Ok(Self { file, seal: Some(key.cipher(&id)), size: held })
    }

    fn at(&self, unit: u64) -> u64 {
        match self.seal {
            Some(_) => HEADER + unit * (UNIT + EXTRA),
            None => unit * UNIT,
        }
    }

    fn unit_len(&self, unit: u64) -> u64 {
        self.size.saturating_sub(unit * UNIT).min(UNIT)
    }

    /// The length on the disk once `held` bytes are in.
    fn disk_len(&self, held: u64) -> u64 {
        match self.seal {
            Some(_) => HEADER + held + held.div_ceil(UNIT) * EXTRA,
            None => held,
        }
    }

    /// Bytes that are in whole. A unit cut short by a crash does not count.
    pub(crate) fn held(&self) -> io::Result<u64> {
        let len = self.file.metadata()?.len();
        if len >= self.disk_len(self.size) {
            return Ok(self.size);
        }
        Ok(match self.seal {
            Some(_) => len.saturating_sub(HEADER) / (UNIT + EXTRA) * UNIT,
            None => len / UNIT * UNIT,
        })
    }

    /// Whether the file is exactly as long as a whole one.
    pub(crate) fn is_whole(&self) -> io::Result<bool> {
        Ok(self.file.metadata()?.len() == self.disk_len(self.size))
    }

    /// Write `bytes` at `offset`, the start of a unit, over whatever a cut
    /// off write left there.
    pub(crate) fn write(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        debug_assert_eq!(offset % UNIT, 0);
        let first = offset / UNIT;
        let at = self.at(first);
        self.file.set_len(at)?;
        self.file.seek(SeekFrom::Start(at))?;
        let Some(seal) = &self.seal else {
            self.file.write_all(bytes)?;
            return self.file.sync_data();
        };
        for (unit, plain) in (first..).zip(bytes.chunks(UNIT as usize)) {
            let mut nonce = [0; NONCE];
            rand::rngs::OsRng.fill_bytes(&mut nonce);
            let payload = Payload { msg: plain, aad: &covered(unit, self.size) };
            let sealed = seal
                .encrypt(Nonce::from_slice(&nonce), payload)
                .map_err(|_| io::Error::other("the file could not be encrypted"))?;
            self.file.write_all(&nonce)?;
            self.file.write_all(&sealed)?;
        }
        self.file.sync_data()
    }

    /// `len` bytes from `offset`, fewer at the end.
    pub(crate) fn read(&mut self, offset: u64, len: u64) -> io::Result<Vec<u8>> {
        let end = offset.saturating_add(len).min(self.size);
        if offset >= end {
            return Ok(Vec::new());
        }
        let short = |e: io::Error| match e.kind() {
            io::ErrorKind::UnexpectedEof => damaged("it is cut short"),
            _ => e,
        };
        if self.seal.is_none() {
            let mut out = vec![0; (end - offset) as usize];
            self.file.seek(SeekFrom::Start(offset))?;
            self.file.read_exact(&mut out).map_err(short)?;
            return Ok(out);
        }
        let mut out = Vec::with_capacity((end - offset) as usize);
        for unit in offset / UNIT..=(end - 1) / UNIT {
            let mut sealed = vec![0; (self.unit_len(unit) + EXTRA) as usize];
            let at = self.at(unit);
            self.file.seek(SeekFrom::Start(at))?;
            self.file.read_exact(&mut sealed).map_err(short)?;
            let (nonce, msg) = sealed.split_at(NONCE);
            let payload = Payload { msg, aad: &covered(unit, self.size) };
            let plain = self
                .seal
                .as_ref()
                .and_then(|seal| seal.decrypt(Nonce::from_slice(nonce), payload).ok())
                .ok_or_else(|| damaged("a part of it does not open with the key"))?;
            let start = unit * UNIT;
            let from = offset.saturating_sub(start) as usize;
            let to = (end - start).min(plain.len() as u64) as usize;
            out.extend_from_slice(&plain[from..to]);
        }
        Ok(out)
    }

    pub(crate) fn sync(&self) -> io::Result<()> {
        self.file.sync_all()
    }
}
