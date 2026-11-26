use ses_ports::{Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces};
use time::Duration;

use super::money::to_cents;
use super::service::{
    InvoiceService, PaymentRec, Stored, fmt_balance, fmt_date, parse_date, today,
};
use crate::dto::*;
use crate::kinds;

impl InvoiceService {
    pub fn record_payment(
        &self,
        p: &Principal,
        id: NodeRef,
        new: NewPayment,
    ) -> SesResult<InvoiceDetail> {
        Self::require_view(p)?;
        let cents = to_cents(new.amount, "The payment")?;
        if cents <= 0 {
            return Err(SesError::Invalid(
                "The payment must be more than zero.".into(),
            ));
        }
        let date = parse_date(&new.date, "The payment date")?;
        if date > today().saturating_add(Duration::days(1)) {
            return Err(SesError::Invalid(
                "The payment date cannot be in the future.".into(),
            ));
        }
        if !PAYMENT_METHODS.iter().any(|(m, _)| *m == new.method) {
            return Err(SesError::Invalid("Choose how the payment was made.".into()));
        }
        let reference = new.reference.trim().to_string();
        if reference.chars().count() > 100 {
            return Err(SesError::Invalid(
                "Keep the reference under 100 characters.".into(),
            ));
        }

        let _lock = self.graph.command();
        let rec = self.load_invoice(id)?;
        match rec.status {
            Stored::Draft => {
                return Err(SesError::Conflict(
                    "Issue the invoice before recording payments.".into(),
                ));
            }
            Stored::Void => return Err(SesError::Conflict("That invoice is void.".into())),
            Stored::Issued => {}
        }
        let paid: i64 = self
            .payments_of(id)?
            .iter()
            .map(|(_, pay)| pay.amount_cents)
            .sum();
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
    pub fn reverse_payment(
        &self,
        p: &Principal,
        id: NodeRef,
        payment: NodeRef,
    ) -> SesResult<InvoiceDetail> {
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
        self.graph
            .apply(vec![Op::Unlink(edge.id), Op::Delete { node: payment }])?;
        self.get_invoice(p, id)
    }
}
