//! What the three result views need besides the steps and pictures (ADR 0148):
//! the code basis, each check with its demand and capacity, the tables behind
//! "every combination was run", the loads handed on, and the second looks of
//! the electronic audit.

use ses_calc::continuous::{Line, Piece};
use ses_calc::fbd::num;
use ses_calc::stiffness;
use ses_calc::work::{CheckRow, SecondLook, StepTable, WorkStep};

use crate::calc::{Group, Results, Step};
use crate::cantilever::Eval;
use crate::inputs::{Inputs, LoadKind, LoadPlace, WallType};

const KFT: &str = "kip-ft/ft";

fn n0(x: f64) -> String {
    num(x.round())
}

fn n2(x: f64) -> String {
    format!("{x:.2}")
}

/// The codes this run is worked to.
pub fn basis(inp: &Inputs) -> Vec<String> {
    let edition = ses_codes::combos::edition_id(&inp.asce7).unwrap_or_else(|| inp.asce7.clone());
    let ibc = match inp.asce7.as_str() {
        "asce-7-22" => "IBC 2024",
        "asce-7-16" => "IBC 2021",
        _ => "",
    };
    let mut out = vec![ibc.to_string(), format!("{edition} 2.3.1 (strength), 2.4.1 (stability and bearing)"), "ACI 318-19".into()];
    out.retain(|s| !s.is_empty());
    out
}

/// Symbols, unit and scale of a step's demand and capacity.
fn shape(s: &Step) -> Option<(&'static str, &'static str, &'static str, f64)> {
    let t = s.title.to_ascii_lowercase();
    let has = |w: &str| t.contains(w);
    Some(if has("minimum flexural") {
        ("As,min", "As", "in²/ft", 1.0)
    } else if has("longitudinal") {
        ("As,min", "n·Ab", "in²", 1.0)
    } else if has("minimum vertical") || has("horizontal reinforcement") {
        ("ρmin", "ρ", "%", 100.0)
    } else if has("bar spacing") {
        ("s", "s,max", "in", 1.0)
    } else if has("cover") {
        ("cover needed", "cover", "in", 1.0)
    } else if has("thickness") {
        ("h,min", "h", "in", 1.0)
    } else if has("development") {
        ("ℓdh", "available", "in", 1.0)
    } else if has("deflection") {
        ("Δs", "limit", "in", 1.0)
    } else if has("overturning") || has("sliding") {
        ("FS needed", "FS", "", 1.0)
    } else if has("bearing") {
        ("q,max", "qa", "psf", 1.0)
    } else if has("shear") {
        ("Vu", "φVn", "lb/ft", 1.0)
    } else if has("flexur") {
        ("Mu", "φMn", KFT, 1.0 / 12000.0)
    } else {
        return None;
    })
}

/// The combination a step names in brackets: "[governing: 0.9D + 1.6H]".
fn at(s: &Step) -> String {
    let text = format!("{} {}", s.subst, s.result);
    text.rsplit_once('[').and_then(|(_, t)| t.split_once(']')).map_or(String::new(), |(c, _)| c.trim_start_matches("governing:").trim_start_matches("service:").trim().to_string())
}

/// The provision that sets the limit: the strength or safety rule itself, or
/// else the first code reference that states one, or the step's first source.
fn clause(s: &Step) -> String {
    const RULES: [&str; 5] = ["1807.2.3", "13.3.1.1", "11.5.1.1", "7.5.1.1", "13.2.7.1"];
    let code = |c: &&crate::refs::CodeRef| !matches!(c.source, crate::refs::Source::Bowles) && !c.loc.starts_with('R');
    s.refs
        .iter()
        .find(|c| RULES.contains(&c.loc.as_str()))
        .or_else(|| s.refs.iter().filter(code).find(|c| c.title.contains('≥') || c.title.contains('≤')))
        .or_else(|| s.refs.iter().find(code))
        .or(s.refs.first())
        .map_or(String::new(), |c| format!("{} {}", c.source.short(), c.loc))
}

