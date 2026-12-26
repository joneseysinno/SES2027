//! The editions of a document, and which one a project is fixed to (ADR 0203).
//!
//! An edition is one file. It never changes; a new file is a new edition. The
//! library's editions count up. A project may also change a shared file for
//! itself: that edition belongs to the project and nobody else hears of it.

use ses_ports::{Graph, GraphExt, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces};

use super::service::{Incoming, LibraryService, invalid};
use super::store::{self, DocNode, EditionNode, FilingNode, Stored};
use crate::dto::*;
use crate::kinds;

/// An edition, where it belongs.
#[derive(Clone)]
pub(super) struct Edition {
    pub(super) id: NodeRef,
    pub(super) doc: NodeRef,
    /// The project it belongs to. `None`: the document's own.
    pub(super) project: Option<NodeRef>,
    pub(super) node: EditionNode,
}

/// What a new edition is called, checked before its bytes are taken in.
pub(super) struct Label {
    pub(super) name: String,
    pub(super) issued: String,
    pub(super) filename: String,
}

impl Label {
    pub(super) fn of(name: &str, issued: &str, filename: &str) -> SesResult<Self> {
        Ok(Self {
            name: store::clean_label(name).map_err(invalid)?,
            issued: store::clean_label(issued).map_err(invalid)?,
            filename: store::clean_filename(filename),
        })
    }
}

fn no_edition() -> SesError {
    SesError::NotFound("No such edition".into())
}

pub(super) fn load(graph: &dyn Graph, id: NodeRef) -> SesResult<Edition> {
    if id.space != spaces::LIBRARY_EDITION.id {
        return Err(no_edition());
    }
    Ok(Edition {
        id,
        doc: graph.follow(&id, kinds::EDITION_OF, "doc")?.ok_or_else(no_edition)?,
        project: graph.follow(&id, kinds::EDITION_IN, "project")?,
        node: graph.get_record(&id)?.ok_or_else(no_edition)?,
    })
}

/// The steps that make an edition. They refuse one that exists already.
fn make(p: Option<NodeRef>, edition: &Edition, from: Option<NodeRef>) -> SesResult<Vec<Op>> {
    let id = edition.id;
    let link = |kind, role, to| Op::LinkAs(store::edge(kind, &[("edition", id), (role, to)]));
    let mut ops = vec![
        Op::Expect { node: id, version: 0 },
        Op::put_record(id, &edition.node)?,
        link(kinds::EDITION_OF, "doc", edition.doc),
    ];
    ops.extend(edition.node.stored()?.files().iter().map(|(sha256, ..)| link(kinds::EDITION_STORES, "blob", store::blob_id(sha256))));
    ops.extend(p.map(|p| link(kinds::EDITION_BY, "person", p)));
    ops.extend(from.map(|from| link(kinds::EDITION_AFTER, "before", from)));
    ops.extend(edition.project.map(|project| link(kinds::EDITION_IN, "project", project)));
    Ok(ops)
}

pub(super) fn parts_shown(set: Option<Vec<store::PartNode>>) -> Vec<PartDto> {
    let shown = |p: store::PartNode| PartDto { path: p.path, media: p.media, byte_len: p.byte_len };
    set.unwrap_or_default().into_iter().map(shown).collect()
}

/// Fix a filing to an edition.
pub(super) fn fix(graph: &dyn Graph, filing: NodeRef, edition: NodeRef) -> SesResult<Vec<Op>> {
    let now = graph.edges_at(&filing, Some(kinds::FILED_AT))?;
    Ok(store::relink(&now, store::edge(kinds::FILED_AT, &[("filing", filing), ("edition", edition)])))
}

