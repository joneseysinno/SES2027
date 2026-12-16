//! The detailed results of the special wall: every worked step with the
//! picture it works from (ADR 0078). A free body for each pier, the strain
//! and stress block behind each φMn, the interaction diagram the point sits
//! on, the edge stresses the boundary trigger reads, the strut-and-tie model
//! of each lintel, and the wall's own elevation, section and loads.
//!
//! Pictures are drawn in their own units (the wall in feet, diagrams in a
//! 20-wide box) with numbers in a key under the picture, so words never
//! crowd the lines.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, View};
use ses_calc::work::{StepFigure, Work};
use ses_concrete::wall::{BarAt, ConcreteSlice, bar_states, beta1, interaction, section_at};

use crate::shearwall::{ComboView, SegmentView, SpecialWallInput, SpecialWallResult, section_pieces};

const TEXT: f64 = 0.42;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn region(id: impl Into<String>, pts: Vec<[f64; 2]>, fill: Fill) -> Item {
    Item::Region { id: id.into(), points: pts, fill }
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn note(id: impl Into<String>, at: [f64; 2], text: impl Into<String>, anchor: Anchor) -> Item {
    sized(id, at, text, TEXT, anchor)
}

fn sized(id: impl Into<String>, at: [f64; 2], text: impl Into<String>, size: f64, anchor: Anchor) -> Item {
    Item::Note { id: id.into(), at, text: text.into(), size, anchor }
}

fn arrow(id: impl Into<String>, at: [f64; 2], dir: [f64; 2], text: impl Into<String>) -> Item {
    Item::Arrow { id: id.into(), at, dir, text: text.into(), input: None }
}

fn key(head: &[&str], rows: Vec<Vec<String>>) -> Item {
    Item::Key {
        id: "key".into(),
        head: head.iter().map(|s| s.to_string()).collect(),
        rows,
    }
}

fn view(id: impl Into<String>, title: impl Into<String>, items: Vec<Item>) -> View {
    View { id: id.into(), title: title.into(), sketch: Sketch { items, warnings: Vec::new() } }
}

fn k1(v: f64) -> String {
    format!("{v:.1}")
}

/// The steps of a run, each with its pictures, and the key results.
pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let mut w = Work::from_result(&outcome.result);
    let (Ok(i), Ok(r)) = (
        serde_json::from_value::<SpecialWallInput>(input.clone()),
        serde_json::from_value::<SpecialWallResult>(outcome.result.clone()),
    ) else {
        return w;
    };
    let designed = i.with_design(&r.design);
    let inputs = crate::describe::views(&designed);
    let results = crate::pictures::result_views(&i, &r);
    let find = |set: &[View], id: &str| set.iter().find(|v| v.id == id).cloned();
    let pieces = section_pieces(&i, &r);
    let lw = i.lw_ft * 12.0;

    let mut figs: Vec<StepFigure> = Vec::new();
    let mut add = |n: &str, v: Option<View>| {
        if let Some(v) = v {
            if let Some(f) = figs.iter_mut().find(|f| f.view.id == v.id && f.view.title == v.title) {
                f.steps.push(n.to_string());
            } else {
                figs.push(StepFigure { steps: vec![n.to_string()], view: v, body: None });
            }
        }
    };
    let materials = materials(&designed);
    let mut drawn_combo: Vec<(String, Vec<View>)> = Vec::new();

    for (k, s) in w.steps.iter().enumerate() {
        let n = s.number(k);
        let title = s.title.as_str();
        let head = title.split(" — ").next().unwrap_or(title);
        let combo_name = title.split(" — ").nth(1).unwrap_or("");
        let combo = r.combos.iter().find(|c| c.name == combo_name);
        if title == "Wall section" {
            add(&n, find(&inputs, "geometry"));
            add(&n, find(&inputs, "section"));
        } else if title == "Materials" {
            add(&n, Some(materials.clone()));
        } else if title == "Cover" || title.starts_with("Web reinforcement") {
            add(&n, find(&inputs, "section"));
            if title == "Cover" {
                add(&n, find(&results, "jamb-plan"));
            }
        } else if title.starts_with("Boundary zone extent") || title.starts_with("Development") {
            add(&n, find(&inputs, "boundary"));
        } else if title.starts_with("Loads and demands") {
            add(&n, find(&inputs, "fbd"));
            add(&n, Some(shear_moment(&i, &r)));
        } else if let Some(seg) = r.segments.iter().find(|g| g.role == "pier" && head == g.name) {
            let worst = r
                .segments
                .iter()
                .filter(|g| g.role == "pier" && g.name == seg.name)
                .max_by(|a, b| worst_of(a).total_cmp(&worst_of(b)))
                .unwrap_or(seg);
            add(&n, Some(pier_fbd(&i, worst)));
            add(&n, find(&results, "opening-forces"));
        } else if let Some(ix) = r.segments.iter().position(|g| g.role == "lintel" && head == g.name) {
            if title.ends_with("strut and nodes") || title.ends_with("class") || title.ends_with("lateral system") {
                add(&n, find(&results, &format!("stm-{ix}")));
            }
            if title.ends_with("anchorage") || title.ends_with("class") || title.ends_with("lateral system") {
                add(&n, find(&results, &format!("lintel-bars-{ix}")));
                add(&n, find(&results, &format!("lintel-section-{ix}")));
            }
        } else if let Some(c) = combo {
            let pics = match drawn_combo.iter().find(|(name, _)| name == &c.name) {
                Some((_, v)) => v.clone(),
                None => {
                    let v = combo_pictures(&designed, c, pieces.as_ref(), lw);
                    drawn_combo.push((c.name.clone(), v.clone()));
                    v
                }
            };
            let pick = |id: &str| pics.iter().find(|v| v.id.starts_with(id)).cloned();
            if head == "Flexure" {
                add(&n, pick("strain"));
                add(&n, pick("pm"));
            } else if head == "Axial" {
                add(&n, pick("pm"));
            } else if head == "Shear" {
                add(&n, find(&inputs, "fbd"));
                add(&n, find(&inputs, "section"));
            } else if head.starts_with("Boundary trigger, stress") {
                add(&n, pick("edge"));
            } else if head.starts_with("Boundary trigger") {
                add(&n, pick("strain"));
                add(&n, find(&inputs, "boundary"));
            } else {
                add(&n, find(&inputs, "boundary"));
                add(&n, find(&results, "jamb-plan"));
            }
        } else if r.point_loads.iter().any(|p| head == p.name || title.starts_with(&p.name)) {
            add(&n, find(&results, "opening-forces"));
        }
    }
    w.figures = figs;
    w.key = key_results(&i, &r);
    w
}

