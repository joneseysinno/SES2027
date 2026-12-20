//! A person's own UI preferences, as a graph node.
//!
//! One `person_prefs` node per person, stored as numbered-field CBOR (no
//! field names written) and tied to its person by a `prefs.of` edge
//! (`prefs` → `person`). Nothing in the payload names the person: that is
//! the edge's job. The JSON form ([`Prefs`]) exists only on the wire.

use ses_ports::auth::{Prefs, prefs_key};
use ses_ports::{
    Endpoint, ExpectVersion, GraphExt, NewEdge, NodeRef, Op, SesError, SesResult, spaces,
};

use super::Auth;

/// Edge kind tying a prefs node to its person.
pub const PREFS_OF: &str = "prefs.of";

#[derive(Debug, Clone, Default, PartialEq, minicbor::Encode, minicbor::Decode)]
struct PrefsRec {
    #[n(0)]
    hidden_home_dashboards: Vec<String>,
}

impl Auth {
    fn prefs_node(&self, person: NodeRef) -> SesResult<Option<NodeRef>> {
        Ok(self.graph.follow(&person, PREFS_OF, "prefs")?)
    }

    /// The person's prefs; `version: 0` (and defaults) until first saved.
    pub fn prefs(&self, person: NodeRef) -> SesResult<Prefs> {
        let _lock = self.graph.command();
        let Some(node) = self.prefs_node(person)? else {
            return Ok(Prefs::default());
        };
        let rec: PrefsRec = self.graph.get_cbor(&node)?.unwrap_or_default();
        Ok(Prefs {
            hidden_home_dashboards: rec.hidden_home_dashboards,
            version: self.graph.version(&node)?,
        })
    }

    pub fn set_prefs(
        &self,
        person: NodeRef,
        prefs: Prefs,
        expect: ExpectVersion,
    ) -> SesResult<Prefs> {
        let _w = self.write.lock();
        let _lock = self.graph.command();
        let rec = PrefsRec {
            hidden_home_dashboards: prefs.hidden_home_dashboards,
        };
        let existing = self.prefs_node(person)?;
        let current = match existing {
            Some(node) => self.graph.version(&node)?,
            None => 0,
        };
        if expect.version.is_some_and(|v| v != current) {
            return Err(SesError::Conflict(
                "Your preferences were changed elsewhere; reloaded.".into(),
            ));
        }
        let node = match existing {
            Some(node) => {
                self.graph.apply(vec![Op::put_cbor(node, &rec)?])?;
                node
            }
            None => {
                let node = self.graph.alloc_node(spaces::PERSON_PREFS)?;
                self.graph.apply(vec![
                    Op::put_cbor(node, &rec)?,
                    Op::Link(NewEdge::new(
                        PREFS_OF,
                        vec![Endpoint::new("prefs", node), Endpoint::new("person", person)],
                    )),
                ])?;
                node
            }
        };
        let version = self.graph.version(&node)?;
        Ok(Prefs {
            hidden_home_dashboards: rec.hidden_home_dashboards,
            version,
        })
    }
}

/// A person's preferences are one document (ADR 0120).
pub(crate) fn register_documents(docs: &ses_ports::Documents) {
    docs.register_owned(ses_ports::spaces::PERSON_PREFS, PREFS_OF, "person", ses_ports::Scope::Person, |p| prefs_key(*p));
}
