//! Floor joists: one repetitive member under a uniform floor load, checked
//! for bending, shear and deflection.
//!
//! Sawn lumber is checked to NDS with the adjustment factors read from the
//! code library (load duration Table 2.3.2, repetitive member 4.3.9, size
//! factor Supplement Table 4A), so a change there reaches the check.
//! Prefabricated I-joists are checked against the maker's allowable
//! moment, shear and stiffness, which are product values, not code values.

use serde::{Deserialize, Serialize};

use crate::lumber::{Grade, Species, values};
use crate::section::{Nominal, SawnSection};

/// The code edition the factors are read from.
pub const NDS: &str = "NDS 2024";
pub(crate) const NDS_KEY: &str = "nds-2024";

/// A prefabricated wood I-joist and the maker's allowable values (100%
/// load duration, dry service, no web stiffeners), one ply.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct IJoist {
    pub key: &'static str,
    pub label: &'static str,
    pub depth_in: f64,
    pub flange_in: f64,
    /// Bending stiffness EI, lb·in².
    pub ei: f64,
    /// Allowable moment, ft·lb.
    pub moment_ft_lb: f64,
    /// Allowable shear, lb.
    pub shear_lb: f64,
    /// Allowable end reaction at 1 3/4 in and at 3 1/2 in of bearing, lb.
    pub r175_lb: f64,
    pub r350_lb: f64,
    /// The maker's shear deflection coefficient: Δv = 12 w L² / (K d 10⁵).
    pub k: f64,
    pub weight_plf: f64,
    /// Some value is still marked `?` in the code library.
    pub verify: bool,
}

/// The code library edition the I-joists are read from.
pub const IJOIST_KEY: &str = "wy-esr-1153-2025";

/// Every I-joist in the code library (TJI, ESR-1153), lightest series
/// first. Before 2026-12-23 these were typed here, with EI 5 to 20% over
/// the report's.
pub fn ijoists() -> &'static [IJoist] {
    static J: std::sync::OnceLock<Vec<IJoist>> = std::sync::OnceLock::new();
    J.get_or_init(|| {
        let Some(l) = ses_codes::catalog().edition_by_key(IJOIST_KEY).and_then(|e| e.provision("Table IJoist")).and_then(|p| p.lookups.first()) else { return Vec::new() };
        l.rows
            .iter()
            .filter_map(|r| {
                let get = |name: &str| l.outputs.iter().position(|o| o == name).and_then(|k| r.values.get(k).copied().flatten());
                let key: &'static str = r.keys.first()?;
                let series = key.strip_prefix("tji")?.split('-').next()?;
                let depth_in = get("d")?;
                let label = format!("{}\" TJI {series}", if depth_in == 9.5 { "9 1/2".into() } else if depth_in == 11.875 { "11 7/8".into() } else { format!("{depth_in}") });
                Some(IJoist {
                    key,
                    label: Box::leak(label.into_boxed_str()),
                    depth_in,
                    flange_in: get("bf")?,
                    ei: get("EI")?,
                    moment_ft_lb: get("M")?,
                    shear_lb: get("V")?,
                    r175_lb: get("R175")?,
                    r350_lb: get("R350")?,
                    k: get("K")?,
                    weight_plf: get("wt")?,
                    verify: r.verify,
                })
            })
            .collect()
    })
}

pub fn ijoist(key: &str) -> Option<&'static IJoist> {
    ijoists().iter().find(|j| j.key == key)
}

/// What a joist is made of. Lumber is nominal (2x10); actual sizes come
/// from the section table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JoistSection {
    Sawn {
        nominal: Nominal,
        species: Species,
        #[serde(default)]
        grade: Grade,
        /// Plies nailed together (2 for a doubled joist).
        #[serde(default = "one")]
        plies: u8,
    },
    IJoist {
        key: String,
        #[serde(default = "one")]
        plies: u8,
    },
}

fn one() -> u8 {
    1
}

impl JoistSection {
    pub fn sawn(nominal: Nominal) -> Self {
        Self::Sawn { nominal, species: Species::DougFirLarch, grade: Grade::No2, plies: 1 }
    }

    pub fn ijoist(key: &str) -> Self {
        Self::IJoist { key: key.into(), plies: 1 }
    }

