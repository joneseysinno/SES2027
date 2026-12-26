//! Read plan sheets from PDF (ADR 0016). A CAD export keeps its layers and
//! its lines, so a plan can be read as geometry, not as a picture: wall
//! lines become walls (centerline, thickness, openings), stair lines become
//! stair openings, and the title block gives the scale. What is read is a
//! proposal; the building's parts and framing take it only when accepted.

pub mod elevation;
pub mod facts;
pub mod notes;
pub mod pdf;
pub mod photo;
pub mod picture;
pub mod plan;
pub mod raster;
pub mod reissue;
pub mod sample;
mod sketch;
pub mod structural;
pub mod takeoff;
pub mod tiles;
pub mod words;

pub use elevation::{ElevOpening, Elevation, RoofEdge, elevations};
pub use facts::{FramingNote, LevelMark, RoofSeen, SetFacts, roofs_seen, set_facts};
pub use pdf::{Curve, Markup, PlacedImage, Sheet, Stroke, Text, page_count, read_all, read_page};
pub use photo::{About, Pictured, is_picture, picture_pdf, squared};
pub use raster::{ScanInfo, is_scan, read_all_any, read_page_any};
pub use structural::{Schedule, schedules};
pub use takeoff::{Find, SetTakeoff, Shape, Source, ViewTakeoff, read_set, read_sets, read_takeoff};
pub use plan::{Layers, OpeningKind, PlanView, PlanWall, Rect, WallOpening, parse_scale, plans};

#[cfg(test)]
mod tests;
