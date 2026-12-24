//! Topographic factor Kzt from the ground around the site (ASCE 7 §26.8).
//!
//! The server fetches bare-earth elevation grids around the site (USGS 3DEP)
//! and stores them on the graph. This module reads them like a surveyor
//! would read a contour map, once for each of eight wind directions:
//!
//! 1. Cut a ground profile through the site along the wind (2 miles upwind,
//!    2 miles downwind).
//! 2. Every local high point near the site is a candidate crest. For each,
//!    the upwind terrain level is the lowest ground within 2 miles (then
//!    within 100 H) upwind of the crest, so `H` = crest - that level, and
//!    `Lh` = distance upwind of the crest to where the ground is `H/2`
//!    below it.
//! 3. The shape follows the ground past the crest: if it falls back by
//!    `H/2` it is a ridge (or, if it also falls away across the wind, a 3D
//!    hill); if it stays up it is an escarpment.
//! 4. The §26.8.1 conditions are checked one by one (isolated, protrudes
//!    by 2x above upwind features in the upwind quadrant, site in the upper
//!    half, `H/Lh >= 0.2`, `H` at least 15 ft in C/D or 60 ft in B). If any
//!    fails, Kzt = 1.0 for that direction and the failed check is shown.
//! 5. `K1`, `K2`, `K3` and `Kzt` come from the code library (Fig. 26.8-1,
//!    Eq. 26.8-1) in the adopted edition, so they carry its cite.
//!
//! The pick is automatic, so it can be fooled (a quarry, a highway cut, a
//! levee). The sheet draws every profile with the crest, `H` and `Lh` so the
//! engineer confirms what was found before accepting the proposed Kzt.

use serde::{Deserialize, Serialize};

use crate::frame::{Cite, Frame};
use crate::site::WindExposure;
use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};

/// Feet per metre.
pub const FT_PER_M: f64 = 3.280_839_895;
/// 2 miles in feet: the reach of the §26.8.1 conditions.
pub const TWO_MILES_FT: f64 = 10_560.0;
/// Profile sample step, ft.
const STEP_FT: f64 = 25.0;
/// Hills lower than this are noise (a berm, a pad, a ditch bank).
const MIN_RELIEF_FT: f64 = 5.0;

/// A regular latitude/longitude elevation grid, as an image server returns
/// it: row 0 is the north edge, column 0 the west edge, pixel centres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainGrid {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
    pub nx: usize,
    pub ny: usize,
    /// Ground elevation, ft; NaN where the source has no data.
    pub elev_ft: Vec<f32>,
    /// Which service made it.
    #[serde(default)]
    pub source: String,
}

/// The ground around a site in local plan coordinates (ft east, ft north of
/// the site). Fine grids are read first, coarse grids fill the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Terrain {
    pub lat: f64,
    pub lon: f64,
    /// Finest first.
    pub grids: Vec<TerrainGrid>,
}

impl TerrainGrid {
    /// Bounding box `[west, south, east, north]` of a square `half_ft` on
    /// each side of a point, in degrees.
    pub fn bbox_around(lat: f64, lon: f64, half_ft: f64) -> [f64; 4] {
        let (dlat, dlon) = deg_per_ft(lat);
        [lon - half_ft * dlon, lat - half_ft * dlat, lon + half_ft * dlon, lat + half_ft * dlat]
    }

