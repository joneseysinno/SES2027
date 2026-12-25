//! The wind figures of ASCE 7, drawn for this building: Fig. 28.3-1 (the
//! envelope procedure's numbered surfaces, load cases A and B), Fig. 27.3-1
//! (the directional procedure's plan, elevation and Cp tables) and the wall
//! zones of Fig. 30.3-1. Each goes with its table of coefficients, this
//! building's own row last, so it can be laid beside the printed page.
//!
//! The drawings are our own, to the building's proportions, with the code's
//! numbering. Every number is read from the code library or the sheet.

use ses_calc::sketch::{Fill, Item, LoadKind, Sketch, Stroke, View};
use ses_calc::work::{StepTable, WorkSection};

use crate::frame::Frame;
use crate::geometry::{Axis, Block, RoofForm};
use crate::sheet::SheetPod;
use crate::site::DesignCriteria;
use crate::wind_building::{F, LEEWARD_AT, WINDWARD_AT, WindBuildingSheet, edge_width, fmt, interp, least_dimension, ridge_cp};
use crate::wind_cc::WindCcSheet;
use crate::wind_views::{cc_table, faces, porch, value};

type P3 = [f64; 3];
type P2 = [f64; 2];

fn label(id: &str, at: P2, text: impl Into<String>) -> Item {
    Item::Label { id: id.into(), at, text: text.into(), input: None }
}

fn table(title: String, head: Vec<String>, rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title, head, rows }
}

fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|s| s.to_string()).collect()
}

/// A coefficient as the code prints it.
fn coef(v: f64) -> String {
    format!("{v:.2}").replace('-', "−")
}

fn psf(v: Option<f64>) -> String {
    v.map_or("—".into(), |v| format!("{v:.1}").replace('-', "−"))
}

/// Seen from above one corner: u runs away to the right, v to the left.
fn on_page([u, v, z]: P3) -> P2 {
    [(u - v) * 0.866, (u + v) * 0.5 + z]
}

fn flat(points: &[P3]) -> Vec<P2> {
    points.iter().map(|p| on_page(*p)).collect()
}

/// Whether a face whose corners run counterclockwise from outside is seen.
fn seen(points: &[P2]) -> bool {
    let n = points.len();
    (0..n).map(|i| points[i][0] * points[(i + 1) % n][1] - points[(i + 1) % n][0] * points[i][1]).sum::<f64>() > 1e-6
}

fn middle(points: &[P2]) -> P2 {
    // Of the area, so a triangle's word is not in its point.
    let n = points.len();
    let (mut a, mut x, mut y) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (points[i], points[(i + 1) % n]);
        let c = p[0] * q[1] - q[0] * p[1];
        (a, x, y) = (a + c, x + (p[0] + q[0]) * c, y + (p[1] + q[1]) * c);
    }
    if a.abs() < 1e-9 { points[0] } else { [x / (3.0 * a), y / (3.0 * a)] }
}

/// The block as the figure stands it: `r` ft long across the numbered
/// slopes, `w` ft the other way, with the reference corner at 0, 0.
struct Solid {
    form: RoofForm,
    r: f64,
    w: f64,
    eave: f64,
    rise: f64,
}

impl Solid {
    fn top(&self, u: f64, v: f64) -> f64 {
        let half = self.w / 2.0;
        self.eave
            + match self.form {
                RoofForm::Flat => 0.0,
                RoofForm::Mono => self.rise * v / self.w,
                RoofForm::Gable => self.rise * v.min(self.w - v) / half,
                RoofForm::Hip => {
                    let m = self.r.min(self.w) / 2.0;
                    self.rise * u.min(self.r - u).min(v).min(self.w - v) / m
                }
            }
    }

    fn at(&self, u: f64, v: f64) -> P3 {
        [u, v, self.top(u, v)]
    }

