//! The insides of the sheet's steps, opened (ADR 0148): every load with its
//! area and pressure, every combination, every factor on every value, every
//! pull. And the second look the electronic audit compares: the buckling
//! load from the column's own bent shape, CP from the equation NDS 3.7-1
//! solves, and the moment growth from the exact curve of a bent column.

use ses_calc::loads::in_unit;
use ses_calc::work::{CheckRow, SecondLook, StepTable, WorkStep};
use ses_wood::column::{Base, ColumnCombo, ColumnKind, WoodColumnInput, WoodColumnResult, combos_of, ft_adj, worst_axial, worst_bending, worst_pull};

use crate::wood_beam::{basis_of, n0};

const CASES: [&str; 6] = ["D", "L", "S", "Lr", "W", "E"];
const IDS: [&str; 6] = ["dead", "live", "snow", "roof_live", "wind", "seismic"];

pub const COMBOS: &str = "Every load combination";

fn trim(s: String) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn d3(x: f64) -> String {
    trim(format!("{x:.3}"))
}

fn pct(x: f64) -> String {
    if x.is_finite() { format!("{:.0}%", x * 100.0) } else { "—".into() }
}

fn table(title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows }
}

/// The factors of a combination on D, L, S, Lr, W, E.
fn factors_of(i: &WoodColumnInput, name: &str) -> [f64; 6] {
    ses_wood::combos::asd(&i.asce7, true).unwrap_or_default().into_iter().find(|c| c.name == name).map_or([0.0; 6], |c| c.k)
}

/// One case of one entered load.
struct Entry {
    label: String,
    how: String,
    case: usize,
    lb: f64,
}

/// Every load on the post as entered, a row a case.
fn entries(i: &WoodColumnInput, r: &WoodColumnResult) -> Vec<Entry> {
    let mut out = Vec::new();
    for l in &i.loads.loads {
        let case = [
            ses_check::LoadCase::Dead,
            ses_check::LoadCase::Live,
            ses_check::LoadCase::Snow,
            ses_check::LoadCase::RoofLive,
            ses_check::LoadCase::Wind,
            ses_check::LoadCase::Seismic,
        ]
        .iter()
        .position(|c| *c == l.case);
        if let Some(case) = case {
            out.push(Entry { label: "From the member above".into(), how: "reaction".into(), case, lb: l.axial });
        }
    }
    for t in i.areas.iter().chain(&i.axial) {
        let len = t.height_ft.unwrap_or(0.0);
        for (case, id) in IDS.iter().enumerate() {
            let Some(c) = t.amount(id) else { continue };
            let how = match c.unit.as_str() {
                "psf" => format!("{} psf × {} ft × {} ft", d3(c.value), d3(t.width_ft), d3(len)),
                "lb" => "typed in".to_string(),
                u => format!("{} {u}", d3(c.value)),
            };
            out.push(Entry { label: t.label.clone(), how, case, lb: in_unit(c.value, &c.unit, "lb", t.width_ft, len) });
        }
    }
    if i.self_weight {
        out.push(Entry { label: "Own weight".into(), how: format!("{} plf × {} ft", d3(r.section.weight_plf), d3(i.height_ft)), case: 0, lb: r.section.weight_plf * i.height_ft });
    }
    out
}

/// The step that names every combination: it goes after the loads.
pub fn combos_step(i: &WoodColumnInput, r: &WoodColumnResult) -> WorkStep {
    let edition = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let worst = |c: Option<&ColumnCombo>, ratio: fn(&ColumnCombo) -> f64| c.map_or("none".to_string(), |c| format!("{} governs at {}", c.name, pct(ratio(c))));
    let bends = worst_bending(&r.combos);
    WorkStep {
        refs: vec![format!("{edition} 2.4.1"), "NDS 2024 Table 2.3.2".into()],
        note: "The heaviest load is not always the worst one: a lighter load that lasts longer has a lower CD.".into(),
        ..WorkStep::new(
            COMBOS,
            "P = Σ k·P_case;  fc = P/A;  Fc′ = Fc*·CP, with the CD of each combination's shortest load",
            &format!("{} combinations of {edition}, each worked in full in the table", r.combos.len()),
            &format!(
                "compression: {}{}",
                worst(worst_axial(&r.combos), ColumnCombo::axial_ratio),
                if bends.is_some() { format!(";  with bending: {}", worst(bends, |c| c.ratio)) } else { String::new() }
            ),
        )
    }
}

