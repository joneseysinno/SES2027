use ses_ports::{NavItem, Principal, ProjectSection, Role, SpaceDecl, SuiteMeta, spaces};

pub struct DraftSuite;

const SPACES: &[SpaceDecl] = &[
    spaces::DRAFT_ASSEMBLY,
    spaces::DRAFT_LIBRARY,
    spaces::DRAWING,
    spaces::DRAWING_ITEM,
    spaces::BUILDING_TREE,
    spaces::TREE_NODE,
    spaces::TREE_REGION,
    spaces::TREE_VALUE,
    spaces::EDITOR_VIEW,
    spaces::TREE_DETAIL,
    spaces::DESIGN,
    spaces::DESIGN_PART,
    spaces::DESIGN_ELEMENT,
    // Designs are things (system-core step 4); the system store writes these.
    spaces::SYSTEM_THING,
    spaces::SYSTEM_HEAD,
    // Drawings read from a PDF (ADR 0051).
    spaces::SCAN,
    spaces::SCAN_VIEW,
    spaces::SCAN_FIND,
    spaces::SCAN_NOTE,
    // Reading profiles and measured styles (ADR 0058).
    spaces::READ_PROFILE,
    spaces::READ_STYLE,
    // Drawings made by pulling (ses-draw, ADR 0128).
    spaces::PULL_DRAWING,
    spaces::PULL_PIECE,
    spaces::PULL_DETAIL,
<<<<<<< HEAD
    spaces::PULL_VIEW,
=======
    // What the drawn assemblies do together (ADR 0144).
    spaces::BUILDING_SYSTEM,
>>>>>>> origin/main
];

/// The people who draft: they get the Drafting department on a project.
pub fn drafts(p: &Principal) -> bool {
    p.has_any(&[Role::Admin, Role::Engineer, Role::Drafter])
}

impl SuiteMeta for DraftSuite {
    fn id(&self) -> &'static str {
        "draft"
    }

    fn label(&self) -> &'static str {
        "Drafting"
    }

    /// Drafting lives inside projects; it has no sidebar entries of its own.
    fn nav(&self, _principal: &Principal) -> Vec<NavItem> {
        Vec::new()
    }

    fn project_sections(&self, principal: &Principal) -> Vec<ProjectSection> {
        if drafts(principal) {
            vec![ProjectSection::new(
                "drafting", "Drafting", "drafting", "drafting",
            )]
        } else {
            Vec::new()
        }
    }

    fn spaces(&self) -> &'static [SpaceDecl] {
        SPACES
    }
}