fn worst_of(s: &SegmentView) -> f64 {
    s.flexure_ratio.max(s.shear_ratio).max(s.axial_ratio)
}

/// The numbers the drawings take: bars, edge outcome, worst checks.
fn key_results(i: &SpecialWallInput, r: &SpecialWallResult) -> Vec<(String, String)> {
    let d = &r.design;
    let mut out = vec![
        ("Wall".into(), format!("{:.1} ft long × {:.1} ft high × {:.1} in", i.lw_ft, i.hw_ft, i.tw_in)),
        ("Concrete, steel".into(), format!("f′c = {:.0} psi, fy = {:.0} ksi", i.fc_psi, i.fy_psi / 1000.0)),
    ];
    if let Ok(v) = serde_json::to_value(d) {
        for (label, path) in [("Web, vertical", "/vertical"), ("Web, horizontal", "/horizontal"), ("End zones", "/ends")] {
            if let Some(t) = v.pointer(path).and_then(|x| x.as_str()) {
                out.push((label.into(), t.to_string()));
            }
        }
    }
    if let Some(c) = r.combos.iter().max_by(|a, b| a.flexure_ratio.total_cmp(&b.flexure_ratio)) {
        out.push((
            format!("Flexure ({})", c.name),
            format!("Mu = {:.1} kip-ft, φMn = {:.1} kip-ft", c.mu_kip_ft, c.phi_mn_kip_ft),
        ));
    }
    if let Some(c) = r.combos.iter().max_by(|a, b| a.shear_ratio.total_cmp(&b.shear_ratio)) {
        out.push((
            format!("Shear ({})", c.name),
            format!("Vu = {:.1} kip, φVn = {:.1} kip", c.vu_kips, c.phi_vn_kips),
        ));
    }
    for c in &r.combos {
        out.push((format!("Wall ends ({})", c.name), c.boundary_need.clone()));
    }
    for s in r.segments.iter().filter(|s| s.role == "lintel") {
        let what = match &s.stm {
            Some(_) => format!("{}, worst D/C {:.2}", s.shape, worst_of(s)),
            None => s.shape.clone(),
        };
        if !out.iter().any(|(k, _)| k == &s.name) {
            out.push((s.name.clone(), what));
        }
    }
    out.truncate(ses_calc::work::SUMMARY_KEY_ROWS);
    out
}