    /// The near slope from `u0` to `u1`, or the far one.
    fn slope(&self, far: bool, u0: f64, u1: f64) -> Vec<P3> {
        let half = self.w / 2.0;
        let y = |v: f64| if far { self.w - v } else { v };
        let mut p = vec![self.at(u0, y(0.0)), self.at(u1, y(0.0))];
        if self.form == RoofForm::Hip {
            let m = self.r.min(self.w) / 2.0;
            // Up the hip, along the ridge (or to a point), down the hip.
            for u in [u1, self.r - m, m, u0] {
                let v = u.min(self.r - u).min(m);
                if v > 1e-9 && (u0..=u1).contains(&u) {
                    p.push(self.at(u, y(v)));
                }
            }
            p.dedup_by(|a, b| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9));
        } else {
            p.extend([self.at(u1, y(half)), self.at(u0, y(half))]);
        }
        if far {
            p.reverse();
        }
        p
    }

    /// The near end wall from `v0` to `v1`.
    fn end(&self, v0: f64, v1: f64) -> Vec<P3> {
        let mut p = vec![[0.0, v1, 0.0], [0.0, v0, 0.0], self.at(0.0, v0)];
        let half = self.w / 2.0;
        if v0 < half && half < v1 {
            p.push(self.at(0.0, half));
        }
        p.push(self.at(0.0, v1));
        p
    }
}

/// Fig. 28.3-1 for block `b`: its surfaces numbered as the code numbers
/// them. Case A is wind across the ridge, case B along it.
fn envelope_view(b: &Block, dir: &str, case: &str, a: f64, edition: &str) -> View {
    let (wall_b, along) = if dir == "ns" { (b.length, b.width) } else { (b.width, b.length) };
    let (r, w) = if case == "A" { (wall_b, along) } else { (along, wall_b) };
    let s = Solid { form: b.roof, r, w, eave: b.eave_ft, rise: b.rise_ft() };
    let e = (2.0 * a).min(r);
    let mut items = Vec::new();
    let mut loads = std::collections::BTreeMap::new();
    let mut face = |id: &str, pts: Vec<P3>, end: bool, word: &str| -> bool {
        let p = flat(&pts);
        if p.len() < 3 || !seen(&p) {
            return false;
        }
        let mid = middle(&p);
        items.push(Item::Region { id: id.into(), points: p, fill: if end { Fill::Diagram } else { Fill::Structure } });
        if !word.is_empty() {
            items.push(label(&format!("{id}-n"), mid, word));
        }
        true
    };
    // Far faces first, so near ones cover them.
    let hip = b.roof == RoofForm::Hip;
    let rest = r - e > 1e-6;
    let far = face("s3E", s.slope(true, 0.0, e), true, "3E") | (rest && face("s3", s.slope(true, e, r), false, "3"));
    if hip {
        let m = r.min(w) / 2.0;
        face("hip-end", vec![s.at(0.0, w), s.at(0.0, 0.0), s.at(m, m), s.at(m, w - m)], false, "");
    }
    face("s2E", s.slope(false, 0.0, e), true, "2E");
    if rest {
        face("s2", s.slope(false, e, r), false, "2");
    }
    let wall = |u0: f64, u1: f64| vec![[u0, 0.0, 0.0], [u1, 0.0, 0.0], s.at(u1, 0.0), s.at(u0, 0.0)];
    face("s1E", wall(0.0, e), true, "1E");
    if rest {
        face("s1", wall(e, r), false, "1");
    }
    let e5 = (2.0 * a).min(w);
    if case == "A" {
        face("end", s.end(0.0, w), false, "");
    } else {
        face("s5E", s.end(0.0, e5), true, "5E");
        if w - e5 > 1e-6 {
            face("s5", s.end(e5, w), false, "5");
        }
    }
    // The faces out of sight, named beside where they are.
    let big = r.max(w);
    items.push(label("s4", on_page([r * 0.55, w + big * 0.12, s.eave]), "4, 4E: far wall"));
    if !far {
        items.push(label("s3-far", on_page([r * 0.7, w * 0.8, s.eave + s.rise + big * 0.12]), "3, 3E: far slope"));
    }
    if case == "B" {
        items.push(label("s6", on_page([r + big * 0.14, -big * 0.05, s.eave * 0.4]), "6, 6E: far end"));
    }
    let corner = on_page([0.0, 0.0, 0.0]);
    items.push(label("corner", [corner[0] - big * 0.3, corner[1] - big * 0.04], "reference corner"));
    // Beyond the 2a dimension where the end strip takes most of the length.
    let gap = if e > r * 0.5 { 0.24 } else { 0.08 };
    let (head, tail) = if case == "A" { ([r * 0.6, -big * gap, 0.0], [r * 0.6, -big * (gap + 0.26), 0.0]) } else { ([-big * 0.08, w * 0.6, 0.0], [-big * 0.34, w * 0.6, 0.0]) };
    let (h, t) = (on_page(head), on_page(tail));
    items.push(Item::Arrow { id: "wind".into(), at: h, dir: [h[0] - t[0], h[1] - t[1]], text: "wind".into(), input: None });
    loads.insert("wind".to_string(), LoadKind::Wind);
    let near = |u: f64, v: f64| on_page([u, v, 0.0]);
    items.push(Item::Dim { id: "two-a".into(), a: near(0.0, 0.0), b: near(e, 0.0), offset: -big * 0.03, text: format!("2a = {} ft", fmt(2.0 * a)), input: None });
    let name = if dir == "ns" { "north-south" } else { "east-west" };
    View {
        id: format!("wind-envelope-{}-{dir}", b.id),
        title: format!("{}: {edition} Fig. 28.3-1, load case {case}, wind {name}", b.name),
        sketch: Sketch { items, loads, ..Default::default() },
    }
}

