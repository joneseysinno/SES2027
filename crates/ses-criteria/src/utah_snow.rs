//! Utah ground snow load from the site's coordinates (ADR 0071).
//!
//! The Utah Snow Load Study (Bean, Maguire and Sun, 2018) published its
//! 50-year ground snow loads as a grid: 551 rows by 540 columns, about
//! 3,350 ft apart, over the whole state. The USU / SEAU map
//! (<https://www.usu.edu/utahsnowload/>) has no server behind it: the page
//! downloads the grid (`snowloadMat.json`, `elevMat.json`) and interpolates
//! between four grid points in the browser. SES does the same, offline,
//! from a copy of the grid kept in the library.
//!
//! Two readings are kept:
//!
//! * **USU page**: the page's own arithmetic, step for step, so the number
//!   matches the printout a plan reviewer compares against. In longitude
//!   the page pairs the nearest grid column with the column on the far
//!   side of it, not the column on the other side of the site, so it
//!   extrapolates east-west (checked 2026-12-15 against eight sites).
//! * **Grid**: plain bilinear interpolation between the four grid points
//!   around the site.
//!
//! The proposal is the larger of the two, rounded to the psf and not less
//! than 21 psf (the page's floor). It never falls below the page's value
//! and never below the study's grid at the site.
//!
//! Utah adopted IBC 2024 / ASCE 7-22 on 1 July 2026 and H.B. 65 (2026)
//! struck the Utah ground snow section (IBC 1608.2.1, Table 7.2-9). The
//! IRC amendment (R301.6, Table R301.2(3)) still points to the study.
//! Where the study's value is the code value is decided by
//! [`applies`].

use serde::{Deserialize, Serialize};

use crate::frame::{Adoption, Cite, Frame};
use crate::site::{BuildingCode, DesignCriteria};
use crate::site_data::{Observation, SNOW_PG, SiteProposal, Survey};

/// Library key of the stored grid (one per published dataset).
pub const DATASET_KEY: &str = "usu-utah-snow-2018";
/// The map page.
pub const PAGE_URL: &str = "https://www.usu.edu/utahsnowload/";
/// Ground snow loads, psf, keyed latitude then longitude.
pub const SNOW_URL: &str = "https://www.usu.edu/utahsnowload/files/json/snowloadMat.json";
/// Grid cell elevations, m, same keys.
pub const ELEV_URL: &str = "https://www.usu.edu/utahsnowload/files/json/elevMat.json";
/// "Dataset last updated" on the map page.
pub const DATASET_DATE: &str = "2018-04-03";
/// The study the map and the Utah amendments cite.
pub const STUDY: &str = "Bean, Maguire and Sun (2018), The Utah Snow Load Study, USU CEE Faculty Publications Paper 3589";
/// The page's lower bound (ASCE 7 minimum it applies).
pub const MIN_PSF: f64 = 21.0;
/// The highest 50-year station load; the grid is capped here.
pub const CAP_PSF: f64 = 429.0;
/// The page warns above this ground elevation.
pub const HIGH_FT: f64 = 9000.0;
const FT_PER_M: f64 = 3.28084;

/// The published grid. Rows run north to south and columns west to east,
/// in the order of the file's keys (the page's arithmetic depends on it).
#[derive(Debug, Clone, PartialEq)]
pub struct SnowGrid {
    /// Row latitudes, north first, exactly as keyed in the file.
    pub lats: Vec<f64>,
    /// Column longitudes, west first.
    pub lons: Vec<f64>,
    /// Ground snow load, psf, row-major.
    pub psf: Vec<f32>,
    /// Grid cell elevation, m, row-major (empty when not loaded).
    pub elev_m: Vec<f32>,
}

/// What the grid says at one site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnowRead {
    pub lat: f64,
    pub lon: f64,
    /// The USU page's number before rounding, psf.
    pub page_psf: f64,
    /// Bilinear between the four grid points around the site, psf.
    pub grid_psf: f64,
    /// The page's grid elevation, ft (floored like the page).
    pub cell_elev_ft: Option<f64>,
    /// The four grid values the page used, psf.
    pub page_corners: [f64; 4],
    /// The four grid values around the site, psf (NW, NE, SW, SE).
    pub grid_corners: [f64; 4],
    /// A grid value the page used reached the 429 psf cap.
    pub capped: bool,
}

fn round_floor(v: f64) -> f64 {
    // JavaScript Math.round (halves up), then the 21 psf floor.
    (v + 0.5).floor().max(MIN_PSF)
}

