//! The file store beside the ledger (ADR 0198): opening it, and
//! `ses-server files …`, `backup` and `restore`. The commands run with the
//! server stopped.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ses_blobs::{FilesKey, Found, LocalBlobs, LocalDerived, UPLOAD_KEPT};
use ses_graph::keys::LedgerKey;
use ses_graph::rewrite::{Outcome, rewrite};
use ses_graph::{GraphDb, LEDGER_DIR, backup as ledger_copy};
use ses_ports::blobs::{BlobHash, BlobStore as _};
use ses_ports::{Graph as _, GraphError, GraphExt as _, NodeRef, Op, Record, SesResult, spaces};
use suite_library::server::{StoredFile, stored_files, take_out};

use crate::config::Config;
use crate::keys;

const HELP: &str = "\
ses-server files <command>, with the server stopped:
  move [--dry-run]    take files the ledger still holds out of it, into the file store
  check               read every file and compare it with its record
  clean [--dry-run]   delete files no record names, a week after they were stored
ses-server backup <folder>    copy the ledger, and the files that are new, to <folder>
ses-server restore <folder> [--check]
                      put the latest backup in <folder> back, or only test it
";

/// A file no record names may be one whose record was about to be written.
const UNUSED_KEPT: Duration = UPLOAD_KEPT;

const KEY_NODE: NodeRef = NodeRef::new(spaces::FILES_KEY.id, 1);

/// The key files are sealed with. The ledger that holds it is encrypted, so
/// a new ledger key or a recovery code opens the files with it.
#[derive(minicbor::Encode, minicbor::Decode)]
struct FilesKeyNode {
    #[n(0)]
    #[cbor(with = "minicbor::bytes")]
    key: Vec<u8>,
}

impl Record for FilesKeyNode {}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn files_key(graph: &GraphDb) -> SesResult<Option<FilesKey>> {
    let Some(node) = graph.get_record::<FilesKeyNode>(&KEY_NODE)? else {
        return Ok(None);
    };
    let bytes = <[u8; 32]>::try_from(node.key)
        .map_err(|_| GraphError::Codec("the key of the file store cannot be read".into()))?;
    Ok(Some(FilesKey::from_bytes(bytes)))
}

/// Open the file store of `graph`. With an encrypted ledger new files are
/// sealed, under a key made here the first time.
pub fn open_store(graph: &GraphDb, data_dir: &Path, encrypted: bool) -> SesResult<LocalBlobs> {
    graph.declare(&[spaces::FILES_KEY])?;
    // The lock first: a second server must not make a second key.
    let plain = LocalBlobs::open(data_dir, None)?;
    let key = match files_key(graph)? {
        None if encrypted => {
            let key = FilesKey::generate();
            let node = FilesKeyNode { key: key.to_bytes().to_vec() };
            graph.apply(vec![Op::Expect { node: KEY_NODE, version: 0 }, Op::put_record(KEY_NODE, &node)?])?;
            Some(key)
        }
        key => key,
    };
    drop(plain);
    LocalBlobs::open(data_dir, key)
}

/// The store a server starts with, and a word on what is left to do.
pub fn for_start(graph: &GraphDb, config: &Config) -> Result<LocalBlobs, String> {
    let store = open_store(graph, &config.data_dir, config.key_file.is_some()).map_err(text)?;
    match store.drop_old_uploads(UPLOAD_KEPT) {
        Ok(0) => {}
        Ok(n) => tracing::info!("file store: dropped {n} uploads nobody finished"),
        Err(e) => tracing::warn!("file store: old uploads were not cleared: {e}"),
    }
    if store.seals() && store.found().map_err(text)?.iter().any(|found| !found.sealed) {
        tracing::warn!("file store: some files are not encrypted; stop the server and run: ses-server keys encrypt");
    }
    graph.declare(&crate::all_spaces()).map_err(text)?;
    let held = stored_files(graph).map_err(text)?;
    let left: Vec<_> = held.iter().filter(|file| file.in_ledger).collect();
    if !left.is_empty() {
        tracing::warn!(
            "{} files ({}) are still in the ledger; stop the server and run: ses-server files move",
            left.len(),
            size_of(left.iter().map(|file| file.size).sum())
        );
    }
    Ok(store)
}

/// Where what is read out of the files is kept, sealed when they are.
pub fn derived_for(store: &LocalBlobs, config: &Config) -> Result<LocalDerived, String> {
    LocalDerived::open(&config.data_dir, store.key().filter(|_| store.seals()).cloned()).map_err(text)
}

