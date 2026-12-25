//! A ledger copied file by file, for a backup and for putting one back. The
//! ledger must be closed: infinite-db has no copy of an open one (feedback
//! F-24). An encrypted ledger stays so, under the same key and recovery code.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use ses_ports::{GraphError, GraphResult};

use crate::{LEDGER_DIR, keys};

/// Copy the ledger folder `from` to `to`, which must not exist, and read
/// the copy back. `to` appears only once it is whole.
pub fn copy_ledger(from: &Path, to: &Path) -> GraphResult<()> {
    let fail = |e: io::Error| GraphError::Invalid(format!("cannot copy {} to {}: {e}", from.display(), to.display()));
    if to.exists() {
        return Err(fail(io::ErrorKind::AlreadyExists.into()));
    }
    let mut name = to.file_name().ok_or_else(|| fail(io::ErrorKind::InvalidInput.into()))?.to_owned();
    name.push(".partial");
    let partial = to.with_file_name(name);
    if partial.exists() {
        // Left by a run that was stopped; it was never whole.
        fs::remove_dir_all(&partial).map_err(fail)?;
    }
    copy_folder(from, &partial).and_then(|()| fs::rename(&partial, to)).map_err(fail)
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (path, copy) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copy_folder(&path, &copy)?;
            continue;
        }
        fs::copy(&path, &copy)?;
        File::options().write(true).open(&copy)?.sync_all()?;
        if !same(&path, &copy)? {
            return Err(io::Error::other(format!("{} did not copy the same", path.display())));
        }
    }
    if cfg!(unix) {
        File::open(to)?.sync_all()?;
    }
    Ok(())
}

fn same(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let mut left = a.metadata()?.len();
    if left != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    while left > 0 {
        let n = left.min(1 << 20) as usize;
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(true)
}

/// Put a copy of the ledger folder `from` in `data_dir`, in place of the one
/// there if there is one. Answers where the old one is kept.
pub fn restore_ledger(data_dir: &Path, from: &Path, kept_as: &str) -> GraphResult<Option<PathBuf>> {
    let fail = |e: io::Error| GraphError::Invalid(format!("cannot restore into {}: {e}", data_dir.display()));
    fs::create_dir_all(data_dir).map_err(fail)?;
    let copy = data_dir.join(keys::COPY_DIR);
    if copy.exists() {
        return Err(GraphError::Invalid(format!(
            "{} is there from a command that was stopped; run that command again, or move the folder away",
            copy.display()
        )));
    }
    copy_ledger(from, &copy)?;
    if data_dir.join(LEDGER_DIR).exists() {
        return keys::swap_in(data_dir, kept_as).map(Some);
    }
    keys::finish(data_dir).map_err(fail)?;
    Ok(None)
}
