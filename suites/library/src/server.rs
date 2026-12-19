//! Server side of the library: rules, records, and routes.

mod routes;
mod service;
mod store;

pub use routes::router;
pub use service::LibraryService;

/// A filing and a stored document are each a document of their own (ADR 0120).
pub fn register_documents(docs: &ses_ports::Documents) {
    docs.register_node(ses_ports::spaces::LIBRARY_FILING, |n| crate::keys::filing(n));
    docs.register_node(ses_ports::spaces::LIBRARY_DOC, |n| crate::keys::doc(n));
}

#[cfg(test)]
mod tests;
