//! A person's own UI preferences, as a graph node.
//!
//! One `person_prefs` node per person, stored as numbered-field CBOR (no
//! field names written) and tied to its person by a `prefs.of` edge
//! (`prefs` → `person`). Nothing in the payload names the person: that is
//! the edge's job. The JSON form ([`Prefs`]) exists only on the wire.

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use ses_ports::auth::{Look, PayRate, Prefs, prefs_key};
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
    /// What the person is paid an hour, in cents (ADR 0142).
    #[n(1)]
    pay_cents: Option<i64>,
    /// `Look::id`; none until the person chooses.
    #[n(2)]
    look: Option<String>,
}

/// Nobody is paid more than this an hour; a figure over it is a typing slip.
const HIGHEST_PAY: i64 = 10_000;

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
            look: Look::of(rec.look.as_deref().unwrap_or_default()),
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
        let rec = PrefsRec {
            hidden_home_dashboards: prefs.hidden_home_dashboards,
            look: Some(prefs.look.id().into()),
            ..self.prefs_rec(existing)?
        };
        let node = self.put_prefs(person, existing, &rec)?;
        let version = self.graph.version(&node)?;
        Ok(Prefs {
            look: prefs.look,
            hidden_home_dashboards: rec.hidden_home_dashboards,
            version,
        })
    }

    /// The person's own pay rate. Only ever called for the caller.
    pub fn pay_rate(&self, person: NodeRef) -> SesResult<PayRate> {
        let _lock = self.graph.command();
        let rec = self.prefs_rec(self.prefs_node(person)?)?;
        Ok(PayRate { hourly: rec.pay_cents.map(|c| Decimal::new(c, 2)) })
    }

    /// Set the person's own pay rate; none, or zero, takes it away.
    pub fn set_pay_rate(&self, person: NodeRef, pay: PayRate) -> SesResult<PayRate> {
        let hourly = pay.hourly.map(|r| r.round_dp(2)).filter(|r| !r.is_zero());
        if hourly.is_some_and(|r| r.is_sign_negative() || r > Decimal::from(HIGHEST_PAY)) {
            return Err(SesError::Invalid(
                "Enter what you are paid for one hour, such as 85 or 85.50.".into(),
            ));
        }
        let _w = self.write.lock();
        let _lock = self.graph.command();
        let existing = self.prefs_node(person)?;
        let rec = PrefsRec {
            pay_cents: hourly.and_then(|r| (r * Decimal::ONE_HUNDRED).to_i64()),
            ..self.prefs_rec(existing)?
        };
        self.put_prefs(person, existing, &rec)?;
        Ok(PayRate { hourly })
    }

    fn prefs_rec(&self, node: Option<NodeRef>) -> SesResult<PrefsRec> {
        Ok(match node {
            Some(node) => self.graph.get_cbor(&node)?.unwrap_or_default(),
            None => PrefsRec::default(),
        })
    }

    /// Write the record, on a new node tied to its person the first time.
    fn put_prefs(
        &self,
        person: NodeRef,
        existing: Option<NodeRef>,
        rec: &PrefsRec,
    ) -> SesResult<NodeRef> {
        Ok(match existing {
            Some(node) => {
                self.graph.apply(vec![Op::put_cbor(node, rec)?])?;
                node
            }
            None => {
                let node = self.graph.alloc_node(spaces::PERSON_PREFS)?;
                self.graph.apply(vec![
                    Op::put_cbor(node, rec)?,
                    Op::Link(NewEdge::new(
                        PREFS_OF,
                        vec![Endpoint::new("prefs", node), Endpoint::new("person", person)],
                    )),
                ])?;
                node
            }
        })
    }
}

/// A person's preferences are one document (ADR 0120).
pub(crate) fn register_documents(docs: &ses_ports::Documents) {
    docs.register_owned(ses_ports::spaces::PERSON_PREFS, PREFS_OF, "person", ses_ports::Scope::Person, |p| prefs_key(*p));
}
