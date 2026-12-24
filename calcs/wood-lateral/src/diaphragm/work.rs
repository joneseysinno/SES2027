//! The wood diaphragm's detailed results (ADR 0078, 0087): each step beside
//! the picture it works from. The governing combination is drawn as a
//! shared free body (`ses_calc::fbd`): the diaphragm as a beam in plan, the
//! net line load piece by piece, the point loads, the wall-line reactions,
//! and the shear and moment the unit shear and chord force come from.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{Diagram, FreeBody, On, Role, num};
use ses_calc::sketch::{Fill, View};
use ses_calc::work::Work;
use ses_wood::diaphragm::{WoodDiaphragmInput, WoodDiaphragmResult, evaluate};

use super::around;
use super::describe::views;
use super::opened;

/// The diaphragm as a beam along its length under the governing
/// combination, held by its wall lines.
pub fn body(i: &WoodDiaphragmInput, r: &WoodDiaphragmResult, which: &[Diagram]) -> FreeBody {
    let fb = &r.free_body;
    let l = i.length_ft.max(1.0);
    let (id, what) = if which.is_empty() {
        ("fbd", "loads and wall-line reactions")
    } else if which.contains(&Diagram::Moment) {
        ("fbd-vm", "shear and moment")
    } else {
        ("fbd-v", "shear")
    };
    let mut b = FreeBody::new(id, format!("Free body in plan, {} ({}): {what}", fb.combo, fb.basis));
    b.node("A", [0.0, 0.0]);
    b.node("B", [l, 0.0]);
    b.member("m", "A", "B", (i.depth_ft).min(0.12 * l).max(0.03 * l), Fill::Structure);
    // Net line load, piecewise constant, from every piece.
    let mut cuts: Vec<f64> = vec![0.0, l];
    for p in &fb.loads.pieces {
        cuts.push(p.x0.clamp(0.0, l));
        cuts.push(p.x1.clamp(0.0, l));
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let mut runs: Vec<(f64, f64, f64)> = Vec::new();
    for s in cuts.windows(2) {
        let mid = (s[0] + s[1]) / 2.0;
        let w: f64 = fb.loads.pieces.iter().filter(|p| p.x0 <= mid && mid <= p.x1).map(|p| p.w).sum();
        match runs.last_mut() {
            Some(last) if (last.2 - w).abs() < 1e-9 && (last.1 - s[0]).abs() < 1e-9 => last.1 = s[1],
            _ => runs.push((s[0], s[1], w)),
        }
    }
    let many = runs.len() > 3;
    for (a, z, w) in runs {
        let words = if many { String::new() } else { format!("w, {} to {} ft", num(a), num(z)) };
        b.line("m", a, z, w, w, [0.0, -1.0], words, Role::Applied);
    }
    for (k, p) in fb.loads.points.iter().enumerate() {
        let id = format!("p{k}");
        b.node(id.clone(), [p.x.clamp(0.0, l), 0.0]);
        b.force(&id, [0.0, -p.p], format!("Point load at {} ft", num(p.x)), Role::Applied);
    }
    for (k, (x, rx)) in fb.xs.iter().zip(&fb.reactions).enumerate() {
        let label = fb.labels.get(k).cloned().unwrap_or_else(|| format!("{}", k + 1));
        let id = format!("line-{label}");
        b.node(id.clone(), [*x, 0.0]);
        if b.force(&id, [0.0, *rx], format!("R{label}"), Role::Reaction) {
            b.tag(&label);
        }
    }
    if fb.reactions.is_empty() {
        b.note("No wall lines: nothing holds the diaphragm.");
    } else {
        b.balanced = true;
        // A rigid diaphragm's wall lines also carry the accidental torsion
        // (ASCE 7 12.8.4.2): a design couple of 5% (or the engineer's own part) of the length times the
        // seismic part of the load, added to the loads, not a load anyone
        // applies. Draw it so the body closes; it can never be more than that
        // part of the length times the whole load.
        if fb.basis.contains("torsion") {
            let (res, _) = b.residual();
            let mta = -res[2];
            let offset = i.own.torsion.unwrap_or(ses_wood::diaphragm::own::TORSION);
            let bound = offset * l * fb.loads.total().abs();
            if mta.abs() > 1e-9 && mta.abs() <= bound * (1.0 + 1e-9) {
                b.node("C", [l / 2.0, 0.0]);
                if b.moment("C", mta, format!("Accidental torsion, ±{}% of L = {} ft × the seismic load (ASCE 7 12.8.4.2)", num(offset * 100.0), num(l)), Role::Applied) {
                    b.tag("Mta");
                    b.note("Mta is drawn at mid-length so the body closes; the sheet's own shear and moment (steps 1.3, 3.2) come from the wall-line reactions.");
                }
            }
        }
    }
    b.note("Loads are drawn downward in plan: the direction they act across the diaphragm.");
    b.note("Drawn for the combination that governs demand / capacity; unit shears and chord force print their own worst combination in each step.");
    b.with_diagrams("m", which)
}

/// With many blocks of load, the short ones lose their words: step 1.2's
/// table lists every load.
fn uncrowd(mut v: View, b: &FreeBody, length: f64) -> View {
    let lines: Vec<(usize, f64)> = b
        .actions
        .iter()
        .enumerate()
        .filter_map(|(k, a)| match a.on {
            On::Member { from, to, .. } => Some((k, to - from)),
            _ => None,
        })
        .collect();
    if lines.len() > 3 {
        for (k, _) in lines.iter().filter(|(_, l)| *l < 0.15 * length) {
            let tag = format!("tag-{k}");
            v.sketch.items.retain(|i| i.id() != Some(tag.as_str()));
        }
    }
    v
}

/// The most loaded drag line along its own length: the diaphragm pushes at
/// R/L, the walls hold it, and the axial force between is the drag.
pub fn drag_line(r: &WoodDiaphragmResult) -> Option<FreeBody> {
    let d = &r.drag_body;
    let walls: f64 = d.walls.iter().map(|w| w.1).sum();
    if walls <= 0.0 || d.length_ft <= 0.0 || d.reaction_lb <= 0.0 {
        return None;
    }
    let mut b = FreeBody::new("fbd-drag", format!("Free body along line {}, {}: drag force", d.label, d.combo));
    b.node("A", [0.0, 0.0]);
    b.node("B", [d.length_ft, 0.0]);
    b.member("m", "A", "B", 0.03 * d.length_ft, Fill::Structure);
    let v = d.reaction_lb / d.length_ft;
    if b.line("m", 0.0, d.length_ft, v, v, [1.0, 0.0], "Diaphragm shear into the line, R / L", Role::Applied) {
        b.tag("v");
    }
    let w = d.reaction_lb / walls;
    for (y, l) in &d.walls {
        if b.line("m", *y, y + l, w, w, [-1.0, 0.0], format!("Shear wall {} to {} ft", num(*y), num(y + l)), Role::Reaction) {
            b.tag("wall");
        }
    }
    b.balanced = true;
    Some(b.with_diagrams("m", &[Diagram::Axial]))
}

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let Ok(i) = serde_json::from_value::<WoodDiaphragmInput>(input.clone()) else {
        return Work::from_result(&outcome.result);
    };
    // The free body is rebuilt with the run (it is not stored).
    let Ok(r) = evaluate(&i) else {
        return Work::from_result(&outcome.result);
    };
    let mut w = Work::of_steps(&r.steps);
    // The place already names its edition ("ASCE 7-22 2.4.1").
    for x in w.steps.iter_mut().flat_map(|s| &mut s.refs) {
        if let Some(rest) = x.strip_prefix("AWC NDS ") {
            *x = rest.to_string();
        }
    }
    // A check that does not apply still says why, in numbers.
    for s in w.steps.iter_mut().filter(|s| s.title.starts_with("Open-front") && s.subst.trim().is_empty()) {
        s.formula = "L′ ≤ 35 ft, and the L′/W′ limits, apply only when the diaphragm cantilevers past its last wall line".into();
        s.subst = "seismic cantilever L′ = 0 ft".into();
    }
    let v = views(&i);
    let find = |id: &str| v.iter().find(|x| x.id == id).cloned();
    let drawn = !r.free_body.stations.is_empty();
    for (n, t) in w.titles() {
        let add_view = |w: &mut Work, id: &str| {
            if let Some(x) = find(id) {
                w.add_view(&n, x);
            }
        };
        // Four steps for each opening, named by its number.
        if n.starts_with("7.") {
            let k = t.rsplit(' ').next().and_then(|k| k.parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
            if let Some(o) = r.openings.get(k) {
                w.add_view(&n, around::opening_view(&i, k, o));
                if t.starts_with("Strap") || t.starts_with("Corner straps") {
                    w.add_view(&n, around::fall_view(k, o));
                }
            }
            continue;
        }
        if t.starts_with("Diaphragm geometry") {
            add_view(&mut w, "plan");
            for id in ["wind", "seismic", "earth", "points"] {
                let has = match id {
                    "wind" => !i.wind.is_empty(),
                    "seismic" => !i.seismic.is_empty(),
                    "earth" => !i.earth.is_empty(),
                    _ => !i.point_loads.is_empty(),
                };
                if has {
                    add_view(&mut w, id);
                }
            }
        } else if t.starts_with("Load to the wall lines") {
            add_view(&mut w, "plan");
        } else if t.starts_with("Diaphragm aspect") || t.starts_with("Flexible or rigid") {
            add_view(&mut w, "plan");
            continue;
        } else if t == ses_calc::own::OWN_STEP {
            add_view(&mut w, "nailing");
            add_view(&mut w, "chords");
            continue;
        } else if t.starts_with("Nominal unit shear") {
            add_view(&mut w, "nailing");
            continue;
        } else if t.starts_with("Collector") || t.starts_with("Drag to wall") || t.starts_with("Sheathing nails into") {
            add_view(&mut w, "chords");
            if let Some(b) = drag_line(&r) {
                w.add_body(&n, b);
            }
            continue;
        } else if t.starts_with("Top plate splice") {
            add_view(&mut w, "joints");
            continue;
        } else if t.starts_with("Chord") {
            add_view(&mut w, "chords");
        } else if t.starts_with("Open-front") {
            add_view(&mut w, "openfront");
            continue;
        }
        if !drawn {
            add_view(&mut w, "plan");
            continue;
        }
        let which: &[Diagram] = if t.contains("unit shear") || t.starts_with("Collector") {
            &[Diagram::Shear]
        } else if t.starts_with("Load to") || t.starts_with("Diaphragm geometry") {
            &[]
        } else {
            &[Diagram::Shear, Diagram::Moment]
        };
        w.add_body(&n, body(&i, &r, which));
    }
    w.key = vec![
        ("Sheathing".into(), r.schedule.clone()),
        ("Plate splice".into(), format!("{} ({} lb, {})", r.joints.splice, num(r.joints.splice_lb.round()), r.joints.splice_from)),
        ("Drag to wall".into(), if r.joints.drag_lb > 0.0 { format!("{} on line {} ({} lb)", r.joints.drag, r.joints.drag_line, num(r.joints.drag_lb.round())) } else { r.joints.drag.clone() }),
        ("Chord force".into(), format!("±{} lb", num(r.chord_force_lb.round()))),
    ];
    w.key.extend(r.openings.iter().enumerate().map(|(k, o)| (format!("Opening {}", k + 1), around::words(o))));
    for f in &mut w.figures {
        if let Some(b) = f.body.as_ref().filter(|b| b.id != "fbd-drag") {
            f.view = uncrowd(f.view.clone(), b, i.length_ft);
        }
    }
    w.basis = opened::basis(&i);
    w.checks = opened::checks(&i, &r);
    w.passes_on = Some(opened::passes_on(&r));
    w.tables = opened::tables(&i, &r);
    w.second = opened::second(&i, &r);
    if drawn {
        // The detailed results explain the picture; the one page has no room.
        let mut b = body(&i, &r, &[Diagram::Shear, Diagram::Moment]);
        b.notes.clear();
        w.diagram = Some(uncrowd(b.view(), &b, i.length_ft));
    }
    w
}