    /// Elevation at a point, bilinear between pixel centres.
    pub fn at(&self, lat: f64, lon: f64) -> Option<f64> {
        if self.nx < 2 || self.ny < 2 || self.elev_ft.len() != self.nx * self.ny {
            return None;
        }
        let px = (lon - self.west) / (self.east - self.west) * self.nx as f64 - 0.5;
        let py = (self.north - lat) / (self.north - self.south) * self.ny as f64 - 0.5;
        if px < 0.0 || py < 0.0 || px > (self.nx - 1) as f64 || py > (self.ny - 1) as f64 {
            return None;
        }
        let (x0, y0) = (px.floor() as usize, py.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.nx - 1), (y0 + 1).min(self.ny - 1));
        let (fx, fy) = (px - x0 as f64, py - y0 as f64);
        let z = |x: usize, y: usize| self.elev_ft[y * self.nx + x] as f64;
        let v = z(x0, y0) * (1.0 - fx) * (1.0 - fy)
            + z(x1, y0) * fx * (1.0 - fy)
            + z(x0, y1) * (1.0 - fx) * fy
            + z(x1, y1) * fx * fy;
        v.is_finite().then_some(v)
    }

    /// Ground spacing of the pixels, ft (east-west, at the grid's middle).
    pub fn spacing_ft(&self) -> f64 {
        let (_, dlon) = deg_per_ft((self.south + self.north) / 2.0);
        (self.east - self.west) / self.nx.max(1) as f64 / dlon
    }
}

/// Degrees of latitude and of longitude per foot at a latitude (local
/// flat-earth approximation; good to a fraction of a percent over a few
/// miles).
fn deg_per_ft(lat: f64) -> (f64, f64) {
    let m_per_deg_lat = 111_132.954 - 559.822 * (2.0 * lat.to_radians()).cos();
    let m_per_deg_lon = 111_319.488 * lat.to_radians().cos();
    (1.0 / (m_per_deg_lat * FT_PER_M), 1.0 / (m_per_deg_lon.max(1.0) * FT_PER_M))
}

impl Terrain {
    /// Elevation `east` ft east and `north` ft north of the site.
    pub fn at(&self, east: f64, north: f64) -> Option<f64> {
        let (dlat, dlon) = deg_per_ft(self.lat);
        let (lat, lon) = (self.lat + north * dlat, self.lon + east * dlon);
        self.grids.iter().find_map(|g| g.at(lat, lon))
    }

    /// Ground profile along the wind from `from`: distance `s` ft (positive
    /// upwind of the site) and elevation ft. Stops where data ends.
    pub fn profile(&self, from: Compass, down_ft: f64, up_ft: f64) -> Vec<[f64; 2]> {
        let u = from.upwind();
        let mut out = Vec::new();
        let n0 = (down_ft / STEP_FT).round() as i64;
        let n1 = (up_ft / STEP_FT).round() as i64;
        for i in -n0..=n1 {
            let s = i as f64 * STEP_FT;
            if let Some(z) = self.at(u[0] * s, u[1] * s) {
                out.push([s, z]);
            } else if s >= 0.0 && !out.is_empty() {
                break;
            } else if s < 0.0 {
                out.clear();
            }
        }
        out
    }
}

/// The eight directions the wind is checked from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Compass {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

impl Compass {
    pub const ALL: [Compass; 8] = [Self::N, Self::NE, Self::E, Self::SE, Self::S, Self::SW, Self::W, Self::NW];

    pub fn id(self) -> &'static str {
        match self {
            Self::N => "N",
            Self::NE => "NE",
            Self::E => "E",
            Self::SE => "SE",
            Self::S => "S",
            Self::SW => "SW",
            Self::W => "W",
            Self::NW => "NW",
        }
    }

    /// Bearing the wind comes from, degrees clockwise from north.
    pub fn bearing(self) -> f64 {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0) as f64 * 45.0
    }

    /// Unit vector (east, north) pointing upwind.
    pub fn upwind(self) -> [f64; 2] {
        let b = self.bearing().to_radians();
        [b.sin(), b.cos()]
    }
}

/// Fig. 26.8-1 shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Ridge2d,
    Escarpment2d,
    Hill3d,
}

impl Shape {
    /// Row key in the code library's Fig. 26.8-1 table.
    pub fn id(self) -> &'static str {
        match self {
            Self::Ridge2d => "ridge_2d",
            Self::Escarpment2d => "escarpment_2d",
            Self::Hill3d => "hill_3d",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ridge2d => "2D ridge",
            Self::Escarpment2d => "2D escarpment",
            Self::Hill3d => "3D axisymmetric hill",
        }
    }
}

