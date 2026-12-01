//! Server side of the project suite.

mod access;
mod activity;
mod clients;
mod ports;
mod projects;
mod routes;
mod service;
mod tasks;
mod time;
mod timer;
mod work;

pub use routes::router;
pub use service::ProjectService;

#[cfg(test)]
mod tests;
