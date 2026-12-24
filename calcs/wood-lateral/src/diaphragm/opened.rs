//! The insides of the sheet's steps, opened (ADR 0148): every load and
//! what each wall line takes of it, every combination, the shear each side
//! of every line, and the drag line cut by cut. And the second look the
//! electronic audit compares: the same diaphragm solved by direct stiffness
//! or by displacements, and the drag added up in small slices.

use ses_calc::continuous::{Line, Piece, Point};
use ses_calc::fbd::num;
use ses_calc::stiffness;
use ses_calc::work::{CheckRow, SecondLook, StepTable};
use ses_wood::diaphragm::{LineLoadKind, NailingZoneMode, WoodDiaphragmInput, WoodDiaphragmResult, own};

fn n0(x: f64) -> String {
    num(x.round() + 0.0)
}

fn pct(x: f64) -> String {
    if x.is_finite() { format!("{:.0}%", x * 100.0) } else { "—".into() }
}

fn table(step: &str, title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: vec![step.into()], title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows }
}

/// The codes this run is worked to.
pub fn basis(i: &WoodDiaphragmInput) -> Vec<String> {
    let edition = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let ibc = match i.asce7.as_str() {
        "asce-7-22" => "IBC 2024",
        "asce-7-16" => "IBC 2021",
        _ => "",
    };
    [ibc.to_string(), format!("{edition} 2.4 (ASD combinations)"), "SDPWS 2021 4.2".into(), "NDS 2024 (ASD)".into()].into_iter().filter(|s| !s.is_empty()).collect()
}

/// What a combination's sheathing is allowed, plf: seismic where E is in
/// it, wind where W is, earth alone otherwise.
fn allowable(r: &WoodDiaphragmResult, combo: &str) -> (&'static str, f64) {
    if combo.contains('E') {
        ("Seismic", r.v_allow_seismic_plf)
    } else if combo.contains('W') {
        ("Wind", r.v_allow_wind_plf)
    } else {
        ("Earth", r.v_allow_earth_plf)
    }
}

/// Each check with its demand, capacity, combination and clause.
pub fn checks(i: &WoodDiaphragmInput, r: &WoodDiaphragmResult) -> Vec<CheckRow> {
    let mut out = Vec::new();
    let mut row = |label: String, d: (&str, f64), c: (&str, f64), unit: &str, at: String, code: &str| {
        let ratio = if d.1 <= 0.0 && c.1 > 0.0 { 0.0 } else if c.1 > 0.0 { d.1 / c.1 } else { f64::INFINITY };
        out.push(CheckRow { label, demand_sym: d.0.into(), demand: d.1, capacity_sym: c.0.into(), capacity: c.1, unit: unit.into(), ratio, at, code: code.into() });
    };
    for kind in ["Wind", "Seismic", "Earth"] {
        let worst = r.combos.iter().filter(|c| allowable(r, &c.name).0 == kind).max_by(|a, b| a.v_max_plf.total_cmp(&b.v_max_plf));
        if let Some(c) = worst {
            row(format!("Sheathing, {}", kind.to_lowercase()), ("v", c.v_max_plf), ("v allow", allowable(r, &c.name).1), "plf", c.name.clone(), "SDPWS 2021 4.1.4");
        }
    }
    let mut xs: Vec<f64> = i.wall_lines.iter().map(|w| w.x_ft).collect();
    xs.sort_by(f64::total_cmp);
    if let Some(l) = xs.windows(2).map(|w| w[1] - w[0]).max_by(f64::total_cmp) {
        let limit = i.own.aspect.unwrap_or(if i.blocked { 4.0 } else { 3.0 });
        row("Aspect ratio".into(), ("L/W", l / i.depth_ft), ("limit", limit), "", "longest bay".into(), "SDPWS 2021 Table 4.2.2");
    }
    let j = &r.joints;
    row("Chord".into(), ("T", r.chord_governs_lb), ("P′", r.chord_cap_lb), "lb", "every combination".into(), "NDS 2024 3.8");
    row("Drag member".into(), ("F", j.drag_lb), ("P′", r.drag_cap_lb), "lb", format!("line {}", j.drag_line), "NDS 2024 3.8");
    if j.splice_cap_lb > 0.0 {
        row("Plate splice".into(), ("F", j.splice_lb), ("capacity", j.splice_cap_lb), "lb", j.splice_from.clone(), "NDS 2024 Table 12.3.1A");
    }
    if j.drag_cap_lb > 0.0 {
        let clause = if i.asce7 == "asce-7-16" { "ASCE 7-16 12.10.2.1" } else { "ASCE 7-22 12.10.2.1" };
        row("Drag to wall".into(), ("F", j.drag_lb), ("capacity", j.drag_cap_lb), "lb", format!("line {}", j.drag_line), clause);
    }
    if j.edge_cap_plf > 0.0 {
        row("Nails into the drag".into(), ("v", j.edge_plf), ("capacity", j.edge_cap_plf), "plf", "most loaded line".into(), "NDS 2024 Table 12.3.1A");
    }
    if i.zone_mode == NailingZoneMode::TwoZone && i.zone_a_length_ft > 0.0 {
        row("Zone A length".into(), ("needed", r.zone_a_required_ft), ("given", i.zone_a_length_ft), "ft", "every combination".into(), "SDPWS 2021 4.2");
    }
    let reach = xs.first().copied().unwrap_or(0.0).max(i.length_ft - xs.last().copied().unwrap_or(i.length_ft));
    let step = |n: &str| r.steps.iter().find(|s| s.n == n).and_then(|s| s.check.as_ref()).and_then(|c| c.ratio);
    if step("6.1").is_some() {
        row("Open front length".into(), ("L′", reach), ("limit", i.own.cantilever_ft.unwrap_or(own::CANTILEVER_FT)), "ft", "0.7E".into(), "SDPWS 2021 4.2.6.1");
        if let Some(x) = step("6.2").filter(|x| *x > 0.0) {
            let ar = reach / i.depth_ft;
            row("Open front aspect".into(), ("L′/W′", ar), ("limit", ar / x), "", "0.7E".into(), "SDPWS 2021 4.2.6.1");
        }
        if let (Some(x), Some(allow)) = (step("6.3"), i.allowable_drift_in) {
            row("Open front drift".into(), ("Δ", x * allow), ("limit", allow), "in", "E".into(), "SDPWS 2021 4.2.6.1(3)");
        }
    }
    out.extend(super::around::checks(i, r));
    out
}

