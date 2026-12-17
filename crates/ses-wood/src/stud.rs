//! Wall stud: one sawn stud in a bearing wall, carrying axial load from
//! above and out-of-plane wind on its face, to NDS (ASD).
//!
//! What it assumes, so an engineer can see it at a glance:
//! - pinned top and bottom, Ke = 1.0, so le is the stud height;
//! - sheathing braces the weak axis and the compression edge (CL = 1),
//!   unless `sheathed` is false, when the weak axis buckles over the full
//!   height too;
//! - three or more studs at 24 in or less share load (Cr, NDS 4.3.9);
//! - dry service and normal temperature (CM = Ct = 1);
//! - the plates are the same species as the stud (bearing, NDS 3.10).
//!
//! Load combinations are ASCE 7 ASD (2.4.1). Each combination takes the
//! load duration factor of its shortest load (NDS 2.3.2).

use serde::{Deserialize, Serialize};

use crate::joist::{NDS, NDS_KEY, width_key};
use crate::lumber::{Grade, Species, values};
use crate::section::{Nominal, SawnSection};

/// What one stud carries and how it is built. Axial loads are line loads on
/// top of the wall, plf; the stud takes its spacing's share.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StudInput {
    /// Stud height between plates, ft. A drafting model feeds it from the
    /// stud's height.
    pub height_ft: f64,
    pub spacing_in: f64,
    pub nominal: Nominal,
    pub species: Species,
    pub grade: Grade,
    pub dead_plf: f64,
    pub live_plf: f64,
    pub roof_live_plf: f64,
    pub snow_plf: f64,
    /// Out-of-plane wind on the wall face, components and cladding,
    /// strength level, psf. ASD uses 0.6 of it.
    pub wind_psf: f64,
    /// Sheathing on the wall braces the weak axis.
    pub sheathed: bool,
    /// Wind deflection limit, as L/n. 240 for brittle finishes, 120 for
    /// flexible (IBC Table 1604.3).
    pub defl_limit: f64,
    /// ASCE 7 edition of the load combinations (`asce-7-22`): the project's.
    pub asce7: String,
}

impl Default for StudInput {
    fn default() -> Self {
        Self {
            height_ft: 9.0,
            spacing_in: 16.0,
            nominal: Nominal::N2x6,
            species: Species::DougFirLarch,
            grade: Grade::No2,
            dead_plf: 300.0,
            live_plf: 0.0,
            roof_live_plf: 0.0,
            snow_plf: 450.0,
            wind_psf: 25.0,
            sheathed: true,
            defl_limit: 240.0,
            asce7: crate::combos::DEFAULT_ASCE7.into(),
        }
    }
}

/// One ASD load combination on one stud.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudCombo {
    pub name: String,
    pub cd: f64,
    /// Axial load on the stud, lb.
    pub p_lb: f64,
    /// Wind moment, in·lb.
    pub m_in_lb: f64,
    /// fc and Fc′, psi.
    pub fc: f64,
    pub fc_adj: f64,
    pub cp: f64,
    /// fb and Fb′, psi (zero without wind).
    pub fb: f64,
    pub fb_adj: f64,
    /// fc/Fc′ without wind; NDS eq. 3.9-3 with it.
    pub ratio: f64,
}

/// One line of the check, as the joist check writes them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudCheck {
    pub section: String,
    /// Slenderness about the axis that buckles, and NDS 3.7.1.4's limit.
    pub le_d: f64,
    /// Euler buckling stress FcE, psi.
    pub fce: f64,
    pub combos: Vec<StudCombo>,
    pub items: Vec<StudItem>,
    pub ratio: f64,
    pub passes: bool,
    /// The tallest stud of this size, spacing and load that passes, ft, to
    /// the nearest 1/8 in. Drafting can show it beside the wall.
    pub max_height_ft: f64,
    pub notes: Vec<String>,
}

fn cite(loc: &str) -> String {
    format!("code:{NDS_KEY}/{loc}")
}

/// NDS eq. 3.7-1.
pub fn column_stability(fce: f64, fc_star: f64, c: f64) -> f64 {
    if fc_star <= 0.0 {
        return 1.0;
    }
    let r = fce / fc_star;
    let a = (1.0 + r) / (2.0 * c);
    (a - (a * a - r / c).max(0.0).sqrt()).clamp(0.0, 1.0)
}

