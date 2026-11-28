mod criteria;
mod routes;
mod seismic;
mod service;

pub use routes::router;
pub use service::AnalysisService;

#[cfg(test)]
mod tests;
