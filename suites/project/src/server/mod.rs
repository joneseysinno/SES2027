//! Server side of the project suite.

mod routes;
mod service;

pub use routes::router;
pub use service::ProjectService;

#[cfg(test)]
mod tests;
