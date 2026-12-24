//! The insides of the roof sheet's sealed steps, opened (ADR 0148): every
//! load on the member with its resultant, every combination, every tie. And
//! the second look the electronic audit compares: the member solved again
//! by the direct stiffness method, under every combination.

use ses_calc::continuous::{Line, Piece};
use ses_calc::fbd::num;
use ses_calc::stiffness::{Solved, solve};
use ses_calc::work::{CheckRow, SecondLook, StepTable};
use ses_wood::roof::{CORNER, RoofInput, RoofKind, RoofResult, Strip, factored, tie_list};

use super::describe::{worst_down, worst_up};

const CASES: [&str; 5] = ["D", "L", "S", "Lr", "W"];

fn table(title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows }
}

fn pct(x: f64) -> String {
    if x < 1e6 { format!("{:.0}%", x * 100.0) } else { "—".into() }
}

/// Each table with what its step's title starts with.
pub fn tables(i: &RoofInput, r: &RoofResult) -> Vec<(&'static str, StepTable)> {
    let ends = i.kind.ends();
    let mut out = Vec::new();

    // Every load, with its resultant and what it sends to each bearing.
    let mut rows = Vec::new();
    for s in &r.sets {
        let case = match s.case.as_str() {
            "D0" => "D for uplift",
            c => c,
        };
        for t in &s.strips {
            let force = (t.w0 + t.w1) / 2.0 * (t.to - t.from);
            let third = if (t.w0 + t.w1).abs() > 0.0 { (t.w0 + 2.0 * t.w1) / (3.0 * (t.w0 + t.w1)) } else { 0.5 };
            let x = t.from + (t.to - t.from) * third;
            let high = force * x / i.span_ft;
            let w = if (t.w0 - t.w1).abs() < 1e-9 { num(t.w0) } else { format!("{} to {}", num(t.w0), num(t.w1)) };
            rows.push(vec![
                if s.name.is_empty() { case.to_string() } else { format!("{case}, {}", s.name) },
                t.what.clone(),
                w,
                format!("{} to {}", num(t.from), num(t.to)),
                num(force),
                num(x),
                num(force - high),
                num(high),
            ]);
        }
    }
    let (low, high) = (format!("To the {}, lb", ends[0]), format!("To the {}, lb", ends[1]));
    out.push(("Reactions by load case", table("Every load on the member, unfactored", &["Case", "Load", "w, plf", "From x to x, ft", "W, lb", "Acts at x, ft", &low, &high], rows)));

    // Every combination.
    let rows = r
        .combos
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let mark = match (r.down.contains(&k), r.up.contains(&k)) {
                (true, true) => " (governs down and up)",
                (true, _) => " (governs down)",
                (_, true) => " (governs up)",
                _ => "",
            };
            let factors = (0..5).filter(|j| c.sets[*j].is_some()).map(|j| format!("{} {}", num(c.k[j]), CASES[j])).collect::<Vec<_>>().join(" + ");
            vec![format!("{}{mark}", c.name), factors, num(c.cd), num(c.low), num(c.high)]
        })
        .collect();
    let (low, high) = (format!("R at the {}, lb", ends[0]), format!("R at the {}, lb", ends[1]));
    out.push(("Largest downward reaction", table("Every ASD combination with every arrangement of snow and wind", &["Combination", "Factors", "CD", &low, &high], rows)));

    // The ties that were tried.
    let up = r.uplift[worst_up(i, r)];
    let rows = tie_list(i)
        .into_iter()
        .map(|t| {
            let h = t.held(ses_wood::roof::dense_tie(i));
            let part = |load: f64, one: f64| if load <= 0.0 { 0.0 } else if one > 0.0 { load / (one * r.tie.each) } else { f64::MAX };
            let u = part(up, h.up) + part(i.lateral_along_lb, h.f1) + part(i.lateral_across_lb, h.f2);
            let mark = if t.model == r.tie.model { " (on the sheet)" } else { "" };
            vec![format!("{}{mark}", t.model), num(h.up), num(h.f1), num(h.f2), t.member_fasteners.clone(), t.wall_fasteners.clone(), pct(u)]
        })
        .collect();
    out.push(("Uplift tie", table("The maker's ties, one of each, at the 160 column", &["Tie", "Uplift, lb", "F1, lb", "F2, lb", "To the member", "To the wall", "Used"], rows)));
    out
}

