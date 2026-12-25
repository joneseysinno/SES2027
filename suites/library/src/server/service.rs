//! Who may file a document, and what a save is allowed to change.
//!
//! Bytes are stored once. Filing a document onto a project is an edge.
//! A private document is visible only to projects that file it, to the
//! person who added it, and to an admin. A shared document is the office
//! catalog: any project may file it.

use std::collections::HashSet;
use std::sync::Arc;

use ses_plan_read::tiles as sheet_tiles;
use ses_ports::blobs::{BlobHash, BlobStore, StoredBlob, UploadId};
use ses_ports::{
    CatalogProduct, CatalogQuantity, CatalogRead, Graph, GraphExt, NodeRef,
    Op, Principal, ProjectAccess, ProjectWork, Role, SesError, SesResult, now_ms, spaces,
};

use super::store::{self, BlobNode, DocNode, FilingNode, ProductNode, UseNode, ValueNode};
use super::live::Rooms;
use super::tiles::TileCache;
use crate::dto::*;
use crate::filter::{query_matches, tags_match};
use crate::kinds;

pub struct LibraryService {
    pub(super) graph: Arc<dyn Graph>,
    work: Arc<dyn ProjectWork>,
    blobs: Arc<dyn BlobStore>,
    pub(super) tiles: TileCache,
    pub(super) rooms: Rooms,
}

/// Where the bytes of a new file come from.
pub enum Incoming {
    Bytes(Vec<u8>),
    /// Sent in pieces before, with [`LibraryService::append_transfer`].
    Transfer(UploadId),
}

impl From<Vec<u8>> for Incoming {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}

/// A document someone may read, ready to be read in parts.
pub struct OpenFile {
    pub filename: String,
    pub media: String,
    pub sha256: String,
    pub size: u64,
    held: Held,
}

enum Held {
    Store(BlobHash),
    /// A record from before the file store.
    Ledger(Vec<u8>),
}

impl LibraryService {
    pub fn new(graph: Arc<dyn Graph>, work: Arc<dyn ProjectWork>, blobs: Arc<dyn BlobStore>) -> Self {
        Self { graph, work, blobs, tiles: TileCache::default(), rooms: Rooms::default() }
    }

    /// Begin to send a file in pieces.
    pub fn begin_transfer(&self, p: &Principal, size: u64) -> SesResult<TransferDto> {
        store::check_size(size).map_err(invalid)?;
        let id = self.blobs.begin(&p.person.to_string(), size)?;
        Ok(TransferDto { id: id.to_string(), size, held: 0 })
    }

    pub fn transfer(&self, p: &Principal, id: UploadId) -> SesResult<TransferDto> {
        let state = self.blobs.upload(id)?;
        if state.owner != p.person.to_string() {
            return Err(SesError::NotFound("That upload is not here".into()));
        }
        Ok(TransferDto { id: id.to_string(), size: state.size, held: state.held })
    }

    pub fn append_transfer(&self, p: &Principal, id: UploadId, offset: u64, piece: &[u8]) -> SesResult<TransferDto> {
        self.transfer(p, id)?;
        let state = self.blobs.append(id, offset, piece)?;
        Ok(TransferDto { id: id.to_string(), size: state.size, held: state.held })
    }

