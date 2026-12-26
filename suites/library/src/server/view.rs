//! A project's files, told beside the pages of the project (ADR 0228): what
//! each one is, and the project it is filed on.

use ses_ports::describe::{GraphPart, GraphSource, LinkDecl, NodeInfo, Tone};
use ses_ports::{Edge, Endpoint, NodeRef, Principal, SesResult};

use super::LibraryService;
use crate::kinds;

const SUITE: &str = "files";

impl GraphSource for LibraryService {
    fn suite(&self) -> &'static str {
        SUITE
    }

    fn link_kinds(&self) -> Vec<LinkDecl> {
        vec![LinkDecl::new(kinds::FILED, SUITE, "Filed on", "filing", "project")]
    }

    fn part(&self, p: &Principal, project: NodeRef) -> SesResult<GraphPart> {
        let mut part = GraphPart::default();
        for f in self.files_of(p, project, "", "")?.files {
            let mut tags = f.doc.tags.clone();
            tags.extend(f.tags.iter().cloned());
            let mut info = NodeInfo { subtitle: f.edition.filename.clone(), ..NodeInfo::new(f.doc.title.clone(), SUITE) };
            for (label, value) in [
                ("Edition", f.edition.label()),
                ("Issued", f.edition.issued.clone()),
                ("Folder", f.folder.clone()),
                ("Tags", tags.join(", ")),
                ("Note", f.note.clone()),
            ] {
                if !value.trim().is_empty() {
                    info = info.fact(label, value);
                }
            }
            info = if let Some(by) = &f.held {
                info.badge(&format!("{} is editing", by.name), Tone::Busy)
            } else if f.newer.is_some() {
                info.badge("Newer edition", Tone::Warn)
            } else if f.frozen.is_some() {
                info.badge("Frozen", Tone::Neutral)
            } else {
                info
            };
            // Only a PDF has a page of its own.
            info = info.opens_at(if f.edition.media == "application/pdf" {
                format!("/projects/{project}/files/{}?page=1", f.filing)
            } else {
                format!("/projects/{project}/files")
            });
            part.nodes.insert(f.filing, info);
        }
        // The stored link names the document too, which is not the project's
        // to follow; the two ends that matter here are told.
        part.links = self
            .graph
            .edges_at(&project, Some(kinds::FILED))?
            .into_iter()
            .filter_map(|e| {
                let filing = e.role("filing").filter(|f| part.nodes.contains_key(f))?;
                Some(Edge { endpoints: vec![Endpoint::new("filing", filing), Endpoint::new("project", project)], ..e })
            })
            .collect();
        Ok(part)
    }
}
