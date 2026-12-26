//! Server side of the library: rules, records, and routes.

mod editions;
mod live;
mod markup;
mod offers;
mod range;
mod readings;
mod routes;
mod service;
mod signals;
mod store;
mod stored;
mod symbols;
mod tiles;
mod words;

pub use editions::adopt_editions;
pub use readings::kept;
pub use routes::router;
pub use service::{Incoming, LibraryService, OpenFile};
pub use stored::{StoredFile, TakenOut, stored_files, take_out};

/// A filing and a stored document are each a document of their own (ADR 0120).
pub fn register_documents(docs: &ses_ports::Documents) {
    use ses_ports::GraphExt;
    // A filing is heard by those who may read the project it is filed on.
    docs.register(ses_ports::spaces::LIBRARY_FILING, |g, filing, _| {
        Ok(match g.follow(filing, crate::kinds::FILED, "project")? {
            Some(project) => vec![ses_ports::Doc::project(project, crate::keys::filing(filing), g.version(filing)?)],
            None => Vec::new(),
        })
    });
    docs.register_node(ses_ports::spaces::LIBRARY_DOC, |n| crate::keys::doc(n));
    // An edition one project made is heard there only.
    docs.register(ses_ports::spaces::LIBRARY_EDITION, |g, edition, _| {
        let (key, revision) = (crate::keys::edition(edition), g.version(edition)?);
        Ok(vec![match g.follow(edition, crate::kinds::EDITION_IN, "project")? {
            Some(project) => ses_ports::Doc::project(project, key, revision),
            None => ses_ports::Doc::office(key, revision),
        }])
    });
    docs.register_node(ses_ports::spaces::LIBRARY_OFFER, |n| crate::keys::offer(n));
    markup::register_documents(docs);
    symbols::register_documents(docs);
}

#[cfg(test)]
mod tests;
