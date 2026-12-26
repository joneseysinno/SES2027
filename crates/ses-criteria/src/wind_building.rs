//! Wind on the building, main wind force resisting system (ASCE 7 Ch. 26
//! to 28): velocity pressure at each block's mean roof height, the
//! pressure on each face (walls by side, roof) in each wind direction, and
//! wind base shear, by the envelope procedure (Ch. 28) where the block is
//! low-rise and by the directional procedure (Ch. 27) otherwise.
//! Components and cladding (Ch. 30) are their own sheet ([`crate::wind_cc`]).
//! Coefficients and equations come from the adopted edition in the code
//! library; Rust only picks cases and adds up forces. The blocks are the
//! roof systems' projection. This sheet does not declare a wall or a roof
//! of its own: every pressure and force names the building parts it acts
//! on (`SheetLine::on`), which the server saves as `value.on` edges.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_calc::sketch::{Fill, Item, Sketch, View};

use crate::frame::{Cited, Frame};
use crate::geometry::{Axis, Block, RoofForm};
use crate::parts::Structure;
use crate::sheet::{SheetLine, SheetPod};
use crate::site::{DesignCriteria, WindExposure};
use crate::wind_inputs::{BlockWindEntry, ExposureFrom, Topography, Torsion, WindComponent, WindEntered, exposure_along, exposure_worst, hill_kzt};

pub(crate) const F: &str = "ASCE 7";
/// Gust-effect factor of a rigid building (26.11.1).
pub(crate) const G_RIGID: f64 = 0.85;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindMethod {
    /// Envelope (Ch. 28) where the block is low-rise, directional otherwise.
    #[default]
    Auto,
    /// Directional (Ch. 27) for every block.
    Directional,
}

/// Building wind inputs (stored on the criteria record).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindBuildingCriteria {
    /// Row of Table 26.13-1 (`enclosed`, `partially_enclosed`...).
    #[serde(default = "enclosed")]
    pub enclosure: String,
    /// Effective wind area of cladding (sheathing, siding, roofing and
    /// their fasteners), ft². Framing areas follow from the parts.
    #[serde(default = "ten")]
    pub cc_area_ft2: f64,
    /// Effective wind area of a wall stud, ft²; `None` = span × span/3
    /// from the tallest story (26.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_framing_ft2: Option<f64>,
    /// Effective wind area of a roof truss or rafter, ft²; `None` = from
    /// the roof's span and the Roof framing pick (26.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof_framing_ft2: Option<f64>,
    #[serde(default)]
    pub method: WindMethod,
    /// Least horizontal dimension of the building, ft: decides low-rise and
    /// the zone width a. `None` = the smaller side of the rectangle around
    /// the blocks that stand together ([`least_dimension`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least_dimension_ft: Option<f64>,
    /// Exposure for wind from each side (26.7.4); blank sides take the site's.
    #[serde(default, skip_serializing_if = "ExposureFrom::is_blank")]
    pub exposure_from: ExposureFrom,
    /// A hill typed by its sizes, in place of the site's Kzt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topography: Option<Topography>,
    /// All openings in walls and roof, ft², and the one open volume inside,
    /// ft³: a partially enclosed building may reduce GCpi (26.13.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openings_ft2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_ft3: Option<f64>,
    #[serde(default, skip_serializing_if = "is_auto")]
    pub torsion: Torsion,
    /// Values typed in place of the sheet's own.
    #[serde(default, skip_serializing_if = "WindEntered::is_blank")]
    pub entered: WindEntered,
    /// One block's own values, by block id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blocks: BTreeMap<String, BlockWindEntry>,
    /// Stud and roof member spacing for the framing areas, in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stud_spacing_in: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof_spacing_in: Option<f64>,
    /// Take the 10% off wall GCp where the roof is 10° or less (Fig. 30.3-1).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wall_reduction: bool,
    /// Doors, windows and anything else to find pressures for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<WindComponent>,
}

fn is_auto(t: &Torsion) -> bool {
    *t == Torsion::Auto
}

fn enclosed() -> String {
    "enclosed".into()
}

fn ten() -> f64 {
    10.0
}

impl Default for WindBuildingCriteria {
    fn default() -> Self {
        Self { enclosure: enclosed(), cc_area_ft2: ten(), wall_framing_ft2: None, roof_framing_ft2: None, method: WindMethod::Auto, least_dimension_ft: None, exposure_from: ExposureFrom::default(), topography: None, openings_ft2: None, volume_ft3: None, torsion: Torsion::Auto, entered: WindEntered::default(), blocks: BTreeMap::new(), stud_spacing_in: None, roof_spacing_in: None, wall_reduction: false, components: Vec::new() }
    }
}

/// Wind base shear of one block in one direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockWind {
    pub id: String,
    pub h: f64,
    pub qh: f64,
    pub envelope: bool,
    /// Wind blowing north-south (on the long x faces) and east-west, kips.
    pub shear_ns: f64,
    pub shear_ew: f64,
    /// The code's least shear (27.1.5, 28.3.4), kips, north-south and
    /// east-west, for the check on the summary.
    #[serde(skip)]
    pub least: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WindBuildingSheet {
    pub pods: Vec<SheetPod>,
    pub views: Vec<View>,
    pub blocks: Vec<BlockWind>,
    pub shear_ns: f64,
    pub shear_ew: f64,
    pub notes: Vec<String>,
}

pub(crate) fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{v:.0}") } else if v.abs() >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") }
}

/// Linear interpolation over the table rows at `loc` whose first key is
/// `first` and whose second key is a number, clamped at the ends.
pub(crate) fn interp(frame: &Frame, loc: &str, first: &str, output: &str, x: f64) -> Option<f64> {
    let (_, t) = frame.table(F, loc)?;
    let i = t.outputs.iter().position(|o| o == output)?;
    let mut pts: Vec<(f64, f64)> = t
        .rows
        .iter()
        .filter(|r| r.keys.first().is_some_and(|k| k == first))
        .filter_map(|r| Some((r.keys.get(1)?.parse::<f64>().ok()?, r.values.get(i).copied().flatten()?)))
        .collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (first_pt, last_pt) = (*pts.first()?, *pts.last()?);
    if x <= first_pt.0 {
        return Some(first_pt.1);
    }
    if x >= last_pt.0 {
        return Some(last_pt.1);
    }
    pts.windows(2).find(|w| x >= w[0].0 && x <= w[1].0).map(|w| {
        let t = (x - w[0].0) / (w[1].0 - w[0].0);
        w[0].1 + t * (w[1].1 - w[0].1)
    })
}

/// Cp of the two slopes with the wind across a ridge (Fig. 27.3-1). The
/// windward slope has two values, and both have to be looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RidgeCp {
    /// Windward slope, the value that lifts.
    pub(crate) lift: f64,
    /// Windward slope, the value that pushes.
    pub(crate) push: f64,
    pub(crate) leeward: f64,
}

/// Slopes the figure has a column for, degrees.
pub(crate) const WINDWARD_AT: [u32; 7] = [10, 15, 20, 25, 30, 35, 45];
pub(crate) const LEEWARD_AT: [u32; 3] = [10, 15, 20];
/// Where the figure goes over to 0.01θ.
const STEEP_DEG: f64 = 60.0;

/// The figure at slope `theta` (10° or more) and `hl` = h/L, straight
/// between its rows and columns. Its 0.0 entries keep each of the two
/// windward values to one sign on the way.
pub(crate) fn ridge_cp(frame: &Frame, hl: f64, theta: f64) -> Option<RidgeCp> {
    let read = |side: &str, at: u32, out: &str| interp(frame, "Fig. 27.3-1", &format!("{side}_{at}"), out, hl);
    let along = |side: &str, at: &[u32], out: &str, last: Option<f64>| {
        let mut pts = at.iter().map(|a| Some((f64::from(*a), read(side, *a, out)?))).collect::<Option<Vec<_>>>()?;
        pts.extend(last.map(|v| (STEEP_DEG, v)));
        let end = *pts.last()?;
        let k = pts.windows(2).find(|w| theta <= w[1].0);
        Some(k.map_or(end.1, |w| w[0].1 + ((theta - w[0].0) / (w[1].0 - w[0].0)).max(0.0) * (w[1].1 - w[0].1)))
    };
    let steep = |t: f64| frame.eval_at_output(F, "Fig. 27.3-1", "Cp60", &[("theta", t)]).ok().map(|c| c.value);
    Some(RidgeCp {
        lift: along("windward", &WINDWARD_AT, "Cp", Some(0.0))?,
        push: if theta >= STEEP_DEG { steep(theta)? } else { along("windward", &WINDWARD_AT, "Cpalt", Some(steep(STEEP_DEG)?))? },
        leeward: along("leeward", &LEEWARD_AT, "Cp", None)?,
    })
}

#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a> {
    pub(crate) frame: &'a Frame<'a>,
    pub(crate) v: f64,
    pub(crate) kzt: f64,
    pub(crate) ke: f64,
    pub(crate) alpha: f64,
    pub(crate) zg: f64,
    pub(crate) kd: f64,
    pub(crate) kd_cc: f64,
    pub(crate) gcpi: f64,
    pub(crate) g: f64,
}

