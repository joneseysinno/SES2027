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
use ses_wood::beam::{ComboCheck, WoodBeamInput, WoodBeamResult, combo_stations};

use super::describe::{self, diagrams, free_body, section};

fn n0(x: f64) -> String {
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

/// The method's steps in the shape every sheet shows.
pub fn work_steps(r: &WoodBeamResult) -> Vec<WorkStep> {
    r.steps
        .iter()
        .map(|s| WorkStep {
            title: s.title.clone(),
            formula: s.formula.clone(),
            subst: s.subst.clone(),
            result: s.result.clone(),
            refs: s.cites.iter().map(|c| format!("NDS 2024 {} — {}", c.loc, c.title)).collect(),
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
        "line_loads" => &["Uniform loads by case"],
        "combos" => &["Reactions,"],
        "factors" => &["Adjustment factors"],
        "shape" => &["Deflection"],
        _ => &[],
    }
}

/// The sheet's steps, drawn from the page graph (ADR 0107): one step per
/// compute node, its formula, numbers and result read from the node; a
/// sealed node's step is followed by the method's own steps that show its
/// inside.
pub fn page_steps(i: &WoodBeamInput, r: &WoodBeamResult) -> Vec<WorkStep> {
    let page = super::page::page_of(i, r);
    let rust = work_steps(r);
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
        for s in rust.iter().filter(|s| inside_of(&id).iter().any(|p| s.title.starts_with(p))) {
            j += 1;
            out.push(WorkStep { n: format!("{n}.{j}"), group: group.clone(), ..s.clone() });
        }
    }
    out
}

pub fn work_of(i: &WoodBeamInput, r: &WoodBeamResult) -> Work {
    let steps = page_steps(i, r);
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
                    add(&n, Some(fbd(c)));
                    add(&n, Some(shear_picture(i, r, c)));
                }
            }
            "Bearing" => {
                for (e, b) in r.bearings.iter().enumerate() {
                    add(&n, Some(bearing_picture(i, r, e, b)));
                }
            }
            "Deflection" => add(&n, find("deflected")),
            _ => {
                add(&n, find("elevation"));
                add(&n, Some(view("diagrams", "Shear, moment, and deflection", diagrams(i, Some(r)))));
            }
        }
    }

    let gov = combo(&r.governing_combo);
    let mut key = vec![("Section".to_string(), r.section.label.clone())];
    if let Some(c) = gov {
        key.push(("M max".into(), format!("{} ft·lb ({})", n0(c.m), c.name)));
    }
    for it in &r.items {
        key.push((it.name.clone(), format!("{:.0}% ({})", it.ratio * 100.0, it.combo)));
    }
    let left = r.reactions.iter().map(|x| format!("{} {}", short(&x.case), n0(x.left))).collect::<Vec<_>>().join(", ");
    let right = r.reactions.iter().map(|x| format!("{} {}", short(&x.case), n0(x.right))).collect::<Vec<_>>().join(", ");
    key.push(("Reactions left (service)".into(), format!("{left} lb")));
    key.push(("Reactions right (service)".into(), format!("{right} lb")));
    let g = &r.geometry;
    key.insert(1, ("Opening, beam length, span".into(), format!("opening {} · beam {} · span {:.2} ft", ses_wood::beam::ft_in(g.opening_ft), ses_wood::beam::ft_in(g.beam_length_ft), g.span_ft)));
    for b in &r.bearings {
        key.push((format!("End {} bears on", b.end), b.on.clone()));
    }
    Work { steps, figures: figs, key, ..Default::default() }
}

fn short(case: &str) -> &str {
    match case {
        "Dead" => "D",
        "Live" => "L",
        "Snow" => "S",
        "Roof live" => "Lr",
        other => other,
    }
}

/// The top (compression) edge in plan: braced along its length, or held
/// only at the points ℓu apart, with ℓe and what it gives.
fn stability(i: &WoodBeamInput, r: &WoodBeamResult) -> View {
    let l = r.geometry.span_ft.max(0.5);
    let s = l;
    let ts = 0.04 * s;
    let w = 0.04 * s;
    let mut items = vec![rect("top-edge", 0.0, 0.0, l, w, Fill::Structure)];
    let f = &r.factors;
    if i.unbraced_ft <= 0.0 {
        // Sheathing or joists along the length: a brace tick every foot or so.
        let ticks = (l / (l / 16.0).max(1.0)).round().max(4.0) as usize;
        for k in 0..=ticks {
            let x = l * k as f64 / ticks as f64;
            items.push(Item::Line { a: [x, w], b: [x, w + 0.05 * s], stroke: Stroke::Outline });
        }
        items.push(note("why", [l / 2.0, w + 0.10 * s], "top edge held along its length (joists, rafters or sheathing): CL = 1.0", ts, Anchor::Middle));
    } else {
        let lu = i.unbraced_ft.min(l);
        let mut x = 0.0;
        let mut k = 0;
        while x <= l + 1e-9 {
            items.push(Item::Region { id: format!("brace-{k}"), points: vec![[x, w], [x - 0.02 * s, w + 0.06 * s], [x + 0.02 * s, w + 0.06 * s]], fill: Fill::Concrete });
            x += lu;
            k += 1;
        }
        items.push(Item::Dim { id: "lu".into(), a: [0.0, w], b: [lu, w], offset: 0.12 * s, text: format!("ℓu = {:.2} ft", i.unbraced_ft), input: Some("/unbraced_ft".into()) });
        items.push(note("le", [l / 2.0, -0.08 * s], format!("ℓe = {:.1} in, RB = {:.2}, FbE = {} psi", f.le_in, f.rb, n0(f.fbe)), ts, Anchor::Middle));
    }
    items.push(note("plan", [0.0, -0.16 * s], "Plan of the compression edge", ts, Anchor::Start));
    view("stability", "Beam stability: the compression edge and its bracing", Sketch { items, warnings: Vec::new(), ..Default::default() })
}

