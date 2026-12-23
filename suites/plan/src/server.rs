//! Server side of the planning suite.

mod about;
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

/// A project's plan, as the graph view follows it (ADR 0120): its plan node
/// and its tasks. The plan has no revision of its own, so it answers the
/// commit time.
pub fn register_documents(docs: &ses_ports::Documents) {
    use ses_ports::GraphExt;
    docs.register(ses_ports::spaces::PLAN, |g, node, at| {
        Ok(g.follow(node, crate::kinds::PLAN_OF, "project")?
            .map(|p| ses_ports::Doc::project(p, crate::keys::of_project(p), at))
            .into_iter()
            .collect())
    });
    // A task names its project over the project suite's `project.task` edge.
    docs.register(ses_ports::spaces::TASK, |g, node, at| {
        Ok(g.follow(node, "project.task", "project")?
            .map(|p| ses_ports::Doc::project(p, crate::keys::of_project(p), at))
            .into_iter()
            .collect())
    });
}

#[cfg(test)]
mod tests;
