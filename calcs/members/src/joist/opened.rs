//! What the three results print beside the steps (ADR 0148): the codes, the
//! checks with their clauses, the load the joists hand on, the tables that
//! open the sealed steps, and the second look of the electronic audit.

use ses_calc::fbd::num;
use ses_calc::work::{CheckRow, SecondLook, StepTable};
use ses_wood::beam::WoodBeamInput;
use ses_wood::floor_joist::{FloorJoistInput, FloorJoistResult, G_IN_S2, JoistKind, LEAST_BEARING, check_floor_joist};
use ses_wood::joist::IJOIST_KEY;

use crate::wood_beam::{n0, opened as beam};

const CASES: [&str; 4] = ["D", "L", "S", "Lr"];

/// The maker's report as printed.
fn report() -> String {
    ses_codes::catalog().edition_by_key(IJOIST_KEY).map(|e| e.id.clone()).unwrap_or_else(|| IJOIST_KEY.into())
}

pub fn basis(i: &FloorJoistInput, b: &WoodBeamInput) -> Vec<String> {
    let mut out = beam::basis(b);
    if i.kind == JoistKind::IJoist {
        out.push(format!("{} (I-joist values)", report()));
    }
    out
}

fn table(title: &str, head: Vec<String>, rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title: title.into(), head, rows }
}

fn heads(h: &[&str]) -> Vec<String> {
    h.iter().map(|s| s.to_string()).collect()
}

fn pct(x: f64) -> String {
    if x.is_finite() { format!("{:.0}%", x * 100.0) } else { "—".into() }
}

/// The code this sheet's edition of ASCE 7 goes with.
fn ibc(b: &WoodBeamInput) -> &'static str {
    if b.asce7 == "asce-7-16" { "IBC 2021" } else { "IBC 2024" }
}

/// Each check with its demand, capacity, combination and clause.
pub fn checks(i: &FloorJoistInput, r: &FloorJoistResult, b: &WoodBeamInput) -> Vec<CheckRow> {
    let mut out = if i.kind == JoistKind::IJoist {
        r.items
            .iter()
            .filter(|x| x.name != LEAST_BEARING)
            .map(|x| {
                let (d, c, code) = match x.name.as_str() {
                    "Bending" => ("M", "Mr·CD", report()),
                    "Shear" => ("V", "Vr·CD", report()),
                    "Bearing" => ("R", "Rr·CD", report()),
                    "Live deflection" => ("ΔL", "limit", format!("L/{}, {} Table 1604.3", num(i.beam.live_limit), ibc(b))),
                    _ => ("ΔT", "limit", format!("L/{}, {} Table 1604.3", num(i.beam.total_limit), ibc(b))),
                };
                CheckRow { label: x.name.clone(), demand_sym: d.into(), demand: x.demand, capacity_sym: c.into(), capacity: x.capacity, unit: x.unit.clone(), ratio: x.ratio, at: x.combo.clone(), code }
            })
            .collect()
    } else {
        beam::checks(b, &r.beam)
    };
    out.extend(r.items.iter().filter(|x| x.name == LEAST_BEARING).map(|x| CheckRow {
        label: x.name.clone(),
        demand_sym: "ℓmin".into(),
        demand: x.demand,
        capacity_sym: "ℓb".into(),
        capacity: x.capacity,
        unit: x.unit.clone(),
        ratio: x.ratio,
        at: x.combo.clone(),
        code: if i.kind == JoistKind::IJoist && x.demand < 3.0 { report() } else { format!("{} 2308.8.1", ibc(b)) },
    }));
    out
}

/// The line load on the wall or beam below, by case, unfactored.
pub fn passes_on(r: &FloorJoistResult) -> StepTable {
    let mut head = heads(&["Case"]);
    head.extend(r.beam.geometry.names.iter().map(|n| format!("{n}, plf")));
    let at = |c: usize| r.line_loads.iter().map(move |l| [l.dead_plf, l.live_plf, l.snow_plf, l.roof_live_plf][c]).collect::<Vec<_>>();
    let rows = (0..4).map(|c| (c, at(c))).filter(|(_, v)| v.iter().any(|x| x.abs() > 0.05)).map(|(c, v)| std::iter::once(CASES[c].to_string()).chain(v.into_iter().map(n0)).collect()).collect();
    table("Line loads to the wall or beam below, by case (unfactored)", head, rows)
}

