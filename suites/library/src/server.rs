//! Server side of the library: rules, records, and routes.

mod routes;
mod service;
mod store;

pub use routes::router;
pub use service::LibraryService;

#[cfg(test)]
mod tests;