/// Encrypt the files after the ledger. Goes on where a stopped run left off.
pub(crate) fn seal(data_dir: &Path, key: &LedgerKey) -> Result<String, String> {
    let graph = GraphDb::open_with(data_dir, Some(key)).map_err(text)?;
    let store = open_store(&graph, data_dir, true).map_err(text)?;
    // It holds words of the files. The next start reads them again.
    LocalDerived::forget(data_dir).map_err(text)?;
    let keep = data_dir.join(format!("files.plain-{}", stamp()));
    match store.change_form(&keep).map_err(text)? {
        0 => Ok(String::new()),
        n => Ok(format!(
            "{n} files are encrypted. The old ones are still readable by anyone, at {}; delete that folder too.\n",
            keep.display()
        )),
    }
}

/// Turn the files plain, while the ledger still opens with its key.
pub(crate) fn unseal(data_dir: &Path, key: &LedgerKey) -> Result<String, String> {
    let graph = GraphDb::open_with(data_dir, Some(key)).map_err(text)?;
    graph.declare(&[spaces::FILES_KEY]).map_err(text)?;
    let Some(files_key) = files_key(&graph).map_err(text)? else {
        return Ok(String::new());
    };
    let store = LocalBlobs::open_to_unseal(data_dir, files_key).map_err(text)?;
    LocalDerived::forget(data_dir).map_err(text)?;
    let keep = data_dir.join(format!("files.encrypted-{}", stamp()));
    let n = store.change_form(&keep).map_err(text)?;
    graph.apply(vec![Op::Delete { node: KEY_NODE }]).map_err(text)?;
    Ok(if n == 0 { String::new() } else { format!("{n} files are plain again. The encrypted ones are kept at {}.\n", keep.display()) })
}

/// Run `ses-server files`, `backup` or `restore`.
pub fn run(config: &Config, args: &[String]) -> Result<String, String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let task: fn(&Config, &str, bool) -> Result<String, String> = match args.as_slice() {
        ["files", "move"] | ["files", "move", "--dry-run"] => |config, _, dry| move_out(config, dry),
        ["files", "check"] => |config, _, _| check(config),
        ["files", "clean"] | ["files", "clean", "--dry-run"] => |config, _, dry| clean(config, dry),
        ["backup", to] if !to.starts_with('-') => |config, to, _| backup(config, Path::new(to)),
        ["restore", from] | ["restore", from, "--check"] if !from.starts_with('-') => {
            |config, from, check| restore(config, Path::new(from), check)
        }
        _ => return Err(format!("unknown command\n{HELP}")),
    };
    // The ledger has no lock of its own. A server on this address is most
    // likely the one that has it open.
    std::net::TcpListener::bind(config.addr)
        .map_err(|e| format!("stop the server first: {} is in use ({e})", config.addr))?;
    let last = args.last().copied().unwrap_or_default();
    task(config, args[1], matches!(last, "--dry-run" | "--check"))
}

/// The ledger and the store of the data folder, which must exist.
fn open(config: &Config) -> Result<(GraphDb, LocalBlobs), String> {
    let ledger = config.data_dir.join(LEDGER_DIR);
    if !ledger.exists() && !config.data_dir.join("ledger.copy").exists() {
        return Err(format!("no database at {}", ledger.display()));
    }
    let (key, _) = keys::for_start(config)?;
    let graph = GraphDb::open_with(&config.data_dir, key.as_ref()).map_err(text)?;
    graph.declare(&crate::all_spaces()).map_err(text)?;
    let store = open_store(&graph, &config.data_dir, key.is_some()).map_err(text)?;
    Ok((graph, store))
}