/// The library numbers a stud check uses.
struct Factors {
    cd: [f64; 5],
    cr: f64,
    cf_fb: f64,
    cf_fc: f64,
}

const PERMANENT: usize = 0;
const TEN_YEARS: usize = 1;
const TWO_MONTHS: usize = 2;
const SEVEN_DAYS: usize = 3;
const TEN_MINUTES: usize = 4;

/// CF on Fc and Fb and Cr for a stud of `nom`, from the code library.
pub fn size_factors(nom: Nominal, repetitive: bool) -> Result<(f64, f64, f64), String> {
    let f = factors(nom, repetitive)?;
    Ok((f.cf_fc, f.cf_fb, f.cr))
}

fn factors(nom: Nominal, repetitive: bool) -> Result<Factors, String> {
    let ed = ses_codes::catalog()
        .edition(NDS)
        .ok_or_else(|| format!("{NDS} is not in the code library"))?;
    let look = |loc: &str, keys: &[&str], out: &str| -> Result<f64, String> {
        ed.provision(loc)
            .and_then(|p| p.lookups.first())
            .and_then(|l| l.value(keys, out))
            .ok_or_else(|| format!("{NDS} {loc} has no {out} for {}", keys.join(" ")))
    };
    let cd = |k: &str| look("Table 2.3.2", &[k], "CD");
    Ok(Factors {
        cd: [
            cd("permanent")?,
            cd("ten_years")?,
            cd("two_months")?,
            cd("seven_days")?,
            cd("ten_minutes")?,
        ],
        cr: look(
            "4.3.9",
            &[if repetitive { "repetitive" } else { "other" }],
            "Cr",
        )?,
        cf_fb: look("Table 4A", &[width_key(nom), "Fb"], "CF")?,
        cf_fc: look("Table 4A", &[width_key(nom), "Fc"], "CF")?,
    })
}

/// ASCE 7 ASD combinations that carry load: (name, D, L, Lr, S, W, duration).
/// The ASD combinations of the project's ASCE 7 edition (code library,
/// 2.4.1) that carry a load this wall has; factors on D, L, Lr, S, W.
/// Seismic rows are left out: a stud wall's in-plane seismic is the shear
/// wall's check, and out-of-plane seismic is far below wind here.
fn combos(i: &StudInput) -> Result<Vec<(String, [f64; 5], usize)>, String> {
    let has = |x: f64| x.abs() > 0.0;
    let present = [true, has(i.live_plf), has(i.snow_plf), has(i.roof_live_plf), has(i.wind_psf)];
    Ok(crate::combos::asd(&i.asce7, true)?
        .into_iter()
        .filter(|c| c.k[5] == 0.0 && (0..5).all(|j| c.k[j] == 0.0 || present[j]))
        .map(|c| {
            let dur = match c.duration {
                "permanent" => PERMANENT,
                "ten_years" => TEN_YEARS,
                "two_months" => TWO_MONTHS,
                "seven_days" => SEVEN_DAYS,
                _ => TEN_MINUTES,
            };
            (c.name, [c.k[0], c.k[1], c.k[3], c.k[2], c.k[4]], dur)
        })
        .collect())
}

struct Run {
    le_d: f64,
    fce: f64,
    combos: Vec<StudCombo>,
    p_max: f64,
}

/// The numbers one pass over the combinations reads. A page's sealed
/// combinations node fills them from its own reads (ADR 0105), so the
/// page and `check_stud` run the same Rust.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StudNumbers {
    /// Stud height, ft.
    pub height_ft: f64,
    /// Tributary width, ft.
    pub trib_ft: f64,
    /// Line loads on the wall, plf: D, L, Lr, S; and wind on the face, psf.
    pub lines: [f64; 4],
    pub wind_psf: f64,
    pub area: f64,
    pub s: f64,
    pub fc: f64,
    pub fb: f64,
    pub cm: f64,
    pub ct: f64,
    pub cf_fc: f64,
    pub cf_fb: f64,
    pub cr: f64,
    /// FcE about the axis that buckles, and about the strong axis.
    pub fce: f64,
    pub fce1: f64,
}

