use ses_ports::{NavItem, Principal, ProjectSection, SpaceDecl, SuiteMeta, spaces};

pub struct AnalysisSuite;

const SPACES: &[SpaceDecl] = &[
    spaces::ANALYSIS_RUN,
    spaces::ANALYSIS_CRITERIA,
    spaces::ANALYSIS_SURFACE,
    spaces::ANALYSIS_REVISION,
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
