//! The footing's detailed results (ADR 0078, 0087): each step beside the
//! picture it works from: the footing on its soil as a free body, the
//! cantilever cut at the critical section, and the wall as a beam in the
//! ground under a point load.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{Diagram, FreeBody, Role, num};
use ses_calc::sketch::{Fill, View};
use ses_calc::work::Work;
use ses_concrete::footing::own::Basis;
use ses_concrete::footing::{FootingInput, FootingResult, NO_CAPACITY, StrengthRow, critical_support};

use super::opened;
use super::describe::{plan_view, pressure_view, punch_of, section_view, spot, trim};

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    match super::page::run(input, outcome) {
        Some((i, r)) => work_of(&i, &r),
        None => Work::from_result(&outcome.result),
    }
}

/// Free bodies are drawn thinner than they are, so the loads on them read.
const DEEP: f64 = 0.25;

/// The footing on its soil: the load at the support, the weight of the
/// footing and its soil (`w`, psf), and the pressure that holds them.
/// `None` where the load is off the footing.
fn on_soil(id: &str, title: String, i: &FootingInput, n: f64, m: f64, w: f64, which: &[Diagram]) -> Option<FreeBody> {
    let (b, l) = (i.width_ft, i.strip_ft());
    let e = if n > 0.0 { m / n } else { return None };
    if e.abs() >= b / 2.0 - 1e-9 {
        return None;
    }
    let off = i.offset_in / 12.0;
    let mut f = FreeBody::new(id, title);
    f.node("A", [0.0, 0.0]);
    f.node("B", [b, 0.0]);
    f.node("S", [b / 2.0 + off, 0.0]);
    f.member("m", "A", "B", DEEP * i.thickness_in / 12.0, Fill::Concrete);
    let p = n - w * b * l;
    let (what, dir) = if p >= 0.0 { ("Load from above and the stem", -p) } else { ("Net pull from above", -p) };
    if f.force("S", [0.0, dir], what, Role::Applied) {
        f.tag("P");
    }
    // Positive M tips to the right: clockwise.
    let couple = -(m - p * off);
    // A couple turns the body the same from anywhere on it. Where no diagram
    // follows, draw it at the lighter end, clear of the load's own arrow.
    let at = match (which.is_empty(), e > 0.0) {
        (false, _) => "S",
        (true, true) => "A",
        (true, false) => "B",
    };
    if couple.abs() > 1e-6 * n * b && f.moment(at, couple, "Moment", Role::Applied) {
        f.tag("M");
        if at != "S" {
            f.note("The moment is a couple: it turns the footing the same wherever it is drawn, so it is drawn at the lighter end.");
        }
    }
    if f.line("m", 0.0, b, w * l, w * l, [0.0, -1.0], "Footing and soil", Role::Applied) {
        f.tag("w");
    }
    let a = e.abs();
    let (from, to, q0, q1) = if a <= b / 6.0 {
        let q = |s: f64| n / b * (1.0 + s * 6.0 * e / b);
        (0.0, b, q(-1.0), q(1.0))
    } else {
        let x = 3.0 * (b / 2.0 - a);
        let q = 2.0 * n / x;
        if e > 0.0 { (b - x, b, 0.0, q) } else { (0.0, x, q, 0.0) }
    };
    if f.line("m", from, to, q0, q1, [0.0, 1.0], "q × L", Role::Reaction) {
        f.tag("q");
    }
    f.balanced = true;
    Some(if which.is_empty() { f } else { f.with_diagrams("m", which) })
}