impl SnowRead {
    /// What the USU page prints, psf.
    pub fn page_value(&self) -> f64 {
        round_floor(self.page_psf)
    }
    /// The grid at the site, psf.
    pub fn grid_value(&self) -> f64 {
        round_floor(self.grid_psf)
    }
    /// The proposal: the larger of the two.
    pub fn proposed(&self) -> f64 {
        self.page_value().max(self.grid_value())
    }
    /// Warnings in words, for the sheet. `site_elev_ft` is the measured
    /// ground elevation when known.
    pub fn warnings(&self, site_elev_ft: Option<f64>) -> Vec<String> {
        let mut w = Vec::new();
        if self.capped || self.grid_corners.iter().any(|v| *v >= CAP_PSF) {
            w.push(format!(
                "Grid reaches the {CAP_PSF:.0} psf cap here: region not covered by the study; the USU map recommends a site-specific study."
            ));
        }
        let elev = site_elev_ft.or(self.cell_elev_ft);
        if elev.is_some_and(|e| e > HIGH_FT) {
            w.push(format!("Above {HIGH_FT:.0} ft the study is less reliable; the USU map recommends a site-specific study."));
        }
        let (p, g) = (self.page_value(), self.grid_value());
        if g > p {
            w.push(format!(
                "The USU page prints {p:.0} psf; the grid at the site reads {g:.0} psf (the page extrapolates east-west). The larger is proposed."
            ));
        } else if p > g {
            w.push(format!("The grid at the site reads {g:.0} psf; the USU page prints {p:.0} psf. The larger is proposed."));
        }
        w
    }
}

type Matrix = std::collections::BTreeMap<String, std::collections::BTreeMap<String, f64>>;

#[derive(Deserialize)]
struct SnowFile {
    #[serde(rename = "snowloadMatrix")]
    m: Matrix,
}

#[derive(Deserialize)]
struct ElevFile {
    #[serde(rename = "elevationMatrix")]
    m: Matrix,
}

/// Rows north to south, columns west to east: the order of the file's keys
/// (checked on the published file 2026-12-15), which the page's
/// arithmetic depends on. Keys are sorted by value here because the JSON
/// map does not keep file order.
fn rows(m: &Matrix, what: &str) -> Result<(Vec<f64>, Vec<f64>, Vec<f32>), String> {
    let num = |k: &str, which: &str| k.trim().parse::<f64>().map_err(|_| format!("{what}: {which} key '{k}'"));
    let mut lat_rows: Vec<(f64, &std::collections::BTreeMap<String, f64>)> =
        m.iter().map(|(k, r)| Ok((num(k, "latitude")?, r))).collect::<Result<_, String>>()?;
    lat_rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let first = lat_rows.first().ok_or_else(|| format!("{what}: empty"))?.1;
    let mut lon_keys: Vec<(f64, &String)> = first.keys().map(|k| Ok((num(k, "longitude")?, k))).collect::<Result<_, String>>()?;
    lon_keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let lats: Vec<f64> = lat_rows.iter().map(|r| r.0).collect();
    let lons: Vec<f64> = lon_keys.iter().map(|k| k.0).collect();
    if lats.len() < 2 || lons.len() < 2 {
        return Err(format!("{what}: grid is too small"));
    }
    if lats.windows(2).any(|w| w[0] == w[1]) || lons.windows(2).any(|w| w[0] == w[1]) {
        return Err(format!("{what}: repeated coordinate"));
    }
    let mut vals = Vec::with_capacity(lats.len() * lons.len());
    for (lat, row) in &lat_rows {
        if row.len() != lons.len() {
            return Err(format!("{what}: row {lat} has {} values, not {}", row.len(), lons.len()));
        }
        for (_, k) in &lon_keys {
            let v = row.get(*k).ok_or_else(|| format!("{what}: row {lat} has no {k}"))?;
            vals.push(*v as f32);
        }
    }
    Ok((lats, lons, vals))
}

impl SnowGrid {
    /// Read the two published files (the elevations are optional).
    pub fn from_usu_json(snow: &str, elev: Option<&str>) -> Result<Self, String> {
        let s: SnowFile = serde_json::from_str(snow).map_err(|e| format!("snow grid: {e}"))?;
        let (lats, lons, psf) = rows(&s.m, "snow grid")?;
        let elev_m = match elev {
            Some(e) => {
                let e: ElevFile = serde_json::from_str(e).map_err(|e| format!("elevation grid: {e}"))?;
                let (la, lo, v) = rows(&e.m, "elevation grid")?;
                if la != lats || lo != lons {
                    return Err("elevation grid does not match the snow grid".into());
                }
                v
            }
            None => Vec::new(),
        };
        Ok(Self { lats, lons, psf, elev_m })
    }

    fn at(&self, v: &[f32], i: usize, j: usize) -> f64 {
        v[i * self.lons.len() + j] as f64
    }

    /// True when the point is inside the grid with a grid point on every side.
    pub fn covers(&self, lat: f64, lon: f64) -> bool {
        let (n, s) = (self.lats[0], *self.lats.last().unwrap());
        let (w, e) = (self.lons[0], *self.lons.last().unwrap());
        lat < n && lat > s && lon > w && lon < e
    }

