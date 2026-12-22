//! The style table: what each kind of thing looks like, on every sheet.

use ses_calc::sketch::{Fill, LoadKind, Stroke};

/// Text height, px. Nothing on a picture is smaller than [`SMALL`].
pub const TEXT: f64 = 12.0;
/// Ticks and side notes.
pub const SMALL: f64 = 11.0;

pub const INK: &str = "#1b1f24";
/// Dimension lines, leaders.
pub const DIM: &str = "#2b6cb0";
/// Drawn behind words so a line close by never eats a letter.
pub const HALO: &str = "#ffffff";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub fill: &'static str,
    pub stroke: Option<&'static str>,
    pub width: f64,
    pub opacity: f64,
    pub dash: Option<[f64; 2]>,
    pub hatch: Hatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hatch {
    None,
    /// Aggregate: scattered specks.
    Concrete,
    /// Groups of short slanted strokes.
    Earth,
}

/// Cut material carries the heaviest outline (object lines about twice a
/// dimension line).
pub fn fill(f: Fill) -> Look {
    let look = |fill, stroke, width| Look { fill, stroke: Some(stroke), width, opacity: 1.0, dash: None, hatch: Hatch::None };
    match f {
        Fill::Concrete => Look { hatch: Hatch::Concrete, ..look("#dcdcdc", "#333333", 1.8) },
        Fill::Soil => Look { stroke: None, hatch: Hatch::Earth, ..look("#efe3c8", "", 0.0) },
        Fill::Structure => look("#b9c3cd", "#2f3942", 1.8),
        Fill::Snow => look("#d9ebf8", "#4f8fc0", 1.0),
        Fill::Diagram => Look { opacity: 0.85, ..look("#f6e3c4", "#a8680c", 1.1) },
        Fill::Opening => Look { dash: Some([4.0, 3.0]), ..look("#ffffff", "#555555", 1.0) },
    }
}

/// Color, width and dashes of a line.
pub fn stroke(s: Stroke) -> (&'static str, f64, Option<[f64; 2]>) {
    match s {
        Stroke::Ground => ("#7a5b2e", 2.2, None),
        Stroke::Outline => ("#333333", 1.2, None),
        Stroke::Hidden => ("#777777", 1.0, Some([5.0, 3.5])),
        Stroke::Rebar => ("#7b1e1e", 2.6, None),
        Stroke::Strut => ("#2b6cb0", 3.0, Some([8.0, 5.0])),
        Stroke::Tie => ("#c0392b", 3.0, None),
    }
}

/// One color per load type on every sheet. The letter always goes with it
/// (in the label), so a black-and-white print still reads.
pub fn load(k: LoadKind) -> &'static str {
    match k {
        LoadKind::Dead => "#4d5a66",
        LoadKind::Live => "#1d6fb8",
        LoadKind::RoofLive => "#1d6fb8",
        LoadKind::Snow => "#0b8fa3",
        LoadKind::Wind => "#2a7f4f",
        LoadKind::Seismic => "#c0392b",
        LoadKind::Earth => "#8a5a1c",
        LoadKind::Combined => "#6a3d9a",
        LoadKind::Reaction => "#1b1f24",
    }
}
