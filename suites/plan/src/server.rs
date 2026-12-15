//! Server side of the planning suite.

mod plans;
mod routes;
mod service;
mod store;
mod legacy;

pub use legacy::converters;
mod templates;
mod time;
pub mod view;

pub use routes::router;
pub use service::PlanService;

#[cfg(test)]
mod tests;
