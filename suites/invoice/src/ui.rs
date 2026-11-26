//! Desktop screens for the invoice suite. The list and the invoice page are
//! written once and ask `ses_ui::use_project_scope` whether they are shown
//! inside a project.

mod invoice;
mod invoices;
mod issue_form;
mod payment_form;
mod project_rate;
mod rates;
mod tree;

pub use invoice::{InvoicePage, ProjectInvoicePage};
pub use invoices::{InvoicesPage, ProjectInvoicesPage};
pub use project_rate::ProjectRatePage;
pub use rates::RatesPage;
pub use tree::BillingTree;

use dioxus::prelude::ReadSignal;
use ses_ui::{scoped_path, Status, Tone};

use crate::dto::InvoiceStatus;

pub(crate) const BASE: &str = "/api/invoice";

/// Downloaded invoices land in `Documents/<this>`.
pub(crate) const DOWNLOAD_FOLDER: &str = "SES Invoices";

impl Status for InvoiceStatus {
    fn label(self) -> &'static str {
        InvoiceStatus::label(self)
    }
    fn tone(self) -> Tone {
        match self {
            InvoiceStatus::Draft => Tone::Neutral,
            InvoiceStatus::Issued => Tone::Info,
            InvoiceStatus::Partial => Tone::Warn,
            InvoiceStatus::Paid => Tone::Ok,
            InvoiceStatus::Void => Tone::Bad,
        }
    }
}

/// Where an invoice opens: under the project when there is one.
pub(crate) fn invoice_path(scope: Option<ReadSignal<String>>, invoice: &str) -> String {
    scoped_path(scope, &format!("billing/invoices/{invoice}"), &format!("/invoices/{invoice}"))
}

/// The invoice list: the project's billing page, or the global list.
pub(crate) fn invoices_path(scope: Option<ReadSignal<String>>) -> String {
    scoped_path(scope, "billing", "/invoices")
}
