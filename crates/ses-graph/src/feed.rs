//! [`Graph::commits_after`] and [`Graph::on_commit`] on the engine's claim
//! feed.
//!
//! The cursor is the engine's version vector written as text:
//! `<session hex>.<packed revision hex>` per session, comma separated. The
//! engine keeps the feed for the life of the ledger (SES never compacts,
//! ADR 0004), so a cursor from before a restart still reads on: old
//! sessions keep their revisions and the new session starts after them.

use std::collections::{BTreeMap, BTreeSet};

use infinite_db::session::VersionVector;
use infinite_db::{Claim, HlcStamp, ReadView, RevisionId, SessionId};
use ses_ports::{Commits, GraphResult, NodeRef};

use crate::{claims, storage, GraphDb};

/// More claims than this since a cursor: tell the follower to reload
/// everything instead of naming every node.
const MOST_CLAIMS: usize = 20_000;

pub(crate) fn encode(vector: &VersionVector) -> String {
    vector
        .0
        .iter()
        .map(|(s, r)| format!("{:x}.{:x}", s.0, r.stamp().pack()))
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) fn decode(text: &str) -> Option<VersionVector> {
    let mut out = BTreeMap::new();
    for part in text.split(',').filter(|p| !p.is_empty()) {
        let (s, r) = part.split_once('.')?;
        let session = SessionId(u32::from_str_radix(s, 16).ok()?);
        let revision = RevisionId::from_stamp(HlcStamp::unpack(u128::from_str_radix(r, 16).ok()?));
        out.insert(session, revision);
    }
    Some(VersionVector(out))
}

impl GraphDb {
    pub(crate) fn commits_after_cursor(&self, cursor: Option<&str>) -> GraphResult<Commits> {
        let now = self.db.seal(crate::SEAL_DEADLINE).map_err(storage)?;
        let Some(text) = cursor else {
            return Ok(Commits {
                cursor: encode(now.vector()),
                ..Default::default()
            });
        };
        let reset = |vector: &VersionVector| Commits {
            cursor: encode(vector),
            touched: Vec::new(),
            at_ms: 0,
            reset: true,
        };
        let Some(from) = decode(text) else {
            return Ok(reset(now.vector()));
        };
        // A cursor ahead of this ledger is another ledger's.
        if from
            .0
            .iter()
            .any(|(s, r)| now.vector().get(*s).is_none_or(|have| *r > have))
        {
            return Ok(reset(now.vector()));
        }
        let mut stream = match self.db.subscribe(&from) {
            Ok(stream) => stream,
            Err(_) => return Ok(reset(now.vector())),
        };
        let chunk = stream.next_chunk(MOST_CLAIMS + 1);
        if chunk.len() > MOST_CLAIMS {
            return Ok(reset(now.vector()));
        }
        // The cursor moves to the newest revision seen per session (the
        // stream keeps its own but does not show it: feedback F-15).
        let mut cursor = from;
        let mut touched = BTreeSet::new();
        let mut at_ms = 0;
        for claim in &chunk {
            at_ms = at_ms.max(claim.revision().stamp().physical_ms);
            let seen = cursor.get(claim.session()).unwrap_or(RevisionId::ZERO);
            if claim.revision() > seen {
                cursor.0.insert(claim.session(), claim.revision());
            }
            self.nodes_of(claim, &mut touched);
        }
        Ok(Commits {
            cursor: encode(&cursor),
            touched: touched.into_iter().collect(),
            at_ms,
            reset: false,
        })
    }

    /// The SES nodes a claim names: itself, or a relationship's ends. A
    /// removed relationship's tombstone has no ends, so they come from the
    /// last revision it had.
    fn nodes_of(&self, claim: &Claim, out: &mut BTreeSet<NodeRef>) {
        if claim.scope() != claims::link_scope() {
            if let Ok(space) = u16::try_from(claim.scope().0) {
                out.insert(NodeRef::new(space, claim.id().raw()));
            }
            return;
        }
        let edge = if claim.tombstone() {
            self.db
                .fetch(claim.id(), ReadView::Live)
                .iter()
                .rev()
                .find_map(claims::edge_from_claim)
        } else {
            claims::edge_from_claim(claim)
        };
        if let Some(edge) = edge {
            out.extend(edge.endpoints.iter().map(|e| e.node));
        }
    }

    pub(crate) fn wake_followers(&self) {
        for wake in self.on_commit.read().iter() {
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_reads_back_as_the_same_vector() {
        let mut v = BTreeMap::new();
        v.insert(
            SessionId(3),
            RevisionId::from_stamp(HlcStamp::unpack(0x1234_5678_9abc)),
        );
        v.insert(SessionId(17), RevisionId::from_stamp(HlcStamp::unpack(42)));
        let v = VersionVector(v);
        assert_eq!(decode(&encode(&v)), Some(v));
        assert_eq!(decode(""), Some(VersionVector::default()));
        assert_eq!(decode("zz"), None);
    }
}
