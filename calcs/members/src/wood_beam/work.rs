//! The detailed results of the wood beam (ADR 0078, AGENTS.md rule 19):
//! every worked step with the picture it works from. The section and its
//! plies, the tributary strips and the loads as entered, the free body of
//! the combination each check comes from, the moment and shear diagrams
//! with the shear check's left-out ends, the compression edge and its
//! bracing, the bearing at each end, and the deflected shape against the
//! limits.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, View};
use ses_calc::work::{StepFigure, Work, WorkStep};
use ses_wood::beam::{BearsOn, ComboCheck, WoodBeamInput, WoodBeamResult, combo_stations, shear_face_ft};

use super::describe::{self, diagrams, free_body, section, shear_body};

pub fn n0(x: f64) -> String {
    let r = x.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if r < 0 { format!("-{out}") } else { out }
}

fn view(id: impl Into<String>, title: impl Into<String>, sketch: Sketch) -> View {
    View { id: id.into(), title: title.into(), sketch }
}

fn note(id: impl Into<String>, at: [f64; 2], text: impl Into<String>, size: f64, anchor: Anchor) -> Item {
    Item::Note { id: id.into(), at, text: text.into(), size, anchor }
}

fn rect(id: impl Into<String>, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id: id.into(), points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

/// A citation as printed: the edition the value came from, which for LVL is
/// the maker's, and the place in it.
fn cited(c: &ses_wood::beam::Cite) -> String {
    let edition = ses_codes::combos::edition_id(&c.code).unwrap_or_else(|| c.code.clone());
    format!("{edition} {}", c.loc)
}

/// The method's steps in the shape every sheet shows.
pub fn work_steps(r: &WoodBeamResult) -> Vec<WorkStep> {
    r.steps
        .iter()
        .map(|s| WorkStep {
            title: s.title.clone(),
            formula: s.formula.clone(),
            subst: s.subst.clone(),
            result: s.result.clone(),
            refs: s.cites.iter().map(|c| format!("{} — {}", cited(c), c.title)).collect(),
            ..Default::default()
        })
        .collect()
}

/// The steps of a run, each with its pictures, and the key results.
pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let (Ok(i), Ok(r)) = (
        serde_json::from_value::<WoodBeamInput>(input.clone()),
        serde_json::from_value::<WoodBeamResult>(outcome.result.clone()),
    ) else {
        return Work::from_result(&outcome.result);
    };
    work_of(&i, &r)
}

/// The Rust steps that show the inside of a sealed node of the page (ADR
/// 0107): printed right under the node, numbered under it.
fn inside_of(node: &str) -> &'static [&'static str] {
    match node {
        "reactions_at" => &["Span and bearing"],
        "line_loads" => &["Uniform loads by case", "Tapered loads"],
        "combos" => &["Every load combination", "Reactions,", "Moment, ", "Design shear, "],
        "factors" => &["Values set by the engineer", "Adjustment factors"],
        "shape" => &["Deflection"],
        "wind" => &["Every wind combination", "Reactions with wind"],
        _ => &[],
    }
}

/// The sheet's steps, drawn from the page graph (ADR 0107): one step per
/// compute node, its formula, numbers and result read from the node; a
/// sealed node's step is followed by the method's own steps that show its
/// inside.
pub fn page_steps(i: &WoodBeamInput, r: &WoodBeamResult) -> Vec<WorkStep> {
    let mut rust = work_steps(r);
    rust.extend(super::opened::opened(i, r).steps);
    steps_from(&super::page::page_of(i, r), rust)
}