/// GCpf by surface: the figure's rows, this roof's, and the pressures.
fn envelope_table(b: &Block, pods: &[SheetPod], dir: &str, case: &str, frame: &Frame) -> Option<StepTable> {
    let (_, t) = frame.table(F, "Fig. 28.3-1")?;
    let zones: &[&str] = if case == "A" { &["1", "2", "3", "4", "1E", "2E", "3E", "4E"] } else { &["1", "2", "3", "4", "5", "6", "1E", "2E", "3E", "4E", "5E", "6E"] };
    let mut head = vec!["Surface".to_string()];
    head.extend(zones.iter().map(|z| z.to_string()));
    let mut rows: Vec<Vec<String>> = Vec::new();
    let theta = b.slope_deg();
    if case == "A" {
        let read = |th: &str| zones.iter().map(|z| t.value(&["A", th], &format!("z{z}")).map_or("—".into(), coef)).collect::<Vec<_>>();
        for (name, th) in [("GCpf, θ 0 to 5°", "5"), ("20°", "20"), ("30 to 45°", "30"), ("90°", "90")] {
            rows.push(std::iter::once(name.to_string()).chain(read(th)).collect());
        }
    }
    let of = |z: &&str| interp(frame, "Fig. 28.3-1", case, &format!("z{z}"), if case == "A" { theta } else { 0.0 });
    let own = if case == "A" { format!("This roof, {}°", fmt(theta)) } else { "GCpf, any θ".into() };
    rows.push(std::iter::once(own).chain(zones.iter().map(|z| of(z).map_or("—".into(), coef))).collect());
    let p = |z: &&str| value(pods, &format!("wind_building/{}/{dir}/z{z}", b.id));
    rows.push(std::iter::once("Outside, psf".to_string()).chain(zones.iter().map(|z| psf(p(z)))).collect());
    if let Some(pi) = value(pods, &format!("wind_building/{}/pi", b.id)) {
        for (name, s) in [("With +GCpi", -pi), ("With −GCpi", pi)] {
            rows.push(std::iter::once(name.to_string()).chain(zones.iter().map(|z| psf(p(z).map(|p| p + s)))).collect());
        }
    }
    Some(table(format!("GCpf and pressure by surface, load case {case} (+ pushes on the surface)"), head, rows))
}

