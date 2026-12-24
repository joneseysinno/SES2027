//! Straps, blocking and the sub-diaphragm at each opening: the plan of what
//! runs where, how the strap's force falls, the tables behind both, and the
//! second look at them.

use ses_calc::fbd::num;
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, Unit, View, text_width};
use ses_calc::work::{CheckRow, SecondLook, StepTable};
use ses_wood::around_opening::left_in_strap;
use ses_wood::diaphragm::{prescriptive, OpeningResult, WoodDiaphragmInput, WoodDiaphragmResult};

fn n0(x: f64) -> String {
    num(x.round() + 0.0)
}

/// 5'-6".
pub fn feet(x: f64) -> String {
    let inches = (x * 12.0 - 1e-6).ceil().max(0.0) as i64;
    format!("{}'-{}\"", inches / 12, inches % 12)
}

/// "5'-0" and 6'-6"", or one length where they are alike; nothing where no
/// strap runs.
fn both(a: f64, b: f64) -> String {
    match (a > 0.0, b > 0.0) {
        (true, true) if (a - b).abs() < 1e-6 => feet(a),
        (true, true) => format!("{} and {}", feet(a), feet(b)),
        (true, false) => feet(a),
        (false, _) => feet(b),
    }
}

/// Strap and blocking past the corners, along the length and across.
pub fn runs(o: &OpeningResult) -> (String, String) {
    (both(o.ends[0].run_ft, o.ends[1].run_ft), both(o.sides[0].run_ft, o.sides[1].run_ft))
}

/// The lengths IBC 2308 would run them for conventional framing, along the
/// length and across, to compare. None where the opening is too small for it.
pub fn by_rule(o: &OpeningResult) -> Option<[String; 2]> {
    prescriptive(o.ends[1].x_ft - o.ends[0].x_ft, o.sides[1].y_ft - o.sides[0].y_ft).map(|r| r.map(feet))
}

/// One line for a schedule.
pub fn words(o: &OpeningResult) -> String {
    let (l, d) = runs(o);
    let rule = by_rule(o).map(|[l, d]| format!(" (IBC 2308 for conventional framing, to compare: {l} and {d})")).unwrap_or_default();
    format!("{} and blocking past each corner: {l} along the length, {d} across{rule}", o.strap)
}

fn rect(id: &str, x: [f64; 2], y: [f64; 2], fill: Fill) -> Item {
    Item::Region { id: id.into(), points: vec![[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]], fill }
}

