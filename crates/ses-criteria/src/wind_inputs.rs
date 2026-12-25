//! What an engineer may say about the wind beyond the site's own values
//! (ADR 0167): exposure by direction, a hill, a value typed in place of the
//! sheet's own with the reason for it, one block's own height or
//! enclosure, and the components (doors, windows, a mullion) to find
//! pressures for. All of it is blank by default, and a blank project keeps
//! none of it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::frame::Frame;
use crate::site::{DesignCriteria, WindExposure};
use crate::topo::Shape;
use crate::wind_building::{F, block_height, fmt};

/// Exposure for wind from each side; `None`: the site's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExposureFrom {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub north: Option<WindExposure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub south: Option<WindExposure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub east: Option<WindExposure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub west: Option<WindExposure>,
}

impl ExposureFrom {
    pub fn is_blank(&self) -> bool {
        *self == Self::default()
    }
}

/// Values typed in place of the sheet's own. `why` keeps a reason for each,
/// by the field's name.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindEntered {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gcpi: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kd_cc: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gust: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ke: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_a_ft: Option<f64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub why: BTreeMap<String, String>,
}

impl WindEntered {
    pub fn is_blank(&self) -> bool {
        *self == Self::default()
    }

    /// The fields an engineer may type over: id and the words for it.
    pub const FIELDS: [(&'static str, &'static str); 6] = [
        ("gcpi", "Internal pressure coefficient GCpi"),
        ("kd", "Directionality factor Kd, MWFRS"),
        ("kd_cc", "Directionality factor Kd, C&C"),
        ("gust", "Gust-effect factor G"),
        ("ke", "Ground elevation factor Ke"),
        ("edge_a_ft", "Edge zone width a"),
    ];

    pub fn get(&self, field: &str) -> Option<f64> {
        match field {
            "gcpi" => self.gcpi,
            "kd" => self.kd,
            "kd_cc" => self.kd_cc,
            "gust" => self.gust,
            "ke" => self.ke,
            "edge_a_ft" => self.edge_a_ft,
            _ => None,
        }
        .filter(|v| v.is_finite() && *v >= 0.0)
    }

    pub fn set(&mut self, field: &str, v: Option<f64>) {
        let v = v.filter(|v| v.is_finite() && *v >= 0.0);
        match field {
            "gcpi" => self.gcpi = v,
            "kd" => self.kd = v,
            "kd_cc" => self.kd_cc = v,
            "gust" => self.gust = v,
            "ke" => self.ke = v,
            "edge_a_ft" => self.edge_a_ft = v,
            _ => {}
        }
        if v.is_none() {
            self.why.remove(field);
        }
    }

    pub fn set_why(&mut self, field: &str, why: String) {
        if why.trim().is_empty() {
            self.why.remove(field);
        } else {
            self.why.insert(field.into(), why);
        }
    }

    /// "entered: per the wind tunnel report".
    pub fn source(&self, field: &str) -> String {
        match self.why.get(field) {
            Some(w) => format!("entered: {}", w.trim()),
            None => "entered, no reason given".into(),
        }
    }

    /// The typed values that say no reason.
    pub fn unexplained(&self) -> Vec<&'static str> {
        Self::FIELDS.iter().filter(|(f, _)| self.get(f).is_some() && !self.why.contains_key(*f)).map(|(_, l)| *l).collect()
    }
}

/// A hill, ridge or escarpment typed by its sizes (Fig. 26.8-1), in place
/// of the site's Kzt.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Topography {
    pub shape: Shape,
    /// H, height of the hill above the ground upwind, ft.
    pub height_ft: f64,
    /// Lh, from the crest upwind to half the height, ft.
    pub half_length_ft: f64,
    /// x, from the crest to the building, ft.
    #[serde(default)]
    pub crest_ft: f64,
    /// The building is on the downwind side of the crest.
    #[serde(default)]
    pub downwind: bool,
}

impl Default for Topography {
    fn default() -> Self {
        Self { shape: Shape::Ridge2d, height_ft: 0.0, half_length_ft: 0.0, crest_ft: 0.0, downwind: false }
    }
}

/// How torsional load cases are taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Torsion {
    /// Left out where the code lets it be, else shown.
    #[default]
    Auto,
    Include,
    Exempt,
}

/// One block's own wind values, blank where the building's hold.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockWindEntry {
    /// Mean roof height for wind, ft.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h_ft: Option<f64>,
    /// Row of Table 26.13-1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enclosure: Option<String>,
    /// Cp of a sloped roof with the wind across the ridge (Fig. 27.3-1,
    /// 10° or more), read by the engineer: windward and leeward.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cp_windward: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cp_leeward: Option<f64>,
}

impl BlockWindEntry {
    pub fn is_blank(&self) -> bool {
        *self == Self::default()
    }
}