/// The catalog page the ties are on.
pub fn tie_page(i: &RoofInput) -> &'static str {
    if i.kind == RoofKind::Girder && i.plies > 1.0 { "Simpson C-C-2026 p. 307" } else { "Simpson C-C-2026 p. 300" }
}

/// Each check with its demand, capacity, combination and clause.
pub fn checks(i: &RoofInput, r: &RoofResult) -> Vec<CheckRow> {
    r.items
        .iter()
        .map(|x| {
            let (d, c, code) = match x.name.as_str() {
                "Bearing on the plate" => ("fc⊥", "Fc⊥", "NDS 2024 3.10.2".to_string()),
                "Uplift tie" if x.unit.is_empty() => ("Σ F/F′", "1", "Simpson C-C-2026 p. 289".into()),
                "Uplift tie" => ("U", "n T", tie_page(i).into()),
                "Rafter bending" => ("fb", "Fb′", "NDS 2024 3.3".into()),
                "Rafter tail" => ("fb", "Fb′", "NDS 2024 3.3".into()),
                "Rafter bending in uplift" => ("fb", "Fb′", "NDS 2024 3.3.3".into()),
                "Slenderness in uplift" => ("RB", "50", "NDS 2024 3.3.3".into()),
                "Shear at the birdsmouth" => ("V", "Vr′", "NDS 2024 3.4.3.2".into()),
                "Shear at the top" => ("V", "Vr′", "NDS 2024 3.4.2".into()),
                "Birdsmouth depth" => ("cut", "d/4", "NDS 2024 4.4.3".into()),
                "Rafter live deflection" => ("ΔL", "limit", format!("L/{}, IBC 2024 Table 1604.3", num(i.live_limit))),
                "Rafter total deflection" => ("ΔT", "limit", format!("L/{}, IBC 2024 Table 1604.3", num(i.total_limit))),
                "Hanger, down" => ("R", "Hdn", "Simpson C-C-2026 p. 126".into()),
                "Hanger, uplift" => ("U", "Hup", "Simpson C-C-2026 p. 126".into()),
                "Ledger nails, down" => ("P", "n Z CD", "NDS 2024 12.3".into()),
                "Ledger nails, uplift" => ("Pu", "n Z CD", "NDS 2024 12.3".into()),
                "Ledger depth" => ("need", "d", "Detail".into()),
                _ => ("ratio", "1", "NDS 2024 3.3".into()),
            };
            CheckRow { label: x.name.clone(), demand_sym: d.into(), demand: x.demand, capacity_sym: c.into(), capacity: x.capacity, unit: x.unit.clone(), ratio: x.ratio, at: x.combo.clone(), code }
        })
        .collect()
}

/// What the member hands to what holds it: by case, unfactored, with the
/// largest and the least of any ASD combination.
pub fn passes_on(i: &RoofInput, r: &RoofResult) -> StepTable {
    let ends = i.kind.ends();
    let along = i.kind != RoofKind::Girder;
    let mut head = vec!["Case".to_string()];
    for e in ends {
        head.push(format!("{e}, lb"));
        if along {
            head.push(format!("{e}, plf"));
        }
    }
    let row = |name: &str, v: [f64; 2]| -> Vec<String> {
        let mut row = vec![name.to_string()];
        for x in v {
            row.push(num(x));
            if along {
                row.push(num(x * 12.0 / i.spacing_in));
            }
        }
        row
    };
    let most = |case: &str| [0, 1].map(|e| r.largest(case, e).map_or(0.0, |s| [s.low, s.high][e]));
    let mut rows: Vec<Vec<String>> = CASES[..4].iter().map(|c| (c, most(c))).filter(|(_, v)| v.iter().any(|x| x.abs() > 0.5)).map(|(c, v)| row(c, v)).collect();
    for (name, set) in [("W up (strength)", "up"), ("W up at a corner (strength)", CORNER)] {
        if let Some(w) = r.sets.iter().find(|s| s.case == "W" && s.name == set) {
            rows.push(row(name, [w.low, w.high]));
        }
    }
    rows.push(row("Largest ASD", [r.combos[r.down[0]].low, r.combos[r.down[1]].high]));
    rows.push(row("Least ASD", [r.combos[r.up[0]].low, r.combos[r.up[1]].high]));
    StepTable { steps: Vec::new(), title: "Loads to the supports below, by case (unfactored)".into(), head, rows }
}