/// Every check that is one number against another. The strength of the stem
/// and of the footing name the combination that governs them.
pub fn checks(inp: &Inputs, r: &Results) -> Vec<CheckRow> {
    let eval = (inp.kind == WallType::Cantilever).then(|| Eval::new(inp));
    let mut out = Vec::new();
    // The strength at the base is worked before the combination step's brackets.
    let mut flex_at = String::new();
    for s in &r.steps {
        if s.group == Group::WallFlexure && s.title.starts_with("Factored axial") {
            flex_at = at(s);
        }
        let Some([d, c]) = s.check.as_ref().and_then(|c| c.of) else { continue };
        let Some((ds, cs, unit, k)) = shape(s) else { continue };
        let mut place = at(s);
        if place.is_empty() && s.title.starts_with("Design flexural strength") {
            place = flex_at.clone();
        }
        let row = |label: &str, ds: &str, d: f64, cs: &str, c: f64, unit: &str, at: String| CheckRow {
            label: label.into(),
            demand_sym: ds.into(),
            demand: d,
            capacity_sym: cs.into(),
            capacity: c,
            unit: unit.into(),
            ratio: if c > 0.0 { d / c } else { f64::INFINITY },
            at,
            code: clause(s),
        };
        if let (true, Some(e)) = (s.title.starts_with("Resultant location"), &eval) {
            // Two limits in one step: the pressure and the place of the resultant.
            let g = &e.stab.cases[e.stab.gov];
            out.push(row("Soil bearing pressure", ds, g.brg.q_max(), cs, inp.soil.q_allow * g.q_up, unit, g.name.clone()));
            if let Some(w) = e.stab.cases.iter().max_by(|a, b| (a.brg.e.abs() / a.e_limit).total_cmp(&(b.brg.e.abs() / b.e_limit))) {
                out.push(row("Resultant in the footing", "e", w.brg.e.abs(), "limit", w.e_limit, "ft", w.name.clone()));
            }
            continue;
        }
        out.push(row(&s.title, ds, d * k, cs, c * k, unit, place));
    }
    out
}

/// The working behind "every combination was run".
pub fn tables(inp: &Inputs, r: &Results, steps: &[WorkStep]) -> Vec<StepTable> {
    let mut out = Vec::new();
    let mut add = |title: &str, caption: &str, head: &[&str], rows: Vec<Vec<String>>| {
        if let (Some(k), false) = (steps.iter().position(|s| s.title.starts_with(title)), rows.is_empty()) {
            out.push(StepTable { steps: vec![steps[k].number(k)], title: caption.into(), head: head.iter().map(|h| h.to_string()).collect(), rows });
        }
    };
    let flex_head = ["Combination", "Pu, lb/ft", "Mua, kip-ft/ft", "δ", "Mu, kip-ft/ft", "φMn, kip-ft/ft", "Mu/φMn"];
    if inp.kind == WallType::Propped {
        let rows = r
            .flex
            .iter()
            .map(|f| vec![f.combo.clone(), n0(f.pu), n2(f.mua), format!("{:.3}", f.delta), n2(f.mu), n2(f.phi_mn), n2(f.mu / f.phi_mn)])
            .collect();
        add("Factored axial load and first-order moment", "Every strength combination at the span section", &flex_head, rows);
        return out;
    }
    let e = Eval::new(inp);
    let rows = e
        .stem
        .combos
        .iter()
        .zip(&e.stem.res)
        .map(|(c, f)| vec![c.name.clone(), n0(f.pu), n2(f.mua / 12000.0), format!("{:.3}", f.delta), n2(f.mu / 12000.0), n2(f.phi * f.mn / 12000.0), n2(f.ratio)])
        .collect();
    add("Factored axial load and moment at the base", "Every strength combination at the base of the stem", &flex_head, rows);
    let rows = e
        .stab
        .cases
        .iter()
        .map(|c| {
            let q = if c.brg.off_footing() { "off the footing".to_string() } else { n0(c.brg.q_max()) };
            vec![c.name.clone(), n0(c.v), format!("{:.3}", e.model.b - c.xr), format!("{:.3}", c.brg.e.abs()), format!("{:.3}", c.e_limit), q, n0(inp.soil.q_allow * c.q_up)]
        })
        .collect();
    add("Resultant location and bearing pressure", "Every service case", &["Case", "ΣV, lb/ft", "x̄ from the toe, ft", "e, ft", "e limit, ft", "q,max, psf", "qa, psf"], rows);
    let rows = e
        .foot
        .combos
        .iter()
        .zip(&e.foot.res)
        .map(|(c, f)| {
            if f.off {
                return vec![c.name.clone(), n0(f.vu), "off the footing".into(), "".into(), "".into(), "".into(), "".into(), "".into()];
            }
            vec![c.name.clone(), n0(f.vu), n0(f.qu_toe), n0(f.qu_heel), n2(f.mu_toe / 1000.0), n0(f.vu_toe), n2(f.mu_heel / 1000.0), n0(f.vu_heel)]
        })
        .collect();
    add(
        "Factored bearing pressure",
        "Every strength combination under the footing",
        &["Combination", "ΣVu, lb/ft", "qu toe, psf", "qu heel, psf", "Mu toe, kip-ft/ft", "Vu toe, lb/ft", "Mu heel, kip-ft/ft", "Vu heel, lb/ft"],
        rows,
    );
    out
}