/// Where on the building a component is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Wall4,
    /// Within a of a corner: the highest wall suction, so the start.
    #[default]
    Wall5,
    Roof1,
    Roof2,
    Roof3,
    Overhang1,
    Overhang2,
    Overhang3,
}

impl Place {
    pub const ALL: [Place; 8] = [Self::Wall5, Self::Wall4, Self::Roof1, Self::Roof2, Self::Roof3, Self::Overhang1, Self::Overhang2, Self::Overhang3];

    pub fn id(self) -> &'static str {
        match self {
            Self::Wall4 => "wall4",
            Self::Wall5 => "wall5",
            Self::Roof1 => "roof1",
            Self::Roof2 => "roof2",
            Self::Roof3 => "roof3",
            Self::Overhang1 => "overhang1",
            Self::Overhang2 => "overhang2",
            Self::Overhang3 => "overhang3",
        }
    }

    pub fn from_id(s: &str) -> Self {
        Self::ALL.into_iter().find(|p| p.id() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wall4 => "Zone 4, wall",
            Self::Wall5 => "Zone 5, wall corner",
            Self::Roof1 => "Zone 1, roof",
            Self::Roof2 => "Zone 2, roof",
            Self::Roof3 => "Zone 3, roof",
            Self::Overhang1 => "Zone 1, overhang",
            Self::Overhang2 => "Zone 2, overhang",
            Self::Overhang3 => "Zone 3, overhang",
        }
    }

    /// The roof zone's number, for a roof or an overhang.
    pub fn zone(self) -> Option<u8> {
        match self {
            Self::Wall4 | Self::Wall5 => None,
            Self::Roof1 | Self::Overhang1 => Some(1),
            Self::Roof2 | Self::Overhang2 => Some(2),
            Self::Roof3 | Self::Overhang3 => Some(3),
        }
    }

    pub fn overhang(self) -> bool {
        matches!(self, Self::Overhang1 | Self::Overhang2 | Self::Overhang3)
    }
}

/// How a component collects wind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Collects {
    /// A unit held on its edges (door, window, panel): width × height.
    #[default]
    Unit,
    /// A member spanning the height: span × the larger of its spacing and a
    /// third of its span (26.2).
    Member,
}

/// A door, a window, a mullion: anything the engineer wants C&C for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindComponent {
    /// Stays the same when the component is renamed: values are keyed by it.
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// The block it is on; `None`: the worst of them all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<String>,
    #[serde(default)]
    pub place: Place,
    #[serde(default)]
    pub collects: Collects,
    /// Width of a unit, or spacing of a member, ft.
    pub width_ft: f64,
    /// Height of a unit, or span of a member, ft.
    pub height_ft: f64,
    /// Effective wind area typed over the worked one, ft².
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_ft2: Option<f64>,
    /// GCp read by the engineer, for a shape the library has no figure for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gcp_in: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gcp_out: Option<f64>,
}

