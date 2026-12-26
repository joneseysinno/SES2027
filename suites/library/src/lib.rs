//! Outside documents, filed onto projects from one library.
//!
//! A manufacturer PDF is stored once. Each project that uses it has its own
//! copy: a filing with its own tags, fixed to one edition of the document.
//! Tags on the filing and on the document filter a project's list. The numbers an element is sized
//! from are catalog rows linked to the document; the original file is
//! opened only when someone asks for it.
//!
//! See `docs/architecture/files.md`.

pub mod dto;
pub mod filetype;
pub mod filter;
pub mod folder;
pub mod live;
pub mod markup;
mod meta;
pub mod scale;
pub mod symbol;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use meta::LibrarySuite;

/// The largest file the library will store.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;
/// The most files one set can hold.
pub const MAX_SET_FILES: usize = 500;

/// The largest file one request may carry. A larger one goes in pieces.
pub const MAX_DIRECT_BYTES: usize = 64 * 1024 * 1024;

/// The pieces a client sends. A whole number of [`ses_ports::blobs::PIECE_UNIT`].
pub const PIECE_BYTES: usize = 4 * 1024 * 1024;

/// Change-feed keys. Screens open a filing or a document under these.
pub mod keys {
    use std::fmt::Display;

    pub fn filing(id: impl Display) -> String {
        format!("library/filing/{id}")
    }

    pub fn symbol(id: impl Display) -> String {
        format!("library/symbol/{id}")
    }

    /// The list of a project's files: which there are, and what it says of them.
    pub fn files(project: impl Display) -> String {
        format!("library/files/{project}")
    }

    /// The list of the office's documents.
    pub const DOCS: &str = "library/docs";

    pub fn doc(id: impl Display) -> String {
        format!("library/doc/{id}")
    }

    pub fn edition(id: impl Display) -> String {
        format!("library/edition/{id}")
    }

    pub fn offer(id: impl Display) -> String {
        format!("library/offer/{id}")
    }

    /// The marks on one page of an edition, on a filing.
    pub fn marks(filing: impl Display, edition: impl Display, page: u32) -> String {
        format!("library/marks/{filing}/{edition}/{page}")
    }

    /// The scales of one page of an edition, on a filing.
    pub fn scales(filing: impl Display, edition: impl Display, page: u32) -> String {
        format!("library/scales/{filing}/{edition}/{page}")
    }
}

/// Relationship kinds this suite writes. Other suites may read them.
pub mod kinds {
    /// Filing (tail) — project — document. `folder` says where on the project
    /// the file sits; absent, in none.
    pub const FILED: &str = "file.on";
    /// Filing (tail) — the edition of its document the project is fixed to.
    pub const FILED_AT: &str = "file.at";
    /// Filing (tail) — the person editing it, with `name` and `at`.
    pub const HELD_BY: &str = "file.held";
    /// Filing (tail) — the person who froze it, with `name` and `at`.
    pub const FROZEN_BY: &str = "file.frozen";
    /// Edition (tail) — document.
    pub const EDITION_OF: &str = "edition.of";
    /// Edition (tail) — blob.
    pub const EDITION_STORES: &str = "edition.stores";
    /// Edition (tail) — person who added it.
    pub const EDITION_BY: &str = "edition.by";
    /// Edition (tail) — before: the edition it was made from.
    pub const EDITION_AFTER: &str = "edition.after";
    /// Edition (tail) — the project it belongs to. Absent on an edition
    /// everyone who may read the document sees.
    pub const EDITION_IN: &str = "edition.in";
    /// Product (tail) — the edition that states it.
    pub const STATED_AT: &str = "product.at";
    /// Offer (tail) — person who made it.
    pub const OFFER_BY: &str = "offer.by";
    /// Offer (tail) — blob.
    pub const OFFER_STORES: &str = "offer.stores";
    /// Offer (tail) — the shared document it is a new edition of, if it is.
    pub const OFFER_FOR: &str = "offer.for";
    /// Offer (tail) — the edition it became.
    pub const OFFER_BECAME: &str = "offer.became";
    /// Document (tail) — blob. Written before editions (ADR 0203); only read.
    pub const STORES: &str = "doc.stores";
    /// Document (tail) — person who added it.
    pub const ADDED: &str = "doc.added";
    /// Product (tail) — document that states it.
    pub const STATES: &str = "product.from";
    /// Product (tail) — kind. Attribute `path` is the kind path.
    pub const IS_KIND: &str = "product.is";
    /// Value (tail) — product.
    pub const VALUE_OF: &str = "value.of";
    /// Use (tail) — thing — product. The thing is sized from the product.
    pub const SIZES: &str = "sizing.uses";

    /// Mark (tail) — filing — edition. Attribute `page` is the page it is on.
    pub const MARK_ON: &str = "mark.on";
    /// Mark (tail) — person who drew it.
    pub const MARK_BY: &str = "mark.by";
    /// Mark (tail) — person who stored its current version. Relinked with
    /// each one, so a past version read as of its commit names its own.
    pub const MARK_LAST: &str = "mark.last";
    /// Mark (tail) — person who should deal with it, if anyone. Moved in the
    /// same commit as a version of the mark.
    pub const MARK_FOR: &str = "mark.for";
    /// Mark (tail) — before: the mark on an earlier edition it was carried
    /// forward from. That one stays as it was.
    pub const MARK_FROM: &str = "mark.from";
    /// Reply (tail) — mark — filing — edition. Attribute `page`.
    pub const REPLY_ON: &str = "reply.on";
    /// Reply (tail) — person who wrote it.
    pub const REPLY_BY: &str = "reply.by";
    /// Reply (tail) — person who took it off or put it back last.
    pub const REPLY_LAST: &str = "reply.last";
    /// Symbol (tail) — person who made it.
    pub const SYMBOL_BY: &str = "symbol.by";
    /// Symbol (tail) — person who saved it last. Moved in the same commit
    /// as the version, so the ledger says who saved each one.
    pub const SYMBOL_LAST: &str = "symbol.last";
    /// Symbol (tail) — the one project it is kept for.
    pub const SYMBOL_FOR: &str = "symbol.for";
    /// A page's scales (tail) — filing — edition. Attribute `page`.
    pub const SCALES_ON: &str = "scales.on";

    /// `ses_system_store` writes this: thing (tail) — project.
    pub const SYSTEM_HAS: &str = "system.has";
}
