//! What a suite says about its nodes and links. The editor knows nothing
//! else about them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

use crate::axis::AxisValue;

/// How a status badge reads. Colour comes from the theme, never the suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Neutral,
    Good,
    Warn,
    Bad,
    Busy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Badge {
    pub text: String,
    pub tone: Tone,
}

/// A socket on a card: an input, an output, a face, a start or finish.
/// A wire whose endpoint role equals a port's name lands on that port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortInfo {
    pub name: String,
    pub label: String,
    /// Inputs sit on the left of the card, outputs on the right.
    pub output: bool,
}

/// One node as its suite describes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeInfo {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    /// Which suite describes it (also the `suite` axis and the colour
    /// family).
    pub suite: String,
    #[serde(default)]
    pub badge: Option<Badge>,
    #[serde(default)]
    pub ports: Vec<PortInfo>,
    /// Its value on each axis the suite declared.
    #[serde(default)]
    pub axes: BTreeMap<String, AxisValue>,
}

impl NodeInfo {
    pub fn new(title: impl Into<String>, suite: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            subtitle: String::new(),
            suite: suite.into(),
            badge: None,
            ports: Vec::new(),
            axes: BTreeMap::new(),
        }
    }

    pub fn axis(mut self, id: &str, value: AxisValue) -> Self {
        self.axes.insert(id.into(), value);
        self
    }

    pub fn port(mut self, name: &str, label: &str, output: bool) -> Self {
        self.ports.push(PortInfo {
            name: name.into(),
            label: label.into(),
            output,
        });
        self
    }

    pub fn badge(mut self, text: &str, tone: Tone) -> Self {
        self.badge = Some(Badge {
            text: text.into(),
            tone,
        });
        self
    }

    /// A node the lens found that no suite described: drawn plainly, never
    /// hidden, so a missing description is visible.
    pub fn unknown(node: &NodeRef) -> Self {
        Self::new(node.to_string(), "")
    }
}

/// A link kind a suite draws: its label, and the roles that point from and
/// to (so a wire has a direction). A link kind nobody declared is still
/// drawn, plain, with no direction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkDecl {
    pub kind: String,
    pub suite: String,
    pub label: String,
    pub from_role: String,
    pub to_role: String,
}

impl LinkDecl {
    pub fn new(kind: &str, suite: &str, label: &str, from_role: &str, to_role: &str) -> Self {
        Self {
            kind: kind.into(),
            suite: suite.into(),
            label: label.into(),
            from_role: from_role.into(),
            to_role: to_role.into(),
        }
    }
}
