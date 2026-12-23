//! What the three results print past the steps (ADR 0148): the code basis,
//! every check with its demand and capacity, the tables that open a step,
//! the forces by case, and the second look of the electronic audit.
//!
//! The second look at a fastener does not use the yield limit equations. It
//! finds the largest force the dowel can hold in balance, with the wood
//! crushed on either face of it and no point past its plastic moment, and
//! that has to be the least of the modes.

use ses_calc::fbd::num;
use ses_calc::loads::TypedLoad;
use ses_calc::work::{CheckRow, SecondLook, StepTable};
use ses_wood::connection::fasteners::{Yield, yield_modes};
use ses_wood::connection::hardware::DURATIONS;
use ses_wood::connection::{CASES, ConnectionInput, ConnectionResult, Fastener, FastenerCalc, Kind};

fn n0(x: f64) -> String {
    num(x.round())
}

fn n3(x: f64) -> String {
    num((x * 1000.0).round() / 1000.0)
}

fn pct(x: f64) -> String {
    format!("{:.0}%", 100.0 * x)
}

pub fn basis(i: &ConnectionInput) -> Vec<String> {
    let edition = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let ibc = match i.asce7.as_str() {
        "asce-7-22" => Some("IBC 2024"),
        "asce-7-16" => Some("IBC 2021"),
        _ => None,
    };
    let loads = if i.kind == Kind::Fasteners { "NDS 2024 (ASD)" } else { "Maker's allowable loads (ASD)" };
    ibc.into_iter().map(str::to_string).chain([format!("{edition} 2.4.1 (ASD combinations)"), loads.to_string()]).collect()
}

/// The clause a check comes from.
fn clause(i: &ConnectionInput, r: &ConnectionResult, name: &str) -> String {
    if let Some(h) = &r.hardware {
        return h.source.clone();
    }
    let loc = match name {
        "Lateral load" => "12.3",
        "Withdrawal" => match i.fastener {
            Fastener::Lag => "12.2.1",
            Fastener::WoodScrew => "12.2.2",
            _ => "12.2.3",
        },
        "Head pull-through" => "12.2.5",
        "Lateral and withdrawal together" => "12.4",
        "Penetration" => "12.1",
        _ => "12.5.1",
    };
    format!("NDS 2024 {loc}")
}

pub fn checks(i: &ConnectionInput, r: &ConnectionResult) -> Vec<CheckRow> {
    r.items
        .iter()
        .map(|x| {
            let (d, c) = match x.name.as_str() {
                "Lateral load" => ("V", "nZ′"),
                "Withdrawal" => ("T", "nW′p"),
                "Head pull-through" => ("T", "nWH′"),
                "Lateral and withdrawal together" => ("sum", "limit"),
                "Penetration" | "Spacing and distances" => ("needed", "there"),
                "Download" => ("P", "allowed"),
                "Uplift" => ("U", "allowed"),
                "Tension" => ("T", "allowed"),
                _ => ("V", "allowed"),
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
                code: clause(i, r, &x.name),
            }
        })
        .collect()
}

fn table(title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows }
}

/// The force carried across the joint, for the members and the anchor on
/// either side of it.
pub fn passes_on(i: &ConnectionInput, r: &ConnectionResult) -> StepTable {
    let pulled = r.pull.iter().any(|v| *v != 0.0);
    let main = match i.kind {
        Kind::Fasteners | Kind::Angle => "Shear, lb",
        Kind::Strap => "Tension, lb",
        _ => "Download, lb",
    };
    let mut head = vec!["Case", main];
    if pulled {
        head.push(if i.kind == Kind::Fasteners { "Pull, lb" } else { "Uplift, lb" });
    }
    let side = [0.0, 0.0, 0.0, 0.0, i.lateral_w_lb, i.lateral_e_lb];
    let sideways = matches!(i.kind, Kind::PostBase | Kind::PostCap) && side.iter().any(|v| *v != 0.0);
    if sideways {
        head.push("Sideways, lb");
    }
    let rows = (0..6)
        .filter(|k| r.main[*k] != 0.0 || r.pull[*k] != 0.0 || (sideways && side[*k] != 0.0))
        .map(|k| {
            let mut row = vec![CASES[k].to_string(), n0(r.main[k])];
            if pulled {
                row.push(n0(r.pull[k]));
            }
            if sideways {
                row.push(n0(side[k]));
            }
            row
        })
        .collect();
    table("Force carried across the joint, by case (unfactored)", &head, rows)
}

