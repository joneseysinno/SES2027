use ses_ports::{NavItem, Principal, ProjectSection, SpaceDecl, SuiteMeta, spaces};

pub struct ProjectSuite;

const SPACES: &[SpaceDecl] = &[
    spaces::CLIENT,
    spaces::PROJECT,
    // Written with each new project; the analysis suite says what they hold.
    spaces::OFFICE_DEFAULTS,
    spaces::OFFICE_START,
    spaces::TASK,
    spaces::TIME_ENTRY,
    spaces::ACTIVITY,
    spaces::TIMER,
];

impl SuiteMeta for ProjectSuite {
    fn id(&self) -> &'static str {
        "project"
    }

    fn label(&self) -> &'static str {
        "Projects"
    }

    fn nav(&self, principal: &Principal) -> Vec<NavItem> {
        let mut items = vec![
            NavItem::new("Projects", "/projects"),
            NavItem::new("Contacts", "/contacts"),
            NavItem::new("My time", "/time"),
        ];
        if principal.can_create_projects() {
            items.push(NavItem::new("Approvals", "/time/approvals"));
        }
        items
    }

    fn project_sections(&self, _principal: &Principal) -> Vec<ProjectSection> {
        vec![ProjectSection::new("overview", "Overview", "overview", "")]
    }

    fn spaces(&self) -> &'static [SpaceDecl] {
        SPACES
    }
}
