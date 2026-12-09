//! Copy-and-convert: replay a whole ledger into a fresh one, converting JSON
//! records on the way (ADR 0036).
//!
//! An infinite-db ledger is append-only, so converting in place would leave
//! every old JSON revision in history for good. Instead every claim of the
//! old ledger is replayed, oldest revision first, into a new ledger through
//! the normal `apply` path:
//!
//! * a node revision becomes a `Put` of the same id (converted when its
//!   space has a [`Converter`] and the payload is not CBOR yet; copied with
//!   its tags otherwise); a tombstone becomes a `Delete`;
//! * a relationship revision becomes a `LinkAs` with the same id (attribute
//!   changes replay as rewrites); its tombstone becomes an `Unlink`.
//!
//! Ids, the order of revisions, version numbers and every relationship are
//! kept. The ledger's own revision stamps become the migration's time;
//! records keep their own times (`created_at`, `updated_at`) as data.
//! [`verify`] then compares the two ledgers node by node.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use infinite_db::{Claim, InfiniteDb};
use ses_ports::migrate::Converter;
use ses_ports::node::spaces::{LINK_SPACE_ID, RESERVED_SPACE_MIN};
use ses_ports::{EdgeId, Graph, GraphError, GraphResult, NodeRef, Op, SpaceDecl};

use crate::{GraphDb, LEDGER_DIR, SEAL_DEADLINE, claims, storage};

/// Ops per command while replaying. A command never holds two revisions of
/// one id, so every revision stays its own claim.
const BATCH: usize = 512;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SpaceCount {
    /// Live nodes at the end.
    pub live: usize,
    /// Node revisions replayed (puts and deletes).
    pub revisions: usize,
    /// Revisions that were JSON and went through a converter.
    pub converted: usize,
}

#[derive(Debug, Default)]
pub struct Report {
    pub spaces: BTreeMap<u16, SpaceCount>,
    /// Relationships made from references that old records held as fields.
    pub derived_links: usize,
    /// Nodes split out of old records (live at the end).
    pub derived_nodes: usize,
    pub link_revisions: usize,
    pub live_links: usize,
    /// Claims in scopes SES does not own (left behind).
    pub skipped: usize,
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "space  live  revisions  converted")?;
        for (space, c) in &self.spaces {
            writeln!(f, "{space:>5} {:>5} {:>10} {:>10}", c.live, c.revisions, c.converted)?;
        }
        writeln!(
            f,
            "links: {} live, {} revisions replayed, {} made from record fields; {} nodes split out of records; {} other claims skipped",
            self.live_links, self.link_revisions, self.derived_links, self.derived_nodes, self.skipped
        )
    }
}

/// Every claim in the ledger under `data_dir`, oldest revision first.
fn all_claims(data_dir: &Path) -> GraphResult<Vec<Claim>> {
    let db = InfiniteDb::open(data_dir.join(LEDGER_DIR)).map_err(storage)?;
    let cut = db.seal(SEAL_DEADLINE).map_err(storage)?;
    let (mut claims, _feed) = db.bootstrap(&cut).map_err(storage)?;
    claims.sort_by_key(|c| c.revision());
    Ok(claims)
}

