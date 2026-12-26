//! Who may file a document, and what a save is allowed to change.
//!
//! Bytes are stored once. A project's copy of a document is a filing, fixed
//! to one edition. A private document is visible only to projects that file
//! it, to the person who added it, and to an admin. A shared document is the
//! office catalog: any project may copy it, and library keepers change it.

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use ses_plan_read::tiles as sheet_tiles;
use ses_ports::cite::{Citations, NoCitations};
use ses_ports::blobs::{BlobHash, BlobStore, StoredBlob, UploadId};
use ses_ports::{
    PersonDirectory,
    CatalogProduct, CatalogQuantity, CatalogRead, Graph, GraphExt, NodeRef,
    Op, Principal, ProjectAccess, ProjectWork, SesError, SesResult, now_ms, spaces,
};

use super::editions::{Edition, Label, fix, load};
use super::holds::Holds;
use super::live::Rooms;
use super::readings::Readings;
use super::store::{self, BlobNode, DocNode, FilingNode, PartNode, ProductNode, Stored, UseNode, ValueNode};
use super::in_pdf::InPdfs;
use super::tiles::TileCache;
use crate::dto::*;
use crate::filetype;
use crate::filter::{query_matches, tags_match};
use crate::kinds;

pub struct LibraryService {
    pub(super) graph: Arc<dyn Graph>,
    pub(super) work: Arc<dyn ProjectWork>,
    pub(super) citations: Arc<dyn Citations>,
    /// Who a submittal is from. May be blank.
    pub(super) firm: String,
    blobs: Arc<dyn BlobStore>,
    pub(super) tiles: TileCache,
    pub(super) rooms: Rooms,
    pub(super) in_pdfs: InPdfs,
    pub(super) pairs: super::forward::Pairs,
    pub(super) people: Option<Arc<dyn PersonDirectory>>,
    pub(super) holds: Holds,
    /// What was read out of the files. Unset: nothing reads them here.
    pub(super) readings: OnceLock<Arc<Readings>>,
}

/// Where the bytes of a new file come from.
pub enum Incoming {
    Bytes(Vec<u8>),
    /// Sent in pieces before, with [`LibraryService::append_transfer`].
    Transfer(UploadId),
    /// Several files that only work together, sent in pieces before: where
    /// each sits, and its upload. The main one is first.
    Set(Vec<(String, UploadId)>),
}

impl From<Vec<u8>> for Incoming {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}

