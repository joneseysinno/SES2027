//! Desktop screens for the invoice suite.

mod discard_button;
mod invoice;
mod invoices;
mod issue_form;
mod open;
mod payment_form;
mod project_rate;
mod rates;
mod void_form;

pub use invoice::{InvoicePage, ProjectInvoicePage};
pub use invoices::{InvoicesPage, ProjectInvoicesPage};
pub use project_rate::ProjectRatePage;
pub use rates::RatesPage;

use crate::dto::InvoiceStatus;

pub(crate) fn status_tone(status: InvoiceStatus) -> &'static str {
    match status {
        InvoiceStatus::Draft => "",
        InvoiceStatus::Issued => "info",
        InvoiceStatus::Partial => "warn",
        InvoiceStatus::Paid => "ok",
        InvoiceStatus::Void => "bad",
    }
}

pub(crate) const BASE: &str = "/api/invoice";