/// The part of the plan around opening `k`: its sub-diaphragm shaded, the
/// straps and blocking heavy, the shear in each part.
pub fn opening_view(i: &WoodDiaphragmInput, k: usize, o: &OpeningResult) -> View {
    let (x, y) = ([o.ends[0].x_ft, o.ends[1].x_ft], [o.sides[0].y_ft, o.sides[1].y_ft]);
    let (sx, sy) = ([x[0] - o.ends[0].run_ft, x[1] + o.ends[1].run_ft], [y[0] - o.sides[0].run_ft, y[1] + o.sides[1].run_ft]);
    let s = (sx[1] - sx[0]).max(sy[1] - sy[0]);
    let size = 0.03 * s;
    let mut items = vec![rect("sub", sx, sy, Fill::Diagram), rect("hole", x, y, Fill::Opening)];
    let mut line = |a: [f64; 2], b: [f64; 2], stroke| items.push(Item::Line { a, b, stroke });
    for (a, b) in [([sx[0], sy[0]], [sx[1], sy[0]]), ([sx[1], sy[0]], [sx[1], sy[1]]), ([sx[1], sy[1]], [sx[0], sy[1]]), ([sx[0], sy[1]], [sx[0], sy[0]])] {
        line(a, b, Stroke::Hidden);
    }
    for (a, b) in [([x[0], y[0]], [x[1], y[0]]), ([x[1], y[0]], [x[1], y[1]]), ([x[1], y[1]], [x[0], y[1]]), ([x[0], y[1]], [x[0], y[0]])] {
        line(a, b, Stroke::Outline);
    }
    // Along the edges, where a strip is beside them; across the ends.
    for (y, side) in y.iter().zip(&o.sides) {
        if side.run_ft > 0.0 {
            line([sx[0], *y], [sx[1], *y], Stroke::Tie);
        }
    }
    for x in x {
        line([x, sy[0]], [x, sy[1]], Stroke::Tie);
    }
    for l in i.wall_lines.iter().filter(|l| l.x_ft > sx[0] - 0.15 * s && l.x_ft < sx[1] + 0.15 * s) {
        line([l.x_ft, sy[0] - 0.05 * s], [l.x_ft, sy[1] + 0.05 * s], Stroke::Outline);
    }
    // A shear where there is room to write it.
    let mut note = |id: &str, a: [f64; 2], b: [f64; 2], text: String| {
        if a[1] - a[0] > 1.5 * text_width(&text, size) && b[1] - b[0] > 1.6 * size {
            items.push(Item::Note { id: id.into(), at: [(a[0] + a[1]) / 2.0, (b[0] + b[1]) / 2.0], text, size, anchor: Anchor::Middle });
        }
    };
    let plf = |v: f64| format!("{} plf", n0(v));
    note("hole-words", x, y, format!("opening {}", k + 1));
    note("left", [sx[0], x[0]], y, plf(o.ends[0].shear_plf));
    note("right", [x[1], sx[1]], y, plf(o.ends[1].shear_plf));
    note("below", x, [sy[0], y[0]], plf(o.sides[0].shear_plf));
    note("above", x, [y[1], sy[1]], plf(o.sides[1].shear_plf));
    let mut dim = |id: &str, a: [f64; 2], b: [f64; 2], offset: f64, text: String, input: &str| {
        items.push(Item::Dim { id: id.into(), a, b, offset, text, input: Some(format!("/openings/{k}/{input}")) });
    };
    for (id, a, b) in [("run-left", sx[0], x[0]), ("run-right", x[1], sx[1])] {
        if b > a + 1e-6 {
            dim(id, [a, sy[1]], [b, sy[1]], 0.06 * s, feet(b - a), "along_ft");
        }
    }
    dim("a", [x[0], sy[1]], [x[1], sy[1]], 0.06 * s, feet(x[1] - x[0]), "length_ft");
    for (id, a, b) in [("run-below", sy[0], y[0]), ("run-above", y[1], sy[1])] {
        if b > a + 1e-6 {
            dim(id, [sx[0], a], [sx[0], b], 0.06 * s, feet(b - a), "across_ft");
        }
    }
    dim("b", [sx[0], y[0]], [sx[0], y[1]], 0.06 * s, feet(y[1] - y[0]), "width_ft");
    View {
        id: format!("opening{}", k + 1),
        title: format!("Opening {}: straps and blocking (heavy), the sub-diaphragm that takes them (shaded), and its shear of the {} plf it may carry, {}", k + 1, n0(o.allow_plf), o.combo),
        sketch: Sketch { items, ..Default::default() }.in_units(Unit::Feet),
    }
}

/// The straps' force along their length: full at the corner, falling evenly
/// to nothing where they end.
pub fn fall_view(k: usize, o: &OpeningResult) -> View {
    let wide = [&o.fall_along, &o.fall_across].map(|f| f.last().map_or(0.0, |l| l[0]) - f.first().map_or(0.0, |p| p[0]));
    let s = wide[0].max(wide[1]).max(1.0);
    let (tall, size) = (0.13 * s, 0.03 * s);
    let peak = o.fall_along.iter().chain(&o.fall_across).map(|p| p[1].abs()).fold(1e-9, f64::max);
    let mut items = Vec::new();
    let end = ["left", "right"][o.across_end];
    for (n, (f, words)) in [(&o.fall_along, "Along the opening's edge".to_string()), (&o.fall_across, format!("Across its {end} end"))].into_iter().enumerate() {
        let (Some(first), Some(last)) = (f.first(), f.last()) else { continue };
        let base = -(n as f64) * 0.5 * s;
        let at = |x: f64| x - first[0];
        let mut points = vec![[0.0, base]];
        points.extend(f.iter().map(|p| [at(p[0]), base + tall * p[1] / peak]));
        points.push([at(last[0]), base]);
        items.push(Item::Region { id: format!("fall{n}"), points, fill: Fill::Diagram });
        items.push(Item::Line { a: [0.0, base], b: [at(last[0]), base], stroke: Stroke::Outline });
        items.push(Item::Note { id: format!("name{n}"), at: [0.0, base + tall + 2.0 * size], text: words, size, anchor: Anchor::Start });
        // The corners, and the opening between them.
        let edges = if n == 0 { [o.ends[0].x_ft, o.ends[1].x_ft] } else { [o.sides[0].y_ft, o.sides[1].y_ft] };
        for x in edges {
            items.push(Item::Line { a: [at(x), base - tall], b: [at(x), base + tall], stroke: Stroke::Hidden });
        }
        for (m, x) in edges.into_iter().enumerate() {
            let Some(p) = f.iter().filter(|p| (p[0] - x).abs() < 1e-6).max_by(|a, b| a[1].abs().total_cmp(&b[1].abs())).filter(|p| p[1].abs() > 0.5) else { continue };
            let up = p[1] >= 0.0;
            items.push(Item::Note { id: format!("force{n}{m}"), at: [at(x), base + tall * p[1] / peak + if up { 0.7 } else { -0.7 } * size], text: format!("{} lb", n0(p[1].abs())), size, anchor: Anchor::Middle });
        }
        for (m, (a, b)) in [(first[0], edges[0]), (edges[1], last[0])].into_iter().enumerate() {
            if b > a + 1e-6 {
                items.push(Item::Dim { id: format!("run{n}{m}"), a: [at(a), base - tall], b: [at(b), base - tall], offset: -0.05 * s, text: feet(b - a), input: None });
            }
        }
    }
    View {
        id: format!("fall{}", k + 1),
        title: format!("Opening {}: force along the straps. Past the corner it falls evenly to zero as the nails hand it to the sheathing", k + 1),
        sketch: Sketch { items, ..Default::default() },
    }
}