/// (what its step's title starts with, table).
pub fn tables(i: &ConnectionInput, r: &ConnectionResult) -> Vec<(&'static str, StepTable)> {
    let mut out = Vec::new();
    let slots = i.kind.slots();
    let shown: Vec<usize> = (0..slots.len()).filter(|k| *k == 0 || r.combos.iter().any(|c| c.demand[*k] > 0.0)).collect();
    let bears = r.hardware.as_ref().is_some_and(|h| h.bears);
    let mut head = vec!["Combination".to_string(), "CD".into()];
    for k in &shown {
        head.push(format!("{}, lb", slots[*k]));
        head.push("Allowed, lb".into());
    }
    head.push("Used".into());
    let rows = r
        .combos
        .iter()
        .map(|c| {
            let mut row = vec![c.name.clone(), n3(c.cd)];
            for k in &shown {
                row.push(n0(c.demand[*k]));
                row.push(if bears && *k == 0 { "bears on the post".into() } else { n0(c.capacity[*k]) });
            }
            row.push(pct(c.ratio));
            row
        })
        .collect();
    out.push(("Forces on the connection", StepTable { head, ..table("Every combination", &[], rows) }));
    if let Some(f) = &r.fastener {
        out.push(("Yield modes", yields(f)));
        out.push((
            "Spacing, end and edge distances",
            table(
                "Distances for this diameter",
                &["Distance", "There, in", "Least, in", "Full value, in", "CΔ", "NDS 2024"],
                f.distances.iter().map(|d| vec![d.name.clone(), n3(d.have), n3(d.least), n3(d.full), n3(d.factor), d.table.clone()]).collect(),
            ),
        ));
        let factor = |s: &str, v: f64, what: &str, at: &str| vec![s.to_string(), n3(v), what.to_string(), at.to_string()];
        out.push((
            "Adjusted lateral value",
            table(
                "Adjustment factors on Z",
                &["Factor", "Value", "For", "NDS 2024"],
                vec![
                    factor("CM", f.cm, "moisture when built and in service", "Table 11.3.3"),
                    factor("Ct", f.ct, "temperature", "Table 11.3.4"),
                    factor("Cg", f.cg, "group action in a row", "11.3.6"),
                    factor("CΔ", f.c_delta, "end, edge and spacing distances", "12.5.1"),
                    factor("Ceg", f.ceg, "end grain", "12.5.2"),
                    factor("Ctn", f.ctn, "toe-nail", "12.5.4"),
                    factor("C", f.other, "the engineer's own", ""),
                ],
            ),
        ));
    }
    if let Some(h) = &r.hardware {
        let mut head = vec!["Load duration".to_string()];
        head.extend(slots.iter().map(|s| format!("{s}, lb")));
        let rows = DURATIONS
            .iter()
            .zip(&h.loads)
            .map(|(d, l)| std::iter::once(d.1.to_string()).chain((0..slots.len()).map(|k| if l[k] > 0.0 { n0(l[k]) } else { "none printed".into() })).collect())
            .collect();
        out.push(("Connector", StepTable { head, ..table(&format!("What one {} holds", h.model), &[], rows) }));
    }
    out
}

fn yields(f: &FastenerCalc) -> StepTable {
    let least = f.z.max(1e-9);
    table(
        "Each yield mode",
        &["Mode", "What gives", "Rd", "Z, lb", "Over the least"],
        f.modes
            .iter()
            .map(|(name, z)| vec![name.clone(), super::describe::mode_text(name).to_string(), n3(rd_of(f, name)), n0(*z), format!("{:.2}", z / least)])
            .collect(),
    )
}

fn rd_of(f: &FastenerCalc, mode: &str) -> f64 {
    match mode {
        "Im" | "Is" => f.rd[0],
        "II" => f.rd[1],
        _ => f.rd[2],
    }
}

/// The largest force, lb, that a dowel through two members can hold in
/// balance, by statics alone (NDS 2024 12.3.1's assumptions, its equations
/// not used).
///
/// Cut at the shear plane, each side of the dowel carries the force `p` and
/// a moment. The wood pushes back with at most `q` pounds an inch either
/// way, and the dowel holds at most `my`. For a force `p`, `most` is the
/// largest moment a side can give the other; the force is held while the
/// two can balance.
fn by_statics(d: f64, ls: f64, lm: f64, fes: f64, fem: f64, fyb: f64, double: bool) -> f64 {
    let my = fyb * d.powi(3) / 6.0;
    let (qs, qm) = (fes * d, fem * d);
    let hinge = |p: f64, q: f64| my - p * p / (2.0 * q);
    // Pushed forward over `a` from the plane and back over the rest.
    let turning = |p: f64, q: f64, l: f64| {
        let a = (p / q + l) / 2.0;
        q * (l * l / 2.0 - a * a)
    };
    let side = |p: f64| hinge(p, qs).min(turning(p, qs, ls));
    // The middle member of a double shear joint cannot turn: half of it
    // answers each plane.
    let main = |p: f64| if double { hinge(p, qm) } else { hinge(p, qm).min(turning(p, qm, lm)) };
    let mut hi = (qs * ls).min(qm * if double { lm / 2.0 } else { lm });
    let mut lo = 0.0;
    if side(hi) + main(hi) < 0.0 {
        for _ in 0..80 {
            let p = (lo + hi) / 2.0;
            if side(p) + main(p) >= 0.0 { lo = p } else { hi = p }
        }
    }
    if double { 2.0 * hi } else { hi }
}