/// Stress–strain of the concrete (Whitney block) and the bars.
fn materials(i: &SpecialWallInput) -> View {
    let fc = i.fc_psi;
    let fy = i.fy_psi;
    let ey = fy / 29_000_000.0;
    let b1 = beta1(fc);
    // Concrete: x = strain × 2000 (0.003 → 6), y = stress / f′c × 4.
    let mut items = vec![
        line([0.0, 0.0], [7.0, 0.0], Stroke::Outline),
        line([0.0, 0.0], [0.0, 4.6], Stroke::Outline),
        note("cx", [7.0, -0.6], "ε", Anchor::End),
        note("cy", [0.2, 4.7], "σc", Anchor::Start),
    ];
    let mut prev = [0.0, 0.0];
    for k in 1..=24 {
        let e = 0.003 * k as f64 / 24.0;
        let e0 = 0.002;
        let s = if e <= e0 { 2.0 * e / e0 - (e / e0).powi(2) } else { 1.0 };
        let p = [e * 2000.0, s * 4.0];
        items.push(line(prev, p, Stroke::Outline));
        prev = p;
    }
    items.push(region("block", rect(6.0 * (1.0 - b1), 0.0, 6.0, 0.85 * 4.0), Fill::Diagram));
    items.push(note("b1", [3.0, 3.6], format!("0.85 f′c over β1 c = {b1:.2} c"), Anchor::Middle));
    items.push(note("cu", [6.0, -0.6], "εcu = 0.003", Anchor::Middle));
    // Steel: right box from x = 10.
    let x0 = 10.0;
    let sx = |e: f64| x0 + e / 0.01 * 8.0;
    items.push(line([x0, 0.0], [x0 + 9.0, 0.0], Stroke::Outline));
    items.push(line([x0, 0.0], [x0, 4.6], Stroke::Outline));
    items.push(line([x0, 0.0], [sx(ey), 4.0], Stroke::Rebar));
    items.push(line([sx(ey), 4.0], [sx(0.01), 4.0], Stroke::Rebar));
    items.push(note("sy", [x0 + 0.2, 4.7], "fs", Anchor::Start));
    items.push(note("ey", [sx(ey), -0.6], format!("εy = {ey:.5}"), Anchor::Middle));
    items.push(note("fy", [sx(0.006), 4.3], format!("fy = {:.0} ksi", fy / 1000.0), Anchor::Middle));
    items.push(key(
        &["Material", "Value"],
        vec![
            vec!["f′c".into(), format!("{fc:.0} psi")],
            vec!["β1 (Table 22.2.2.4.3)".into(), format!("{b1:.3}")],
            vec!["Es".into(), "29,000,000 psi".into()],
            vec!["fy".into(), format!("{fy:.0} psi")],
            vec!["εy = fy / Es".into(), format!("{ey:.5}")],
            vec!["φ tension-controlled at εt ≥ εy + 0.003".into(), format!("{:.5}", ey + 0.003)],
        ],
    ));
    view("materials", "Concrete and steel stress–strain", items)
}

