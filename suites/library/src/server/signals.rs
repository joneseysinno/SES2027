//! What a workflow may wait for from the library (ADR 0133).

use ses_ports::{GraphExt, NodeRef, Piece, Proof, SesError, SesResult, SignalDecl, SignalSource, SignalState, spaces};

use super::service::LibraryService;
use super::store::{self, DocNode, FilingNode};
use crate::filter::tags_match;
use crate::kinds;

const FILED: &str = "library.filed";

impl SignalSource for LibraryService {
    fn signals(&self) -> Vec<SignalDecl> {
        vec![SignalDecl::new(FILED, "Library", "a document is filed").detail("tagged").items()]
    }

    fn read(&self, project: NodeRef, signal: &str, detail: &str) -> SesResult<SignalState> {
        if signal != FILED {
            return Err(SesError::Invalid(format!("The library does not answer \"{signal}\"")));
        }
        let need = store::wanted_tags(detail);
        let mut proof = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::FILED))? {
            let (Some(filing), Some(doc)) = (edge.role("filing"), edge.role("doc")) else { continue };
            let (Some(f), Some(d)) = (
                self.graph.get_record::<FilingNode>(&filing)?,
                self.graph.get_record::<DocNode>(&doc)?,
            ) else {
                continue;
            };
            let have: Vec<String> = d.tags.iter().chain(&f.tags).cloned().collect();
            if tags_match(&have, &need) {
                // The filing's own version: it goes up when the project takes
                // another edition, and an edition's bytes never change.
                let version = self.graph.version(&filing)?;
                proof.push(Proof { node: filing, version, title: d.title });
            }
        }
        proof.sort_by(|a, b| a.title.cmp(&b.title).then(a.node.cmp(&b.node)));
        Ok(SignalState {
            met: !proof.is_empty(),
            says: match proof.len() {
                0 => "none filed yet".into(),
                n => format!("{n} filed"),
            },
            proof,
        })
    }

    fn title(&self, node: NodeRef) -> SesResult<Option<String>> {
        if node.space != spaces::LIBRARY_FILING.id {
            return Ok(None);
        }
        let Some(doc) = self.graph.follow(&node, kinds::FILED, "doc")? else { return Ok(None) };
        Ok(self.graph.get_record::<DocNode>(&doc)?.map(|d| d.title))
    }

    /// Every file on the project, drawing sets among them. A new edition
    /// of one is a new version of its filing.
    fn pieces(&self, project: NodeRef) -> SesResult<Vec<Piece>> {
        let filed = self.read(project, FILED, "")?;
        let mut out = Vec::new();
        for p in filed.proof {
            let Some(f) = self.graph.get_record::<FilingNode>(&p.node)? else { continue };
            out.push(Piece {
                node: p.node,
                version: p.version,
                group: "Files".into(),
                title: p.title,
                says: f.tags.join(", "),
                worry: false,
                ratio: None,
                open: "files".into(),
            });
        }
        Ok(out)
    }
}
