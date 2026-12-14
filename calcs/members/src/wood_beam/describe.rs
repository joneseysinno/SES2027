//! Inputs and pictures for the wood beam and header. One field per row;
//! member fields show for the member kind picked.

use serde_json::{Value, json};
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, View};
use ses_calc::units::Dim;
use ses_wood::beam::{MemberKind, WoodBeamInput, WoodBeamResult, check_beam, products};

pub const GOVERNING: &[&str] = &["Bending", "Shear", "Bearing", "Live deflection", "Total deflection"];

fn nds(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("nds-2024", loc, title)
}

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn ibc(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("ibc-2024", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn col(path: &str, label: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, "", Kind::number(dim, unit))
}

fn member_is(kinds: &[&str]) -> When {
    let v: Vec<Value> = kinds.iter().map(|k| json!(k)).collect();
    When::is("/member", &v)
}

pub fn schema() -> Schema {
    let sawn = member_is(&["sawn"]);
    let glulam = member_is(&["glulam"]);
    let scl = member_is(&["scl"]);
    let glulam_opts: Vec<(&str, &str)> = products::GLULAM.iter().map(|p| (p.key, p.label)).collect();
    let scl_opts: Vec<(&str, &str)> = products::SCL.iter().map(|p| (p.key, p.label)).collect();
    let point_cols = vec![
        InputSpec::new("/label", "Name", "", Kind::Text { multiline: false }),
        col("/x_ft", "x (ft)", "ft", Dim::Length),
        col("/dead", "D (lb)", "lb", Dim::Force),
        col("/live", "L (lb)", "lb", Dim::Force),
        col("/snow", "S (lb)", "lb", Dim::Force),
        col("/roof_live", "Lr (lb)", "lb", Dim::Force),
    ];
    let line_cols = vec![
        InputSpec::new("/label", "Name", "", Kind::Text { multiline: false }),
        col("/from_ft", "From (ft)", "ft", Dim::Length),
        col("/to_ft", "To (ft)", "ft", Dim::Length),
        col("/dead", "D (plf)", "plf", Dim::LineLoad),
        col("/live", "L (plf)", "plf", Dim::LineLoad),
        col("/snow", "S (plf)", "plf", Dim::LineLoad),
        col("/roof_live", "Lr (plf)", "plf", Dim::LineLoad),
    ];
    Schema {
        groups: vec![
            Group::new("span", "Span and supports").view("elevation").note(
                "Simple span, center to center of bearing. The picture shows the service loads by case and the reactions of the combination that governs bending.",
            ),
            Group::new("member", "Member").view("section").note(
                "Built-up 2x plies, glulam, or SCL. Glulam is from NDS Supplement Table 5A. SCL is a generic grade: the maker's evaluation report for the product specified governs.",
            ),
            Group::new("service", "Service conditions")
                .view("factors")
                .note("Dry service and normal temperatures unless marked. CD is applied per load combination, not chosen here."),
            Group::new("loads", "Tributary loads").view("tributary").note(
                "Service loads. Floor and roof widths are the strip each side carries to this beam (half the joist or rafter span each side). Roof width is the horizontal projection.",
            ),
            Group::new("points", "Point and partial loads").view("elevation").note(
                "Posts, girder trusses, or a load over part of the span. x is measured from the left support.",
            ),
            Group::new("deflection", "Deflection").view("deflected").note(
                "Transient is live, snow, or roof live (the largest of the combinations). IBC Table 1604.3: floors L/360 and L/240; roofs with no ceiling L/240 and L/180. Headers under brittle finishes often use L/600.",
            ),
        ],
        inputs: vec![
            num("/span_ft", "Span", "span", "ft", Dim::Length).symbol("L").sketch("span"),
            num("/bearing_in", "Bearing length each end", "span", "in", Dim::Length)
                .symbol("ℓb")
                .help("For a header, the width of the jack studs (1.5 in each).")
                .code(nds("3.10", "Design for bearing")),
            InputSpec::new(
                "/support",
                "Bearing on",
                "span",
                Kind::choice(&[
                    ("beam", "Steel, concrete, or a harder post (beam Fc⊥ only)"),
                    ("spf_studs", "SPF studs and plates"),
                    ("hem_fir_studs", "Hem-Fir studs and plates"),
                    ("df_studs", "DF-L studs and plates"),
                ]),
            )
            .help("The softer of the beam and its support governs bearing.")
            .drives(GOVERNING),
            num("/unbraced_ft", "Unbraced length of top edge", "span", "ft", Dim::Length)
                .symbol("ℓu")
                .help("Zero when joists, rafters, or sheathing brace the top edge along its length.")
                .code(nds("3.3.3", "Beam stability factor"))
                .code(nds("Table 3.3.3", "Effective length for bending members")),
            InputSpec::new(
                "/member",
                "Member",
                "member",
                Kind::choice(&[("sawn", "Sawn lumber (2x plies)"), ("glulam", "Glulam"), ("scl", "LVL, PSL, or LSL")]),
            )
            .drives(GOVERNING),
            num("/plies", "Plies", "member", "", Dim::Ratio).when(member_is(&["sawn", "scl"])),
            InputSpec::new(
                "/nominal",
                "Size",
                "member",
                Kind::choice(&[("N2x6", "2x6"), ("N2x8", "2x8"), ("N2x10", "2x10"), ("N2x12", "2x12")]),
            )
            .when(sawn.clone())
            .code(nds("Table 4A", "Size factor"))
            .drives(GOVERNING),
            InputSpec::new(
                "/species",
                "Species",
                "member",
                Kind::choice(&[("DougFirLarch", "Douglas Fir-Larch"), ("HemFir", "Hem-Fir"), ("Spf", "Spruce-Pine-Fir")]),
            )
            .when(sawn.clone())
            .drives(GOVERNING),
            InputSpec::new(
                "/grade",
                "Grade",
                "member",
                Kind::choice(&[("SelectStructural", "Select Structural"), ("No1", "No.1"), ("No2", "No.2")]),
            )
            .when(sawn.clone())
            .drives(GOVERNING),
            InputSpec::new("/glulam", "Combination", "member", Kind::choice(&glulam_opts))
                .when(glulam.clone())
                .code(nds("Table 5A", "Glulam reference values"))
                .drives(GOVERNING),
            num("/width_in", "Width", "member", "in", Dim::Length).symbol("b").when(glulam.clone()).sketch("b"),
            InputSpec::new("/scl", "Product", "member", Kind::choice(&scl_opts))
                .when(scl.clone())
                .code(nds("8.3.6", "Volume factor"))
                .drives(GOVERNING),
            num("/ply_width_in", "Ply width", "member", "in", Dim::Length)
                .when(scl.clone())
                .help("LVL 1.75 in; PSL 3.5, 5.25, or 7 in; LSL 1.75 or 3.5 in."),
            num("/depth_in", "Depth", "member", "in", Dim::Length)
                .symbol("d")
                .when(member_is(&["glulam", "scl"]))
                .sketch("d")
                .code(nds("5.3.6", "Volume factor")),
            InputSpec::new("/max_width_in", "Widest section that fits", "member", Kind::number(Dim::Length, "in"))
                .help("Sizing table only: 3.5 in for a 2x4 wall, 5.5 in for a 2x6 wall. Zero lists every width."),
            InputSpec::new("/wet", "Wet service", "service", Kind::Toggle)
                .help("Over 19% moisture in service (16% for glulam): exposed or in contact with concrete or soil.")
                .code(nds("Table 4A", "Wet service factor"))
                .code(nds("Table 5A", "Glulam wet service factor"))
                .drives(GOVERNING),
            InputSpec::new("/incised", "Incised (treated)", "service", Kind::Toggle)
                .when(sawn.clone())
                .code(nds("4.3.8", "Incising factor"))
                .drives(GOVERNING),
            InputSpec::new("/repetitive", "Plies share load (Cr)", "service", Kind::Toggle)
                .when(member_is(&["sawn", "scl"]))
                .help("Three or more plies in contact, fastened together. Off by default: many engineers do not take Cr for a built-up beam.")
                .code(nds("4.3.9", "Repetitive member factor"))
                .code(nds("8.3.7", "Repetitive member factor for SCL"))
                .drives(GOVERNING),
            num("/floor_trib_ft", "Floor width carried", "loads", "ft", Dim::Length).sketch("floor"),
            num("/floor_dead_psf", "Floor dead", "loads", "psf", Dim::Pressure).symbol("D"),
            num("/floor_live_psf", "Floor live", "loads", "psf", Dim::Pressure).symbol("L"),
            num("/roof_trib_ft", "Roof width carried", "loads", "ft", Dim::Length).sketch("roof"),
            num("/roof_dead_psf", "Roof dead", "loads", "psf", Dim::Pressure).symbol("D"),
            num("/roof_snow_psf", "Roof snow", "loads", "psf", Dim::Pressure).symbol("S"),
            num("/roof_live_psf", "Roof live", "loads", "psf", Dim::Pressure)
                .symbol("Lr")
                .code(asce("2.4.1", "Basic combinations")),
            num("/wall_plf", "Wall above (dead)", "loads", "plf", Dim::LineLoad),
            InputSpec::new("/self_weight", "Add beam weight", "loads", Kind::Toggle).drives(GOVERNING),
            InputSpec::new("/point_loads", "Point loads", "points", Kind::Table {
                columns: point_cols,
                blank: json!({ "label": "", "x_ft": 0.0, "dead": 0.0, "live": 0.0, "snow": 0.0, "roof_live": 0.0 }),
            })
            .drives(GOVERNING),
            InputSpec::new("/line_loads", "Partial line loads", "points", Kind::Table {
                columns: line_cols,
                blank: json!({ "label": "", "from_ft": 0.0, "to_ft": 0.0, "dead": 0.0, "live": 0.0, "snow": 0.0, "roof_live": 0.0 }),
            })
            .drives(GOVERNING),
            num("/live_limit", "Transient limit L/", "deflection", "", Dim::Ratio)
                .code(ibc("Table 1604.3", "Deflection limits")),
            num("/total_limit", "Total limit L/", "deflection", "", Dim::Ratio),
            InputSpec::new(
                "/total_basis",
                "Total deflection uses",
                "deflection",
                Kind::choice(&[
                    ("dead_plus_live", "D + transient"),
                    ("half_dead", "0.5D + transient (IBC 1604.3 note d, dry)"),
                    ("creep", "Kcr·D + transient (NDS 3.5.2 creep)"),
                ]),
            )
            .code(nds("3.5.2", "Long-term loading"))
            .drives(GOVERNING),
        ],
        sketch: false,
        layout: None,
    }
}

pub fn views(i: &WoodBeamInput) -> Vec<View> {
    let r = check_beam(i);
    vec![
        View { id: "elevation".into(), title: "Loads (service, by case) and reactions".into(), sketch: elevation(i, r.as_ref().ok()) },
        View { id: "section".into(), title: "Section".into(), sketch: section(i, r.as_ref().ok()) },
        View { id: "diagrams".into(), title: "Shear, moment, and deflection".into(), sketch: diagrams(i, r.as_ref().ok()) },
        View { id: "factors".into(), title: "Section and the adjustment factors applied".into(), sketch: factors(i, r.as_ref().ok()) },
        View { id: "tributary".into(), title: "Tributary strips (across the beam)".into(), sketch: tributary(i) },
        View { id: "deflected".into(), title: "Deflected shape against the limits".into(), sketch: deflected(i, r.as_ref().ok()) },
    ]
}

/// The section with the NDS factors this run applies, so a service switch
/// shows what it changed.
fn factors(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let mut sk = section(i, r);
    if let Some(r) = r {
        let f = &r.factors;
        let g = |x: f64| format!("{x:.3}");
        sk.items.push(Item::Key {
            id: "factors".into(),
            head: vec!["Factor".into(), "Fb".into(), "Fv".into(), "Fc⊥".into(), "E, Emin".into()],
            rows: vec![
                vec!["CM wet service".into(), g(f.cm_fb), g(f.cm_fv), g(f.cm_fc_perp), g(f.cm_e)],
                vec!["Ct temperature".into(), g(f.ct), g(f.ct), g(f.ct), g(f.ct)],
                vec!["Ci incising".into(), g(f.ci_fb), g(f.ci_fb), "1.000".into(), g(f.ci_e)],
                vec!["CF size / CV volume".into(), g(f.cf * f.cv), "—".into(), "—".into(), "—".into()],
                vec!["Cr repetitive".into(), g(f.cr), "—".into(), "—".into(), "—".into()],
            ],
        });
    }
    sk
}

/// Looking along the beam: the floor and roof strips it carries, and what
/// each surface load becomes per foot of beam.
fn tributary(i: &WoodBeamInput) -> Sketch {
    let fw = i.floor_trib_ft.max(0.0);
    let rw = i.roof_trib_ft.max(0.0);
    let s = fw.max(rw).max(4.0);
    let b = 0.04 * s;
    let d = 0.06 * s;
    let mut items = vec![rect("beam".into(), -b / 2.0, -d, b / 2.0, 0.0, Fill::Structure)];
    let y_floor = 0.0;
    let y_roof = 0.45 * s;
    if fw > 0.0 {
        items.push(rect("floor-strip".into(), -fw / 2.0, y_floor, fw / 2.0, y_floor + 0.025 * s, Fill::Diagram));
        items.push(Item::Dim {
            id: "floor".into(),
            a: [-fw / 2.0, y_floor],
            b: [fw / 2.0, y_floor],
            offset: 0.16 * s,
            text: format!("floor {} ft", trim(fw)),
            input: Some("/floor_trib_ft".into()),
        });
    }
    if rw > 0.0 {
        items.push(rect("roof-strip".into(), -rw / 2.0, y_roof, rw / 2.0, y_roof + 0.025 * s, Fill::Snow));
        items.push(line([0.0, 0.0], [0.0, y_roof], Stroke::Hidden));
        items.push(Item::Dim {
            id: "roof".into(),
            a: [-rw / 2.0, y_roof + 0.025 * s],
            b: [rw / 2.0, y_roof + 0.025 * s],
            offset: -0.1 * s,
            text: format!("roof {} ft (plan)", trim(rw)),
            input: Some("/roof_trib_ft".into()),
        });
    }
    let row = |name: &str, w: f64, psf: f64| vec![name.to_string(), trim(psf), trim(w), n0(w * psf)];
    let mut rows = Vec::new();
    if fw > 0.0 {
        rows.push(row("Floor dead", fw, i.floor_dead_psf));
        rows.push(row("Floor live", fw, i.floor_live_psf));
    }
    if rw > 0.0 {
        rows.push(row("Roof dead", rw, i.roof_dead_psf));
        rows.push(row("Roof snow", rw, i.roof_snow_psf));
        rows.push(row("Roof live", rw, i.roof_live_psf));
    }
    if i.wall_plf != 0.0 {
        rows.push(vec!["Wall above".into(), "—".into(), "—".into(), n0(i.wall_plf)]);
    }
    items.push(Item::Key {
        id: "strip-loads".into(),
        head: vec!["Load".into(), "psf".into(), "× width, ft".into(), "= plf".into()],
        rows,
    });
    let mut warnings = Vec::new();
    if fw == 0.0 && rw == 0.0 {
        warnings.push("No floor or roof strip: only the wall, point and partial loads act.".into());
    }
    Sketch { items, warnings }
}

/// The total deflected shape, exaggerated, with the two limits.
fn deflected(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let l = i.span_ft.max(0.5);
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the deflection.".into()] };
    };
    let dfl = &r.deflection;
    let peak = dfl.shape.iter().map(|p| p.1.abs()).fold(0.0, f64::max).max(1e-9);
    let k = 0.12 * l / peak;
    let mut items = vec![
        line([0.0, 0.0], [l, 0.0], Stroke::Hidden),
        Item::Region { id: "support-left".into(), points: vec![[0.0, 0.0], [-0.03 * l, -0.05 * l], [0.03 * l, -0.05 * l]], fill: Fill::Concrete },
        Item::Region { id: "support-right".into(), points: vec![[l, 0.0], [l - 0.03 * l, -0.05 * l], [l + 0.03 * l, -0.05 * l]], fill: Fill::Concrete },
    ];
    for w in dfl.shape.windows(2) {
        items.push(line([w[0].0, -w[0].1.abs() * k], [w[1].0, -w[1].1.abs() * k], Stroke::Outline));
    }
    let ts = 0.032 * l;
    items.push(note("total".into(), [l / 2.0, -0.12 * l - 2.2 * ts], format!("Δ total {:.3} in ≤ L/{} = {:.3} in", dfl.total_in, trim(i.total_limit), dfl.total_limit_in), ts, Anchor::Middle));
    items.push(note("live".into(), [l / 2.0, -0.12 * l - 3.6 * ts], format!("Δ transient {:.3} in ≤ L/{} = {:.3} in ({})", dfl.live_in, trim(i.live_limit), dfl.live_limit_in, dfl.live_combo), ts, Anchor::Middle));
    Sketch { items, warnings: vec!["Shape exaggerated.".into()] }
}