/// Shear and moment up the wall, from the free body.
fn shear_moment(i: &SpecialWallInput, r: &SpecialWallResult) -> View {
    let h = i.hw_ft;
    let vmax = r.cases.iter().map(|c| c.vu_kips).fold(0.0, f64::max).max(1e-6);
    let mmax = r.cases.iter().map(|c| c.mu_kip_ft).fold(0.0, f64::max).max(1e-6);
    let w = 6.0;
    let mut items = vec![
        line([0.0, 0.0], [0.0, h], Stroke::Outline),
        line([w + 2.0, 0.0], [w + 2.0, h], Stroke::Outline),
        note("vt", [w / 2.0, h + 0.8], "Shear V", Anchor::Middle),
        note("mt", [w + 2.0 + w / 2.0, h + 0.8], "Moment M", Anchor::Middle),
    ];
    let mut rows = Vec::new();
    if let Some(c) = r.cases.iter().max_by(|a, b| a.mu_kip_ft.total_cmp(&b.mu_kip_ft)) {
        // Each load at its height (the seismic weight at the wall's
        // centroid): V steps, M is linear between loads.
        let mut pts: Vec<(f64, f64)> = c.forces.iter().map(|f| (f.height_ft, f.kips)).collect();
        if c.cs_w_kips.abs() > 1e-9 {
            pts.push((r.y_cg_ft, c.cs_w_kips));
        }
        pts.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut v = 0.0;
        let mut m = 0.0;
        let mut y_prev = h;
        let mut vline = vec![[0.0, h]];
        let mut mline = vec![[w + 2.0, h]];
        for (y, f) in pts.iter().chain(std::iter::once(&(0.0, 0.0))) {
            m += v * (y_prev - y);
            vline.push([v / vmax * w, *y]);
            mline.push([w + 2.0 + m / mmax * w, *y]);
            v += f;
            vline.push([v / vmax * w, *y]);
            y_prev = *y;
        }
        vline.push([0.0, 0.0]);
        mline.push([w + 2.0, 0.0]);
        items.push(region(format!("v-{}", c.name), vline.clone(), Fill::Diagram));
        items.push(region(format!("m-{}", c.name), mline.clone(), Fill::Diagram));
        rows.push(vec![format!("{} (drawn)", c.name), k1(c.vu_kips), k1(c.mu_kip_ft)]);
    }
    for c in &r.cases {
        if !rows.iter().any(|row| row[0].starts_with(&c.name)) {
            rows.push(vec![c.name.clone(), k1(c.vu_kips), k1(c.mu_kip_ft)]);
        }
    }
    items.push(note("base", [w / 2.0, -0.8], "base", Anchor::Middle));
    items.push(key(&["Case", "V at the check, kip", "M at the check, kip-ft"], rows));
    view("vm", "Shear and moment up the wall", items)
}

