//! What joins the chords and drags: the splice in a double top plate, the
//! clips from a drag (a drag truss, a beam, a strut) to the wall's top
//! plate, and the sheathing nails that load the drag.
//!
//! Nails are single-shear nails by the NDS yield equations
//! ([`crate::shear_transfer`]). Straps and clips are the maker's allowable
//! loads at the wind and seismic load duration (160 column).

use serde::{Deserialize, Serialize};
use ses_check::{Check, CodeRef, Step, awc_confirm};

use super::own::short;
use crate::shear_transfer::{YieldModes, fe_small, nail, yield_modes};

/// How a chord or drag gets across a joint in the top plate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpliceKind {
    /// The other plate laps the joint, nailed each side of it.
    #[default]
    Lap,
    /// A steel strap across the joint: plates cut by a beam, or a step in
    /// plate height.
    Strap,
}

/// A strap's allowable tension, lb: Douglas fir or southern pine, then
/// spruce-pine-fir or hem-fir (0: not known here).
pub struct Strap {
    pub model: &'static str,
    pub df: f64,
    pub spf: f64,
}

/// Lightest first. Coil straps: Simpson C-C-2026 p. 296, the same numbers as
/// `ses-hardware/data/coils.csv`. MSTC28 and MSTC40: ICC-ES ESR-2105 and
/// Simpson C-C-2017 ?.
pub const STRAPS: &[Strap] = &[
    Strap { model: "CS22", df: 845.0, spf: 845.0 },
    Strap { model: "CS20", df: 1030.0, spf: 1030.0 },
    Strap { model: "CS18", df: 1370.0, spf: 1370.0 },
    Strap { model: "CS16", df: 1705.0, spf: 1705.0 },
    Strap { model: "CS14", df: 2490.0, spf: 2490.0 },
    Strap { model: "MSTC28", df: 3455.0, spf: 2980.0 },
    Strap { model: "CMSTC16", df: 4690.0, spf: 4690.0 },
    Strap { model: "MSTC40", df: 4735.0, spf: 0.0 },
    Strap { model: "CMST14", df: 6475.0, spf: 6475.0 },
    Strap { model: "CMST12", df: 9215.0, spf: 9215.0 },
];

/// Clip from the drag to the wall's top plate, and the way it is pushed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DragClip {
    A34F1,
    /// The lower of the A34's two directions.
    #[default]
    A34F2,
    A35F1,
    A35F2,
}

impl DragClip {
    pub fn label(self) -> &'static str {
        match self {
            Self::A34F1 => "A34, load F1",
            Self::A34F2 => "A34, load F2",
            Self::A35F1 => "A35, load F1",
            Self::A35F2 => "A35, load F2",
        }
    }

    /// Simpson C-C-2026 p. 310, 160 column, 0.131 x 1 1/2 in. nails: DF/SP,
    /// SPF/HF.
    pub fn loads(self) -> (f64, f64) {
        match self {
            Self::A34F1 => (545.0, 480.0),
            Self::A34F2 => (430.0, 370.0),
            Self::A35F1 => (650.0, 560.0),
            Self::A35F2 => (670.0, 575.0),
        }
    }
}

/// Bending yield strength of a common or box nail, psi: 100 ksi to
/// 0.142 in., 90 ksi to 0.177 in., 80 ksi above (NDS Table I1 ?). These give
/// NDS Table 12N's 97, 118 and 141 lb for 8d, 10d and 16d common nails
/// through a DF-L 2x.
pub fn fyb(d: f64) -> f64 {
    if d <= 0.142 {
        100_000.0
    } else if d <= 0.177 {
        90_000.0
    } else {
        80_000.0
    }
}

/// Maker's loads read their DF/SP column at this specific gravity.
pub fn dense(g: f64) -> bool {
    g >= 0.495
}

