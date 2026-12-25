//! Outside documents, filed onto projects from one library.
//!
//! A manufacturer PDF is stored once. Each project that uses it files that
//! same document (an edge, not a second copy). Tags on the filing and on
//! the document filter a project's list. The numbers an element is sized
//! from are catalog rows linked to the document; the original file is
//! opened only when someone asks for it.
//!
//! See `docs/architecture/files.md`.

pub mod dto;
pub mod filter;
pub mod live;
pub mod markup;
mod meta;
pub mod symbol;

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

    pub fn symbol(id: impl Display) -> String {
        format!("library/symbol/{id}")
    }

    pub fn doc(id: impl Display) -> String {
        format!("library/doc/{id}")
    }

    /// The marks on one page of a filing.
    pub fn marks(filing: impl Display, page: u32) -> String {
        format!("library/marks/{filing}/{page}")
    }

    /// The scales of one page of a filing.
    pub fn scales(filing: impl Display, page: u32) -> String {
        format!("library/scales/{filing}/{page}")
    }
}

/// Relationship kinds this suite writes. Other suites may read them.
pub mod kinds {
    /// Filing (tail) — project — document.
    pub const FILED: &str = "file.on";
    /// Document (tail) — blob.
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

    /// Mark (tail) — filing. Attribute `page` is the page it is on.
    pub const MARK_ON: &str = "mark.on";
    /// Mark (tail) — person who drew it.
    pub const MARK_BY: &str = "mark.by";
    /// Mark (tail) — person who stored its current version. Relinked with
    /// each one, so a past version read as of its commit names its own.
    pub const MARK_LAST: &str = "mark.last";
    /// Symbol (tail) — person who made it.
    pub const SYMBOL_BY: &str = "symbol.by";
    /// Symbol (tail) — person who saved it last. Moved in the same commit
    /// as the version, so the ledger says who saved each one.
    pub const SYMBOL_LAST: &str = "symbol.last";
    /// Symbol (tail) — the one project it is kept for.
    pub const SYMBOL_FOR: &str = "symbol.for";
    /// A page's scales (tail) — filing. Attribute `page`.
    pub const SCALES_ON: &str = "scales.on";

    /// `ses_system_store` writes this: thing (tail) — project.
    pub const SYSTEM_HAS: &str = "system.has";
}