    pub fn plies(&self) -> u8 {
        match self {
            Self::Sawn { plies, .. } | Self::IJoist { plies, .. } => (*plies).max(1),
        }
    }

    pub fn with_plies(&self, n: u8) -> Self {
        let mut s = self.clone();
        match &mut s {
            Self::Sawn { plies, .. } | Self::IJoist { plies, .. } => *plies = n.max(1),
        }
        s
    }

    /// "2x10 DF-L No.2", "(2) 11 7/8\" TJI 210".
    pub fn label(&self) -> String {
        let base = match self {
            Self::Sawn { nominal, species, grade, .. } => {
                let sp = species.short();
                format!("{} {sp} {}", nominal.label(), grade.label())
            }
            Self::IJoist { key, .. } => ijoist(key).map(|j| j.label.to_string()).unwrap_or_else(|| key.clone()),
        };
        if self.plies() > 1 { format!("({}) {base}", self.plies()) } else { base }
    }

    /// Depth, in.
    pub fn depth_in(&self) -> f64 {
        match self {
            Self::Sawn { nominal, .. } => SawnSection::from_nominal(*nominal).d,
            Self::IJoist { key, .. } => ijoist(key).map(|j| j.depth_in).unwrap_or(0.0),
        }
    }

    /// Width of one ply, in (I-joist flanges are taken as 2.06 in).
    pub fn width_in(&self) -> f64 {
        match self {
            Self::Sawn { nominal, .. } => SawnSection::from_nominal(*nominal).b,
            Self::IJoist { .. } => 2.0625,
        }
    }
}

/// The load on one joist line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JoistDemand {
    pub span_ft: f64,
    pub spacing_in: f64,
    pub dead_psf: f64,
    pub live_psf: f64,
    /// Live load deflection limit, as L/n (360 by default).
    #[serde(default = "l360")]
    pub live_limit: f64,
    /// Total load deflection limit, as L/n (240 by default).
    #[serde(default = "l240")]
    pub total_limit: f64,
}

fn l360() -> f64 {
    360.0
}
fn l240() -> f64 {
    240.0
}

impl Default for JoistDemand {
    fn default() -> Self {
        Self { span_ft: 14.0, spacing_in: 16.0, dead_psf: 12.0, live_psf: 40.0, live_limit: 360.0, total_limit: 240.0 }
    }
}

/// NDS adjustment factors for a sawn bending member, with where each came
/// from (code library addresses, `code:<edition key>/<loc>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NdsFactors {
    /// Load duration, occupancy live (ten years).
    pub cd_live: f64,
    /// Load duration, dead only (permanent).
    pub cd_dead: f64,
    /// Repetitive member.
    pub cr: f64,
    /// Size factor on Fb.
    pub cf: f64,
    pub cites: Vec<String>,
}

pub(crate) fn width_key(nom: Nominal) -> &'static str {
    match nom {
        Nominal::N2x4 | Nominal::N4x4 => "2-4",
        Nominal::N2x6 => "6",
        Nominal::N2x8 => "8",
        Nominal::N2x10 => "10",
        Nominal::N2x12 => "12",
    }
}

/// Factors for `nom` from the code library. A repetitive member is three
/// or more joists at 24 in or less, joined by a load-distributing element
/// (floor sheathing).
pub fn nds_factors(nom: Nominal, repetitive: bool) -> Result<NdsFactors, String> {
    let ed = ses_codes::catalog().edition(NDS).ok_or_else(|| format!("{NDS} is not in the code library"))?;
    let look = |loc: &str, keys: &[&str], out: &str| -> Result<f64, String> {
        ed.provision(loc)
            .and_then(|p| p.lookups.first())
            .and_then(|l| l.value(keys, out))
            .ok_or_else(|| format!("{NDS} {loc} has no {out} for {}", keys.join(" ")))
    };
    Ok(NdsFactors {
        cd_live: look("Table 2.3.2", &["ten_years"], "CD")?,
        cd_dead: look("Table 2.3.2", &["permanent"], "CD")?,
        cr: look("4.3.9", &[if repetitive { "repetitive" } else { "other" }], "Cr")?,
        cf: look("Table 4A", &[width_key(nom), "Fb"], "CF")?,
        cites: vec![
            format!("code:{NDS_KEY}/Table 2.3.2"),
            format!("code:{NDS_KEY}/4.3.9"),
            format!("code:{NDS_KEY}/Table 4A"),
        ],
    })
}