/// The part past the critical section across B, cut there.
fn past_support(id: &str, title: String, i: &FootingInput, g: &StrengthRow, which: &[Diagram]) -> Option<FreeBody> {
    let (b, l) = (i.width_ft, i.strip_ft());
    let half = critical_support(i).0 / 24.0;
    // Each side from its critical section to its edge, and the moment there:
    // straight pressure times its arm, less the weight.
    let side = |s: f64, edge: f64, far: f64| {
        let ell = b / 2.0 - s * i.offset_in / 12.0 - half;
        let q0 = edge + (far - edge) / b * ell;
        (ell, q0, edge, (edge / 3.0 + q0 / 6.0 - g.w_psf / 2.0) * ell * ell)
    };
    let (r, k) = (side(1.0, g.q_right, g.q_left), side(-1.0, g.q_left, g.q_right));
    let (ell, q0, q1, _) = if r.3 >= k.3 { r } else { k };
    if ell <= 0.0 || (g.q_left == 0.0 && g.q_right == 0.0) {
        return None;
    }
    let mut f = FreeBody::new(id, title);
    f.node("F", [0.0, 0.0]);
    f.node("E", [ell, 0.0]);
    f.member("m", "F", "E", DEEP * i.thickness_in / 12.0, Fill::Concrete);
    // Where the soil lets go, the pressure starts later.
    let (from, q0) = if q0 < 0.0 && q1 > 0.0 { (ell * -q0 / (q1 - q0), 0.0) } else { (0.0, q0.max(0.0)) };
    let q1 = q1.max(0.0);
    if from == 0.0 && q0 >= g.w_psf && q1 >= g.w_psf {
        // The weight goes straight into the soil under it: draw what is left.
        if f.line("m", 0.0, ell, (q0 - g.w_psf) * l, (q1 - g.w_psf) * l, [0.0, 1.0], "qnet", Role::Applied) {
            f.tag("qnet");
            f.note("qnet is the soil pressure less the footing and the soil on it, over the length L.");
        }
    } else {
        if f.line("m", from, ell, q0 * l, q1 * l, [0.0, 1.0], "q × L", Role::Applied) {
            f.tag("q");
        }
        if f.line("m", 0.0, ell, g.w_psf * l, g.w_psf * l, [0.0, -1.0], "Footing and soil", Role::Applied) {
            f.tag("w");
        }
    }
    f.cut("F");
    Some(f.with_diagrams("m", which))
}

/// The same along L, where the net pressure is even.
fn past_support_l(i: &FootingInput, g: &StrengthRow, ell: f64) -> Option<FreeBody> {
    let q = (g.n / (i.width_ft * i.strip_ft()) - g.w_psf).max(0.0) * i.width_ft;
    if ell <= 0.0 || q <= 0.0 {
        return None;
    }
    let mut f = FreeBody::new("fbd-along", format!("Free body past the support along L, {} (factored)", g.name));
    f.node("F", [0.0, 0.0]);
    f.node("E", [ell, 0.0]);
    f.member("m", "F", "E", DEEP * i.thickness_in / 12.0, Fill::Concrete);
    if f.line("m", 0.0, ell, q, q, [0.0, 1.0], "qnet", Role::Applied) {
        f.tag("qnet");
        f.note("qnet is the soil pressure less the footing and the soil on it, over the width B.");
    }
    f.cut("F");
    Some(f.with_diagrams("m", &[Diagram::Shear, Diagram::Moment]))
}

const NONE: [(f64, f64); 2] = [(0.0, 0.0); 2];