/// The codes this run is worked to.
pub fn basis(i: &RoofInput) -> Vec<String> {
    let edition = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let ibc = match i.asce7.as_str() {
        "asce-7-22" => "IBC 2024",
        "asce-7-16" => "IBC 2021",
        _ => "",
    };
    [ibc.to_string(), format!("{edition} 2.4.1 (ASD combinations)"), "NDS 2024 (ASD)".into(), "Simpson C-C-2026".into()].into_iter().filter(|s| !s.is_empty()).collect()
}

/// The member on its plan length by direct stiffness.
fn again(i: &RoofInput, strips: &[Strip], ei: f64) -> Option<Solved> {
    let (a, b) = strips.iter().fold((0.0f64, i.span_ft), |(a, b), s| (a.min(s.from), b.max(s.to)));
    let line = Line { supports: vec![0.0, i.span_ft], start: a, end: b };
    let pieces: Vec<Piece> = strips.iter().map(|s| Piece::tapered(s.from, s.to, s.w0, s.w1)).collect();
    solve(&line, &pieces, &[], ei, None)
}

/// The numbers the checks rest on, found again another way.
pub fn second(i: &RoofInput, r: &RoofResult) -> Vec<SecondLook> {
    const FEM: &str = "direct stiffness, every combination";
    let mut out = Vec::new();
    let look = |what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64| SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within };
    let ends = i.kind.ends();
    let all: Vec<Vec<f64>> = r.combos.iter().filter_map(|c| again(i, &factored(c, &r.sets), 1e9)).map(|s| s.reactions).collect();
    if all.len() == r.combos.len() && !all.is_empty() {
        let (ed, eu) = (worst_down(i, r), worst_up(i, r));
        let c = &r.combos[r.down[ed]];
        out.push(look(format!("Largest reaction, {}", ends[ed]), FEM, [c.low, c.high][ed], all.iter().map(|x| x[ed]).fold(f64::MIN, f64::max), "lb", 0.002));
        let c = &r.combos[r.up[eu]];
        out.push(look(format!("Least reaction, {}", ends[eu]), FEM, [c.low, c.high][eu], all.iter().map(|x| x[eu]).fold(f64::MAX, f64::min), "lb", 0.005));
    }
    let c = &r.combos[r.down[worst_down(i, r)]];
    let total: f64 = factored(c, &r.sets).iter().map(|s| (s.w0 + s.w1) / 2.0 * (s.to - s.from)).sum();
    out.push(look(format!("Sum of the reactions, {}", c.name), "every factored load added up", c.low + c.high, total, "lb", 1e-6));

    if let Some(k) = &r.rafter {
        let ei = k.e * k.i;
        // A rafter bends like its plan projection; its sag, square to the
        // slope, is the plan beam's over cos²θ.
        if let Some(c) = r.combos.iter().find(|c| c.name == k.m_combo && c.sets[4].is_none())
            && let Some(s) = again(i, &factored(c, &r.sets), ei)
        {
            out.push(look(format!("Rafter moment, {}", c.name), "direct stiffness", k.m, s.sagging, "ft·lb", 0.005));
        }
        let worst = r.combos.iter().filter(|c| c.k[4] == 0.0).filter_map(|c| again(i, &factored(c, &r.sets), ei)).map(|s| s.down / (r.cos * r.cos)).fold(0.0, f64::max);
        // An overhang's tip is not in the sheet's number; the span governs
        // on every roof with a usual tail.
        out.push(look("Rafter total deflection".into(), FEM, k.total_in, worst, "in", 0.01));
    }
    if let Some(k) = &r.ridge {
        let line = Line { supports: vec![0.0, k.span_ft], start: 0.0, end: k.span_ft };
        if let Some(s) = solve(&line, &[Piece::uniform(0.0, k.span_ft, k.w_total)], &[], 1e9, None) {
            out.push(look(format!("Ridge beam moment, {}", k.combo), "direct stiffness", k.m, s.sagging, "ft·lb", 0.005));
        }
    }
    if let Some(k) = &r.ledger {
        let y = &k.modes;
        let least = y.modes.iter().map(|m| m.1).fold(f64::MAX, f64::min);
        out.push(look("Nail value".into(), "least of the six yield modes", y.z, least, "lb", 1e-6));
    }
    out
}