/// A file someone may read, ready to be read in parts.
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
        Self { graph, work, citations: Arc::new(NoCitations), firm: String::new(), blobs, tiles: TileCache::default(), rooms: Rooms::default(), holds: Holds::default(), in_pdfs: InPdfs::default(), pairs: Default::default(), people: None, readings: OnceLock::new() }
    }

    /// Who names which documents.
    pub fn with_citations(self, citations: Arc<dyn Citations>) -> Self {
        Self { citations, ..self }
    }

    /// The office's name, for what it gives out.
    pub fn with_firm(self, firm: String) -> Self {
        Self { firm, ..self }
    }

    /// Who people are by name, for the marks in a PDF someone saves.
    pub fn with_people(self, people: Arc<dyn PersonDirectory>) -> Self {
        Self { people: Some(people), ..self }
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
    pub(super) fn store_bytes(&self, p: &Principal, filename: &str, from: Incoming) -> SesResult<Stored> {
        let main = match from {
            Incoming::Bytes(bytes) => {
                store::check_size(bytes.len() as u64).map_err(invalid)?;
                self.blobs.put(&p.person.to_string(), &bytes)?
            }
            Incoming::Transfer(id) => self.finish_transfer(p, id)?,
            Incoming::Set(files) => {
                let stored = self.store_set(p, &files)?;
                self.read_soon(&stored);
                return Ok(stored);
            }
        };
        let stored = Stored { media: self.type_of(filename, &main)?, main, set: Vec::new() };
        self.read_soon(&stored);
        Ok(stored)
    }

    fn store_set(&self, p: &Principal, files: &[(String, UploadId)]) -> SesResult<Stored> {
        let paths = store::clean_paths(files.iter().map(|(path, _)| path.as_str())).map_err(invalid)?;
        // All that can be refused before any upload is used up.
        for (path, (_, id)) in paths.iter().zip(files) {
            let state = self.transfer(p, *id)?;
            if state.held != state.size {
                return Err(SesError::Conflict(format!("{path} has not arrived whole")));
            }
        }
        let mut set = Vec::with_capacity(paths.len());
        for (path, (_, id)) in paths.into_iter().zip(files) {
            let blob = self.finish_transfer(p, *id)?;
            set.push(PartNode { media: self.type_of(&path, &blob)?, path, byte_len: blob.size, sha256: blob.hash.to_string() });
        }
        let main = set.first().ok_or_else(|| invalid("Choose a file".into()))?;
        let (sha256, size, media) = (main.sha256.clone(), main.byte_len, main.media.clone());
        // A set of one is a file.
        Stored::of(&sha256, size, &media, &(set.len() > 1).then_some(set))
    }

    fn finish_transfer(&self, p: &Principal, id: UploadId) -> SesResult<StoredBlob> {
        self.transfer(p, id)?;
        self.blobs.finish(id)
    }

    /// The media type, read from the stored file.
    fn type_of(&self, filename: &str, blob: &StoredBlob) -> SesResult<String> {
        let head = self.blobs.read(&blob.hash, 0, filetype::HEAD)?;
        let tail = self.blobs.read(&blob.hash, blob.size.saturating_sub(filetype::TAIL), filetype::TAIL)?;
        Ok(filetype::detect(filename, &head, &tail).to_string())
    }

    pub fn upload_to_project(
        &self,
        p: &Principal,
        project: NodeRef,
        meta: &UploadMeta,
        from: impl Into<Incoming>,
    ) -> SesResult<ProjectFile> {
        let id = self.take_in(p, project, meta, from.into())?.0;
        self.file_dto(p, id)
    }

    /// Store a file and file it. Answers the filing and the edition that is
    /// this file.
    fn take_in(&self, p: &Principal, project: NodeRef, meta: &UploadMeta, from: Incoming) -> SesResult<(NodeRef, Edition)> {
        self.work_project(p, project)?;
        if meta.shared {
            keeper(p)?;
        }
        let named = Named::of(meta)?;
        store::tags_of(&meta.file_tags).map_err(invalid)?;
        store::clean_note(&meta.note).map_err(invalid)?;
        let folder = store::clean_folder(&meta.folder).map_err(invalid)?;
        let stored = self.store_bytes(p, &named.label.filename, from)?;
        let _lock = self.graph.command();
        let edition = self.ensure_doc(p, project, named, stored)?;
        let id = self.write_filing(project, &edition, &meta.file_tags, &meta.note, &folder, None)?;
        Ok((id, edition))
    }

    /// Add a document to the office catalog. It is shared, so any project can file it.
    pub fn upload_shared(
        &self,
        p: &Principal,
        meta: &UploadMeta,
        from: impl Into<Incoming>,
    ) -> SesResult<DocDto> {
        keeper(p)?;
        let named = Named::of(meta)?;
        let stored = self.store_bytes(p, &named.label.filename, from.into())?;
        let _lock = self.graph.command();
        let edition = self.ensure_shared(p, named, stored)?;
        self.doc_dto(p, edition.doc)
    }

    /// Copy library documents to a project, all or none.
    pub fn copy_to_project(&self, p: &Principal, project: NodeRef, body: &CopyTo) -> SesResult<Vec<ProjectFile>> {
        self.work_project(p, project)?;
        if body.docs.is_empty() {
            return Err(SesError::Invalid("Choose a document to copy".into()));
        }
        let node = FilingNode {
            tags: store::tags_of(&body.tags).map_err(invalid)?,
            note: store::clean_note(&body.note).map_err(invalid)?,
            filed_at: now_ms(),
        };
        let folder = store::clean_folder(&body.folder).map_err(invalid)?;
        let _lock = self.graph.command();
        let (mut filings, mut ops) = (Vec::new(), Vec::new());
        for doc in &body.docs {
            self.require_doc(p, *doc)?;
            let id = store::filing_id(project, *doc);
            if filings.contains(&id) {
                continue;
            }
            filings.push(id);
            if self.graph.version(&id)? == 0 {
                ops.extend(self.filing_ops(project, &self.latest(*doc)?, &node, &folder)?);
            }
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        filings.into_iter().map(|id| self.file_dto(p, id)).collect()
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
                "{} {} {} {} {} {}",
                file.folder,
                file.doc.title,
                file.edition.names(),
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
            can_keep: p.keeps_library(),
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
        let _lock = self.graph.command();
        let edition = self.filed_edition(id)?;
        self.write_filing(project, &edition, &draft.tags, &draft.note, "", Some(version))?;
        drop(_lock);
        self.file_dto(p, id)
    }

    /// Put files of a project in a folder, all or none. Which folder a file
    /// is in is on its link to the project, so the filing stays at its
    /// version: what was checked against it is still good.
    pub fn move_files(&self, p: &Principal, project: NodeRef, body: &MoveFiles) -> SesResult<()> {
        self.work_project(p, project)?;
        let to = store::clean_folder(&body.to).map_err(invalid)?;
        let _lock = self.graph.command();
        let mut ops = Vec::new();
        for filing in &body.files {
            if self.filing_project(*filing)? != project {
                return Err(SesError::NotFound("That file is not on this project".into()));
            }
            ops.extend(self.graph.edges_at(filing, Some(kinds::FILED))?.into_iter().map(|edge| Op::UpdateEdge(in_folder(edge, &to))));
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(())
    }

    /// Rename a folder of a project, or put it in another one.
    pub fn move_folder(&self, p: &Principal, project: NodeRef, body: &MoveFolder) -> SesResult<()> {
        self.work_project(p, project)?;
        let from = store::clean_folder(&body.from).map_err(invalid)?;
        let to = store::clean_folder(&body.to).map_err(invalid)?;
        if from.is_empty() {
            return Err(SesError::Invalid("Choose a folder".into()));
        }
        let _lock = self.graph.command();
        let mut ops = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::FILED))? {
            let Some(below) = crate::folder::below(edge.attr(FOLDER).unwrap_or_default(), &from) else { continue };
            let folder = store::clean_folder(&crate::folder::join(&to, below)).map_err(invalid)?;
            ops.push(Op::UpdateEdge(in_folder(edge, &folder)));
        }
        if ops.is_empty() {
            return Err(SesError::NotFound(format!("No file is in \"{from}\"")));
        }
        self.graph.apply(ops)?;
        Ok(())
    }

    pub fn unfile(&self, p: &Principal, id: NodeRef, version: Option<u64>) -> SesResult<()> {
        let project = self.filing_project(id)?;
        self.work_project(p, project)?;
        let _lock = self.graph.command();
        if self.frozen_by(id)?.is_some() {
            return Err(SesError::Conflict("This file is frozen. Unfreeze it first.".into()));
        }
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
            let doc = self.doc_from(p, id, &node)?;
            let hay = format!("{} {} {}", doc.title, doc.edition.names(), doc.tags.join(" "));
            if query_matches(&hay, query) {
                out.push(doc);
            }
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
        if draft.shared != node.shared {
            keeper(p)?;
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

    /// A stored file, to be read in parts with [`Self::read_part`]. `id` is
    /// an edition, a document (its latest edition), or an offer.
    pub fn open(&self, p: &Principal, id: NodeRef) -> SesResult<OpenFile> {
        self.open_part(p, id, 0)
    }

    /// File `n` of a set, counted as [`EditionDto::set`] lists them. The
    /// main file is 0, also of a single file.
    pub fn open_part(&self, p: &Principal, id: NodeRef, n: usize) -> SesResult<OpenFile> {
        let (filename, media, sha256, size, set) = if id.space == spaces::LIBRARY_OFFER.id {
            let o = self.require_offer(p, id)?;
            (o.filename, o.media, o.sha256, o.byte_len, o.set)
        } else {
            let e = self.edition_for(p, id)?.node;
            (e.filename, e.media, e.sha256, e.byte_len, e.set)
        };
        if n == 0 {
            return self.opened(filename, media, sha256, size);
        }
        let part = set.unwrap_or_default().into_iter().nth(n).ok_or_else(|| SesError::NotFound("No such file in this set".into()))?;
        let name = part.path.rsplit('/').next().unwrap_or_default().to_string();
        self.opened(name, part.media, part.sha256, part.byte_len)
    }

    fn opened(&self, filename: String, media: String, sha256: String, size: u64) -> SesResult<OpenFile> {
        let held = self.held(store::blob_id(&sha256))?;
        Ok(OpenFile { filename, media, sha256, size, held })
    }

    /// A stored file by its hash, for its reader. Its record may be about to
    /// be written.
    pub(super) fn open_stored(&self, hash: BlobHash, media: &str, size: u64) -> SesResult<OpenFile> {
        let held = match self.blobs.size(&hash)? {
            Some(_) => Held::Store(hash),
            None => self.held(store::blob_id(&hash.to_string()))?,
        };
        Ok(OpenFile { filename: String::new(), media: media.to_string(), sha256: hash.to_string(), size, held })
    }

    /// The pages of a PDF, for a screen that draws them in tiles (ADR 0195).
    /// `id` is an edition, or a document for its latest one. Anything placed
    /// on a sheet must name the edition: the next one may draw it elsewhere.
    pub fn sheets(&self, p: &Principal, id: NodeRef) -> SesResult<SheetsDto> {
        let bytes = self.blob_bytes(self.blob_for(p, id)?)?;
        Ok(SheetsDto {
            pages: sheet_tiles::page_sizes(&bytes).map_err(SesError::Invalid)?,
            tile: sheet_tiles::TILE,
            dpi: (0..sheet_tiles::LEVELS).map(sheet_tiles::dpi).collect(),
        })
    }

    /// One tile of a page as a PNG. Who may read is asked every time, also
    /// for a tile already drawn. `bare` leaves out the marks that were in the
    /// PDF, for a screen that draws them itself.
    pub fn tile(&self, p: &Principal, id: NodeRef, page: u32, level: u32, at: [u32; 2], bare: bool) -> SesResult<Arc<Vec<u8>>> {
        let blob = self.blob_for(p, id)?;
        self.tiles.tile((blob, bare), page, level, at, || if bare { self.bare_bytes(blob) } else { self.blob_bytes(blob) })
    }

    pub(super) fn blob_for(&self, p: &Principal, id: NodeRef) -> SesResult<NodeRef> {
        Ok(store::blob_id(&self.edition_for(p, id)?.node.sha256))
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
            .ok_or_else(|| SesError::NotFound("The record of that file is missing".into()))?;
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

    /// The products an edition states, or a document's latest edition.
    pub fn products_of(&self, p: &Principal, id: NodeRef) -> SesResult<Vec<CatalogProduct>> {
        self.products_at(self.edition_for(p, id)?.id)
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
        at: NodeRef,
        body: &ProductBody,
    ) -> SesResult<CatalogProduct> {
        let edition = self.edition_for(p, at)?;
        if !self.can_edit_edition(p, &edition)? {
            return Err(SesError::Forbidden(
                "You cannot add a product to this document".into(),
            ));
        }
        let (designation, page, kind, quantities) = self.cleaned(body)?;
        let id = store::product_id(edition.id, &designation);
        let same = |p: &CatalogProduct| p.designation.eq_ignore_ascii_case(&designation);
        if self.products_at(edition.id)?.iter().any(same) {
            return Err(SesError::Conflict(format!(
                "\"{designation}\" is already on this document"
            )));
        }
        self.write_product(id, &edition, &designation, &page, &kind, &quantities, Some(0))?;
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
        let edition = self.edition_for(p, self.stated_at(id)?)?;
        if !self.can_edit_edition(p, &edition)? {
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
            &edition,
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
        let edition = self.edition_for(p, self.stated_at(id)?)?;
        if !self.can_edit_edition(p, &edition)? {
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
        self.edition_for(p, self.stated_at(product)?)?;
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

    /// The steps that record stored files, for those not recorded.
    pub(super) fn blob_ops(&self, stored: &Stored) -> SesResult<Vec<Op>> {
        let mut ops = Vec::new();
        for (sha256, media, size) in stored.files() {
            let id = store::blob_id(&sha256);
            if self.graph.version(&id)? == 0 {
                ops.push(Op::put_record(id, &BlobNode { sha256, media, bytes: None, size: Some(size) })?);
            }
        }
        Ok(ops)
    }

    /// The editions that are this very file, or this very set. One that only
    /// holds the file in a set is something else.
    fn editions_with(&self, stored: &Stored) -> SesResult<Vec<Edition>> {
        let key = stored.key();
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&store::blob_id(&stored.sha256()), Some(kinds::EDITION_STORES))? {
            if let Some(id) = edge.role("edition") {
                let edition = load(self.graph.as_ref(), id)?;
                if edition.node.key() == key {
                    out.push(edition);
                }
            }
        }
        Ok(out)
    }

    /// The edition in the shared library that is this very file.
    pub(super) fn shared_edition(&self, stored: &Stored) -> SesResult<Option<Edition>> {
        for edition in self.editions_with(stored)? {
            if edition.project.is_none() && self.load_doc(edition.doc)?.shared {
                return Ok(Some(edition));
            }
        }
        Ok(None)
    }

    /// The edition of `project` or of the shared library that is this file,
    /// or a new document of the project. Another project that keeps the same
    /// file to itself is not heard of: that is its own document. Quick: the
    /// bytes are in the store already.
    fn ensure_doc(&self, p: &Principal, project: NodeRef, named: Named, stored: Stored) -> SesResult<Edition> {
        let key = stored.key();
        for edition in self.editions_with(&stored)? {
            let here = edition.project.is_none_or(|own| own == project);
            if here && self.graph.version(&store::filing_id(project, edition.doc))? != 0 {
                if named.shared && !self.load_doc(edition.doc)?.shared {
                    return Err(SesError::Conflict("This project has the file already. Share it from there.".into()));
                }
                return Ok(edition);
            }
        }
        if named.shared {
            return self.ensure_shared(p, named, stored);
        }
        if let Some(shared) = self.shared_edition(&stored)? {
            return Ok(shared);
        }
        let id = store::doc_id(Some(project), &key, 0);
        if self.graph.version(&id)? != 0 {
            // Taken off the project before, and back now.
            return load(self.graph.as_ref(), store::edition_id(id, None, &key));
        }
        let Named { title, tags, label, .. } = named;
        self.create_doc(p, id, title, tags, false, label, stored)
    }

    fn ensure_shared(&self, p: &Principal, named: Named, stored: Stored) -> SesResult<Edition> {
        if let Some(shared) = self.shared_edition(&stored)? {
            return Ok(shared);
        }
        let (edition, ops) = self.office_doc(p, named.title, named.tags, named.label, stored)?;
        self.graph.apply(ops)?;
        load(self.graph.as_ref(), edition)
    }

    /// The steps that make a shared document, and its edition.
    pub(super) fn office_doc(&self, p: &Principal, title: String, tags: Vec<String>, label: Label, stored: Stored) -> SesResult<(NodeRef, Vec<Op>)> {
        let key = stored.key();
        let mut n = 0;
        while self.graph.version(&store::doc_id(None, &key, n))? != 0 {
            n += 1;
        }
        let node = first_node(title, tags, true, &label, &stored);
        self.doc_ops(p, store::doc_id(None, &key, n), &node, label, stored)
    }

    #[allow(clippy::too_many_arguments)]
    fn create_doc(&self, p: &Principal, id: NodeRef, title: String, tags: Vec<String>, shared: bool, label: Label, stored: Stored) -> SesResult<Edition> {
        let node = first_node(title, tags, shared, &label, &stored);
        let (edition, ops) = self.doc_ops(p, id, &node, label, stored)?;
        self.graph.apply(ops)?;
        load(self.graph.as_ref(), edition)
    }

    /// The steps that file an edition on a project that has none of its
    /// document.
    fn filing_ops(&self, project: NodeRef, edition: &Edition, node: &FilingNode, folder: &str) -> SesResult<Vec<Op>> {
        let id = store::filing_id(project, edition.doc);
        let mut ops = vec![
            Op::Expect { node: id, version: 0 },
            Op::put_record(id, node)?,
            Op::LinkAs(in_folder(store::edge(kinds::FILED, &[("filing", id), ("project", project), ("doc", edition.doc)]), folder)),
        ];
        ops.extend(fix(self.graph.as_ref(), id, edition.id)?);
        Ok(ops)
    }

    /// Create the filing, or replace its tags and note. A blank replace of
    /// one that already exists leaves it (filing the same document again).
    /// The edition a filing is fixed to stays; [`Self::use_edition`] moves it.
    /// So does its folder; [`Self::move_files`] does that.
    fn write_filing(
        &self,
        project: NodeRef,
        edition: &Edition,
        tags: &str,
        note: &str,
        folder: &str,
        expect: Option<u64>,
    ) -> SesResult<NodeRef> {
        let tags = store::tags_of(tags).map_err(invalid)?;
        let note = store::clean_note(note).map_err(invalid)?;
        let id = store::filing_id(project, edition.doc);
        let Some(had) = self.graph.get_record::<FilingNode>(&id)? else {
            if expect.is_some_and(|version| version != 0) {
                return Err(SesError::NotFound("No such filing".into()));
            }
            self.graph.apply(self.filing_ops(project, edition, &FilingNode { tags, note, filed_at: now_ms() }, folder)?)?;
            return Ok(id);
        };
        if expect.is_none() && tags.is_empty() && note.is_empty() {
            return Ok(id);
        }
        let mut ops: Vec<Op> = expect.map(|version| Op::Expect { node: id, version }).into_iter().collect();
        ops.push(Op::put_record(id, &FilingNode { tags, note, ..had })?);
        self.graph.apply(ops)?;
        Ok(id)
    }

    fn write_product(
        &self,
        id: NodeRef,
        edition: &Edition,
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
            store::edge(kinds::STATES, &[("product", id), ("doc", edition.doc)]),
        ));
        let stated = self.graph.edges_at(&id, Some(kinds::STATED_AT))?;
        ops.extend(store::relink(
            &stated,
            store::edge(kinds::STATED_AT, &[("product", id), ("edition", edition.id)]),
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
            let Some(filing) = edge.role("filing") else {
                continue;
            };
            for product in self.products_at(self.filed_edition(filing)?.id)? {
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

    fn stated_at(&self, product: NodeRef) -> SesResult<NodeRef> {
        self.product_node(product)?;
        self.graph
            .follow(&product, kinds::STATED_AT, "edition")?
            .ok_or_else(|| SesError::NotFound("That product has no document".into()))
    }

    /// The steps that give a new edition the products of an earlier one.
    pub(super) fn copy_products(&self, from: NodeRef, doc: NodeRef, to: NodeRef) -> SesResult<Vec<Op>> {
        let mut ops = Vec::new();
        for product in self.products_at(from)? {
            let id = store::product_id(to, &product.designation);
            let link = |kind, role, end| Op::LinkAs(store::edge(kind, &[("product", id), (role, end)]));
            // No page: the new edition's pages are its own.
            ops.push(Op::put_record(id, &ProductNode { designation: product.designation, page: String::new() })?);
            ops.push(link(kinds::STATES, "doc", doc));
            ops.push(link(kinds::STATED_AT, "edition", to));
            if !product.kind.is_empty() {
                let ends = [("product", id), ("kind", store::kind_node(&product.kind))];
                ops.push(Op::LinkAs(store::edge_attr(kinds::IS_KIND, &ends, "path", &product.kind)));
            }
            for CatalogQuantity { name, amount, unit } in product.quantities {
                let value = store::value_id(id, &name);
                ops.push(Op::put_record(value, &ValueNode { name, amount, unit })?);
                ops.push(Op::LinkAs(store::edge(kinds::VALUE_OF, &[("value", value), ("product", id)])));
            }
        }
        Ok(ops)
    }

    fn products_at(&self, edition: NodeRef) -> SesResult<Vec<CatalogProduct>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&edition, Some(kinds::STATED_AT))? {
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
        let edition = load(self.graph.as_ref(), self.stated_at(product)?)?;
        let product = self.product_of(product)?;
        let doc = self.load_doc(product.document)?;
        Ok(Some(SizingDto {
            version: self.graph.version(&id)?,
            title: doc.title,
            edition: self.edition_shown(&edition, false)?.label(),
            filename: edition.node.filename,
            product,
        }))
    }

    pub(super) fn file_dto(&self, p: &Principal, filing: NodeRef) -> SesResult<ProjectFile> {
        let node: FilingNode = self
            .graph
            .get_record(&filing)?
            .ok_or_else(|| SesError::NotFound("No such filing".into()))?;
        let edition = self.filed_edition(filing)?;
        let doc = self.doc_dto(p, edition.doc)?;
        let on = self.graph.edges_at(&filing, Some(kinds::FILED))?;
        let folder = on.first().and_then(|e| e.attr(FOLDER)).unwrap_or_default().to_string();
        let newer = doc.edition.number > edition.node.number;
        Ok(ProjectFile {
            filing,
            version: self.graph.version(&filing)?,
            tags: node.tags,
            note: node.note,
            folder,
            held: self.held_by(filing)?,
            frozen: self.frozen_by(filing)?,
            newer: newer.then(|| doc.edition.clone()),
            edition: self.edition_dto(p, &edition)?,
            doc,
        })
    }

    pub(super) fn doc_dto(&self, p: &Principal, id: NodeRef) -> SesResult<DocDto> {
        let node = self.require_doc(p, id)?;
        self.doc_from(p, id, &node)
    }

    fn doc_from(&self, p: &Principal, id: NodeRef, node: &DocNode) -> SesResult<DocDto> {
        let can_edit = self.can_edit(p, id, node)?;
        Ok(DocDto {
            id,
            version: self.graph.version(&id)?,
            title: node.title.clone(),
            shared: node.shared,
            tags: node.tags.clone(),
            can_edit,
            edition: self.edition_shown(&self.latest(id)?, can_edit)?,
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

    pub(super) fn work_project(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess> {
        let access = self.read_project(p, project)?;
        if access.work {
            Ok(access)
        } else {
            Err(SesError::Forbidden(
                "Only members of this project can do that".into(),
            ))
        }
    }

    pub(super) fn load_doc(&self, id: NodeRef) -> SesResult<DocNode> {
        if id.space != spaces::LIBRARY_DOC.id {
            return Err(SesError::NotFound("No such document".into()));
        }
        self.graph
            .get_record(&id)?
            .ok_or_else(|| SesError::NotFound("No such document".into()))
    }

    pub(super) fn require_doc(&self, p: &Principal, id: NodeRef) -> SesResult<DocNode> {
        let node = self.load_doc(id)?;
        if self.can_read_loaded(p, id, &node)? {
            Ok(node)
        } else {
            Err(SesError::NotFound("No such document".into()))
        }
    }

    pub(super) fn can_read_doc(&self, p: &Principal, id: NodeRef) -> SesResult<bool> {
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

    pub(super) fn can_edit(&self, p: &Principal, id: NodeRef, doc: &DocNode) -> SesResult<bool> {
        if doc.shared {
            return Ok(p.keeps_library());
        }
        if p.is_admin() {
            return Ok(true);
        }
        if !self.can_read_loaded(p, id, doc)? {
            return Ok(false);
        }
        if self.added_by(id)? == Some(p.person) {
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

    /// The project a filing is on, and its document.
    pub(super) fn filing_ends(&self, id: NodeRef) -> SesResult<(NodeRef, NodeRef)> {
        let project = self.filing_project(id)?;
        let doc = self.graph.follow(&id, kinds::FILED, "doc")?;
        Ok((project, doc.ok_or_else(|| SesError::NotFound("That filing has no document".into()))?))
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

pub(super) fn invalid(message: String) -> SesError {
    SesError::Invalid(message)
}

/// The attribute of [`kinds::FILED`].
const FOLDER: &str = "folder";

fn in_folder(mut edge: ses_ports::Edge, folder: &str) -> ses_ports::Edge {
    if folder.is_empty() {
        edge.attrs.remove(FOLDER);
    } else {
        edge.attrs.insert(FOLDER.into(), folder.into());
    }
    edge
}

fn keeper(p: &Principal) -> SesResult<()> {
    if p.keeps_library() {
        return Ok(());
    }
    Err(SesError::Forbidden("Only a library keeper can change the shared library. Offer the file instead.".into()))
}

fn first_node(title: String, tags: Vec<String>, shared: bool, label: &Label, stored: &Stored) -> DocNode {
    DocNode {
        title,
        filename: label.filename.clone(),
        media: stored.media.clone(),
        byte_len: stored.main.size,
        sha256: stored.sha256(),
        shared,
        tags,
        added_at: now_ms(),
    }
}

/// What a new document is called, checked before its bytes are taken in.
struct Named {
    title: String,
    label: Label,
    tags: Vec<String>,
    shared: bool,
}

impl Named {
    fn of(meta: &UploadMeta) -> SesResult<Self> {
        let label = Label::of(&meta.edition, &meta.issued, &meta.filename)?;
        Ok(Self {
            title: store::clean_title(&meta.title, &label.filename).map_err(invalid)?,
            tags: store::tags_of(&meta.tags).map_err(invalid)?,
            shared: meta.shared,
            label,
        })
    }
}

impl LibraryService {
    /// A file another suite kept, by its edition, or by its document from
    /// before editions: that was the first one.
    fn open_kept(&self, p: &Principal, file: NodeRef) -> SesResult<OpenFile> {
        if file.space != spaces::LIBRARY_DOC.id {
            return self.open(p, file);
        }
        let doc = self.require_doc(p, file)?;
        self.opened(doc.filename, doc.media, doc.sha256, doc.byte_len)
    }
}

/// Other suites keep the files they are handed here (a drawing set read
/// into finds shows in the project's files too).
impl ses_ports::ProjectFiles for LibraryService {
    fn keep(
        &self,
        p: &Principal,
        project: NodeRef,
        filename: &str,
        tags: &[String],
        bytes: Vec<u8>,
    ) -> SesResult<ses_ports::KeptFile> {
        let tags = tags.join(", ");
        let meta = UploadMeta {
            filename: filename.to_string(),
            title: String::new(),
            shared: false,
            tags: tags.clone(),
            file_tags: tags,
            ..Default::default()
        };
        let (filing, edition) = self.take_in(p, project, &meta, bytes.into())?;
        Ok(ses_ports::KeptFile { doc: edition.doc, edition: edition.id, filing })
    }

    fn bytes(&self, p: &Principal, _project: NodeRef, file: NodeRef) -> SesResult<Vec<u8>> {
        let file = self.open_kept(p, file)?;
        self.read_part(&file, 0, file.size)
    }

    fn about(&self, p: &Principal, _project: NodeRef, file: NodeRef) -> SesResult<ses_ports::FileAbout> {
        let OpenFile { filename, media, size, sha256, .. } = self.open_kept(p, file)?;
        Ok(ses_ports::FileAbout { filename, media, size, sha256 })
    }

    fn part(&self, p: &Principal, _project: NodeRef, file: NodeRef, offset: u64, len: u64) -> SesResult<Vec<u8>> {
        self.read_part(&self.open_kept(p, file)?, offset, len)
    }
}