/// Give every document from before editions its first one, and fix the
/// project copies, marks and products it has to it. Answers how many documents.
/// Does nothing the second time.
pub fn adopt_editions(graph: &dyn Graph) -> SesResult<usize> {
    let _lock = graph.command();
    let mut done = 0;
    for (doc, node) in graph.list_records::<DocNode>(spaces::LIBRARY_DOC)? {
        if !graph.edges_at(&doc, Some(kinds::EDITION_OF))?.is_empty() {
            continue;
        }
        let id = store::edition_id(doc, None, &node.sha256);
        let by = graph.follow(&doc, kinds::ADDED, "person")?;
        let first = EditionNode {
            number: 1,
            name: String::new(),
            issued: String::new(),
            filename: node.filename,
            media: node.media,
            byte_len: node.byte_len,
            sha256: node.sha256,
            added_at: node.added_at,
            set: None,
        };
        // All in one command, so a stop leaves whole documents to go on with.
        let mut ops = make(by, &Edition { id, doc, project: None, node: first }, None)?;
        for filed in graph.edges_at(&doc, Some(kinds::FILED))? {
            if let Some(filing) = filed.role("filing") {
                ops.extend(fix(graph, filing, id)?);
                ops.extend(super::markup::adopt(graph, filing, id)?);
            }
        }
        for stated in graph.edges_at(&doc, Some(kinds::STATES))? {
            if let Some(product) = stated.role("product") {
                ops.push(Op::LinkAs(store::edge(kinds::STATED_AT, &[("product", product), ("edition", id)])));
            }
        }
        graph.apply(ops)?;
        done += 1;
    }
    Ok(done)
}