impl<'a> Ctx<'a> {
    /// The same wind with the terrain of exposure `e`.
    fn exposed(&self, e: WindExposure) -> Ctx<'a> {
        match terrain(self.frame, e) {
            Some((alpha, zg)) => Ctx { alpha, zg, ..*self },
            None => *self,
        }
    }

    /// The wind on `b`, which may have an enclosure of its own.
    pub(crate) fn on_block(&self, c: &DesignCriteria, b: &Block) -> Ctx<'a> {
        let own = c.wind_building.blocks.get(&b.id).and_then(|e| e.enclosure.as_deref());
        match own {
            Some(row) => Ctx { gcpi: internal(c, self.frame, row).map_or(self.gcpi, |g| g.0), ..*self },
            None => *self,
        }
    }

    pub(crate) fn ev(&self, loc: &str, vars: &[(&str, f64)]) -> Option<Cited> {
        self.frame.eval_at(F, loc, vars).ok()
    }

    pub(crate) fn kz(&self, z: f64) -> Option<Cited> {
        self.frame.eval(F, "Kz", &[("z", z), ("zg", self.zg), ("alpha", self.alpha)]).ok()
    }

    /// Velocity pressure at `z` (Kd included where the edition puts it in qz).
    pub(crate) fn qz(&self, z: f64, kd: f64) -> Option<(f64, Cited, Cited)> {
        let kz = self.kz(z)?;
        let q = self.frame.eval(F, "qz", &[("Kz", kz.value), ("Kzt", self.kzt), ("Kd", kd), ("Ke", self.ke), ("Vw", self.v)]).ok()?;
        Some((q.value, kz, q))
    }

    /// Net MWFRS wind pressure for a GCpf difference (envelope), no GCpi.
    pub(crate) fn p_env(&self, qh: f64, gcpf: f64) -> Option<f64> {
        self.ev("Eq. 28.3-1", &[("qh", qh), ("Kd", self.kd), ("GCpf", gcpf), ("GCpi", 0.0)]).map(|c| c.value)
    }

    /// External MWFRS pressure on a surface (directional), no GCpi.
    pub(crate) fn p_dir(&self, q: f64, cp: f64) -> Option<f64> {
        self.ev("Eq. 27.3-1", &[("qz", q), ("Kd", self.kd), ("G", self.g), ("Cp", cp), ("qi", q), ("GCpi", 0.0)]).map(|c| c.value)
    }

    /// Worst C&C pressure for `gcp` with ±GCpi.
    pub(crate) fn p_cc(&self, qh: f64, gcp: f64) -> Option<f64> {
        let gcpi = if gcp >= 0.0 { -self.gcpi } else { self.gcpi };
        self.ev("Eq. 30.3-1", &[("qh", qh), ("Kd", self.kd_cc), ("GCp", gcp), ("GCpi", gcpi)]).map(|c| c.value)
    }
}

/// Wind height h: the eave where the slope is 10° or less, else the mean
/// roof height (26.2).
pub fn wind_height(b: &Block) -> f64 {
    if b.slope_deg() <= 10.0 { b.eave_ft } else { b.mean_roof_ft() }
}

/// Terrain constants α and zg of an exposure.
fn terrain(frame: &Frame, e: WindExposure) -> Option<(f64, f64)> {
    let read = |o: &str| frame.lookup(F, o, &[e.id()]).ok().map(|x| x.value);
    Some((read("alpha")?, read("zg")?))
}

/// GCpi of an enclosure row, cut for a large open volume where it applies,
/// and where the number comes from.
fn internal(c: &DesignCriteria, frame: &Frame, enclosure: &str) -> Option<(f64, Cited, String)> {
    let g = frame.lookup(F, "GCpi", &[enclosure]).ok()?;
    let words = enclosure.replace('_', " ");
    let wb = &c.wind_building;
    if enclosure == "partially_enclosed"
        && let (Some(ao), Some(vi)) = (wb.openings_ft2.filter(|v| *v > 0.0), wb.volume_ft3.filter(|v| *v > 0.0))
        && let Ok(r) = frame.eval(F, "Ri", &[("Aog", ao), ("Vi", vi)])
    {
        return Some((g.value * r.value, r, format!("{words}, {} × the large-volume factor", fmt(g.value))));
    }
    Some((g.value, g, words))
}

/// The height wind on `b` is taken at: typed, else [`wind_height`], and for
/// a porch the house's: it is an extension of the building's roof (28.3.3).
pub(crate) fn block_height(c: &DesignCriteria, b: &Block) -> f64 {
    let typed = |b: &Block| c.wind_building.blocks.get(&b.id).and_then(|e| e.h_ft).filter(|h| *h > 0.0);
    if let Some(h) = typed(b) {
        return h;
    }
    if !b.porch {
        return wind_height(b);
    }
    c.building
        .blocks
        .iter()
        .filter(|x| !x.porch && crate::geometry::shared_edge(b, x).is_some())
        .map(|x| typed(x).unwrap_or_else(|| wind_height(x)))
        .fold(wind_height(b), f64::max)
}

/// Edge zone width a: typed, else the figure's rule.
pub(crate) fn edge_width(c: &DesignCriteria, frame: &Frame, lmin: f64, h: f64) -> f64 {
    c.wind_building.entered.get("edge_a_ft").filter(|a| *a > 0.0).unwrap_or_else(|| frame.eval(F, "a", &[("Lmin", lmin), ("h", h)]).map_or(3.0, |x| x.value))
}

/// Blocks this close in plan are one building, ft (blocks drawn a hair
/// apart at a valley still stand together).
const TOGETHER_FT: f64 = 1.0;

/// The least horizontal dimension of the building `b` is part of, and where
/// it comes from. ASCE 7 means the building's, not one wing's: a 12 ft wide
/// wing of a 50 ft house is not a 12 ft wide building.
pub(crate) fn least_dimension(c: &DesignCriteria, b: &Block) -> (f64, String) {
    if let Some(v) = c.wind_building.least_dimension_ft.filter(|v| *v > 0.0) {
        return (v, "entered".into());
    }
    let blocks: Vec<&Block> = c.building.blocks.iter().filter(|x| !x.porch).collect();
    let near = |p: &Block, q: &Block| {
        p.x <= q.x1() + TOGETHER_FT && q.x <= p.x1() + TOGETHER_FT && p.y <= q.y1() + TOGETHER_FT && q.y <= p.y1() + TOGETHER_FT
    };
    let mut group = vec![b];
    let mut i = 0;
    while i < group.len() {
        for x in &blocks {
            if !group.iter().any(|g| g.id == x.id) && near(group[i], x) {
                group.push(x);
            }
        }
        i += 1;
    }
    let lo = |f: fn(&Block) -> f64| group.iter().map(|g| f(g)).fold(f64::MAX, f64::min);
    let hi = |f: fn(&Block) -> f64| group.iter().map(|g| f(g)).fold(f64::MIN, f64::max);
    let l = (hi(Block::x1) - lo(|g| g.x)).min(hi(Block::y1) - lo(|g| g.y));
    let from = if group.len() == 1 { "smaller plan side".to_string() } else { format!("smaller side around the {} blocks that stand together", group.len()) };
    (l, from)
}

/// The parts of the building, made from the blocks when it has none (an
/// older project, a golden case): the roof's id is the block id either way.
pub(crate) fn structure(c: &DesignCriteria) -> std::borrow::Cow<'_, Structure> {
    if c.building.parts.is_empty() {
        std::borrow::Cow::Owned(Structure::from_blocks(&c.building.blocks))
    } else {
        std::borrow::Cow::Borrowed(&c.building.parts)
    }
}

/// "north and south walls (4)".
pub(crate) fn walls_label(axis: Axis, ids: &[String]) -> String {
    let sides = match axis {
        Axis::Y => "north and south walls",
        Axis::X => "east and west walls",
    };
    format!("{sides} ({})", ids.len())
}

/// The other plan axis.
pub(crate) fn across(axis: Axis) -> Axis {
    match axis {
        Axis::X => Axis::Y,
        Axis::Y => Axis::X,
    }
}

/// Said by both sheets while there is no building: the site's own wind
/// numbers still show.
pub(crate) const NO_BUILDING: &str = "Type the building in the Building table, or draw it in Drafting, to get wind pressures and forces.";

/// What both wind sheets start from: the velocity-pressure context and the
/// lines that say where its numbers come from.
pub(crate) fn setup<'a>(c: &DesignCriteria, frame: &'a Frame<'a>) -> Result<(Ctx<'a>, Vec<SheetLine>), String> {
    if !(c.wind_site.wind_speed_mph > 0.0) {
        return Err("Enter the basic wind speed on Site criteria.".into());
    }
    let w = &c.wind_site;
    let wb = &c.wind_building;
    let en = &wb.entered;
    let exposure = exposure_worst(c);
    let exp = exposure.id();
    let exp_from = if wb.exposure_from.is_blank() { "Site criteria" } else { "worst of the four directions" };
    let Some((alpha, zg)) = terrain(frame, exposure) else {
        return Err(format!("{} has no terrain constants for exposure {exp}.", frame.edition_id(F)));
    };
    let ke = en.get("ke").unwrap_or_else(|| frame.eval(F, "Ke", &[("zgr", c.site.elevation_ft.unwrap_or(0.0))]).map_or(1.0, |k| k.value));
    let kd = frame.lookup(F, "Kd", &["building_mwfrs"]).ok();
    let kd_cc = frame.lookup(F, "Kd", &["building_cc"]).ok();
    let gcpi = internal(c, frame, &wb.enclosure);
    let hill = hill_kzt(c, frame);
    let site_kzt = if w.kzt > 0.0 { w.kzt } else { 1.0 };
    let cx = Ctx {
        frame,
        v: w.wind_speed_mph,
        kzt: hill.as_ref().map_or(site_kzt, |k| k.kzt),
        ke,
        alpha,
        zg,
        kd: en.get("kd").unwrap_or_else(|| kd.as_ref().map_or(0.85, |k| k.value)),
        kd_cc: en.get("kd_cc").unwrap_or_else(|| kd_cc.as_ref().map_or(0.85, |k| k.value)),
        gcpi: en.get("gcpi").unwrap_or_else(|| gcpi.as_ref().map_or(0.18, |g| g.0)),
        g: en.get("gust").unwrap_or(G_RIGID),
    };
    let cite = |loc: &str| frame.cite(F, loc);
    let said = |field: &str, own: &str| if en.get(field).is_some() { en.source(field) } else { own.to_string() };
    let mut common = vec![
        SheetLine::num("wind_building/v", "V", "Basic wind speed", w.wind_speed_mph, "mph", "Site criteria").cite(cite("26.5")),
        SheetLine::text("wind_building/exposure", "Exposure", exp, exp_from).cite(cite("26.7")),
        SheetLine::num("wind_building/alpha", "α", "Terrain exponent", alpha, "", format!("exposure {exp}")).cite(cite("Table 26.11-1")),
        SheetLine::num("wind_building/zg", "zg", "Gradient height", zg, "ft", format!("exposure {exp}")).cite(cite("Table 26.11-1")),
    ];
    common.push(SheetLine::num("wind_building/ke", "Ke", "Ground elevation factor", ke, "", said("ke", &c.site.elevation_ft.map_or("sea level".into(), |e| format!("ground at {} ft", fmt(e))))).cite(cite("Table 26.9-1")));
    if hill.is_none() {
        common.push(SheetLine::num("wind_building/kzt", "Kzt", "Topographic factor", site_kzt, "", "Site criteria").cite(cite("26.8")));
    }
    if let Some(k) = &hill {
        let (loc, at) = ("Fig. 26.8-1", format!("at z = {} ft, the lowest roof", fmt(k.z)));
        common.push(SheetLine::num("wind_building/k1", "K1", "Hill: shape and speed-up", k.k1, "", "from H/Lh").cite(cite(loc)));
        common.push(SheetLine::num("wind_building/k2", "K2", "Hill: distance from the crest", k.k2, "", "from x/Lh").cite(cite(loc)));
        common.push(SheetLine::num("wind_building/k3", "K3", "Hill: height above ground", k.k3, "", at).cite(cite(loc)));
        let from = k.too_small.as_ref().map_or("(1 + K1 K2 K3)²; replaces the site's Kzt here".to_string(), |w| format!("the hill does not count: {w} (26.8.1)"));
        common.push(SheetLine::num("wind_building/kzt", "Kzt", "Topographic factor, typed hill", k.kzt, "", from).cite(cite("Eq. 26.8-1")));
    }
    if let Some(k) = &kd {
        common.push(SheetLine::num("wind_building/kd", "Kd", "Directionality factor, MWFRS", cx.kd, "", said("kd", "buildings")).cite(Some(k.cite.clone())).value_of("wind.kd"));
    }
    if let Some(k) = &kd_cc {
        common.push(SheetLine::num("wind_building/kd_cc", "Kd", "Directionality factor, components and cladding", cx.kd_cc, "", said("kd_cc", "buildings")).cite(Some(k.cite.clone())));
    }
    if let Some((_, g, from)) = &gcpi {
        common.push(SheetLine::num("wind_building/gcpi", "GCpi", "Internal pressure coefficient (±)", cx.gcpi, "", said("gcpi", from)).cite(Some(g.cite.clone())).value_of("wind.gcpi"));
    }
    common.push(SheetLine::num("wind_building/g", "G", "Gust-effect factor", cx.g, "", said("gust", "rigid building")).cite(cite("26.11.1")));
    Ok((cx, common))
}

