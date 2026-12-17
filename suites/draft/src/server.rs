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

#[cfg(test)]
mod tests;
