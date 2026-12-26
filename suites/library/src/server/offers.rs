//! Files offered to the shared library, for a keeper to accept (ADR 0203).

use ses_ports::blobs::StoredBlob;
use ses_ports::{GraphExt, NodeRef, Op, Principal, Role, SesError, SesResult, now_ms, spaces};

use super::editions::Label;
use super::service::{Incoming, LibraryService, invalid};
use super::store::{self, OfferNode};
use crate::dto::*;
use crate::kinds;

fn no_offer() -> SesError {
    SesError::NotFound("No such offer".into())
}

impl LibraryService {
    /// Offer a file as a new shared document, or as an edition of one.
    pub fn offer(&self, p: &Principal, body: &NewOffer, from: impl Into<Incoming>) -> SesResult<OfferDto> {
        if !p.keeps_library() && !p.has_any(&[Role::Engineer, Role::Drafter]) {
            return Err(SesError::Forbidden("Only an engineer, drafter, or admin can offer a document".into()));
        }
        let label = self.checked(p, body)?;
        let stored = self.store_bytes(p, from.into())?;
        self.write_offer(p, body, label, stored)
    }

    /// Offer the file a project has: its own document, or its own edition of
    /// a shared one. The project keeps its copy as it is.
    pub fn offer_filing(&self, p: &Principal, filing: NodeRef, body: &NewOffer) -> SesResult<OfferDto> {
        let (project, doc) = self.filing_ends(filing)?;
        self.work_project(p, project)?;
        let node = self.load_doc(doc)?;
        let edition = self.filed_edition(filing)?;
        if node.shared && edition.project.is_none() {
            return Err(SesError::Conflict("The library has this file already".into()));
        }
        let or = |typed: &str, had: &str| if typed.trim().is_empty() { had.to_string() } else { typed.to_string() };
        let body = NewOffer {
            doc: node.shared.then_some(doc),
            title: or(&body.title, &node.title),
            tags: or(&body.tags, &node.tags.join(", ")),
            filename: edition.node.filename.clone(),
            media: edition.node.media.clone(),
            name: or(&body.name, &edition.node.name),
            issued: or(&body.issued, &edition.node.issued),
            note: body.note.clone(),
        };
        let label = self.checked(p, &body)?;
        let stored = StoredBlob { hash: edition.node.sha256.parse()?, size: edition.node.byte_len };
        self.write_offer(p, &body, label, stored)
    }

    /// All that can be refused before the bytes are taken in.
    fn checked(&self, p: &Principal, body: &NewOffer) -> SesResult<Label> {
        if let Some(doc) = body.doc
            && !self.require_doc(p, doc)?.shared
        {
            return Err(SesError::Invalid("That document is not in the shared library".into()));
        }
        store::clean_title(&body.title, &body.filename).map_err(invalid)?;
        store::tags_of(&body.tags).map_err(invalid)?;
        store::clean_note(&body.note).map_err(invalid)?;
        Label::of(&body.name, &body.issued, &body.filename, &body.media)
    }

    fn write_offer(&self, p: &Principal, body: &NewOffer, label: Label, stored: StoredBlob) -> SesResult<OfferDto> {
        let title = match body.doc {
            Some(doc) => self.load_doc(doc)?.title,
            None => store::clean_title(&body.title, &label.filename).map_err(invalid)?,
        };
        let sha256 = stored.hash.to_string();
        let id = self.graph.alloc_node(spaces::LIBRARY_OFFER)?;
        let link = |kind, role, to| Op::LinkAs(store::edge(kind, &[("offer", id), (role, to)]));
        let _lock = self.graph.command();
        let mut ops: Vec<Op> = self.blob_op(&label.media, stored)?.into_iter().collect();
        ops.push(link(kinds::OFFER_BY, "person", p.person));
        ops.push(link(kinds::OFFER_STORES, "blob", store::blob_id(&sha256)));
        ops.extend(body.doc.map(|doc| link(kinds::OFFER_FOR, "doc", doc)));
        let node = OfferNode {
            title,
            tags: store::tags_of(&body.tags).map_err(invalid)?,
            name: label.name,
            issued: label.issued,
            filename: label.filename,
            media: label.media,
            byte_len: stored.size,
            sha256,
            note: store::clean_note(&body.note).map_err(invalid)?,
            by: p.name.clone(),
            accepted: None,
            answer: String::new(),
            made_at: now_ms(),
        };
        // The record first: an edge needs its node.
        ops.insert(0, Op::put_record(id, &node)?);
        self.graph.apply(ops)?;
        self.offer_dto(id, node)
    }

