//! Desktop screens for the invoice suite. The list and the invoice page are
//! written once and ask `ses_ui::use_project_scope` whether they are shown
//! inside a project.

mod frame;
mod invoice;
mod invoices;
mod issue_form;
mod payment_form;
mod project_rate;
mod rates;
mod tree;

pub use frame::BillingFrame;
pub use invoice::{InvoicePage, ProjectInvoicePage};
pub use invoices::{InvoicesPage, ProjectInvoicesPage};
pub use project_rate::ProjectRatePage;
pub use rates::RatesPage;
pub use tree::BillingTree;

use dioxus::prelude::{Element, ReadSignal};
use ses_ui::{Status, Tone, scoped_path, status_badge as paint};
use suite_invoice::dto::InvoiceStatus;

/// Downloaded invoices land in `Documents/<this>`.
pub(crate) const DOWNLOAD_FOLDER: &str = "SES Invoices";

/// Local wrapper so this crate can implement [`Status`] for [`InvoiceStatus`]
/// without the enum depending on Dioxus.
#[derive(Clone, Copy)]
struct Shown(InvoiceStatus);

impl Status for Shown {
    fn label(self) -> &'static str {
        self.0.label()
    }
    fn tone(self) -> Tone {
        match self.0 {
            InvoiceStatus::Draft => Tone::Neutral,
            InvoiceStatus::Issued => Tone::Info,
            InvoiceStatus::Partial => Tone::Warn,
            InvoiceStatus::Paid => Tone::Ok,
            InvoiceStatus::Void => Tone::Bad,
        }
    }
}

pub(crate) fn status_badge(status: InvoiceStatus) -> Element {
    paint(Shown(status))
}

/// Where an invoice opens: under the project when there is one.
pub(crate) fn invoice_path(scope: Option<ReadSignal<String>>, invoice: &str) -> String {
    scoped_path(
        scope,
        &format!("billing/invoices/{invoice}"),
        &format!("/invoices/{invoice}"),
    )
}

/// The invoice list: the project's billing page, or the global list.
pub(crate) fn invoices_path(scope: Option<ReadSignal<String>>) -> String {
    scoped_path(scope, "billing", "/invoices")
}
