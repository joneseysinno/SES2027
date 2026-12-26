use serde::{Deserialize, Serialize};

use crate::node::NodeRef;

/// Stored in CBOR by number (`#[n]`): numbers are forever, add new roles
/// with new numbers.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    minicbor::Encode,
    minicbor::Decode,
)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum Role {
    #[n(0)]
    Admin,
    #[n(1)]
    Engineer,
    #[n(2)]
    Drafter,
    #[n(3)]
    Accountant,
    #[n(4)]
    Billing,
    /// Looks after the shared document library (ADR 0203).
    #[n(5)]
    Librarian,
}

impl Role {
    pub const ALL: [Role; 6] = [
        Role::Admin,
        Role::Engineer,
        Role::Drafter,
        Role::Accountant,
        Role::Billing,
        Role::Librarian,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Role::Admin => "Admin",
            Role::Engineer => "Engineer",
            Role::Drafter => "Drafter",
            Role::Accountant => "Accountant",
            Role::Billing => "Billing",
            Role::Librarian => "Library keeper",
        }
    }
}

/// The authenticated caller, as every suite sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Principal {
    pub person: NodeRef,
    pub name: String,
    pub email: String,
    pub roles: Vec<Role>,
}

impl Principal {
    pub fn has(&self, role: Role) -> bool {
        self.roles.contains(&role)
    }

    pub fn has_any(&self, roles: &[Role]) -> bool {
        roles.iter().any(|r| self.has(*r))
    }

    pub fn is_admin(&self) -> bool {
        self.has(Role::Admin)
    }

    /// Change the shared document library. Everyone else offers changes.
    pub fn keeps_library(&self) -> bool {
        self.has_any(&[Role::Admin, Role::Librarian])
    }

    /// Accountant and billing see every project's commercial data.
    pub fn sees_all_projects(&self) -> bool {
        self.has_any(&[Role::Admin, Role::Accountant, Role::Billing])
    }

    pub fn can_run_analysis(&self) -> bool {
        self.has_any(&[Role::Admin, Role::Engineer])
    }

    pub fn can_create_projects(&self) -> bool {
        self.has_any(&[Role::Admin, Role::Engineer])
    }

    /// Build, issue, and void invoices; set rates.
    pub fn can_manage_billing(&self) -> bool {
        self.has_any(&[Role::Admin, Role::Billing])
    }

    /// View invoices and record payments.
    pub fn can_view_billing(&self) -> bool {
        self.has_any(&[Role::Admin, Role::Billing, Role::Accountant])
    }
}