fn move_out(config: &Config, dry_run: bool) -> Result<String, String> {
    // An interrupted run may have to put its ledger in place first.
    let interrupted = !config.data_dir.join(LEDGER_DIR).exists() && config.data_dir.join("ledger.copy").exists();
    let store = if interrupted || dry_run { None } else { Some(open(config)?.1) };
    let (key, _) = keys::for_start(config)?;
    let (mut files, mut bytes) = (HashSet::new(), 0);
    let done = rewrite(&config.data_dir, key.as_ref(), "with-files", dry_run, |node, payload| {
        let Some(out) = take_out(node, payload).map_err(|e| GraphError::Invalid(text(e)))? else {
            return Ok(None);
        };
        if ses_blobs::hash_bytes(&out.bytes) != out.hash {
            return Err(GraphError::Invalid(format!(
                "nothing was changed: the ledger's file {} is not what its record says",
                out.hash
            )));
        }
        if files.insert(out.hash) {
            bytes += out.bytes.len() as u64;
            // The store reads it back before the ledger lets go of it.
            if let Some(store) = &store {
                store.put("files move", &out.bytes).map_err(|e| GraphError::Invalid(text(e)))?;
            }
        }
        Ok(Some(out.payload))
    })
    .map_err(text)?;
    let about = |did: &ses_graph::rewrite::Rewritten| {
        format!(
            "{} files, {}. The ledger's records go from {} to {}. {} revisions in {} saves keep their times.\n",
            files.len(),
            size_of(bytes),
            size_of(did.before),
            size_of(did.after),
            did.revisions,
            did.saves
        )
    };
    Ok(match done {
        Outcome::Unchanged(did) if did.changed == 0 => "The ledger holds no files. Nothing to move.\n".into(),
        Outcome::Unchanged(did) => format!("{}Dry run: a new ledger was made, checked and removed. Nothing changed.\n", about(&did)),
        Outcome::Done { did, kept, code } => format!(
            "{}Every file was read back from the store, and the new ledger checked against the old one.\n{}\
             The old ledger, files and all, is kept at {}.\nStart the server, open a few files, then delete that folder.\n",
            about(&did),
            code.map(|code| format!("The earlier recovery code does not open the new ledger. This one does.\n{}", keys::keep(&code)))
                .unwrap_or_default(),
            kept.display()
        ),
        Outcome::Finished => format!(
            "Finished what an earlier run began: the new ledger is in place.\n{}",
            if key.is_some() {
                "Its recovery code was never shown. Make one with: ses-server keys recovery-code\n"
            } else {
                ""
            }
        ),
    })
}

fn wanted(files: &[StoredFile]) -> HashSet<BlobHash> {
    files.iter().map(|file| file.hash).collect()
}

/// What is wrong with the files of `store`, in words. Empty when all is well.
fn problems(store: &LocalBlobs, files: &[StoredFile]) -> Vec<String> {
    let mut out = Vec::new();
    for file in files.iter().filter(|file| !file.in_ledger) {
        let wrong = match store.verify(&file.hash) {
            Ok(found) if found.size == file.size => continue,
            Ok(found) => format!("{} bytes, not {}", found.size, file.size),
            Err(e) => e.message().to_string(),
        };
        out.push(format!("{}: {wrong}", file.title));
    }
    out
}

fn check(config: &Config) -> Result<String, String> {
    let (graph, store) = open(config)?;
    let files = stored_files(&graph).map_err(text)?;
    let wrong = problems(&store, &files);
    if !wrong.is_empty() {
        return Err(format!(
            "{} of {} files are missing or damaged:\n  {}\nRestore them from a backup, or add the same file again.",
            wrong.len(),
            files.len(),
            wrong.join("\n  ")
        ));
    }
    let left = files.iter().filter(|file| file.in_ledger).count();
    let unused = store.unused(&wanted(&files)).map_err(text)?;
    let mut out = format!(
        "All {} files are whole, {}.\n",
        files.len() - left,
        size_of(files.iter().filter(|file| !file.in_ledger).map(|file| file.size).sum())
    );
    if left > 0 {
        out.push_str(&format!("{left} more are still in the ledger: ses-server files move\n"));
    }
    if !unused.is_empty() {
        out.push_str(&format!("{} files that no record names: ses-server files clean\n", unused.len()));
    }
    Ok(out)
}

fn clean(config: &Config, dry_run: bool) -> Result<String, String> {
    let (graph, store) = open(config)?;
    let files = stored_files(&graph).map_err(text)?;
    let mut unused = store.unused(&wanted(&files)).map_err(text)?;
    let all = unused.len();
    unused.retain(|found: &Found| found.modified.elapsed().is_ok_and(|age| age >= UNUSED_KEPT));
    if !dry_run {
        for found in &unused {
            store.delete(found).map_err(text)?;
        }
        // What was read out of a file goes with it.
        let whats = suite_library::server::kept(ses_file_read::VERSION);
        derived_for(&store, config)?.keep_only(&wanted(&files), &whats).map_err(text)?;
    }
    let size = size_of(unused.iter().map(|found| found.len).sum());
    let verb = if dry_run { "would be deleted" } else { "deleted" };
    Ok(format!("{} files that no record names {verb}, {size}. {} are newer than a week and stay.\n", unused.len(), all - unused.len()))
}

