//! How invoice-suite records are stored (ADR 0036).
//!
//! The service works with the record views in `service.rs`, which carry the
//! nodes they point at. In the graph those references are relationships,
//! never fields: each record is a small numbered-field CBOR body with tags,
//! and its references are read back from edges.
//!
//! | View field               | Edge (roles)                                 |
//! |--------------------------|----------------------------------------------|
//! | rate `project`           | `invoice.rate` (rate, project)               |
//! | rate `set_by`            | `invoice.set_by` (rate, person)              |
//! | schedule `updated_by`    | `invoice.updated_by` (schedule, person)      |
//! | invoice `project`        | `invoice.bills` (invoice, project)           |
//! | invoice `created_by`     | `invoice.created_by` (invoice, person)       |
//! | line `entry`             | `invoice.draws` (line, entry)                |
//! | payment `recorded_by`    | `invoice.recorded_by` (payment, person)      |
//!
//! A body is written with [`Persist::body_op`]; the edges are written where
//! the reference is set.

use ses_ports::{
    Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Record, SesError, SesResult, SpaceDecl, Tag,
    spaces,
};

use super::service::{ClassRec, InvoiceRec, LineRec, PaymentRec, RateRec, ScheduleRec, Stored};
use crate::kinds;

/// Edge kinds that replace reference fields.
pub(super) mod refs {
    /// rate (tail) - person who set it.
    pub const SET_BY: &str = "invoice.set_by";
    /// rate schedule (tail) - person who last changed it.
    pub const UPDATED_BY: &str = "invoice.updated_by";
    /// invoice (tail) - person who drew it up.
    pub const CREATED_BY: &str = "invoice.created_by";
    /// payment (tail) - person who recorded it.
    pub const RECORDED_BY: &str = "invoice.recorded_by";
}

/// A two-ended relationship.
pub(super) fn link(kind: &str, r1: &str, n1: NodeRef, r2: &str, n2: NodeRef) -> Op {
    Op::Link(edge(kind, r1, n1, r2, n2))
}

pub(super) fn edge(kind: &str, r1: &str, n1: NodeRef, r2: &str, n2: NodeRef) -> NewEdge {
    NewEdge::new(kind, vec![Endpoint::new(r1, n1), Endpoint::new(r2, n2)])
}

// --- stored bodies ------------------------------------------------------------
// Field numbers are forever: add new ones, never reuse.