pub fn checks(i: &WoodDiaphragmInput, r: &WoodDiaphragmResult) -> Vec<CheckRow> {
    let ibc = if i.asce7 == "asce-7-16" { "IBC 2021 2305.1.1" } else { "IBC 2024 2305.1.1" };
    let row = |label: String, d: (&str, f64), c: (&str, f64), unit: &str, ratio: f64, at: String, code: &str| CheckRow {
        label,
        demand_sym: d.0.into(),
        demand: d.1,
        capacity_sym: c.0.into(),
        capacity: c.1,
        unit: unit.into(),
        ratio,
        at,
        code: code.into(),
    };
    let mut out = Vec::new();
    for (k, o) in r.openings.iter().enumerate() {
        let k = k + 1;
        let most = o.shear_ratio * o.allow_plf;
        out.push(row(format!("Shear around opening {k}"), ("v", most), ("v allow", o.allow_plf), "plf", o.shear_ratio, format!("{}, at the runs shown", o.combo), ibc));
        // The run that takes most of its room.
        let used = o.ends.iter().map(|e| (e.run_ft, e.room_ft)).chain(o.sides.iter().map(|s| (s.run_ft, s.room_ft))).filter(|x| x.1 > 0.0).max_by(|a, b| (a.0 / a.1).total_cmp(&(b.0 / b.1)));
        if let Some((run, room)) = used {
            out.push(row(format!("Strap run at opening {k}"), ("run", run), ("room", room), "ft", run / room, "longest for its room".into(), ibc));
        }
        out.push(row(format!("Straps at opening {k}"), ("F", o.strap_lb), (o.strap.as_str(), o.strap_cap_lb), "lb", o.strap_ratio, o.strap_at.clone(), "ICC-ES ESR-2105"));
        out.push(row(format!("Blocking at opening {k}"), ("F", o.strap_lb), ("P′", o.block_cap_lb), "lb", o.block_ratio, o.strap_at.clone(), "NDS 2024 3.8"));
    }
    out
}

