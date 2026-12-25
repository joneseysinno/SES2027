//! Change what some records hold, in the whole history of a ledger, and keep
//! everything else: ids, revisions, the time of every save, relationships,
//! and what each past save saw (ADR 0198).
//!
//! `migrate` replays a ledger through `apply`, which gives every record the
//! time of the move. That is right for a one-time change of form, and wrong
//! for a ledger whose past people look things up in. Here every claim keeps
//! its own revision: the claims go into a new ledger as they are, and the
//! saves they came in are recorded there one by one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use infinite_db::encryption::Encryption;
use infinite_db::{Claim, CommitSpan, Database, EngineError, InfiniteDb, OpenOptions, RevisionId, SessionId};
use ses_ports::node::spaces::RESERVED_SPACE_MIN;
use ses_ports::{GraphError, GraphResult, NodeRef};

use crate::keys::{self, COPY_DIR, LedgerKey, RecoveryCode};
use crate::storage;

/// Session 0 holds claims from before saves were recorded at all.
const NO_SESSION: u32 = 0;

/// What [`rewrite`] did, or would do.
#[derive(Debug, Default)]
pub struct Rewritten {
    /// Revisions in the ledger, and how many of them changed.
    pub revisions: usize,
    pub changed: usize,
    pub saves: usize,
    /// Bytes of record in the ledger before and after.
    pub before: u64,
    pub after: u64,
}

pub enum Outcome {
    /// A dry run, or nothing to change.
    Unchanged(Rewritten),
    /// The old ledger is kept here. An encrypted one has a new recovery code.
    Done { did: Rewritten, kept: PathBuf, code: Option<RecoveryCode> },
    /// An earlier run had made the copy and this one put it in place.
    Finished,
}

/// The saves of a ledger, in order, and how much of each session every one
/// of them saw.
struct Saves {
    spans: Vec<CommitSpan>,
    /// Revisions of each session, in order.
    sessions: BTreeMap<u32, Vec<RevisionId>>,
    /// For each span: claims seen of each session. `None` when the ledger has
    /// no record of the save and its bounds are a guess.
    seen: Vec<Option<Vec<usize>>>,
}

/// Give every node revision to `change`, oldest first. It answers the new
/// payload, or `None` to leave the revision as it is. The server must be
/// stopped. With `dry_run` the new ledger is made, checked and removed.
pub fn rewrite(
    data_dir: &Path,
    key: Option<&LedgerKey>,
    kept_as: &str,
    dry_run: bool,
    mut change: impl FnMut(&NodeRef, &[u8]) -> GraphResult<Option<Vec<u8>>>,
) -> GraphResult<Outcome> {
    if keys::finish(data_dir).map_err(storage)? {
        return Ok(Outcome::Finished);
    }
    let (ledger, copy) = keys::clear_for_copy(data_dir)?;
    let (mut claims, saves) = {
        let db = open(&ledger, key.map(LedgerKey::encryption))?;
        if db.branches().iter().any(|branch| branch.id != infinite_db::BranchId::MAIN) {
            return Err(refused("it has branches, which this cannot carry over"));
        }
        let claims = db.inner().export_claims();
        let saves = saves_of(db.inner(), &claims)?;
        (claims, saves)
    };

    let mut did = Rewritten { revisions: claims.len(), saves: saves.spans.len(), ..Default::default() };
    claims.sort_by_key(|claim| (claim.revision(), claim.session()));
    for claim in &mut claims {
        did.before += claim.payload().len() as u64;
        let scope = claim.scope().0;
        if !claim.tombstone() && scope > 0 && scope < u64::from(RESERVED_SPACE_MIN) {
            let node = NodeRef::new(scope as u16, claim.id().raw());
            if let Some(payload) = change(&node, claim.payload())? {
                *claim = claim.clone().with_payload(payload);
                did.changed += 1;
            }
        }
        did.after += claim.payload().len() as u64;
    }
    if did.changed == 0 {
        return Ok(Outcome::Unchanged(did));
    }

    // An encrypted copy is locked afresh, so it needs a recovery code of its
    // own, as `keys encrypt` gives one.
    let (key, code) = match key {
        Some(key) => {
            let (key, code) = key.with_recovery()?;
            (Some(key), Some(code))
        }
        None => (None, None),
    };
    let encryption = key.as_ref().map(LedgerKey::encryption);
    let partial = data_dir.join(format!("{COPY_DIR}.partial"));
    let made = write(&partial, encryption, claims, &saves);
    if made.is_err() || dry_run {
        let _ = std::fs::remove_dir_all(&partial);
    }
    made?;
    if dry_run {
        return Ok(Outcome::Unchanged(did));
    }
    std::fs::rename(&partial, &copy).map_err(storage)?;
    let kept = keys::swap_in(data_dir, kept_as)?;
    Ok(Outcome::Done { did, kept, code })
}