/// What the wall gives to the soil, the floor above and the slab, unfactored.
pub fn passes_on(inp: &Inputs, r: &Results) -> StepTable {
    let (w, f) = (&inp.wall, &inp.footing);
    let own = w.gamma_c * (w.thickness / 12.0 * w.height + f.width * f.thickness / 12.0);
    let mut rows = Vec::new();
    let mut row = |case: &str, what: &str, v: f64| {
        if v.abs() > 0.5 {
            rows.push(vec![case.to_string(), what.to_string(), n0(v)]);
        }
    };
    for k in LoadKind::ALL {
        row(k.symbol(), "Down on the footing, from the top of the wall", inp.loads.total(LoadPlace::WallTop, k));
    }
    row("D", "Down, wall and footing self-weight", own);
    match &r.cant {
        None => {
            row("H", "Out against the floor or roof at the top", r.r_top);
            row("H", "Out against the slab at the base", r.r_bot);
            row("E", "Out against the floor or roof at the top", r.r_top_e);
            row("E", "Out against the slab at the base", r.r_bot_e);
        }
        Some(c) if c.slab => row("H", "Out against the slab at the base", c.r_slab),
        Some(c) => row("H", "Sliding on the soil under the footing", c.pah + c.pqh - c.pbh),
    }
    StepTable { steps: Vec::new(), title: "Loads to the soil, the floor and the slab, by case (unfactored)".into(), head: vec!["Case".into(), "Load".into(), "lb per ft".into()], rows }
}

/// Force and moment about the base of a pressure over 0 to `h`, by strips.
fn strips(h: f64, p: impl Fn(f64) -> f64) -> (f64, f64) {
    const N: usize = 4000;
    let dy = h / N as f64;
    (0..N).fold((0.0, 0.0), |(v, m), k| {
        let y = (k as f64 + 0.5) * dy;
        let f = p(y) * dy;
        (v + f, m + f * y)
    })
}

/// Nominal moment by a parabola-rectangle concrete stress curve (peak strain
/// 0.002), lb-in/ft, in place of the rectangular block the sheet uses.
fn mn_by_curve(t: f64, d: f64, fc: f64) -> f64 {
    const N: usize = 400;
    // Force and lever of the concrete for a neutral axis at c.
    let block = |c: f64| {
        (0..N).fold((0.0, 0.0), |(f, m), k| {
            let up = (k as f64 + 0.5) / N as f64; // from the neutral axis, over c
            let e = 0.003 * up / 0.002;
            let s = 0.85 * fc * if e >= 1.0 { 1.0 } else { e * (2.0 - e) };
            let df = s * 12.0 * c / N as f64;
            (f + df, m + df * (d - c * (1.0 - up)))
        })
    };
    let (mut lo, mut hi) = (0.0, d);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if block(mid).0 < t { lo = mid } else { hi = mid }
    }
    block((lo + hi) / 2.0).1
}

