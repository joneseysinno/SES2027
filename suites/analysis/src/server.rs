mod routes;
mod service;

pub use routes::router;
pub use service::AnalysisService;

#[cfg(test)]
mod tests;