/// What each wall line hands to its shear walls.
pub fn passes_on(r: &WoodDiaphragmResult) -> StepTable {
    let head = ["Wall line", "Wind W, lb", "Seismic E to the walls (Fx), lb", "Largest to the walls, lb ASD", "Into its walls, plf ASD", "Seismic E of the diaphragm (Fpx), lb", "Drag (Fpx), lb ASD", "over, ft"];
    let rows = r
        .lines
        .iter()
        .map(|l| vec![l.label.clone(), n0(l.wind_lb), n0(l.seismic_lb), n0(l.reaction_lb.abs()), l.wall_shear_plf.map_or("no walls entered".into(), n0), n0(l.seismic_fpx_lb), format!("±{}", n0(l.collector_lb)), num(l.depth_ft)])
        .collect();
    StepTable { steps: Vec::new(), title: "Wall lines: loads to the shear walls below (W and E unfactored) and drags".into(), head: head.map(String::from).to_vec(), rows }
}

/// The bay `x` is in, as the lines either side of it: the end bays take
/// their overhangs.
fn bays(xs: &[f64], length: f64) -> Vec<(f64, f64, f64, f64)> {
    let last = xs.len().saturating_sub(2);
    xs.windows(2).enumerate().map(|(k, w)| (w[0], w[1], if k == 0 { 0.0 } else { w[0] }, if k == last { length } else { w[1] })).collect()
}