pub fn tables(r: &WoodDiaphragmResult) -> Vec<StepTable> {
    let mut out = Vec::new();
    for (k, o) in r.openings.iter().enumerate() {
        let n = |i: usize| vec![format!("7.{}", 4 * k + i)];
        let head = |h: &[&str]| h.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let rule = by_rule(o).unwrap_or_else(|| ["none".into(), "none".into()]);
        let mut rows = Vec::new();
        for (e, name) in o.ends.iter().zip(["Past the left end", "Past the right end"]) {
            rows.push(vec![name.into(), format!("{:.2}", e.takes_ft), format!("{:.2}", e.room_ft), format!("{:.2}", e.run_ft), rule[0].clone(), n0(e.strap_lb), format!("{:.1}", e.shear_plf)]);
        }
        for (s, name) in o.sides.iter().zip(["Into the strip below", "Into the strip above"]) {
            rows.push(vec![name.into(), format!("{:.2}", s.takes_ft), format!("{:.2}", s.room_ft), format!("{:.2}", s.run_ft), rule[1].clone(), n0(s.strap_lb), format!("{:.1}", s.shear_plf)]);
        }
        out.push(StepTable {
            steps: n(2),
            title: format!("Opening {}: straps and blocking each way (shear under {}, allowed {:.1} plf)", k + 1, o.combo, o.allow_plf),
            head: head(&["Strap and blocking", "Answers for, ft", "Room, ft", "Run, ft", "IBC 2308, to compare", "F at the corner, lb", "Shear there, plf"]),
            rows,
        });
        // The force left at quarters of each run, from the diagram drawn.
        let mut rows = Vec::new();
        let ends = [("along, left", &o.fall_along, true), ("along, right", &o.fall_along, false), ("across, below", &o.fall_across, true), ("across, above", &o.fall_across, false)];
        for (name, f, first) in ends {
            let at = |n: usize| if first { f.get(n) } else { f.len().checked_sub(n + 1).and_then(|n| f.get(n)) };
            let (Some(tip), Some(corner)) = (at(0), at(1)) else { continue };
            let (run, force) = ((corner[0] - tip[0]).abs(), corner[1].abs());
            if run <= 1e-6 || tip[1].abs() > 1e-6 || force < 0.5 {
                continue;
            }
            rows.push([name.to_string(), format!("{run:.2}")].into_iter().chain([0.0, 0.25, 0.5, 0.75, 1.0].map(|t| n0(left_in_strap(force, run, t * run)))).chain([format!("{:.1}", force / run)]).collect());
        }
        out.push(StepTable {
            steps: n(3),
            title: format!("Opening {}: force left in the strap past the corner, lb, in the combination with the largest", k + 1),
            head: head(&["Strap", "Run, ft", "At the corner", "1/4 of the run", "1/2", "3/4", "End", "Into the sheathing, plf"]),
            rows,
        });
    }
    out
}

/// The strap along the edge added up in slices of the shear beside it, and
/// the shear carried past the opening added up strip by strip.
pub fn second(i: &WoodDiaphragmInput, r: &WoodDiaphragmResult) -> Vec<SecondLook> {
    let mut out = Vec::new();
    for (k, o) in r.openings.iter().enumerate() {
        let look = |what: String, by: &str, sheet: f64, again: f64, within: f64| SecondLook { what, by: by.into(), sheet, again, unit: "lb".into(), within };
        let v = o.mean_plf.abs();
        let free = i.depth_ft - (o.sides[1].y_ft - o.sides[0].y_ft);
        let strips = v * free + o.sides.iter().filter(|s| s.run_ft > 0.0).map(|s| v * s.takes_ft / s.run_ft * s.run_ft).sum::<f64>();
        out.push(look(format!("Shear carried past opening {}, {}", k + 1, o.combo), "the strips beside it added up", v * i.depth_ft, strips, 1e-6));

        // March along the opening's edge from the left strap end to the right.
        let f = &o.field;
        let (Some(a), Some(z)) = (f.first(), f.last()) else { continue };
        let shear = |x: f64| f.windows(2).find(|w| x >= w[0][0] && x <= w[1][0] && w[1][0] > w[0][0]).map_or(0.0, |w| w[0][1] + (w[1][1] - w[0][1]) * (x - w[0][0]) / (w[1][0] - w[0][0]));
        const SLICES: usize = 4000;
        let q = o.sides.iter().filter(|s| s.run_ft > 0.0).map(|s| s.takes_ft / s.run_ft).fold(0.0, f64::max);
        let hole = [o.ends[0].x_ft, o.ends[1].x_ft];
        let dx = (hole[1] - hole[0]) / SLICES as f64;
        let cut: f64 = (0..SLICES).map(|n| shear(hole[0] + (n as f64 + 0.5) * dx) * dx).sum();
        let mean = cut / (hole[1] - hole[0]);
        let step = (z[0] - a[0]) / SLICES as f64;
        let (mut force, mut most) = (0.0_f64, 0.0_f64);
        for n in 0..SLICES {
            let x = a[0] + (n as f64 + 0.5) * step;
            // The shear one side of the edge less the shear the other side.
            let jump = if x < hole[0] {
                mean * o.ends[0].takes_ft / o.ends[0].run_ft
            } else if x < hole[1] {
                -shear(x)
            } else {
                mean * o.ends[1].takes_ft / o.ends[1].run_ft
            };
            force += jump * (1.0 + q) * step;
            most = most.max(force.abs());
        }
        let sheet = o.fall_along.iter().map(|p| p[1].abs()).fold(0.0, f64::max);
        out.push(look(format!("Strap along the edge of opening {}", k + 1), "the shear each side of it added up in 4,000 slices", sheet, most, 0.005));
    }
    out
}