/// One pier cut free: shear at top and bottom, end moments, the couple's
/// axial force and gravity.
fn pier_fbd(i: &SpecialWallInput, s: &SegmentView) -> View {
    let l = s.x1_ft - s.x0_ft;
    let h = s.y1_ft - s.y0_ft;
    let (x0, y0) = (s.x0_ft, s.y0_ft);
    let m_bot = s.mu_kip_ft;
    let m_top = m_bot - s.vu_kips * h;
    let mut items = vec![
        region("pier", rect(x0, y0, x0 + l, y0 + h), Fill::Concrete),
        arrow("vt", [x0 + l, y0 + h], [1.0, 0.0], "V"),
        arrow("vb", [x0, y0], [-1.0, 0.0], "V"),
        sized("mt", [x0 + l * 0.3, y0 + h + 0.06 * l.max(h)], "M top", 0.05 * l.max(h), Anchor::Middle),
        sized("mb", [x0 + l / 2.0, y0 - 0.1 * l.max(h)], "M bottom", 0.05 * l.max(h), Anchor::Middle),
    ];
    if s.pu_kips.abs() > 1e-3 {
        let down = s.pu_kips > 0.0;
        items.push(arrow("p", [x0 + l / 2.0, y0 + h], [0.0, if down { -1.0 } else { 1.0 }], "P"));
    }
    if s.gravity_kips.abs() > 1e-3 {
        items.push(arrow("g", [x0 + l * 0.25, y0 + h], [0.0, -1.0], "G"));
    }
    let coupled = i.lintel_role == crate::shearwall::LintelRole::Coupling;
    let rows = vec![
        vec!["Case".into(), s.case.clone()],
        vec!["Length ℓ, height h".into(), format!("{:.2} ft, {:.2} ft", l, h)],
        vec!["V (top and bottom, opposite)".into(), format!("{:.2} kip", s.vu_kips)],
        vec!["M bottom".into(), format!("{:.1} kip-ft", m_bot)],
        vec![
            "M top = M bottom − V h".into(),
            format!(
                "{:.1} − {:.2} × {:.2} = {:.1} kip-ft{}",
                m_bot,
                s.vu_kips,
                h,
                m_top,
                if m_top < -1e-6 { " (other way: double curvature)" } else { "" }
            ),
        ],
        vec![
            "P from the couple".into(),
            if coupled { format!("{:+.2} kip (± with load direction)", s.pu_kips) } else { "none: lintels are for gravity only".into() },
        ],
        vec!["G, gravity on the pier".into(), format!("{:.2} kip most", s.gravity_kips)],
        vec!["τ = V/(tw ℓ)".into(), format!("{:.1} psi", s.shear_stress_psi)],
        vec!["σ = P/A ± M c/I".into(), format!("{:.0} to {:.0} psi", s.sigma_min_psi, s.sigma_max_psi)],
        vec!["Check: ΣM about the bottom".into(), format!("V h + M top − M bottom = {:.2}", s.vu_kips * h + m_top - m_bot)],
    ];
    items.push(key(&["Free body", "Value"], rows));
    view(format!("pier-{}", s.name), format!("{} — free body ({})", s.name, s.case), items)
}

/// The flexure step's strain diagram, the interaction diagram and the edge
/// stresses of one combination.
fn combo_pictures(
    i: &SpecialWallInput,
    c: &ComboView,
    pieces: Option<&(Vec<ConcreteSlice>, Vec<BarAt>)>,
    lw: f64,
) -> Vec<View> {
    let mut out = vec![edge_stress(i, c)];
    let Some((slices, bars)) = pieces else {
        return out;
    };
    let pu = c.pu_kips * 1000.0;
    let sec = section_at(lw, i.fc_psi, slices, bars, pu);
    let from_end = sec.from_end.equilibrated && sec.from_end.phi_mn_lb_in < sec.from_start.phi_mn_lb_in;
    let (d, sl, bs): (_, Vec<ConcreteSlice>, Vec<BarAt>) = if from_end {
        (
            sec.from_end,
            slices.iter().map(|s| ConcreteSlice { x0: lw - s.x1, x1: lw - s.x0, t: s.t }).collect(),
            bars.iter().map(|b| BarAt { x: lw - b.x, ..*b }).collect(),
        )
    } else {
        (sec.from_start, slices.clone(), bars.clone())
    };
    out.push(strain(i, c, &d, &bs, lw, from_end));
    out.push(pm(i, c, &sl, &bs));
    out
}

