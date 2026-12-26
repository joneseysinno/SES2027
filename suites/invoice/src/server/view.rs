//! A project's invoices, told beside the pages of the project (ADR 0228):
//! what each one is, and the project it bills.

use ses_ports::describe::{GraphPart, GraphSource, LinkDecl, NodeInfo, Tone};
use ses_ports::fmt::fmt_money;
use ses_ports::{NodeRef, Principal, SesResult};

use super::InvoiceService;
use crate::dto::InvoiceStatus;
use crate::kinds;

const SUITE: &str = "billing";

impl GraphSource for InvoiceService {
    fn suite(&self) -> &'static str {
        SUITE
    }

    fn link_kinds(&self) -> Vec<LinkDecl> {
        vec![LinkDecl::new(kinds::BILLS, SUITE, "Bills", "invoice", "project")]
    }

    /// Refused to anyone who may not see invoices.
    fn part(&self, p: &Principal, project: NodeRef) -> SesResult<GraphPart> {
        let mut part = GraphPart::default();
        for i in self.list_invoices(p, Some(project))? {
            let (word, tone) = if i.overdue {
                ("Overdue", Tone::Bad)
            } else {
                let tone = match i.status {
                    InvoiceStatus::Paid => Tone::Good,
                    InvoiceStatus::Issued | InvoiceStatus::Partial => Tone::Busy,
                    InvoiceStatus::Draft | InvoiceStatus::Void => Tone::Neutral,
                };
                (i.status.label(), tone)
            };
            let title = match &i.number {
                Some(n) => format!("Invoice {n}"),
                None => "Draft invoice".into(),
            };
            let mut info = NodeInfo { subtitle: i.client_name.clone(), ..NodeInfo::new(title, SUITE) }
                .badge(word, tone)
                .fact("Total", fmt_money(i.total))
                .fact("Paid", fmt_money(i.paid))
                .fact("Balance", fmt_money(i.balance))
                .opens_at(format!("/projects/{project}/billing/invoices/{}", i.id));
            for (label, date) in [("Issued", i.issue_date), ("Due", i.due_date)] {
                if let Some(date) = date {
                    info = info.fact(label, date);
                }
            }
            part.nodes.insert(i.id, info);
        }
        part.links = self.graph.edges_at(&project, Some(kinds::BILLS))?;
        Ok(part)
    }
}
