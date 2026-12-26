//! Project files and the office document library.

mod editions;
mod files;
mod inside;
mod pick;
mod library;
mod outbox;
mod sheet;
mod tree;

pub use files::ProjectFilesPage;
pub use library::LibraryPage;
pub use outbox::provide_outbox;
pub use sheet::SheetPage;
pub use tree::FilesTree;