    pub fn cancel_transfer(&self, p: &Principal, id: UploadId) -> SesResult<()> {
        match self.transfer(p, id) {
            // Gone already, or never theirs: the same answer either way.
            Err(SesError::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
            Ok(_) => self.blobs.cancel(id),
        }
    }

    /// Put the bytes in the file store. Nothing in the ledger names them
    /// yet, so a stop here leaves a file nobody uses and loses nothing.
    /// Never call this with the graph's command lock held: a large file
    /// would hold up everybody's saves.
    fn store_bytes(&self, p: &Principal, from: Incoming) -> SesResult<StoredBlob> {
        match from {
            Incoming::Bytes(bytes) => {
                store::check_size(bytes.len() as u64).map_err(invalid)?;
                self.blobs.put(&p.person.to_string(), &bytes)
            }
            Incoming::Transfer(id) => {
                self.transfer(p, id)?;
                self.blobs.finish(id)
            }
        }
    }

    pub fn upload_to_project(
        &self,
        p: &Principal,
        project: NodeRef,
        meta: &UploadMeta,
        from: impl Into<Incoming>,
    ) -> SesResult<ProjectFile> {
        self.work_project(p, project)?;
        let named = Named::of(meta)?;
        store::tags_of(&meta.file_tags).map_err(invalid)?;
        store::clean_note(&meta.note).map_err(invalid)?;
        let stored = self.store_bytes(p, from.into())?;
        let _lock = self.graph.command();
        let doc = self.ensure_doc(p, named, stored)?;
        let id = self.write_filing(project, doc, &meta.file_tags, &meta.note, None)?;
        drop(_lock);
        self.file_dto(p, id)
    }

    /// Add a document to the office catalog. It is shared, so any project can file it.
    pub fn upload_shared(
        &self,
        p: &Principal,
        meta: &UploadMeta,
        from: impl Into<Incoming>,
    ) -> SesResult<DocDto> {
        if !Self::can_keep(p) {
            return Err(SesError::Forbidden(
                "Only an engineer, drafter, or admin can add a catalog document".into(),
            ));
        }
        let named = Named { shared: true, ..Named::of(meta)? };
        let stored = self.store_bytes(p, from.into())?;
        let _lock = self.graph.command();
        let doc = self.ensure_doc(p, named, stored)?;
        drop(_lock);
        self.doc_dto(p, doc)
    }

    pub fn file_on(
        &self,
        p: &Principal,
        project: NodeRef,
        body: &FileOn,
    ) -> SesResult<ProjectFile> {
        self.work_project(p, project)?;
        self.require_doc(p, body.doc)?;
        let _lock = self.graph.command();
        let id = self.write_filing(project, body.doc, &body.tags, &body.note, None)?;
        drop(_lock);
        self.file_dto(p, id)
    }

    pub fn files_of(
        &self,
        p: &Principal,
        project: NodeRef,
        query: &str,
        tags: &str,
    ) -> SesResult<FileList> {
        let access = self.read_project(p, project)?;
        let need = store::wanted_tags(tags);
        let mut files = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::FILED))? {
            let Some(filing) = edge.role("filing") else {
                continue;
            };
            let Ok(file) = self.file_dto(p, filing) else {
                continue;
            };
            let hay = format!(
                "{} {} {} {} {}",
                file.doc.title,
                file.doc.filename,
                file.note,
                file.doc.tags.join(" "),
                file.tags.join(" ")
            );
            let have: Vec<String> = file
                .doc
                .tags
                .iter()
                .chain(file.tags.iter())
                .cloned()
                .collect();
            if query_matches(&hay, query) && tags_match(&have, &need) {
                files.push(file);
            }
        }
        files.sort_by(|a, b| {
            a.doc
                .title
                .to_lowercase()
                .cmp(&b.doc.title.to_lowercase())
                .then(a.filing.cmp(&b.filing))
        });
        Ok(FileList {
            can_work: access.work,
            files,
        })
    }

    pub fn filing(&self, p: &Principal, id: NodeRef) -> SesResult<ProjectFile> {
        let project = self.filing_project(id)?;
        self.read_project(p, project)?;
        self.file_dto(p, id)
    }

    pub fn update_filing(
        &self,
        p: &Principal,
        id: NodeRef,
        version: u64,
        draft: &FilingDraft,
    ) -> SesResult<ProjectFile> {
        let project = self.filing_project(id)?;
        self.work_project(p, project)?;
        let doc = self
            .graph
            .follow(&id, kinds::FILED, "doc")?
            .ok_or_else(|| SesError::NotFound("That filing has no document".into()))?;
        let _lock = self.graph.command();
        self.write_filing(project, doc, &draft.tags, &draft.note, Some(version))?;
        drop(_lock);
        self.file_dto(p, id)
    }

    pub fn unfile(&self, p: &Principal, id: NodeRef, version: Option<u64>) -> SesResult<()> {
        let project = self.filing_project(id)?;
        self.work_project(p, project)?;
        let _lock = self.graph.command();
        if self.has_marks(id)? {
            return Err(SesError::Conflict("People have marked up this file. Remove the marks first.".into()));
        }
        let mut ops = Vec::new();
        if let Some(version) = version {
            ops.push(Op::Expect { node: id, version });
        }
        ops.extend(self.drop_node(id)?);
        self.graph.apply(ops)?;
        drop(_lock);
        Ok(())
    }

    pub fn docs(&self, p: &Principal, query: &str) -> SesResult<Vec<DocDto>> {
        let mut out = Vec::new();
        for (id, node) in self.graph.list_records::<DocNode>(spaces::LIBRARY_DOC)? {
            if !self.can_read_loaded(p, id, &node)? {
                continue;
            }
            let hay = format!("{} {} {}", node.title, node.filename, node.tags.join(" "));
            if !query_matches(&hay, query) {
                continue;
            }
            out.push(self.doc_from(p, id, &node)?);
        }
        out.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        Ok(out)
    }

    pub fn doc(&self, p: &Principal, id: NodeRef) -> SesResult<DocDto> {
        self.doc_dto(p, id)
    }

    pub fn update_doc(
        &self,
        p: &Principal,
        id: NodeRef,
        version: u64,
        draft: &DocDraft,
    ) -> SesResult<DocDto> {
        let mut node = self.require_doc(p, id)?;
        if !self.can_edit(p, id, &node)? {
            return Err(SesError::Forbidden(
                "You cannot change this document".into(),
            ));
        }
        node.title = store::clean_title(&draft.title, &node.filename).map_err(invalid)?;
        node.tags = store::tags_of(&draft.tags).map_err(invalid)?;
        node.shared = draft.shared;
        let _lock = self.graph.command();
        self.graph.apply(vec![
            Op::Expect { node: id, version },
            Op::put_record(id, &node)?,
        ])?;
        drop(_lock);
        self.doc_dto(p, id)
    }

    /// The original, to be read in parts with [`Self::read_part`].
    pub fn open(&self, p: &Principal, id: NodeRef) -> SesResult<OpenFile> {
        let doc = self.require_doc(p, id)?;
        let held = self.held(self.blob_of(id)?)?;
        Ok(OpenFile {
            filename: doc.filename,
            media: doc.media,
            sha256: doc.sha256,
            size: doc.byte_len,
            held,
        })
    }

    /// The pages of a PDF, for a screen that draws them in tiles (ADR 0195).
    pub fn sheets(&self, p: &Principal, id: NodeRef) -> SesResult<SheetsDto> {
        self.require_doc(p, id)?;
        let bytes = self.blob_bytes(self.blob_of(id)?)?;
        Ok(SheetsDto {
            pages: sheet_tiles::page_sizes(&bytes).map_err(SesError::Invalid)?,
            tile: sheet_tiles::TILE,
            dpi: (0..sheet_tiles::LEVELS).map(sheet_tiles::dpi).collect(),
        })
    }

    /// One tile of a page as a PNG. Who may read is asked every time, also
    /// for a tile already drawn.
    pub fn tile(&self, p: &Principal, id: NodeRef, page: u32, level: u32, at: [u32; 2]) -> SesResult<Arc<Vec<u8>>> {
        self.require_doc(p, id)?;
        let blob = self.blob_of(id)?;
        self.tiles.tile(blob, page, level, at, || self.blob_bytes(blob))
    }

    pub(super) fn blob_of(&self, doc: NodeRef) -> SesResult<NodeRef> {
        self.graph
            .follow(&doc, kinds::STORES, "blob")?
            .ok_or_else(|| SesError::NotFound("That document has no file".into()))
    }

    /// The whole file at once, for the reader that draws it.
    pub(super) fn blob_bytes(&self, blob: NodeRef) -> SesResult<Vec<u8>> {
        match self.held(blob)? {
            Held::Store(hash) => self.blobs.read_all(&hash),
            Held::Ledger(bytes) => Ok(bytes),
        }
    }

    fn held(&self, blob: NodeRef) -> SesResult<Held> {
        let stored: BlobNode = self
            .graph
            .get_record(&blob)?
            .ok_or_else(|| SesError::NotFound("That document has no file".into()))?;
        Ok(match stored.bytes {
            Some(bytes) => Held::Ledger(bytes),
            None => Held::Store(stored.sha256.parse()?),
        })
    }

    /// `len` bytes from `offset`, fewer at the end.
    pub fn read_part(&self, file: &OpenFile, offset: u64, len: u64) -> SesResult<Vec<u8>> {
        match &file.held {
            Held::Store(hash) => self.blobs.read(hash, offset, len),
            Held::Ledger(bytes) => {
                let from = offset.min(bytes.len() as u64);
                let to = offset.saturating_add(len).min(bytes.len() as u64);
                Ok(bytes[from as usize..to as usize].to_vec())
            }
        }
    }

    pub fn products_of_doc(&self, p: &Principal, doc: NodeRef) -> SesResult<Vec<CatalogProduct>> {
        self.require_doc(p, doc)?;
        self.products_on_doc(doc)
    }

    pub fn products_for_project(
        &self,
        p: &Principal,
        project: NodeRef,
    ) -> SesResult<Vec<CatalogProduct>> {
        self.read_project(p, project)?;
        self.products_on(project)
    }

    pub fn create_product(
        &self,
        p: &Principal,
        doc: NodeRef,
        body: &ProductBody,
    ) -> SesResult<CatalogProduct> {
        let node = self.require_doc(p, doc)?;
        if !self.can_edit(p, doc, &node)? {
            return Err(SesError::Forbidden(
                "You cannot add a product to this document".into(),
            ));
        }
        let (designation, page, kind, quantities) = self.cleaned(body)?;
        let id = store::product_id(doc, &designation);
        if self.graph.version(&id)? != 0 {
            return Err(SesError::Conflict(format!(
                "\"{designation}\" is already on this document"
            )));
        }
        self.write_product(id, doc, &designation, &page, &kind, &quantities, Some(0))?;
        self.product_of(id)
    }

    pub fn update_product(
        &self,
        p: &Principal,
        id: NodeRef,
        version: u64,
        body: &ProductBody,
    ) -> SesResult<CatalogProduct> {
        let existing = self.product_node(id)?;
        let doc = self.product_doc(id)?;
        let node = self.require_doc(p, doc)?;
        if !self.can_edit(p, doc, &node)? {
            return Err(SesError::Forbidden("You cannot change this product".into()));
        }
        let (designation, page, kind, quantities) = self.cleaned(body)?;
        if designation != existing.designation {
            return Err(SesError::Invalid(
                "To rename a product, add the new name and remove this one".into(),
            ));
        }
        self.write_product(
            id,
            doc,
            &designation,
            &page,
            &kind,
            &quantities,
            Some(version),
        )?;
        self.product_of(id)
    }

    pub fn delete_product(
        &self,
        p: &Principal,
        id: NodeRef,
        version: Option<u64>,
    ) -> SesResult<()> {
        let doc = self.product_doc(id)?;
        let node = self.require_doc(p, doc)?;
        if !self.can_edit(p, doc, &node)? {
            return Err(SesError::Forbidden("You cannot remove this product".into()));
        }
        let _lock = self.graph.command();
        let mut ops = Vec::new();
        if let Some(version) = version {
            ops.push(Op::Expect { node: id, version });
        }
        for edge in self.graph.edges_at(&id, Some(kinds::VALUE_OF))? {
            if let Some(value) = edge.role("value") {
                ops.extend(self.drop_node(value)?);
            }
        }
        ops.extend(self.drop_node(id)?);
        self.graph.apply(ops)?;
        Ok(())
    }

    pub fn sizing(&self, p: &Principal, thing: NodeRef) -> SesResult<Option<SizingDto>> {
        let project = self.project_of(thing)?;
        self.read_project(p, project)?;
        self.sizing_dto(thing)
    }

    pub fn set_sizing(
        &self,
        p: &Principal,
        thing: NodeRef,
        product: NodeRef,
        version: u64,
    ) -> SesResult<SizingDto> {
        let project = self.project_of(thing)?;
        self.work_project(p, project)?;
        let chosen = self.product_of(product)?;
        self.require_doc(p, chosen.document)?;
        let id = store::use_id(thing);
        let _lock = self.graph.command();
        let edge = store::edge(
            kinds::SIZES,
            &[("use", id), ("thing", thing), ("product", product)],
        );
        let existing = self.graph.edges_at(&id, Some(kinds::SIZES))?;
        let mut ops = vec![
            Op::Expect { node: id, version },
            Op::put_record(
                id,
                &UseNode {
                    chosen_at: now_ms(),
                },
            )?,
        ];
        ops.extend(store::relink(&existing, edge));
        self.graph.apply(ops)?;
        drop(_lock);
        self.sizing_dto(thing)?
            .ok_or_else(|| SesError::Internal("the sizing was not stored".into()))
    }

    pub fn clear_sizing(&self, p: &Principal, thing: NodeRef, version: u64) -> SesResult<()> {
        let project = self.project_of(thing)?;
        self.work_project(p, project)?;
        let id = store::use_id(thing);
        if self.graph.version(&id)? == 0 {
            return Ok(());
        }
        let _lock = self.graph.command();
        let mut ops = vec![Op::Expect { node: id, version }];
        ops.extend(self.drop_node(id)?);
        self.graph.apply(ops)?;
        Ok(())
    }

    /// The record of a stored file, and its document. Quick: the bytes are
    /// in the store already.
    fn ensure_doc(&self, p: &Principal, named: Named, stored: StoredBlob) -> SesResult<NodeRef> {
        let Named { title, filename, media, tags, shared } = named;
        let sha = stored.hash.to_string();
        let blob = store::blob_id(&sha);
        if self.graph.version(&blob)? == 0 {
            self.graph.apply(vec![Op::put_record(
                blob,
                &BlobNode {
                    sha256: sha.clone(),
                    media: media.clone(),
                    bytes: None,
                    size: Some(stored.size),
                },
            )?])?;
        }
        let doc = store::doc_id(&sha);
        if self.graph.version(&doc)? == 0 {
            let node = DocNode {
                title,
                filename,
                media,
                byte_len: stored.size,
                sha256: sha,
                shared,
                tags,
                added_at: now_ms(),
            };
            let stores = store::edge(kinds::STORES, &[("doc", doc), ("blob", blob)]);
            let added = store::edge(kinds::ADDED, &[("doc", doc), ("person", p.person)]);
            if let Err(err) = self.graph.apply(vec![
                Op::Expect {
                    node: doc,
                    version: 0,
                },
                Op::put_record(doc, &node)?,
                Op::LinkAs(stores),
                Op::LinkAs(added),
            ]) {
                if self.graph.version(&doc)? == 0 {
                    return Err(err.into());
                }
            } else {
                return Ok(doc);
            }
        }
        if !self.can_read_doc(p, doc)? {
            return Err(SesError::Conflict(
                "This file is already stored for another project. Ask for it to be shared.".into(),
            ));
        }
        Ok(doc)
    }

    /// Create the filing, or replace its tags and note. A blank replace of
    /// one that already exists leaves it (filing the same document again).
    fn write_filing(
        &self,
        project: NodeRef,
        doc: NodeRef,
        tags: &str,
        note: &str,
        expect: Option<u64>,
    ) -> SesResult<NodeRef> {
        let tags = store::tags_of(tags).map_err(invalid)?;
        let note = store::clean_note(note).map_err(invalid)?;
        let id = store::filing_id(project, doc);
        let version = self.graph.version(&id)?;
        if version != 0 && expect.is_none() && tags.is_empty() && note.is_empty() {
            return Ok(id);
        }
        let filed_at = if version == 0 {
            now_ms()
        } else {
            self.graph
                .get_record::<FilingNode>(&id)?
                .map(|n| n.filed_at)
                .unwrap_or_else(now_ms)
        };
        let node = FilingNode {
            tags,
            note,
            filed_at,
        };
        let mut ops = Vec::new();
        if let Some(version) = expect {
            ops.push(Op::Expect { node: id, version });
        } else if version == 0 {
            ops.push(Op::Expect {
                node: id,
                version: 0,
            });
        }
        ops.push(Op::put_record(id, &node)?);
        if version == 0 {
            ops.push(Op::LinkAs(store::edge(
                kinds::FILED,
                &[("filing", id), ("project", project), ("doc", doc)],
            )));
        }
        if let Err(err) = self.graph.apply(ops) {
            if version == 0 && self.graph.version(&id)? > 0 {
                return Ok(id);
            }
            return Err(err.into());
        }
        Ok(id)
    }

    fn write_product(
        &self,
        id: NodeRef,
        doc: NodeRef,
        designation: &str,
        page: &str,
        kind: &str,
        quantities: &[QuantityInput],
        expect: Option<u64>,
    ) -> SesResult<()> {
        let _lock = self.graph.command();
        let mut ops = Vec::new();
        if let Some(version) = expect {
            ops.push(Op::Expect { node: id, version });
        }
        ops.push(Op::put_record(
            id,
            &ProductNode {
                designation: designation.to_string(),
                page: page.to_string(),
            },
        )?);
        let states = self.graph.edges_at(&id, Some(kinds::STATES))?;
        ops.extend(store::relink(
            &states,
            store::edge(kinds::STATES, &[("product", id), ("doc", doc)]),
        ));
        let kinds_now = self.graph.edges_at(&id, Some(kinds::IS_KIND))?;
        if kind.is_empty() {
            ops.extend(store::unlink_all(&kinds_now));
        } else {
            let kind_id = store::kind_node(kind);
            if self.graph.get(&kind_id)?.is_none() {
                return Err(SesError::Invalid(format!(
                    "No kind \"{kind}\" in the library"
                )));
            }
            ops.extend(store::relink(
                &kinds_now,
                store::edge_attr(
                    kinds::IS_KIND,
                    &[("product", id), ("kind", kind_id)],
                    "path",
                    kind,
                ),
            ));
        }
        let want: HashSet<NodeRef> = quantities
            .iter()
            .map(|q| store::value_id(id, &q.name))
            .collect();
        for edge in self.graph.edges_at(&id, Some(kinds::VALUE_OF))? {
            if let Some(value) = edge.role("value") {
                if !want.contains(&value) {
                    ops.extend(self.drop_node(value)?);
                }
            }
        }
        for q in quantities {
            let value = store::value_id(id, &q.name);
            ops.push(Op::put_record(
                value,
                &ValueNode {
                    name: q.name.clone(),
                    amount: q.amount.clone(),
                    unit: q.unit.clone(),
                },
            )?);
            ops.push(Op::LinkAs(store::edge(
                kinds::VALUE_OF,
                &[("value", value), ("product", id)],
            )));
        }
        self.graph.apply(ops)?;
        Ok(())
    }

    fn cleaned(
        &self,
        body: &ProductBody,
    ) -> SesResult<(String, String, String, Vec<QuantityInput>)> {
        Ok((
            store::clean_designation(&body.designation).map_err(invalid)?,
            store::clean_page(&body.page).map_err(invalid)?,
            store::clean_kind(&body.kind).map_err(invalid)?,
            store::clean_quantities(&body.quantities).map_err(invalid)?,
        ))
    }

    fn products_on(&self, project: NodeRef) -> SesResult<Vec<CatalogProduct>> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for edge in self.graph.edges_at(&project, Some(kinds::FILED))? {
            let Some(doc) = edge.role("doc") else {
                continue;
            };
            for product in self.products_on_doc(doc)? {
                if seen.insert(product.id) {
                    out.push(product);
                }
            }
        }
        out.sort_by(|a, b| {
            a.designation
                .to_lowercase()
                .cmp(&b.designation.to_lowercase())
        });
        Ok(out)
    }

    fn products_on_doc(&self, doc: NodeRef) -> SesResult<Vec<CatalogProduct>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&doc, Some(kinds::STATES))? {
            if let Some(id) = edge.role("product") {
                out.push(self.product_of(id)?);
            }
        }
        out.sort_by(|a, b| {
            a.designation
                .to_lowercase()
                .cmp(&b.designation.to_lowercase())
        });
        Ok(out)
    }

    fn product_of(&self, id: NodeRef) -> SesResult<CatalogProduct> {
        let node = self.product_node(id)?;
        let doc = self.product_doc(id)?;
        let kind = self
            .graph
            .edges_at(&id, Some(kinds::IS_KIND))?
            .into_iter()
            .find_map(|e| e.attr("path").map(str::to_string))
            .unwrap_or_default();
        let mut quantities = Vec::new();
        for edge in self.graph.edges_at(&id, Some(kinds::VALUE_OF))? {
            let Some(value) = edge.role("value") else {
                continue;
            };
            let Some(node) = self.graph.get_record::<ValueNode>(&value)? else {
                continue;
            };
            quantities.push(CatalogQuantity {
                name: node.name,
                amount: node.amount,
                unit: node.unit,
            });
        }
        quantities.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(CatalogProduct {
            id,
            version: self.graph.version(&id)?,
            document: doc,
            designation: node.designation,
            page: node.page,
            kind,
            quantities,
        })
    }

    fn sizing_dto(&self, thing: NodeRef) -> SesResult<Option<SizingDto>> {
        let id = store::use_id(thing);
        if self.graph.version(&id)? == 0 {
            return Ok(None);
        }
        let Some(product) = self.graph.follow(&id, kinds::SIZES, "product")? else {
            return Ok(None);
        };
        let product = self.product_of(product)?;
        let doc = self.load_doc(product.document)?;
        Ok(Some(SizingDto {
            version: self.graph.version(&id)?,
            title: doc.title,
            filename: doc.filename,
            product,
        }))
    }

    fn file_dto(&self, p: &Principal, filing: NodeRef) -> SesResult<ProjectFile> {
        let node: FilingNode = self
            .graph
            .get_record(&filing)?
            .ok_or_else(|| SesError::NotFound("No such filing".into()))?;
        let doc = self
            .graph
            .follow(&filing, kinds::FILED, "doc")?
            .ok_or_else(|| SesError::NotFound("That filing has no document".into()))?;
        Ok(ProjectFile {
            filing,
            version: self.graph.version(&filing)?,
            tags: node.tags,
            note: node.note,
            doc: self.doc_dto(p, doc)?,
        })
    }

    fn doc_dto(&self, p: &Principal, id: NodeRef) -> SesResult<DocDto> {
        let node = self.require_doc(p, id)?;
        self.doc_from(p, id, &node)
    }

    fn doc_from(&self, p: &Principal, id: NodeRef, node: &DocNode) -> SesResult<DocDto> {
        Ok(DocDto {
            id,
            version: self.graph.version(&id)?,
            title: node.title.clone(),
            filename: node.filename.clone(),
            media: node.media.clone(),
            byte_len: node.byte_len,
            sha256: node.sha256.clone(),
            shared: node.shared,
            tags: node.tags.clone(),
            can_edit: self.can_edit(p, id, node)?,
        })
    }

    pub(super) fn read_project(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess> {
        let access = self.work.access(p, project)?;
        if access.read {
            Ok(access)
        } else {
            Err(SesError::Forbidden("You are not on this project".into()))
        }
    }

    fn work_project(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess> {
        let access = self.read_project(p, project)?;
        if access.work {
            Ok(access)
        } else {
            Err(SesError::Forbidden(
                "Only members of this project can do that".into(),
            ))
        }
    }

    fn can_keep(p: &Principal) -> bool {
        p.has_any(&[Role::Admin, Role::Engineer, Role::Drafter])
    }

    fn load_doc(&self, id: NodeRef) -> SesResult<DocNode> {
        if id.space != spaces::LIBRARY_DOC.id {
            return Err(SesError::NotFound("No such document".into()));
        }
        self.graph
            .get_record(&id)?
            .ok_or_else(|| SesError::NotFound("No such document".into()))
    }

    fn require_doc(&self, p: &Principal, id: NodeRef) -> SesResult<DocNode> {
        let node = self.load_doc(id)?;
        if self.can_read_loaded(p, id, &node)? {
            Ok(node)
        } else {
            Err(SesError::NotFound("No such document".into()))
        }
    }

    fn can_read_doc(&self, p: &Principal, id: NodeRef) -> SesResult<bool> {
        let Some(node) = self.graph.get_record::<DocNode>(&id)? else {
            return Ok(false);
        };
        self.can_read_loaded(p, id, &node)
    }

    fn can_read_loaded(&self, p: &Principal, id: NodeRef, doc: &DocNode) -> SesResult<bool> {
        if p.is_admin() || doc.shared {
            return Ok(true);
        }
        if self.added_by(id)? == Some(p.person) {
            return Ok(true);
        }
        for project in self.projects_of(id)? {
            if self.work.access(p, project)?.read {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn can_edit(&self, p: &Principal, id: NodeRef, doc: &DocNode) -> SesResult<bool> {
        if p.is_admin() {
            return Ok(true);
        }
        if !self.can_read_loaded(p, id, doc)? {
            return Ok(false);
        }
        if self.added_by(id)? == Some(p.person) {
            return Ok(true);
        }
        if doc.shared && Self::can_keep(p) {
            return Ok(true);
        }
        for project in self.projects_of(id)? {
            if self.work.access(p, project)?.work {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn added_by(&self, doc: NodeRef) -> SesResult<Option<NodeRef>> {
        Ok(self.graph.follow(&doc, kinds::ADDED, "person")?)
    }

    fn projects_of(&self, doc: NodeRef) -> SesResult<Vec<NodeRef>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&doc, Some(kinds::FILED))? {
            if let Some(project) = edge.role("project") {
                out.push(project);
            }
        }
        Ok(out)
    }

    pub(super) fn filing_project(&self, id: NodeRef) -> SesResult<NodeRef> {
        if id.space != spaces::LIBRARY_FILING.id {
            return Err(SesError::NotFound("No such filing".into()));
        }
        self.graph
            .follow(&id, kinds::FILED, "project")?
            .ok_or_else(|| SesError::NotFound("No such filing".into()))
    }

    fn product_node(&self, id: NodeRef) -> SesResult<ProductNode> {
        if id.space != spaces::CATALOG_PRODUCT.id {
            return Err(SesError::NotFound("No such product".into()));
        }
        self.graph
            .get_record(&id)?
            .ok_or_else(|| SesError::NotFound("No such product".into()))
    }

    fn product_doc(&self, id: NodeRef) -> SesResult<NodeRef> {
        self.graph
            .follow(&id, kinds::STATES, "doc")?
            .ok_or_else(|| SesError::NotFound("That product has no document".into()))
    }

    fn project_of(&self, thing: NodeRef) -> SesResult<NodeRef> {
        if thing.space != spaces::SYSTEM_THING.id {
            return Err(SesError::NotFound("That is not part of a project".into()));
        }
        self.graph
            .follow(&thing, kinds::SYSTEM_HAS, "project")?
            .ok_or_else(|| SesError::NotFound("That thing is not in a project".into()))
    }

    fn drop_node(&self, node: NodeRef) -> SesResult<Vec<Op>> {
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&node, None)?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        if self.graph.version(&node)? != 0 {
            ops.push(Op::Delete { node });
        }
        Ok(ops)
    }

}

impl CatalogRead for LibraryService {
    fn products_for(&self, project: NodeRef) -> SesResult<Vec<CatalogProduct>> {
        self.products_on(project)
    }

    fn sizing_of(&self, thing: NodeRef) -> SesResult<Option<CatalogProduct>> {
        Ok(self.sizing_dto(thing)?.map(|s| s.product))
    }
}

fn invalid(message: String) -> SesError {
    SesError::Invalid(message)
}

/// Other suites keep the files they are handed here (a drawing set read
/// into finds shows in the project's files too).
/// What a new document is called, checked before its bytes are taken in.
struct Named {
    title: String,
    filename: String,
    media: String,
    tags: Vec<String>,
    shared: bool,
}

impl Named {
    fn of(meta: &UploadMeta) -> SesResult<Self> {
        let filename = store::clean_filename(&meta.filename);
        Ok(Self {
            title: store::clean_title(&meta.title, &filename).map_err(invalid)?,
            media: store::clean_media(&meta.media),
            tags: store::tags_of(&meta.tags).map_err(invalid)?,
            shared: meta.shared,
            filename,
        })
    }
}

impl ses_ports::ProjectFiles for LibraryService {
    fn keep(
        &self,
        p: &Principal,
        project: NodeRef,
        filename: &str,
        media: &str,
        tags: &[String],
        bytes: Vec<u8>,
    ) -> SesResult<ses_ports::KeptFile> {
        let tags = tags.join(", ");
        let meta = UploadMeta {
            filename: filename.to_string(),
            title: String::new(),
            media: media.to_string(),
            shared: false,
            tags: tags.clone(),
            file_tags: tags,
            note: String::new(),
        };
        let f = self.upload_to_project(p, project, &meta, bytes)?;
        Ok(ses_ports::KeptFile {
            doc: f.doc.id,
            filing: f.filing,
        })
    }

    fn bytes(&self, p: &Principal, _project: NodeRef, doc: NodeRef) -> SesResult<Vec<u8>> {
        let file = self.open(p, doc)?;
        self.read_part(&file, 0, file.size)
    }

    fn about(&self, p: &Principal, _project: NodeRef, doc: NodeRef) -> SesResult<ses_ports::FileAbout> {
        let OpenFile { filename, media, size, sha256, .. } = self.open(p, doc)?;
        Ok(ses_ports::FileAbout { filename, media, size, sha256 })
    }

    fn part(&self, p: &Principal, _project: NodeRef, doc: NodeRef, offset: u64, len: u64) -> SesResult<Vec<u8>> {
        self.read_part(&self.open(p, doc)?, offset, len)
    }
}