impl WindComponent {
    /// A new component with an id no other has.
    pub fn new(others: &[WindComponent]) -> Self {
        let n = others.iter().filter_map(|c| c.id.strip_prefix('c')?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        Self { id: format!("c{n}"), name: String::new(), block: None, place: Place::default(), collects: Collects::Unit, width_ft: 3.0, height_ft: 6.0 + 8.0 / 12.0, area_ft2: None, gcp_in: None, gcp_out: None }
    }

    pub fn sized(others: &[WindComponent], name: &str, width_ft: f64, height_ft: f64) -> Self {
        Self { name: name.into(), width_ft, height_ft, ..Self::new(others) }
    }

    pub fn title(&self) -> String {
        if self.name.trim().is_empty() { format!("Component {}", self.id.trim_start_matches('c')) } else { self.name.trim().to_string() }
    }
}

fn rank(e: WindExposure) -> u8 {
    match e {
        WindExposure::B => 0,
        WindExposure::C => 1,
        WindExposure::D => 2,
    }
}

/// The rougher of the two exposures loses: the one with the higher load.
fn worse(a: WindExposure, b: WindExposure) -> WindExposure {
    if rank(a) >= rank(b) { a } else { b }
}

/// Exposure for wind along one plan direction ("ns", "ew").
pub(crate) fn exposure_along(c: &DesignCriteria, dir: &str) -> WindExposure {
    let (e, site) = (&c.wind_building.exposure_from, c.wind_site.wind_exposure);
    let of = |v: Option<WindExposure>| v.unwrap_or(site);
    if dir == "ns" { worse(of(e.north), of(e.south)) } else { worse(of(e.east), of(e.west)) }
}

/// The one exposure the envelope procedure and C&C use: the direction with
/// the highest loads (26.7.4).
pub(crate) fn exposure_worst(c: &DesignCriteria) -> WindExposure {
    worse(exposure_along(c, "ns"), exposure_along(c, "ew"))
}

/// Kzt of a typed hill with its parts.
#[derive(Debug, Clone, PartialEq)]
pub struct HillKzt {
    pub k1: f64,
    pub k2: f64,
    pub k3: f64,
    pub kzt: f64,
    pub z: f64,
    /// Set when the hill is too low or too gentle to count (26.8.1).
    pub too_small: Option<String>,
}

/// Kzt from the typed hill at the lowest roof, where it is largest.
pub(crate) fn hill_kzt(c: &DesignCriteria, frame: &Frame) -> Option<HillKzt> {
    let t = c.wind_building.topography.filter(|t| t.height_ft > 0.0 && t.half_length_ft > 0.0)?;
    let z = c.building.blocks.iter().map(|b| block_height(c, b)).reduce(f64::min).unwrap_or(0.0);
    let exp = exposure_worst(c);
    let keys = [t.shape.id(), exp.id()];
    let read = |o: &str| frame.lookup(F, o, &keys).ok().map(|x| x.value);
    let (h, lh) = (t.height_ft, t.half_length_ft);
    let k1 = frame.eval(F, "K1", &[("K1r", read("K1r")?), ("H", h), ("Lh", lh)]).ok()?.value;
    let mu = read(if t.downwind { "mudown" } else { "muup" })?;
    let k2 = frame.eval(F, "K2", &[("xt", t.crest_ft.abs()), ("mut", mu), ("H", h), ("Lh", lh)]).ok()?.value;
    let k3 = frame.eval(F, "K3", &[("gt", read("gt")?), ("z", z), ("H", h), ("Lh", lh)]).ok()?.value;
    let kzt = frame.eval(F, "Kzt", &[("K1", k1), ("K2", k2), ("K3", k3)]).ok()?.value;
    let least = crate::topo::least_height_ft(exp);
    let too_small = if h < least {
        Some(format!("H {} ft is under {} ft for exposure {}", fmt(h), fmt(least), exp.id()))
    } else if h / lh < 0.2 {
        Some(format!("H/Lh {} is under 0.2", fmt(h / lh)))
    } else {
        None
    };
    Some(HillKzt { k1, k2, k3, kzt: if too_small.is_some() { 1.0 } else { kzt }, z, too_small })
}

/// Wind's factor in allowable stress design, from the adopted combinations.
pub(crate) fn asd_factor(c: &DesignCriteria) -> f64 {
    ses_codes::combos::combos(&c.asce7_key(), ses_codes::combos::Set::Asd).map(|v| v.iter().map(|r| r.w.abs()).fold(0.0, f64::max)).ok().filter(|f| *f > 0.0).unwrap_or(1.0)
}

/// The code's own value of everything that may be typed over, by the names
/// of [`WindEntered::FIELDS`] and `h/{block}`: what a blank box stands for.
/// Shown in the box, and beside a value typed in its place.
pub fn code_values(c: &DesignCriteria) -> BTreeMap<String, f64> {
    let mut c = c.clone();
    c.wind_building.entered = WindEntered::default();
    c.wind_building.least_dimension_ft = None;
    for b in c.wind_building.blocks.values_mut() {
        b.h_ft = None;
    }
    let frame = c.frame();
    let mut out = BTreeMap::new();
    if let Ok((cx, _)) = crate::wind_building::setup(&c, &frame) {
        for (k, v) in [("gcpi", cx.gcpi), ("kd", cx.kd), ("kd_cc", cx.kd_cc), ("gust", cx.g), ("ke", cx.ke)] {
            out.insert(k.to_string(), v);
        }
    }
    let mut widest = None::<f64>;
    for b in &c.building.blocks {
        let h = block_height(&c, b);
        out.insert(format!("h/{}", b.id), h);
        if !b.porch {
            let (l, _) = crate::wind_building::least_dimension(&c, b);
            out.insert(format!("lmin/{}", b.id), l);
            let a = crate::wind_building::edge_width(&c, &frame, l, h);
            widest = Some(widest.map_or(a, |x| x.max(a)));
        }
    }
    // Blocks may differ: the widest strip is the one shown.
    if let Some(a) = widest {
        out.insert("edge_a_ft".into(), a);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Block;

    #[test]
    fn the_codes_value_stays_known_under_a_typed_one() {
        let mut c = DesignCriteria::default();
        assert_eq!(code_values(&c)["kd"], 0.85, "known before there is a building");
        // 40 × 30 ft, eave 10 ft, 6:12: the mean roof is 3.75 ft over it.
        c.building.blocks = vec![Block::new("b1", "House")];
        c.building.blocks_edited();
        let before = code_values(&c);
        assert!((before["h/b1"] - 13.75).abs() < 1e-9);
        assert!((before["edge_a_ft"] - 3.0).abs() < 1e-9);
        for (f, _) in WindEntered::FIELDS {
            c.wind_building.entered.set(f, Some(0.5));
        }
        c.wind_building.blocks.insert("b1".into(), BlockWindEntry { h_ft: Some(25.0), ..Default::default() });
        assert_eq!(code_values(&c), before);
    }
}
