//! What the three results print beyond the steps (ADR 0148): every
//! combination, every count of kings and trimmers tried, each check with its
//! demand and capacity, what the wall hands down, and the second look the
//! electronic audit compares.

use ses_calc::continuous::{Line, Piece};
use ses_calc::fbd::num;
use ses_calc::stiffness;
use ses_calc::work::{CheckRow, SecondLook, StepTable, WorkStep};
use ses_wood::stud::{CASES, MOST_STUDS, StudCheck, StudInput, check_opening, rows, section_and_factors, seismic_psf, top_loads};

pub const EVERY: &str = "Every load combination";

fn n0(x: f64) -> String {
    num(x.round())
}

fn pct(x: f64) -> String {
    if x.is_finite() { format!("{:.0}%", x * 100.0) } else { "—".into() }
}

fn table(title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows }
}

pub fn edition(i: &StudInput) -> String {
    ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone())
}

/// The step that opens the combinations, and its table.
pub fn every_combination(i: &StudInput, r: &StudCheck) -> (WorkStep, StepTable) {
    let by = |f: fn(&ses_wood::stud::StudCombo) -> f64| r.combos.iter().max_by(|a, b| f(a).total_cmp(&f(b)));
    let (worst, heavy) = (by(|c| c.ratio), by(|c| c.p_lb));
    let name = |c: Option<&ses_wood::stud::StudCombo>| c.map(|c| c.name.clone()).unwrap_or_default();
    let step = WorkStep {
        refs: vec![format!("{} 2.4.1", edition(i)), "NDS 2024 Table 2.3.2".into()],
        ..WorkStep::new(
            EVERY,
            "fc/Fc′ with no side load;  Eq. 3.9-3 with one;  CD of each combination's shortest load",
            &format!("{} combinations of {}, each worked in full in the table", r.combos.len(), edition(i)),
            &format!("stress: {} governs at {};  bearing: {} is the heaviest", name(worst), pct(worst.map_or(0.0, |c| c.ratio)), name(heavy)),
        )
    };
    let rows = r
        .combos
        .iter()
        .map(|c| {
            let side = |v: String| if c.m_in_lb > 0.0 { v } else { "—".to_string() };
            vec![c.name.clone(), format!("{:.2}", c.cd), n0(c.p_lb), side(format!("{:.1}", c.w_plf)), side(n0(c.m_in_lb)), n0(c.fc), format!("{:.3}", c.cp), n0(c.fc_adj), side(n0(c.fb)), side(n0(c.fb_adj)), pct(c.ratio)]
        })
        .collect();
    let head = ["Combination", "CD", "P, lb", "w, plf", "M, in·lb", "fc, psi", "CP", "Fc′, psi", "fb, psi", "Fb′, psi", "Ratio"];
    (step, table("Every ASD combination on one stud", &head, rows))
}

/// Every count up to the one on the sheet and the first that passes, so it
/// shows why fewer do not do.
pub fn counts(i: &StudInput, r: &StudCheck) -> Vec<(String, StepTable)> {
    let (Ok((sec, f)), Ok(rows)) = (section_and_factors(i), rows(i)) else { return Vec::new() };
    let top = top_loads(i);
    let mut out = Vec::new();
    for (o, c) in i.openings.iter().zip(&r.openings) {
        let at = |kings: usize, trimmers: usize| {
            let o = ses_wood::stud::Opening { kings: kings as f64, trimmers: trimmers as f64, ..o.clone() };
            check_opening(i, &sec, &f, &rows, &top, &o, &c.label).ok()
        };
        // The counts tried, to the first that passes from `own` up.
        let tried = |own: usize, ratio: &dyn Fn(usize) -> f64| (own..MOST_STUDS).find(|n| ratio(*n) <= 1.0).unwrap_or(MOST_STUDS);
        let most = tried(c.kings, &|n| at(n, c.trimmers).map_or(0.0, |k| k.king_ratio));
        let kings = (1..=most)
            .filter_map(|n| at(n, c.trimmers))
            .map(|k| {
                vec![k.kings.to_string(), format!("{:.2}", k.king_wind_ft), format!("{:.2}", k.king_cr), pct(k.king.ratio), format!("{:.3} of {:.3}", k.king_defl_in, k.king_defl_limit_in), pct(k.king_defl_in / k.king_defl_limit_in), pct(k.king_ratio)]
            })
            .collect();
        out.push((format!("King studs, {}", c.label), table("Kings each side, by count", &["Kings", "B, ft", "Cr", "Bending", "Bow, in", "Deflection", "Worst"], kings)));
        let perp = f.fc_perp_adj();
        let most = tried(c.trimmers, &|n| at(c.kings, n).map_or(0.0, |t| t.trimmer_ratio));
        let trimmers = (1..=most)
            .filter_map(|n| at(c.kings, n))
            .map(|t| vec![t.trimmers.to_string(), n0(t.trimmer.p_lb), pct(t.trimmer.ratio), pct(t.trimmer_bearing / perp), pct(t.trimmer_ratio)])
            .collect();
        out.push((format!("Trimmer studs, {}", c.label), table("Trimmers each side, by count", &["Trimmers", "P on one, lb", "Compression", "Plate bearing", "Worst"], trimmers)));
    }
    out
}