/// The lowest hill that counts, ft (26.8.1 condition 5).
pub(crate) fn least_height_ft(exposure: WindExposure) -> f64 {
    if exposure == WindExposure::B { 60.0 } else { 15.0 }
}

/// One §26.8.1 condition and how this site met it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub label: String,
    pub ok: bool,
    pub text: String,
}

/// The hill, ridge or escarpment found upwind or under the site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub shape: Shape,
    /// Crest position along the profile, ft (positive upwind of the site).
    pub crest_s_ft: f64,
    pub crest_ft: f64,
    /// Upwind terrain level, ft.
    pub base_ft: f64,
    pub h_ft: f64,
    pub lh_ft: f64,
    /// Distance from the crest to the site, ft (always positive).
    pub x_ft: f64,
    /// True when the site is upwind of the crest.
    pub site_upwind: bool,
    pub k1: f64,
    pub k2: f64,
    pub k3: f64,
}

/// Kzt for one wind direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectionKzt {
    pub from: Compass,
    /// The feature that governs (or the largest one that did not qualify).
    pub feature: Option<Feature>,
    /// Every §26.8.1 condition for that feature.
    pub checks: Vec<Check>,
    /// 1.0 unless every condition holds.
    pub kzt: f64,
    pub note: String,
    /// Profile `[s ft, elevation ft]`, s positive upwind.
    pub profile: Vec<[f64; 2]>,
}

/// Kzt in every direction, the governing one, and the cites.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopoResult {
    pub directions: Vec<DirectionKzt>,
    /// Largest Kzt of the eight (1.0 on flat ground).
    pub kzt: f64,
    pub governing: Option<Compass>,
    /// Height above ground K3 was evaluated at, ft.
    pub z_ft: f64,
    pub site_elev_ft: Option<f64>,
    pub cites: Vec<Cite>,
    pub notes: Vec<String>,
}

/// Kzt from the terrain for each of the eight directions, at height `z_ft`
/// above ground, for the project's exposure.
pub fn kzt_from_terrain(t: &Terrain, exposure: WindExposure, z_ft: f64, frame: &Frame) -> TopoResult {
    let site = t.at(0.0, 0.0);
    let mut directions = Vec::new();
    let mut cites: Vec<Cite> = Vec::new();
    for from in Compass::ALL {
        let profile = t.profile(from, 0.75 * TWO_MILES_FT, 1.5 * TWO_MILES_FT);
        let d = direction(t, from, profile, exposure, z_ft, frame, &mut cites);
        directions.push(d);
    }
    let gov = directions
        .iter()
        .filter(|d| d.kzt > 1.0)
        .max_by(|a, b| a.kzt.total_cmp(&b.kzt));
    let mut notes = vec![
        format!("K3 at z = {z_ft:.0} ft above ground (mean roof height when the building is entered; lower z gives a larger Kzt)."),
        format!(
            "Profiles are bare-earth ground (buildings and trees are not in them) from {}.",
            t.grids.iter().map(|g| g.source.as_str()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" and ")
        ),
        "Proposed Kzt is the largest of the eight directions. Check each profile: an automated pick can catch a cut, a fill, a levee or a pad.".into(),
    ];
    if site.is_none() {
        notes.insert(0, "No elevation data at the site.".into());
    }
    TopoResult {
        kzt: gov.map(|d| d.kzt).unwrap_or(1.0),
        governing: gov.map(|d| d.from),
        directions,
        z_ft,
        site_elev_ft: site,
        cites,
        notes,
    }
}

fn push_cite(cites: &mut Vec<Cite>, c: &Cite) {
    if !cites.iter().any(|x| x.loc == c.loc && x.edition == c.edition) {
        cites.push(c.clone());
    }
}