fn trim(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 { format!("{x:.0}") } else { format!("{x:.2}") }
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<WoodBeamInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&WoodBeamInput::default()),
    }
}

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

fn rect(id: String, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id, points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn note(id: String, at: [f64; 2], text: String, size: f64, anchor: Anchor) -> Item {
    Item::Note { id, at, text, size, anchor }
}

/// The beam, its loads stacked by case above it, and reactions below.
pub fn elevation(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let l = i.span_ft.max(0.5);
    let s = l;
    let depth_in = r.map(|r| r.section.d).unwrap_or(9.25);
    let h = (depth_in / 12.0).clamp(0.03 * s, 0.08 * s);
    let ts = 0.032 * s; // text size
    let mut items = vec![
        rect("member".into(), 0.0, 0.0, l, h, Fill::Structure),
        Item::Region { id: "support-left".into(), points: vec![[0.0, 0.0], [-0.03 * s, -0.05 * s], [0.03 * s, -0.05 * s]], fill: Fill::Concrete },
        Item::Region { id: "support-right".into(), points: vec![[l, 0.0], [l - 0.03 * s, -0.05 * s], [l + 0.03 * s, -0.05 * s]], fill: Fill::Concrete },
    ];
    // Uniform blocks by case, stacked.
    let uniform = r.map(|r| r.uniform).unwrap_or([0.0; 4]);
    let names = ["D", "L", "S", "Lr"];
    let wmax = uniform.iter().copied().fold(0.0, f64::max).max(1.0);
    let mut y = h + 0.02 * s;
    for (k, w) in uniform.iter().enumerate() {
        if *w <= 0.0 {
            continue;
        }
        let bh = 0.03 * s + 0.07 * s * w / wmax;
        items.push(rect(format!("w-{k}"), 0.0, y, l, y + bh, Fill::Diagram));
        items.push(note(format!("wl-{k}"), [l + 0.02 * s, y + bh / 2.0], format!("{} {} plf", names[k], n0(*w)), ts, Anchor::Start));
        y += bh + 0.015 * s;
    }
    // Partial line loads, drawn over their extent above the uniform stack.
    for (n, ll) in i.line_loads.iter().enumerate() {
        let (a, b) = (ll.from_ft.min(ll.to_ft).clamp(0.0, l), ll.from_ft.max(ll.to_ft).clamp(0.0, l));
        if b <= a {
            continue;
        }
        let bh = 0.05 * s;
        items.push(rect(format!("line-{n}"), a, y, b, y + bh, Fill::Diagram));
        let tag = if ll.label.is_empty() { format!("W{}", n + 1) } else { ll.label.clone() };
        items.push(note(format!("linel-{n}"), [(a + b) / 2.0, y + bh + ts], tag, ts, Anchor::Middle));
        y += bh + 0.05 * s;
    }
    // Point loads as arrows onto the top of the stack, with a key below.
    let mut key = Vec::new();
    for (n, p) in i.point_loads.iter().enumerate() {
        let x = p.x_ft.clamp(0.0, l);
        let tag = if p.label.is_empty() { format!("P{}", n + 1) } else { p.label.clone() };
        items.push(Item::Arrow { id: format!("p-{n}"), at: [x, h], dir: [0.0, -(y - h + 0.08 * s)], text: tag.clone(), input: Some(format!("/point_loads/{n}/x_ft")) });
        key.push(vec![tag, format!("{:.2} ft", p.x_ft), n0(p.dead), n0(p.live), n0(p.snow), n0(p.roof_live)]);
    }
    // Reactions of the combination that governs bending.
    if let Some(r) = r
        && let Some(c) = r.combos.iter().find(|c| c.name == r.governing_combo)
    {
        for (id, x, v, anchor) in [("r-left", 0.0, c.r_left, Anchor::Start), ("r-right", l, c.r_right, Anchor::End)] {
            items.push(Item::Arrow { id: id.into(), at: [x, -0.05 * s], dir: [0.0, 0.10 * s], text: String::new(), input: None });
            items.push(note(format!("{id}-t"), [x, -0.19 * s], format!("{} lb", n0(v)), ts, anchor));
        }
        items.push(note("combo".into(), [l / 2.0, -0.19 * s], format!("reactions, {}", c.name), ts, Anchor::Middle));
    }
    items.push(Item::Dim { id: "span".into(), a: [0.0, -0.05 * s], b: [l, -0.05 * s], offset: -0.22 * s, text: format!("L = {l:.2} ft"), input: Some("/span_ft".into()) });
    if !key.is_empty() {
        items.push(Item::Key { id: "points".into(), head: vec!["".into(), "x".into(), "D lb".into(), "L lb".into(), "S lb".into(), "Lr lb".into()], rows: key });
    }
    Sketch { items, warnings: Vec::new() }
}

/// The cross-section: each ply drawn, with b and d.
pub fn section(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the section.".into()] };
    };
    let (b, d) = (r.section.b, r.section.d);
    let plies = match i.member {
        MemberKind::Glulam => 1,
        _ => i.plies.round().max(1.0) as usize,
    };
    let pw = b / plies as f64;
    let mut items: Vec<Item> = (0..plies)
        .map(|k| rect(format!("ply-{k}"), k as f64 * pw, 0.0, (k + 1) as f64 * pw, d, Fill::Structure))
        .collect();
    if i.member == MemberKind::Glulam {
        // Lamination lines every 1.5 in.
        let mut y = 1.5;
        while y < d - 0.1 {
            items.push(line([0.0, y], [b, y], Stroke::Hidden));
            y += 1.5;
        }
    }
    let ts = 0.06 * d.max(b);
    items.push(Item::Dim { id: "b".into(), a: [0.0, 0.0], b: [b, 0.0], offset: -0.12 * d, text: format!("b = {b:.3} in"), input: Some("/width_in".into()) });
    items.push(Item::Dim { id: "d".into(), a: [b, 0.0], b: [b, d], offset: -0.15 * d.max(b), text: format!("d = {d:.3} in"), input: Some("/depth_in".into()) });
    items.push(note("label".into(), [b / 2.0, d + 0.12 * d], r.section.label.clone(), ts, Anchor::Middle));
    Sketch { items, warnings: vec![] }
}

