//! What a workflow may wait for from billing, and ask of it (ADR 0133).
//!
//! Everyone on a project reads these lines, also people who never see
//! billing: how many invoices, never an amount, a rate or a number.

use ses_ports::{
    NodeRef, Principal, Proof, RequestDecl, RequestTarget, SesError, SesResult, SignalDecl,
    SignalSource, SignalState,
};

use super::service::{InvoiceRec, InvoiceService, Stored};
use super::store::Persist;
use crate::dto::NewInvoice;
use crate::kinds;

const ISSUED: &str = "invoice.issued";
const PAID: &str = "invoice.paid";
const DRAFT: &str = "invoice.draft";

impl SignalSource for InvoiceService {
    fn signals(&self) -> Vec<SignalDecl> {
        vec![
            SignalDecl::new(ISSUED, "Billing", "an invoice is issued"),
            SignalDecl::new(PAID, "Billing", "every issued invoice is paid"),
        ]
    }

    fn read(&self, project: NodeRef, signal: &str, _: &str) -> SesResult<SignalState> {
        if ![ISSUED, PAID].contains(&signal) {
            return Err(SesError::Invalid(format!("Billing does not answer \"{signal}\"")));
        }
        let mut issued = 0;
        let mut proof = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::BILLS))? {
            let Some(id) = edge.role("invoice") else { continue };
            let Some(rec) = InvoiceRec::read(&*self.graph, id)? else { continue };
            if rec.status != Stored::Issued {
                continue;
            }
            issued += 1;
            let paid: i64 = self.payments_of(id)?.iter().map(|(_, p)| p.amount_cents).sum();
            if signal == ISSUED || paid >= rec.total_cents {
                proof.push(Proof { node: id, version: self.graph.version(&id)?, title: "An invoice".into() });
            }
        }
        Ok(SignalState {
            met: issued > 0 && proof.len() == issued,
            says: match (issued, signal) {
                (0, _) => "none issued yet".into(),
                (n, ISSUED) => format!("{n} issued"),
                (n, _) => format!("{} of {n} paid", proof.len()),
            },
            proof,
        })
    }
}

impl RequestTarget for InvoiceService {
    fn requests(&self) -> Vec<RequestDecl> {
        vec![RequestDecl::new(DRAFT, "Billing", "prepare a draft invoice")]
    }

    /// A draft bills nobody: someone in billing still reads, changes and
    /// issues it, or throws it away.
    fn ask(&self, p: &Principal, project: NodeRef, request: &str) -> SesResult<String> {
        if request != DRAFT {
            return Err(SesError::Invalid(format!("Billing cannot do \"{request}\"")));
        }
        self.create_draft(p, NewInvoice { project, through: None, notes: String::new() })?;
        Ok("Draft invoice prepared for billing to check".into())
    }
}
