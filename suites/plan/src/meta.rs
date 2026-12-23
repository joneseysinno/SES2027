use ses_ports::{NavItem, Principal, ProjectSection, SpaceDecl, SuiteMeta, spaces};

pub struct PlanSuite;

const SPACES: &[SpaceDecl] = &[spaces::PLAN_TEMPLATE, spaces::PLAN, spaces::PLAN_ITEM, spaces::PLAN_LOOK];

impl SuiteMeta for PlanSuite {
    fn id(&self) -> &'static str {
        "plan"
    }

    fn label(&self) -> &'static str {
        "Planning"
    }

    fn nav(&self, principal: &Principal) -> Vec<NavItem> {
        let mut items = vec![NavItem::new("My work", "/planning/my-work")];
        items.push(NavItem::new("Review desk", "/planning/review"));
        items.push(NavItem::new("Templates", "/planning"));
        if principal.can_create_projects() {
            items.push(NavItem::new("New planned project", "/planning/new"));
        }
        items
    }

    fn project_sections(&self, _principal: &Principal) -> Vec<ProjectSection> {
        vec![ProjectSection::new("plan", "Plan", "plan", "plan")]
    }

    fn spaces(&self) -> &'static [SpaceDecl] {
        SPACES
    }
}