/// The lines of Chapter 26 that belong to the site: speed, exposure,
/// topography and elevation. The end of the chapter (directionality, gust
/// effect, enclosure, internal pressure) is about the building.
const SITE_LINES: [&str; 9] = ["v", "exposure", "alpha", "zg", "ke", "k1", "k2", "k3", "kzt"];

/// [`setup`]'s lines as two pods: the site's, and the building's as `title`.
pub(crate) fn factor_pods(lines: Vec<SheetLine>, title: &str, notes: Vec<String>) -> [SheetPod; 2] {
    let (site, building) = lines.into_iter().partition(|l| l.key.rsplit('/').next().is_some_and(|k| SITE_LINES.contains(&k)));
    [
        SheetPod { id: "site".into(), title: "Wind at the site (Ch. 26)".into(), lines: site, notes: vec![] },
        SheetPod { id: "common".into(), title: title.into(), lines: building, notes },
    ]
}

/// The building wind sheet (MWFRS) in `frame`: velocity pressure, the
/// pressure on each face of each block in each wind direction, and the
/// wind shear. Every pressure and force is linked to the parts it acts on.
pub fn wind_building(c: &DesignCriteria, frame: &Frame) -> WindBuildingSheet {
    let mut out = WindBuildingSheet::default();
    let (cx, common) = match setup(c, frame) {
        Ok(s) => s,
        Err(note) => {
            out.notes.push(note);
            return out;
        }
    };
    let wb = &c.wind_building;
    let exp = exposure_worst(c).id();
    let cite = |loc: &str| frame.cite(F, loc);
    out.pods.extend(factor_pods(common, "Building wind factors (end of Ch. 26)", vec!["Components and cladding (studs, sheathing, roof framing) are on their own sheet: Wind C&C.".into()]));
    if c.building.blocks.is_empty() {
        out.notes.push(NO_BUILDING.into());
        return out;
    }
    let parts = structure(c);
    let bare = wb.entered.unexplained();
    if !bare.is_empty() {
        out.notes.push(format!("Typed over without a reason: {}. Give one on the input page; it prints beside the value.", bare.join(", ")));
    }

    let pminw = frame.eval_at(F, "27.1.5", &[]).map_or(16.0, |p| p.value);
    let pminr = frame.eval_at_output(F, "27.1.5", "pminr", &[]).map_or(8.0, |p| p.value);
    let gcpoh = frame.eval(F, "GCpoh", &[]).ok();
    let cpoh = frame.eval(F, "Cpoh", &[]).ok();
    let z = |case: &str, th: f64, zone: &str| interp(frame, "Fig. 28.3-1", case, zone, th).unwrap_or(0.0);
    for b in &c.building.blocks {
        let k = |f: &str| format!("wind_building/{}/{f}", b.id);
        let h = block_height(c, b);
        let entry = wb.blocks.get(&b.id);
        let cx = cx.on_block(c, b);
        let title = if b.porch { format!("{}: wind on the porch roof", b.name) } else { format!("{}: main wind force resisting system", b.name) };
        frame.at(&title);
        let Some((qh, kz, qc)) = cx.qz(h, cx.kd) else { continue };
        let roof = vec![b.id.clone()];
        let roof_label = format!("roof ({})", b.name);
        if b.porch {
            // A porch roof has no walls of its own: no story shear here;
            // its roof is loaded like a roof overhang, bottom and top.
            out.pods.push(porch_pod(&cx, b, h, qh, &kz, &qc, gcpoh.as_ref(), &z, &cite));
            out.blocks.push(BlockWind { id: b.id.clone(), h, qh, envelope: true, shear_ns: 0.0, shear_ew: 0.0, least: [0.0; 2] });
            continue;
        }
        let faces = parts.faces(&b.id);
        let (lmin, lmin_from) = least_dimension(c, b);
        let low_rise = h <= 60.0 && h <= lmin;
        let envelope = low_rise && wb.method == WindMethod::Auto;
        let mut lines = vec![
            SheetLine::num(&k("h"), "h", "Mean roof height for wind", h, "ft", if entry.is_some_and(|e| e.h_ft.is_some()) { "entered" } else if b.slope_deg() <= 10.0 { "eave (slope 10° or less)" } else { "mean roof" }).cite(cite("26.2")).value_of("wind.mean_roof_height"),
            SheetLine::num(&k("kz"), "Kh", "Exposure coefficient at h", kz.value, "", format!("exposure {exp}")).cite(Some(kz.cite.clone())),
            SheetLine::num(&k("qh"), "qh", "Velocity pressure at h", qh, "psf", "0.00256 Kh Kzt Ke V²").cite(Some(qc.cite.clone())).value_of("wind.qz"),
            SheetLine::num(&k("lmin"), "Lmin", "Least horizontal dimension of the building", lmin, "ft", lmin_from).cite(cite("26.2")).value_of("wind.least_dimension"),
            SheetLine::text(
                &k("method"),
                "MWFRS method",
                if envelope {
                    "Envelope (Ch. 28)".to_string()
                } else if low_rise {
                    "Directional (Ch. 27), chosen".to_string()
                } else if h > 60.0 {
                    format!("Directional (Ch. 27): h {} ft is over 60 ft", fmt(h))
                } else {
                    format!("Directional (Ch. 27): h {} ft is over the least dimension {} ft", fmt(h), fmt(lmin))
                },
                "low-rise check",
            )
            .cite(cite("28.1")),
        ];
        // Internal pressure pushes out on (or pulls in on) every wall and
        // the roof alike; it cancels in the shear but not on a surface.
        let pi = if envelope {
            cx.ev("Eq. 28.3-1", &[("qh", qh), ("Kd", cx.kd), ("GCpf", 0.0), ("GCpi", cx.gcpi)])
        } else {
            cx.ev("Eq. 27.3-1", &[("qz", qh), ("Kd", cx.kd), ("G", cx.g), ("Cp", 0.0), ("qi", qh), ("GCpi", cx.gcpi)])
        };
        if let Some(pi) = pi {
            let mut all = faces.all();
            all.extend(roof.iter().cloned());
            lines.push(
                SheetLine::num(&k("pi"), "pi", "Internal pressure, on every wall and the roof (±)", pi.value.abs(), "psf", format!("qh Kd GCpi, GCpi ±{}", fmt(cx.gcpi)))
                    .cite(cite("Table 26.13-1"))
                    .value_of("wind.internal_pressure")
                    .on(all, format!("{} and {roof_label}", if faces.walls.is_empty() { "no walls".to_string() } else { format!("all walls ({})", faces.walls.len()) })),
            );
        }
        let a = edge_width(c, frame, lmin, h);
        let theta = b.slope_deg();
        // Wind blowing north-south loads the x faces (width B = length).
        let dirs = [("ns", "north-south", b.length, b.width, Axis::Y), ("ew", "east-west", b.width, b.length, Axis::X)];
        let mut shears = [0.0, 0.0];
        let mut floors = [0.0; 2];
        let (twists, twist_words) = torsion(c, h);
        // The lowest roof coefficient of either direction: field, end zones.
        let mut lift = [0.0f64, 0.0];
        for (di, (dk, dname, wall_b, along, wind_axis)) in dirs.iter().enumerate() {
            frame.at(&title);
            let normal = faces.facing(*wind_axis);
            let normal_label = walls_label(*wind_axis, &normal);
            let side = faces.facing(across(*wind_axis));
            let side_label = walls_label(across(*wind_axis), &side);
            let mut faces_lines: Vec<SheetLine> = Vec::new();
            let kd = |f: &str| k(&format!("{dk}/{f}"));
            // Wall area facing the wind: B times the wall height, plus the
            // gable triangle when the wind runs along a gable's ridge.
            // A mono roof shows its triangle at the ends and its whole rise
            // on the high wall.
            let across_ridge = b.ridge != *wind_axis;
            let rise = b.rise_ft();
            let upper = match (b.roof, across_ridge) {
                (RoofForm::Gable | RoofForm::Mono, false) => 0.5 * rise * wall_b,
                (RoofForm::Mono, true) => rise * wall_b,
                _ => 0.0,
            };
            let area = wall_b * b.eave_ft + upper;
            // The sloped roof seen from the wind: the roof's rise along a
            // gable, the hip's trapezoid across the ridge and triangle
            // along it.
            let roof_area = match (b.roof, across_ridge) {
                (RoofForm::Gable, true) => rise * wall_b,
                (RoofForm::Hip, true) => rise * (wall_b - b.run_ft()).max(0.5 * wall_b),
                (RoofForm::Hip, false) => 0.5 * rise * wall_b,
                _ => 0.0,
            };
            // The part of the wall the roof diaphragm picks up: the top
            // half of the top story, the parapet and what stands above.
            let story = if faces.story_ft > 0.0 { faces.story_ft } else { b.eave_ft / f64::from(b.stories.max(1)) };
            let top_area = wall_b * (story.min(b.eave_ft) / 2.0) + upper;
            // A parapet has wind on both sides, at the pressure of its top
            // (27.3.4, 28.3.2).
            let hp = b.parapet_ft.max(0.0);
            let dcx = if envelope { cx } else { cx.exposed(exposure_along(c, dk)) };
            let p_par = if hp > 0.0 { parapet(&dcx, b.eave_ft + hp, if envelope { "28.3.2" } else { "27.3.4" }) } else { 0.0 };
            let f_par = p_par * hp * wall_b;
            let least = pminw * (area + hp * wall_b) + pminr * roof_area;
            floors[usize::from(*dk == "ew")] = least / 1000.0;
            // Directional: walls (net of windward and leeward).
            let lb = along / wall_b;
            let cp_lw = interp(frame, "Fig. 27.3-1", "leeward_wall", "Cp", lb).unwrap_or(-0.5);
            // The directional procedure takes the exposure of its own wind.
            let qd = if envelope { qh } else { dcx.qz(h, dcx.kd).map_or(qh, |q| q.0) };
            let p_ww = cx.p_dir(qd, 0.8).unwrap_or(0.0);
            let p_lw = cx.p_dir(qd, cp_lw).unwrap_or(0.0);
            // Across a ridge both slopes have a Cp of their own: the
            // engineer's, else the figure's. A single slope is all windward
            // or all leeward, which the engineer decides.
            let steep = theta >= 10.0 && across_ridge;
            let typed_cp = entry.and_then(|e| Some((e.cp_windward?, e.cp_leeward?)));
            let own_cp = || matches!(b.roof, RoofForm::Gable | RoofForm::Hip).then(|| ridge_cp(frame, h / along, theta)).flatten();
            let roof_cp = if steep { typed_cp.map(|(w, l)| RidgeCp { lift: w, push: w, leeward: l }).or_else(own_cp) } else { None };
            let p_slope = roof_cp.map_or(0.0, |r| cx.p_dir(qd, r.push).unwrap_or(0.0) - cx.p_dir(qd, r.leeward).unwrap_or(0.0)).max(0.0);
            let f_dir = ((p_ww - p_lw) * area + p_slope * roof_area + f_par).max(least) / 1000.0;
            // Envelope: case A across the ridge, B along it; flat roofs take both.
            let ridge_across = matches!(b.roof, RoofForm::Flat | RoofForm::Hip) || across_ridge;
            let ridge_along = b.roof == RoofForm::Flat || !across_ridge;
            let th_a = if b.roof == RoofForm::Flat { 0.0 } else { theta };
            let mut f_env: f64 = 0.0;
            let mut env_desc = String::new();
            let mut case = "A";
            let (mut p_wall, mut p_roof) = (0.0, 0.0);
            let ends = |mid: f64, end: f64| (mid * (wall_b - 2.0 * a).max(0.0) + end * (2.0 * a).min(*wall_b)) / wall_b;
            if ridge_across {
                let mid = cx.p_env(qh, z("A", th_a, "z1") - z("A", th_a, "z4")).unwrap_or(0.0);
                let end = cx.p_env(qh, z("A", th_a, "z1E") - z("A", th_a, "z4E")).unwrap_or(0.0);
                let (r_mid, r_end) = if roof_area > 0.0 {
                    (cx.p_env(qh, z("A", th_a, "z2") - z("A", th_a, "z3")).unwrap_or(0.0), cx.p_env(qh, z("A", th_a, "z2E") - z("A", th_a, "z3E")).unwrap_or(0.0))
                } else {
                    (0.0, 0.0)
                };
                let (pw, pr) = (ends(mid, end), ends(r_mid, r_end));
                // Not less than with the roof left out (Fig. 28.3-1).
                let f = (pw * area + (pr * roof_area).max(0.0)) / 1000.0;
                if f > f_env {
                    f_env = f;
                    (p_wall, p_roof) = (pw, pr.max(0.0));
                    env_desc = format!("case A: zones 1−4 {} psf, 1E−4E {} psf", fmt(mid), fmt(end));
                    if roof_area > 0.0 {
                        env_desc += &format!("; roof 2−3 {} psf, 2E−3E {} psf on {} ft²", fmt(r_mid), fmt(r_end), fmt(roof_area));
                    }
                }
            }
            if ridge_along {
                let mid = cx.p_env(qh, z("B", 0.0, "z5") - z("B", 0.0, "z6")).unwrap_or(0.0);
                let end = cx.p_env(qh, z("B", 0.0, "z5E") - z("B", 0.0, "z6E")).unwrap_or(0.0);
                let pw = ends(mid, end);
                let f = pw * area / 1000.0;
                if f > f_env {
                    f_env = f;
                    (p_wall, p_roof) = (pw, 0.0);
                    case = "B";
                    env_desc = format!("case B: zones 5−6 {} psf, 5E−6E {} psf", fmt(mid), fmt(end));
                }
            }
            let f_env = (f_env + f_par / 1000.0).max(least / 1000.0);
            lines.push(
                SheetLine::num(&k(&format!("dir_{dk}")), "", &format!("Wind {dname}, directional: walls {} and {} psf", fmt(p_ww), fmt(p_lw)), f_dir, "kips", format!("Cp 0.8 and {} (L/B {}), wall area {} ft²{}", fmt(cp_lw), fmt(lb), fmt(area), roof_cp.map(|r| format!("; roof Cp {} and {} on {} ft²", fmt(r.push), fmt(r.leeward), fmt(roof_area))).unwrap_or_default()))
                    .cite(cite("Fig. 27.3-1")),
            );
            if low_rise {
                lines.push(SheetLine::num(&k(&format!("env_{dk}")), "", &format!("Wind {dname}, envelope"), f_env, "kips", format!("{env_desc}; a = {} ft", fmt(a))).cite(cite("Fig. 28.3-1")));
            }
            let f = if envelope { f_env } else { f_dir };
            let n = ses_calc::page_sheet::fmt_num;
            if !envelope {
                (p_wall, p_roof) = (p_ww - p_lw, p_slope);
            }
            let from = if envelope { "Fig. 28.3-1" } else { "Fig. 27.3-1" };
            // Along the diaphragm: the same pressures on what reaches it.
            let line = (p_wall * top_area + p_roof * roof_area + f_par).max(pminw * (top_area + hp * wall_b) + pminr * roof_area) / wall_b;
            if envelope {
                // A face narrower than 2a is all end zone.
                let b_end = (2.0 * a).min(*wall_b);
                let (mz, ez) = if case == "A" { ("1−4", "1E−4E") } else { ("5−6", "5E−6E") };
                let pick = |k: &str| z(case, if case == "A" { th_a } else { 0.0 }, k);
                let (w1, w2) = if case == "A" { ("z1", "z4") } else { ("z5", "z6") };
                let pair = |x: &str, y: &str| cx.p_env(qh, pick(x) - pick(y)).unwrap_or(0.0);
                let (m, e) = (pair(w1, w2), pair(&format!("{w1}E"), &format!("{w2}E")));
                crate::work::hand_titled(
                    frame,
                    from,
                    &format!("Wind {dname}: average push on the walls, zones {mz} with {ez} on the end strip, B[end] = 2a or the whole face"),
                    "p[wall]",
                    "p[wall] = (p[mid]*(B - B[end]) + p[end]*B[end])/B",
                    format!("p[wall] = ({}*({} - {}) + {}*{})/{}", n(m), n(*wall_b), n(b_end), n(e), n(b_end), n(*wall_b)),
                    p_wall,
                );
                if p_roof > 0.0 {
                    let (m, e) = (pair("z2", "z3"), pair("z2E", "z3E"));
                    crate::work::hand_titled(
                        frame,
                        from,
                        &format!("Wind {dname}: average push on the roof, zones 2−3 with 2E−3E on the end strip"),
                        "p[roof]",
                        "p[roof] = (p[mid]*(B - B[end]) + p[end]*B[end])/B",
                        format!("p[roof] = ({}*({} - {}) + {}*{})/{}", n(m), n(*wall_b), n(b_end), n(e), n(b_end), n(*wall_b)),
                        p_roof,
                    );
                }
            }
            // The parapet joins the equations only where there is one.
            let (par_f, par_n) = if hp > 0.0 { (" + F[par]", format!(" + {}", n(f_par))) } else { ("", String::new()) };
            let (all, top) = (area + hp * wall_b, top_area + hp * wall_b);
            if hp > 0.0 {
                crate::work::hand_titled(frame, if envelope { "28.3.2" } else { "27.3.4" }, &format!("Wind {dname}: push on the parapet"), "F[par]", "F[par] = p[par]*hp*B", format!("F[par] = {}*{}*{}", n(p_par), n(hp), n(*wall_b)), f_par);
            }
            crate::work::hand(
                frame,
                from,
                "V",
                &format!("V = max(p[wall]*A[wall] + p[roof]*A[roof]{par_f}, p[min,w]*A[face] + p[min,r]*A[roof])/1000"),
                format!("V = max({}*{} + {}*{}{par_n}, {}*{} + {}*{})/1000", n(p_wall), n(area), n(p_roof), n(roof_area), n(pminw), n(all), n(pminr), n(roof_area)),
                f,
            );
            crate::work::hand(
                frame,
                from,
                "w",
                &format!("w = max(p[wall]*A[top] + p[roof]*A[roof]{par_f}, p[min,w]*A[top,face] + p[min,r]*A[roof])/B"),
                format!("w = max({}*{} + {}*{}{par_n}, {}*{} + {}*{})/{}", n(p_wall), n(top_area), n(p_roof), n(roof_area), n(pminw), n(top), n(pminr), n(roof_area), n(*wall_b)),
                line,
            );
            shears[di] = f;
            // The shear goes through the roof diaphragm to the walls that
            // run with the wind.
            let mut carriers = roof.clone();
            carriers.extend(side.iter().cloned());
            lines.push(
                SheetLine::num(&k(&format!("v_{dk}")), "V", &format!("MWFRS wind shear, wind {dname}"), f, "kips", if envelope { "envelope" } else { "directional" })
                    .cite(cite("27.1.5"))
                    .value_of("wind.mwfrs_shear")
                    .on(carriers, format!("{roof_label} to the {side_label}")),
            );
            lines.push(
                SheetLine::num(&k(&format!("w_{dk}")), "w", &format!("Load along the roof diaphragm, wind {dname}"), line, "plf", format!("top {} ft of wall and the roof, over {} ft", fmt(story.min(b.eave_ft) / 2.0), fmt(*wall_b)))
                    .cite(cite("27.1.5"))
                    .value_of("wind.diaphragm_line_load")
                    .on(roof.clone(), roof_label.clone()),
            );
            if hp > 0.0 {
                lines.push(SheetLine::num(&k(&format!("par_{dk}")), "p", &format!("Parapet, both faces together, wind {dname}"), p_par, "psf", format!("at the top, {} ft", fmt(b.eave_ft + hp))).cite(cite(if envelope { "28.3.2" } else { "27.3.4" })).value_of("wind.mwfrs_pressure").on(normal.clone(), normal_label.clone()));
            }
            if twists {
                // Envelope: one half of the face at a quarter of the wind.
                // Directional: three quarters of it, off center.
                let (vt, mt, how, loc) = if envelope {
                    let q = frame.eval_at_output(F, "Fig. 28.3-1", "ftor", &[]).map_or(0.25, |x| x.value);
                    (f * (1.0 + q) / 2.0, f * wall_b * (1.0 - q) / 8.0, format!("half the face at {} of the wind", fmt(q)), "Fig. 28.3-1")
                } else {
                    let s = frame.eval_at_output(F, "Fig. 27.3-8", "fdir", &[]).map_or(0.75, |x| x.value);
                    let e = frame.eval_at_output(F, "Fig. 27.3-8", "edir", &[]).map_or(0.15, |x| x.value);
                    (f * s, f * s * e * wall_b, format!("{} of the wind, {} ft off center", fmt(s), fmt(e * wall_b)), "Fig. 27.3-8")
                };
                lines.push(SheetLine::num(&k(&format!("vt_{dk}")), "VT", &format!("Torsional case, shear, wind {dname}"), vt, "kips", how.clone()).cite(cite(loc)).value_of("wind.mwfrs_shear").on(roof.clone(), roof_label.clone()));
                lines.push(SheetLine::num(&k(&format!("mt_{dk}")), "MT", &format!("Torsional case, twisting moment, wind {dname}"), mt, "kip-ft", how).cite(cite(loc)).on(roof.clone(), roof_label.clone()));
            }

            frame.at(&format!("{}: pressures on each face, wind {dname}", b.name));
            // Pressure on each face, external only (add the internal pressure).
            if envelope {
                let th = if case == "A" { th_a } else { 0.0 };
                let zones: &[(&str, &str, bool)] = if case == "A" {
                    &[("z1", "Windward wall (zone 1)", true), ("z2", "Windward roof (zone 2)", false), ("z3", "Leeward roof (zone 3)", false), ("z4", "Leeward wall (zone 4)", true)]
                } else {
                    &[
                        ("z5", "Windward wall (zone 5)", true),
                        ("z6", "Leeward wall (zone 6)", true),
                        ("z1", "Side wall (zone 1)", false),
                        ("z4", "Side wall (zone 4)", false),
                        ("z2", "Roof (zone 2)", false),
                        ("z3", "Roof (zone 3)", false),
                    ]
                };
                for (zone, label, on_normal) in zones {
                    let is_roof = label.contains("oof");
                    let (on, on_label) = if is_roof {
                        (roof.clone(), roof_label.clone())
                    } else if *on_normal {
                        (normal.clone(), normal_label.clone())
                    } else {
                        (side.clone(), side_label.clone())
                    };
                    for (end, tail) in [("", ""), ("E", ", end zones (2a)")] {
                        let g = z(case, th, &format!("{zone}{end}"));
                        if let Some(p) = cx.p_env(qh, g) {
                            if is_roof {
                                let k = usize::from(!end.is_empty());
                                lift[k] = lift[k].min(g);
                            }
                            faces_lines.push(
                                SheetLine::num(&kd(&format!("{zone}{end}")), "p", &format!("{label}{tail}"), p, "psf", format!("case {case}, GCpf {}", fmt(g)))
                                    .cite(cite("Fig. 28.3-1"))
                                    .value_of("wind.mwfrs_pressure")
                                    .on(on.clone(), on_label.clone()),
                            );
                        }
                    }
                }
            } else {
                let cp_sw = interp(frame, "Fig. 27.3-1", "side_wall", "Cp", 0.0).unwrap_or(-0.7);
                for (key, label, cp, on, on_label) in [
                    ("ww", "Windward wall (at qh)", 0.8, &normal, &normal_label),
                    ("lw", "Leeward wall", cp_lw, &normal, &normal_label),
                    ("sw", "Side wall", cp_sw, &side, &side_label),
                ] {
                    if let Some(p) = cx.p_dir(qd, cp) {
                        faces_lines.push(
                            SheetLine::num(&kd(key), "p", label, p, "psf", format!("Cp {}", fmt(cp)))
                                .cite(cite("Fig. 27.3-1"))
                                .value_of("wind.mwfrs_pressure")
                                .on(on.clone(), on_label.clone()),
                        );
                    }
                }
                // Wind along the ridge reads these rows at any slope.
                if theta < 10.0 || !across_ridge {
                    let hl = h / along;
                    for (key, row, label, from) in [("r0", "roof_0_h2", "Roof, 0 to h/2 from the windward edge", 0.0), ("r1", "roof_h2_h", "Roof, h/2 to h", 0.5), ("r2", "roof_h_2h", "Roof, h to 2h", 1.0), ("r3", "roof_2h", "Roof, beyond 2h", 2.0)] {
                        if from * h >= *along {
                            continue;
                        }
                        let Some(cp) = interp(frame, "Fig. 27.3-1", row, "Cp", hl) else { continue };
                        if let Some(p) = cx.p_dir(qd, cp) {
                            lift[0] = lift[0].min(cp);
                            faces_lines.push(
                                SheetLine::num(&kd(key), "p", label, p, "psf", format!("Cp {} (h/L {})", fmt(cp), fmt(hl)))
                                    .cite(cite("Fig. 27.3-1"))
                                    .value_of("wind.mwfrs_pressure")
                                    .on(roof.clone(), roof_label.clone()),
                            );
                        }
                    }
                }
            }
            if !envelope && let Some(r) = roof_cp {
                let from = if typed_cp.is_some() { "read by the engineer".to_string() } else { format!("θ {}°, h/L {}", fmt(theta), fmt(h / along)) };
                let mut slopes = vec![("rw", "Windward roof, pushing", r.push), ("rl", "Leeward roof", r.leeward)];
                if r.lift < r.push {
                    slopes.insert(1, ("rwn", "Windward roof, lifting", r.lift));
                }
                for (key, label, cp) in slopes {
                    if let Some(p) = cx.p_dir(qd, cp) {
                        lift[0] = lift[0].min(cp);
                        faces_lines.push(SheetLine::num(&kd(key), "p", label, p, "psf", format!("Cp {}, {from}", fmt(cp))).cite(cite("Fig. 27.3-1")).value_of("wind.mwfrs_pressure").on(roof.clone(), roof_label.clone()));
                    }
                }
            }
            let mut notes = vec!["External pressure (+ toward the surface); add the internal pressure pi of either sign for the net load on a surface.".to_string()];
            if !envelope && steep && roof_cp.is_none() {
                notes.push(format!("A single slope of {}° is all windward or all leeward in Fig. 27.3-1, by which way the wind comes, so the roof has no pressure here and V holds the walls and the 27.1.5 minimum only. Type the roof's Cp in Part by part to add its share.", fmt(theta)));
            }
            if faces.walls.is_empty() {
                notes.push("No walls are under this roof in Building parts, so wall pressures link to nothing.".into());
            }
            out.pods.push(SheetPod { id: format!("faces-{}-{dk}", b.id), title: format!("{}: pressures on each face, wind {dname}", b.name), lines: faces_lines, notes });
        }
        // Net uplift for the roof's hold-down: suction on top with internal
        // pressure pushing up.
        frame.at(&title);
        let ups: &[(&str, &str, f64)] = if envelope {
            &[("up", "Roof, largest net uplift", lift[0]), ("upE", "Roof in end zones (2a), largest net uplift", lift[1])]
        } else {
            &[("up", "Roof, largest net uplift", lift[0])]
        };
        for (key, label, g) in ups {
            let net = if envelope {
                cx.ev("Eq. 28.3-1", &[("qh", qh), ("Kd", cx.kd), ("GCpf", *g), ("GCpi", cx.gcpi)])
            } else {
                cx.ev("Eq. 27.3-1", &[("qz", qh), ("Kd", cx.kd), ("G", cx.g), ("Cp", *g), ("qi", qh), ("GCpi", cx.gcpi)])
            };
            if let Some(p) = net {
                lines.push(
                    SheetLine::num(&k(key), "p", label, (-p.value).max(0.0), "psf", format!("{} {}, GCpi +{}; positive is up", if envelope { "GCpf" } else { "Cp" }, fmt(*g), fmt(cx.gcpi)))
                        .cite(Some(p.cite))
                        .value_of("wind.roof_uplift")
                        .on(roof.clone(), roof_label.clone()),
                );
            }
        }
        let oh = b.eave_overhang();
        if oh > 0.0 {
            // Windward eave overhang: positive pressure on its underside
            // with the top-surface pressure of the windward roof (zone 2).
            let th = if b.roof == RoofForm::Flat { 0.0 } else { theta };
            if envelope {
                if let Some(g) = &gcpoh {
                    for (key, label, zone) in [("oh", "Eave overhang, net uplift", "z2"), ("ohE", "Eave overhang in end zones (2a), net uplift", "z2E")] {
                        let top = z("A", th, zone);
                        if let Some(p) = cx.p_env(qh, g.value - top) {
                            lines.push(
                                SheetLine::num(&k(key), "p", label, p, "psf", format!("GCp {} underneath, GCpf {} on top; overhang {} ft", fmt(g.value), fmt(top), fmt(oh)))
                                    .cite(Some(g.cite.clone()))
                                    .value_of("wind.overhang_uplift")
                                    .on(roof.clone(), roof_label.clone()),
                            );
                        }
                    }
                }
            } else if let Some(cp) = &cpoh {
                if let Some(p) = cx.p_dir(qh, cp.value) {
                    lines.push(
                        SheetLine::num(&k("oh"), "p", "Eave overhang, pressure on the underside (add the roof top pressure)", p, "psf", format!("Cp {}; overhang {} ft", fmt(cp.value), fmt(oh)))
                            .cite(Some(cp.cite.clone()))
                            .on(roof.clone(), roof_label.clone()),
                    );
                }
            }
        }
        // The block's main pod goes before its face pods.
        let at = out.pods.len() - 2;
        out.pods.insert(
            at,
            SheetPod {
                id: format!("mwfrs-{}", b.id),
                title: format!("{}: main wind force resisting system", b.name),
                lines,
                notes: vec![
                    format!("The horizontal push on the sloped roof is included where it adds; not less than {} psf on the walls and {} psf on the roof's upright projection.", fmt(pminw), fmt(pminr)),
                    "V is the whole face, down to the ground. The load along the diaphragm is what reaches the roof: half the top story, and all above it.".into(),
                    "Each block is taken as standing alone: a wall shared with another block still counts.".into(),
                    twist_words,
                ],
            },
        );
        out.blocks.push(BlockWind { id: b.id.clone(), h, qh, envelope, shear_ns: shears[0], shear_ew: shears[1], least: floors });
    }
    out.shear_ns = out.blocks.iter().map(|b| b.shear_ns).sum();
    out.shear_ew = out.blocks.iter().map(|b| b.shear_ew).sum();
    out.pods.insert(
        2,
        SheetPod {
            id: "totals".into(),
            title: "Building wind shear".into(),
            lines: vec![
                SheetLine::num("wind_building/v_ns", "V", "Wind north-south, all blocks", out.shear_ns, "kips", "sum of blocks").value_of("wind.mwfrs_shear"),
                SheetLine::num("wind_building/v_ew", "V", "Wind east-west, all blocks", out.shear_ew, "kips", "sum of blocks").value_of("wind.mwfrs_shear"),
            ],
            notes: vec!["Strength-level wind (1.0W in strength combinations, 0.6W in ASD).".into()],
        },
    );
    out.views = ["ns", "ew"].map(|d| shear_view(c, &out.blocks, d)).to_vec();
    out
}