/// Tag keys (per space).
pub(super) mod tag {
    use ses_ports::Tag;
    /// Rate: type of work (empty = project default).
    pub const CLASS: u32 = Tag::FIRST_KEY;
    /// Invoice: status.
    pub const STATUS: u32 = Tag::FIRST_KEY;
    /// Invoice: number, once issued.
    pub const NUMBER: u32 = Tag::FIRST_KEY + 1;
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct RateBody {
    #[n(0)]
    pub(super) cents: i64,
    #[n(1)]
    pub(super) created_at: i64,
    #[n(2)]
    pub(super) class: String,
}

impl Record for RateBody {
    fn tags(&self) -> Vec<Tag> {
        vec![Tag::text(tag::CLASS, &self.class)]
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ScheduleBody {
    #[n(0)]
    pub(super) classes: Vec<ClassRec>,
    #[n(1)]
    pub(super) updated_at: i64,
}

impl Record for ScheduleBody {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct InvoiceBody {
    #[n(0)]
    pub(super) project_code: String,
    #[n(1)]
    pub(super) project_name: String,
    #[n(2)]
    pub(super) client_name: String,
    #[n(3)]
    pub(super) client_email: String,
    #[n(4)]
    pub(super) status: Stored,
    #[n(5)]
    pub(super) number: Option<String>,
    #[n(6)]
    pub(super) issue_date: Option<String>,
    #[n(7)]
    pub(super) due_date: Option<String>,
    #[n(8)]
    pub(super) terms_days: u32,
    #[n(9)]
    pub(super) notes: String,
    #[n(10)]
    pub(super) rate_cents: i64,
    #[n(11)]
    pub(super) total_cents: i64,
    #[n(12)]
    pub(super) created_at: i64,
    #[n(13)]
    pub(super) void_reason: Option<String>,
}

impl Record for InvoiceBody {
    fn tags(&self) -> Vec<Tag> {
        let mut out = vec![Tag::number(tag::STATUS, self.status as u64)];
        if let Some(n) = &self.number {
            out.push(Tag::text(tag::NUMBER, n));
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct LineBody {
    #[n(0)]
    pub(super) date: String,
    #[n(1)]
    pub(super) person_name: String,
    #[n(2)]
    pub(super) description: String,
    #[n(3)]
    pub(super) minutes: u32,
    #[n(4)]
    pub(super) rate_cents: i64,
    #[n(5)]
    pub(super) amount_cents: i64,
}

impl Record for LineBody {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct PaymentBody {
    #[n(0)]
    pub(super) amount_cents: i64,
    #[n(1)]
    pub(super) date: String,
    #[n(2)]
    pub(super) method: String,
    #[n(3)]
    pub(super) reference: String,
    #[n(4)]
    pub(super) created_at: i64,
}

impl Record for PaymentBody {}

// --- reading and writing --------------------------------------------------------

/// A record view stored as a CBOR body plus relationships.
pub(super) trait Persist: Sized {
    const SPACE: SpaceDecl;
    /// The `Put` of the body (with its tags). References are written by the
    /// caller as edges.
    fn body_op(&self, id: NodeRef) -> SesResult<Op>;
    /// The view: the body, with references read from the edges at `id`.
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self>;

    fn read(graph: &dyn Graph, id: NodeRef) -> SesResult<Option<Self>> {
        if id.space != Self::SPACE.id {
            return Ok(None);
        }
        match graph.get(&id)? {
            Some(bytes) => Self::from_body(graph, id, &bytes).map(Some),
            None => Ok(None),
        }
    }

    fn list(graph: &dyn Graph) -> SesResult<Vec<(NodeRef, Self)>> {
        graph
            .list(Self::SPACE)?
            .into_iter()
            .map(|(id, bytes)| Ok((id, Self::from_body(graph, id, &bytes)?)))
            .collect()
    }
}

fn decode<T: Record>(id: NodeRef, bytes: &[u8]) -> SesResult<T> {
    ses_ports::cbor::decode(bytes)
        .map_err(|e| SesError::Internal(format!("{id} could not be read: {e}")))
}

/// The node at `role` on the edge of `kind` at `id`. A missing edge is a
/// broken record.
fn must(graph: &dyn Graph, id: NodeRef, kind: &str, role: &str) -> SesResult<NodeRef> {
    graph
        .follow(&id, kind, role)?
        .ok_or_else(|| SesError::Internal(format!("{id} has no {kind} edge ({role})")))
}

impl Persist for RateRec {
    const SPACE: SpaceDecl = spaces::RATE;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &RateBody { cents: self.cents, created_at: self.created_at, class: self.class.clone() },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: RateBody = decode(id, body)?;
        Ok(RateRec {
            project: must(graph, id, kinds::RATE, "project")?,
            cents: b.cents,
            set_by: must(graph, id, refs::SET_BY, "person")?,
            created_at: b.created_at,
            class: b.class,
        })
    }
}

impl Persist for ScheduleRec {
    const SPACE: SpaceDecl = spaces::RATE_SCHEDULE;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &ScheduleBody { classes: self.classes.clone(), updated_at: self.updated_at },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: ScheduleBody = decode(id, body)?;
        Ok(ScheduleRec {
            classes: b.classes,
            updated_by: graph.follow(&id, refs::UPDATED_BY, "person")?,
            updated_at: b.updated_at,
        })
    }
}

impl Persist for InvoiceRec {
    const SPACE: SpaceDecl = spaces::INVOICE;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &InvoiceBody {
                project_code: self.project_code.clone(),
                project_name: self.project_name.clone(),
                client_name: self.client_name.clone(),
                client_email: self.client_email.clone(),
                status: self.status,
                number: self.number.clone(),
                issue_date: self.issue_date.clone(),
                due_date: self.due_date.clone(),
                terms_days: self.terms_days,
                notes: self.notes.clone(),
                rate_cents: self.rate_cents,
                total_cents: self.total_cents,
                created_at: self.created_at,
                void_reason: self.void_reason.clone(),
            },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: InvoiceBody = decode(id, body)?;
        Ok(InvoiceRec {
            project: must(graph, id, kinds::BILLS, "project")?,
            project_code: b.project_code,
            project_name: b.project_name,
            client_name: b.client_name,
            client_email: b.client_email,
            status: b.status,
            number: b.number,
            issue_date: b.issue_date,
            due_date: b.due_date,
            terms_days: b.terms_days,
            notes: b.notes,
            rate_cents: b.rate_cents,
            total_cents: b.total_cents,
            created_by: must(graph, id, refs::CREATED_BY, "person")?,
            created_at: b.created_at,
            void_reason: b.void_reason,
        })
    }
}

impl Persist for LineRec {
    const SPACE: SpaceDecl = spaces::INVOICE_LINE;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &LineBody {
                date: self.date.clone(),
                person_name: self.person_name.clone(),
                description: self.description.clone(),
                minutes: self.minutes,
                rate_cents: self.rate_cents,
                amount_cents: self.amount_cents,
            },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: LineBody = decode(id, body)?;
        Ok(LineRec {
            entry: must(graph, id, kinds::DRAWS, "entry")?,
            date: b.date,
            person_name: b.person_name,
            description: b.description,
            minutes: b.minutes,
            rate_cents: b.rate_cents,
            amount_cents: b.amount_cents,
        })
    }
}

impl Persist for PaymentRec {
    const SPACE: SpaceDecl = spaces::PAYMENT;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &PaymentBody {
                amount_cents: self.amount_cents,
                date: self.date.clone(),
                method: self.method.clone(),
                reference: self.reference.clone(),
                created_at: self.created_at,
            },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: PaymentBody = decode(id, body)?;
        Ok(PaymentRec {
            amount_cents: b.amount_cents,
            date: b.date,
            method: b.method,
            reference: b.reference,
            recorded_by: must(graph, id, refs::RECORDED_BY, "person")?,
            created_at: b.created_at,
        })
    }
}