fn row(label: String, demand: (&str, f64), capacity: (&str, f64), unit: &str, ratio: f64, at: &str, code: &str) -> CheckRow {
    CheckRow {
        label,
        demand_sym: demand.0.into(),
        demand: demand.1,
        capacity_sym: capacity.0.into(),
        capacity: capacity.1,
        unit: unit.into(),
        ratio,
        at: at.into(),
        code: code.into(),
    }
}

/// The king or trimmer check that governs, with its own demand and capacity.
fn pack(label: String, governs: &str, ratio: f64, slender: f64, stress: (&str, f64, f64), bearing: (f64, f64), bow: (f64, f64), combo: &str) -> CheckRow {
    match governs {
        "deflection" => row(label, ("Δ", bow.0), ("limit", bow.1), "in", ratio, "wind", "IBC 2024 Table 1604.3"),
        "bearing on the plate" => row(label, ("fc⊥", bearing.0), ("Fc⊥′", bearing.1), "psi", ratio, "heaviest load", "NDS 2024 3.10.2"),
        "slenderness" => row(label, ("ℓe/d", slender), ("limit", 50.0), "", ratio, "", "NDS 2024 3.7.1.4"),
        "compression" => row(label, ("fc", stress.1), ("Fc′", stress.2), "psi", ratio, combo, "NDS 2024 3.6"),
        "shear" => row(label, ("fv/Fv′", ratio), ("limit", 1.0), "", ratio, "", "NDS 2024 3.4.2"),
        _ => row(label, (stress.0, ratio), ("limit", 1.0), "", ratio, combo, "NDS 2024 Eq. 3.9-3"),
    }
}

/// Each check with its demand, capacity, combination and clause.
pub fn checks(i: &StudInput, r: &StudCheck) -> Vec<CheckRow> {
    let mut out: Vec<CheckRow> = r
        .items
        .iter()
        .filter(|x| x.ratio > 0.0 && !x.name.ends_with("studs"))
        .map(|x| {
            let (d, c, code) = match x.name.as_str() {
                "Compression" => ("fc", "Fc′", "NDS 2024 3.6"),
                "Compression and bending" => ("Eq. 3.9-3", "limit", "NDS 2024 Eq. 3.9-3"),
                "Shear" => ("fv", "Fv′", "NDS 2024 3.4.2"),
                "Bearing on the plate" => ("fc⊥", "Fc⊥′", "NDS 2024 3.10.2"),
                "Wind deflection" => ("Δ", "limit", "IBC 2024 Table 1604.3"),
                _ => ("ℓe/d", "limit", "NDS 2024 3.7.1.4"),
            };
            row(x.name.clone(), (d, x.demand), (c, x.capacity), &x.unit, x.ratio, &x.combo, code)
        })
        .collect();
    let perp = r.factors.fc_perp_adj();
    for o in &r.openings {
        let bow = (o.king_defl_in, o.king_defl_limit_in);
        out.push(pack(format!("({}) kings, {}", o.kings, o.label), &o.king_governs, o.king_ratio, r.stance.slender(), ("Eq. 3.9-3", o.king.fc, o.king.fc_adj), (o.king_bearing, perp), bow, &o.king.name));
        out.push(pack(format!("({}) trimmers, {}", o.trimmers, o.label), &o.trimmer_governs, o.trimmer_ratio, o.trimmer_slender, ("fc/Fc′", o.trimmer.fc, o.trimmer.fc_adj), (o.trimmer_bearing, perp), bow, &o.trimmer.name));
    }
    for c in out.iter_mut().filter(|c| c.code.starts_with("IBC")) {
        c.at = format!("h/{}, wind", num(i.defl_limit));
    }
    out
}

/// What the wall hands to the floor or footing below, unfactored.
pub fn passes_on(i: &StudInput, r: &StudCheck) -> StepTable {
    let blank = || "—".to_string();
    let half = i.height_ft / 2.0;
    let mut wall = vec!["Along the bottom plate, plf".to_string()];
    wall.extend((0..4).map(|k| n0(r.top_plf[k] + if k == 0 { i.wall_psf * i.height_ft } else { 0.0 })));
    wall.extend([blank(), blank()]);
    let mut face = vec!["Across the wall at each plate, plf".to_string()];
    face.extend((0..4).map(|_| blank()));
    face.extend([n0(i.stud_wind() * half), n0(r.seismic_psf * half)]);
    let mut rows = vec![wall, face];
    for o in &r.openings {
        let mut down = vec![format!("Trimmers, each side of {}, lb", o.label)];
        down.extend(o.reaction.iter().map(|x| n0(*x)));
        down.extend([blank(), blank()]);
        let mut across = vec![format!("Kings, each side of {}, across at each plate, lb", o.label)];
        across.extend((0..4).map(|_| blank()));
        across.extend([o.wind_psf, seismic_psf(i)].map(|p| n0(p * o.king_wind_ft * half)));
        rows.extend([down, across]);
    }
    let mut head = vec!["Load"];
    head.extend(CASES);
    head.extend(["W", "E"]);
    table("Loads to what is below, by case (unfactored)", &head, rows)
}

