//! Example assemblies that ship with the suite.

use crate::model::{Assembly, Zone, ZoneKind};
use crate::sdf::Shape;

/// A starter: its key (stable, used by the API) and how to build it.
pub struct Starter {
    pub key: &'static str,
    pub name: &'static str,
    pub build: fn() -> Assembly,
}

/// Every starter that ships with the suite.
pub const ALL: &[Starter] = &[Starter {
    key: "spreader_bar_100t",
    name: "100t red tapered spreader bar",
    build: spreader_bar_100t,
}];

pub fn find(key: &str) -> Option<&'static Starter> {
    ALL.iter().find(|s| s.key == key)
}

/// The 100 t red tapered spreader bar, converted from the office's Rhino
/// model (25 plates, 30 fillet beads). Origin on the lift-hole centreline at
/// the web mid-plane and the web's bottom edge; inches.
///
/// Two zones are added as worked examples of boundaries-as-fields. Their
/// sizes are assumptions for the demo, not taken from the drawing:
/// * the main lift pin path (Ø3.50 pin in the Ø3.75 bore);
/// * a keep-out for the shackle's jaw either side of the lug.
pub fn spreader_bar_100t() -> Assembly {
    let mut asm: Assembly = serde_json::from_str(include_str!("starters/spreader_bar_100t.json"))
        .expect("the bundled spreader bar parses");
    asm.zones.push(Zone {
        mark: "Z1".into(),
        name: "Main lift pin path (Ø3.50 assumed)".into(),
        kind: ZoneKind::Clear,
        shape: Shape::Cylinder {
            a: [0.0, -4.0, 45.875],
            b: [0.0, 4.0, 45.875],
            r: 1.75,
        },
        hosts: vec![],
    });
    asm.zones.push(Zone {
        mark: "Z2".into(),
        name: "Shackle jaw keep-out (5.75 jaw assumed)".into(),
        kind: ZoneKind::KeepOut,
        shape: Shape::Union {
            of: vec![
                Shape::Cuboid {
                    min: [-4.0, 2.875, 40.0],
                    max: [4.0, 5.0, 58.0],
                },
                Shape::Cuboid {
                    min: [-4.0, -5.0, 40.0],
                    max: [4.0, -2.875, 58.0],
                },
            ],
        },
        hosts: vec![],
    });
    asm
}
