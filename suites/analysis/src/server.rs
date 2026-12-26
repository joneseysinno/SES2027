mod audit;
mod book;
mod codes;
mod criteria;
mod office;
mod result_views;
mod routes;
mod seismic;
mod service;
mod site_data;
mod systems;
mod members;
mod walls;

pub use criteria::{CriteriaSource, converters, move_buildings};

/// A project's design criteria and its site data fill (ADR 0120).
pub fn register_documents(docs: &ses_ports::Documents) {
    criteria::register_documents(docs);
    docs.register_node(ses_ports::spaces::OFFICE_DEFAULTS, |_| crate::keys::office_defaults());
    docs.register_node(ses_ports::spaces::RESULT_VIEW, |n| crate::keys::result_view(n));
    docs.register_owned(
        ses_ports::spaces::SITE_SURVEY,
        crate::kinds::SITE_SURVEY,
        "project",
        ses_ports::Scope::Project,
        |n| crate::keys::site_data(n),
    );
}
pub use seismic::HttpGet;
pub use routes::router;
pub use service::AnalysisService;

#[cfg(test)]
mod tests;