fn refused(why: impl std::fmt::Display) -> GraphError {
    GraphError::Invalid(format!("the ledger was not changed: {why}"))
}

fn open(path: &Path, encryption: Option<&Encryption>) -> GraphResult<InfiniteDb> {
    let options = OpenOptions { encryption: encryption.cloned(), ..OpenOptions::default() };
    InfiniteDb::open_with(path, options).map_err(keys::explain)
}

/// How many of `revisions` a cut admits.
fn seen_of(cut: &infinite_db::SealedCut, sessions: &BTreeMap<u32, Vec<RevisionId>>) -> Vec<usize> {
    sessions
        .iter()
        .map(|(session, revisions)| {
            revisions.partition_point(|revision| cut.admits_revision(SessionId(*session), *revision))
        })
        .collect()
}

fn saves_of(db: &Database, claims: &[Claim]) -> GraphResult<Saves> {
    let mut sessions: BTreeMap<u32, Vec<RevisionId>> = BTreeMap::new();
    for claim in claims {
        sessions.entry(claim.session().0).or_default().push(claim.revision());
    }
    let mut known = Vec::new();
    for (session, revisions) in &mut sessions {
        revisions.sort_unstable();
        if *session == NO_SESSION {
            continue;
        }
        let id = SessionId(*session);
        let mut at = 0;
        while at < revisions.len() {
            let first = revisions[at];
            match db.cut_for_revision(id, first) {
                Ok(cut) => {
                    // A save sees all of itself and nothing later of its session.
                    let end = revisions.partition_point(|r| cut.admits_revision(id, *r));
                    if end <= at {
                        return Err(refused(format!("a save of session {session} does not see itself")));
                    }
                    known.push((CommitSpan { session: id, first, last: revisions[end - 1] }, Some(cut)));
                    at = end;
                }
                Err(EngineError::CommitNotRecorded { .. }) => at += 1,
                Err(e) => return Err(storage(e)),
            }
        }
    }
    // The bounds `as_of` goes by today where a save has no record.
    let gap = Duration::from_millis(crate::LAST_COPY_GAP_MS);
    let guessed = db.guess_commit_spans(gap).map_err(storage)?;
    known.extend(guessed.into_iter().map(|span| (span, None)));
    known.sort_unstable_by_key(|(span, _)| (span.last, span.session));
    let (spans, seen) =
        known.into_iter().map(|(span, cut)| (span, cut.map(|cut| seen_of(&cut, &sessions)))).unzip();
    Ok(Saves { spans, sessions, seen })
}

/// Make the ledger at `path`, and read it back.
fn write(path: &Path, encryption: Option<&Encryption>, mut claims: Vec<Claim>, saves: &Saves) -> GraphResult<()> {
    let order = |claim: &Claim| (claim.id(), claim.revision());
    claims.sort_by_key(order);
    std::fs::create_dir_all(path).map_err(storage)?;
    open(path, encryption)?.inner().merge_claims(claims.clone()).map_err(storage)?;
    // Merging records one save for each session. Take that away and record
    // the real ones.
    std::fs::remove_file(path.join("meta").join("commits.bin")).map_err(storage)?;
    Database::repair_commit_log_with(path, encryption).map_err(storage)?;
    open(path, encryption)?.inner().record_past_commits(saves.spans.clone()).map_err(storage)?;

    let new = open(path, encryption)?;
    let mut found = new.inner().export_claims();
    found.sort_by_key(order);
    if found != claims {
        return Err(refused("the copy does not hold the same records"));
    }
    for (span, seen) in saves.spans.iter().zip(&saves.seen) {
        let cut = new.inner().cut_for_revision(span.session, span.first).map_err(storage)?;
        if seen.as_ref().is_some_and(|seen| *seen != seen_of(&cut, &saves.sessions)) {
            return Err(refused("a past save would not see what it saw before"));
        }
    }
    Ok(())
}
