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

    /// `ses_system_store` writes this: thing (tail) — project.
    pub const SYSTEM_HAS: &str = "system.has";
}
