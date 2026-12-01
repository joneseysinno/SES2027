use ses_ports::{NavItem, Principal, ProjectSection, SpaceDecl, SuiteMeta, spaces};

pub struct InvoiceSuite;

const SPACES: &[SpaceDecl] = &[
    spaces::RATE,
    spaces::INVOICE,
    spaces::INVOICE_LINE,
    spaces::PAYMENT,
    spaces::RATE_SCHEDULE,
];

impl SuiteMeta for InvoiceSuite {
    fn id(&self) -> &'static str {
        "invoice"
    }

    fn label(&self) -> &'static str {
        "Invoicing"
    }

    fn nav(&self, principal: &Principal) -> Vec<NavItem> {
        if !principal.can_view_billing() {
            return Vec::new();
        }
        let mut items = vec![NavItem::new("Invoices", "/invoices")];
        if principal.can_manage_billing() {
            items.push(NavItem::new("Rates", "/invoices/rates"));
        }
        items
    }

    fn project_sections(&self, principal: &Principal) -> Vec<ProjectSection> {
        if principal.can_view_billing() {
            vec![ProjectSection::new(
                "billing", "Billing", "billing", "billing",
            )]
        } else {
            Vec::new()
        }
    }

    fn spaces(&self) -> &'static [SpaceDecl] {
        SPACES
    }
}