/// One nail through one 2x plate into another.
pub fn plate_nail(name: &str, g: f64) -> Result<YieldModes, String> {
    let (d, len, _) = nail(name).ok_or_else(|| format!("\"{name}\" is not a nail SES knows"))?;
    let lm = (len - 1.5).min(1.5);
    if lm < 6.0 * d {
        return Err(format!("{name} reaches {lm:.2} in. into the second plate, under 6D = {:.2} in.", 6.0 * d));
    }
    let fe = fe_small(g);
    Ok(yield_modes(d, 1.5, lm, fe, fe, fyb(d)))
}

/// Pieces needed for `force` at `each`.
pub fn count(force: f64, each: f64) -> f64 {
    if force <= 0.0 || each <= 0.0 { 0.0 } else { (force / each - 1e-9).ceil() }
}

fn ratio(demand: f64, capacity: f64) -> f64 {
    if demand <= 0.0 {
        0.0
    } else if capacity > 0.0 {
        demand / capacity
    } else {
        f64::INFINITY
    }
}

fn check(r: f64, text: String) -> Option<Check> {
    Some(Check { ok: r <= 1.0, text, ratio: Some(r) })
}

/// What a joint is built with, for the drawings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Joints {
    /// ASD force the top plate splice carries, lb, and what gives it.
    pub splice_lb: f64,
    pub splice_from: String,
    /// "(12) 16d common each side of the joint".
    pub splice: String,
    /// What it is good for, lb.
    #[serde(default)]
    pub splice_cap_lb: f64,
    pub splice_ratio: f64,
    /// ASD drag force into the wall, lb, at `drag_line`.
    pub drag_lb: f64,
    pub drag_line: String,
    pub drag: String,
    #[serde(default)]
    pub drag_cap_lb: f64,
    pub drag_ratio: f64,
    /// Shear the sheathing nails put into the drag, plf.
    pub edge_plf: f64,
    pub edge: String,
    #[serde(default)]
    pub edge_cap_plf: f64,
    pub edge_ratio: f64,
}

/// The splice across a joint in the plates.
pub struct Splice<'a> {
    pub kind: SpliceKind,
    pub force_lb: f64,
    pub from: &'a str,
    pub cd: f64,
    pub cd_short: f64,
    pub g: f64,
    pub nail: &'a str,
    pub nails: Option<f64>,
    pub lap_ft: f64,
    pub strap: Option<&'a str>,
}

const SPLICE: &str = "Top plate splice";

fn nds() -> Vec<CodeRef> {
    vec![
        awc_confirm("NDS 2024 Table 12.3.1A", "Yield limit equations"),
        awc_confirm("NDS 2024 Table 12.3.3", "Dowel bearing strength"),
        awc_confirm("NDS 2024 Table 2.3.2", "Load duration factor"),
    ]
}