pub fn second(i: &ConnectionInput, r: &ConnectionResult) -> Vec<SecondLook> {
    let mut out = Vec::new();
    if let Some(f) = &r.fastener {
        // Rd differs by mode, so the two meet at the yield load, Rd = 1.
        let (_, modes) = yield_modes(&Yield { d: f.dr, ls: f.ls, lm: f.lm, fes: f.fes, fem: f.fem, fyb: f.fyb, rd: [1.0; 3], double: f.double });
        out.push(SecondLook {
            what: "Yield load of one fastener, before Rd".into(),
            by: "balance of the dowel, no yield equations".into(),
            sheet: modes.iter().map(|m| m.1).fold(f64::INFINITY, f64::min),
            again: by_statics(f.dr, f.ls, f.lm, f.fes, f.fem, f.fyb, f.double),
            unit: "lb".into(),
            within: 1e-4,
        });
    }
    // The force behind the worst check, load by load as typed, instead of
    // case by case.
    let worst = r.items.iter().filter(|x| x.unit == "lb" && x.demand > 0.0).max_by(|a, b| a.ratio.total_cmp(&b.ratio));
    if let Some(x) = worst
        && let Some(c) = ses_wood::combos::asd(&i.asce7, true).unwrap_or_default().into_iter().find(|c| c.name == x.combo)
        && let Some(again) = added_up(i, &x.name, &c.k)
    {
        out.push(SecondLook {
            what: format!("{}, {}", x.name, x.combo),
            by: "every load as typed, factored and added up".into(),
            sheet: x.demand,
            again,
            unit: "lb".into(),
            within: 1e-6,
        });
    }
    out
}

/// The force of check `name` with the factors `k`: gravity, then wind and
/// seismic, of each load on the sheet.
fn added_up(i: &ConnectionInput, name: &str, k: &[f64; 6]) -> Option<f64> {
    let ids = ["dead", "live", "snow", "roof_live", "wind", "seismic"];
    let sum = |rows: &[TypedLoad]| -> [f64; 2] {
        let mut out = [0.0; 2];
        for t in rows {
            for (c, id) in ids.iter().enumerate() {
                out[usize::from(c > 3)] += k[c] * t.in_unit(id, "lb", t.height_ft.unwrap_or(0.0));
            }
        }
        out
    };
    let [mut gravity, mut lateral] = sum(&i.forces);
    for l in &i.loads.loads {
        let c = CASES.iter().position(|s| *s == l.case.symbol())?;
        *if c > 3 { &mut lateral } else { &mut gravity } += k[c] * l.axial;
    }
    let pull: f64 = sum(&i.pull).iter().sum();
    Some(match name {
        "Withdrawal" | "Head pull-through" => pull,
        "Lateral load" | "Shear" => gravity.abs() + lateral.abs(),
        "Tension" => gravity + lateral.abs(),
        "Download" => gravity + lateral - pull,
        "Uplift" => pull - gravity - lateral,
        "Lateral force" => (k[4] * i.lateral_w_lb).abs().max((k[5] * i.lateral_e_lb).abs()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The balance and the six equations agree whatever the joint: thick or
    /// thin members, hard or soft, stout or slender dowel.
    #[test]
    fn statics_give_the_least_yield_mode() {
        let mut seen = std::collections::BTreeSet::new();
        for d in [0.131, 0.25, 0.75, 1.0] {
            for ls in [0.06, 0.5, 1.5, 3.5] {
                for lm in [0.75, 2.0, 7.5] {
                    for (fes, fem) in [(4650.0, 4650.0), (61_850.0, 2550.0), (2550.0, 5600.0)] {
                        for fyb in [45_000.0, 100_000.0] {
                            for double in [false, true] {
                                let (_, m) = yield_modes(&Yield { d, ls, lm, fes, fem, fyb, rd: [1.0; 3], double });
                                let least = m.iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
                                let again = by_statics(d, ls, lm, fes, fem, fyb, double);
                                assert!((least.1 - again).abs() < 1e-6 * least.1, "{d} {ls} {lm} {fes} {fem} {fyb} {double}: {least:?} against {again}");
                                seen.insert(least.0.clone());
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(seen.len(), 6, "every mode governs somewhere: {seen:?}");
    }
}