/// The numbers the checks rest on, found again another way.
pub fn second(inp: &Inputs, r: &Results) -> Vec<SecondLook> {
    let mut out = Vec::new();
    if r.steps.is_empty() {
        return out;
    }
    let mut look = |what: &str, by: &str, sheet: f64, again: f64, unit: &str, within: f64| {
        out.push(SecondLook { what: what.into(), by: by.into(), sheet, again, unit: unit.into(), within });
    };
    let (l, hs) = (inp.wall.height, inp.wall.backfill.clamp(0.0, inp.wall.height));
    if inp.kind == WallType::Propped {
        // A fixed base has no rotation, as the middle of a beam that is the
        // wall and its mirror image has none.
        let mut pieces = vec![Piece::tapered(0.0, hs, r.p_soil, 0.0), Piece::uniform(0.0, hs, r.p_sur)];
        let mut line = Line { supports: vec![0.0, l], start: 0.0, end: l };
        if r.fixed {
            pieces.extend([Piece::tapered(-hs, 0.0, 0.0, r.p_soil), Piece::uniform(-hs, 0.0, r.p_sur)]);
            line = Line { supports: vec![-l, 0.0, l], start: -l, end: l };
        }
        const FEM: &str = "direct stiffness, 160 elements";
        if let Some(s) = stiffness::solve(&line, &pieces, &[], 1.0e9, None) {
            let last = s.reactions.len() - 1;
            look("Reaction at the top", FEM, r.r_top, s.reactions[last], "lb/ft", 0.005);
            look("Reaction at the base", FEM, r.r_bot, if r.fixed { s.reactions[1] / 2.0 } else { s.reactions[0] }, "lb/ft", 0.005);
            look("Largest span moment", FEM, r.m_max, s.sagging, "lb-ft/ft", 0.01);
            if r.fixed {
                look("Fixing moment at the base", FEM, r.m_base, s.hogging, "lb-ft/ft", 0.01);
            }
        }
        let fs = crate::calc::footing_service(inp, r.m_base);
        if !fs.brg.off_footing() {
            let b = inp.footing.width;
            look("Bearing pressure adds up to the load", "pressure under the footing summed in strips", fs.brg.v, strips(b, |x| fs.brg.q(x)).0, "lb/ft", 0.001);
        }
        return out;
    }
    let e = Eval::new(inp);
    let (m, st) = (&e.model, &e.stem);
    let (v, mo) = strips(hs, |y| m.kh_g * (m.hs - y) + m.kh_q * m.q - m.fb * m.kh_b * (m.ho - y).max(0.0));
    let (vs, ms) = m.stem_vm(0.0);
    const S: &str = "earth pressure summed in 4,000 strips";
    look("Shear at the base of the stem (earth, service)", S, vs, v, "lb/ft", 0.001);
    look("Moment at the base of the stem (earth, service)", S, ms, mo, "lb-ft/ft", 0.001);
    let (_, turn) = strips(m.hh, |y| m.kh_g * (m.hh - y) + m.kh_q * m.q - m.fb * m.kh_b * (m.hb - y).max(0.0));
    look("Overturning moment about the toe", S, e.stab.m_o, turn, "lb-ft/ft", 0.001);
    let g = &e.stab.cases[e.stab.gov];
    if !g.brg.off_footing() {
        let (sum, about) = strips(m.b, |x| g.brg.q(x));
        look("Bearing pressure adds up to the load", "pressure under the footing summed in strips", g.v, sum, "lb/ft", 0.001);
        look("Resultant from the heel", "centroid of the pressure strips", g.xr, about / sum, "ft", 0.002);
    }
    let f = st.g();
    look("Nominal strength of the stem", "a parabolic concrete stress curve in place of the rectangular block", f.mn / 12000.0, mn_by_curve(f.ase * inp.wall.fy, st.d, inp.wall.fc) / 12000.0, KFT, 0.03);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::analyze;

    #[test]
    fn every_number_against_a_number_is_a_check_row() {
        for kind in [WallType::Propped, WallType::Cantilever] {
            let mut i = Inputs::default();
            i.set_kind(kind);
            let r = analyze(&i);
            let paired = r.steps.iter().filter(|s| s.check.as_ref().is_some_and(|c| c.of.is_some()));
            for s in paired {
                assert!(shape(s).is_some(), "{kind:?}: {} has no symbols", s.title);
            }
            for c in checks(&i, &r) {
                assert!((c.ratio.is_infinite() || (c.demand / c.capacity - c.ratio).abs() < 1e-9) && !c.code.is_empty(), "{c:?}");
            }
        }
    }

    #[test]
    fn the_second_looks_agree() {
        for (kind, base) in [(WallType::Propped, crate::BaseFixity::Pinned), (WallType::Propped, crate::BaseFixity::Fixed), (WallType::Cantilever, crate::BaseFixity::Pinned)] {
            let mut i = Inputs::default();
            i.set_kind(kind);
            i.wall.base = base;
            let s = second(&i, &analyze(&i));
            assert!(s.len() >= 4);
            for x in s {
                assert!(x.agrees(), "{kind:?} {base:?}: {x:?}");
            }
        }
    }
}