fn strain(
    i: &SpecialWallInput,
    c: &ComboView,
    d: &ses_concrete::wall::DirectionStrength,
    bars: &[BarAt],
    lw: f64,
    from_end: bool,
) -> View {
    // Wall drawn 20 wide; strains scaled so 0.003 is 2 tall.
    let sx = 20.0 / lw.max(1.0);
    let x = |v: f64| v * sx;
    let es = 2.0 / 0.003;
    let t = 1.2;
    let states = bar_states(d.c, bars);
    let mut items = vec![
        region("wall", rect(0.0, 0.0, 20.0, t), Fill::Concrete),
        // Strain line, compression up.
        line([0.0, t + 1.0], [20.0, t + 1.0], Stroke::Hidden),
    ];
    let e_end = if d.c > 1e-6 { 0.003 * (d.c - lw) / d.c } else { -0.003 };
    items.push(line([0.0, t + 1.0 + 2.0], [20.0, t + 1.0 + (e_end * es).max(-6.0)], Stroke::Outline));
    items.push(line([x(d.c), t + 0.2], [x(d.c), t + 3.4], Stroke::Hidden));
    items.push(note("c", [x(d.c) + 0.2, t + 0.5], format!("c = {:.1} in", d.c), Anchor::Start));
    items.push(note("ecu", [-0.2, t + 3.0], "εcu = 0.003", Anchor::End));
    // Stress block below the wall.
    items.push(region("block", rect(0.0, -1.6, x(d.a), -0.2), Fill::Diagram));
    items.push(note("a", [x(d.a) + 0.3, -1.0], format!("a = β1 c = {:.1} in, 0.85 f′c = {:.0} psi", d.a, 0.85 * i.fc_psi), Anchor::Start));
    let mut rows = Vec::new();
    for (k, b) in states.iter().enumerate() {
        items.push(Item::Region {
            id: format!("b{k}"),
            points: rect(x(b.x) - 0.12, t / 2.0 - 0.12, x(b.x) + 0.12, t / 2.0 + 0.12),
            fill: Fill::Structure,
        });
        let up = b.force < 0.0;
        if b.force.abs() > 1.0 {
            items.push(arrow(format!("f{k}"), [x(b.x), if up { t + 0.05 } else { -0.05 }], [0.0, if up { 1.0 } else { -1.0 }], format!("{}", k + 1)));
        }
        rows.push(vec![
            format!("{}", k + 1),
            format!("{:.1}", b.x),
            format!("{:.2}", b.area),
            format!("{:+.5}", b.strain),
            format!("{:+.1}", b.stress / 1000.0),
            format!("{:+.1}", b.force / 1000.0),
        ]);
    }
    rows.push(vec![
        "Σ".into(),
        String::new(),
        String::new(),
        format!("εt = {:.5}", d.eps_t),
        format!("φ = {:.2}", d.phi),
        format!("Pn = {:.1}, φPn = {:.1} = Pu", d.pn / 1000.0, d.phi * d.pn / 1000.0),
    ]);
    items.push(key(&["Bar", "x from the compression end, in", "As, in²", "ε (+ comp.)", "fs, ksi", "F, kip"], rows));
    let mut v = view(
        format!("strain-{}", c.name),
        format!(
            "{} — strain compatibility, drawn with the compression end ({} end of the wall) at the left (φMn = {:.1} kip-ft)",
            c.name,
            if from_end { "right" } else { "left" },
            d.phi_mn_lb_in / 12_000.0
        ),
        items,
    );
    v.sketch.warnings.push("Wall length to scale; thickness and strains exaggerated. Arrows: bar forces, up is tension.".into());
    v
}

