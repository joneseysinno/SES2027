mod invoices;
mod money;
mod payments;
mod pdf;
mod rates;
mod routes;
mod service;
mod signals;
mod store;
mod legacy;
mod view;

pub use legacy::converters;

pub use pdf::Company;
pub use routes::router;
pub use service::InvoiceService;

/// The office rate schedule is one document (ADR 0120).
pub fn register_documents(docs: &ses_ports::Documents) {
    docs.register_node(ses_ports::spaces::RATE_SCHEDULE, |_| crate::keys::rate_schedule());
}

#[cfg(test)]
mod tests;
