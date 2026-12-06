//! Server side of the drafting suite.

mod drawings;
mod routes;
mod service;

pub use routes::router;
pub use service::DraftService;

#[cfg(test)]
mod tests;
