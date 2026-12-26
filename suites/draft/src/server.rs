//! Server side of the drafting suite.

mod bring_in;
mod built;
mod design;
mod drawing;
mod drawn;
mod edits;
mod hardware;
mod house;
mod learn;
mod opening;
mod members3d;
mod propose;
mod routes;
mod scan;
mod service;
mod several;
mod shape;
mod store;
mod systems;
mod takes;
mod takedown;
mod undo;
mod uplift;
mod verify;

pub use legacy::converters;
mod legacy;

pub use routes::router;
pub use service::DraftService;
pub use shape::DrawnShapes;
pub use systems::DrawnSystems;
pub use takedown::DrawnLoads;

/// Drafting's documents (ADR 0120): an assembly, a design, a
/// drawing made by pulling and a scanned set.
pub fn register_documents(docs: &ses_ports::Documents) {
    service::register_documents(docs);
    design::register_documents(docs);
    drawing::register_documents(docs);
    // A scanned set is heard by those who may read its project (`scan.of`).
    docs.register(ses_ports::spaces::SCAN, |g, scan, _| {
        use ses_ports::GraphExt;
        Ok(match g.follow(scan, scan::kinds::OF, "project")? {
            Some(project) => vec![ses_ports::Doc::project(project, crate::keys::scan(scan), g.version(scan)?)],
            None => Vec::new(),
        })
    });
}

#[cfg(test)]
mod tests;