/// Shear and moment of the combination that governs bending, and the
/// deflected shape used for the total limit.
pub fn diagrams(_i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the diagrams.".into()] };
    };
    let st = &r.stations;
    let Some(last) = st.last() else {
        return Sketch::default();
    };
    let l = last.x.max(0.5);
    let s = l;
    let dh = 0.12 * s;
    let ts = 0.045 * s;
    let gap = 0.14 * s;
    let vmax = st.iter().map(|p| p.v.abs()).fold(0.0, f64::max);
    let mmax = st.iter().map(|p| p.m.abs()).fold(0.0, f64::max);
    let dmax = r.deflection.shape.iter().map(|p| p.1.abs()).fold(0.0, f64::max);
    let mut items = Vec::new();
    let rows: [(&str, f64, String); 3] = [
        ("V", 0.0, format!("V max = {} lb ({})", n0(vmax), r.governing_combo)),
        ("M", -(2.0 * dh + gap), format!("M max = {} ft·lb ({})", n0(mmax), r.governing_combo)),
        ("Δ", -(4.0 * dh + 2.0 * gap), format!("Δ total = {:.3} in (limit {:.3} in)", r.deflection.total_in, r.deflection.total_limit_in)),
    ];
    for (k, (name, base, text)) in rows.iter().enumerate() {
        items.push(line([0.0, *base], [l, *base], Stroke::Outline));
        let pts: Vec<[f64; 2]> = match k {
            0 if vmax > 0.0 => st.iter().map(|p| [p.x, base + dh * p.v / vmax]).collect(),
            1 if mmax > 0.0 => st.iter().map(|p| [p.x, base + dh * p.m / mmax]).collect(),
            2 if dmax > 0.0 => r.deflection.shape.iter().map(|p| [p.0, base - dh * p.1 / dmax]).collect(),
            _ => Vec::new(),
        };
        if !pts.is_empty() {
            let mut poly = vec![[pts[0][0], *base]];
            poly.extend(pts);
            poly.push([l, *base]);
            items.push(Item::Region { id: format!("{name}-diag"), points: poly, fill: Fill::Diagram });
        }
        items.push(note(format!("{name}-name"), [-0.04 * s, *base], (*name).into(), ts * 1.2, Anchor::End));
        items.push(note(format!("{name}-note"), [l / 2.0, base - dh - 0.06 * s], text.clone(), ts, Anchor::Middle));
    }
    Sketch { items, warnings: vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood_beam::WoodBeamCalc;
    use ses_calc::Method;

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let blank = serde_json::to_value(WoodBeamInput::default()).unwrap();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&WoodBeamInput::default());
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        for spec in &s.inputs {
            assert!(s.groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
            assert!(blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            if let Some(id) = &spec.sketch {
                let drawn = pictures.iter().any(|v| v.sketch.items.iter().any(|item| item.id() == Some(id.as_str())));
                assert!(drawn, "sketch {id} is not drawn");
            }
            for d in &spec.drives {
                assert!(GOVERNING.contains(&d.as_str()), "{d}");
            }
        }
        let out = WoodBeamCalc.evaluate(ses_calc::Inputs::new(&blank, &Default::default())).unwrap();
        let labels: Vec<_> = out.governing.iter().map(|g| g.label.clone()).collect();
        assert_eq!(labels, GOVERNING);
        for v in &pictures {
            assert!(v.sketch.bounds().is_some(), "{} is empty", v.id);
        }
    }

    #[test]
    fn choosing_a_psl_sets_its_ply() {
        let mut v = serde_json::to_value(WoodBeamInput::default()).unwrap();
        WoodBeamCalc.edit(&mut v, "/member", json!("scl"));
        WoodBeamCalc.edit(&mut v, "/scl", json!("psl-2.2e-2900"));
        let i: WoodBeamInput = serde_json::from_value(v).unwrap();
        assert_eq!((i.ply_width_in, i.plies), (3.5, 1.0));
    }
}