/// Net pressure on both faces of a parapet with its top at `top`.
fn parapet(cx: &Ctx, top: f64, loc: &str) -> f64 {
    let g = |o: &str| cx.frame.eval_at_output(F, loc, o, &[]).ok().map(|x| x.value);
    let net = g("GCpnw").unwrap_or(1.5) - g("GCpnl").unwrap_or(-1.0);
    cx.qz(top, cx.kd).and_then(|(qp, ..)| cx.p_env(qp, net)).unwrap_or(0.0)
}

/// Whether the torsional cases are shown for a block of height `h`, and why.
fn torsion(c: &DesignCriteria, h: f64) -> (bool, String) {
    let (stories, flexible) = (c.stories(), c.diaphragms_flexible());
    let free = if stories <= 1 && h <= 30.0 {
        Some("one story, h not over 30 ft".to_string())
    } else if stories <= 2 && flexible {
        Some("two stories or less with flexible diaphragms".to_string())
    } else {
        None
    };
    match (c.wind_building.torsion, free) {
        (Torsion::Include, _) => (true, "Torsional cases are shown because the engineer asked for them.".into()),
        (Torsion::Exempt, Some(w)) => (false, format!("Torsional cases left out: {w} (Fig. 28.3-1 notes, Appendix D).")),
        (Torsion::Exempt, None) => (false, "Torsional cases left out on the engineer's word: the building does not meet the sheet's own test for it.".into()),
        (Torsion::Auto, Some(w)) => (false, format!("Torsional cases need not be checked: {w} (Fig. 28.3-1 notes, Appendix D).")),
        (Torsion::Auto, None) => (true, "Torsional cases are shown: the building is over one story or 30 ft, and is not two stories with flexible diaphragms.".into()),
    }
}