/// The steps of a page made from this check: the beam's own, or one a sheet
/// that runs on the beam's engine (the floor joist) adds its nodes to.
/// `rust` holds the steps that open the sealed ones.
pub fn steps_from(page: &ses_calc::page::Page, rust: Vec<WorkStep>) -> Vec<WorkStep> {
    let mut out = Vec::new();
    let ids: Vec<(String, bool)> = {
        // The page's steps come pod by pod in run order; recover which node
        // each one is, in the same order.
        let depth = page.depths();
        let mut v = Vec::new();
        for pod in &page.pods {
            let mut here: Vec<_> = page.computes.iter().filter(|c| c.pod == pod.id).collect();
            here.sort_by_key(|c| depth.get(&format!("@{}", c.id)).copied().unwrap_or(0));
            v.extend(here.into_iter().map(|c| (c.id.clone(), c.expr.is_none())));
        }
        v
    };
    for (step, (id, sealed)) in page.work_steps().into_iter().zip(ids) {
        let n = step.n.clone();
        let group = step.group.clone();
        out.push(step);
        if !sealed {
            continue;
        }
        let mut j = 0;
        // In the order `inside_of` names them.
        for s in inside_of(&id).iter().flat_map(|p| rust.iter().filter(move |s| s.title.starts_with(p))) {
            j += 1;
            out.push(WorkStep { n: format!("{n}.{j}"), group: group.clone(), ..s.clone() });
        }
    }
    out
}

pub fn work_of(i: &WoodBeamInput, r: &WoodBeamResult) -> Work {
    work_with(i, r, page_steps(i, r))
}

