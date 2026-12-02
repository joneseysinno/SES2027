use serde::{Deserialize, Serialize};

/// What flows through a port. Two ports connect only when their kinds match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortKind {
    /// A project's design criteria (`ses_criteria::DesignCriteria`).
    Criteria,
    /// Unfactored load effects by case (`ses_check::CaseLoads`).
    CaseLoads,
    /// Any other JSON value; the port's name says what.
    Json,
}

/// One named slot of a method. The method's own literal inputs are not a
/// port; ports are what *other nodes* can feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port {
    pub name: &'static str,
    pub kind: PortKind,
    /// Shown in the UI next to the binding.
    pub label: &'static str,
    /// A required port with nothing bound makes the method refuse to run.
    /// An optional one evaluates with the kind's default (no load, default
    /// criteria).
    pub required: bool,
}

impl Port {
    pub const fn optional(name: &'static str, kind: PortKind, label: &'static str) -> Self {
        Self {
            name,
            kind,
            label,
            required: false,
        }
    }

    pub const fn required(name: &'static str, kind: PortKind, label: &'static str) -> Self {
        Self {
            name,
            kind,
            label,
            required: true,
        }
    }

    /// The conventional criteria input: most methods read the project's.
    pub const CRITERIA: Port = Port::optional("criteria", PortKind::Criteria, "Design criteria");
}

/// Wire form of a [`Port`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortInfo {
    pub name: String,
    pub kind: PortKind,
    pub label: String,
    pub required: bool,
}

impl From<&Port> for PortInfo {
    fn from(p: &Port) -> Self {
        Self {
            name: p.name.to_string(),
            kind: p.kind,
            label: p.label.to_string(),
            required: p.required,
        }
    }
}