/// The tables, each with what its step's title starts with.
pub fn tables(i: &WoodColumnInput, r: &WoodColumnResult) -> Vec<(&'static str, StepTable)> {
    let mut out = Vec::new();
    let (f, area) = (&r.factors, r.section.area);

    let list = entries(i, r);
    let mut rows: Vec<Vec<String>> = list.iter().map(|e| vec![e.label.clone(), CASES[e.case].into(), e.how.clone(), n0(e.lb)]).collect();
    for (k, case) in CASES.iter().enumerate() {
        if r.by_case[k] != 0.0 {
            rows.push(vec!["Sum".into(), case.to_string(), String::new(), n0(r.by_case[k])]);
        }
    }
    out.push(("Axial load by case", table("Every load on the post, unfactored", &["Load", "Case", "From", "P, lb"], rows)));

    let bends = r.combos.iter().any(ColumnCombo::bends);
    let mut head = vec!["Combination", "CD", "P, lb", "Fc*, psi", "CP", "Axis", "fc, psi", "Fc′, psi", "fc/Fc′"];
    if bends {
        head.extend(["M1, in·lb", "M2, in·lb", "Interaction"]);
    }
    let rows = r
        .combos
        .iter()
        .map(|c| {
            let mut row = vec![
                c.name.clone(),
                d3(c.cd),
                n0(c.p),
                n0(c.fc_star),
                format!("{:.3}", c.cp),
                c.axis.clone(),
                n0(c.fc),
                n0(c.fc_adj),
                pct(c.axial_ratio()),
            ];
            if bends {
                row.extend([n0(c.m), n0(c.m_weak), if c.bends() { pct(c.ratio) } else { "—".into() }]);
            }
            row
        })
        .collect();
    out.push((COMBOS, table("Every ASD combination", &head, rows)));

    if let Some(c) = worst_axial(&r.combos) {
        let o = |x: Option<f64>| x.map_or("—".to_string(), d3);
        let no = || "—".to_string();
        let mut rows = vec![vec!["Fc, compression".into(), n0(f.fc), d3(c.cd), d3(f.cm_fc), d3(f.ct), d3(f.cf_fc), d3(f.ci_fc), format!("CP {:.3}", c.cp), o(f.other_fc), n0(c.fc_adj)]];
        if let Some(c) = worst_bending(&r.combos) {
            rows.push(vec!["Fb, bending".into(), n0(f.fb), d3(c.cd), d3(f.cm_fb), d3(f.ct), d3(f.cf_fb), d3(f.ci_fc), format!("CL {}", d3(f.cl.unwrap_or(1.0))), o(f.other_fb), n0(c.fb_adj)]);
        }
        rows.push(vec!["Emin, stability".into(), n0(f.e_min), no(), d3(f.cm_e), d3(f.ct_for_e()), no(), d3(f.ci_e), no(), no(), n0(f.e_min_adj)]);
        out.push(("Column stability factor", table(&format!("Every reference value and the factors on it, {}", c.name), &["Value, psi", "Reference", "CD", "CM", "Ct", "CF", "Ci", "Stability", "Other", "Adjusted"], rows)));
    }

    if let Ok(run) = combos_of(i, &r.section, f, &r.by_case)
        && !run.pulls.is_empty()
    {
        let ft = ft_adj(i).unwrap_or(f64::INFINITY);
        let rows = run
            .pulls
            .iter()
            .map(|p| {
                let k = p.name.split(" (").next().map_or([0.0; 6], |n| factors_of(i, n));
                vec![p.name.split(" (").next().unwrap_or_default().to_string(), n0(k[4] * r.by_case[4].abs() + k[5] * r.by_case[5].abs()), n0(k[0] * r.by_case[0]), n0(p.t), n0(p.t / area), n0(p.fb), pct(p.ratio(area, ft))]
            })
            .collect();
        out.push(("Uplift,", table("Every combination that lifts the post", &["Combination", "Up, lb", "Dead held down, lb", "Net T, lb", "ft, psi", "fb, psi", "Ratio"], rows)));
    }
    out
}