/// Replay the ledger in `from` into a new ledger in `to` (which must not
/// hold one yet). `spaces` must name every space in use.
pub fn copy_convert(
    from: &Path,
    to: &Path,
    spaces: &[SpaceDecl],
    converters: &[Converter],
) -> GraphResult<Report> {
    if to.join(LEDGER_DIR).exists() {
        return Err(GraphError::Invalid(format!(
            "{} already holds a ledger",
            to.display()
        )));
    }
    let claims = all_claims(from)?;
    let dst = GraphDb::open(to)?;
    dst.declare(spaces)?;
    let names: HashMap<u16, SpaceDecl> = spaces.iter().map(|s| (s.id, *s)).collect();
    let conv: HashMap<u16, &Converter> = converters.iter().map(|c| (c.space.id, c)).collect();

    // Made from a record's latest converted revision: its relationships
    // and the nodes split out of it.
    let mut derived: HashMap<NodeRef, BTreeSet<EdgeId>> = HashMap::new();
    let mut split: HashMap<NodeRef, BTreeMap<NodeRef, (Vec<u8>, Vec<ses_ports::Tag>)>> =
        HashMap::new();
    let mut report = Report::default();
    let mut batch: Vec<Op> = Vec::new();
    let mut in_batch: HashSet<u128> = HashSet::new();
    let flush = |batch: &mut Vec<Op>, in_batch: &mut HashSet<u128>| -> GraphResult<()> {
        if !batch.is_empty() {
            dst.apply(std::mem::take(batch))?;
            in_batch.clear();
        }
        Ok(())
    };

    for claim in &claims {
        // Relationships a converter made; written after the node's put.
        let mut extra: Vec<Op> = Vec::new();
        let scope = claim.scope().0;
        let id = claim.id().raw();
        let op = if scope == LINK_SPACE_ID as u64 {
            report.link_revisions += 1;
            if claim.tombstone() {
                Op::Unlink(EdgeId(id))
            } else {
                let edge = claims::edge_from_claim(claim).ok_or_else(|| {
                    GraphError::Codec(format!("relationship {id:x} could not be read"))
                })?;
                Op::LinkAs(edge)
            }
        } else if scope == 0 || scope >= RESERVED_SPACE_MIN as u64 {
            report.skipped += 1;
            continue;
        } else {
            let space = scope as u16;
            if !names.contains_key(&space) {
                return Err(GraphError::UndeclaredSpace(space));
            }
            let node = NodeRef::new(space, id);
            let count = report.spaces.entry(space).or_default();
            count.revisions += 1;
            if claim.tombstone() {
                // A deleted node takes what was made for it along.
                for id in derived.remove(&node).unwrap_or_default() {
                    extra.push(Op::Unlink(id));
                }
                for (n, _) in split.remove(&node).unwrap_or_default() {
                    extra.push(Op::Delete { node: n });
                }
                Op::Delete { node }
            } else {
                let payload = claim.payload().to_vec();
                match conv.get(&space) {
                    Some(c) if !ses_ports::cbor::is_cbor(&payload) => {
                        let out = (c.convert)(node, &payload).map_err(|e| {
                            GraphError::Codec(format!(
                                "{node} ({}) revision could not be converted: {e}",
                                c.space.name
                            ))
                        })?;
                        count.converted += 1;
                        // Split-out nodes first: new relationships may end at them.
                        let before = split.remove(&node).unwrap_or_default();
                        let mut now = BTreeMap::new();
                        for d in out.nodes {
                            let same = before.get(&d.node) == Some(&(d.payload.clone(), d.tags.clone()));
                            if !same {
                                extra.push(Op::Put {
                                    node: d.node,
                                    payload: d.payload.clone(),
                                    tags: d.tags.clone(),
                                });
                            }
                            now.insert(d.node, (d.payload, d.tags));
                        }
                        let old_links = derived.remove(&node).unwrap_or_default();
                        let mut new_links = BTreeSet::new();
                        for link in out.links {
                            let id = ses_ports::migrate::link_id(&link);
                            if !new_links.insert(id) || old_links.contains(&id) {
                                continue;
                            }
                            extra.push(Op::LinkAs(ses_ports::Edge {
                                id,
                                kind: link.kind,
                                endpoints: link.endpoints,
                                attrs: link.attrs,
                            }));
                        }
                        for id in old_links.difference(&new_links) {
                            extra.push(Op::Unlink(*id));
                        }
                        for gone in before.keys().filter(|n| !now.contains_key(n)) {
                            extra.push(Op::Delete { node: *gone });
                        }
                        if !new_links.is_empty() {
                            derived.insert(node, new_links);
                        }
                        if !now.is_empty() {
                            split.insert(node, now);
                        }
                        Op::Put {
                            node,
                            payload: out.payload,
                            tags: out.tags,
                        }
                    }
                    _ => Op::Put {
                        node,
                        payload,
                        tags: claims::node_tags(claim),
                    },
                }
            }
        };
        if !in_batch.insert(id) || batch.len() >= BATCH {
            flush(&mut batch, &mut in_batch)?;
            in_batch.insert(id);
        }
        batch.push(op);
        if !extra.is_empty() {
            // A relationship may end at a node later in this batch; keep it
            // simple and give derived links their own command.
            flush(&mut batch, &mut in_batch)?;
            dst.apply(extra)?;
        }
    }
    flush(&mut batch, &mut in_batch)?;

    for (space, count) in report.spaces.iter_mut() {
        count.live = dst.list(names[space])?.len();
    }
    report.derived_links = derived.values().map(|s| s.len()).sum();
    report.derived_nodes = split.values().map(|s| s.len()).sum();
    report.live_links = live_links(&claims);
    Ok(report)
}

