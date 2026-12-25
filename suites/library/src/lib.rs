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
pub mod filter;
mod meta;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use meta::LibrarySuite;

/// The largest file the library will store.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;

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

    pub fn doc(id: impl Display) -> String {
        format!("library/doc/{id}")
    }

    pub fn edition(id: impl Display) -> String {
        format!("library/edition/{id}")
    }

    pub fn offer(id: impl Display) -> String {
        format!("library/offer/{id}")
    }
}

/// Relationship kinds this suite writes. Other suites may read them.
pub mod kinds {
    /// Filing (tail) — project — document.
    pub const FILED: &str = "file.on";
    /// Filing (tail) — the edition of its document the project is fixed to.
    pub const FILED_AT: &str = "file.at";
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

    /// `ses_system_store` writes this: thing (tail) — project.
    pub const SYSTEM_HAS: &str = "system.has";
}