/// `steps` with the picture each works from, and the beam's key results.
pub fn work_with(i: &WoodBeamInput, r: &WoodBeamResult, steps: Vec<WorkStep>) -> Work {
    let inputs = describe::views(i);
    let find = |id: &str| inputs.iter().find(|v| v.id == id).cloned();
    let combo = |name: &str| r.combos.iter().find(|c| c.name == name);
    let mut figs: Vec<StepFigure> = Vec::new();
    let mut add = |n: &str, v: Option<View>| {
        let Some(v) = v else { return };
        if let Some(f) = figs.iter_mut().find(|f| f.view.id == v.id && f.view.title == v.title) {
            if !f.steps.iter().any(|s| s == n) {
                f.steps.push(n.to_string());
            }
        } else {
            figs.push(StepFigure { steps: vec![n.to_string()], view: v, body: None });
        }
    };
    let fbd = |c: &ComboCheck| view(format!("fbd-{}", c.name), format!("Free body, {} (factored)", c.name), free_body(i, r, c));

    let continuous = r.geometry.is_continuous();
    // Patterned loads sit on other spans for the shear than for the moment.
    let shear_fbd = |c: &ComboCheck| {
        if continuous && c.on_v != c.on {
            view(format!("fbd-v-{}", c.name), format!("Free body, {} (factored), loads placed for the shear", c.name), shear_body(i, r, c))
        } else {
            fbd(c)
        }
    };

    // Pictures by pod: every step of a pod shows the pictures it works
    // from (the place graph of the page is the sheet's layout).
    let cv = r.combos.iter().max_by(|a, b| a.shear_ratio.total_cmp(&b.shear_ratio));
    for (k, s) in steps.iter().enumerate() {
        let n = s.number(k);
        let t = s.title.as_str();
        let after = |p: &str| t.strip_prefix(p).map(str::trim);
        if let Some(name) = after("Reactions,") {
            add(&n, combo(name).map(fbd));
            continue;
        }
        if let Some(name) = after("Moment,") {
            add(&n, combo(name).map(fbd));
            add(&n, Some(view("diagrams", "Shear, moment, and deflection", diagrams(i, Some(r)))));
            continue;
        }
        if t.starts_with("Design shear,") {
            if let Some(c) = cv {
                add(&n, Some(shear_picture(i, r, c)));
            }
            continue;
        }
        match s.group.as_str() {
            "Span and bearing" => add(&n, find("supports")),
            "Section" => add(&n, Some(view("section", "Section", section(i, Some(r))))),
            "Loads" => {
                add(&n, find("elevation"));
                add(&n, combo(&r.governing_combo).map(fbd));
            }
            "Material" => add(&n, find("factors")),
            "Bending" => {
                add(&n, Some(stability(i, r)));
                add(&n, combo(&r.governing_combo).map(fbd));
                add(&n, Some(view("diagrams", "Shear, moment, and deflection", diagrams(i, Some(r)))));
            }
            "Shear" => {
                if let Some(c) = cv {
                    add(&n, Some(shear_fbd(c)));
                    add(&n, Some(shear_picture(i, r, c)));
                }
            }
            "Bearing" => {
                for (e, b) in r.bearings.iter().enumerate() {
                    add(&n, Some(bearing_picture(i, r, e, b)));
                }
            }
            "Deflection" => add(&n, find("deflected")),
            "Wind" => add(&n, find("elevation")),
            _ => {
                add(&n, find("elevation"));
                add(&n, Some(view("diagrams", "Shear, moment, and deflection", diagrams(i, Some(r)))));
            }
        }
    }

    let g = &r.geometry;
    let mut key = vec![
        ("Section".to_string(), r.section.label.clone()),
        (if continuous { "Spans and beam length" } else { "Opening, beam length, span" }.into(), describe::lengths_text(g)),
    ];
    if let Some(c) = combo(&r.governing_combo) {
        key.push(("Design moment".into(), format!("{} ft·lb at {:.2} ft ({})", n0(c.m), c.x_m, c.name)));
    }
    if let Some(c) = cv {
        key.push(("Design shear".into(), format!("{} lb ({})", n0(c.v_design), c.name)));
    }
    key.push(("S, I, weight".into(), format!("{:.1} in³, {:.1} in⁴, {:.1} plf", r.section.s, r.section.i, r.section.weight_plf)));
    for b in &r.bearings {
        let jacks = if b.jacks > 0 { format!(", {} jack stud(s) needed", b.jacks) } else { String::new() };
        key.push((
            format!("{} {} bears on", if continuous { "Support" } else { "End" }, b.end),
            format!("{}: {:.2} in needed of {:.2} in{jacks}", b.on, b.required_in, b.provided_in),
        ));
    }
    if let Some(w) = r.wind.as_ref().filter(|w| w.lifts()) {
        let ties: Vec<String> = g.names.iter().zip(&w.uplift).filter(|(_, u)| u.0 > 0.5).map(|(n, u)| format!("{} lb at {n}", n0(u.0))).collect();
        key.push(("Tie down for wind (ASD, net)".into(), ties.join(", ")));
    }
    // The tables go with the steps they open.
    let mut tables = super::opened::opened(i, r).tables;
    for (starts, t) in &mut tables {
        t.steps = steps.iter().enumerate().filter(|(_, s)| s.title.starts_with(starts.as_str())).map(|(k, s)| s.number(k)).collect();
    }
    Work {
        sections: Vec::new(),
        steps,
        figures: figs,
        key,
        tables: tables.into_iter().map(|t| t.1).filter(|t| !t.steps.is_empty()).collect(),
        basis: super::opened::basis(i),
        checks: super::opened::checks(i, r),
        passes_on: Some(super::opened::passes_on(r)),
        diagram: Some(view("diagrams", "Shear, moment, and deflection", diagrams(i, Some(r)))),
        second: super::opened::second(i, r),
    }
}

pub(super) fn short(case: &str) -> &str {
    match case {
        "Dead" => "D",
        "Live" => "L",
        "Snow" => "S",
        "Roof live" => "Lr",
        "Wind" => "W",
        other => other,
    }
}