/// Fig. 27.3-1's plan: which face is which, and what each takes.
fn directional_plan(b: &Block, pods: &[SheetPod], dir: &str, edition: &str) -> View {
    let (wall_b, along) = if dir == "ns" { (b.length, b.width) } else { (b.width, b.length) };
    let p = |k: &str| value(pods, &format!("wind_building/{}/{dir}/{k}", b.id));
    let big = wall_b.max(along);
    let reach = big * 0.13;
    let mut items = vec![Item::Region { id: "plan".into(), points: vec![[0.0, 0.0], [along, 0.0], [along, wall_b], [0.0, wall_b]], fill: Fill::Structure }];
    let across = (dir == "ns") == (b.ridge == Axis::X);
    match b.roof {
        RoofForm::Gable if across => items.push(Item::Line { a: [along / 2.0, 0.0], b: [along / 2.0, wall_b], stroke: Stroke::Hidden }),
        RoofForm::Gable => items.push(Item::Line { a: [0.0, wall_b / 2.0], b: [along, wall_b / 2.0], stroke: Stroke::Hidden }),
        _ => {}
    }
    let word = |name: &str, v: Option<f64>| format!("{name} {} psf", psf(v));
    items.push(Item::Arrow { id: "ww".into(), at: [0.0, wall_b * 0.5], dir: [reach, 0.0], text: word("windward", p("ww")), input: None });
    items.push(Item::Arrow { id: "lw".into(), at: [along + reach, wall_b * 0.5], dir: [reach, 0.0], text: word("leeward", p("lw")), input: None });
    items.push(Item::Arrow { id: "s1".into(), at: [along * 0.3, wall_b + reach], dir: [0.0, reach], text: word("side", p("sw")), input: None });
    items.push(Item::Arrow { id: "s2".into(), at: [along * 0.3, -reach], dir: [0.0, -reach], text: word("side", p("sw")), input: None });
    items.push(Item::Dim { id: "L".into(), a: [0.0, 0.0], b: [along, 0.0], offset: -big * 0.05, text: format!("L = {} ft", fmt(along)), input: None });
    items.push(Item::Dim { id: "B".into(), a: [along, 0.0], b: [along, wall_b], offset: -big * 0.05, text: format!("B = {} ft", fmt(wall_b)), input: None });
    let loads = ["ww", "lw", "s1", "s2"].map(|k| (k.to_string(), LoadKind::Wind)).into();
    let name = if dir == "ns" { "north-south" } else { "east-west" };
    View { id: format!("wind-plan-{}-{dir}", b.id), title: format!("{}: {edition} Fig. 27.3-1, plan, wind {name} (from the left)", b.name), sketch: Sketch { items, loads, ..Default::default() } }
}

/// Cp of the walls and of the roof as the figure tables them, this
/// building's numbers with them.
fn directional_tables(b: &Block, pods: &[SheetPod], dir: &str, frame: &Frame) -> Vec<StepTable> {
    let (wall_b, along) = if dir == "ns" { (b.length, b.width) } else { (b.width, b.length) };
    let v = |k: &str| value(pods, &format!("wind_building/{}/{k}", b.id));
    let p = |k: &str| v(&format!("{dir}/{k}"));
    let lb = along / wall_b;
    let cp = |row: &str, x: f64| interp(frame, "Fig. 27.3-1", row, "Cp", x);
    let show = |x: Option<f64>| x.map_or("—".into(), coef);
    let lee = |x: f64| show(cp("leeward_wall", x));
    let mut out = vec![table(
        "Wall pressure coefficients Cp".into(),
        words(&["Surface", "L/B", "Cp", "Use with", "p, psf"]),
        vec![
            vec!["Windward wall".into(), "all".into(), show(cp("windward_wall", 0.0)), "qz (taken at qh)".into(), psf(p("ww"))],
            vec!["Leeward wall".into(), "0 to 1".into(), lee(1.0), "qh".into(), String::new()],
            vec![String::new(), "2".into(), lee(2.0), "qh".into(), String::new()],
            vec![String::new(), "4 or more".into(), lee(4.0), "qh".into(), String::new()],
            vec![String::new(), format!("this one, {}", fmt(lb)), lee(lb), "qh".into(), psf(p("lw"))],
            vec!["Side walls".into(), "all".into(), show(cp("side_wall", 0.0)), "qh".into(), psf(p("sw"))],
        ],
    )];
    let Some(hl) = v("h").map(|h| h / along) else { return out };
    if p("r0").is_some() {
        let rows = [("0 to h/2", "roof_0_h2", "r0"), ("h/2 to h", "roof_h2_h", "r1"), ("h to 2h", "roof_h_2h", "r2"), ("beyond 2h", "roof_2h", "r3")]
            .into_iter()
            .map(|(name, row, key)| vec![name.into(), show(cp(row, 0.5)), show(cp(row, 1.0)), show(cp(row, hl)), psf(p(key))])
            .collect();
        out.push(table(
            "Roof Cp, wind along the ridge or slope under 10°, with qh (−0.18 is the other value everywhere)".into(),
            vec!["From the windward edge".into(), "h/L 0.5 or less".into(), "h/L 1.0 or more".into(), format!("This roof, h/L {}", fmt(hl)), "p, psf".into()],
            rows,
        ));
    } else if p("rl").is_some() {
        let mut head = vec!["h/L".to_string()];
        head.extend(WINDWARD_AT.iter().map(|a| format!("{a}°")));
        head.extend(LEEWARD_AT.iter().map(|a| format!("Lee {a}°{}", if *a == 20 { "+" } else { "" })));
        let both = |a: u32, x: f64| {
            let of = |o: &str| interp(frame, "Fig. 27.3-1", &format!("windward_{a}"), o, x);
            format!("{} / {}", show(of("Cp")), show(of("Cpalt")))
        };
        let rows = [("0.25 or less", 0.25), ("0.5", 0.5), ("1.0 or more", 1.0)]
            .into_iter()
            .map(|(name, x)| std::iter::once(name.to_string()).chain(WINDWARD_AT.iter().map(|a| both(*a, x))).chain(LEEWARD_AT.iter().map(|a| show(cp(&format!("leeward_{a}"), x)))).collect())
            .collect();
        out.push(table("Roof Cp, wind across the ridge, windward slope then leeward, with qh (0.00 is for interpolation; 0.01θ from 60°)".into(), head, rows));
        let own = ridge_cp(frame, hl, b.slope_deg());
        out.push(table(
            format!("This roof: θ {}°, h/L {}", fmt(b.slope_deg()), fmt(hl)),
            words(&["Slope", "Cp of the figure", "p used, psf"]),
            vec![
                vec!["Windward, pushing".into(), show(own.map(|r| r.push)), psf(p("rw"))],
                vec!["Windward, lifting".into(), show(own.map(|r| r.lift)), psf(p("rwn").or(p("rw")))],
                vec!["Leeward".into(), show(own.map(|r| r.leeward)), psf(p("rl"))],
            ],
        ));
    }
    out
}

