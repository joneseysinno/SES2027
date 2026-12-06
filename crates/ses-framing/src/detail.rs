//! Details: how two layers or members are joined, with the fasteners that
//! go in the schedule and, where the connection is on the gravity load
//! path, what it can carry. A template names one detail per connection;
//! a floor can swap any of them.

use serde::Serialize;

/// The places a floor needs a detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    SheathingToJoist,
    /// A joist end bearing on a wall plate or on top of a beam.
    JoistBearing,
    /// A joist end hung off a flush beam.
    JoistToFlushBeam,
    JoistToRim,
    RimToSill,
    BlockingToSill,
    SheathingToBlocking,
    /// A header hung off a trimmer at an opening.
    HeaderToTrimmer,
    /// The plies of a doubled member to each other.
    PlyToPly,
}

impl Connection {
    pub const ALL: [Connection; 9] = [
        Self::SheathingToJoist,
        Self::JoistBearing,
        Self::JoistToFlushBeam,
        Self::JoistToRim,
        Self::RimToSill,
        Self::BlockingToSill,
        Self::SheathingToBlocking,
        Self::HeaderToTrimmer,
        Self::PlyToPly,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::SheathingToJoist => "sheathing_to_joist",
            Self::JoistBearing => "joist_bearing",
            Self::JoistToFlushBeam => "joist_to_flush_beam",
            Self::JoistToRim => "joist_to_rim",
            Self::RimToSill => "rim_to_sill",
            Self::BlockingToSill => "blocking_to_sill",
            Self::SheathingToBlocking => "sheathing_to_blocking",
            Self::HeaderToTrimmer => "header_to_trimmer",
            Self::PlyToPly => "ply_to_ply",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SheathingToJoist => "Sheathing to joists",
            Self::JoistBearing => "Joist bearing",
            Self::JoistToFlushBeam => "Joist to flush beam",
            Self::JoistToRim => "Joist to rim",
            Self::RimToSill => "Rim to sill plate",
            Self::BlockingToSill => "Blocking to sill plate",
            Self::SheathingToBlocking => "Sheathing to blocking",
            Self::HeaderToTrimmer => "Header to trimmer",
            Self::PlyToPly => "Plies together",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }
}

/// How a detail's fasteners repeat, for the schedule's counts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Repeat {
    /// `count` fasteners at each place the detail is used.
    Each { count: u32 },
    /// One fastener every `spacing_in` along the joined length.
    Along { spacing_in: f64 },
    /// Sheathing nailing: `edge_in` at panel edges, `field_in` in the field.
    Panel { edge_in: f64, field_in: f64 },
    /// One hardware piece (hanger, clip) at each place.
    Hardware,
}

/// What a detail can carry downward, for the load path.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Capacity {
    /// Not on the gravity path (or checked with the diaphragm instead).
    None,
    /// Bearing perpendicular to grain on the plate: Fc⊥ × bearing width ×
    /// bearing length (NDS 3.10).
    Bearing { fc_perp_psi: f64, length_in: f64 },
    /// An allowable load an engineer has entered from the maker or a test.
    Allowable { lb: f64 },
    /// On the load path, but nobody has entered what it carries yet.
    NotSet,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Detail {
    pub key: &'static str,
    pub name: &'static str,
    pub connection: Connection,
    /// As it reads in the schedule.
    pub fastener: &'static str,
    pub repeat: Repeat,
    pub capacity: Capacity,
    /// Where it comes from (a plan note, a maker's catalog, an office
    /// standard).
    pub source: &'static str,
    /// Typed from literature and not yet checked by an engineer.
    pub verify: bool,
}

/// Fc⊥ for Douglas Fir-Larch plates, psi (NDS Supplement Table 4A).
pub const DF_FC_PERP: f64 = 625.0;