/// The wall and footing as a beam in the ground: a load `p` down on `sides`
/// of soil (ft and lb/ft each way from it), or pulled up against `w` plf of wall.
fn in_ground(id: &str, title: String, i: &FootingInput, p: f64, w: f64, sides: [(f64, f64); 2], pier: Option<(f64, f64)>) -> Option<FreeBody> {
    let depth = DEEP * (i.thickness_in / 12.0 + i.stem_ft.max(0.0));
    let mut f = FreeBody::new(id, title);
    let beam = |f: &mut FreeBody, at: f64, len: f64| {
        f.node("A", [0.0, 0.0]);
        f.node("P", [at, 0.0]);
        f.node("B", [len, 0.0]);
        f.member("m", "A", "B", depth.min(len / 6.0), Fill::Concrete);
    };
    if p > 0.0 {
        let [(a, ra), (b, rb)] = sides;
        // Shorter than it needs, the soil does not balance the load.
        let short = (ra * a * a - rb * b * b).abs() > 1e-6 * p * (a + b);
        if !(a > 0.0 && b > 0.0) || a + b >= NO_CAPACITY || short {
            return None;
        }
        beam(&mut f, a, a + b);
        // The wall on a narrow pier, and the soil that holds it up as well.
        let on = pier.map(|(c, w)| (c.min(a + b), w)).filter(|x| x.0 * x.1 > 0.0);
        let more = on.map_or(0.0, |(c, w)| c * w / (a + b));
        let (ra, rb) = (ra + more, rb + more);
        if let Some((c, w)) = on {
            f.line("m", a - c / 2.0, a + c / 2.0, w, w, [0.0, -1.0], "Wall on the pier", Role::Applied);
        }
        f.force("P", [0.0, -p], "Point load", Role::Applied);
        f.tag("P");
        if (ra - rb).abs() < 1e-9 * ra {
            if f.line("m", 0.0, a + b, ra, ra, [0.0, 1.0], "Soil pressure left for it", Role::Reaction) {
                f.tag("p");
            }
        } else {
            f.line("m", 0.0, a, ra, ra, [0.0, 1.0], "Soil left under the wall", Role::Reaction);
            f.line("m", a, a + b, rb, rb, [0.0, 1.0], "Soil left under the opening", Role::Reaction);
        }
        f.balanced = true;
    } else {
        let t = -p;
        let (near, far) = (i.near_ft.min(i.far_ft), i.near_ft.max(i.far_ft));
        if t <= 0.0 || w <= 0.0 || far <= 0.0 || t > w * (near + far).powi(2) / (2.0 * far) * (1.0 + 1e-9) {
            return None;
        }
        if t <= 2.0 * w * near {
            let half = t / (2.0 * w);
            beam(&mut f, half, 2.0 * half);
        } else {
            let k = t / w - near;
            let r = (k + (k * k - near * near).max(0.0).sqrt()).min(far);
            beam(&mut f, near, near + r);
        }
        f.force("P", [0.0, t], "T", Role::Applied);
        f.tag("T");
        let len = f.nodes.last()?.at[0];
        if f.line("m", 0.0, len, w, w, [0.0, -1.0], "Weight of the wall it lifts", Role::Applied) {
            f.tag("w");
        }
        let left = w * len - t;
        if left > 1e-6 * t && f.force("B", [0.0, left], "Soil at the end", Role::Reaction) {
            f.tag("R");
        }
        f.balanced = true;
    }
    Some(f.with_diagrams("m", &[Diagram::Moment, Diagram::Shear]))
}

