//! What the three results print beyond the steps (ADR 0148): every row of
//! both sets of combinations, each load, each check with its clause, and
//! the second look the electronic audit compares: the footing set on a bed
//! of springs that push and never pull, and the wall summed up in slices.

use ses_calc::loads::TypedLoad;
use ses_calc::work::{CheckRow, SecondLook, StepTable};
use ses_concrete::footing::own::Basis;
use ses_concrete::footing::{CASES, FootingInput, FootingResult, critical_support};

use super::describe::{spot, trim};
use super::work::whole;

fn table(n: &str, title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: vec![n.to_string()], title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows }
}

/// The codes this run is worked to.
pub fn basis(i: &FootingInput) -> Vec<String> {
    let key = if i.asce7.trim().is_empty() { ses_codes::combos::DEFAULT_ASCE7 } else { &i.asce7 };
    let edition = ses_codes::combos::edition_id(key).unwrap_or_else(|| key.to_string());
    let ibc = match key {
        "asce-7-22" => "IBC 2024",
        "asce-7-16" => "IBC 2021",
        _ => "",
    };
    [ibc.to_string(), format!("{edition} 2.4.1 on the soil (ASD), 2.3.1 on the concrete"), "ACI 318-19".into()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect()
}

/// Each check that something acts on, with its demand, capacity and clause.
pub fn checks(i: &FootingInput, r: &FootingResult) -> Vec<CheckRow> {
    let asce = if i.asce7 == "asce-7-16" { "ASCE 7-16" } else { "ASCE 7-22" };
    let ibc = if i.asce7 == "asce-7-16" { "IBC 2021" } else { "IBC 2024" };
    let plain = !r.across.reinforced;
    r.items
        .iter()
        .filter(|x| x.demand > 1e-6)
        .map(|x| {
            let (d, c, code) = match x.name.as_str() {
                "Bearing" => ("q", "qa", format!("{ibc} 1806.2")),
                "Uplift" => ("T", "ΣD", format!("{asce} 2.4.1")),
                "Overturning" => ("Mo", "Mr", format!("{asce} 2.4.1")),
                "Sliding" => ("V", "R", format!("{ibc} Table 1806.2")),
                "Bending" => ("Mu", "φMn", format!("ACI 318-19 {}", if plain { "14.5.2.1" } else { "22.2" })),
                "Bending, top" => ("Mu", "φMn", "ACI 318-19 14.5.2.1".into()),
                "One-way shear" => ("Vu", "φVn", format!("ACI 318-19 {}", if plain { "Table 14.5.5.1" } else { "Table 22.5.5.1" })),
                "Two-way shear" => ("vu", "φvn", format!("ACI 318-19 {}", if r.punching.as_ref().is_some_and(|p| p.reinforced) { "Table 22.6.5.2" } else { "Table 14.5.5.1" })),
                "Bearing on concrete" => ("Pu", "φBn", "ACI 318-19 22.8.3.2".into()),
                "Thickness and steel" => ("needed", "there", format!("ACI 318-19 {}", if x.unit == "in²" { "14.1.4" } else if plain { "14.3.2.1" } else { "13.3.1.2" })),
                "Depth and width" => ("needed", "there", format!("{ibc} {}", if x.combo == "frost depth" { "1809.5" } else { "1809.4" })),
                "Point load on the soil" => ("s", "2a", format!("{asce} 2.4.1")),
                "Hold-down" => ("T", "Tmax", format!("{asce} 2.4.1")),
                _ => match x.unit.as_str() {
                    "lb" => ("Vu", "φVn", "ACI 318-19 Table 22.5.5.1".into()),
                    _ => ("Mu", "φMn", "ACI 318-19 22.2".into()),
                },
            };
            CheckRow {
                label: x.name.clone(),
                demand_sym: d.into(),
                demand: x.demand,
                capacity_sym: c.into(),
                capacity: x.capacity,
                unit: x.unit.clone(),
                ratio: x.ratio,
                at: x.combo.clone(),
                code,
            }
        })
        .collect()
}

fn pct(d: f64, c: f64) -> String {
    if d <= 0.0 { "0%".into() } else if c <= 0.0 { "none".into() } else { format!("{:.0}%", d / c * 100.0) }
}

/// Every load as entered, and what it brings.
pub fn loads(i: &FootingInput, r: &FootingResult, n: &str) -> Option<StepTable> {
    const IDS: [&str; 6] = ["dead", "live", "snow", "roof_live", "wind", "seismic"];
    let mut rows = Vec::new();
    let mut list = |what: &str, all: &[TypedLoad], unit: &str| {
        for t in all {
            let q: Vec<String> = IDS.iter().zip(CASES).filter_map(|(id, c)| t.amount(id).filter(|a| a.value != 0.0).map(|a| format!("{c} {}", trim(a.value)))).collect();
            if q.is_empty() {
                continue;
            }
            let over = match (what, spot(i)) {
                ("Area", true) => format!("{} ft × {} ft", trim(t.width_ft), trim(t.height_ft.unwrap_or(0.0))),
                ("Area", false) => format!("{} ft", trim(t.width_ft)),
                ("Line", true) => format!("{} ft", trim(t.height_ft.unwrap_or(0.0))),
                _ => String::new(),
            };
            rows.push(vec![t.label.clone(), what.to_string(), format!("{} {unit}", q.join(", ")), over]);
        }
    };
    list("Area", &i.areas, "psf");
    list("Line", &i.lines, "plf");
    list("Point", &i.axial, "lb");
    list("Shear", &i.shears, "lb");
    list("Moment", &i.moments, "ft·lb");
    for l in &i.loads.loads {
        rows.push(vec!["Force flow".into(), "Point".into(), format!("{:?} {} lb, shear {} lb, moment {} ft·lb", l.case, whole(l.axial), whole(l.shear), whole(l.moment)), String::new()]);
    }
    let sum: Vec<String> = CASES.iter().zip(&r.loads.p).filter(|(_, v)| **v != 0.0).map(|(c, v)| format!("{c} {}", whole(*v))).collect();
    if rows.is_empty() || sum.is_empty() {
        return (!rows.is_empty()).then(|| table(n, "Loads as entered", &["Load", "Kind", "By case, unfactored", "Over"], rows));
    }
    rows.push(vec!["Down on the footing".into(), "Sum".into(), format!("{} {}", sum.join(", "), if spot(i) { "lb" } else { "lb per ft" }), String::new()]);
    Some(table(n, "Loads as entered", &["Load", "Kind", "By case, unfactored", "Over"], rows))
}

/// Every point load along the wall, and how it does.
pub fn points(r: &FootingResult, n: &str) -> StepTable {
    let mut rows: Vec<_> = r.points.iter().collect();
    rows.sort_by(|a, b| b.ratio.total_cmp(&a.ratio));
    let rows = rows
        .into_iter()
        .map(|p| {
            let load: Vec<String> = CASES.iter().zip(&p.load).filter(|(_, v)| **v != 0.0).map(|(c, v)| format!("{c} {}", whole(*v))).collect();
            let wall: Vec<String> = CASES.iter().zip(&p.wall).filter(|(_, v)| **v != 0.0).map(|(c, v)| format!("{c} {}", whole(*v))).collect();
            let open = if p.pier_ft > 0.0 { format!("both sides of a {} ft pier", trim(p.pier_ft)) } else if p.open_ft > 0.0 { format!("{} ft", trim(p.open_ft)) } else { "none".into() };
            vec![p.label.clone(), format!("{} lb", load.join(", ")), format!("{} plf", wall.join(", ")), format!("{} ft", trim(p.near_ft)), open, pct(p.ratio, 1.0), p.governs.clone()]
        })
        .collect();
    table(n, "Point loads along the wall", &["Load", "By case, unfactored", "Wall beside it", "Footing beside it", "Opening beside it", "Used", "Governs"], rows)
}

/// Every allowable-stress row on the soil.
pub fn service(r: &FootingResult, n: &str) -> StepTable {
    let side = r.service.iter().any(|s| s.over > 0.0 || s.uplift > 0.0 || s.slide > 0.0);
    let mut head = vec!["Combination", "N, lb", "M, ft·lb", "e, ft", "q max, psf", "q min, psf", "Bearing"];
    if side {
        head.extend(["Uplift", "Overturning", "Sliding"]);
    }
    let rows = r
        .service
        .iter()
        .map(|s| {
            let mut row = vec![s.name.clone(), whole(s.n), whole(s.m), format!("{:.3}", s.e_ft.abs()), whole(s.q_max), whole(s.q_min), pct(s.q_demand, s.q_allow)];
            if side {
                row.extend([pct(s.uplift, s.hold), pct(s.over, s.resist), pct(s.slide, s.slide_hold)]);
            }
            row
        })
        .collect();
    table(n, "Every combination on the soil (unfactored loads)", &head, rows)
}

/// Every strength row on the concrete.
pub fn strength(i: &FootingInput, r: &FootingResult, n: &str) -> StepTable {
    let mut head = vec!["Combination", "Pu, lb", "N, lb", "M, ft·lb", "w, psf", "Mu across, ft·lb", "Vu across, lb"];
    if spot(i) {
        head.extend(["Mu along L, ft·lb", "Vu along L, lb", "vu two-way, psi"]);
    }
    let rows = r
        .strength
        .iter()
        .map(|s| {
            let mut row = vec![s.name.clone(), whole(s.pu), whole(s.n), whole(s.m), trim(s.w_psf), whole(s.mu_b), whole(s.vu_b)];
            if spot(i) {
                row.extend([whole(s.mu_l), whole(s.vu_l), trim(s.vu_2_psi)]);
            }
            row
        })
        .collect();
    table(n, "Every combination on the concrete (factored loads)", &head, rows)
}

const STRIPS: usize = 4000;

/// A stiff footing `b` × `l` on springs that push and never pull, under `n`
/// and `m`: the pressure of each strip, from the left. Strips that would
/// pull are let go, and the rest solved again, until none pulls.
fn on_springs(n: f64, m: f64, b: f64, l: f64) -> Option<Vec<f64>> {
    let dx = b / STRIPS as f64;
    let x = |k: usize| -b / 2.0 + (k as f64 + 0.5) * dx;
    let mut on = vec![true; STRIPS];
    for _ in 0..200 {
        let (mut s0, mut s1, mut s2) = (0.0, 0.0, 0.0);
        for k in (0..STRIPS).filter(|k| on[*k]) {
            s0 += dx * l;
            s1 += x(k) * dx * l;
            s2 += x(k) * x(k) * dx * l;
        }
        let det = s0 * s2 - s1 * s1;
        if det <= 0.0 {
            return None;
        }
        let (a, c) = ((n * s2 - m * s1) / det, (m * s0 - n * s1) / det);
        let now: Vec<bool> = (0..STRIPS).map(|k| a + c * x(k) > 0.0).collect();
        if now == on {
            return Some((0..STRIPS).map(|k| if on[k] { a + c * x(k) } else { 0.0 }).collect());
        }
        on = now;
    }
    None
}

/// The numbers the checks rest on, found again another way.
pub fn second(i: &FootingInput, r: &FootingResult) -> Vec<SecondLook> {
    let look = |what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64| SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within };
    const SPRINGS: &str = "stiff footing on 4,000 springs that only push";
    let mut out = Vec::new();
    let c = Basis::of(i);
    let (b, l) = (i.width_ft, i.strip_ft());
    let ld = &r.loads;
    let (d, t) = (i.depth_in / 12.0, i.thickness_in / 12.0);
    if d >= t {
        // One block of soil to grade, then concrete in the place of soil.
        let under = i.support_b_in / 12.0 * if spot(i) { i.support_l_in / 12.0 } else { 1.0 };
        let again = b * l * d * c.gamma_s + b * l * t * (c.gamma_c - c.gamma_s) + under * (i.stem_ft * c.gamma_c - (d - t) * c.gamma_s);
        out.push(look("Weight of footing, stem and soil".into(), "a block of soil to grade, with concrete put in its place", ld.footing_lb + ld.stem_lb + ld.soil_lb, again, "lb", 1e-6));
    }
    if let Some(s) = r.service_row("Bearing").filter(|s| s.contact_ft > 0.0)
        && let Some(q) = on_springs(s.n, s.m, b, l)
    {
        out.push(look(format!("Largest soil pressure, {}", s.name), SPRINGS, s.q_max, q[0].max(q[STRIPS - 1]), "psf", 0.005));
    }
    let g = r.strength.iter().reduce(|a, b| if b.mu_b > a.mu_b + 1e-9 { b } else { a });
    if let Some(g) = g.filter(|g| g.mu_b > 0.0 && (g.q_left != 0.0 || g.q_right != 0.0))
        && let Some(q) = on_springs(g.n, g.m, b, l)
    {
        let dx = b / STRIPS as f64;
        let half = critical_support(i).0 / 24.0;
        // Moment at each face of everything outside it.
        let at = |side: f64| -> f64 {
            let face = i.offset_in / 12.0 + side * half;
            (0..STRIPS).map(|k| (-b / 2.0 + (k as f64 + 0.5) * dx, q[k])).map(|(x, q)| (q - g.w_psf) * l * dx * (side * (x - face)).max(0.0)).sum()
        };
        out.push(look(format!("Moment past the support, {}", g.name), SPRINGS, g.mu_b, at(1.0).max(at(-1.0)), "ft·lb", 0.005));
    }
    if let Some(w) = r.grade.as_ref().filter(|w| w.up > 0.0 && w.weight_plf > 0.0) {
        let (near, far) = (i.near_ft.min(i.far_ft), i.near_ft.max(i.far_ft));
        let n = 2000;
        let dx = (near + far) / n as f64;
        let turn: f64 = (0..n).map(|k| w.weight_plf * dx * (k as f64 + 0.5) * dx).sum();
        out.push(look(format!("Most the hold-down can lift, {}", w.up_combo), "the wall in 2,000 slices, moments about its far end", w.up_hold, turn / far, "lb", 1e-3));
    }
    out
}