pub fn tables(i: &WoodDiaphragmInput, r: &WoodDiaphragmResult) -> Vec<StepTable> {
    let mut out = Vec::new();
    let fb = &r.free_body;
    let labels = i.labels();

    // Every load as it is entered.
    let mut rows = Vec::new();
    for (kind, name) in [(LineLoadKind::Wind, "Wind, W"), (LineLoadKind::Seismic, "Seismic, E"), (LineLoadKind::Earth, "Earth, H")] {
        let Ok(l) = i.loads_of(kind) else { continue };
        for p in l.pieces.iter().filter(|p| p.w != 0.0) {
            rows.push(vec![name.into(), format!("{} to {}", num(p.x0), num(p.x1)), format!("{:.1} plf", p.w), n0(p.w * (p.x1 - p.x0)), num((p.x0 + p.x1) / 2.0)]);
        }
        for p in &l.points {
            rows.push(vec![name.into(), num(p.x), "point load".into(), n0(p.p), num(p.x)]);
        }
    }
    if !rows.is_empty() {
        out.push(table("1.1", "Every load, unfactored", &["Load", "x, ft", "w", "Total, lb", "Acts at, ft"], rows));
    }
    if fb.xs.len() < 2 {
        return out;
    }

    // What each line takes of each load.
    if fb.basis.to_lowercase().starts_with("flexible") {
        let mut rows = Vec::new();
        for (k, (a, b, from, to)) in bays(&fb.xs, i.length_ft).into_iter().enumerate() {
            let mut share = |x: f64, w: f64, how: String| {
                let right = w * (x - a) / (b - a);
                rows.push(vec![format!("{} to {}", fb.labels[k], fb.labels[k + 1]), how, n0(w), num(x), n0(w - right), n0(right)]);
            };
            for p in &fb.loads.pieces {
                let (x0, x1) = (p.x0.max(from), p.x1.min(to));
                if x1 > x0 + 1e-9 && p.w != 0.0 {
                    share((x0 + x1) / 2.0, p.w * (x1 - x0), format!("{:.1} plf × {} ft", p.w, num(x1 - x0)));
                }
            }
            for p in fb.loads.points.iter().filter(|p| p.x >= from - 1e-9 && (p.x < to - 1e-9 || (to - i.length_ft).abs() < 1e-9 && p.x <= to + 1e-9)) {
                share(p.x, p.p, "point load".into());
            }
        }
        out.push(table("1.2", &format!("Each load under {}, shared by the lines either side", fb.combo), &["Bay", "w × length", "W, lb", "Acts at, ft", "To the left line, lb", "To the right line, lb"], rows));
    }
    let mut head = vec!["Combination".to_string(), "Diaphragm".to_string()];
    head.extend(labels.iter().map(|l| format!("R at {l}, lb")));
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    let rows = r.combos.iter().map(|c| [c.name.clone(), c.basis.clone()].into_iter().chain(c.reactions_lb.iter().map(|x| n0(*x))).collect()).collect();
    out.push(table("1.2", "Reactions of every ASD combination", &head, rows));

    // Shear each side of every line, and the moment there.
    let rows = fb
        .xs
        .iter()
        .zip(&fb.labels)
        .map(|(x, l)| {
            let depth = i.wall_lines.iter().zip(&labels).find(|(_, n)| *n == l).and_then(|(w, _)| w.depth_ft).filter(|d| *d > 0.0).unwrap_or(i.depth_ft);
            let at = |left: bool| ses_wood::diaphragm::lines::shear_at(&fb.xs, &fb.reactions, &fb.loads, *x, left);
            let (a, b) = (at(true), at(false));
            let m = ses_wood::diaphragm::lines::moment_at(&fb.xs, &fb.reactions, &fb.loads, *x);
            vec![format!("Line {l}"), num(*x), num(depth), n0(a), n0(b), format!("{:.1}", a.abs().max(b.abs()) / depth), n0(m)]
        })
        .collect();
    out.push(table("1.3", &format!("Shear each side of every line, {}", fb.combo), &["At", "x, ft", "Edge length, ft", "V left, lb", "V right, lb", "V / edge, plf", "M, ft·lb"], rows));

    // Every combination against its own allowable.
    let rows = r
        .combos
        .iter()
        .map(|c| {
            let (kind, allow) = allowable(r, &c.name);
            vec![c.name.clone(), c.basis.clone(), format!("{:.1}", c.v_max_plf), format!("{:.1} ({})", allow, kind.to_lowercase()), pct(c.ratio), n0(c.chord_lb)]
        })
        .collect();
    out.push(table("1.3", "Unit shear and chord force of every combination", &["Combination", "Diaphragm", "v, plf", "Allowed, plf", "v / allowed", "Chord T, lb"], rows));

    // Every drag line, then the worst one cut by cut.
    let rows = r
        .lines
        .iter()
        .map(|l| {
            let walls = if l.wall_length_ft > 0.0 { num(l.wall_length_ft) } else { "none entered: R / 2".into() };
            vec![format!("Line {}", l.label), n0(l.diaphragm_reaction_lb), num(l.depth_ft), walls, n0(l.collector_lb), num(l.collector_at_ft), num(l.clips)]
        })
        .collect();
    out.push(table("4.1", "Every drag line", &["At", "Largest R, lb ASD", "Edge, ft", "Walls, ft", "Drag, lb", "At y, ft", "Clips needed"], rows));
    let d = &r.drag_body;
    let held: f64 = d.walls.iter().map(|w| w.1).sum();
    if held > 0.0 && d.length_ft > 0.0 {
        let (v, q) = (d.reaction_lb / d.length_ft, d.reaction_lb / held);
        let mut ys: Vec<f64> = [0.0, d.length_ft].into_iter().chain(d.walls.iter().flat_map(|w| [w.0, w.0 + w.1])).collect();
        ys.sort_by(f64::total_cmp);
        ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let rows = ys
            .iter()
            .map(|y| {
                let wall: f64 = d.walls.iter().map(|w| (y - w.0).clamp(0.0, w.1)).sum();
                vec![num(*y), format!("{v:.1} × {} = {}", num(*y), n0(v * y)), format!("{q:.1} × {} = {}", num(wall), n0(q * wall)), n0(v * y - q * wall)]
            })
            .collect();
        out.push(table("4.1", &format!("Drag along line {}, {}", d.label, d.combo), &["y, ft", "Pushed in by the diaphragm, lb", "Taken by the walls, lb", "Drag there, lb"], rows));
    }
    out.extend(super::around::tables(r));
    out
}