    /// What waits for an answer, and the caller's own offers, newest first. A
    /// keeper sees everyone's waiting ones.
    pub fn offers(&self, p: &Principal) -> SesResult<Vec<OfferDto>> {
        let mut found = Vec::new();
        for (id, node) in self.graph.list_records::<OfferNode>(spaces::LIBRARY_OFFER)? {
            let waiting = node.accepted.is_none() && p.keeps_library();
            if waiting || self.offered_by(id)? == Some(p.person) {
                found.push((id, node));
            }
        }
        found.sort_by_key(|(_, node)| (node.accepted.is_some(), std::cmp::Reverse(node.made_at)));
        found.into_iter().map(|(id, node)| self.offer_dto(id, node)).collect()
    }

    pub fn answer_offer(&self, p: &Principal, id: NodeRef, version: u64, body: &OfferAnswer) -> SesResult<OfferDto> {
        let mut node = self.require_offer(p, id)?;
        if !p.keeps_library() {
            return Err(SesError::Forbidden("Only a library keeper can answer an offer".into()));
        }
        if node.accepted.is_some() {
            return Err(SesError::Conflict("This offer was answered already".into()));
        }
        node.answer = store::clean_note(&body.answer).map_err(invalid)?;
        node.accepted = Some(body.accept);
        let _lock = self.graph.command();
        let mut ops = vec![Op::Expect { node: id, version }, Op::put_record(id, &node)?];
        if body.accept {
            let (edition, made) = self.accept(p, id, &node)?;
            ops.extend(made);
            ops.push(Op::LinkAs(store::edge(kinds::OFFER_BECAME, &[("offer", id), ("edition", edition)])));
        }
        self.graph.apply(ops)?;
        self.offer_dto(id, node)
    }

    /// The edition an offer becomes, and the steps that make it. The library
    /// may have got the same file since it was offered.
    fn accept(&self, p: &Principal, id: NodeRef, node: &OfferNode) -> SesResult<(NodeRef, Vec<Op>)> {
        let stored = StoredBlob { hash: node.sha256.parse()?, size: node.byte_len };
        let label = Label::of(&node.name, &node.issued, &node.filename, &node.media)?;
        let Some(doc) = self.graph.follow(&id, kinds::OFFER_FOR, "doc")? else {
            if let Some(there) = self.shared_edition(&node.sha256)? {
                return Ok((there.id, Vec::new()));
            }
            return self.office_doc(p, node.title.clone(), node.tags.clone(), label, stored);
        };
        let same = self.all_editions(doc)?.into_iter().find(|e| e.project.is_none() && e.node.sha256 == node.sha256);
        match same {
            Some(there) => Ok((there.id, Vec::new())),
            None => self.edition_ops(p, doc, None, label, stored, None, false),
        }
    }

    pub(super) fn require_offer(&self, p: &Principal, id: NodeRef) -> SesResult<OfferNode> {
        if id.space != spaces::LIBRARY_OFFER.id {
            return Err(no_offer());
        }
        let node = self.graph.get_record(&id)?.ok_or_else(no_offer)?;
        if p.keeps_library() || self.offered_by(id)? == Some(p.person) { Ok(node) } else { Err(no_offer()) }
    }

    fn offered_by(&self, id: NodeRef) -> SesResult<Option<NodeRef>> {
        Ok(self.graph.follow(&id, kinds::OFFER_BY, "person")?)
    }

    fn offer_dto(&self, id: NodeRef, node: OfferNode) -> SesResult<OfferDto> {
        Ok(OfferDto {
            id,
            version: self.graph.version(&id)?,
            title: node.title,
            tags: node.tags,
            filename: node.filename,
            byte_len: node.byte_len,
            name: node.name,
            issued: node.issued,
            note: node.note,
            by: node.by,
            doc: self.graph.follow(&id, kinds::OFFER_FOR, "doc")?,
            state: match node.accepted {
                None => OfferState::Open,
                Some(true) => OfferState::Accepted,
                Some(false) => OfferState::Declined,
            },
            answer: node.answer,
        })
    }
}