    /// The grid at a site, both ways. None outside the grid.
    pub fn read(&self, lat: f64, lon: f64) -> Option<SnowRead> {
        if !self.covers(lat, lon) {
            return None;
        }
        let (page_psf, page_corners, capped) = self.page(&self.psf, lat, lon)?;
        let cell_elev_ft = if self.elev_m.is_empty() {
            None
        } else {
            self.page(&self.elev_m, lat, lon).map(|(m, _, _)| (m * FT_PER_M).floor())
        };
        let (grid_psf, grid_corners) = self.bilinear(&self.psf, lat, lon)?;
        Some(SnowRead { lat, lon, page_psf, grid_psf, cell_elev_ft, page_corners, grid_corners, capped })
    }

    /// Plain bilinear interpolation. Corners NW, NE, SW, SE.
    fn bilinear(&self, v: &[f32], lat: f64, lon: f64) -> Option<(f64, [f64; 4])> {
        // Row i is the last row north of (or at) the site.
        let i = self.lats.iter().rposition(|l| *l >= lat)?.min(self.lats.len() - 2);
        let j = self.lons.iter().rposition(|l| *l <= lon)?.min(self.lons.len() - 2);
        let ty = (self.lats[i] - lat) / (self.lats[i] - self.lats[i + 1]);
        let tx = (lon - self.lons[j]) / (self.lons[j + 1] - self.lons[j]);
        let c = [self.at(v, i, j), self.at(v, i, j + 1), self.at(v, i + 1, j), self.at(v, i + 1, j + 1)];
        let north = c[0] * (1.0 - tx) + c[1] * tx;
        let south = c[2] * (1.0 - tx) + c[3] * tx;
        Some((north * (1.0 - ty) + south * ty, c))
    }

    /// The USU page (`process.js`), step for step: `closest` on the keys
    /// in file order, then its two weights and interpolation calls.
    fn page(&self, v: &[f32], lat: f64, lon: f64) -> Option<(f64, [f64; 4], bool)> {
        let (lo_la, hi_la, c_la) = closest(lat, &self.lats)?;
        let (lo_ln, hi_ln, c_ln) = closest(lon, &self.lons)?;
        let (la, ln) = (&self.lats, &self.lons);
        let ty1 = (lon - ln[lo_ln]) / (ln[hi_ln] - ln[lo_ln]);
        let ty2 = 1.0 - ty1;
        let (ty_hi, ty_lo) = if ty1 >= ty2 { (ty2, ty1) } else { (ty1, ty2) };
        let tx1 = (lat - la[lo_la]) / (la[hi_la] - la[lo_la]);
        let tx2 = 1.0 - tx1;
        let (tx_hi, tx_lo) = if tx1 >= tx2 { (tx1, tx2) } else { (tx2, tx1) };
        let interp_lng = |v1: f64, v2: f64| if hi_ln == c_ln { v1 * ty_lo + v2 * ty_hi } else { v1 * ty_hi + v2 * ty_lo };
        let interp_lat = |v1: f64, v2: f64| if hi_la == c_la { v1 * tx_lo + v2 * tx_hi } else { v1 * tx_hi + v2 * tx_lo };
        let a = interp_lng(self.at(v, hi_la, hi_ln), self.at(v, hi_la, lo_ln));
        let b = interp_lng(self.at(v, lo_la, hi_ln), self.at(v, lo_la, lo_ln));
        let corners = [self.at(v, hi_la, hi_ln), self.at(v, hi_la, lo_ln), self.at(v, lo_la, hi_ln), self.at(v, lo_la, lo_ln)];
        let capped = corners.iter().any(|c| *c >= CAP_PSF);
        Some((interp_lat(b, a), corners, capped))
    }
}

/// The page's `closest(definedCoord, arr)`: the nearest key (a later key
/// wins a tie), then "lower" and "higher" by array position, not by value.
/// Returns indices (lower, higher, closest).
fn closest(d: f64, arr: &[f64]) -> Option<(usize, usize, usize)> {
    let mut ind = 0;
    let mut diff = (d - arr[0]).abs();
    for (k, v) in arr.iter().enumerate() {
        let nd = (d - v).abs();
        if nd <= diff {
            diff = nd;
            ind = k;
        }
    }
    // The page compares a number with a string key here, so the "equal"
    // branch never runs.
    if arr[ind] < d {
        Some((ind, ind.checked_sub(1)?, ind))
    } else {
        let next = ind + 1;
        (next < arr.len()).then_some((next, ind, ind))
    }
}