/// One line of a joist check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JoistItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JoistCheck {
    pub section: String,
    /// Line loads on one joist, plf.
    pub dead_plf: f64,
    pub live_plf: f64,
    /// Support reaction under dead + live, lb (what a hanger or bearing
    /// detail must carry).
    pub reaction_lb: f64,
    pub items: Vec<JoistItem>,
    /// Largest ratio.
    pub ratio: f64,
    pub passes: bool,
    pub notes: Vec<String>,
}

fn item(name: &str, demand: f64, capacity: f64, unit: &str, cites: Vec<String>) -> JoistItem {
    let ratio = if capacity > 0.0 { demand / capacity } else { f64::INFINITY };
    JoistItem { name: name.into(), demand, capacity, unit: unit.into(), ratio, cites }
}

/// Check one joist line, simply supported, uniform load, compression edge
/// braced by the sheathing (CL = 1).
pub fn check_joist(d: &JoistDemand, sec: &JoistSection) -> Result<JoistCheck, String> {
    if !(d.span_ft.is_finite() && d.span_ft > 0.0) {
        return Err("A joist span must be greater than zero".into());
    }
    if !(d.spacing_in.is_finite() && d.spacing_in > 0.0) {
        return Err("Joist spacing must be greater than zero".into());
    }
    let trib = d.spacing_in / 12.0;
    let (wd, wl) = (d.dead_psf * trib, d.live_psf * trib);
    let l = d.span_ft;
    let m = |w: f64| w * l * l / 8.0; // ft·lb
    let v = |w: f64| w * l / 2.0; // lb
    let defl = |w_plf: f64, ei: f64| 5.0 * (w_plf / 12.0) * (l * 12.0).powi(4) / (384.0 * ei); // in
    let lim = |n: f64| l * 12.0 / n;
    let n = sec.plies() as f64;
    let mut notes = Vec::new();
    let mut items = Vec::new();
    match sec {
        JoistSection::Sawn { nominal, species, grade, .. } => {
            let s = SawnSection::from_nominal(*nominal);
            let v_ref = values(*species, *grade);
            // Three or more joists at 24 in or less share load (4.3.9).
            let f = nds_factors(*nominal, d.spacing_in <= 24.0)?;
            let bending = |cd: f64| v_ref.fb * cd * v_ref.cm * v_ref.ct * f.cf * f.cr * s.s * n / 12.0; // ft·lb
            let shear = |cd: f64| v_ref.fv * cd * v_ref.cm * v_ref.ct * (2.0 / 3.0) * s.area * n; // lb
            let ei = v_ref.e * s.i * n;
            let bend_cites = vec![format!("code:{NDS_KEY}/3.3")].into_iter().chain(f.cites.iter().cloned()).collect::<Vec<_>>();
            items.push(item("Bending, dead + live", m(wd + wl), bending(f.cd_live), "ft·lb", bend_cites.clone()));
            items.push(item("Bending, dead only", m(wd), bending(f.cd_dead), "ft·lb", bend_cites));
            let shear_cites = vec![format!("code:{NDS_KEY}/3.4"), format!("code:{NDS_KEY}/Table 2.3.2")];
            items.push(item("Shear, dead + live", v(wd + wl), shear(f.cd_live), "lb", shear_cites.clone()));
            items.push(item("Shear, dead only", v(wd), shear(f.cd_dead), "lb", shear_cites));
            let defl_cites = vec![format!("code:{NDS_KEY}/3.5")];
            items.push(item(&format!("Deflection, live (L/{})", d.live_limit), defl(wl, ei), lim(d.live_limit), "in", defl_cites.clone()));
            items.push(item(&format!("Deflection, total (L/{})", d.total_limit), defl(wd + wl, ei), lim(d.total_limit), "in", defl_cites));
            notes.push(format!(
                "Fb = {} psi × CD × CF {} × Cr {}; Fv = {} psi × CD; E = {} psi. Reference values are representative No.2 values (ses-wood), factors from {NDS}.",
                v_ref.fb, f.cf, f.cr, v_ref.fv, v_ref.e
            ));
        }
        JoistSection::IJoist { key, .. } => {
            let j = ijoist(key).ok_or_else(|| format!("No I-joist {key} in the product list"))?;
            let f = ses_codes::catalog()
                .edition(NDS)
                .and_then(|e| e.provision("Table 2.3.2"))
                .and_then(|p| p.lookups.first())
                .and_then(|l| l.value(&["ten_years"], "CD"))
                .ok_or("NDS Table 2.3.2 is missing")?;
            let cite = vec![format!("code:{NDS_KEY}/7"), format!("code:{NDS_KEY}/Table 2.3.2")];
            items.push(item("Bending, dead + live", m(wd + wl), j.moment_ft_lb * f * n, "ft·lb", cite.clone()));
            items.push(item("Shear, dead + live", v(wd + wl), j.shear_lb * f * n, "lb", cite));
            items.push(item(&format!("Deflection, live (L/{})", d.live_limit), defl(wl, j.ei * n), lim(d.live_limit), "in", vec![]));
            items.push(item(&format!("Deflection, total (L/{})", d.total_limit), defl(wd + wl, j.ei * n), lim(d.total_limit), "in", vec![]));
            notes.push(format!("{}: maker's allowables M {} ft·lb, V {} lb, EI {:.0}×10⁶ lb·in². Bending deflection only; the maker's equation adds a shear term.", j.label, j.moment_ft_lb, j.shear_lb, j.ei / 1e6));
            if j.verify {
                notes.push(format!("{} values are typed from maker literature and not yet checked by an engineer.", j.label));
            }
        }
    }
    let ratio = items.iter().map(|i| i.ratio).fold(0.0, f64::max);
    Ok(JoistCheck {
        section: sec.label(),
        dead_plf: wd,
        live_plf: wl,
        reaction_lb: v(wd + wl),
        items,
        ratio,
        passes: ratio <= 1.0,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factors_come_from_the_code_library() {
        let f = nds_factors(Nominal::N2x10, true).unwrap();
        assert_eq!((f.cd_live, f.cd_dead, f.cr, f.cf), (1.0, 0.9, 1.15, 1.1));
        assert_eq!(nds_factors(Nominal::N2x6, false).unwrap().cf, 1.3);
        assert_eq!(nds_factors(Nominal::N2x6, false).unwrap().cr, 1.0);
    }

    #[test]
    fn a_2x10_at_16_spans_about_14_ft() {
        let d = JoistDemand { span_ft: 14.0, ..Default::default() };
        let c = check_joist(&d, &JoistSection::sawn(Nominal::N2x10)).unwrap();
        // w = 52 psf × 16/12 = 69.3 plf; M = 69.3 × 14² / 8 = 1,699 ft·lb.
        assert!((c.items[0].demand - 69.333 * 196.0 / 8.0).abs() < 0.1);
        // Fb' S = 900 × 1.1 × 1.15 × 21.39 / 12 = 2,029 ft·lb.
        assert!((c.items[0].capacity - 900.0 * 1.1 * 1.15 * 1.5 * 9.25 * 9.25 / 6.0 / 12.0).abs() < 0.5);
        assert!(c.passes, "{:?}", c.items);
        let long = check_joist(&JoistDemand { span_ft: 18.0, ..d }, &JoistSection::sawn(Nominal::N2x10)).unwrap();
        assert!(!long.passes);
    }

    #[test]
    fn doubling_a_joist_doubles_its_capacity() {
        let d = JoistDemand { span_ft: 17.0, ..Default::default() };
        let one = check_joist(&d, &JoistSection::ijoist("tji210-1178")).unwrap();
        let two = check_joist(&d, &JoistSection::ijoist("tji210-1178").with_plies(2)).unwrap();
        assert!((one.ratio / two.ratio - 2.0).abs() < 1e-9);
        assert_eq!(two.section, "(2) 11 7/8\" TJI 210");
        assert!(one.notes.iter().any(|n| n.contains("not yet checked")));
    }
}