/// Each check with its demand, capacity, combination and clause.
pub fn checks(i: &WoodColumnInput, r: &WoodColumnResult) -> Vec<CheckRow> {
    r.items
        .iter()
        .filter(|x| !matches!(x.combo.as_str(), "none" | "no moment"))
        .map(|x| {
            let plain = |d: &str, c: &str, code: &str| (d.to_string(), c.to_string(), code.to_string());
            let (d, c, code) = match x.name.as_str() {
                "Slenderness ℓe/d" => plain("ℓe/d", "limit", "NDS 2024 3.7.1.4"),
                "Compression" => plain("fc", "Fc′", "NDS 2024 3.6, 3.7"),
                "Compression and bending" => plain("sum", "limit", if i.ecc_in > 0.0 || i.ecc_weak_in > 0.0 { "NDS 2024 15.4.1" } else { "NDS 2024 3.9.2" }),
                "Bearing" if i.base == Base::Concrete => plain("fc", "Fc*", "NDS 2024 3.10.1"),
                "Bearing" => plain("fc⊥", "Fc⊥′", "NDS 2024 3.10.2"),
                "Post base" => plain("P", "allowed", "ICC-ES ESR-1622"),
                _ => plain("ft", "Ft′", "NDS 2024 3.8"),
            };
            let mut row = CheckRow { label: x.name.clone(), demand_sym: d, demand: x.demand, capacity_sym: c, capacity: x.capacity, unit: x.unit.clone(), ratio: x.ratio, at: x.combo.replace(" (wind/seismic acting up)", ""), code };
            // Pulled and bent at once: the check is the sum of the two.
            if x.name == "Uplift tension" && x.capacity > 0.0 && (x.demand / x.capacity - x.ratio).abs() > 1e-9 {
                row = CheckRow { label: "Uplift tension and bending".into(), demand_sym: "sum".into(), demand: x.ratio, capacity_sym: "limit".into(), capacity: 1.0, unit: String::new(), code: "NDS 2024 3.9.1".into(), ..row };
            }
            row
        })
        .collect()
}

/// What the post hands to the footing: by case, unfactored, and the worst
/// each way of any ASD combination.
pub fn passes_on(r: &WoodColumnResult) -> StepTable {
    let mut rows: Vec<Vec<String>> = CASES.iter().zip(&r.by_case).filter(|(_, v)| v.abs() > 0.5).map(|(c, v)| vec![c.to_string(), n0(*v)]).collect();
    if let Some(c) = r.combos.iter().max_by(|a, b| a.p.total_cmp(&b.p)) {
        rows.push(vec!["Largest down, ASD".into(), format!("{} ({})", n0(c.p), c.name)]);
    }
    if r.uplift_lb > 0.0 {
        rows.push(vec!["Largest net uplift, ASD".into(), n0(-r.uplift_lb)]);
    }
    table("Load to the footing, by case (unfactored, own weight in)", &["Case", "P, lb"], rows)
}

pub fn basis(i: &WoodColumnInput) -> Vec<String> {
    basis_of(&i.asce7)
}

/// The least stress that holds a pinned column bent, from its bent shape
/// alone: E·I·y″ = −P·y at `N` points, solved by repeating y ← A⁻¹y until
/// the shape stops changing. Nothing here knows π or 0.822.
fn buckling_stress(e: f64, slender: f64) -> f64 {
    const N: usize = 200;
    let h = slender / N as f64; // of a column 1 deep
    let m = N - 1;
    let mut y: Vec<f64> = (1..N).map(|k| (k.min(N - k)) as f64).collect();
    let mut p = 0.0;
    for _ in 0..40 {
        // −y″ = v, by elimination on the 2, −1 band.
        let (mut c, mut d) = (vec![0.0; m], vec![0.0; m]);
        for k in 0..m {
            let (cp, dp) = if k == 0 { (0.0, 0.0) } else { (c[k - 1], d[k - 1]) };
            let w = 2.0 + cp;
            c[k] = -1.0 / w;
            d[k] = (y[k] * h * h + dp) / w;
        }
        for k in (0..m - 1).rev() {
            d[k] -= c[k] * d[k + 1];
        }
        let top = d.iter().fold(0.0_f64, |a, b| a.max(*b));
        p = y.iter().fold(0.0_f64, |a, b| a.max(*b)) / top;
        y = d.iter().map(|v| v / top).collect();
    }
    p * e / 12.0 // I/A of a rectangle 1 deep
}