/// `<to>/files` holds every file once, however many backups there are;
/// `<to>/ledger-<time>` is one backup.
fn backup(config: &Config, to: &Path) -> Result<String, String> {
    if keys::absolute(to).starts_with(keys::absolute(&config.data_dir)) {
        return Err(format!("{} is inside the data folder; a backup belongs on another disk", to.display()));
    }
    let (graph, store) = open(config)?;
    let files = stored_files(&graph).map_err(text)?;
    std::fs::create_dir_all(to).map_err(|e| format!("cannot make {}: {e}", to.display()))?;
    let there = LocalBlobs::open(to, files_key(&graph).map_err(text)?).map_err(text)?;
    drop(graph);
    let (mut copied, mut wrong) = (0, Vec::new());
    for file in files.iter().filter(|file| !file.in_ledger) {
        match store.copy_into(&there, &file.hash, false) {
            Ok(new) => copied += usize::from(new),
            // A copy from before the damage may be there already.
            Err(_) if there.verify(&file.hash).is_ok() => {
                wrong.push(format!("{}: damaged here, whole in the backup; ses-server restore mends it", file.title));
            }
            Err(e) => wrong.push(format!("{}: {}", file.title, e.message())),
        }
    }
    // The ledger last, so that it never names a file that is not there yet.
    let name = format!("ledger-{}", day_and_time());
    ledger_copy::copy_ledger(&config.data_dir.join(LEDGER_DIR), &to.join(&name)).map_err(text)?;
    let out = format!(
        "Backed up to {}: {name}, and {copied} new files of {}.\n{}",
        to.display(),
        files.len(),
        if config.key_file.is_some() {
            "It opens only with the key file or the recovery code. Neither is in it: keep them somewhere else.\n"
        } else {
            ""
        }
    );
    if wrong.is_empty() {
        return Ok(out);
    }
    Err(format!("{out}{} files have a problem:\n  {}", wrong.len(), wrong.join("\n  ")))
}

/// The newest whole backup in `from`.
fn latest(from: &Path) -> Result<PathBuf, String> {
    let entries = std::fs::read_dir(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?;
    entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("ledger-") && !name.ends_with(".partial") && path.is_dir()
        })
        .max()
        .ok_or_else(|| format!("there is no backup in {}", from.display()))
}

fn restore(config: &Config, from: &Path, only_check: bool) -> Result<String, String> {
    let ledger = latest(from)?;
    let name = ledger.file_name().unwrap_or_default().to_string_lossy().to_string();
    // Opening a ledger writes to it, so a copy is opened, not the backup.
    let trial = from.join(format!("trial-{}", stamp()));
    let read = read_backup(config, &ledger, from, &trial);
    let _ = std::fs::remove_dir_all(&trial);
    let (files, there) = read?;
    let wrong = problems(&there, &files);
    if !wrong.is_empty() {
        let changed = if only_check { "" } else { "Nothing was restored. " };
        return Err(format!("{changed}{} files in the backup are missing or damaged:\n  {}", wrong.len(), wrong.join("\n  ")));
    }
    if only_check {
        return Ok(format!("{name} opens, and all {} files it names are whole. Nothing changed.\n", files.len()));
    }
    std::fs::create_dir_all(&config.data_dir).map_err(text)?;
    let here = LocalBlobs::open(&config.data_dir, there.key().cloned()).map_err(text)?;
    let mut copied = 0;
    for file in files.iter().filter(|file| !file.in_ledger) {
        copied += usize::from(there.copy_into(&here, &file.hash, true).map_err(text)?);
    }
    let kept = ledger_copy::restore_ledger(&config.data_dir, &ledger, "before-restore").map_err(text)?;
    Ok(format!(
        "Restored {name} and {copied} files into {}.\n{}",
        config.data_dir.display(),
        kept.map(|kept| format!("The ledger that was there is kept at {}.\n", kept.display())).unwrap_or_default()
    ))
}

fn read_backup(config: &Config, ledger: &Path, from: &Path, trial: &Path) -> Result<(Vec<StoredFile>, LocalBlobs), String> {
    std::fs::create_dir_all(trial).map_err(|e| format!("cannot write to {}: {e}", from.display()))?;
    ledger_copy::copy_ledger(ledger, &trial.join(LEDGER_DIR)).map_err(text)?;
    let key = keys::read(config)?;
    let graph = GraphDb::open_with(trial, key.as_ref()).map_err(text)?;
    graph.declare(&crate::all_spaces()).map_err(text)?;
    let files = stored_files(&graph).map_err(text)?;
    let store = LocalBlobs::open(from, files_key(&graph).map_err(text)?).map_err(text)?;
    Ok((files, store))
}

fn stamp() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// In UTC, so that names sort by time through a change of clocks.
fn day_and_time() -> String {
    let format = time::macros::format_description!("[year]-[month]-[day]-[hour][minute][second]");
    time::OffsetDateTime::now_utc().format(&format).unwrap_or_else(|_| stamp().to_string())
}

fn size_of(bytes: u64) -> String {
    if bytes < 1 << 20 { format!("{} KB", bytes.div_ceil(1024)) } else { format!("{:.1} MB", bytes as f64 / 1_048_576.0) }
}

#[cfg(test)]
mod tests;