/// Wind on a porch (attached) roof. Attached-canopy coefficients are for flat canopies only, so a sloped porch roof is loaded as a roof
/// overhang: the underside pressure of 28.3.3 with the windward roof's top
/// pressure (Fig. 28.3-1 zone 2, 2E in the end zones).
#[allow(clippy::too_many_arguments)]
fn porch_pod(
    cx: &Ctx,
    b: &Block,
    h: f64,
    qh: f64,
    kz: &Cited,
    qc: &Cited,
    gcpoh: Option<&Cited>,
    z: &dyn Fn(&str, f64, &str) -> f64,
    cite: &dyn Fn(&str) -> Option<crate::frame::Cite>,
) -> SheetPod {
    let k = |f: &str| format!("wind_building/{}/{f}", b.id);
    let mut lines = vec![
        SheetLine::num(&k("h"), "h", "Mean roof height for wind", h, "ft", "the building the porch is on").cite(cite("26.2")),
        SheetLine::num(&k("kz"), "Kh", "Exposure coefficient at h", kz.value, "", "").cite(Some(kz.cite.clone())),
        SheetLine::num(&k("qh"), "qh", "Velocity pressure at h", qh, "psf", "").cite(Some(qc.cite.clone())).value_of("wind.qz"),
    ];
    let mut notes = vec![
        "A porch roof has no walls of its own: it adds no story shear here; its posts and beam take its own wind.".to_string(),
        "Attached-canopy coefficients (30.9 in 7-22, 30.11 in 7-16) are for flat canopies; a sloped porch roof is loaded as a roof overhang.".to_string(),
    ];
    match gcpoh {
        Some(g) => {
            let th = b.slope_deg();
            for (key, label, zone) in [("up", "Porch roof, net uplift (wind toward the porch)", "z2"), ("upE", "Porch roof in end zones (2a), net uplift", "z2E")] {
                let top = z("A", th, zone);
                if let Some(p) = cx.p_env(qh, g.value - top) {
                    lines.push(
                        SheetLine::num(&k(key), "p", label, p, "psf", format!("GCp {} underneath, GCpf {} on top", fmt(g.value), fmt(top)))
                            .cite(Some(g.cite.clone()))
                            .value_of("wind.overhang_uplift"),
                    );
                }
            }
        }
        None => notes.push("The adopted edition has no roof-overhang coefficient in the library.".into()),
    }
    SheetPod { id: format!("porch-{}", b.id), title: format!("{}: wind on the porch roof", b.name), lines, notes }
}