/// The codes this run is worked to.
pub fn basis(i: &StudInput) -> Vec<String> {
    let ibc = match i.asce7.as_str() {
        "asce-7-22" => "IBC 2024",
        "asce-7-16" => "IBC 2021",
        _ => "",
    };
    [ibc.to_string(), format!("{} 2.4.1 (ASD combinations)", edition(i)), "NDS 2024 (ASD)".into()].into_iter().filter(|s| !s.is_empty()).collect()
}

/// CP as the root of the column curve c·x² − (1 + α)·x + α = 0, by halving.
fn cp_by_halving(alpha: f64, c: f64) -> f64 {
    let f = |x: f64| c * x * x - (1.0 + alpha) * x + alpha;
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if f(mid) > 0.0 { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

/// The numbers the checks rest on, found again another way.
pub fn second(i: &StudInput, r: &StudCheck) -> Vec<SecondLook> {
    const FEM: &str = "direct stiffness, 160 elements";
    let mut out = Vec::new();
    let mut look = |what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64| out.push(SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within });
    let ei = r.factors.e_adj() * r.section.i;
    let line = Line::simple(i.height_ft);
    let span = |w: f64| stiffness::solve(&line, &[Piece::uniform(0.0, i.height_ft, w)], &[], ei, None);

    // The weight of 100 ft of wall, against its studs' loads.
    let studs = 1200.0 / i.spacing_in;
    let areas: f64 = i.areas.iter().chain(&i.lines).flat_map(|t| t.cases.iter().map(move |c| if c.unit == "psf" { c.value * t.width_ft * 100.0 } else { c.value * 100.0 })).sum();
    look("Load on 100 ft of wall, all cases".into(), "each load times its area", r.loads.axial.iter().sum::<f64>() * studs, areas + i.wall_psf * i.height_ft * 100.0, "lb", 1e-6);

    let worst = |bent: bool| r.combos.iter().filter(|c| (c.m_in_lb > 0.0) == bent).max_by(|a, b| a.ratio.total_cmp(&b.ratio));
    for c in [worst(false), worst(true)].into_iter().flatten() {
        if r.factors.cp.is_none() {
            look(format!("CP, {}", c.name), "the root of the column curve, by halving", c.cp, cp_by_halving(r.stance.fce / c.fc_star, r.factors.c), "", 1e-6);
        }
    }
    if let Some(c) = worst(true)
        && let Some(s) = span(c.w_plf)
    {
        look(format!("Moment in one stud, {}", c.name), FEM, c.m_in_lb, s.sagging * 12.0, "in·lb", 0.005);
    }
    if let Some(d) = r.items.iter().find(|x| x.name == "Wind deflection" && x.demand > 0.0)
        && let Some(s) = span(r.factors.defl_share * r.loads.wind_plf)
    {
        look("Wind deflection of one stud".into(), FEM, d.demand, s.down, "in", 0.01);
    }
    for (o, typed) in r.openings.iter().zip(&i.openings) {
        // The header as a beam under the wall over it, each case.
        let over = i.wall_psf * (i.height_ft - o.head_ft);
        let w = r.top_plf.iter().sum::<f64>() + over;
        if let Some(s) = stiffness::solve(&Line::simple(o.header_ft), &[Piece::uniform(0.0, o.header_ft, w)], &[], ei, None) {
            let typed = typed.dead_lb + typed.live_lb + typed.snow_lb + typed.roof_live_lb;
            look(format!("Header reaction, {}, all cases", o.label), FEM, o.reaction.iter().sum(), s.reactions[0] + typed, "lb", 0.002);
        }
        if o.king.m_in_lb > 0.0
            && let Some(s) = span(o.king.w_plf)
        {
            look(format!("Moment in one king, {}", o.label), FEM, o.king.m_in_lb, s.sagging * 12.0, "in·lb", 0.005);
        }
        if o.king_defl_in > 0.0
            && let Some(s) = span(r.factors.defl_share * o.king_loads.wind_plf)
        {
            look(format!("Bow of one king, {}", o.label), FEM, o.king_defl_in, s.down, "in", 0.01);
        }
    }
    out
}