pub fn splice(s: &Splice<'_>, out: &mut Joints) -> Result<Step, String> {
    let f = s.force_lb.abs();
    out.splice_lb = f;
    out.splice_from = s.from.into();
    if s.kind == SpliceKind::Lap {
        let y = plate_nail(s.nail, s.g)?;
        let z = y.z * s.cd;
        let need = count(f, z);
        let n = s.nails.filter(|n| *n > 0.0).unwrap_or(need);
        let r = ratio(f, n * z);
        // Two rows.
        let gap = if n > 0.0 { 24.0 * s.lap_ft / n } else { 0.0 };
        out.splice_ratio = r;
        out.splice_cap_lb = n * z;
        out.splice = if n > 0.0 { format!("({}) {} each side of the joint", short(n), s.nail) } else { "no force to splice".into() };
        let mut note = format!("Counted on each side of the joint, one plate lapping {} ft past it", short(s.lap_ft));
        if n > 0.0 {
            note.push_str(&format!(": two rows at {gap:.1} in."));
            if gap < 3.0 {
                note.push_str(" That is closer than 3 in.: lengthen the lap or use a strap.");
            }
        }
        note.push_str(" SDPWS 4.1 does not let the sheathing splice a chord.");
        return Ok(Step {
            n: "4.4".into(),
            title: SPLICE.into(),
            refs: nds(),
            formula: "Z = smallest yield mode; Z′ = Z CD; n = F / Z′, rounded up".into(),
            subst: format!("F = {f:.0} lb ({}); {}: Z = {:.1} lb (mode {}); Z′ = {:.1} × {} = {z:.1} lb; needs {need:.0}", s.from, s.nail, y.z, y.governs, y.z, short(s.cd)),
            result: out.splice.clone(),
            check: check(r, format!("{f:.0} / ({} × {z:.1}) = {r:.2}", short(n))),
            note,
        });
    }
    let k = s.cd / s.cd_short;
    let load = |t: &Strap| if dense(s.g) { t.df } else { t.spf } * k.min(1.0);
    let typed = s.strap.map(str::trim).filter(|m| !m.is_empty());
    let picked = match typed {
        Some(m) => STRAPS.iter().find(|t| t.model == m).ok_or_else(|| format!("\"{m}\" is not a strap SES has values for"))?,
        None => STRAPS.iter().find(|t| load(t) >= f).or(STRAPS.last()).ok_or("no straps")?,
    };
    let cap = load(picked);
    if cap <= 0.0 {
        return Err(format!("{} has no value here for framing with G = {}", picked.model, short(s.g)));
    }
    let r = ratio(f, cap);
    out.splice_ratio = r;
    out.splice_cap_lb = cap;
    out.splice = format!("{} strap across the joint", picked.model);
    Ok(Step {
        n: "4.4".into(),
        title: SPLICE.into(),
        refs: vec![awc_confirm("NDS 2024 Table 2.3.2", "Load duration factor")],
        formula: "F ≤ strap allowable (maker, 160 column) × CD / 1.6".into(),
        subst: format!("F = {f:.0} lb ({}); {}: {cap:.0} lb", s.from, picked.model),
        result: out.splice.clone(),
        check: check(r, format!("{f:.0} / {cap:.0} = {r:.2}")),
        note: "Simpson Strong-Tie's allowable load, with every nail its catalog lists. Use a strap where a beam cuts the plates or the plate height steps.".into(),
    })
}

/// The drag into the wall that takes it.
pub struct Drag<'a> {
    pub line: &'a str,
    pub force_lb: f64,
    pub clip: DragClip,
    pub clips: Option<f64>,
    pub g: f64,
    /// Load duration over the 1.6 the clip loads are listed at.
    pub cd_ratio: f64,
}

pub fn drag(d: &Drag<'_>, out: &mut Joints) -> Step {
    let f = d.force_lb.abs();
    let (df, spf) = d.clip.loads();
    let each = if dense(d.g) { df } else { spf } * d.cd_ratio.min(1.0);
    let need = count(f, each);
    let n = d.clips.filter(|n| *n > 0.0).unwrap_or(need);
    let r = ratio(f, n * each);
    out.drag_lb = f;
    out.drag_line = d.line.into();
    out.drag_ratio = r;
    out.drag_cap_lb = n * each;
    out.drag = if n > 0.0 { format!("({}) {}", short(n), d.clip.label()) } else { "no drag force".into() };
    Step {
        n: "4.5".into(),
        title: "Drag to wall top plate".into(),
        refs: vec![awc_confirm("ASCE 7-22 12.10.2.1", "Collector elements and connections")],
        formula: "n = F / Z_clip, rounded up".into(),
        subst: format!("Line {}: F = {f:.0} lb; {} = {each:.0} lb each; needs {need:.0}", d.line, d.clip.label()),
        result: out.drag.clone(),
        check: check(r, format!("{f:.0} / ({} × {each:.0}) = {r:.2}", short(n))),
        note: "F is also the force to give the truss maker for a drag truss (ASD, either direction). Clip loads are Simpson Strong-Tie C-C-2026, 160 column; pick the direction your detail pushes the clip.".into(),
    }
}

/// The sheathing's nails into the drag, loaded from both sides.
pub struct Edge<'a> {
    pub line: &'a str,
    pub reaction_lb: f64,
    pub length_ft: f64,
    pub panel_in: f64,
    pub panel_g: f64,
    pub nail: &'a str,
    pub spacing_in: f64,
    pub rows: f64,
    pub g: f64,
    pub cd: f64,
}

