//! Floor templates: a named, reusable floor build-up a designer calls out
//! ("F1") and changes in a few numbers. Layers carry the dead load, the
//! connections name their details, and rules say what the framing does
//! where the floor meets something (an opening, a wall above, an edge).

use serde::Serialize;
use ses_wood::joist::JoistSection;
use ses_wood::section::Nominal;

use crate::detail::Connection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    Finish,
    Sheathing,
    Joists,
    Insulation,
    Ceiling,
    Other,
}

impl LayerKind {
    /// The catalog thing this layer is. `Other` is unnamed and must be
    /// given a [`ses_building::Thing`] before it is stored as a member.
    pub fn thing(self) -> Option<ses_building::Thing> {
        match self {
            Self::Finish => Some(ses_building::Thing::Finish),
            Self::Sheathing => Some(ses_building::Thing::Sheathing),
            Self::Joists => Some(ses_building::Thing::Joist),
            Self::Insulation => Some(ses_building::Thing::Insulation),
            Self::Ceiling => Some(ses_building::Thing::Ceiling),
            Self::Other => None,
        }
    }
}

/// One layer of the build-up, top down.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Layer {
    pub kind: LayerKind,
    pub name: &'static str,
    /// Thickness, in (0 for layers inside the joist depth).
    pub thickness_in: f64,
    pub dead_psf: f64,
}

/// What the framing does where the floor meets something. These are the
/// office's standards, written once.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Rule {
    /// A wall above running with the joists within `within_in` of a joist
    /// line doubles that joist; farther off, a doubled joist is added under
    /// the wall.
    DoubleUnderParallelWalls { within_in: f64 },
    /// Openings get doubled trimmers along their sides and doubled headers
    /// across the cut joists, except where the opening edge is a support.
    OpeningFraming,
    /// Blocking in the first `bays` joist spaces at each edge running with
    /// the joists, every `every_ft` (diaphragm edge).
    ParallelEdgeBlocking { bays: u32, every_ft: f64 },
    /// A row of blocking at mid-span when a span is over `over_ft`.
    MidspanBlocking { over_ft: f64 },
}

impl Rule {
    pub fn label(&self) -> String {
        match self {
            Self::DoubleUnderParallelWalls { within_in } => format!("Double the joist under a wall above running with the joists (within {within_in} in)"),
            Self::OpeningFraming => "Doubled trimmers and headers at openings".into(),
            Self::ParallelEdgeBlocking { bays, every_ft } => format!("Blocking {bays} bays in at edges parallel to the joists, every {every_ft} ft"),
            Self::MidspanBlocking { over_ft } => format!("Blocking at mid-span over {over_ft} ft"),
        }
    }
}

/// Who has checked a template as structurally sound (aj: an engineer
/// checks templates; drafters and engineers may change their drawing).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Checked {
    pub by: &'static str,
    pub on: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FloorTemplate {
    pub key: &'static str,
    /// Callout on the plans.
    pub mark: &'static str,
    pub name: &'static str,
    pub joist: JoistSection,
    pub spacing_in: f64,
    pub layers: Vec<Layer>,
    pub rim: &'static str,
    pub blocking: &'static str,
    pub live_psf: f64,
    /// Deflection limits as L/n.
    pub live_limit: f64,
    pub total_limit: f64,
    /// The detail for each connection.
    pub details: Vec<(Connection, &'static str)>,
    pub rules: Vec<Rule>,
    /// Code provisions the template rests on (`code:<edition>/<loc>`).
    pub cites: Vec<&'static str>,
    pub checked: Option<Checked>,
}

impl FloorTemplate {
    pub fn dead_psf(&self) -> f64 {
        self.layers.iter().map(|l| l.dead_psf).sum()
    }

    /// Top of sheathing to underside of joists, in (finish and ceiling
    /// are outside the structural depth).
    pub fn depth_in(&self, joist: &JoistSection) -> f64 {
        joist.depth_in()
            + self
                .layers
                .iter()
                .filter(|l| l.kind == LayerKind::Sheathing)
                .map(|l| l.thickness_in)
                .sum::<f64>()
    }

    pub fn detail(&self, c: Connection) -> &'static str {
        self.details.iter().find(|(x, _)| *x == c).map(|(_, d)| *d).unwrap_or("")
    }
}