/// The office detail library. Keys are stable: floors store them.
pub const DETAILS: &[Detail] = &[
    Detail { key: "sheathing-8d-6-12", name: "Floor sheathing nailing", connection: Connection::SheathingToJoist, fastener: "8d @ 6\" o.c. panel edges, 8d @ 12\" o.c. field", repeat: Repeat::Panel { edge_in: 6.0, field_in: 12.0 }, capacity: Capacity::None, source: "Rickert general notes, sheathing schedule (floor)", verify: false },
    Detail { key: "sheathing-10d-6-12", name: "Floor sheathing nailing, 10d", connection: Connection::SheathingToJoist, fastener: "10d @ 6\" o.c. panel edges, 10d @ 12\" o.c. field", repeat: Repeat::Panel { edge_in: 6.0, field_in: 12.0 }, capacity: Capacity::None, source: "Office standard", verify: true },
    Detail { key: "bearing-sawn-1.5", name: "Joist on plate, 1 1/2\" bearing", connection: Connection::JoistBearing, fastener: "(3) 8d toenails", repeat: Repeat::Each { count: 3 }, capacity: Capacity::Bearing { fc_perp_psi: DF_FC_PERP, length_in: 1.5 }, source: "IRC R502.6 minimum bearing; NDS 3.10", verify: false },
    Detail { key: "bearing-ijoist-1.75", name: "I-joist on plate, 1 3/4\" bearing", connection: Connection::JoistBearing, fastener: "(2) 8d nails, one each side of flange", repeat: Repeat::Each { count: 2 }, capacity: Capacity::Bearing { fc_perp_psi: DF_FC_PERP, length_in: 1.75 }, source: "Maker's minimum end bearing; NDS 3.10 on the plate", verify: true },
    Detail { key: "bearing-ijoist-3.5", name: "I-joist on plate, 3 1/2\" bearing", connection: Connection::JoistBearing, fastener: "(2) 8d nails, one each side of flange", repeat: Repeat::Each { count: 2 }, capacity: Capacity::Bearing { fc_perp_psi: DF_FC_PERP, length_in: 3.5 }, source: "Maker's intermediate bearing; NDS 3.10 on the plate", verify: true },
    Detail { key: "hanger-face-mount", name: "Face-mount joist hanger", connection: Connection::JoistToFlushBeam, fastener: "Face-mount hanger sized to the joist, all nail holes filled", repeat: Repeat::Hardware, capacity: Capacity::NotSet, source: "Engineer to pick the hanger and enter its allowable load", verify: true },
    Detail { key: "top-flange-hanger", name: "Top-flange joist hanger", connection: Connection::JoistToFlushBeam, fastener: "Top-flange hanger sized to the joist", repeat: Repeat::Hardware, capacity: Capacity::NotSet, source: "Engineer to pick the hanger and enter its allowable load", verify: true },
    Detail { key: "rim-end-nail-16d", name: "Rim to joist end", connection: Connection::JoistToRim, fastener: "(2) 16d end nails", repeat: Repeat::Each { count: 2 }, capacity: Capacity::None, source: "IRC Table R602.3(1)", verify: true },
    Detail { key: "rim-ijoist-10d", name: "Rim board to I-joist", connection: Connection::JoistToRim, fastener: "(2) 10d box nails, one each flange", repeat: Repeat::Each { count: 2 }, capacity: Capacity::None, source: "Maker's installation guide", verify: true },
    Detail { key: "rim-toenail-8d-6", name: "Rim to sill, toenailed", connection: Connection::RimToSill, fastener: "8d toenails @ 6\" o.c.", repeat: Repeat::Along { spacing_in: 6.0 }, capacity: Capacity::None, source: "IRC Table R602.3(1)", verify: true },
    Detail { key: "a35-each-block", name: "Blocking to sill, A35 clip", connection: Connection::BlockingToSill, fastener: "Simpson A35 each block", repeat: Repeat::Hardware, capacity: Capacity::None, source: "Rickert S-1 note (DTL D/SD1); lateral, checked with the diaphragm", verify: false },
    Detail { key: "blocking-10d-4", name: "Sheathing to blocking", connection: Connection::SheathingToBlocking, fastener: "10d @ 4\" o.c.", repeat: Repeat::Along { spacing_in: 4.0 }, capacity: Capacity::None, source: "Rickert S-1 note (DTL D/SD1)", verify: false },
    Detail { key: "header-hanger", name: "Header to trimmer, hanger", connection: Connection::HeaderToTrimmer, fastener: "Face-mount hanger sized to the header", repeat: Repeat::Hardware, capacity: Capacity::NotSet, source: "Engineer to pick the hanger and enter its allowable load", verify: true },
    Detail { key: "header-face-nail-16d", name: "Header to trimmer, face nailed", connection: Connection::HeaderToTrimmer, fastener: "(3) 16d end nails per ply", repeat: Repeat::Each { count: 6 }, capacity: Capacity::NotSet, source: "IRC R502.10 (headers up to 6 ft)", verify: true },
    Detail { key: "ply-16d-12", name: "Plies nailed together", connection: Connection::PlyToPly, fastener: "(2) rows 16d @ 12\" o.c.", repeat: Repeat::Along { spacing_in: 6.0 }, capacity: Capacity::None, source: "Office standard", verify: true },
    Detail { key: "ply-ijoist-filler", name: "I-joist plies with filler block", connection: Connection::PlyToPly, fastener: "Filler block, (10) 10d nails each side per 2 ft", repeat: Repeat::Along { spacing_in: 24.0 }, capacity: Capacity::None, source: "Maker's installation guide", verify: true },
];

pub fn detail(key: &str) -> Option<&'static Detail> {
    DETAILS.iter().find(|d| d.key == key)
}

/// Details that fit `connection`, for a swap menu.
pub fn details_for(connection: Connection) -> Vec<&'static Detail> {
    DETAILS.iter().filter(|d| d.connection == connection).collect()
}
