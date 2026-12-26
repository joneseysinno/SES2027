//! Server side of the project suite.

mod access;
mod activity;
mod clients;
mod legacy;
mod ports;
mod projects;
mod routes;
mod service;
mod signals;
mod store;
mod tasks;
mod time;
mod timer;
mod view;
mod work;

pub use legacy::converters;
pub use routes::router;
pub use service::ProjectService;

/// What the project suite's nodes mean to open screens (ADR 0120): a
/// contact node is the contact document, at the contact's graph version.
pub fn register_documents(docs: &ses_ports::Documents) {
    docs.register_node(ses_ports::spaces::CLIENT, |n| crate::keys::contact(n));
}

#[cfg(test)]
mod tests;