/// The compression edge in plan: braced along its length, or held only at
/// the points ℓu apart, with ℓe and what it gives. A beam that runs over a
/// support has a second one: the bottom edge.
fn stability(i: &WoodBeamInput, r: &WoodBeamResult) -> View {
    let line = &r.geometry.line;
    let f = &r.factors;
    let mut items = Vec::new();
    edge_strip(&mut items, line, 0.0, "", i.unbraced_ft, "/unbraced_ft", (f.le_in, f.rb, f.fbe), "Plan of the compression edge", "top edge held along its length (joists, rafters or sheathing): CL = 1.0");
    if let Some(h) = f.hogging {
        let y = -0.42 * (line.end - line.start).max(0.5);
        edge_strip(&mut items, line, y, "-bottom", h.lu_ft, "/bottom_unbraced_ft", (h.le_in, h.rb, h.fbe), "Bottom edge, in compression over the supports", "bottom edge held along its length: CL = 1.0");
    }
    view("stability", "Beam stability: the compression edge and its bracing", Sketch { items, warnings: Vec::new(), ..Default::default() })
}

/// One edge of the beam in plan at height `y`; `tag` keeps item ids apart.
#[allow(clippy::too_many_arguments)]
fn edge_strip(items: &mut Vec<Item>, line: &ses_calc::continuous::Line, y: f64, tag: &str, lu_ft: f64, path: &str, (le, rb, fbe): (f64, f64, f64), title: &str, held: &str) {
    let (lo, hi) = (line.start, line.end.max(line.start + 0.5));
    let l = hi - lo;
    let s = l;
    let ts = 0.04 * s;
    let w = y + 0.04 * s;
    items.push(rect(format!("top-edge{tag}"), lo, y, hi, w, Fill::Structure));
    let mid = (lo + hi) / 2.0;
    if lu_ft <= 0.0 {
        // Sheathing or joists along the length: a brace tick every foot or so.
        let ticks = (l / (l / 16.0).max(1.0)).round().max(4.0) as usize;
        for k in 0..=ticks {
            let x = lo + l * k as f64 / ticks as f64;
            items.push(Item::Line { a: [x, w], b: [x, w + 0.05 * s], stroke: Stroke::Outline });
        }
        items.push(note(format!("why{tag}"), [mid, w + 0.10 * s], held, ts, Anchor::Middle));
    } else {
        let lu = lu_ft.min(l);
        let mut x = lo;
        let mut k = 0;
        while x <= hi + 1e-9 {
            items.push(Item::Region { id: format!("brace{tag}-{k}"), points: vec![[x, w], [x - 0.02 * s, w + 0.06 * s], [x + 0.02 * s, w + 0.06 * s]], fill: Fill::Concrete });
            x += lu;
            k += 1;
        }
        items.push(Item::Dim { id: format!("lu{tag}"), a: [lo, w], b: [lo + lu, w], offset: 0.12 * s, text: format!("ℓu = {lu_ft:.2} ft"), input: Some(path.into()) });
        items.push(note(format!("le{tag}"), [mid, y - 0.08 * s], format!("ℓe = {le:.1} in, RB = {rb:.2}, FbE = {} psi", n0(fbe)), ts, Anchor::Middle));
    }
    items.push(note(format!("plan{tag}"), [lo, y - 0.16 * s], title, ts, Anchor::Start));
}

