//! What is stored for one floor: the template it calls out and what this
//! floor changes. Everything else (members, details, checks, schedules,
//! drawings) is derived from this and the floor's place in the building.

use serde::{Deserialize, Serialize};
use ses_wood::joist::JoistSection;

/// The direction the joists span, in plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Joists run east-west (along x).
    #[default]
    X,
    /// Joists run north-south (along y).
    Y,
}

/// How joists meet an interior support line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupportKind {
    /// Joists bear on top of a beam.
    #[default]
    DropBeam,
    /// Joists hang off a beam in the floor depth.
    FlushBeam,
    /// Joists bear on a wall below.
    BearingWall,
}

impl SupportKind {
    pub const ALL: [SupportKind; 3] = [Self::DropBeam, Self::FlushBeam, Self::BearingWall];

    pub fn label(self) -> &'static str {
        match self {
            Self::DropBeam => "Drop beam",
            Self::FlushBeam => "Flush beam",
            Self::BearingWall => "Bearing wall",
        }
    }
}

/// An interior bearing line across the joists, `at_ft` from the floor's
/// low edge along the span (west for X, south for Y).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Support {
    pub at_ft: f64,
    #[serde(default)]
    pub kind: SupportKind,
    /// The beam or wall mark on the plans ("B2-1").
    #[serde(default)]
    pub mark: String,
}

/// A hole through the floor system (stair, chase), in ft from the floor's
/// south-west corner. The element is [`ses_building::Thing::Opening`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    pub name: String,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// An interior wall system standing on this floor, as a line in ft from
/// the floor's south-west corner. It is [`ses_building::Thing::Wall`],
/// recorded here by the line the plan showed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallAbove {
    pub name: String,
    pub a: [f64; 2],
    pub b: [f64; 2],
}

/// Where a number came from: a sheet of the plan set, or a person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    /// What the note supports ("joists", "opening Stair").
    pub what: String,
    /// Sheet and view ("S-1 Main floor framing plan").
    pub sheet: String,
    /// The words or the measurement taken from it.
    pub note: String,
}

/// A floor's framing system: the template it calls out, and what this
/// floor does differently.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloorSystem {
    /// Template key in the library ("floor-tji-1178-16").
    pub template: String,
    /// The callout on the plans ("F1"); the template's own when empty.
    #[serde(default)]
    pub mark: String,
    #[serde(default)]
    pub span: Axis,
    /// Only for this floor; `None` keeps the template's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joist: Option<JoistSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_in: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_psf: Option<f64>,
    /// Details swapped on this floor: (connection id, detail key).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supports: Vec<Support>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Opening>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub walls_above: Vec<WallAbove>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
}

impl FloorSystem {
    pub fn new(template: &str) -> Self {
        Self {
            template: template.into(),
            mark: String::new(),
            span: Axis::X,
            joist: None,
            spacing_in: None,
            live_psf: None,
            details: vec![],
            supports: vec![],
            openings: vec![],
            walls_above: vec![],
            evidence: vec![],
        }
    }

    /// The detail used for `connection`: this floor's swap, else the
    /// template's.
    pub fn detail_for<'a>(&'a self, connection: &str, template_default: &'a str) -> &'a str {
        self.details
            .iter()
            .find(|(c, _)| c == connection)
            .map(|(_, d)| d.as_str())
            .unwrap_or(template_default)
    }

    /// Swap the detail on `connection` (an empty key goes back to the
    /// template's).
    pub fn swap_detail(&mut self, connection: &str, detail: &str) {
        self.details.retain(|(c, _)| c != connection);
        if !detail.is_empty() {
            self.details.push((connection.into(), detail.into()));
        }
    }
}