/// The numbers the checks rest on, found again another way.
pub fn second(i: &WoodDiaphragmInput, r: &WoodDiaphragmResult) -> Vec<SecondLook> {
    let mut out = Vec::new();
    let fb = &r.free_body;
    let look = |what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64| SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within };
    if fb.xs.len() < 2 {
        out.push(look("Sum of the wall-line reactions".into(), "no load to share", fb.reactions.iter().sum(), fb.loads.total(), "lb", 1e-6));
        return out;
    }
    out.push(look(format!("Sum of the wall-line reactions, {}", fb.combo), "every factored load added up", fb.reactions.iter().sum(), fb.loads.total(), "lb", 1e-6));
    let most = fb.stations.iter().map(|s| s.m.abs()).fold(0.0, f64::max);
    if fb.basis.to_lowercase().starts_with("flexible") {
        // Each bay on its own, by elements.
        const FEM: &str = "each bay by direct stiffness, 160 elements";
        let mut again = vec![0.0; fb.xs.len()];
        let mut moment = 0.0_f64;
        for (k, (a, b, from, to)) in bays(&fb.xs, i.length_ft).into_iter().enumerate() {
            let line = Line { supports: vec![a, b], start: from, end: to };
            let pieces: Vec<Piece> = fb.loads.pieces.iter().filter_map(|p| Piece::uniform(p.x0, p.x1, p.w).clip(from, to)).collect();
            let points: Vec<Point> = fb.loads.points.iter().filter(|p| p.x >= from - 1e-9 && (p.x < to - 1e-9 || to >= i.length_ft - 1e-9)).map(|p| Point { x: p.x, p: p.p }).collect();
            let Some(s) = stiffness::solve(&line, &pieces, &points, 1e9, None) else { continue };
            again[k] += s.reactions[0];
            again[k + 1] += s.reactions[1];
            moment = moment.max(s.sagging.abs()).max(s.hogging.abs());
        }
        for (k, l) in fb.labels.iter().enumerate() {
            out.push(look(format!("Reaction at line {l}, {}", fb.combo), FEM, fb.reactions[k], again[k], "lb", 0.002));
        }
        out.push(look(format!("Largest diaphragm moment, {}", fb.combo), FEM, most, moment, "ft·lb", 0.005));
    } else {
        // A stiff plate on springs: it slides by a and turns by b.
        let k: Vec<f64> = fb.labels.iter().map(|l| r.lines.iter().find(|x| &x.label == l).map_or(0.0, |x| x.rigidity)).collect();
        let s = |p: i32| -> f64 { k.iter().zip(&fb.xs).map(|(k, x)| k * x.powi(p)).sum() };
        let (s0, s1, s2) = (s(0), s(1), s(2));
        let v = fb.loads.total();
        let mut m = fb.loads.first_moment();
        if let Some(sign) = if fb.basis.contains('+') { Some(1.0) } else if fb.basis.contains(['−', '-']) { Some(-1.0) } else { None } {
            let e: f64 = i.loads_of(LineLoadKind::Seismic).map(|l| l.total().abs()).unwrap_or(0.0);
            let f = r.combos.iter().find(|c| c.name == fb.combo).map_or(0.0, |_| own::Factors::of(i).map_or(0.0, |f| f.f_e));
            m += sign * i.own.torsion.unwrap_or(own::TORSION) * i.length_ft * e * f;
        }
        let det = s0 * s2 - s1 * s1;
        let (a, b) = ((v * s2 - m * s1) / det, (s0 * m - s1 * v) / det);
        for (n, l) in fb.labels.iter().enumerate() {
            out.push(look(format!("Reaction at line {l}, {}", fb.combo), "a stiff plate on springs, solved for its slide and turn", fb.reactions[n], k[n] * (a + b * fb.xs[n]), "lb", 1e-6));
        }
    }

    let d = &r.drag_body;
    let held: f64 = d.walls.iter().map(|w| w.1).sum();
    if held > 0.0 && d.length_ft > 0.0 {
        // March along the line in slices.
        const SLICES: usize = 4000;
        let dy = d.length_ft / SLICES as f64;
        let (mut f, mut worst) = (0.0_f64, 0.0_f64);
        for s in 0..SLICES {
            let y = (s as f64 + 0.5) * dy;
            let wall = if d.walls.iter().any(|w| y >= w.0 && y < w.0 + w.1) { d.reaction_lb / held } else { 0.0 };
            f += (d.reaction_lb / d.length_ft - wall) * dy;
            worst = worst.max(f.abs());
        }
        out.push(look(format!("Drag on line {}, {}", d.label, d.combo), "added up along the line in 4,000 slices", r.joints.drag_lb, worst, "lb", 0.005));
    }
    out.extend(super::around::second(i, r));
    out
}