/// The plan with each block's wind shear, wind in one direction.
fn shear_view(c: &DesignCriteria, blocks: &[BlockWind], dir: &str) -> View {
    let mut items = Vec::new();
    for (b, w) in c.building.blocks.iter().zip(blocks) {
        let points = vec![[b.x, b.y], [b.x1(), b.y], [b.x1(), b.y1()], [b.x, b.y1()]];
        items.push(Item::Region { id: format!("block-{}", b.id), points, fill: Fill::Structure });
        let (at, to, v) = if dir == "ns" { ([b.x + b.length / 2.0, b.y], [0.0, 1.0], w.shear_ns) } else { ([b.x, b.y + b.width / 2.0], [1.0, 0.0], w.shear_ew) };
        if !b.porch {
            items.push(Item::Arrow { id: format!("w{dir}-{}", b.id), at, dir: to, text: String::new(), input: None });
        }
        // A small block has no room for its name; the table has it.
        let text = match (b.porch, b.length < 8.0 || b.length * b.width < 100.0) {
            (true, _) => b.name.clone(),
            (_, true) => format!("{} k", fmt(v)),
            _ => format!("{} {} k", b.name, fmt(v)),
        };
        items.push(Item::Label { id: format!("v{dir}-{}", b.id), at: [b.x + b.length / 2.0, b.y + b.width / 2.0], text, input: None });
    }
    let name = if dir == "ns" { "north-south" } else { "east-west" };
    View { id: format!("wind-shear-{dir}"), title: format!("Wind shear by block, wind {name}, plan"), sketch: Sketch { items, warnings: vec!["Wind acts either way along the arrows; shown one way.".into()], ..Default::default() } }
}

/// The building wind sheet in the project's adopted frame.
pub fn evaluate_wind_building(c: &DesignCriteria) -> Result<WindBuildingSheet, ses_check::CalcError> {
    Ok(wind_building(c, &c.frame()))
}

