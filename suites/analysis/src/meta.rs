use ses_ports::{NavItem, Principal, ProjectSection, SpaceDecl, SuiteMeta, spaces};

pub struct AnalysisSuite;

/// Criteria only. Runs and their history (spaces 9 and 19) are calc nodes,
/// declared by `ses_calc_store::SPACES`.
const SPACES: &[SpaceDecl] = &[
    spaces::ANALYSIS_CRITERIA,
    spaces::ANALYSIS_SURFACE,
    spaces::SNOW_ROOF,
    spaces::CRITERIA_VALUE,
    spaces::CRITERIA_LIBRARY,
    spaces::CRITERIA_PICK,
    spaces::CODE_LIBRARY,
    spaces::CODE_CHECK,
    spaces::BOOK_ITEM,
    spaces::BOOK_MARK,
    spaces::AUDIT_RECORD,
    spaces::RESULT_VIEW,
    spaces::OFFICE_DEFAULTS,
    // The project suite writes one with each new project.
    spaces::OFFICE_START,
    spaces::BUILDING_PART,
    // The building is things (system-core step 5); the system store writes these.
    spaces::SYSTEM_THING,
    spaces::SYSTEM_HEAD,
    spaces::SITE_SURVEY,
    spaces::SITE_OBSERVATION,
    spaces::TERRAIN_GRID,
    spaces::HAZARD_GRID,
    spaces::FRAMING_SYSTEM,
    spaces::STORY_LEVEL,
    spaces::STORY_ITEM,
];

impl SuiteMeta for AnalysisSuite {
    fn id(&self) -> &'static str {
        "analysis"
    }

    fn label(&self) -> &'static str {
        "Analysis"
    }

    fn nav(&self, principal: &Principal) -> Vec<NavItem> {
        // Everyone on a project can read its sheets; only engineers open new ones.
        let mut items = vec![NavItem::new("Analysis", "/analysis")];
        if !principal.can_run_analysis() {
            items[0] = NavItem::new("Engineering", "/analysis");
        }
        // Everyone may read them; an engineer sets them (ADR 0218).
        items.push(NavItem::new("Office defaults", "/analysis/office"));
        items
    }

    fn project_sections(&self, _principal: &Principal) -> Vec<ProjectSection> {
        // Everyone on a project can read its runs.
        vec![ProjectSection::new(
            "engineering",
            "Engineering",
            "engineering",
            "engineering",
        )]
    }

    fn spaces(&self) -> &'static [SpaceDecl] {
        SPACES
    }
}