pub fn edge(e: &Edge<'_>, out: &mut Joints) -> Result<Step, String> {
    let (d, len, _) = nail(e.nail).ok_or_else(|| format!("\"{}\" is not a nail SES knows", e.nail))?;
    let y = yield_modes(d, e.panel_in, len - e.panel_in, fe_small(e.panel_g), fe_small(e.g), fyb(d));
    let z = y.z * e.cd;
    let v = e.reaction_lb.abs() / e.length_ft;
    let cap = z * e.rows * 12.0 / e.spacing_in;
    let r = ratio(v, cap);
    out.edge_plf = v;
    out.edge_ratio = r;
    out.edge_cap_plf = cap;
    out.edge = format!("{}{} at {} in. into the drag", if e.rows > 1.0 { format!("{} rows of ", short(e.rows)) } else { String::new() }, e.nail, short(e.spacing_in));
    Ok(Step {
        n: "4.6".into(),
        title: "Sheathing nails into the drag line".into(),
        refs: nds(),
        formula: "v = R / ℓ_line; v_nails = Z CD × rows × 12 / s".into(),
        subst: format!(
            "Line {}: v = {:.0} / {:.1} = {v:.1} plf; Z = {:.1} lb (mode {}); v_nails = {:.1} × {} × {} × 12 / {} = {cap:.1} plf",
            e.line,
            e.reaction_lb.abs(),
            e.length_ft,
            y.z,
            y.governs,
            y.z,
            short(e.cd),
            short(e.rows),
            short(e.spacing_in)
        ),
        result: format!("{v:.1} plf on {cap:.1} plf"),
        check: check(r, format!("{v:.1} / {cap:.1} = {r:.2}")),
        note: "Sheathing that runs over the drag loads its one row of nails from both sides. Where panels meet on it, each panel has its own row. Nail at the boundary spacing for the drag's whole length, over the wall and past it.".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NDS Table 12N, DF-L (G = 0.50), 1 1/2 in. side member ?: 10d common
    /// 118 lb, 16d common 141 lb. By hand, mode IV of a 16d is
    /// 0.162² / 2.2 × √(2 × 4,637 × 90,000 / 6) = 140.7 lb.
    #[test]
    fn plate_nails_match_the_nds_table() {
        for (name, z) in [("10d common", 118.0), ("16d common", 141.0)] {
            let y = plate_nail(name, 0.50).unwrap();
            assert!((y.z - z).abs() < 1.0, "{name}: {y:?}");
            assert_eq!(y.governs, "IV");
        }
    }

    #[test]
    fn the_count_carries_the_force() {
        assert_eq!(count(1000.0, 200.0), 5.0);
        assert_eq!(count(1001.0, 200.0), 6.0);
        assert_eq!(count(0.0, 200.0), 0.0);
    }

    #[test]
    fn a_blank_strap_is_the_lightest_that_works() {
        let mut out = Joints::default();
        let s = Splice { kind: SpliceKind::Strap, force_lb: 3200.0, from: "drag", cd: 1.6, cd_short: 1.6, g: 0.5, nail: "16d common", nails: None, lap_ft: 4.0, strap: None };
        splice(&s, &mut out).unwrap();
        assert_eq!(out.splice, "MSTC28 strap across the joint");
        // Lower in SPF, so the next one up.
        splice(&Splice { g: 0.42, ..s }, &mut out).unwrap();
        assert_eq!(out.splice, "CMSTC16 strap across the joint");
    }

    /// Bailey S-2: eight A34 on a 3.9 k drag truss.
    #[test]
    fn eight_a34_hold_3900_lb_only_in_the_strong_direction() {
        let mut out = Joints::default();
        let d = Drag { line: "B", force_lb: 3900.0, clip: DragClip::A34F1, clips: Some(8.0), g: 0.5, cd_ratio: 1.0 };
        assert!(drag(&d, &mut out).check.unwrap().ok);
        assert!(!drag(&Drag { clip: DragClip::A34F2, ..d }, &mut out).check.unwrap().ok);
    }
}