/// The Utah border the USU map uses (its `utahCoords`).
const BORDER: &[(f64, f64)] = &[
    (40.68928, -114.04392),
    (40.68985, -114.04391),
    (40.76026, -114.04375),
    (41.05548, -114.04195),
    (41.36, -114.04061),
    (41.59062, -114.04055),
    (41.89425, -114.0398),
    (41.99372, -114.04172),
    (41.99367, -114.0391),
    (41.98895, -113.80254),
    (41.99102, -113.64886),
    (41.99331, -113.49562),
    (41.99384, -113.36362),
    (41.99645, -113.20505),
    (41.99735, -113.10627),
    (41.99841, -112.96233),
    (41.99938, -112.83266),
    (41.99973, -112.78175),
    (42.00021, -112.68558),
    (42.00054, -112.58229),
    (42.00099, -112.45023),
    (42.00111, -112.26534),
    (42.00116, -112.1985),
    (41.99763, -112.10309),
    (41.99834, -111.98965),
    (41.99861, -111.9304),
    (41.99856, -111.88098),
    (41.99875, -111.82932),
    (41.99926, -111.73177),
    (41.99951, -111.51913),
    (42.00063, -111.4087),
    (42.00132, -111.26009),
    (42.00154, -111.14884),
    (42.00159, -111.04934),
    (42.00157, -111.04669),
    (42.00034, -111.04682),
    (41.83664, -111.04631),
    (41.64119, -111.04601),
    (41.52149, -111.0458),
    (41.41513, -111.04611),
    (41.36572, -111.04648),
    (41.20441, -111.04667),
    (41.10318, -111.04688),
    (41.00917, -111.04686),
    (40.9976, -110.94406),
    (40.99725, -110.86384),
    (40.99635, -110.70521),
    (40.99635, -110.55878),
    (40.99485, -110.43401),
    (40.99533, -110.34177),
    (40.99609, -110.25071),
    (40.99634, -110.14713),
    (40.99734, -110.0004),
    (40.99766, -109.90645),
    (40.99797, -109.75044),
    (40.99841, -109.67348),
    (40.9983, -109.63381),
    (40.99871, -109.51776),
    (40.99964, -109.43099),
    (41.00064, -109.30329),
    (41.00069, -109.05847),
    (41.00066, -109.05008),
    (40.87296, -109.04907),
    (40.68445, -109.04899),
    (40.50615, -109.05051),
    (40.41493, -109.05088),
    (40.2929, -109.05093),
    (40.18844, -109.05088),
    (40.03782, -109.05087),
    (39.79876, -109.05077),
    (39.56752, -109.05132),
    (39.36423, -109.05077),
    (39.22605, -109.05119),
    (39.11656, -109.05158),
    (38.95788, -109.05305),
    (38.81393, -109.05655),
    (38.60929, -109.06015),
    (38.40118, -109.06017),
    (38.215, -109.04984),
    (38.21472, -109.0498),
    (38.10272, -109.04232),
    (37.97469, -109.04304),
    (37.7899, -109.04159),
    (37.5667, -109.04191),
    (37.35363, -109.04582),
    (37.20443, -109.04583),
    (37.09597, -109.04519),
    (37.01706, -109.04531),
    (36.99908, -109.04522),
    (36.99908, -109.04538),
    (36.99926, -109.26993),
    (36.9991, -109.43568),
    (36.99831, -109.83491),
    (36.99845, -110.13851),
    (36.99828, -110.272),
    (37.00383, -110.54945),
    (37.00325, -110.73783),
    (37.00247, -111.03957),
    (37.00102, -111.2523),
    (37.00147, -111.39598),
    (37.00166, -111.58602),
    (37.00097, -111.99142),
    (37.00105, -112.32985),
    (37.00094, -112.48455),
    (37.00048, -112.75086),
    (37.00012, -112.96895),
    (37.00017, -112.99281),
    (37.00022, -113.02079),
    (36.99998, -113.17698),
    (36.99998, -113.32097),
    (36.99998, -113.4727),
    (36.99998, -113.62465),
    (36.99998, -113.86852),
    (36.99998, -113.94557),
    (37.0004, -114.05052),
    (37.0004, -114.0506),
    (37.13439, -114.05187),
    (37.47222, -114.05264),
    (37.70735, -114.05198),
    (37.77873, -114.04939),
    (37.95499, -114.05013),
    (38.20495, -114.04997),
    (38.55049, -114.04992),
    (38.75165, -114.04916),
    (38.90545, -114.04833),
    (39.08777, -114.04885),
    (39.23851, -114.04841),
    (39.36296, -114.04779),
    (39.45715, -114.0473),
    (39.61018, -114.04757),
    (39.75817, -114.04727),
    (39.99994, -114.04658),
    (40.09896, -114.04644),
    (40.30302, -114.04619),
    (40.4958, -114.04558)
];