fn pm(i: &SpecialWallInput, c: &ComboView, slices: &[ConcreteSlice], bars: &[BarAt]) -> View {
    let curve = interaction(i.fc_psi, slices, bars);
    let mmax = curve.iter().map(|p| p.0).fold(c.mu_kip_ft * 12_000.0, f64::max).max(1.0);
    let pmax = curve.iter().map(|p| p.1).fold(0.0, f64::max).max(1.0);
    let pmin = curve.iter().map(|p| p.1).fold(0.0, f64::min);
    let span = (pmax - pmin).max(1.0);
    let sx = |m: f64| m / mmax * 14.0;
    let sy = |p: f64| (p - pmin) / span * 12.0;
    let mut items = vec![
        line([0.0, sy(0.0)], [15.0, sy(0.0)], Stroke::Outline),
        line([0.0, 0.0], [0.0, 12.6], Stroke::Outline),
        note("mx", [15.0, sy(0.0) - 0.7], "φMn", Anchor::End),
        note("py", [0.3, 12.7], "φPn", Anchor::Start),
    ];
    for w in curve.windows(2) {
        items.push(line([sx(w[0].0), sy(w[0].1)], [sx(w[1].0), sy(w[1].1)], Stroke::Rebar));
    }
    let (mu, pu) = (c.mu_kip_ft * 12_000.0, c.pu_kips * 1000.0);
    items.push(Item::Region { id: "pt".into(), points: rect(sx(mu) - 0.2, sy(pu) - 0.2, sx(mu) + 0.2, sy(pu) + 0.2), fill: Fill::Structure });
    items.push(line([0.0, sy(pu)], [sx(c.phi_mn_kip_ft * 12_000.0), sy(pu)], Stroke::Hidden));
    items.push(note("u", [sx(mu) + 0.4, sy(pu) + 0.4], "(Mu, Pu)", Anchor::Start));
    items.push(key(
        &["Point", "Value"],
        vec![
            vec!["Pu".into(), format!("{:.1} kip", c.pu_kips)],
            vec!["Mu".into(), format!("{:.1} kip-ft", c.mu_kip_ft)],
            vec!["φMn where φPn = Pu (dashed line meets the curve)".into(), format!("{:.1} kip-ft", c.phi_mn_kip_ft)],
            vec!["φPn,max = 0.65 × 0.80 Po".into(), format!("{:.1} kip", c.phi_pn_max_kips)],
            vec!["Mu / φMn".into(), format!("{:.2}", c.flexure_ratio)],
        ],
    ));
    view(format!("pm-{}", c.name), format!("{} — design interaction diagram", c.name), items)
}

fn edge_stress(i: &SpecialWallInput, c: &ComboView) -> View {
    let lw = i.lw_ft * 12.0;
    let a = lw * i.tw_in;
    let s = i.tw_in * lw * lw / 6.0;
    let p = c.pu_kips * 1000.0 / a.max(1e-9);
    let m = c.mu_kip_ft * 12_000.0 / s.max(1e-9);
    let (left, right) = (p + m, p - m);
    let lim = 0.2 * i.fc_psi;
    let top = left.abs().max(right.abs()).max(lim).max(1.0);
    let sy = |v: f64| v / top * 4.0;
    let mut items = vec![
        region("wall", rect(0.0, -0.6, 20.0, 0.0), Fill::Concrete),
        region("sigma", vec![[0.0, 0.0], [0.0, sy(left)], [20.0, sy(right)], [20.0, 0.0]], Fill::Diagram),
        line([0.0, sy(lim)], [20.0, sy(lim)], Stroke::Hidden),
        sized("lim", [20.2, sy(lim)], "0.2 f′c", 0.7, Anchor::Start),
        sized("l", [0.0, sy(left).max(0.0) + 0.5], format!("{left:.0} psi"), 0.7, Anchor::Start),
        sized("r", [20.0, sy(right).min(0.0) - 1.4], format!("{right:.0} psi"), 0.7, Anchor::End),
    ];
    items.push(key(
        &["Term", "Value"],
        vec![
            vec!["P/A = Pu / (ℓw tw)".into(), format!("{:.1} / ({:.0} × {:.1}) = {p:.0} psi", c.pu_kips * 1000.0, lw, i.tw_in)],
            vec!["M/S = Mu / (tw ℓw² / 6)".into(), format!("{:.0} / {:.0} = {m:.0} psi", c.mu_kip_ft * 12_000.0, s)],
            vec!["Edge compression σ = P/A + M/S".into(), format!("{:.0} psi", left.max(right))],
            vec!["Trigger 0.2 f′c (18.10.6.3)".into(), format!("{lim:.0} psi")],
            vec!["Boundary at the ends".into(), c.boundary_need.clone()],
        ],
    ));
    view(format!("edge-{}", c.name), format!("{} — gross-section stress along the wall", c.name), items)
}