/// Smallest index distance from `i` in direction `dir` (+1 upwind, -1
/// downwind) where the profile is at or below `level`.
fn walk_to(profile: &[[f64; 2]], i: usize, dir: i64, level: f64, max_ft: f64) -> Option<f64> {
    let s0 = profile[i][0];
    let mut j = i as i64;
    loop {
        j += dir;
        if j < 0 || j as usize >= profile.len() {
            return None;
        }
        let p = profile[j as usize];
        if (p[0] - s0).abs() > max_ft {
            return None;
        }
        if p[1] <= level {
            return Some((p[0] - s0).abs());
        }
    }
}

#[derive(Debug, Clone)]
struct Candidate {
    feature: Feature,
    checks: Vec<Check>,
    kzt: f64,
}

fn direction(
    t: &Terrain,
    from: Compass,
    profile: Vec<[f64; 2]>,
    exposure: WindExposure,
    z_ft: f64,
    frame: &Frame,
    cites: &mut Vec<Cite>,
) -> DirectionKzt {
    let Some(i_site) = profile.iter().position(|p| p[0] >= 0.0) else {
        return DirectionKzt { from, feature: None, checks: vec![], kzt: 1.0, note: "No elevation data along this direction.".into(), profile };
    };
    let z_site = profile[i_site][1];
    // Light smoothing so a single noisy pixel is not a crest.
    let smooth: Vec<f64> = (0..profile.len())
        .map(|i| {
            let a = i.saturating_sub(1);
            let b = (i + 1).min(profile.len() - 1);
            (profile[a][1] + profile[i][1] + profile[b][1]) / 3.0
        })
        .collect();
    // Candidate crests: local highs within a mile of the site, and the
    // site itself when it is the high point of its neighbourhood.
    let mut crests: Vec<usize> = (1..profile.len().saturating_sub(1))
        .filter(|&i| profile[i][0].abs() <= TWO_MILES_FT / 2.0)
        .filter(|&i| smooth[i] >= smooth[i - 1] && smooth[i] > smooth[i + 1])
        .collect();
    // An escarpment edge has no downwind fall, so its "crest" is where the
    // upwind slope ends; take the upwind-most point of each plateau too.
    crests.extend(
        (1..profile.len().saturating_sub(1))
            .filter(|&i| profile[i][0].abs() <= TWO_MILES_FT / 2.0)
            .filter(|&i| smooth[i + 1] < smooth[i] - 0.5 && (smooth[i - 1] - smooth[i]).abs() <= 0.5),
    );
    crests.sort_unstable();
    crests.dedup();

    let mut best: Option<Candidate> = None;
    let mut biggest: Option<Candidate> = None;
    for ic in crests {
        let Some(c) = candidate(t, from, &profile, &smooth, ic, i_site, z_site, exposure, z_ft, frame, cites) else {
            continue;
        };
        let qualifies = c.checks.iter().all(|k| k.ok);
        if qualifies && best.as_ref().is_none_or(|b| c.kzt > b.kzt) {
            best = Some(c.clone());
        }
        let in_zone = c.feature.k2 > 0.0;
        if in_zone && biggest.as_ref().is_none_or(|b| c.feature.h_ft > b.feature.h_ft) {
            biggest = Some(c);
        }
    }
    match (best, biggest) {
        (Some(b), _) => DirectionKzt {
            from,
            note: format!(
                "{} {:.0} ft high, site {:.0} ft {} the crest",
                b.feature.shape.label(),
                b.feature.h_ft,
                b.feature.x_ft,
                if b.feature.site_upwind { "upwind of" } else { "downwind of" }
            ),
            kzt: b.kzt,
            feature: Some(b.feature),
            checks: b.checks,
            profile,
        },
        (None, Some(b)) => {
            let failed: Vec<String> = b.checks.iter().filter(|k| !k.ok).map(|k| k.label.clone()).collect();
            DirectionKzt {
                from,
                note: format!("Nearest feature does not qualify ({}): Kzt = 1.0", failed.join("; ")),
                kzt: 1.0,
                feature: Some(b.feature),
                checks: b.checks,
                profile,
            }
        }
        (None, None) => DirectionKzt { from, feature: None, checks: vec![], kzt: 1.0, note: "No hill, ridge or escarpment near the site: Kzt = 1.0".into(), profile },
    }
}