/// The shear of the shear check's combination with the loads within d of
/// each support face left out, and the zones they are left out of.
fn shear_picture(i: &WoodBeamInput, r: &WoodBeamResult, c: &ComboCheck) -> View {
    let l = r.geometry.span_ft.max(0.5);
    let s = l;
    let ts = 0.05 * s;
    let dh = 0.16 * s;
    let all = combo_stations(i, r, c.k, true).unwrap_or_default();
    let cut = combo_stations(i, r, c.k, false).unwrap_or_default();
    let vmax = all.iter().chain(cut.iter()).map(|p| p.v.abs()).fold(0.0, f64::max).max(1.0);
    let mut items = vec![Item::Line { a: [0.0, 0.0], b: [l, 0.0], stroke: Stroke::Outline }];
    if !all.is_empty() {
        let mut poly = vec![[0.0, 0.0]];
        poly.extend(all.iter().map(|p| [p.x, dh * p.v / vmax]));
        poly.push([l, 0.0]);
        items.push(Item::Region { id: "v-all".into(), points: poly, fill: Fill::Diagram });
    }
    for w in cut.windows(2) {
        items.push(Item::Line { a: [w[0].x, dh * w[0].v / vmax], b: [w[1].x, dh * w[1].v / vmax], stroke: Stroke::Outline });
    }
    let a = (r.geometry.face_in[0].min(r.geometry.face_in[1]) + r.section.d) / 12.0;
    for (id, x0, x1) in [("end-left", 0.0, a.min(l / 2.0)), ("end-right", (l - a).max(l / 2.0), l)] {
        items.push(Item::Line { a: [x0, -1.15 * dh], b: [x0, 1.15 * dh], stroke: Stroke::Hidden });
        items.push(Item::Line { a: [x1, -1.15 * dh], b: [x1, 1.15 * dh], stroke: Stroke::Hidden });
        items.push(note(format!("{id}-t"), [(x0 + x1) / 2.0, -1.3 * dh], "≤ d", ts, Anchor::Middle));
    }
    items.push(Item::Dim { id: "a".into(), a: [0.0, -1.15 * dh], b: [a.min(l), -1.15 * dh], offset: -0.12 * s, text: format!("to the face + d = {:.2} ft", a), input: None });
    items.push(note("v", [l / 2.0, 1.35 * dh], format!("V = {} lb with the ends left out ({}); outline: V with every load", n0(c.v_design), c.name), ts, Anchor::Middle));
    view(format!("shear-{}", c.name), format!("Shear, {}: loads within d of the support face left out (NDS 3.4.3.1)", c.name), Sketch { items, warnings: Vec::new(), ..Default::default() })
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
    let mut items = vec![rect("beam-end", 0.0, 0.0, len, d, Fill::Structure)];
    let studs = r.geometry.studs[e];
    if i.ends()[e].on == ses_wood::beam::BearsOn::JackStuds && studs > 0 {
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
    let path = if e == 0 || i.same_ends { "/left" } else { "/right" };
    items.push(Item::Dim { id: "provided".into(), a: [0.0, -sh], b: [lb, -sh], offset: -0.25 * d, text: format!("ℓb = {:.2} in provided", lb), input: Some(format!("{path}/studs")) });
    items.push(Item::Arrow { id: "r".into(), at: [lb / 2.0, -sh - 0.55 * d], dir: [0.0, 0.5 * d], text: String::new(), input: None });
    items.push(note("r-t", [lb + 0.5 * ts, -sh - 0.6 * d], format!("R = {} lb ({})", n0(b.reaction), b.combo), ts, Anchor::Start));
    let what = if b.jacks > 0 { format!("{} ({} needed)", b.on, b.jacks) } else { b.on.clone() };
    items.push(note("what", [lb + 0.5 * ts, -0.5 * sh], what, ts, Anchor::Start));
    items.push(note("fc-beam", [(lb + len) / 2.0, 0.5 * d], format!("beam Fc⊥′ = {} psi", n0(b.fc_perp_beam)), ts, Anchor::Middle));
    items.push(note("fc-support", [lb + 0.5 * ts, -0.75 * sh], format!("support Fc⊥′ = {} psi", n0(b.fc_perp_support)), ts, Anchor::Start));
    let warnings = vec![format!("The softer governs: Fc⊥′ = {} psi.", n0(b.fc_perp))];
    view(format!("bearing-{}", b.end), format!("Bearing at end {}: ℓb needed = R / (Fc⊥′ · b)", b.end), Sketch { items, warnings, ..Default::default() })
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