pub fn work_of(i: &FootingInput, r: &FootingResult) -> Work {
    let mut w = Work::of_steps(&r.steps);
    let view = |id: &str, title: &str, sketch| View { id: id.into(), title: title.into(), sketch };
    let section = || view("section", "Section across the footing", section_view(i));
    let plan = || view("plan", "Plan, bars and support", plan_view(i, None));
    let area = i.width_ft * i.strip_ft();
    let dead = r.loads.p[0] + r.loads.footing_lb + r.loads.stem_lb + r.loads.soil_lb;
    let service = |name: &str| r.service_row(name).or(r.service.first());
    let soil = |check: &str| {
        let s = service(check)?;
        // The row's factor on dead load.
        let k = if dead > 0.0 { s.hold / dead } else { 1.0 };
        on_soil(&format!("fbd-{}", check.to_lowercase()), format!("Free body on the soil, {} (unfactored rows)", s.name), i, s.n, s.m, k * (r.loads.footing_lb + r.loads.soil_lb) / area, &[])
    };
    let strong = |check: &str| r.strength_row(check).or(r.strength.first());
    let most = |f: fn(&StrengthRow) -> f64| r.strength.iter().reduce(|a, b| if f(b) > f(a) + 1e-9 { b } else { a });
    for (n, t) in w.titles() {
        let mut done = false;
        let body = |w: &mut Work, b: Option<FreeBody>| match b {
            Some(b) => {
                w.add_body(&n, b);
                true
            }
            None => false,
        };
        match t.as_str() {
            "Loads by case" => done = body(&mut w, soil("Bearing")),
            "Soil bearing" => {
                w.add_view(&n, view("pressure", "Soil pressure, governing combination", pressure_view(i, service("Bearing"))));
                body(&mut w, soil("Bearing"));
                done = true;
            }
            "Uplift" | "Overturning" | "Sliding" => done = body(&mut w, soil(&t)),
            "Factored load and net soil pressure" => {
                done = body(&mut w, strong("Bending").and_then(|g| on_soil("fbd-strength", format!("Free body on the soil, {} (factored)", g.name), i, g.n, g.m, g.w_psf, &[Diagram::Shear, Diagram::Moment])));
            }
            "Bending across B" | "Bending across the footing" => {
                done = body(&mut w, most(|g| g.mu_b).and_then(|g| past_support("fbd-across", format!("Free body past the support, {} (factored)", g.name), i, g, &[Diagram::Shear, Diagram::Moment])));
            }
            "Bending along L" => {
                done = body(&mut w, most(|g| g.mu_l).and_then(|g| past_support_l(i, g, r.along.as_ref().map_or(0.0, |a| a.ell_ft))));
            }
            "One-way shear" => {
                done = body(&mut w, most(|g| g.mu_b).and_then(|g| {
                    let mut f = past_support("fbd-shear", format!("Free body for shear, {} (factored)", g.name), i, g, &[Diagram::Shear])?;
                    f.note(format!("Shear is read {} in from the cut, at the depth that carries it.", num(r.across.dv_in)));
                    Some(f)
                }));
            }
            "Two-way shear" => {
                w.add_view(&n, view("punch", "Plan, two-way shear section (dashed)", plan_view(i, punch_of(r))));
                done = true;
            }
            "Development of the bars" => {
                w.add_view(&n, plan());
                done = true;
            }
            "Point load spread along the wall" => {
                done = body(&mut w, r.grade.as_ref().and_then(|g| in_ground("fbd-spread", format!("Free body along the wall, {}", g.down_combo), i, g.down, 0.0, g.needs(), g.pier.map(|k| (k.ft, k.wall_plf)))));
            }
            "Hold-down lifting the wall" => {
                done = body(&mut w, r.grade.as_ref().and_then(|g| in_ground("fbd-lift", format!("Free body along the wall, {}", g.up_combo), i, -g.up, g.weight_plf, NONE, None)));
            }
            "Stem and footing as a grade beam" => {
                done = body(&mut w, r.grade.as_ref().and_then(|g| {
                    in_ground("fbd-grade", format!("Free body along the wall, {} (factored)", g.mu_combo), i, g.mu_p, g.mu_w, g.sides(g.mu_p.max(0.0)), g.pier.map(|k| (k.ft, k.mu_wall_plf)))
                }));
            }
            _ => {}
        }
        if !done {
            w.add_view(&n, section());
        }
    }
    let mut key = vec![("Footing".to_string(), r.label.clone())];
    if let Some(s) = service("Bearing") {
        let per = if spot(i) { "" } else { " per ft" };
        key.push(("Load on the soil".into(), format!("{} lb{per} ({})", num(s.n), s.name)));
    }
    let b = Basis::of(i);
    key.push(("Allowable bearing".into(), format!("{} psf{}", num(i.allowable_pressure_psf), if i.net { ", net" } else { "" })));
    key.push(("Bottom below grade".into(), format!("{} in", trim(i.depth_in))));
    key.push(("Concrete and bars".into(), format!("f′c {} psi, fy {} psi, {} in of cover", num(i.fc), num(i.fy), trim(b.cover))));
    let how = |d: bool| if d { "with bars" } else { "as plain concrete" };
    key.push(("Bending is checked".into(), match &r.along {
        Some(a) if a.reinforced != r.across.reinforced => format!("{} along B, {} along L", how(r.across.reinforced), how(a.reinforced)),
        _ => how(r.across.reinforced).to_string(),
    }));
    key.truncate(ses_calc::work::SUMMARY_KEY_ROWS);
    w.key = key;
    for (n, t) in w.titles() {
        match t.as_str() {
            "Loads by case" => w.tables.extend(opened::loads(i, r, &n)),
            "Point loads along the wall" => w.tables.push(opened::points(r, &n)),
            "Soil bearing" => w.tables.push(opened::service(r, &n)),
            "Factored load and net soil pressure" => w.tables.push(opened::strength(i, r, &n)),
            _ => {}
        }
    }
    w.basis = opened::basis(i);
    w.checks = opened::checks(i, r);
    w.diagram = Some(view("pressure", "Soil pressure, governing combination", pressure_view(i, service("Bearing"))));
    w.second = opened::second(i, r);
    w
}

/// Thousands whole, small numbers to two places.
pub(super) fn whole(x: f64) -> String {
    if x.abs() >= 100.0 { num(x.round()) } else { trim(x) }
}