/// Live relationship ids: latest revision per id is not a tombstone.
fn live_links(claims: &[Claim]) -> usize {
    let mut latest: HashMap<u128, bool> = HashMap::new();
    for c in claims {
        if c.scope().0 == LINK_SPACE_ID as u64 {
            latest.insert(c.id().raw(), !c.tombstone());
        }
    }
    latest.values().filter(|l| **l).count()
}

/// Check the new ledger in `to` against the old one in `from`: the same
/// live nodes with the same versions, the same relationships, and in the
/// spaces of `converted` no JSON payload left anywhere in history; outside
/// them, identical payloads. Answers every difference found.
pub fn verify(
    from: &Path,
    to: &Path,
    spaces: &[SpaceDecl],
    converted: &[SpaceDecl],
) -> GraphResult<Vec<String>> {
    let old = all_claims(from)?;
    let new = GraphDb::open(to)?;
    new.declare(spaces)?;
    let converted: HashSet<u16> = converted.iter().map(|s| s.id).collect();

    let mut by_id: BTreeMap<u128, Vec<&Claim>> = BTreeMap::new();
    for c in &old {
        by_id.entry(c.id().raw()).or_default().push(c);
    }
    let mut problems = Vec::new();
    for (id, revs) in by_id {
        let scope = revs[0].scope().0;
        if scope == LINK_SPACE_ID as u64 {
            let want = revs.last().and_then(|c| claims::edge_from_claim(c));
            let got = new.edge(EdgeId(id))?;
            if want != got {
                problems.push(format!("relationship {id:x} differs"));
            }
            continue;
        }
        if scope == 0 || scope >= RESERVED_SPACE_MIN as u64 {
            continue;
        }
        let node = NodeRef::new(scope as u16, id);
        let old_hist: Vec<&[u8]> = {
            let mut h = Vec::new();
            for c in &revs {
                if c.tombstone() {
                    h.clear();
                } else {
                    h.push(c.payload());
                }
            }
            h
        };
        let new_hist = new.history(&node)?;
        if old_hist.len() != new_hist.len() {
            problems.push(format!(
                "{node}: {} revisions before, {} after",
                old_hist.len(),
                new_hist.len()
            ));
            continue;
        }
        if converted.contains(&node.space) {
            if new_hist.iter().any(|p| !ses_ports::cbor::is_cbor(p)) {
                problems.push(format!("{node}: a JSON revision is left"));
            }
        } else if old_hist.iter().zip(&new_hist).any(|(a, b)| *a != b.as_slice()) {
            problems.push(format!("{node}: payload changed in a space with no converter"));
        }
    }
    Ok(problems)
}

/// Spaces in `spaces` that still hold a live JSON payload (a converter
/// exists for them, so the ledger needs `copy_convert` first).
pub fn json_left(graph: &dyn Graph, spaces: &[SpaceDecl]) -> GraphResult<Vec<(SpaceDecl, usize)>> {
    let mut out = Vec::new();
    for space in spaces {
        let n = graph
            .list(*space)?
            .iter()
            .filter(|(_, p)| !ses_ports::cbor::is_cbor(p))
            .count();
        if n > 0 {
            out.push((*space, n));
        }
    }
    Ok(out)
}
