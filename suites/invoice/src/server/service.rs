use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ses_ports::{
    ActivityLog, BillableTime, Graph, NodeRef, PersonDirectory, Principal, ProjectLookup,
    SesError, SesResult, spaces,
};
use time::macros::format_description;
use time::{Date, OffsetDateTime};

use super::money::from_cents;
use super::store::Persist;
use super::pdf::Company;
use crate::dto::*;
use crate::kinds;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[cbor(index_only)]
pub(super) enum Stored {
    #[n(0)]
    Draft,
    #[n(1)]
    Issued,
    #[n(2)]
    Void,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct RateRec {
    pub(super) project: NodeRef,
    /// Zero clears a type-of-work rate (rates are kept as a history).
    pub(super) cents: i64,
    pub(super) set_by: NodeRef,
    pub(super) created_at: i64,
    /// The type of work; empty for the project's default rate.
    pub(super) class: String,
}

/// The office rate schedule: one document.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct ScheduleRec {
    pub(super) classes: Vec<ClassRec>,
    pub(super) updated_by: Option<NodeRef>,
    pub(super) updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub(super) struct ClassRec {
    #[n(0)]
    pub(super) name: String,
    #[serde(default)]
    #[n(1)]
    pub(super) cents: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct InvoiceRec {
    pub(super) project: NodeRef,
    pub(super) project_code: String,
    pub(super) project_name: String,
    pub(super) client_name: String,
    pub(super) client_email: String,
    pub(super) status: Stored,
    pub(super) number: Option<String>,
    pub(super) issue_date: Option<String>,
    pub(super) due_date: Option<String>,
    pub(super) terms_days: u32,
    pub(super) notes: String,
    pub(super) rate_cents: i64,
    pub(super) total_cents: i64,
    pub(super) created_by: NodeRef,
    pub(super) created_at: i64,
    pub(super) void_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct LineRec {
    pub(super) entry: NodeRef,
    pub(super) date: String,
    pub(super) person_name: String,
    pub(super) description: String,
    pub(super) minutes: u32,
    pub(super) rate_cents: i64,
    pub(super) amount_cents: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PaymentRec {
    pub(super) amount_cents: i64,
    pub(super) date: String,
    pub(super) method: String,
    pub(super) reference: String,
    pub(super) recorded_by: NodeRef,
    pub(super) created_at: i64,
}

pub(super) const DATE_FORMAT: &[time::format_description::BorrowedFormatItem<'static>] =
    format_description!("[year]-[month]-[day]");

pub(super) fn today() -> Date {
    OffsetDateTime::now_utc().date()
}

pub(super) fn fmt_date(d: Date) -> String {
    d.format(DATE_FORMAT).unwrap_or_default()
}

pub(super) fn parse_date(text: &str, what: &str) -> SesResult<Date> {
    Date::parse(text.trim(), DATE_FORMAT)
        .map_err(|_| SesError::Invalid(format!("{what} must be a date like 2027-03-31.")))
}

pub struct InvoiceService {
    pub(super) graph: Arc<dyn Graph>,
    pub(super) time: Arc<dyn BillableTime>,
    pub(super) projects: Arc<dyn ProjectLookup>,
    pub(super) people: Arc<dyn PersonDirectory>,
    pub(super) activity: Arc<dyn ActivityLog>,
    pub(super) company: Company,
    pub(super) changes: Arc<dyn ses_ports::ChangeLog>,
}

impl InvoiceService {
    pub fn new(
        graph: Arc<dyn Graph>,
        time: Arc<dyn BillableTime>,
        projects: Arc<dyn ProjectLookup>,
        people: Arc<dyn PersonDirectory>,
        activity: Arc<dyn ActivityLog>,
        company: Company,
    ) -> Self {
        Self {
            graph,
            time,
            projects,
            people,
            activity,
            company,
            changes: Arc::new(ses_ports::NoChanges),
        }
    }

    /// Announce saves on the server's change feed (see `ses_ports::changes`).
    pub fn with_changes(mut self, changes: Arc<dyn ses_ports::ChangeLog>) -> Self {
        self.changes = changes;
        self
    }

    pub(super) fn require_manage(p: &Principal) -> SesResult<()> {
        if p.can_manage_billing() {
            Ok(())
        } else {
            Err(SesError::Forbidden(
                "Only billing staff can do that.".into(),
            ))
        }
    }

    pub(super) fn require_view(p: &Principal) -> SesResult<()> {
        if p.can_view_billing() {
            Ok(())
        } else {
            Err(SesError::Forbidden(
                "Invoices are only visible to billing and accounting staff.".into(),
            ))
        }
    }

    pub(super) fn load_invoice(&self, id: NodeRef) -> SesResult<InvoiceRec> {
        if id.space != spaces::INVOICE.id {
            return Err(SesError::NotFound("That invoice does not exist.".into()));
        }
        InvoiceRec::read(&*self.graph, id)?
            .ok_or_else(|| SesError::NotFound("That invoice does not exist.".into()))
    }

    pub(super) fn payments_of(&self, invoice: NodeRef) -> SesResult<Vec<(NodeRef, PaymentRec)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&invoice, Some(kinds::SETTLES))? {
            let Some(node) = edge.role("payment") else {
                continue;
            };
            if let Some(rec) = PaymentRec::read(&*self.graph, node)? {
                out.push((node, rec));
            }
        }
        out.sort_by(|a, b| (&a.1.date, a.1.created_at, a.0).cmp(&(&b.1.date, b.1.created_at, b.0)));
        Ok(out)
    }

    pub(super) fn lines_of(&self, invoice: NodeRef) -> SesResult<Vec<(NodeRef, LineRec)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&invoice, Some(kinds::LINE))? {
            let Some(node) = edge.role("line") else {
                continue;
            };
            if let Some(rec) = LineRec::read(&*self.graph, node)? {
                out.push((node, rec));
            }
        }
        out.sort_by(|a, b| {
            (&a.1.date, &a.1.person_name, a.0).cmp(&(&b.1.date, &b.1.person_name, b.0))
        });
        Ok(out)
    }

    pub(super) fn status_of(rec: &InvoiceRec, paid_cents: i64) -> InvoiceStatus {
        match rec.status {
            Stored::Draft => InvoiceStatus::Draft,
            Stored::Void => InvoiceStatus::Void,
            Stored::Issued if paid_cents >= rec.total_cents => InvoiceStatus::Paid,
            Stored::Issued if paid_cents > 0 => InvoiceStatus::Partial,
            Stored::Issued => InvoiceStatus::Issued,
        }
    }

    pub(super) fn summarize(
        &self,
        id: NodeRef,
        rec: &InvoiceRec,
        paid_cents: i64,
    ) -> InvoiceSummary {
        let status = Self::status_of(rec, paid_cents);
        let balance = if matches!(status, InvoiceStatus::Void | InvoiceStatus::Draft) {
            0
        } else {
            (rec.total_cents - paid_cents).max(0)
        };
        let overdue = matches!(status, InvoiceStatus::Issued | InvoiceStatus::Partial)
            && balance > 0
            && rec
                .due_date
                .as_deref()
                .map(|d| d < fmt_date(today()).as_str())
                .unwrap_or(false);
        InvoiceSummary {
            id,
            number: rec.number.clone(),
            project: rec.project,
            project_code: rec.project_code.clone(),
            project_name: rec.project_name.clone(),
            client_name: rec.client_name.clone(),
            status,
            issue_date: rec.issue_date.clone(),
            due_date: rec.due_date.clone(),
            total: from_cents(rec.total_cents),
            paid: from_cents(if status == InvoiceStatus::Void {
                0
            } else {
                paid_cents
            }),
            balance: from_cents(balance),
            overdue,
            created_at: rec.created_at,
        }
    }
}

pub(super) fn fmt_balance(cents: i64) -> String {
    ses_ports::fmt::fmt_money(rust_decimal::Decimal::new(cents, 2))
}
