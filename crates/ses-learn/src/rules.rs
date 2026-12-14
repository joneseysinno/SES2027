//! What the relationships already say, used before any lesson exists.
//!
//! A rule ties a label to a relation: "a label starting `a/` must be
//! `in` something whose label starts `b`", or "must not be". A proposal
//! that breaks a rule keeps its label but loses confidence by the rule's
//! factor, and the reason says which rule. Rules are data from the caller;
//! this crate does not know any.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    /// The label needs at least one such link.
    Needs,
    /// The label must have no such link.
    Forbids,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// Labels it applies to: exact, or a prefix ending in `/` or `*`.
    pub label: String,
    pub kind: RuleKind,
    pub relation: String,
    /// The other end's label: any of these (exact or prefix as above).
    pub other: Vec<String>,
    /// What a broken rule multiplies the label's chance by (0 to 1).
    pub factor: f64,
    /// Said to the person when it is broken.
    pub says: String,
}

/// `pattern` matches `label` exactly, or as a prefix when it ends in `/`
/// or `*` (`a/*` and `a/` both match `a/b`; `a*` matches `ab`).
pub fn matches(pattern: &str, label: &str) -> bool {
    if let Some(p) = pattern.strip_suffix('*') {
        label.starts_with(p)
    } else if pattern.ends_with('/') {
        label.starts_with(pattern)
    } else {
        pattern == label
    }
}

impl Rule {
    pub fn needs(label: &str, relation: &str, other: &[&str], factor: f64, says: &str) -> Self {
        Rule { label: label.into(), kind: RuleKind::Needs, relation: relation.into(), other: other.iter().map(|s| s.to_string()).collect(), factor, says: says.into() }
    }

    pub fn forbids(label: &str, relation: &str, other: &[&str], factor: f64, says: &str) -> Self {
        Rule { label: label.into(), kind: RuleKind::Forbids, relation: relation.into(), other: other.iter().map(|s| s.to_string()).collect(), factor, says: says.into() }
    }

    /// Whether `label` with these links breaks this rule.
    pub fn broken(&self, label: &str, links: &[(String, String)]) -> bool {
        if !matches(&self.label, label) {
            return false;
        }
        let hit = links.iter().any(|(rel, other)| *rel == self.relation && self.other.iter().any(|o| matches(o, other)));
        match self.kind {
            RuleKind::Needs => !hit,
            RuleKind::Forbids => hit,
        }
    }
}
