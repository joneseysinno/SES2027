//! The audit textbook (ADR 0069).
//!
//! Every calculator gets a book: for each thing it computes, the idea, the
//! derivation, why SES does it this way, its assumptions and limits, and
//! where the science comes from (code provisions in the code library and
//! the office's own textbooks). A printed copy puts the calculation's own
//! numbers under each topic as a worked example, so an engineer can follow
//! it by hand and tick each point off. After verification the same book is
//! teaching material.
//!
//! * [`parse`]: the `.book` text a release ships in (`books/*.book`).
//! * [`store`]: the book on the graph. Books, topics and textbook sources
//!   are content-addressed nodes in `BOOK_ITEM`; what a topic cites is a
//!   `book.cites` edge to a textbook or to a provision node of the code
//!   library. A tick is a `BOOK_MARK` node tied to the topic and the
//!   person by one `book.verifies` edge. A mark remembers the text it was
//!   made against, so a rewritten topic shows its old ticks as stale.
//!
//! * [`audit`]: "proven" on a calculator, and the checks of sheets picked
//!   at random until it is (ADR 0132).
//!
//! Nothing here invents a page number. A textbook location we have not
//! confirmed carries `?` and prints "verify".

pub mod audit;
pub mod ids;
pub mod parse;
pub mod store;

pub use parse::{Book, Cite, Part, Source, Topic};
pub use audit::{ProvenView, SheetAudit, SheetCheck, SheetCheckInput};
pub use store::{
    AUDITORS, BookSummary, BookView, CheckState, CheckView, MarkInput, MarkView, TopicView, book_view, preview,
    books, record_mark, seed,
};

pub const BOOK_ITEM: ses_ports::SpaceDecl = ses_ports::spaces::BOOK_ITEM;
pub const BOOK_MARK: ses_ports::SpaceDecl = ses_ports::spaces::BOOK_MARK;

/// Edge kinds.
pub mod kinds {
    /// book → topic, attr `seq`.
    pub const HAS: &str = "book.has";
    /// topic → source (a textbook in `BOOK_ITEM` or a provision in
    /// `CODE_LIBRARY`), attrs `at` (where in it), `claim` (what it
    /// supports), `verify` (`1`: the location is not confirmed).
    pub const CITES: &str = "book.cites";
    /// mark, topic, by; attr `point` (which point of the topic).
    pub const VERIFIES: &str = "book.verifies";
    /// record, book, by: an engineer marks the calculator proven, or takes
    /// it back.
    pub const PROVES: &str = "audit.proves";
    /// record, sheet, book, by: an engineer checked a sheet picked at
    /// random. The sheet is a calc, or the project for a criteria sheet.
    pub const CHECKS: &str = "audit.checks";
}

/// The `.book` files built into this release, in load order.
pub const SOURCES: &[(&str, &str)] = &[
    ("sources.book", include_str!("../books/sources.book")),
    ("wood-beam.book", include_str!("../books/wood-beam.book")),
    ("wood-column.book", include_str!("../books/wood-column.book")),
    ("wall-stud.book", include_str!("../books/wall-stud.book")),
    ("roof-framing.book", include_str!("../books/roof-framing.book")),
    ("shear-transfer.book", include_str!("../books/shear-transfer.book")),
    ("wood-connection.book", include_str!("../books/wood-connection.book")),
    ("concrete-beam.book", include_str!("../books/concrete-beam.book")),
    ("concrete-column.book", include_str!("../books/concrete-column.book")),
    ("foundation.book", include_str!("../books/foundation.book")),
    ("retaining-wall.book", include_str!("../books/retaining-wall.book")),
    ("design-aids.book", include_str!("../books/design-aids.book")),
    ("wood-lateral.book", include_str!("../books/wood-lateral.book")),
    ("special-wall.book", include_str!("../books/special-wall.book")),
    ("floor-joist.book", include_str!("../books/floor-joist.book")),
    ("criteria.book", include_str!("../books/criteria.book")),
];