impl LibraryService {
    /// Every edition of a document, a project's own ones too, newest first.
    pub(super) fn all_editions(&self, doc: NodeRef) -> SesResult<Vec<Edition>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&doc, Some(kinds::EDITION_OF))? {
            if let Some(id) = edge.role("edition") {
                out.push(load(self.graph.as_ref(), id)?);
            }
        }
        out.sort_by_key(|e| std::cmp::Reverse((e.node.number, e.project.is_some(), e.node.added_at)));
        Ok(out)
    }

    /// The document's own editions, newest first. Never empty.
    fn library_editions(&self, doc: NodeRef) -> SesResult<Vec<Edition>> {
        let mut out = self.all_editions(doc)?;
        out.retain(|e| e.project.is_none());
        if out.is_empty() {
            return Err(SesError::Internal(format!("the document {doc} has no edition")));
        }
        Ok(out)
    }

    pub(super) fn latest(&self, doc: NodeRef) -> SesResult<Edition> {
        Ok(self.library_editions(doc)?.swap_remove(0))
    }

    pub(super) fn filed_edition(&self, filing: NodeRef) -> SesResult<Edition> {
        let id = self.graph.follow(&filing, kinds::FILED_AT, "edition")?.ok_or_else(no_edition)?;
        load(self.graph.as_ref(), id)
    }

    /// The edition `node` names, if `p` may read it: itself, or the latest
    /// one of a document.
    pub(super) fn edition_for(&self, p: &Principal, node: NodeRef) -> SesResult<Edition> {
        if node.space == spaces::LIBRARY_DOC.id {
            self.require_doc(p, node)?;
            return self.latest(node);
        }
        let edition = load(self.graph.as_ref(), node)?;
        let may = match edition.project {
            Some(project) => self.read_project(p, project).is_ok(),
            None => self.can_read_doc(p, edition.doc)?,
        };
        if may { Ok(edition) } else { Err(no_edition()) }
    }

    pub(super) fn can_edit_edition(&self, p: &Principal, edition: &Edition) -> SesResult<bool> {
        match edition.project {
            Some(project) => Ok(self.work_project(p, project).is_ok()),
            None => self.can_edit(p, edition.doc, &self.load_doc(edition.doc)?),
        }
    }

    pub(super) fn edition_dto(&self, p: &Principal, edition: &Edition) -> SesResult<EditionDto> {
        let can_edit = self.can_edit_edition(p, edition)?;
        self.edition_shown(edition, can_edit)
    }

    pub(super) fn edition_shown(&self, edition: &Edition, can_edit: bool) -> SesResult<EditionDto> {
        let node = edition.node.clone();
        let read = self.read_of(&node.media, &node.sha256);
        Ok(EditionDto {
            id: edition.id,
            version: self.graph.version(&edition.id)?,
            number: node.number,
            name: node.name,
            issued: node.issued,
            filename: node.filename,
            media: node.media,
            byte_len: node.byte_len,
            sha256: node.sha256,
            set: parts_shown(node.set),
            added_at: node.added_at,
            read,
            own: edition.project.is_some(),
            can_edit,
        })
    }

    pub fn edition(&self, p: &Principal, id: NodeRef) -> SesResult<EditionDto> {
        self.edition_dto(p, &self.edition_for(p, id)?)
    }

    pub fn editions(&self, p: &Principal, doc: NodeRef) -> SesResult<Vec<EditionDto>> {
        self.require_doc(p, doc)?;
        self.library_editions(doc)?.iter().map(|e| self.edition_dto(p, e)).collect()
    }

    /// The editions a project's file can be: the document's, and the
    /// project's own.
    pub fn editions_of_filing(&self, p: &Principal, filing: NodeRef) -> SesResult<Vec<EditionDto>> {
        let (project, doc) = self.filing_ends(filing)?;
        self.read_project(p, project)?;
        let mut all = self.all_editions(doc)?;
        all.retain(|e| e.project.is_none_or(|own| own == project));
        all.iter().map(|e| self.edition_dto(p, e)).collect()
    }

    pub fn update_edition(&self, p: &Principal, id: NodeRef, version: u64, draft: &EditionDraft) -> SesResult<EditionDto> {
        let mut edition = self.edition_for(p, id)?;
        if !self.can_edit_edition(p, &edition)? {
            return Err(SesError::Forbidden("You cannot change this edition".into()));
        }
        edition.node.name = store::clean_label(&draft.name).map_err(invalid)?;
        edition.node.issued = store::clean_label(&draft.issued).map_err(invalid)?;
        self.graph.apply(vec![Op::Expect { node: edition.id, version }, Op::put_record(edition.id, &edition.node)?])?;
        self.edition(p, edition.id)
    }

    /// A new edition of a document. Projects keep the edition they have and
    /// are told of this one.
    pub fn add_edition(&self, p: &Principal, doc: NodeRef, body: &NewEdition, from: impl Into<Incoming>) -> SesResult<DocDto> {
        let node = self.require_doc(p, doc)?;
        if !self.can_edit(p, doc, &node)? {
            return Err(SesError::Forbidden("Only a library keeper can add an edition of a shared document. Offer it instead.".into()));
        }
        let label = Label::of(&body.name, &body.issued, &body.filename)?;
        let stored = self.store_bytes(p, &label.filename, from.into())?;
        let lock = self.graph.command();
        let (_, ops) = self.edition_ops(p, doc, None, label, stored, body.from, body.copy_products)?;
        self.graph.apply(ops)?;
        drop(lock);
        self.doc_dto(p, doc)
    }

    /// Save a changed file on a project. Of a shared document it makes an
    /// edition only this project has. The project's copy moves on to it,
    /// unless it moved since `body.from`, or someone else is editing it: then
    /// both are kept, and a person chooses.
    pub fn save_edition(&self, p: &Principal, filing: NodeRef, body: &NewEdition, from: impl Into<Incoming>) -> SesResult<Saved> {
        let (project, doc) = self.filing_ends(filing)?;
        self.work_project(p, project)?;
        self.not_frozen(filing)?;
        let label = Label::of(&body.name, &body.issued, &body.filename)?;
        let stored = self.store_bytes(p, &label.filename, from.into())?;
        let lock = self.graph.command();
        self.not_frozen(filing)?;
        let others = self.held_by(filing)?.is_some_and(|by| by.person != p.person);
        let had = self.filed_edition(filing)?.id;
        let base = body.from.unwrap_or(had);
        let own = self.load_doc(doc)?.shared.then_some(project);
        let (id, mut ops) = self.edition_ops(p, doc, own, label, stored, Some(base), body.copy_products)?;
        if base == had && !others {
            ops.extend(self.refile(filing)?);
            ops.extend(fix(self.graph.as_ref(), filing, id)?);
        }
        self.graph.apply(ops)?;
        drop(lock);
        Ok(Saved { saved: self.edition(p, id)?, file: self.file_dto(p, filing)? })
    }

    /// An edition this filing can be at.
    pub(super) fn edition_on(&self, filing: NodeRef, id: NodeRef) -> SesResult<Edition> {
        let (project, doc) = self.filing_ends(filing)?;
        let edition = load(self.graph.as_ref(), id)?;
        if edition.doc != doc || edition.project.is_some_and(|own| own != project) {
            return Err(no_edition());
        }
        Ok(edition)
    }

    /// Fix a project's file to another edition: a newer one, or back.
    pub fn use_edition(&self, p: &Principal, filing: NodeRef, version: u64, edition: NodeRef) -> SesResult<ProjectFile> {
        self.work_project(p, self.filing_project(filing)?)?;
        self.edition_on(filing, edition)?;
        let _lock = self.graph.command();
        self.not_frozen(filing)?;
        let mut ops = vec![Op::Expect { node: filing, version }];
        ops.extend(self.refile(filing)?);
        ops.extend(fix(self.graph.as_ref(), filing, edition)?);
        self.graph.apply(ops)?;
        self.file_dto(p, filing)
    }

    /// Write a filing again as it is, so that its version says it changed.
    fn refile(&self, filing: NodeRef) -> SesResult<Vec<Op>> {
        let node: FilingNode = self.graph.get_record(&filing)?.ok_or_else(|| SesError::NotFound("No such filing".into()))?;
        Ok(vec![Op::put_record(filing, &node)?])
    }

    /// The steps that add a stored file to a document. Hold the command lock:
    /// the number is the next one now.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn edition_ops(
        &self,
        p: &Principal,
        doc: NodeRef,
        project: Option<NodeRef>,
        label: Label,
        stored: Stored,
        from: Option<NodeRef>,
        copy_products: bool,
    ) -> SesResult<(NodeRef, Vec<Op>)> {
        let key = stored.key();
        let mut all = self.all_editions(doc)?;
        all.retain(|e| e.project.is_none() || e.project == project);
        if let Some(same) = all.iter().find(|e| e.node.key() == key) {
            let label = self.edition_shown(same, false)?.label();
            return Err(SesError::Conflict(format!("This is the same file as \"{label}\", which is here already")));
        }
        let latest = all.iter().find(|e| e.project.is_none()).ok_or_else(no_edition)?;
        let base = match from {
            Some(id) => all.iter().find(|e| e.id == id).ok_or_else(no_edition)?,
            None => latest,
        };
        let number = if project.is_some() { base.node.number } else { latest.node.number + 1 };
        let mut ops: Vec<Op> = self.blob_ops(&stored)?;
        let edition = Edition {
            id: store::edition_id(doc, project, &key),
            doc,
            project,
            node: EditionNode {
                number,
                name: label.name,
                issued: label.issued,
                filename: label.filename,
                media: stored.media.clone(),
                byte_len: stored.main.size,
                sha256: stored.sha256(),
                added_at: now_ms(),
                set: stored.set_node(),
            },
        };
        ops.extend(make(Some(p.person), &edition, Some(base.id))?);
        if copy_products {
            ops.extend(self.copy_products(base.id, doc, edition.id)?);
        }
        if project.is_none() {
            // Written again so that screens showing the document hear of it.
            ops.push(Op::put_record(doc, &self.load_doc(doc)?)?);
        }
        Ok((edition.id, ops))
    }

    /// The steps that make a document from a stored file, and its edition.
    pub(super) fn doc_ops(&self, p: &Principal, id: NodeRef, node: &DocNode, label: Label, stored: Stored) -> SesResult<(NodeRef, Vec<Op>)> {
        let mut ops: Vec<Op> = self.blob_ops(&stored)?;
        ops.push(Op::Expect { node: id, version: 0 });
        ops.push(Op::put_record(id, node)?);
        ops.push(Op::LinkAs(store::edge(kinds::ADDED, &[("doc", id), ("person", p.person)])));
        let edition = Edition {
            id: store::edition_id(id, None, &stored.key()),
            doc: id,
            project: None,
            node: EditionNode {
                number: 1,
                name: label.name,
                issued: label.issued,
                filename: label.filename,
                media: stored.media.clone(),
                byte_len: stored.main.size,
                sha256: stored.sha256(),
                added_at: node.added_at,
                set: stored.set_node(),
            },
        };
        ops.extend(make(Some(p.person), &edition, None)?);
        Ok((edition.id, ops))
    }
}
