//! Server side of the drafting suite.

mod building;
mod design;
mod drawn;
mod learn;
mod propose;
mod routes;
mod scan;
mod service;
mod store;
mod undo;

pub use legacy::converters;
mod legacy;

pub use routes::router;
pub use service::DraftService;

/// Drafting's documents (ADR 0120): an assembly, a project's building tree, a
/// design, a scanned set, and the office drafting library.
pub fn register_documents(docs: &ses_ports::Documents) {
    service::register_documents(docs);
    building::register_documents(docs);
    design::register_documents(docs);
    docs.register_node(ses_ports::spaces::SCAN, |n| crate::keys::scan(n));
}

#[cfg(test)]
mod tests;