fn layers(joist_psf: f64) -> Vec<Layer> {
    vec![
        Layer { kind: LayerKind::Finish, name: "Floor finish", thickness_in: 0.0, dead_psf: 3.2 },
        Layer { kind: LayerKind::Sheathing, name: "3/4\" T&G OSB, glued and nailed", thickness_in: 0.75, dead_psf: 2.5 },
        Layer { kind: LayerKind::Joists, name: "Joists", thickness_in: 0.0, dead_psf: joist_psf },
        Layer { kind: LayerKind::Insulation, name: "Batt insulation", thickness_in: 0.0, dead_psf: 0.5 },
        Layer { kind: LayerKind::Ceiling, name: "5/8\" gypsum ceiling", thickness_in: 0.625, dead_psf: 2.8 },
        Layer { kind: LayerKind::Other, name: "Mechanical, electrical, misc.", thickness_in: 0.0, dead_psf: 1.0 },
    ]
}

/// The office template library. Layer weights are typical unit weights;
/// the I-joist floor totals 12 psf, the floor dead load on the Rickert set.
pub fn library() -> Vec<FloorTemplate> {
    vec![
        FloorTemplate {
            key: "floor-tji-1178-16",
            mark: "F1",
            name: "11 7/8\" I-joist floor @ 16\" o.c.",
            joist: JoistSection::ijoist("tji210-1178"),
            spacing_in: 16.0,
            layers: layers(2.0),
            rim: "1 1/4\" LSL rim board",
            blocking: "11 7/8\" I-joist blocking",
            live_psf: 40.0,
            live_limit: 360.0,
            total_limit: 240.0,
            details: vec![
                (Connection::SheathingToJoist, "sheathing-8d-6-12"),
                (Connection::JoistBearing, "bearing-ijoist-1.75"),
                (Connection::JoistToFlushBeam, "hanger-face-mount"),
                (Connection::JoistToRim, "rim-ijoist-10d"),
                (Connection::RimToSill, "rim-toenail-8d-6"),
                (Connection::BlockingToSill, "a35-each-block"),
                (Connection::SheathingToBlocking, "blocking-10d-4"),
                (Connection::HeaderToTrimmer, "header-hanger"),
                (Connection::PlyToPly, "ply-ijoist-filler"),
            ],
            rules: vec![
                Rule::OpeningFraming,
                Rule::DoubleUnderParallelWalls { within_in: 3.0 },
                Rule::ParallelEdgeBlocking { bays: 2, every_ft: 4.0 },
            ],
            cites: vec!["code:nds-2024/7", "code:nds-2024/Table 2.3.2", "code:asce-7-22/Table 4.3-1"],
            checked: None,
        },
        FloorTemplate {
            key: "floor-2x10-16",
            mark: "F2",
            name: "2x10 DF-L No.2 floor @ 16\" o.c.",
            joist: JoistSection::sawn(Nominal::N2x10),
            spacing_in: 16.0,
            layers: layers(2.4),
            rim: "2x10 rim joist",
            blocking: "2x10 blocking",
            live_psf: 40.0,
            live_limit: 360.0,
            total_limit: 240.0,
            details: vec![
                (Connection::SheathingToJoist, "sheathing-8d-6-12"),
                (Connection::JoistBearing, "bearing-sawn-1.5"),
                (Connection::JoistToFlushBeam, "hanger-face-mount"),
                (Connection::JoistToRim, "rim-end-nail-16d"),
                (Connection::RimToSill, "rim-toenail-8d-6"),
                (Connection::BlockingToSill, "a35-each-block"),
                (Connection::SheathingToBlocking, "blocking-10d-4"),
                (Connection::HeaderToTrimmer, "header-face-nail-16d"),
                (Connection::PlyToPly, "ply-16d-12"),
            ],
            rules: vec![
                Rule::OpeningFraming,
                Rule::DoubleUnderParallelWalls { within_in: 3.0 },
            ],
            cites: vec!["code:nds-2024/3.3", "code:nds-2024/3.4", "code:nds-2024/3.5", "code:nds-2024/4.3.9", "code:nds-2024/Table 4A", "code:asce-7-22/Table 4.3-1"],
            checked: None,
        },
    ]
}

pub fn template(key: &str) -> Option<FloorTemplate> {
    library().into_iter().find(|t| t.key == key)
}
