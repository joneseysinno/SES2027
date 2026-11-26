use std::collections::HashMap;
use std::sync::Arc;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use ses_ports::{
    now_ms, spaces, ActivityLog, BillableTime, Draw, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, PersonDirectory,
    Principal, ProjectLookup, SesError, SesResult,
};
use time::macros::format_description;
use time::{Date, Duration, OffsetDateTime};

use super::money::{from_cents, line_cents, to_cents};
use super::pdf::{self, Company};
use crate::dto::*;
use crate::kinds;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Stored {
    Draft,
    Issued,
    Void,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RateRec {
    project: NodeRef,
    cents: i64,
    set_by: NodeRef,
    created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InvoiceRec {
    project: NodeRef,
    project_code: String,
    project_name: String,
    client_name: String,
    client_email: String,
    status: Stored,
    number: Option<String>,
    issue_date: Option<String>,
    due_date: Option<String>,
    terms_days: u32,
    notes: String,
    rate_cents: i64,
    total_cents: i64,
    created_by: NodeRef,
    created_at: i64,
    void_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LineRec {
    entry: NodeRef,
    date: String,
    person_name: String,
    description: String,
    minutes: u32,
    rate_cents: i64,
    amount_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PaymentRec {
    amount_cents: i64,
    date: String,
    method: String,
    reference: String,
    recorded_by: NodeRef,
    created_at: i64,
}

const DATE_FORMAT: &[time::format_description::BorrowedFormatItem<'static>] = format_description!("[year]-[month]-[day]");

fn today() -> Date {
    OffsetDateTime::now_utc().date()
}

fn fmt_date(d: Date) -> String {
    d.format(DATE_FORMAT).unwrap_or_default()
}

fn parse_date(text: &str, what: &str) -> SesResult<Date> {
    Date::parse(text.trim(), DATE_FORMAT).map_err(|_| SesError::Invalid(format!("{what} must be a date like 2027-03-31.")))
}

pub struct InvoiceService {
    graph: Arc<dyn Graph>,
    time: Arc<dyn BillableTime>,
    projects: Arc<dyn ProjectLookup>,
    people: Arc<dyn PersonDirectory>,
    activity: Arc<dyn ActivityLog>,
    company: Company,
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
        Self { graph, time, projects, people, activity, company }
    }

    // ---- permissions ---------------------------------------------------

    fn require_manage(p: &Principal) -> SesResult<()> {
        if p.can_manage_billing() {
            Ok(())
        } else {
            Err(SesError::Forbidden("Only billing staff can do that.".into()))
        }
    }

    fn require_view(p: &Principal) -> SesResult<()> {
        if p.can_view_billing() {
            Ok(())
        } else {
            Err(SesError::Forbidden("Invoices are only visible to billing and accounting staff.".into()))
        }
    }

    // ---- rates ---------------------------------------------------------

    fn latest_rate(&self, project: NodeRef) -> SesResult<Option<(NodeRef, RateRec)>> {
        let mut best: Option<(NodeRef, RateRec)> = None;
        for edge in self.graph.edges_at(&project, Some(kinds::RATE))? {
            let Some(node) = edge.role("rate") else { continue };
            if let Some(rec) = self.graph.get_json::<RateRec>(&node)? {
                if best.as_ref().map(|(n, b)| (rec.created_at, node) > (b.created_at, *n)).unwrap_or(true) {
                    best = Some((node, rec));
                }
            }
        }
        Ok(best)
    }

    fn rate_dto(rec: &RateRec) -> RateDto {
        RateDto {
            project: rec.project,
            hourly_rate: from_cents(rec.cents),
            set_at: rec.created_at,
            set_by: rec.set_by,
        }
    }

    pub fn get_rate(&self, p: &Principal, project: NodeRef) -> SesResult<Option<RateDto>> {
        Self::require_view(p)?;
        Ok(self.latest_rate(project)?.map(|(_, r)| Self::rate_dto(&r)))
    }

    /// The current rate for every project that has one.
    pub fn list_rates(&self, p: &Principal) -> SesResult<Vec<RateDto>> {
        Self::require_view(p)?;
        let mut latest: HashMap<NodeRef, (NodeRef, RateRec)> = HashMap::new();
        for (node, rec) in self.graph.list_json::<RateRec>(spaces::RATE)? {
            let newer = latest
                .get(&rec.project)
                .map(|(n, cur)| (rec.created_at, node) > (cur.created_at, *n))
                .unwrap_or(true);
            if newer {
                latest.insert(rec.project, (node, rec));
            }
        }
        let mut out: Vec<RateDto> = latest.values().map(|(_, r)| Self::rate_dto(r)).collect();
        out.sort_by_key(|r| r.project);
        Ok(out)
    }

    pub fn set_rate(&self, p: &Principal, project: NodeRef, body: SetRate) -> SesResult<RateDto> {
        Self::require_manage(p)?;
        let cents = to_cents(body.hourly_rate, "The rate")?;
        if cents <= 0 {
            return Err(SesError::Invalid("The rate must be more than zero.".into()));
        }
        if cents > 1_000_000 {
            return Err(SesError::Invalid("That hourly rate is too high to be right.".into()));
        }
        self.projects.project_info(project)?;
        let node = self.graph.alloc_node(spaces::RATE)?;
        let rec = RateRec { project, cents, set_by: p.person, created_at: now_ms() };
        self.graph.apply(vec![
            Op::put_json(node, &rec)?,
            Op::Link(NewEdge::new(
                kinds::RATE,
                vec![Endpoint::new("rate", node), Endpoint::new("project", project)],
            )),
        ])?;
        Ok(Self::rate_dto(&rec))
    }

    // ---- reading -------------------------------------------------------

    fn load_invoice(&self, id: NodeRef) -> SesResult<InvoiceRec> {
        if id.space != spaces::INVOICE.id {
            return Err(SesError::NotFound("That invoice does not exist.".into()));
        }
        self.graph
            .get_json(&id)?
            .ok_or_else(|| SesError::NotFound("That invoice does not exist.".into()))
    }

    fn payments_of(&self, invoice: NodeRef) -> SesResult<Vec<(NodeRef, PaymentRec)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&invoice, Some(kinds::SETTLES))? {
            let Some(node) = edge.role("payment") else { continue };
            if let Some(rec) = self.graph.get_json::<PaymentRec>(&node)? {
                out.push((node, rec));
            }
        }
        out.sort_by(|a, b| (&a.1.date, a.1.created_at, a.0).cmp(&(&b.1.date, b.1.created_at, b.0)));
        Ok(out)
    }

    fn lines_of(&self, invoice: NodeRef) -> SesResult<Vec<(NodeRef, LineRec)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&invoice, Some(kinds::LINE))? {
            let Some(node) = edge.role("line") else { continue };
            if let Some(rec) = self.graph.get_json::<LineRec>(&node)? {
                out.push((node, rec));
            }
        }
        out.sort_by(|a, b| (&a.1.date, &a.1.person_name, a.0).cmp(&(&b.1.date, &b.1.person_name, b.0)));
        Ok(out)
    }

    fn status_of(rec: &InvoiceRec, paid_cents: i64) -> InvoiceStatus {
        match rec.status {
            Stored::Draft => InvoiceStatus::Draft,
            Stored::Void => InvoiceStatus::Void,
            Stored::Issued if paid_cents >= rec.total_cents => InvoiceStatus::Paid,
            Stored::Issued if paid_cents > 0 => InvoiceStatus::Partial,
            Stored::Issued => InvoiceStatus::Issued,
        }
    }

    fn summarize(&self, id: NodeRef, rec: &InvoiceRec, paid_cents: i64) -> InvoiceSummary {
        let status = Self::status_of(rec, paid_cents);
        let balance = if matches!(status, InvoiceStatus::Void | InvoiceStatus::Draft) {
            0
        } else {
            (rec.total_cents - paid_cents).max(0)
        };
        let overdue = matches!(status, InvoiceStatus::Issued | InvoiceStatus::Partial)
            && balance > 0
            && rec.due_date.as_deref().map(|d| d < fmt_date(today()).as_str()).unwrap_or(false);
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
            paid: from_cents(if status == InvoiceStatus::Void { 0 } else { paid_cents }),
            balance: from_cents(balance),
            overdue,
            created_at: rec.created_at,
        }
    }

    pub fn list_invoices(&self, p: &Principal, project: Option<NodeRef>) -> SesResult<Vec<InvoiceSummary>> {
        Self::require_view(p)?;
        let invoices: Vec<(NodeRef, InvoiceRec)> = match project {
            None => self.graph.list_json::<InvoiceRec>(spaces::INVOICE)?,
            Some(project) => {
                let mut out = Vec::new();
                for edge in self.graph.edges_at(&project, Some(kinds::BILLS))? {
                    if let Some(id) = edge.role("invoice") {
                        if let Some(rec) = self.graph.get_json::<InvoiceRec>(&id)? {
                            out.push((id, rec));
                        }
                    }
                }
                out
            }
        };
        let mut out = Vec::new();
        for (id, rec) in invoices {
            let paid: i64 = self.payments_of(id)?.iter().map(|(_, pay)| pay.amount_cents).sum();
            out.push(self.summarize(id, &rec, paid));
        }
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        Ok(out)
    }

    pub fn get_invoice(&self, p: &Principal, id: NodeRef) -> SesResult<InvoiceDetail> {
        Self::require_view(p)?;
        let rec = self.load_invoice(id)?;
        let payments = self.payments_of(id)?;
        let paid: i64 = payments.iter().map(|(_, pay)| pay.amount_cents).sum();
        Ok(InvoiceDetail {
            summary: self.summarize(id, &rec, paid),
            client_email: rec.client_email.clone(),
            notes: rec.notes.clone(),
            terms_days: rec.terms_days,
            void_reason: rec.void_reason.clone(),
            lines: self
                .lines_of(id)?
                .into_iter()
                .map(|(node, l)| LineDto {
                    id: node,
                    entry: l.entry,
                    date: l.date,
                    person_name: l.person_name,
                    description: l.description,
                    minutes: l.minutes,
                    rate: from_cents(l.rate_cents),
                    amount: from_cents(l.amount_cents),
                })
                .collect(),
            payments: payments
                .into_iter()
                .map(|(node, pay)| PaymentDto {
                    id: node,
                    amount: from_cents(pay.amount_cents),
                    date: pay.date,
                    method: pay.method,
                    reference: pay.reference,
                    recorded_by: pay.recorded_by,
                    created_at: pay.created_at,
                })
                .collect(),
            can_manage: p.can_manage_billing(),
            can_pay: p.can_view_billing(),
        })
    }

    pub fn pdf(&self, p: &Principal, id: NodeRef) -> SesResult<(String, Vec<u8>)> {
        let detail = self.get_invoice(p, id)?;
        let name = match &detail.summary.number {
            Some(n) => format!("{n}.pdf"),
            None => format!("draft-{}.pdf", detail.summary.project_code),
        };
        let bytes = pdf::render(&detail, &self.company).map_err(SesError::Internal)?;
        Ok((name, bytes))
    }

    // ---- drafting ------------------------------------------------------

    /// Draw every approved, billable, unbilled entry (optionally up to a date)
    /// into a new draft invoice at the project's current rate.
    pub fn create_draft(&self, p: &Principal, new: NewInvoice) -> SesResult<InvoiceDetail> {
        Self::require_manage(p)?;
        let _lock = self.graph.command();

        let info = self.projects.project_info(new.project)?;
        let (_, rate) = self.latest_rate(new.project)?.ok_or_else(|| {
            SesError::Conflict("Set an hourly rate for this project before invoicing it.".into())
        })?;
        let through = match new.through.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            Some(t) => Some(fmt_date(parse_date(t, "The cut-off date")?)),
            None => None,
        };
        let notes = new.notes.trim().to_string();
        if notes.chars().count() > 1000 {
            return Err(SesError::Invalid("Keep the invoice notes under 1000 characters.".into()));
        }

        let billable: Vec<_> = self
            .time
            .approved_unbilled(new.project)?
            .into_iter()
            .filter(|l| through.as_deref().map(|t| l.date.as_str() <= t).unwrap_or(true))
            .collect();
        if billable.is_empty() {
            return Err(SesError::Conflict(
                "There is no approved, billable time left to invoice for this project.".into(),
            ));
        }

        let invoice = self.graph.alloc_node(spaces::INVOICE)?;
        let mut line_nodes = Vec::with_capacity(billable.len());
        let mut line_recs = Vec::with_capacity(billable.len());
        for entry in &billable {
            line_nodes.push(self.graph.alloc_node(spaces::INVOICE_LINE)?);
            let note = entry.note.trim();
            line_recs.push(LineRec {
                entry: entry.entry,
                date: entry.date.clone(),
                person_name: self.people.display_name(&entry.person).unwrap_or_else(|| "Staff".into()),
                description: if note.is_empty() { "Professional services".into() } else { note.to_string() },
                minutes: entry.minutes,
                rate_cents: rate.cents,
                amount_cents: line_cents(entry.minutes, rate.cents),
            });
        }
        let total_cents: i64 = line_recs.iter().map(|l| l.amount_cents).sum();

        let rec = InvoiceRec {
            project: new.project,
            project_code: info.code,
            project_name: info.name,
            client_name: info.client_name,
            client_email: info.client_email,
            status: Stored::Draft,
            number: None,
            issue_date: None,
            due_date: None,
            terms_days: DEFAULT_TERMS_DAYS,
            notes,
            rate_cents: rate.cents,
            total_cents,
            created_by: p.person,
            created_at: now_ms(),
            void_reason: None,
        };

        let mut ops = vec![
            Op::put_json(invoice, &rec)?,
            Op::Link(NewEdge::new(
                kinds::BILLS,
                vec![Endpoint::new("invoice", invoice), Endpoint::new("project", new.project)],
            )),
        ];
        for (line, line_rec) in line_nodes.iter().zip(&line_recs) {
            ops.push(Op::put_json(*line, line_rec)?);
            ops.push(Op::Link(NewEdge::new(
                kinds::LINE,
                vec![Endpoint::new("invoice", invoice), Endpoint::new("line", *line)],
            )));
            ops.push(Op::Link(NewEdge::new(
                kinds::DRAWS,
                vec![Endpoint::new("line", *line), Endpoint::new("entry", line_rec.entry)],
            )));
        }

        // Lock the hours first. If this fails nothing has changed anywhere.
        let draws: Vec<Draw> = line_recs
            .iter()
            .zip(&line_nodes)
            .map(|(rec, line)| Draw { entry: rec.entry, line: *line })
            .collect();
        self.time.mark_drawn(&draws)?;

        // If writing the invoice fails, give the hours back.
        if let Err(e) = self.graph.apply(ops) {
            let entries: Vec<NodeRef> = draws.iter().map(|d| d.entry).collect();
            if let Err(release_error) = self.time.release(&entries) {
                tracing::error!("could not release hours after a failed invoice write: {release_error}");
            }
            return Err(e.into());
        }
        self.get_invoice(p, invoice)
    }

    /// Throw away a draft and return its hours to the unbilled pool.
    pub fn discard_draft(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        Self::require_manage(p)?;
        let _lock = self.graph.command();
        let rec = self.load_invoice(id)?;
        if rec.status != Stored::Draft {
            return Err(SesError::Conflict("Only a draft can be discarded. Void an issued invoice instead.".into()));
        }
        let lines = self.lines_of(id)?;
        let mut ops = Vec::new();
        for edge in self.graph.edges_at(&id, None)? {
            ops.push(Op::Unlink(edge.id));
        }
        for (line, _) in &lines {
            for edge in self.graph.edges_at(line, Some(kinds::DRAWS))? {
                ops.push(Op::Unlink(edge.id));
            }
            ops.push(Op::Delete { node: *line });
        }
        ops.push(Op::Delete { node: id });
        // Remove the draft first: a failure here leaves hours locked, never billed twice.
        self.graph.apply(ops)?;
        let entries: Vec<NodeRef> = lines.iter().map(|(_, l)| l.entry).collect();
        self.time.release(&entries)?;
        Ok(())
    }

    // ---- life cycle ----------------------------------------------------

    pub fn issue(&self, p: &Principal, id: NodeRef, body: IssueInvoice) -> SesResult<InvoiceDetail> {
        Self::require_manage(p)?;
        let _lock = self.graph.command();
        let mut rec = self.load_invoice(id)?;
        if rec.status != Stored::Draft {
            return Err(SesError::Conflict("That invoice has already been issued.".into()));
        }
        let issue = match body.issue_date.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
            Some(d) => parse_date(d, "The issue date")?,
            None => today(),
        };
        let terms = body.terms_days.unwrap_or(rec.terms_days);
        if terms > 365 {
            return Err(SesError::Invalid("Payment terms can be at most 365 days.".into()));
        }
        let due = issue
            .checked_add(Duration::days(terms as i64))
            .ok_or_else(|| SesError::Invalid("That due date is out of range.".into()))?;

        let year = issue.year();
        let prefix = format!("INV-{year}-");
        let last = self
            .graph
            .list_json::<InvoiceRec>(spaces::INVOICE)?
            .iter()
            .filter_map(|(_, r)| r.number.as_deref()?.strip_prefix(&prefix)?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        let number = format!("{prefix}{:04}", last + 1);

        rec.status = Stored::Issued;
        rec.number = Some(number.clone());
        rec.issue_date = Some(fmt_date(issue));
        rec.due_date = Some(fmt_date(due));
        rec.terms_days = terms;
        self.graph.apply(vec![Op::put_json(id, &rec)?])?;
        if let Err(e) = self.activity.record(rec.project, p.person, &format!("issued invoice {number}")) {
            tracing::warn!("could not record invoice activity: {e}");
        }
        self.get_invoice(p, id)
    }

    /// Cancel an issued invoice that has no payments. Its number is kept, and
    /// its hours go back to the unbilled pool so they can be invoiced again.
    pub fn void(&self, p: &Principal, id: NodeRef, body: VoidInvoice) -> SesResult<InvoiceDetail> {
        Self::require_manage(p)?;
        let reason = body.reason.trim().to_string();
        if reason.is_empty() || reason.chars().count() > 300 {
            return Err(SesError::Invalid("Give a reason of up to 300 characters.".into()));
        }
        let _lock = self.graph.command();
        let mut rec = self.load_invoice(id)?;
        match rec.status {
            Stored::Draft => {
                return Err(SesError::Conflict("A draft is discarded, not voided.".into()));
            }
            Stored::Void => return Err(SesError::Conflict("That invoice is already void.".into())),
            Stored::Issued => {}
        }
        if !self.payments_of(id)?.is_empty() {
            return Err(SesError::Conflict(
                "Payments are recorded against this invoice. Reverse them first.".into(),
            ));
        }
        rec.status = Stored::Void;
        rec.void_reason = Some(reason);
        // Mark void first: a failure after this leaves hours locked, never billed twice.
        self.graph.apply(vec![Op::put_json(id, &rec)?])?;
        let entries: Vec<NodeRef> = self.lines_of(id)?.iter().map(|(_, l)| l.entry).collect();
        self.time.release(&entries)?;
        if let Some(number) = &rec.number {
            if let Err(e) = self.activity.record(rec.project, p.person, &format!("voided invoice {number}")) {
                tracing::warn!("could not record invoice activity: {e}");
            }
        }
        self.get_invoice(p, id)
    }

    // ---- payments ------------------------------------------------------

    pub fn record_payment(&self, p: &Principal, id: NodeRef, new: NewPayment) -> SesResult<InvoiceDetail> {
        Self::require_view(p)?;
        let cents = to_cents(new.amount, "The payment")?;
        if cents <= 0 {
            return Err(SesError::Invalid("The payment must be more than zero.".into()));
        }
        let date = parse_date(&new.date, "The payment date")?;
        if date > today().saturating_add(Duration::days(1)) {
            return Err(SesError::Invalid("The payment date cannot be in the future.".into()));
        }
        if !PAYMENT_METHODS.iter().any(|(m, _)| *m == new.method) {
            return Err(SesError::Invalid("Choose how the payment was made.".into()));
        }
        let reference = new.reference.trim().to_string();
        if reference.chars().count() > 100 {
            return Err(SesError::Invalid("Keep the reference under 100 characters.".into()));
        }

        let _lock = self.graph.command();
        let rec = self.load_invoice(id)?;
        match rec.status {
            Stored::Draft => return Err(SesError::Conflict("Issue the invoice before recording payments.".into())),
            Stored::Void => return Err(SesError::Conflict("That invoice is void.".into())),
            Stored::Issued => {}
        }
        let paid: i64 = self.payments_of(id)?.iter().map(|(_, pay)| pay.amount_cents).sum();
        let balance = rec.total_cents - paid;
        if cents > balance {
            return Err(SesError::Conflict(format!(
                "That is more than the balance due, {}.",
                fmt_balance(balance)
            )));
        }

        let node = self.graph.alloc_node(spaces::PAYMENT)?;
        let pay = PaymentRec {
            amount_cents: cents,
            date: fmt_date(date),
            method: new.method,
            reference,
            recorded_by: p.person,
            created_at: now_ms(),
        };
        self.graph.apply(vec![
            Op::put_json(node, &pay)?,
            Op::Link(NewEdge::new(
                kinds::SETTLES,
                vec![Endpoint::new("payment", node), Endpoint::new("invoice", id)],
            )),
        ])?;
        self.get_invoice(p, id)
    }

    /// Remove a mistaken payment. Billing staff only.
    pub fn reverse_payment(&self, p: &Principal, id: NodeRef, payment: NodeRef) -> SesResult<InvoiceDetail> {
        Self::require_manage(p)?;
        let _lock = self.graph.command();
        let rec = self.load_invoice(id)?;
        if rec.status == Stored::Void {
            return Err(SesError::Conflict("That invoice is void.".into()));
        }
        let edge = self
            .graph
            .edges_at(&id, Some(kinds::SETTLES))?
            .into_iter()
            .find(|e| e.role("payment") == Some(payment))
            .ok_or_else(|| SesError::NotFound("That payment is not on this invoice.".into()))?;
        self.graph.apply(vec![Op::Unlink(edge.id), Op::Delete { node: payment }])?;
        self.get_invoice(p, id)
    }
}

fn fmt_balance(cents: i64) -> String {
    crate::dto::fmt_money(Decimal::new(cents, 2))
}
