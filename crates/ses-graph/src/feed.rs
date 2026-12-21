//! [`Graph::commits_after`] and [`Graph::on_commit`] on the engine's claim
//! feed.
//!
//! The cursor is the engine's version vector in its own encoding
//! (`VersionVector::encode`), written as hex, so folded sessions (0.6.0,
//! D-050-45) travel with it. The
//! engine keeps the feed for the life of the ledger (SES never compacts,
//! ADR 0004), so a cursor from before a restart still reads on: old
//! sessions keep their revisions and the new session starts after them.

use std::collections::BTreeSet;

use infinite_db::session::VersionVector;
use infinite_db::{Claim, ReadView};
use ses_ports::{Commits, GraphResult, NodeRef};

use crate::{claims, GraphDb};

/// More claims than this since a cursor: tell the follower to reload
/// everything instead of naming every node.
const MOST_CLAIMS: usize = 20_000;

pub(crate) fn encode(vector: &VersionVector) -> String {
    vector.encode().iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn decode(text: &str) -> Option<VersionVector> {
    if text.len() % 2 != 0 {
        return None;
    }
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect::<Option<_>>()?;
    let mut at = 0;
    let vector = VersionVector::decode_from(&bytes, &mut at).ok()?;
    (at == bytes.len()).then_some(vector)
}

impl GraphDb {
    pub(crate) fn commits_after_cursor(&self, cursor: Option<&str>) -> GraphResult<Commits> {
        // The committed position now. No seal: the feed reads committed
        // claims, and a seal checkpoints (0.6.0), which every poll would
        // pay for (feedback F-16).
        let read = self.db.read();
        let now = read.version_vector();
        let Some(text) = cursor else {
            return Ok(Commits {
                cursor: encode(now),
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
            return Ok(reset(now));
        };
        // A cursor ahead of this ledger is another ledger's.
        if from
            .iter()
            .any(|(s, r)| now.get(*s).is_none_or(|have| *r > have))
        {
            return Ok(reset(now));
        }
        let mut stream = match self.db.subscribe(&from) {
            Ok(stream) => stream,
            Err(_) => return Ok(reset(now)),
        };
        let chunk = stream.next_chunk(MOST_CLAIMS + 1);
        if chunk.len() > MOST_CLAIMS {
            return Ok(reset(now));
        }
        // The cursor moves to the newest revision seen per session (the
        // stream keeps its own but does not show it: feedback F-15). A
        // folded session is already admitted in full and stays folded.
        let mut cursor = from;
        let mut touched = BTreeSet::new();
        let mut at_ms = 0;
        for claim in &chunk {
            at_ms = at_ms.max(claim.revision().stamp().physical_ms);
            cursor.raise(claim.session(), claim.revision());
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

    use infinite_db::{HlcStamp, RevisionId, SessionId};

    #[test]
    fn a_cursor_reads_back_as_the_same_vector() {
        let mut v = VersionVector::new();
        v.insert(SessionId(3), RevisionId::from_stamp(HlcStamp::unpack(0x1234_5678_9abc)));
        v.insert(SessionId(17), RevisionId::from_stamp(HlcStamp::unpack(42)));
        assert_eq!(decode(&encode(&v)), Some(v.clone()));
        // Folded sessions (0.6.0) travel with the cursor.
        let folded = v.with_folded(64, RevisionId::from_stamp(HlcStamp::unpack(7)));
        assert_eq!(decode(&encode(&folded)), Some(folded));
        assert_eq!(decode(&encode(&VersionVector::default())), Some(VersionVector::default()));
        assert_eq!(decode(""), None);
        assert_eq!(decode("zz"), None);
        // A 0.5.1 text cursor is not a vector: the client reloads once.
        assert_eq!(decode("3.1234"), None);
    }
}