/// The figures and tables of a wind sheet, each with the pod it belongs to.
pub fn wind_sections(method: &str, c: &DesignCriteria) -> Vec<WorkSection> {
    let frame = c.frame();
    match method {
        crate::WIND_BUILDING_ID => building_sections(c, &crate::wind_building(c, &frame), &frame),
        crate::WIND_CC_ID => cc_sections(c, &crate::wind_cc(c, &frame), &frame),
        _ => vec![],
    }
}

/// The MWFRS figures, one section per block and wind direction.
pub(crate) fn building_sections(c: &DesignCriteria, s: &WindBuildingSheet, frame: &Frame) -> Vec<WorkSection> {
    let edition = frame.edition_id(F);
    let mut out = Vec::new();
    for w in &s.blocks {
        let Some(b) = c.building.blocks.iter().find(|b| b.id == w.id) else { continue };
        if b.porch {
            let rows = ["up", "upE"]
                .iter()
                .filter_map(|k| s.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == format!("wind_building/{}/{k}", b.id)))
                .map(|l| vec![l.label.clone(), l.display(), l.source.clone()])
                .collect();
            out.push(WorkSection {
                pod: format!("porch-{}", b.id),
                title: format!("{}: open porch roof", b.name),
                views: vec![porch(b, value(&s.pods, &format!("wind_building/{}/up", b.id)))],
                tables: vec![table("Net uplift, positive up".into(), words(&["Where", "Net, psf", "From"]), rows)],
                ..Default::default()
            });
            continue;
        }
        let v = |k: &str| value(&s.pods, &format!("wind_building/{}/{k}", b.id));
        let a = edge_width(c, frame, least_dimension(c, b).0, w.h);
        for (dir, name) in [("ns", "north-south"), ("ew", "east-west")] {
            let case = if v(&format!("{dir}/z5")).is_some() { "B" } else { "A" };
            let elevation = faces(b, &s.pods, dir);
            let (how, first, tables) = if w.envelope {
                (format!("envelope, load case {case}"), envelope_view(b, dir, case, a, &edition), envelope_table(b, &s.pods, dir, case, frame).into_iter().collect())
            } else {
                ("directional".into(), directional_plan(b, &s.pods, dir, &edition), directional_tables(b, &s.pods, dir, frame))
            };
            let mut note = format!("h = {} ft, qh = {} psf, θ = {}°", fmt(w.h), fmt(w.qh), fmt(b.slope_deg()));
            if w.envelope {
                note += &format!(", a = {} ft", fmt(a));
            }
            if let (Some(pi), Some(shear), Some(line)) = (v("pi"), v(&format!("v_{dir}")), v(&format!("w_{dir}"))) {
                note += &format!(", pi = ±{} psf. V = {} kips, {} plf along the roof diaphragm.", fmt(pi), fmt(shear), fmt(line));
            }
            if w.envelope {
                note += " Each corner is taken in turn as the reference corner.";
            }
            out.push(WorkSection { pod: format!("faces-{}-{dir}", b.id), title: format!("{}: wind {name}, {how}", b.name), note, views: std::iter::once(first).chain(elevation).collect(), tables });
        }
    }
    out
}

