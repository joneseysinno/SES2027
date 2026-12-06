//! Read plan sheets from PDF (ADR 0016). A CAD export keeps its layers and
//! its lines, so a plan can be read as geometry, not as a picture: wall
//! lines become walls (centerline, thickness, openings), stair lines become
//! stair openings, and the title block gives the scale. What is read is a
//! proposal; the building's parts and framing take it only when accepted.

pub mod pdf;
pub mod plan;

pub use pdf::{Sheet, Stroke, Text, page_count, read_all, read_page};
pub use plan::{Layers, OpeningKind, PlanView, PlanWall, Rect, WallOpening, parse_scale, plans};

#[cfg(test)]
mod tests;