/// The shear of the shear check's combination as the check counts it, with
/// uniform load within d of each support face left out and point loads
/// there reduced, and the zones where that is done.
fn shear_picture(i: &WoodBeamInput, r: &WoodBeamResult, c: &ComboCheck) -> View {
    let line = &r.geometry.line;
    let (lo, hi) = (line.start, line.end.max(line.start + 0.5));
    let s = hi - lo;
    let ts = 0.05 * s;
    let dh = 0.16 * s;
    let all = combo_stations(i, r, &ComboCheck { on: c.on_v.clone(), ..c.clone() }, false).unwrap_or_default();
    let cut = combo_stations(i, r, c, true).unwrap_or_default();
    let vmax = all.iter().chain(cut.iter()).map(|p| p.v.abs()).fold(0.0, f64::max).max(1.0);
    let mut items = vec![Item::Line { a: [lo, 0.0], b: [hi, 0.0], stroke: Stroke::Outline }];
    if !all.is_empty() {
        let mut poly = vec![[lo, 0.0]];
        poly.extend(all.iter().map(|p| [p.x, dh * p.v / vmax]));
        poly.push([hi, 0.0]);
        items.push(Item::Region { id: "v-all".into(), points: poly, fill: Fill::Diagram });
    }
    for w in cut.windows(2) {
        items.push(Item::Line { a: [w[0].x, dh * w[0].v / vmax], b: [w[1].x, dh * w[1].v / vmax], stroke: Stroke::Outline });
    }
    let a = shear_face_ft(&r.geometry) + r.section.d / 12.0;
    let held = |x: f64| line.supports.iter().any(|p| (p - x).abs() < 1e-9);
    for (k, seg) in line.segments().iter().enumerate() {
        let half = if held(seg.x0) && held(seg.x1) { seg.length() / 2.0 } else { seg.length() };
        for (at, x0, x1) in [("left", seg.x0, seg.x0 + a.min(half)), ("right", seg.x1 - a.min(half), seg.x1)] {
            if !held(if at == "left" { seg.x0 } else { seg.x1 }) {
                continue;
            }
            items.push(Item::Line { a: [x0, -1.15 * dh], b: [x0, 1.15 * dh], stroke: Stroke::Hidden });
            items.push(Item::Line { a: [x1, -1.15 * dh], b: [x1, 1.15 * dh], stroke: Stroke::Hidden });
            items.push(note(format!("end-{k}-{at}-t"), [(x0 + x1) / 2.0, -1.3 * dh], "≤ d", ts, Anchor::Middle));
        }
    }
    let from = line.supports.first().copied().unwrap_or(lo);
    items.push(Item::Dim { id: "a".into(), a: [from, -1.15 * dh], b: [from + a.min(s), -1.15 * dh], offset: -0.12 * s, text: format!("to the face + d = {a:.2} ft"), input: None });
    items.push(note("v", [(lo + hi) / 2.0, 1.35 * dh], format!("V = {} lb as counted by the check ({}); shaded: V with every load", n0(c.v_design), c.name), ts, Anchor::Middle));
    view(format!("shear-{}", c.name), format!("Shear, {}: uniform load within d of a support face left out, point loads there at x/d (NDS 3.4.3.1)", c.name), Sketch { items, warnings: Vec::new(), ..Default::default() })
}

