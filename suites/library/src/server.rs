//! Server side of the library: rules, records, and routes.

mod annots;
mod cited;
mod editions;
mod holds;
mod forward;
mod in_pdf;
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
mod submittal;
mod symbols;
mod tiles;
mod view;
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
    // The lists that show them. A file taken off a project names its project
    // only as an end of the link that went away.
    docs.register(ses_ports::spaces::PROJECT, |_, project, at_ms| Ok(vec![list_of(*project, at_ms)]));
    docs.register(ses_ports::spaces::LIBRARY_FILING, |g, filing, at_ms| {
        Ok(g.follow(filing, crate::kinds::FILED, "project")?.map(|project| list_of(project, at_ms)).into_iter().collect())
    });
    docs.register(ses_ports::spaces::LIBRARY_DOC, lists_with);
    docs.register(ses_ports::spaces::LIBRARY_EDITION, |g, edition, at_ms| match g.follow(edition, crate::kinds::EDITION_OF, "doc")? {
        Some(doc) => lists_with(g, &doc, at_ms),
        None => Ok(Vec::new()),
    });
    docs.register(ses_ports::spaces::LIBRARY_OFFER, |_, _, at_ms| Ok(vec![ses_ports::Doc::office(crate::keys::DOCS.into(), at_ms)]));
    markup::register_documents(docs);
    symbols::register_documents(docs);
}

fn list_of(project: ses_ports::NodeRef, at_ms: u64) -> ses_ports::Doc {
    ses_ports::Doc::project(project, crate::keys::files(project), at_ms)
}

/// The lists a document is on.
fn lists_with(g: &dyn ses_ports::Graph, doc: &ses_ports::NodeRef, at_ms: u64) -> ses_ports::GraphResult<Vec<ses_ports::Doc>> {
    let filed = g.edges_at(doc, Some(crate::kinds::FILED))?;
    let mut out: Vec<_> = filed.iter().filter_map(|e| e.role("project")).map(|project| list_of(project, at_ms)).collect();
    out.push(ses_ports::Doc::office(crate::keys::DOCS.into(), at_ms));
    Ok(out)
}

#[cfg(test)]
mod tests;