/// The ASD combinations of `i`'s ASCE 7 edition that carry a load this
/// wall has, each with its load duration factor CD: (name, factors on D,
/// L, Lr, S, W, CD).
pub fn combo_rows(i: &StudInput) -> Result<Vec<(String, [f64; 5], f64)>, String> {
    let f = factors(i.nominal, i.spacing_in <= 24.0)?;
    Ok(combos(i)?.into_iter().map(|(n, k, dur)| (n, k, f.cd[dur])).collect())
}

/// One pass over the combinations at the numbers given.
pub fn combos_at(rows: &[(String, [f64; 5], f64)], n: &StudNumbers) -> Vec<StudCombo> {
    let mut out = Vec::new();
    for (name, k, cd) in rows.iter().cloned() {
        let line = k[0] * n.lines[0] + k[1] * n.lines[1] + k[2] * n.lines[2] + k[3] * n.lines[3];
        let p = line * n.trib_ft;
        let w = k[4] * n.wind_psf * n.trib_ft; // plf
        let m = w * n.height_ft * n.height_ft / 8.0 * 12.0; // in·lb
        let fc_star = n.fc * cd * n.cm * n.ct * n.cf_fc;
        let cp = column_stability(n.fce, fc_star, 0.8);
        let fc_adj = fc_star * cp;
        let fc = p / n.area;
        let fb_adj = n.fb * cd * n.cm * n.ct * n.cf_fb * n.cr;
        let fb = m / n.s;
        let ratio = if m > 0.0 {
            if fc >= n.fce1 {
                f64::INFINITY
            } else {
                (fc / fc_adj).powi(2) + fb / (fb_adj * (1.0 - fc / n.fce1))
            }
        } else {
            fc / fc_adj
        };
        out.push(StudCombo { name, cd, p_lb: p, m_in_lb: m, fc, fc_adj, cp, fb, fb_adj, ratio });
    }
    out
}

fn run(i: &StudInput, f: &Factors, table: &[(String, [f64; 5], usize)], height_ft: f64) -> Run {
    let s = SawnSection::from_nominal(i.nominal);
    let v = values(i.species, i.grade);
    let le = height_ft * 12.0;
    // The axis that buckles: strong unless the weak axis is unbraced.
    let d = if i.sheathed { s.d } else { s.b };
    let le_d = le / d;
    let emin_adj = v.e_min * v.cm * v.ct;
    let fce = 0.822 * emin_adj / (le_d * le_d);
    // Strong-axis wind FcE for the moment magnifier (eq. 3.9-3).
    let fce1 = 0.822 * emin_adj / ((le / s.d) * (le / s.d));
    let n = StudNumbers {
        height_ft,
        trib_ft: i.spacing_in / 12.0,
        lines: [i.dead_plf, i.live_plf, i.roof_live_plf, i.snow_plf],
        wind_psf: i.wind_psf,
        area: s.area,
        s: s.s,
        fc: v.fc,
        fb: v.fb,
        cm: v.cm,
        ct: v.ct,
        cf_fc: f.cf_fc,
        cf_fb: f.cf_fb,
        cr: f.cr,
        fce,
        fce1,
    };
    let rows: Vec<_> = table.iter().map(|(nm, k, dur)| (nm.clone(), *k, f.cd[*dur])).collect();
    let combos = combos_at(&rows, &n);
    let p_max = combos.iter().map(|c| c.p_lb).fold(0.0, f64::max);
    Run { le_d, fce, combos, p_max }
}

fn deflection(i: &StudInput, height_ft: f64) -> (f64, f64) {
    let s = SawnSection::from_nominal(i.nominal);
    let v = values(i.species, i.grade);
    // IBC Table 1604.3 note f: 0.42 of the components and cladding wind.
    let w = 0.42 * i.wind_psf * i.spacing_in / 12.0 / 12.0; // lb/in
    let l = height_ft * 12.0;
    (5.0 * w * l.powi(4) / (384.0 * v.e * s.i), l / i.defl_limit)
}

fn worst(i: &StudInput, f: &Factors, table: &[(String, [f64; 5], usize)], h: f64) -> f64 {
    let r = run(i, f, table, h);
    let mut worst = r.combos.iter().map(|c| c.ratio).fold(0.0, f64::max);
    if r.le_d > 50.0 {
        worst = f64::INFINITY;
    }
    if i.wind_psf > 0.0 {
        let (d, lim) = deflection(i, h);
        worst = worst.max(d / lim);
    }
    worst
}