#[allow(clippy::too_many_arguments)]
fn candidate(
    t: &Terrain,
    from: Compass,
    profile: &[[f64; 2]],
    smooth: &[f64],
    ic: usize,
    i_site: usize,
    z_site: f64,
    exposure: WindExposure,
    z_ft: f64,
    frame: &Frame,
    cites: &mut Vec<Cite>,
) -> Option<Candidate> {
    // The crest is the upwind-most point at crest level (the edge of an
    // escarpment's plateau, the windward shoulder of a flat-topped hill).
    let mut ic = ic;
    let zc = smooth[ic].max(profile[ic][1]);
    while ic + 1 < profile.len() && profile[ic + 1][1] >= zc - 0.25 {
        ic += 1;
    }
    let s_c = profile[ic][0];
    let low_upwind = |reach: f64| {
        profile[ic..]
            .iter()
            .take_while(|p| p[0] - s_c <= reach)
            .map(|p| p[1])
            .fold(f64::INFINITY, f64::min)
    };
    // Upwind terrain level: lowest ground within 2 miles, then within 100 H.
    let mut base = low_upwind(TWO_MILES_FT);
    let h0 = zc - base;
    if !(h0 >= MIN_RELIEF_FT) {
        return None;
    }
    let reach = (100.0 * h0).min(TWO_MILES_FT);
    base = low_upwind(reach);
    let h = zc - base;
    if !(h >= MIN_RELIEF_FT) {
        return None;
    }
    let lh = walk_to(profile, ic, 1, zc - h / 2.0, reach)?;
    let lh_eff = lh.max(2.0 * h);
    // Shape: does the ground fall back by H/2 downwind of the crest?
    let falls = walk_to(profile, ic, -1, zc - h / 2.0, 4.0 * lh_eff).is_some();
    let shape = if !falls {
        Shape::Escarpment2d
    } else {
        // Across the wind through the crest: a hill falls away both ways.
        let u = from.upwind();
        let across = [-u[1], u[0]];
        let crest = [u[0] * s_c, u[1] * s_c];
        let drops = |sign: f64| {
            let mut d = STEP_FT;
            while d <= 2.0 * lh_eff {
                if let Some(z) = t.at(crest[0] + sign * across[0] * d, crest[1] + sign * across[1] * d) {
                    if z <= zc - h / 2.0 {
                        return true;
                    }
                }
                d += STEP_FT;
            }
            false
        };
        if drops(1.0) && drops(-1.0) { Shape::Hill3d } else { Shape::Ridge2d }
    };
    let site_upwind = s_c < 0.0;
    let x = s_c.abs();
    let ex = exposure.id();
    let row = [shape.id(), ex];
    let k1r = frame.lookup_at("ASCE 7", "Fig. 26.8-1", "K1r", &row).ok()?;
    let gamma = frame.lookup_at("ASCE 7", "Fig. 26.8-1", "gt", &row).ok()?;
    let mu = frame
        .lookup_at("ASCE 7", "Fig. 26.8-1", if site_upwind { "muup" } else { "mudown" }, &row)
        .ok()?;
    push_cite(cites, &k1r.cite);
    let vars = [
        ("K1r", k1r.value),
        ("H", h),
        ("Lh", lh),
        ("xt", x),
        ("mut", mu.value),
        ("gt", gamma.value),
        ("z", z_ft),
    ];
    let k1 = frame.eval("ASCE 7", "K1", &vars).ok()?;
    let k2 = frame.eval("ASCE 7", "K2", &vars).ok()?;
    let k3 = frame.eval("ASCE 7", "K3", &vars).ok()?;
    let kzt = frame
        .eval("ASCE 7", "Kzt", &[("K1", k1.value), ("K2", k2.value), ("K3", k3.value)])
        .ok()?;
    push_cite(cites, &kzt.cite);

    // §26.8.1 conditions.
    let mut checks = Vec::new();
    // 1 and 2: isolated, and protrudes above upwind features in the upwind
    // quadrant within 2 miles by a factor of two.
    let upwind_relief = upwind_quadrant_relief(t, from, s_c, 2.0 * lh_eff, reach, base);
    checks.push(Check {
        label: "Isolated and unobstructed upwind (§26.8.1 1)".into(),
        ok: upwind_relief < h / 2.0,
        text: format!("highest upwind ground within {:.0} ft is {:.0} ft above the base (needs < H/2 = {:.0} ft)", reach, upwind_relief.max(0.0), h / 2.0),
    });
    checks.push(Check {
        label: "Protrudes 2x above upwind terrain (§26.8.1 2)".into(),
        ok: h >= 2.0 * upwind_relief.max(0.0),
        text: format!("H {:.0} ft vs upwind features {:.0} ft", h, upwind_relief.max(0.0)),
    });
    let upper_half = z_site >= base + h / 2.0;
    checks.push(Check {
        label: match shape {
            Shape::Escarpment2d => "Site near the crest of the escarpment (§26.8.1 3)".into(),
            _ => "Site in the upper half of the hill or ridge (§26.8.1 3)".into(),
        },
        ok: upper_half && k2.value > 0.0,
        text: format!(
            "site ground {:.0} ft vs half height {:.0} ft; {:.0} ft {} crest, K2 = {:.2}",
            z_site,
            base + h / 2.0,
            x,
            if site_upwind { "upwind of" } else { "downwind of" },
            k2.value
        ),
    });
    checks.push(Check {
        label: "H/Lh ≥ 0.2 (§26.8.1 4)".into(),
        ok: h / lh >= 0.2,
        text: format!("H/Lh = {:.0}/{:.0} = {:.2}", h, lh, h / lh),
    });
    let hmin = least_height_ft(exposure);
    checks.push(Check {
        label: format!("H ≥ {hmin:.0} ft in Exposure {ex} (§26.8.1 5)"),
        ok: h >= hmin,
        text: format!("H = {h:.0} ft"),
    });
    let _ = i_site;
    Some(Candidate {
        feature: Feature {
            shape,
            crest_s_ft: s_c,
            crest_ft: zc,
            base_ft: base,
            h_ft: h,
            lh_ft: lh,
            x_ft: x,
            site_upwind,
            k1: k1.value,
            k2: k2.value,
            k3: k3.value,
        },
        checks,
        kzt: kzt.value,
    })
}