/// CP as the lower root of c·x² − (1 + FcE/Fc*)·x + FcE/Fc* = 0, the curve
/// between crushing and buckling, found by halving.
fn cp_root(r: f64, c: f64) -> f64 {
    let g = |x: f64| c * x * x - (1.0 + r) * x + r;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if g(mid) > 0.0 { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

/// The numbers the checks rest on, found again another way.
pub fn second(i: &WoodColumnInput, r: &WoodColumnResult) -> Vec<SecondLook> {
    let mut out = Vec::new();
    let f = &r.factors;
    let look = |what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64| SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within };
    let Some(c) = worst_axial(&r.combos) else { return out };
    let k = factors_of(i, &c.name);
    let p: f64 = entries(i, r).iter().map(|e| k[e.case] * e.lb).sum();
    out.push(look(format!("Axial load, {}", c.name), "every entered load times its own factor", c.p, p, "lb", 1e-6));

    let weak = c.axis == "weak";
    let (fce, slender) = if weak { (f.fce_weak.unwrap_or(f.fce_strong), f.slender_weak) } else { (f.fce_strong, f.slender_strong) };
    // Emin about the axis, read back from the check, so a glulam's two
    // values are each tested on their own shape.
    let e = if weak && matches!(i.kind, ColumnKind::Glulam | ColumnKind::Scl) { fce * slender * slender / 0.822 } else { f.e_min_adj };
    if f.e_min_weak.is_none() || !weak {
        out.push(look(format!("Buckling stress FcE, {} axis", c.axis), "the bent shape itself, 200 pieces", fce, buckling_stress(e, slender), "psi", 0.002));
    }
    if f.cp.is_none() {
        let kf = if weak { f.kf_weak } else { 1.0 };
        out.push(look(format!("CP, {}", c.name), "the root of c·x² − (1 + FcE/Fc*)·x + FcE/Fc* = 0", c.cp, kf * cp_root(fce / c.fc_star, f.c), "", 1e-4));
    }
    if let Some(b) = worst_bending(&r.combos).filter(|b| b.ratio.is_finite() && b.fc > 0.0 && (b.fe_weak == 0.0 || f.fbe.is_none())) {
        // A pinned column with its load off centre bends to M·sec(u), and
        // under a side load to M·2(sec(u) − 1)/u², u = (π/2)·√(fc/FcE).
        let u = |fce: f64| std::f64::consts::FRAC_PI_2 * (b.fc / fce).sqrt();
        let (sec, one) = (|u: f64| 1.0 / u.cos(), u(f.fce_strong));
        let side = 2.0 * (sec(one) - 1.0) / (one * one);
        let mut sum = b.axial_ratio().powi(2) + (b.fe * sec(one) + (b.fb - b.fe) * side) / b.fb_adj;
        if b.fe_weak > 0.0 {
            sum += b.fe_weak * f.fce_weak.map_or(1.0, |x| sec(u(x))) / b.fb_weak_adj;
        }
        out.push(look(format!("Compression and bending, {}", b.name), "the exact curve of a bent column, M·sec(u)", b.ratio, sum, "", 0.03));
    }
    let ft = ft_adj(i).unwrap_or(f64::INFINITY);
    if let Ok(run) = combos_of(i, &r.section, f, &r.by_case)
        && let Some(p) = worst_pull(&run.pulls, r.section.area, ft)
    {
        let k = p.name.split(" (").next().map_or([0.0; 6], |n| factors_of(i, n));
        let up: f64 = entries(i, r).iter().map(|e| if e.case == 0 { -k[0] * e.lb } else if e.case >= 4 { -k[e.case] * e.lb } else { 0.0 }).sum();
        // The check takes wind and earthquake as pulling up whatever sign
        // they were entered with; the entered sign says the same here.
        if up > 0.0 {
            out.push(look(format!("Net uplift, {}", p.name.split(" (").next().unwrap_or_default()), "every entered load times its own factor", p.t, up, "lb", 1e-6));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bent_shape_gives_eulers_load() {
        // π²E/12/(ℓ/d)², which NDS rounds to 0.822.
        let x = buckling_stress(470_000.0, 30.0);
        assert!((x / (0.822_467 * 470_000.0 / 900.0) - 1.0).abs() < 1e-4, "{x}");
        assert!((cp_root(0.5, 0.8) - ses_wood::column::cp(50.0, 100.0, 0.8, 1.0)).abs() < 1e-9);
    }
}
