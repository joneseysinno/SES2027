use ses_ports::{NavItem, Principal, ProjectSection, SpaceDecl, SuiteMeta, spaces};

pub struct LibrarySuite;

const SPACES: &[SpaceDecl] = &[
    spaces::LIBRARY_DOC,
    spaces::LIBRARY_BLOB,
    spaces::LIBRARY_FILING,
    spaces::LIBRARY_EDITION,
    spaces::LIBRARY_OFFER,
    spaces::CATALOG_PRODUCT,
    spaces::CATALOG_VALUE,
    spaces::CATALOG_USE,
    spaces::SHEET_MARK,
    spaces::SHEET_SCALES,
    spaces::SHEET_REPLY,
    spaces::SHEET_SYMBOL,
];

impl SuiteMeta for LibrarySuite {
    fn id(&self) -> &'static str {
        "library"
    }

    fn label(&self) -> &'static str {
        "Library"
    }

    fn nav(&self, _principal: &Principal) -> Vec<NavItem> {
        vec![NavItem::new("Documents", "/library")]
    }

    fn project_sections(&self, _principal: &Principal) -> Vec<ProjectSection> {
        vec![ProjectSection::new("files", "Files", "files", "files")]
    }

    fn spaces(&self) -> &'static [SpaceDecl] {
        SPACES
    }
}