/// Height above `base` of the highest ground in the 90° sector upwind of
/// the crest, between `from_ft` and `to_ft` from it.
fn upwind_quadrant_relief(t: &Terrain, from: Compass, s_c: f64, from_ft: f64, to_ft: f64, base: f64) -> f64 {
    let u = from.upwind();
    let crest = [u[0] * s_c, u[1] * s_c];
    let b0 = from.bearing();
    let mut top = f64::NEG_INFINITY;
    let step = (to_ft / 40.0).max(STEP_FT * 4.0);
    let mut r = from_ft;
    while r <= to_ft {
        let mut a = -45.0;
        while a <= 45.0 {
            let b = (b0 + a).to_radians();
            if let Some(z) = t.at(crest[0] + b.sin() * r, crest[1] + b.cos() * r) {
                top = top.max(z);
            }
            a += 7.5;
        }
        r += step;
    }
    top - base
}

/// A drawing of one direction's profile: ground, site, crest, H and Lh.
/// Horizontal distances are shrunk so the hill reads (the title says by
/// how much); dimension text gives true values.
pub fn profile_view(d: &DirectionKzt) -> Option<View> {
    let p = &d.profile;
    if p.len() < 2 {
        return None;
    }
    let zmin = p.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
    let zmax = p.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
    let span = p.last()?[0] - p[0][0];
    let relief = (zmax - zmin).max(20.0);
    // Aim for a 3:1 picture.
    let exag = (span / (3.0 * relief)).max(1.0);
    // Wind blows left to right: upwind (s > 0) on the left.
    let x = |s: f64| -s / exag;
    let y = |z: f64| z - zmin;
    let mut pts: Vec<[f64; 2]> = p.iter().map(|q| [x(q[0]), y(q[1])]).collect();
    let floor = -relief * 0.1;
    pts.push([x(p.last()?[0]), floor]);
    pts.push([x(p[0][0]), floor]);
    let mut items = vec![Item::Region { id: "ground".into(), points: pts, fill: Fill::Soil }];
    let site_z = p.iter().find(|q| q[0] >= 0.0).map(|q| q[1]).unwrap_or(zmin);
    items.push(Item::Line { a: [0.0, y(site_z)], b: [0.0, y(site_z) + relief * 0.25], stroke: Stroke::Outline });
    items.push(Item::Label { id: "site".into(), at: [0.0, y(site_z) + relief * 0.3], text: "site".into(), input: None });
    items.push(Item::Arrow {
        id: "wind".into(),
        at: [x(p.last()?[0]) + relief * 0.6, y(zmax) + relief * 0.15],
        dir: [relief * 0.5, 0.0],
        text: format!("wind from {}", d.from.id()),
        input: None,
    });
    if let Some(f) = &d.feature {
        let xc = x(f.crest_s_ft);
        items.push(Item::Line { a: [xc, y(f.base_ft)], b: [xc, y(f.crest_ft)], stroke: Stroke::Hidden });
        items.push(Item::Line {
            a: [x(f.crest_s_ft + f.lh_ft * 2.0), y(f.base_ft)],
            b: [xc, y(f.base_ft)],
            stroke: Stroke::Hidden,
        });
        items.push(Item::Dim {
            id: "h".into(),
            a: [xc, y(f.base_ft)],
            b: [xc, y(f.crest_ft)],
            offset: relief * 0.15,
            text: format!("H = {:.0} ft", f.h_ft),
            input: None,
        });
        let half = y(f.crest_ft - f.h_ft / 2.0);
        items.push(Item::Dim {
            id: "lh".into(),
            a: [x(f.crest_s_ft + f.lh_ft), half],
            b: [xc, half],
            offset: relief * 0.12,
            text: format!("Lh = {:.0} ft", f.lh_ft),
            input: None,
        });
        if f.x_ft > 1.0 {
            items.push(Item::Dim {
                id: "x".into(),
                a: [xc.min(0.0), y(f.crest_ft) + relief * 0.1],
                b: [xc.max(0.0), y(f.crest_ft) + relief * 0.1],
                offset: relief * 0.08,
                text: format!("x = {:.0} ft", f.x_ft),
                input: None,
            });
        }
    }
    Some(View {
        id: format!("topo_{}", d.from.id()),
        title: format!(
            "Wind from {}: Kzt = {:.2} (distances shrunk {:.0}x)",
            d.from.id(),
            d.kzt,
            exag
        ),
        sketch: Sketch { items, warnings: vec![d.note.clone()], ..Default::default() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;

    /// A synthetic grid around (40, -111): `f(east_ft, north_ft)` gives the
    /// ground.
    fn grid(f: impl Fn(f64, f64) -> f64, half_ft: f64, n: usize) -> Terrain {
        let (lat, lon) = (40.0, -111.0);
        let [w, s, e, nn] = TerrainGrid::bbox_around(lat, lon, half_ft);
        let mut elev = Vec::with_capacity(n * n);
        let (dlat, dlon) = deg_per_ft(lat);
        for row in 0..n {
            let la = nn - (row as f64 + 0.5) / n as f64 * (nn - s);
            for col in 0..n {
                let lo = w + (col as f64 + 0.5) / n as f64 * (e - w);
                elev.push(f((lo - lon) / dlon, (la - lat) / dlat) as f32);
            }
        }
        Terrain { lat, lon, grids: vec![TerrainGrid { west: w, south: s, east: e, north: nn, nx: n, ny: n, elev_ft: elev, source: String::new() }] }
    }

    fn frame() -> Frame<'static> {
        Frame::release(Adoption::Ibc2024)
    }

    #[test]
    fn flat_ground_is_one() {
        let t = grid(|_, _| 4500.0, 12_000.0, 121);
        let r = kzt_from_terrain(&t, WindExposure::C, 15.0, &frame());
        assert_eq!(r.kzt, 1.0);
        assert!(r.directions.iter().all(|d| d.feature.is_none()));
        assert_eq!(r.site_elev_ft.map(|z| z.round()), Some(4500.0));
    }

    #[test]
    fn escarpment_facing_west_matches_hand_calc() {
        // Ground rises 100 ft over 400 ft, from x = -400 to the crest at
        // the site (east = 0); plateau east of it. Wind from the west.
        let t = grid(
            |e, _| 1000.0 + 100.0 * ((e + 400.0) / 400.0).clamp(0.0, 1.0),
            12_000.0,
            481,
        );
        let r = kzt_from_terrain(&t, WindExposure::C, 0.0, &frame());
        let w = r.directions.iter().find(|d| d.from == Compass::W).unwrap();
        let f = w.feature.as_ref().expect("escarpment found");
        assert_eq!(f.shape, Shape::Escarpment2d);
        assert!((f.h_ft - 100.0).abs() < 6.0, "H {}", f.h_ft);
        assert!((f.lh_ft - 200.0).abs() < 30.0, "Lh {}", f.lh_ft);
        assert!(f.x_ft < 1.0, "the site is at the crest");
        assert!(w.checks.iter().all(|c| c.ok), "{:?}", w.checks);
        // Hand calc at the crest, z = 0: K1 = 0.85 * H/Lh, K2 = K3 = 1.
        let k1 = 0.85 * f.h_ft / f.lh_ft;
        assert!((f.k1 - k1).abs() < 1e-9);
        assert!((w.kzt - (1.0 + f.k1 * f.k2 * f.k3).powi(2)).abs() < 1e-9);
        assert!(w.kzt > 1.3);
        // From the east the site is on flat high ground: no feature upwind
        // that qualifies.
        let e = r.directions.iter().find(|d| d.from == Compass::E).unwrap();
        assert_eq!(e.kzt, 1.0);
        assert_eq!(r.governing, Some(Compass::W));
        assert!(profile_view(w).is_some());
    }

    #[test]
    fn small_bump_fails_the_height_check_in_exposure_b() {
        // A steep 30 ft round hill under the site (half height 71 ft out,
        // so H/Lh = 0.42): real, but under the 60 ft Exposure B needs.
        let t = grid(|e, n| 1000.0 + 30.0 * (-(e * e + n * n) / (2.0 * 60.0f64.powi(2))).exp(), 6_000.0, 481);
        let b = kzt_from_terrain(&t, WindExposure::B, 15.0, &frame());
        assert_eq!(b.kzt, 1.0);
        let any = b.directions.iter().find(|d| d.feature.is_some()).unwrap();
        assert!(any.checks.iter().any(|c| !c.ok && c.label.contains("60 ft")));
        let c = kzt_from_terrain(&t, WindExposure::C, 15.0, &frame());
        assert!(c.kzt > 1.0, "a 30 ft steep hill counts in C");
        let gov = c.directions.iter().find(|d| Some(d.from) == c.governing).unwrap();
        assert_eq!(gov.feature.as_ref().unwrap().shape, Shape::Hill3d);
    }
}