/// The tables that open the sealed steps: what its step's title starts
/// with, and the table.
pub fn tables(i: &FloorJoistInput, r: &FloorJoistResult) -> Vec<(&'static str, StepTable)> {
    let mut out = Vec::new();
    if let Some(ij) = &r.ijoist {
        let rows = ij
            .combos
            .iter()
            .map(|c| vec![c.name.clone(), num(c.cd), n0(c.m), n0(c.m_allow), pct(c.m / c.m_allow), n0(c.v), n0(c.v_allow), pct(c.v / c.v_allow), n0(c.r), n0(c.r_allow), pct(c.r / c.r_allow)])
            .collect();
        out.push(("Moment, shear and reaction, Load duration", table("Every ASD combination against the maker's values", heads(&["Combination", "CD", "M, ft·lb", "Allowed", "Ratio", "V, lb", "Allowed", "Ratio", "R, lb", "Allowed", "Ratio"]), rows)));
    }
    let mut head = heads(&["Case"]);
    head.extend(r.beam.geometry.names.iter().map(|n| format!("R at {n}, lb")));
    let rows = r.beam.reactions.iter().zip(CASES).filter(|(x, _)| x.max.iter().any(|v| v.abs() > 0.05)).map(|(x, c)| std::iter::once(c.to_string()).chain(x.max.iter().map(|v| n0(*v))).collect()).collect();
    out.push(("Load on what holds the joists, Reactions", table("One joist under each case alone, unfactored", head, rows)));
    // Every check at the longest span: the one at 100% is what stops it.
    let runs: Vec<_> = r
        .spans
        .iter()
        .filter_map(|s| {
            let mut t = i.clone();
            t.beam.spacing_in = Some(s.spacing_in);
            check_floor_joist(&at_span(&t, s.clear_ft)).ok().map(|x| (s, x))
        })
        .collect();
    if let Some((_, first)) = runs.first() {
        let mut head = heads(&["Spacing, in", "Longest clear span, ft"]);
        let names: Vec<String> = first.items.iter().filter(|x| x.name != LEAST_BEARING).map(|x| x.name.clone()).collect();
        head.extend(names.iter().cloned());
        let rows = runs
            .iter()
            .map(|(s, x)| {
                let mut row = vec![num(s.spacing_in), format!("{:.2}", s.clear_ft)];
                row.extend(names.iter().map(|n| x.items.iter().find(|i| i.name == *n).map_or("—".into(), |i| pct(i.ratio))));
                row
            })
            .collect();
        out.push(("Longest clear span of this joist", table("Every check at the longest span of each spacing", head, rows)));
    }
    out
}

/// The sheet with its clear span set to `clear` ft (two supports).
fn at_span(i: &FloorJoistInput, clear: f64) -> FloorJoistInput {
    let mut t = i.clone();
    t.beam.supports.sort_by(|a, b| a.x_ft.total_cmp(&b.x_ft));
    t.beam.positions_to = ses_wood::beam::PositionsTo::NearFace;
    if let [a, b, ..] = t.beam.supports.as_mut_slice() {
        a.x_ft = 0.0;
        b.x_ft = clear;
    }
    t
}

/// The numbers the checks rest on, found again another way.
pub fn second(i: &FloorJoistInput, r: &FloorJoistResult, b: &WoodBeamInput) -> Vec<SecondLook> {
    let mut out = beam::second(b, &r.beam);
    let look = |what: &str, by: &str, sheet: f64, again: f64, unit: &str, within: f64| SecondLook { what: what.into(), by: by.into(), sheet, again, unit: unit.into(), within };
    let g = &r.beam.geometry;
    if !g.is_continuous() && b.loads.len() == 1 && !b.self_weight {
        // The floor by area: half its span goes to each support.
        let half = g.span_ft / 2.0;
        if let Some(l) = r.line_loads.first() {
            out.push(look("Live line load on the support at A", "floor area: psf × half the design span", l.live_plf, i.live_psf * half, "plf", 1e-6));
            out.push(look("Dead line load on the support at A", "floor area: psf × half the design span", l.dead_plf, i.dead_psf * half, "plf", 1e-6));
        }
    }
    // f₁ = (π/2)√(EI g / (w L⁴)), and Δ = 5 w L⁴ / (384 EI), so the dead load
    // deflection alone gives it. Only where Δ has no shear part.
    if let (Some(f), true) = (r.frequency_hz, i.kind == JoistKind::Sawn && b.own.g_shear.is_none()) {
        let again = std::f64::consts::FRAC_PI_2 * (5.0 * G_IN_S2 / (384.0 * r.beam.deflection.dead_in)).sqrt();
        out.push(look("Natural frequency", "from the dead load deflection", f, again, "Hz", 0.005));
    }
    if let Some(s) = r.spans.iter().find(|s| (s.spacing_in - r.spacing_in).abs() < 1e-6)
        && let Ok(x) = check_floor_joist(&at_span(i, s.clear_ft))
    {
        let top = x.items.iter().filter(|x| x.name != LEAST_BEARING).map(|x| x.ratio).fold(0.0, f64::max);
        out.push(look("Governing ratio at the longest span", "the whole check run at that span", 1.0, top, "", 0.001));
    }
    out
}
