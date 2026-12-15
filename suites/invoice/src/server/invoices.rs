use ses_ports::{
    Draw, Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};
use time::Duration;

use super::money::{from_cents, line_cents, to_cents};
use super::pdf;
use super::service::{InvoiceRec, InvoiceService, LineRec, Stored, fmt_date, parse_date, today};
use super::store::{Persist, link, refs};
use crate::dto::*;
use crate::kinds;

impl InvoiceService {
    pub fn list_invoices(
        &self,
        p: &Principal,
        project: Option<NodeRef>,
    ) -> SesResult<Vec<InvoiceSummary>> {
        Self::require_view(p)?;
        let invoices: Vec<(NodeRef, InvoiceRec)> = match project {
            None => InvoiceRec::list(&*self.graph)?,
            Some(project) => {
                let mut out = Vec::new();
                for edge in self.graph.edges_at(&project, Some(kinds::BILLS))? {
                    if let Some(id) = edge.role("invoice") {
                        if let Some(rec) = InvoiceRec::read(&*self.graph, id)? {
                            out.push((id, rec));
                        }
                    }
                }
                out
            }
        };
        let mut out = Vec::new();
        for (id, rec) in invoices {
            let paid: i64 = self
                .payments_of(id)?
                .iter()
                .map(|(_, pay)| pay.amount_cents)
                .sum();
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

    /// Draw every approved, billable, unbilled entry (optionally up to a date)
    /// into a new draft invoice. Each line is priced by its type of work:
    /// the project's rate for that type, else the office's, else the
    /// project's default rate.
    pub fn create_draft(&self, p: &Principal, new: NewInvoice) -> SesResult<InvoiceDetail> {
        Self::require_manage(p)?;
        let _lock = self.graph.command();

        let info = self.projects.project_info(new.project)?;
        let rates = self.rates_of(new.project)?;
        let through = match new
            .through
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            Some(t) => Some(fmt_date(parse_date(t, "The cut-off date")?)),
            None => None,
        };
        let notes = new.notes.trim().to_string();
        if notes.chars().count() > 1000 {
            return Err(SesError::Invalid(
                "Keep the invoice notes under 1000 characters.".into(),
            ));
        }

        let billable: Vec<_> = self
            .time
            .approved_unbilled(new.project)?
            .into_iter()
            .filter(|l| {
                through
                    .as_deref()
                    .map(|t| l.date.as_str() <= t)
                    .unwrap_or(true)
            })
            .collect();
        if billable.is_empty() {
            return Err(SesError::Conflict(
                "There is no approved, billable time left to invoice for this project.".into(),
            ));
        }
        // Price every line before writing anything, and name every type of
        // work that has no rate, so one fix covers them all.
        let mut priced = Vec::with_capacity(billable.len());
        let mut missing: Vec<String> = Vec::new();
        for entry in &billable {
            match resolve_rate(&rates, &entry.rate_class) {
                Some(r) => priced.push(to_cents(r, "The rate")?),
                None => {
                    let name = if entry.rate_class.trim().is_empty() {
                        "time with no type of work".to_string()
                    } else {
                        ses_ports::current_work_name(&entry.rate_class)
                    };
                    if !missing.contains(&name) {
                        missing.push(name);
                    }
                    priced.push(0);
                }
            }
        }
        if !missing.is_empty() {
            return Err(SesError::Conflict(format!(
                "Set a rate before invoicing: {}. Set it on the office rate schedule, on this project, or give the project a default rate.",
                missing.join(", ")
            )));
        }

        let invoice = self.graph.alloc_node(spaces::INVOICE)?;
        let mut line_nodes = Vec::with_capacity(billable.len());
        let mut line_recs = Vec::with_capacity(billable.len());
        for (entry, rate_cents) in billable.iter().zip(priced.iter().copied()) {
            line_nodes.push(self.graph.alloc_node(spaces::INVOICE_LINE)?);
            let note = entry.note.trim();
            let what = if !note.is_empty() {
                note.to_string()
            } else if !entry.item_label.trim().is_empty() {
                entry.item_label.trim().to_string()
            } else {
                "Professional services".to_string()
            };
            // Printed under the name the type of work goes by now.
            let class = ses_ports::current_work_name(&entry.rate_class);
            let class = class.as_str();
            line_recs.push(LineRec {
                entry: entry.entry,
                date: entry.date.clone(),
                person_name: self
                    .people
                    .display_name(&entry.person)
                    .unwrap_or_else(|| "Staff".into()),
                description: if class.is_empty() {
                    what
                } else {
                    format!("{class}: {what}")
                },
                minutes: entry.minutes,
                rate_cents,
                amount_cents: line_cents(entry.minutes, rate_cents),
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
            rate_cents: rates
                .default
                .map(|r| to_cents(r, "The rate"))
                .transpose()?
                .unwrap_or(0),
            total_cents,
            created_by: p.person,
            created_at: now_ms(),
            void_reason: None,
        };

        let mut ops = vec![
            rec.body_op(invoice)?,
            link(kinds::BILLS, "invoice", invoice, "project", new.project),
            link(refs::CREATED_BY, "invoice", invoice, "person", p.person),
        ];
        for (line, line_rec) in line_nodes.iter().zip(&line_recs) {
            ops.push(line_rec.body_op(*line)?);
            ops.push(Op::Link(NewEdge::new(
                kinds::LINE,
                vec![
                    Endpoint::new("invoice", invoice),
                    Endpoint::new("line", *line),
                ],
            )));
            ops.push(Op::Link(NewEdge::new(
                kinds::DRAWS,
                vec![
                    Endpoint::new("line", *line),
                    Endpoint::new("entry", line_rec.entry),
                ],
            )));
        }

        // Lock the hours first. If this fails nothing has changed anywhere.
        let draws: Vec<Draw> = line_recs
            .iter()
            .zip(&line_nodes)
            .map(|(rec, line)| Draw {
                entry: rec.entry,
                line: *line,
            })
            .collect();
        self.time.mark_drawn(&draws)?;

        // If writing the invoice fails, give the hours back.
        if let Err(e) = self.graph.apply(ops) {
            let entries: Vec<NodeRef> = draws.iter().map(|d| d.entry).collect();
            if let Err(release_error) = self.time.release(&entries) {
                tracing::error!(
                    "could not release hours after a failed invoice write: {release_error}"
                );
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
            return Err(SesError::Conflict(
                "Only a draft can be discarded. Void an issued invoice instead.".into(),
            ));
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

    pub fn issue(
        &self,
        p: &Principal,
        id: NodeRef,
        body: IssueInvoice,
    ) -> SesResult<InvoiceDetail> {
        Self::require_manage(p)?;
        let _lock = self.graph.command();
        let mut rec = self.load_invoice(id)?;
        if rec.status != Stored::Draft {
            return Err(SesError::Conflict(
                "That invoice has already been issued.".into(),
            ));
        }
        let issue = match body
            .issue_date
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty())
        {
            Some(d) => parse_date(d, "The issue date")?,
            None => today(),
        };
        let terms = body.terms_days.unwrap_or(rec.terms_days);
        if terms > 365 {
            return Err(SesError::Invalid(
                "Payment terms can be at most 365 days.".into(),
            ));
        }
        let due = issue
            .checked_add(Duration::days(terms as i64))
            .ok_or_else(|| SesError::Invalid("That due date is out of range.".into()))?;

        let year = issue.year();
        let prefix = format!("INV-{year}-");
        let last = self
            .graph
            .list(spaces::INVOICE)?
            .into_iter()
            .filter_map(|(id, bytes)| InvoiceRec::from_body(&*self.graph, id, &bytes).ok())
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|r| {
                r.number
                    .as_deref()?
                    .strip_prefix(&prefix)?
                    .parse::<u32>()
                    .ok()
            })
            .max()
            .unwrap_or(0);
        let number = format!("{prefix}{:04}", last + 1);

        rec.status = Stored::Issued;
        rec.number = Some(number.clone());
        rec.issue_date = Some(fmt_date(issue));
        rec.due_date = Some(fmt_date(due));
        rec.terms_days = terms;
        self.graph.apply(vec![rec.body_op(id)?])?;
        if let Err(e) =
            self.activity
                .record(rec.project, p.person, &format!("issued invoice {number}"))
        {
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
            return Err(SesError::Invalid(
                "Give a reason of up to 300 characters.".into(),
            ));
        }
        let _lock = self.graph.command();
        let mut rec = self.load_invoice(id)?;
        match rec.status {
            Stored::Draft => {
                return Err(SesError::Conflict(
                    "A draft is discarded, not voided.".into(),
                ));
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
        self.graph.apply(vec![rec.body_op(id)?])?;
        let entries: Vec<NodeRef> = self.lines_of(id)?.iter().map(|(_, l)| l.entry).collect();
        self.time.release(&entries)?;
        if let Some(number) = &rec.number {
            if let Err(e) =
                self.activity
                    .record(rec.project, p.person, &format!("voided invoice {number}"))
            {
                tracing::warn!("could not record invoice activity: {e}");
            }
        }
        self.get_invoice(p, id)
    }
}