fn item(name: &str, demand: f64, capacity: f64, unit: &str, cites: Vec<String>) -> StudItem {
    let ratio = if capacity > 0.0 {
        demand / capacity
    } else {
        f64::INFINITY
    };
    StudItem {
        name: name.into(),
        demand,
        capacity,
        unit: unit.into(),
        ratio,
        cites,
    }
}

pub fn check_stud(i: &StudInput) -> Result<StudCheck, String> {
    if !(i.height_ft.is_finite() && i.height_ft > 0.0) {
        return Err("A stud height must be greater than zero".into());
    }
    if !(i.spacing_in.is_finite() && i.spacing_in > 0.0) {
        return Err("Stud spacing must be greater than zero".into());
    }
    if !(i.defl_limit.is_finite() && i.defl_limit > 0.0) {
        return Err("The deflection limit must be greater than zero".into());
    }
    let f = factors(i.nominal, i.spacing_in <= 24.0)?;
    let table = combos(i)?;
    let r = run(i, &f, &table, i.height_ft);
    let s = SawnSection::from_nominal(i.nominal);
    let v = values(i.species, i.grade);
    let mut items = Vec::new();
    items.push(item(
        "Slenderness le/d",
        r.le_d,
        50.0,
        "",
        vec![cite("3.7.1")],
    ));
    let by = |pick: &dyn Fn(&StudCombo) -> bool| {
        r.combos
            .iter()
            .filter(|c| pick(c))
            .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
    };
    if let Some(c) = by(&|c| c.m_in_lb == 0.0) {
        items.push(item(
            &format!("Compression, {}", c.name),
            c.fc,
            c.fc_adj,
            "psi",
            vec![
                cite("3.6"),
                cite("3.7.1"),
                cite("Table 2.3.2"),
                cite("Table 4A"),
            ],
        ));
    }
    if let Some(c) = by(&|c| c.m_in_lb > 0.0) {
        items.push(item(
            &format!("Compression and wind bending, {}", c.name),
            c.ratio,
            1.0,
            "",
            vec![cite("3.9.2"), cite("4.3.9"), cite("Table 4A")],
        ));
    }
    items.push(item(
        "Bearing on the plate",
        r.p_max / s.area,
        v.fc_perp,
        "psi",
        vec![cite("3.10")],
    ));
    if i.wind_psf > 0.0 {
        let (d, lim) = deflection(i, i.height_ft);
        items.push(item(
            &format!("Wind deflection (L/{})", i.defl_limit),
            d,
            lim,
            "in",
            vec![cite("3.5")],
        ));
    }
    let ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    // Tallest passing height, by halving, to 1/8 in.
    let (mut lo, mut hi) = (0.0_f64, 60.0_f64);
    if worst(i, &f, &table, hi) <= 1.0 {
        lo = hi;
    } else {
        while (hi - lo) * 12.0 > 0.125 {
            let mid = (lo + hi) / 2.0;
            if worst(i, &f, &table, mid) <= 1.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }
    let max_height_ft = (lo * 96.0).floor() / 96.0;
    let mut notes = vec![
        format!(
            "Fc = {} psi × CD × CF {} × CP; Fb = {} psi × CD × CF {} × Cr {}; Emin = {} psi; Fc⊥ = {} psi. Representative No.2 values (ses-wood), factors from {NDS}.",
            v.fc, f.cf_fc, v.fb, f.cf_fb, f.cr, v.e_min, v.fc_perp
        ),
        "Pinned ends (Ke = 1.0), dry service. Wind is components and cladding at strength level; ASD uses 0.6 W, deflection 0.42 W.".into(),
    ];
    notes.push(if i.sheathed {
        "Sheathing braces the weak axis and the compression edge (CL = 1).".into()
    } else {
        "No sheathing: the weak axis buckles over the full height.".into()
    });
    Ok(StudCheck {
        section: format!(
            "{} {} {} @ {} in",
            i.species.label(),
            i.grade.label(),
            i.nominal.label(),
            i.spacing_in
        ),
        le_d: r.le_d,
        fce: r.fce,
        combos: r.combos,
        items,
        ratio,
        passes: ratio <= 1.0,
        max_height_ft,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axial_only() -> StudInput {
        StudInput {
            wind_psf: 0.0,
            ..Default::default()
        }
    }

    #[test]
    fn stability_matches_the_code_library_goldens() {
        // NDS eq. 3.7-1 goldens: FcE = 1001.5 for le 120, d 5.5; CP = 0.5405.
        let c = check_stud(&StudInput {
            height_ft: 10.0,
            ..axial_only()
        })
        .unwrap();
        assert!((c.fce - 1001.5).abs() < 0.1, "{}", c.fce);
        assert!((column_stability(1001.5, 1500.0, 0.8) - 0.5405).abs() < 0.002);
    }

    #[test]
    fn snow_takes_its_two_month_duration() {
        // ASCE 7-22 (strength-level snow): D + 0.7S = 300 + 315 = 615 plf.
        let now = check_stud(&axial_only()).unwrap();
        let s22 = now.combos.iter().find(|c| c.name == "D + 0.7S").unwrap();
        assert!((s22.p_lb - 615.0 * 16.0 / 12.0).abs() < 1e-9);
        assert_eq!(s22.cd, 1.15);
        // ASCE 7-16 wrote D + S.
        let c = check_stud(&StudInput { asce7: "asce-7-16".into(), ..axial_only() }).unwrap();
        let snow = c.combos.iter().find(|c| c.name == "D + S").unwrap();
        assert_eq!(snow.cd, 1.15);
        // 750 plf × 16/12 = 1,000 lb on one 2x6.
        assert!((snow.p_lb - 1000.0).abs() < 1e-9);
        assert!((snow.fc - 1000.0 / 8.25).abs() < 1e-9);
        // Fc* = 1350 × 1.15 × CF 1.1.
        let fc_star = 1350.0 * 1.15 * 1.1;
        assert!((snow.fc_adj - fc_star * column_stability(c.fce, fc_star, 0.8)).abs() < 1e-9);
        assert!(c.passes);
    }

    #[test]
    fn wind_adds_bending_by_eq_3_9_3() {
        let c = check_stud(&StudInput::default()).unwrap();
        let w = c.combos.iter().find(|c| c.name == "D + 0.6W").unwrap();
        assert_eq!(w.cd, 1.6);
        // 0.6 × 25 psf × 16/12 = 20 plf; M = 20 × 81 / 8 × 12 = 2,430 in·lb.
        assert!((w.m_in_lb - 2430.0).abs() < 1e-9);
        // Fb′ = 900 × 1.6 × CF 1.3 × Cr 1.15.
        assert!((w.fb_adj - 900.0 * 1.6 * 1.3 * 1.15).abs() < 1e-9);
        let fce = 0.822 * 580_000.0 / (108.0_f64 / 5.5).powi(2);
        let want = (w.fc / w.fc_adj).powi(2) + w.fb / (w.fb_adj * (1.0 - w.fc / fce));
        assert!((w.ratio - want).abs() < 1e-12);
        assert!(
            c.items
                .iter()
                .any(|i| i.name.starts_with("Compression and wind"))
        );
    }

    #[test]
    fn the_tallest_passing_height_is_where_it_stops_passing() {
        let i = StudInput::default();
        let c = check_stud(&i).unwrap();
        assert!(c.passes && c.max_height_ft > i.height_ft, "{c:?}");
        let at = check_stud(&StudInput {
            height_ft: c.max_height_ft,
            ..i.clone()
        })
        .unwrap();
        assert!(at.passes);
        let over = check_stud(&StudInput {
            height_ft: c.max_height_ft + 0.25,
            ..i.clone()
        })
        .unwrap();
        assert!(!over.passes);
    }

    #[test]
    fn without_sheathing_the_weak_axis_governs() {
        let braced = check_stud(&axial_only()).unwrap();
        let open = check_stud(&StudInput {
            sheathed: false,
            ..axial_only()
        })
        .unwrap();
        assert!((open.le_d - 108.0 / 1.5).abs() < 1e-9);
        // 72 > 50: NDS 3.7.1.4 refuses it.
        assert!(!open.passes);
        assert!(braced.passes);
    }
}