/// Fig. 30.3-1's wall zones on the block's long wall.
pub(crate) fn wall_zones(b: &Block, a: f64, edition: &str) -> View {
    let (len, e) = (b.length.max(b.width), b.eave_ft);
    let a5 = a.min(len / 2.0);
    let rect = |x0: f64, x1: f64| vec![[x0, 0.0], [x1, 0.0], [x1, e], [x0, e]];
    let items = vec![
        Item::Region { id: "w4".into(), points: rect(a5, len - a5), fill: Fill::Structure },
        Item::Region { id: "w5a".into(), points: rect(0.0, a5), fill: Fill::Diagram },
        Item::Region { id: "w5b".into(), points: rect(len - a5, len), fill: Fill::Diagram },
        Item::Line { a: [-len * 0.05, 0.0], b: [len * 1.05, 0.0], stroke: Stroke::Ground },
        label("n4", [len / 2.0, e / 2.0], "4"),
        label("n5a", [a5 / 2.0, e / 2.0], "5"),
        label("n5b", [len - a5 / 2.0, e / 2.0], "5"),
        Item::Dim { id: "a".into(), a: [0.0, e], b: [a5, e], offset: e * 0.12, text: format!("a = {} ft", fmt(a)), input: None },
    ];
    View { id: format!("cc-walls-{}", b.id), title: format!("{}: {edition} Fig. 30.3-1, wall zones", b.name), sketch: Sketch { items, ..Default::default() } }
}

/// The C&C zones and pressures, one section per block.
pub(crate) fn cc_sections(c: &DesignCriteria, s: &WindCcSheet, frame: &Frame) -> Vec<WorkSection> {
    let edition = frame.edition_id(F);
    let mut out = Vec::new();
    for b in &c.building.blocks {
        let v = |k: &str| value(&s.pods, &format!("wind_cc/{}/{k}", b.id));
        let (Some(h), Some(qh)) = (v("h"), v("qh")) else { continue };
        // The sheet's tables with this block's rows only.
        let mut one = c.clone();
        one.building.blocks.retain(|x| x.id == b.id);
        one.wind_building.components.clear();
        let mut views = Vec::new();
        let mut note = format!("h = {} ft, qh = {} psf, θ = {}°", fmt(h), fmt(qh), fmt(b.slope_deg()));
        if b.porch {
            views.push(porch(b, v("roof_framing/1")));
        } else {
            let a = v("a").unwrap_or(3.0);
            note += &format!(", a = {} ft", fmt(a));
            views.extend(s.views.iter().filter(|x| x.id == format!("cc-zones-{}", b.id)).cloned());
            views.push(wall_zones(b, a, &edition));
        }
        out.push(WorkSection { pod: format!("cc-{}", b.id), title: format!("{}: zones and pressures", b.name), note, views, tables: cc_table(&one, s) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steep_far_slope_is_out_of_sight_and_still_named() {
        let mut b = Block { length: 40.0, width: 30.0, eave_ft: 10.0, roof: RoofForm::Gable, pitch: 14.0, ridge: Axis::X, ..Block::new("b1", "House") };
        let ids = |b: &Block, dir: &str, case: &str| envelope_view(b, dir, case, 4.0, "").sketch.items.iter().filter_map(|i| i.id().map(str::to_string)).collect::<Vec<_>>();
        let steep = ids(&b, "ns", "A");
        assert!(steep.contains(&"s3-far".into()) && !steep.contains(&"s3".into()), "{steep:?}");
        b.pitch = 3.0;
        let low = ids(&b, "ns", "A");
        assert!(low.contains(&"s3".into()) && !low.contains(&"s3-far".into()), "{low:?}");
        let along = ids(&b, "ew", "B");
        assert!(["s5", "s5E", "s6"].iter().all(|k| along.contains(&k.to_string())), "{along:?}");
    }
}