/// One end of the beam on its support: the bearing provided, the length
/// the reaction needs on the softer of the beam and the support, and the
/// jack studs that give it.
fn bearing_picture(i: &WoodBeamInput, r: &WoodBeamResult, e: usize, b: &ses_wood::beam::Bearing) -> View {
    let d = r.section.d;
    let lb = b.provided_in.max(0.5);
    let len = (lb * 3.0).max(b.required_in * 1.5).max(d * 1.2);
    let ts = 0.08 * d.max(lb);
    let sh = 1.2 * d; // height of the support drawn
    // The beam stops at an end support, and runs on over any other.
    let (last, over) = (r.geometry.names.len() - 1, |ft: f64| ft > 0.0);
    let left = if e > 0 || over(i.overhang_left_ft) { lb - len } else { 0.0 };
    let right = if e == last && e > 0 && !over(i.overhang_right_ft) && r.geometry.is_continuous() { lb } else { len };
    let mut items = vec![rect("beam-end", if r.geometry.is_continuous() { left } else { 0.0 }, 0.0, right, d, Fill::Structure)];
    let studs = r.geometry.studs[e];
    let rows = i.in_order();
    let (row, on) = rows.get(e).map_or((0, BearsOn::Hard), |(row, s)| (*row, s.on));
    if on == BearsOn::JackStuds && studs > 0 {
        // The provided bearing, as the 1.5 in studs it is made of.
        let w = lb / studs as f64;
        for k in 0..studs as usize {
            let x0 = k as f64 * w;
            items.push(rect(format!("jack-{k}"), x0, -sh, x0 + w, 0.0, Fill::Structure));
        }
    } else {
        items.push(rect("support", 0.0, -sh, lb, 0.0, Fill::Concrete));
    }
    // The length the reaction needs, from the end of the beam.
    items.push(Item::Line { a: [b.required_in, -0.3 * sh], b: [b.required_in, 1.15 * d], stroke: Stroke::Hidden });
    items.push(note("req", [b.required_in + 0.3 * ts, 1.2 * d], format!("ℓb needed = {:.2} in", b.required_in), ts, Anchor::Start));
    let field = if on == BearsOn::JackStuds { "studs" } else { "length_in" };
    items.push(Item::Dim { id: "provided".into(), a: [0.0, -sh], b: [lb, -sh], offset: -0.25 * d, text: format!("ℓb = {:.2} in provided", lb), input: Some(format!("/supports/{row}/{field}")) });
    items.push(Item::Arrow { id: "r".into(), at: [lb / 2.0, -sh - 0.55 * d], dir: [0.0, 0.5 * d], text: String::new(), input: None });
    items.push(note("r-t", [lb + 0.5 * ts, -sh - 0.6 * d], format!("R = {} lb ({})", n0(b.reaction), b.combo), ts, Anchor::Start));
    let what = if b.jacks > 0 { format!("{} ({} needed)", b.on, b.jacks) } else { b.on.clone() };
    items.push(note("what", [lb + 0.5 * ts, -0.5 * sh], what, ts, Anchor::Start));
    items.push(note("fc-beam", [(lb + len) / 2.0, 0.5 * d], format!("beam Fc⊥′ = {} psi", n0(b.fc_perp_beam)), ts, Anchor::Middle));
    items.push(note("fc-support", [lb + 0.5 * ts, -0.75 * sh], format!("support Fc⊥′ = {} psi", n0(b.fc_perp_support)), ts, Anchor::Start));
    let warnings = vec![format!("The softer governs: Fc⊥′ = {} psi.", n0(b.fc_perp))];
    view(format!("bearing-{}", b.end), format!("Bearing at {}: ℓb needed = R / (Fc⊥′ · b)", b.end), Sketch { items, warnings, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood_beam::WoodBeamCalc;
    use ses_calc::Method;

    #[test]
    fn every_step_has_a_picture_and_numbers() {
        let mut i = WoodBeamInput::default();
        i.loads.push(ses_calc::loads::TypedLoad {
            label: "Roof".into(),
            width_ft: 12.0,
            cases: vec![ses_calc::loads::CaseAmount::new("dead", 15.0, "psf"), ses_calc::loads::CaseAmount::new("snow", 30.0, "psf")],
            ..Default::default()
        });
        i.loads.push(ses_calc::loads::TypedLoad {
            label: "Post".into(),
            x_ft: Some(4.0),
            cases: vec![ses_calc::loads::CaseAmount::new("dead", 800.0, "lb"), ses_calc::loads::CaseAmount::new("live", 1200.0, "lb")],
            ..Default::default()
        });
        i.unbraced_ft = 4.0;
        let v = serde_json::to_value(&i).unwrap();
        let out = WoodBeamCalc.evaluate(ses_calc::Inputs::new(&v, &Default::default())).unwrap();
        let w = WoodBeamCalc.work(&v, &out);
        assert!(w.steps.len() >= 9, "{:?}", w.steps.iter().map(|s| &s.title).collect::<Vec<_>>());
        assert!(w.bare_steps().is_empty(), "{:?}", w.bare_steps());
        assert!(w.incomplete_steps().is_empty(), "{:?}", w.incomplete_steps());
        assert!(w.orphan_figures().is_empty());
        assert!(!w.key.is_empty());
        for f in &w.figures {
            assert!(f.view.sketch.bounds().is_some(), "{} is empty", f.view.title);
        }
    }
}