/// True when the point is inside Utah (the USU map's outline).
pub fn in_utah(lat: f64, lon: f64) -> bool {
    let mut inside = false;
    let n = BORDER.len();
    let mut j = n - 1;
    for i in 0..n {
        let (yi, xi) = BORDER[i];
        let (yj, xj) = BORDER[j];
        if (yi > lat) != (yj > lat) && lon < (xj - xi) * (lat - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The USU page for a site, so anyone can repeat the reading.
pub fn page_url(lat: f64, lon: f64) -> String {
    format!("https://www.usu.edu/utahsnowload/process.php?latitude={lat:.6}&longitude={lon:.6}")
}

/// Whether the study's value is the code's ground snow load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Applies {
    /// IRC in Utah: R301.6 (Utah amendment) sends other locations to the study.
    IrcR3016,
    /// IBC 2021 in Utah: 1608.2.1 (Utah amendment) did the same.
    Ibc2021,
    /// IBC 2024 / ASCE 7-22: pg is risk-targeted from the ASCE Hazard Tool.
    /// The study's value is shown for reference only.
    ReferenceOnly,
}

/// The code basis for a Utah site.
pub fn applies(code: BuildingCode, adoption: Adoption) -> Applies {
    match (code, adoption.base()) {
        (BuildingCode::Irc, _) => Applies::IrcR3016,
        (BuildingCode::Ibc, Adoption::Ibc2021) => Applies::Ibc2021,
        _ => Applies::ReferenceOnly,
    }
}

/// One row of the Utah table of selected jurisdictions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Jurisdiction {
    /// Table key (`salt_lake_city`).
    pub key: String,
    /// `Salt Lake City`.
    pub name: String,
    pub pg_psf: f64,
    /// The tabulated load applies at and below this elevation (+100 ft).
    pub elev_ft: f64,
}

/// Name from a table key: `salt_lake_city` is `Salt Lake City`,
/// `st_george` is `St. George`.
pub fn jurisdiction_name(key: &str) -> String {
    key.split('_')
        .map(|w| {
            let mut c = w.chars();
            let first = c.next().map(|f| f.to_uppercase().collect::<String>()).unwrap_or_default();
            let word = first + c.as_str();
            if word == "St" { "St.".to_string() } else { word }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The tabulated jurisdiction the address names, if any. Matches the city
/// as a whole word before the state (`..., Heber City, UT 84032`).
pub fn jurisdiction_in<'a>(rows: &'a [Jurisdiction], addresses: &[&str]) -> Option<&'a Jurisdiction> {
    let norm = |s: &str| {
        let t: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        format!(" {} ", t.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    // Longest name first, so "Brigham City" is not taken for another row.
    let mut sorted: Vec<&Jurisdiction> = rows.iter().collect();
    sorted.sort_by_key(|r| std::cmp::Reverse(r.name.len()));
    addresses.iter().filter(|a| !a.trim().is_empty()).find_map(|a| {
        // The city sits in the last parts of an address; skip the street.
        let parts: Vec<&str> = a.split(',').collect();
        let tail = if parts.len() > 1 { parts[1..].join(" ") } else { a.to_string() };
        let hay = norm(&tail);
        sorted.iter().copied().find(|r| hay.contains(&norm(&r.name.replace('.', ""))))
    })
}

// --- the fill ---------------------------------------------------------------

/// The USU page's number before rounding (an observation key).
pub const PG_PAGE: &str = "snow/pg_page";
/// The grid at the site before rounding.
pub const PG_GRID: &str = "snow/pg_grid";
/// The page's grid elevation, ft.
pub const PG_CELL_ELEV: &str = "snow/pg_cell_elev";
/// 1 when a grid value the page used reached the cap.
pub const PG_CAPPED: &str = "snow/pg_capped";

/// Who measured it, for every snow observation.
pub fn service() -> String {
    format!("Utah Snow Load Study map (USU, grid of {DATASET_DATE})")
}

/// What a fill keeps from a reading: one observation per number, each
/// with the USU page for the site so anyone can repeat it.
pub fn observations(r: &SnowRead) -> Vec<Observation> {
    let url = page_url(r.lat, r.lon);
    let o = |key: &str, value: f64, unit: &str| Observation {
        key: key.into(),
        value,
        unit: unit.into(),
        service: service(),
        url: url.clone(),
    };
    let mut out = vec![
        o(SNOW_PG, r.proposed(), "psf"),
        o(PG_PAGE, r.page_psf, "psf"),
        o(PG_GRID, r.grid_psf, "psf"),
        o(PG_CAPPED, if r.capped { 1.0 } else { 0.0 }, ""),
    ];
    if let Some(e) = r.cell_elev_ft {
        out.push(o(PG_CELL_ELEV, e, "ft"));
    }
    out
}

/// The reading a fill stored, rebuilt from its observations.
pub fn read_from(s: &Survey) -> Option<SnowRead> {
    let get = |k: &str| s.observations.iter().find(|o| o.key == k).map(|o| o.value);
    Some(SnowRead {
        lat: s.lat,
        lon: s.lon,
        page_psf: get(PG_PAGE)?,
        grid_psf: get(PG_GRID)?,
        cell_elev_ft: get(PG_CELL_ELEV),
        page_corners: [0.0; 4],
        grid_corners: [0.0; 4],
        capped: get(PG_CAPPED).is_some_and(|v| v > 0.5),
    })
}

/// The code basis of a Utah site's ground snow load.
#[derive(Debug, Clone, PartialEq)]
pub struct Basis {
    pub applies: Applies,
    /// The provision that sends the site to the study (`Utah IRC 2024
    /// R301.6`), or the ASCE 7 section under ASCE 7-22.
    pub section: Option<Cite>,
    /// The table of selected jurisdictions and its rows.
    pub table: Option<Cite>,
    pub rows: Vec<Jurisdiction>,
}

/// Which provisions apply to this project (by kind of building and IBC year).
pub fn basis(frame: &Frame, code: BuildingCode) -> Basis {
    let applies = applies(code, frame.adoption);
    let (edition, loc) = match applies {
        Applies::IrcR3016 => ("Utah IRC 2024", "R301.6"),
        Applies::Ibc2021 => ("Utah IBC 2021", "1608.2.1"),
        // Only for the table's rows, shown for reference.
        Applies::ReferenceOnly => ("Utah IRC 2024", "R301.6"),
    };
    let section = match applies {
        Applies::ReferenceOnly => frame.cite("ASCE 7", "7.2"),
        _ => frame.cite_in(edition, loc),
    };
    let (table, rows) = match frame.table_in(edition, "zt") {
        Some((cite, l)) => {
            let ip = l.outputs.iter().position(|o| o == "pg");
            let iz = l.outputs.iter().position(|o| o == "zt");
            let rows = l
                .rows
                .iter()
                .filter_map(|r| {
                    let key = r.keys.first()?.clone();
                    Some(Jurisdiction {
                        name: jurisdiction_name(&key),
                        key,
                        pg_psf: r.values.get(ip?).copied().flatten()?,
                        elev_ft: r.values.get(iz?).copied().flatten()?,
                    })
                })
                .collect();
            (Some(cite), rows)
        }
        None => (None, Vec::new()),
    };
    Basis { applies, section, table, rows }
}

/// The ground snow proposal for a Utah site, from the last fill.
pub fn proposal(c: &DesignCriteria, s: &Survey) -> Option<SiteProposal> {
    let r = read_from(s)?;
    let frame = c.frame();
    let b = basis(&frame, c.code);
    let measured = s.observations.iter().find(|o| o.key == crate::site_data::ELEVATION).map(|o| o.value);
    let site_elev = c.site.elevation_ft.or(measured);
    let mut notes = Vec::new();
    let mut value = r.proposed();
    let mut source = service();
    let addresses = [c.site.address.as_str(), c.site.matched_address.as_str(), s.matched_address.as_str()];
    let table_label = b.table.as_ref().map(|t| t.label()).unwrap_or_else(|| "the Utah table".into());
    if let Some(j) = jurisdiction_in(&b.rows, &addresses) {
        let limit = j.elev_ft + 100.0;
        match site_elev {
            Some(e) if e > limit => notes.push(format!(
                "{} is in {table_label} at {:.0} psf up to {:.0} ft (+100 ft); the site is at {e:.0} ft, so the study's value is used.",
                j.name, j.pg_psf, j.elev_ft
            )),
            _ => {
                notes.push(format!(
                    "{} is in {table_label}: {:.0} psf at and below {:.0} ft (+100 ft). The study's map reads {:.0} psf here.",
                    j.name, j.pg_psf, j.elev_ft, value
                ));
                if site_elev.is_none() {
                    notes.push("Enter or accept the ground elevation to confirm the table applies.".into());
                }
                value = j.pg_psf;
                source = format!("{table_label} ({})", j.name);
            }
        }
    }
    notes.extend(r.warnings(site_elev));
    let reference_only = b.applies == Applies::ReferenceOnly;
    if reference_only {
        notes.insert(
            0,
            format!(
                "For reference only: this project is {}. Utah struck its ground snow section from the IBC on 2026-07-01 (H.B. 65), so pg is the risk-targeted ASCE 7-22 value for Risk Category {} from the ASCE Hazard Tool (ascehazardtool.org). The USU value still governs IRC homes (Utah R301.6).",
                frame.adoption.label(),
                c.site.risk_category.id()
            ),
        );
    } else if let Some(sec) = &b.section {
        notes.insert(0, format!("Code basis: {} sends Utah sites to {STUDY}.", sec.label()));
    }
    Some(SiteProposal {
        key: SNOW_PG.into(),
        label: "Ground snow load pg".into(),
        value,
        unit: "psf".into(),
        source,
        current: None,
        accepted: false,
        reference_only,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4 x 4 grid with values that vary across both axes.
    fn grid() -> SnowGrid {
        let lats = vec![41.03, 41.02, 41.01, 41.00];
        let lons = vec![-112.03, -112.02, -112.01, -112.00];
        let mut psf = Vec::new();
        for i in 0..4 {
            for j in 0..4 {
                psf.push((30 + 10 * i + 3 * j * j) as f32);
            }
        }
        SnowGrid { lats, lons, psf, elev_m: vec![1300.0; 16] }
    }

    #[test]
    fn bilinear_reads_between_the_four_points() {
        let g = grid();
        // Halfway between rows 1 and 2 and columns 1 and 2.
        let r = g.read(41.015, -112.015).unwrap();
        assert!((r.grid_psf - 52.5).abs() < 1e-4, "{}", r.grid_psf);
        assert_eq!(r.grid_corners, [43.0, 52.0, 53.0, 62.0]);
    }

    #[test]
    fn page_extrapolates_east_west_like_the_usu_page() {
        let g = grid();
        // Nearest column -112.01 is east of the site; the page pairs it with
        // -112.00 (further east) and extrapolates back to the site.
        let r = g.read(41.02, -112.012).unwrap();
        // Row 41.02 is exact, so only longitude matters. Row values by
        // column: 40, 43, 52, 67. The page weights columns 2 and 3 by 1.2
        // and -0.2: 52 * 1.2 - 67 * 0.2 = 49.0. The grid between columns
        // 1 and 2 at 0.8 reads 43 + 0.8 * 9 = 50.2.
        assert!((r.page_psf - 49.0).abs() < 1e-4, "{}", r.page_psf);
        assert!((r.grid_psf - 50.2).abs() < 1e-4, "{}", r.grid_psf);
        assert_eq!((r.page_value(), r.grid_value(), r.proposed()), (49.0, 50.0, 50.0));
        assert!(r.warnings(None).iter().any(|w| w.contains("prints 49 psf")));
    }

    /// Pieces of the published grid (7 x 7 points around four sites, keys
    /// and values as published) against what the USU page printed for
    /// each site on 2026-12-15: pg, grid elevation, and the cap warning.
    #[test]
    fn matches_the_usu_page_on_the_published_grid() {
        let all: serde_json::Value = serde_json::from_str(include_str!("utah_snow/usu_sample.json")).unwrap();
        // (piece, lat, lon, page psf, page elevation ft, cap warning, grid psf)
        let sites = [
            ("slc", 40.7608, -111.891, 29.0, 4268.0, false, 29.0),
            ("park_city", 40.6461, -111.498, 105.0, 7254.0, false, 114.0),
            ("alta", 40.5884, -111.6386, 288.0, 8766.0, true, 295.0),
            ("st_george", 37.0965, -113.5684, 21.0, 2631.0, false, 21.0),
        ];
        for (piece, lat, lon, psf, elev, cap, grid_psf) in sites {
            let p = &all[piece];
            let g = SnowGrid::from_usu_json(
                &serde_json::json!({ "snowloadMatrix": p["snowloadMatrix"] }).to_string(),
                Some(&serde_json::json!({ "elevationMatrix": p["elevationMatrix"] }).to_string()),
            )
            .unwrap();
            let r = g.read(lat, lon).unwrap();
            assert_eq!(r.page_value(), psf, "{piece}");
            assert_eq!(r.cell_elev_ft, Some(elev), "{piece}");
            assert_eq!(r.capped, cap, "{piece}");
            assert_eq!(r.grid_value(), grid_psf, "{piece}");
            assert_eq!(r.proposed(), psf.max(grid_psf), "{piece}");
        }
    }

    /// The whole published grid, when `SES_USU_GRID` names a folder with
    /// `snowloadMat.json` and `elevMat.json`: eight sites read off the
    /// USU page on 2026-12-15.
    #[test]
    fn matches_the_usu_page_on_the_full_grid() {
        let Ok(dir) = std::env::var("SES_USU_GRID") else { return };
        let read = |f: &str| std::fs::read_to_string(std::path::Path::new(&dir).join(f)).unwrap();
        let g = SnowGrid::from_usu_json(&read("snowloadMat.json"), Some(&read("elevMat.json"))).unwrap();
        assert_eq!((g.lats.len(), g.lons.len()), (551, 540));
        for (lat, lon, psf, elev) in [
            (40.7608, -111.891, 29.0, 4268.0),
            (40.6461, -111.498, 105.0, 7254.0),
            (41.737, -111.8338, 43.0, 4532.0),
            (37.0965, -113.5684, 21.0, 2631.0),
            (40.5884, -111.6386, 288.0, 8766.0),
            (37.8714, -109.3429, 66.0, 7046.0),
            (40.5, -112.0, 38.0, 4778.0),
            (41.731, -111.838, 43.0, 4534.0),
        ] {
            let r = g.read(lat, lon).unwrap();
            assert_eq!((r.page_value(), r.cell_elev_ft), (psf, Some(elev)), "{lat} {lon}");
        }
    }

    fn survey(page: f64, grid: f64, elev: Option<f64>, address: &str) -> Survey {
        let r = SnowRead {
            lat: 40.51,
            lon: -111.41,
            page_psf: page,
            grid_psf: grid,
            cell_elev_ft: Some(5600.0),
            page_corners: [0.0; 4],
            grid_corners: [0.0; 4],
            capped: false,
        };
        let mut obs = observations(&r);
        if let Some(e) = elev {
            obs.push(Observation { key: crate::site_data::ELEVATION.into(), value: e, unit: "ft".into(), service: "USGS".into(), url: String::new() });
        }
        Survey { lat: r.lat, lon: r.lon, matched_address: address.into(), observations: obs, ..Default::default() }
    }

    #[test]
    fn proposal_follows_the_code_basis_and_the_city_table() {
        let mut c = DesignCriteria::default();
        c.site.address = "1 Main St, Somewhere, UT".into();
        // IBC 2024: reference only, larger of page and grid.
        let p = proposal(&c, &survey(71.2, 74.6, Some(5500.0), "")).unwrap();
        assert!(p.reference_only);
        assert_eq!(p.value, 75.0);
        assert!(p.notes.iter().any(|n| n.contains("prints 71 psf")), "{:?}", p.notes);
        // IBC 2021: the Utah amendment 1608.2.1 applies.
        c.adoption = Adoption::Ibc2021;
        let p = proposal(&c, &survey(71.2, 74.6, Some(5500.0), "")).unwrap();
        assert!(!p.reference_only);
        assert!(p.notes[0].contains("Utah IBC 2021 1608.2.1"), "{:?}", p.notes);
        // IRC in Heber City at or below 5,604 + 100 ft: the table governs.
        c.code = BuildingCode::Irc;
        c.site.address = "100 S Main St, Heber City, UT 84032".into();
        let p = proposal(&c, &survey(71.2, 74.6, Some(5650.0), "")).unwrap();
        assert_eq!(p.value, 60.0);
        assert!(p.source.contains("R301.2(3)") && p.source.contains("Heber City"), "{}", p.source);
        // Above the table's elevation the study's value is used.
        let p = proposal(&c, &survey(71.2, 74.6, Some(5900.0), "")).unwrap();
        assert_eq!(p.value, 75.0);
        assert!(p.notes.iter().any(|n| n.contains("so the study's value is used")), "{:?}", p.notes);
    }

    #[test]
    fn floor_and_rounding_follow_the_page() {
        assert_eq!(round_floor(20.2), 21.0);
        assert_eq!(round_floor(28.5), 29.0);
        assert_eq!(round_floor(28.49), 28.0);
    }

    #[test]
    fn outside_the_grid_reads_nothing() {
        assert!(grid().read(42.0, -112.015).is_none());
    }

    #[test]
    fn utah_outline() {
        assert!(in_utah(40.7608, -111.891));
        assert!(in_utah(37.0965, -113.5684));
        assert!(!in_utah(42.5, -111.9)); // Idaho
        assert!(!in_utah(39.0, -108.5)); // Colorado
        assert!(!in_utah(40.0, -114.5)); // Nevada
    }

    #[test]
    fn code_basis() {
        assert_eq!(applies(BuildingCode::Irc, Adoption::Ibc2024), Applies::IrcR3016);
        assert_eq!(applies(BuildingCode::Ibc, Adoption::Ibc2021), Applies::Ibc2021);
        assert_eq!(applies(BuildingCode::Ibc, Adoption::Ibc2024), Applies::ReferenceOnly);
    }

    #[test]
    fn jurisdiction_from_address() {
        let rows: Vec<Jurisdiction> = ["salt_lake_city", "heber_city", "st_george", "logan"]
            .iter()
            .map(|k| Jurisdiction { key: k.to_string(), name: jurisdiction_name(k), pg_psf: 30.0, elev_ft: 5000.0 })
            .collect();
        assert_eq!(rows[2].name, "St. George");
        let hit = |a: &str| jurisdiction_in(&rows, &[a]).map(|r| r.key.clone());
        assert_eq!(hit("100 S Main St, Heber City, UT 84032").as_deref(), Some("heber_city"));
        assert_eq!(hit("1 Temple Sq, SALT LAKE CITY, UT").as_deref(), Some("salt_lake_city"));
        assert_eq!(hit("2 E St George Blvd, St. George, UT").as_deref(), Some("st_george"));
        assert_eq!(hit("10 Logan Ave, Provo, UT"), None);
    }
}