pub fn line<'a>(s: &'a WindBuildingSheet, key: &str) -> Option<&'a SheetLine> {
    s.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;
    use crate::geometry::BuildingGeometry;
    use crate::site::WindExposure;
    use crate::wind_inputs::*;

    fn box_building(adoption: Adoption, eave: f64) -> DesignCriteria {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.wind_site.wind_speed_mph = 115.0;
        c.wind_site.wind_exposure = WindExposure::C;
        c.building = BuildingGeometry {
            blocks: vec![Block { length: 60.0, width: 40.0, eave_ft: eave, roof: RoofForm::Flat, pitch: 0.0, ..Block::new("b1", "Main") }],
            ..Default::default()
        };
        c
    }

    #[test]
    fn velocity_pressure_follows_the_edition() {
        // 7-16: Kz = 2.01 (15/900)^(2/9.5) at h 15 ft (z under 15 uses 15); qh includes Kd.
        let c = box_building(Adoption::Ibc2021, 12.0);
        let s = wind_building(&c, &c.frame());
        let kz = 2.01 * (15.0f64 / 900.0).powf(2.0 / 9.5);
        let q16 = 0.00256 * kz * 0.85 * 115.0 * 115.0;
        assert!((line(&s, "wind_building/b1/qh").unwrap().value.unwrap() - q16).abs() < 1e-9);
        // 7-22: Kd leaves qz.
        let c = box_building(Adoption::Ibc2024, 12.0);
        let s = wind_building(&c, &c.frame());
        let kz = 2.41 * (15.0f64 / 2460.0).powf(2.0 / 9.8);
        let q22 = 0.00256 * kz * 115.0 * 115.0;
        assert!((line(&s, "wind_building/b1/qh").unwrap().value.unwrap() - q22).abs() < 1e-9);
    }

    #[test]
    fn a_low_rise_box_uses_the_envelope_and_a_tall_one_the_directional() {
        let c = box_building(Adoption::Ibc2024, 20.0);
        let s = wind_building(&c, &c.frame());
        assert!(s.blocks[0].envelope);
        let qh = s.blocks[0].qh;
        // Wind north-south on the 60 ft face: a = 4 ft; case A at 0 deg
        // (zones 1-4: 0.40+0.29, 1E-4E: 0.61+0.43) vs case B (5-6: 0.40+0.29, 5E-6E: 0.61+0.43): equal.
        let mid = qh * 0.85 * 0.69;
        let end = qh * 0.85 * 1.04;
        let want = ((mid * 52.0 + end * 8.0) * 20.0 / 1000.0).max(16.0 * 60.0 * 20.0 / 1000.0);
        assert!((s.blocks[0].shear_ns - want).abs() < 1e-9, "{} vs {want}", s.blocks[0].shear_ns);
        let tall = box_building(Adoption::Ibc2024, 45.0);
        let s = wind_building(&tall, &tall.frame());
        assert!(!s.blocks[0].envelope, "h 45 ft over the 40 ft width");
        // Directional N-S: L/B = 40/60, leeward -0.5.
        let qh = s.blocks[0].qh;
        let want = ((qh * 0.85 * 0.85 * (0.8 + 0.5)) * 60.0 * 45.0 / 1000.0).max(16.0 * 60.0 * 45.0 / 1000.0);
        assert!((s.blocks[0].shear_ns - want).abs() < 1e-9);
    }

    #[test]
    fn face_pressures_name_their_walls_and_roof() {
        let mut c = box_building(Adoption::Ibc2024, 20.0);
        c.building = BuildingGeometry::from_parts(crate::parts::Structure::from_blocks(&c.building.blocks));
        let s = wind_building(&c, &c.frame());
        let qh = s.blocks[0].qh;
        // Flat roof, wind north-south: envelope case A at 0 deg (read as 5).
        let ww = line(&s, "wind_building/b1/ns/z1").unwrap();
        assert!((ww.value.unwrap() - qh * 0.85 * 0.40).abs() < 1e-9);
        assert_eq!(ww.concept.as_deref(), Some("wind.mwfrs_pressure"));
        let mut on = ww.on.clone();
        on.sort();
        assert_eq!(on, vec!["b1/w1n".to_string(), "b1/w1s".to_string()]);
        assert_eq!(line(&s, "wind_building/b1/ns/z2").unwrap().on, vec!["b1".to_string()]);
        // The shear goes through the roof to the east and west walls.
        let v = line(&s, "wind_building/b1/v_ns").unwrap();
        assert!(v.on.contains(&"b1".to_string()) && v.on.contains(&"b1/w1e".to_string()) && !v.on.contains(&"b1/w1n".to_string()));
        // Internal pressure acts on every wall and the roof.
        let pi = line(&s, "wind_building/b1/pi").unwrap();
        assert!((pi.value.unwrap() - qh * 0.85 * 0.18).abs() < 1e-9);
        assert_eq!(pi.on.len(), 5);
        // No C&C lines left here.
        assert!(s.pods.iter().flat_map(|p| &p.lines).all(|l| !l.key.contains("cc_")));
    }

    #[test]
    fn a_tall_block_gets_directional_face_pressures() {
        let c = box_building(Adoption::Ibc2024, 45.0);
        let s = wind_building(&c, &c.frame());
        let qh = s.blocks[0].qh;
        let p = |k: &str| line(&s, &format!("wind_building/b1/ns/{k}")).unwrap().value.unwrap();
        assert!((p("ww") - qh * 0.85 * 0.85 * 0.8).abs() < 1e-9);
        assert!((p("lw") - qh * 0.85 * 0.85 * -0.5).abs() < 1e-9);
        assert!((p("sw") - qh * 0.85 * 0.85 * -0.7).abs() < 1e-9);
        // h/L = 45/40 > 1: -1.3 next to the windward edge.
        assert!((p("r0") - qh * 0.85 * 0.85 * -1.3).abs() < 1e-9);
    }

    fn ajs_house(adoption: Adoption) -> DesignCriteria {
        let mut c = box_building(adoption, 10.0);
        c.building = BuildingGeometry::from_parts(crate::parts::starters::two_story_with_porches());
        c
    }

    #[test]
    fn a_porch_roof_adds_no_shear_and_is_loaded_like_an_overhang() {
        for adoption in [Adoption::Ibc2021, Adoption::Ibc2024] {
            let c = ajs_house(adoption);
            let s = wind_building(&c, &c.frame());
            let porch = c.building.blocks.iter().find(|b| b.porch).unwrap();
            let w = s.blocks.iter().find(|w| w.id == porch.id).unwrap();
            assert_eq!((w.shear_ns, w.shear_ew), (0.0, 0.0));
            let up = line(&s, &format!("wind_building/{}/up", porch.id)).unwrap().value.unwrap();
            // 5:12 is 22.6 deg: zone 2 on top runs from -0.69 at 20 deg to
            // +0.21 at 30 deg; +0.7 underneath.
            let th = (5.0f64 / 12.0).atan().to_degrees();
            let z2 = -0.69 + (th - 20.0) / 10.0 * 0.9;
            let kd = if adoption == Adoption::Ibc2024 { 0.85 } else { 1.0 };
            let qh = line(&s, &format!("wind_building/{}/qh", porch.id)).unwrap().value.unwrap();
            assert!((up - qh * kd * (0.7 - z2)).abs() < 1e-6, "{up} vs {}", qh * kd * (0.7 - z2));
            // The main roof has gable-end overhangs only: no eave overhang line.
            assert!(line(&s, "wind_building/roof1/oh").is_none());
        }
    }

    #[test]
    fn an_eave_overhang_gets_a_net_uplift_line() {
        let mut c = box_building(Adoption::Ibc2021, 12.0);
        c.building.blocks[0].overhang = crate::parts::Overhangs::all(2.0);
        let s = wind_building(&c, &c.frame());
        let qh = line(&s, "wind_building/b1/qh").unwrap().value.unwrap();
        // Flat roof: zone 2 top -0.69 (case A at 0 deg read as 5 deg).
        let p = line(&s, "wind_building/b1/oh").unwrap().value.unwrap();
        assert!((p - qh * (0.7 + 0.69)).abs() < 1e-6, "{p}");
        assert!(line(&s, "wind_building/b1/ohE").unwrap().value.unwrap() > p);
    }

    /// Bailey's garage on ASCE 7-22 by hand: 10:12 (39.8°), 27.2 × 25.2 ft,
    /// eave 11.97 ft, rise 11.33 ft, h = 17.64 ft, Kh = 0.8795, qh = 24.43
    /// psf, a = 5.25 ft. Wind east-west crosses the ridge: case A at 30° and
    /// up, walls 0.93 and 1.17, roof 0.64 and 0.80.
    #[test]
    fn a_steep_roof_adds_its_push_to_the_shear() {
        let c = crate::examples::bailey();
        let s = wind_building(&c, &c.frame());
        let v = |k: &str| line(&s, &format!("wind_building/garage/{k}")).unwrap_or_else(|| panic!("no {k}")).value.unwrap();
        assert!((v("qh") - 24.43).abs() < 0.02, "{}", v("qh"));
        let q = v("qh") * 0.85;
        let (b, end) = (25.2, 10.5);
        let wall = q * (0.93 * (b - end) + 1.17 * end) / b;
        let roof = q * (0.64 * (b - end) + 0.80 * end) / b;
        let rise = 10.0 / 12.0 * 13.6;
        let want = (wall * b * 11.97 + roof * b * rise) / 1000.0;
        assert!((v("v_ew") - want).abs() < 0.005, "{} vs {want}", v("v_ew"));
        // The roof is a third of it: leaving it out was not conservative.
        assert!(want > 1.5 * wall * b * 11.97 / 1000.0);
        // What reaches the roof diaphragm: half the wall and the whole roof.
        let w = wall * 11.97 / 2.0 + roof * rise;
        assert!((v("w_ew") - w).abs() < 0.05, "{} vs {w}", v("w_ew"));
        // Uplift: zone 3 −0.43 and 3E −0.53 across, zone 2 −0.69 and 2E
        // −1.07 along the ridge, with +0.18 inside.
        assert!((v("up") - q * 0.87).abs() < 1e-6 && (v("upE") - q * 1.25).abs() < 1e-6);
    }

    #[test]
    fn the_minimum_counts_the_roofs_upright_face() {
        let mut c = box_building(Adoption::Ibc2024, 10.0);
        c.wind_site.wind_speed_mph = 60.0;
        c.building.blocks[0].roof = RoofForm::Gable;
        c.building.blocks[0].pitch = 6.0;
        let s = wind_building(&c, &c.frame());
        // North-south crosses the ridge: 16 × 60 × 10 + 8 × 60 × 10.
        assert!((s.blocks[0].shear_ns - 14.4).abs() < 1e-9, "{}", s.blocks[0].shear_ns);
        // East-west: 16 psf on the wall and its gable.
        assert!((s.blocks[0].shear_ew - 16.0 * (400.0 + 200.0) / 1000.0).abs() < 1e-9);
    }

    fn at(s: &WindBuildingSheet, key: &str) -> f64 {
        line(s, &format!("wind_building/{key}")).unwrap_or_else(|| panic!("no {key}")).value.unwrap()
    }

    fn run(c: &DesignCriteria) -> WindBuildingSheet {
        wind_building(c, &c.frame())
    }

    #[test]
    fn a_blank_project_keeps_none_of_the_new_inputs() {
        let j = serde_json::to_value(WindBuildingCriteria::default()).unwrap();
        let mut keys: Vec<_> = j.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["cc_area_ft2", "enclosure", "method"]);
    }

    #[test]
    fn a_typed_hill_replaces_the_sites_kzt() {
        // A 100 ft ridge, Lh 200 ft, exposure C, house at the crest:
        // K1 = 1.45 × 0.5, K2 = 1, K3 = e^(−3 × 12/200).
        let mut c = box_building(Adoption::Ibc2024, 12.0);
        let flat = at(&run(&c), "b1/qh");
        c.wind_building.topography = Some(Topography { height_ft: 100.0, half_length_ft: 200.0, ..Default::default() });
        let kzt = (1.0 + 0.725 * (-0.18f64).exp()).powi(2);
        let s = run(&c);
        assert!((at(&s, "kzt") - kzt).abs() < 1e-9, "{}", at(&s, "kzt"));
        assert!((at(&s, "b1/qh") - flat * kzt).abs() < 1e-9);
        // 10 ft is under the 15 ft that counts in exposure C.
        c.wind_building.topography = Some(Topography { height_ft: 10.0, half_length_ft: 20.0, ..Default::default() });
        assert_eq!(at(&run(&c), "kzt"), 1.0);
    }

    #[test]
    fn a_lake_on_one_side_counts_only_for_wind_along_it_when_directional() {
        let mut c = box_building(Adoption::Ibc2024, 20.0);
        let before = run(&c);
        c.wind_building.exposure_from.north = Some(WindExposure::D);
        // Envelope: the worst exposure in both directions (26.7.4).
        let env = run(&c);
        assert!(at(&env, "b1/v_ew") > at(&before, "b1/v_ew") && at(&env, "b1/v_ns") > at(&before, "b1/v_ns"));
        c.wind_building.method = WindMethod::Directional;
        let dir = run(&c);
        let mut all_c = c.clone();
        all_c.wind_building.exposure_from = Default::default();
        let same = run(&all_c);
        assert_eq!(at(&dir, "b1/ew/ww"), at(&same, "b1/ew/ww"));
        // Kz at 20 ft: D over C.
        let kz = |zg: f64, a: f64| 2.41 * (20.0 / zg).powf(2.0 / a);
        let r = at(&dir, "b1/ns/ww") / at(&same, "b1/ns/ww");
        assert!((r - kz(1935.0, 11.5) / kz(2460.0, 9.8)).abs() < 1e-9, "{r}");
    }

    #[test]
    fn a_large_open_volume_lowers_the_internal_pressure() {
        let mut c = box_building(Adoption::Ibc2024, 20.0);
        c.wind_building.enclosure = "partially_enclosed".into();
        assert_eq!(at(&run(&c), "gcpi"), 0.55);
        c.wind_building.openings_ft2 = Some(100.0);
        c.wind_building.volume_ft3 = Some(1.0e6);
        // Ri = 0.5 [1 + 1/√(1 + 10⁶/(22800 × 100))]
        let ri = 0.5 * (1.0 + 1.0 / (1.0 + 1.0e6 / 2.28e6f64).sqrt());
        assert!((at(&run(&c), "gcpi") - 0.55 * ri).abs() < 1e-9);
    }

    #[test]
    fn a_typed_factor_is_used_and_asks_for_its_reason() {
        let mut c = box_building(Adoption::Ibc2024, 20.0);
        let p = at(&run(&c), "b1/ns/z1");
        c.wind_building.entered.set("kd", Some(1.0));
        let s = run(&c);
        assert!((at(&s, "b1/ns/z1") - p / 0.85).abs() < 1e-9);
        assert!(s.notes.iter().any(|n| n.contains("without a reason")));
        c.wind_building.entered.set_why("kd", "round tank".into());
        let s = run(&c);
        assert!(s.notes.is_empty(), "{:?}", s.notes);
        assert!(line(&s, "wind_building/kd").unwrap().source.contains("round tank"));
        c.wind_building.entered.set("kd", None);
        assert!(c.wind_building.entered.is_blank(), "the reason goes with the value");
    }

    #[test]
    fn a_parapet_adds_both_its_faces() {
        let mut c = box_building(Adoption::Ibc2024, 45.0);
        let before = at(&run(&c), "b1/v_ns");
        c.building.blocks[0].parapet_ft = 3.0;
        let s = run(&c);
        // qp at 48 ft; GCpn 1.5 and −1.0, both the same way.
        let qp = 0.00256 * 2.41 * (48.0f64 / 2460.0).powf(2.0 / 9.8) * 115.0 * 115.0;
        let p = qp * 0.85 * 2.5;
        assert!((at(&s, "b1/par_ns") - p).abs() < 1e-9);
        assert!((at(&s, "b1/v_ns") - before - p * 60.0 * 3.0 / 1000.0).abs() < 1e-9);
    }

    #[test]
    fn torsion_shows_when_asked_or_when_the_code_does_not_let_it_go() {
        let mut c = box_building(Adoption::Ibc2024, 45.0);
        c.wind_building.torsion = Torsion::Include;
        let s = run(&c);
        // Directional: 0.75 of the shear at 0.15 B.
        let v = at(&s, "b1/v_ns");
        assert!((at(&s, "b1/vt_ns") - 0.75 * v).abs() < 1e-9, "{} of {v}", at(&s, "b1/vt_ns"));
        assert!((at(&s, "b1/mt_ns") - 0.75 * v * 0.15 * 60.0).abs() < 1e-9);
        c.wind_building.torsion = Torsion::Exempt;
        assert!(line(&run(&c), "wind_building/b1/vt_ns").is_none());
    }

    /// A published ASCE 7-22 example: 6:12, h/L 22/32, reads -0.33 or +0.15
    /// on the windward slope and -0.6 on the leeward one.
    #[test]
    fn the_steep_roof_figure_agrees_with_a_worked_example() {
        for adoption in [Adoption::Ibc2021, Adoption::Ibc2024] {
            let c = box_building(adoption, 20.0);
            let r = ridge_cp(&c.frame(), 22.0 / 32.0, 26.57).unwrap();
            assert!((r.lift + 0.33).abs() < 0.005 && (r.push - 0.15).abs() < 0.005 && r.leeward == -0.6, "{r:?}");
            // The figure's own corners, and past its last column.
            let at = |hl, t| ridge_cp(&c.frame(), hl, t).unwrap();
            assert_eq!(at(1.0, 10.0), RidgeCp { lift: -1.3, push: -0.18, leeward: -0.7 });
            assert_eq!(at(0.25, 35.0), RidgeCp { lift: 0.0, push: 0.4, leeward: -0.6 });
            assert!((at(0.25, 60.0).push - 0.6).abs() < 1e-9 && (at(0.25, 90.0).push - 0.8).abs() < 1e-9);
            // Between 45° and 60° it climbs from 0.4 to 0.6.
            assert!((at(0.5, 52.5).push - 0.5).abs() < 1e-9);
        }
    }

    #[test]
    fn the_directional_method_works_a_steep_roof_by_itself() {
        let mut c = box_building(Adoption::Ibc2024, 20.0);
        c.wind_building.method = WindMethod::Directional;
        c.building.blocks[0].roof = RoofForm::Gable;
        c.building.blocks[0].pitch = 12.0;
        let s = run(&c);
        // 45° at h/L = 30/40: 0.4 at 0.5 and 0.3 at 1.0 give +0.35 and 0.
        let q = at(&s, "b1/qh") * 0.85 * 0.85;
        assert!((at(&s, "b1/ns/rw") - q * 0.35).abs() < 1e-9 && at(&s, "b1/ns/rwn") == 0.0);
        let want = q * (1.3 + 0.35 + 0.6) * 60.0 * 20.0 / 1000.0;
        assert!((at(&s, "b1/v_ns") - want).abs() < 1e-9, "{want} {}", at(&s, "b1/v_ns"));
    }

    #[test]
    fn a_coefficient_read_by_the_engineer_loads_a_steep_roof() {
        let mut c = box_building(Adoption::Ibc2024, 20.0);
        c.wind_building.method = WindMethod::Directional;
        c.building.blocks[0].roof = RoofForm::Gable;
        c.building.blocks[0].pitch = 12.0;
        c.wind_building.blocks.insert("b1".into(), BlockWindEntry { cp_windward: Some(0.4), cp_leeward: Some(-0.6), ..Default::default() });
        let s = run(&c);
        let qh = at(&s, "b1/qh");
        // Walls 0.8 + 0.5 on 60 × 20 ft; the roof, rise 20 ft over the same
        // 60 ft, 0.4 + 0.6, both slopes the same way.
        let want = qh * 0.85 * 0.85 * (1.3 + 1.0) * 60.0 * 20.0 / 1000.0;
        assert!((at(&s, "b1/v_ns") - want).abs() < 1e-9, "{want} {}", at(&s, "b1/v_ns"));
    }
}
