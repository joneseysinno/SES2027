//! What the wood diaphragm's inputs are (the generated page builds itself
//! from this) and the pictures drawn in its pods: the plan, the free body
//! diagram of the governing combination, and the section of a soil-loaded
//! wall propped by the diaphragm.

use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Layout, Schema, SketchPlace, When};
use ses_calc::sketch::{Fill, Item, LoadKind, Sketch, Stroke, Unit, View};
use ses_calc::units::Dim;
use serde_json::{Value, json};
use ses_wood::diaphragm::{Distribution, WoodDiaphragmInput, evaluate};

const GOV: &[&str] = &["Diaphragm", "Sheathing", "Zone A", "Chord", "Collector", "Open front"];

/// The ratios each pod's inputs drive (see `governing`).
fn pod_ratios(group: &str) -> &'static [&'static str] {
    match group {
        "geometry" => &["Diaphragm", "Aspect", "Open front"],
        "sheathing" => &["Sheathing", "Zone A"],
        "framing" => &["Chord", "Collector"],
        "openfront" => &["Open front"],
        _ => &["Diaphragm", "Sheathing"],
    }
}

fn sdpws(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("sdpws-2021", loc, title)
}

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOV)
}

fn col(path: &str, label: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, "", Kind::number(dim, unit))
}

fn opt_col(path: &str, label: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(
        path,
        label,
        "",
        Kind::Number { dim, unit: unit.into(), min: None, max: None, optional: true },
    )
}

fn table(path: &str, label: &str, group: &str, columns: Vec<InputSpec>, blank: Value) -> InputSpec {
    InputSpec::new(path, label, group, Kind::Table { columns, blank }).drives(GOV)
}

fn rigid_or_envelope() -> When {
    When::is("/distribution", &[json!("rigid"), json!("envelope")])
}

pub fn schema() -> Schema {
    let groups = vec![
        Group::new("geometry", "Geometry").view("plan").note(
            "Plan of one load direction: the load acts across the depth W and travels along the length L to the wall lines. Swap L and W (and the wall lines) for the other direction.",
        ),
        Group::new("lines", "Wall lines").view("plan").note(
            "Three or more lines are fine. Shear walls name their line by its label, so a line can have several walls (or none: the full reaction then drags along the line into the chords).",
        ),
        Group::new("fbd", "Free body diagram and load sharing").view("fbd").note(
            "The governing combination: loads below, wall-line reactions above, then the shear V and moment M along the length (v = V/W, chord force T = M/W).",
        ),
        Group::new("wind", "Wind").view("wind").note(
            "Strength-level wind on the walls this diaphragm props: w = p × h. The sheet applies 0.6W.",
        ),
        Group::new("seismic", "Seismic").view("seismic").note(
            "Strength-level diaphragm force: w = Cp × (dead psf × W + wall plf). Cp is Fpx/wpx from the seismic sheet (between 0.2 and 0.4 SDS·Ie). The sheet applies 0.7E.",
        ),
        Group::new("earth", "Earth").view("earth").note(
            "Soil against a wall that spans from its base up to this diaphragm (a basement wall). The diaphragm takes the wall's top reaction. Leave γ at 0 and use the extra plf to enter a known top reaction (a retaining wall run).",
        ),
        Group::new("points", "Point loads").view("points").note(
            "Concentrated loads such as a drag strut or a cantilevered bay's reaction.",
        ),
        Group::new("sheathing", "Sheathing and nailing").view("nailing"),
        Group::new("framing", "Chords, collectors and framing").view("chords"),
        Group::new("openfront", "Open front and drift (seismic)").view("openfront").note(
            "Used when a wall line sits in from an end (an overhang carries seismic load) and to tell flexible from rigid.",
        ),
    ];

    let span_help = "Blank: the whole length.";
    let row = |help: &'static str| -> Vec<InputSpec> {
        vec![
            opt_col("/from_ft", "From x", "ft", Dim::Length).help(help),
            opt_col("/to_ft", "To x", "ft", Dim::Length).help(help),
        ]
    };

    let mut wind_cols = vec![
        col("/p_psf", "p (psf)", "psf", Dim::Pressure),
        col("/h_ft", "h (ft)", "ft", Dim::Length),
        col("/add_plf", "+ plf", "plf", Dim::LineLoad),
    ];
    wind_cols.extend(row(span_help));
    let mut seis_cols = vec![
        col("/coef", "Cp", "", Dim::Ratio),
        col("/dead_psf", "Dead (psf)", "psf", Dim::Pressure),
        col("/wall_plf", "Walls (plf)", "plf", Dim::LineLoad),
    ];
    seis_cols.extend(row(span_help));
    let mut earth_cols = vec![
        col("/gamma_pcf", "γ (pcf)", "pcf", Dim::UnitWeight),
        col("/h_ft", "Soil h (ft)", "ft", Dim::Length),
        col("/span_ft", "Wall L (ft)", "ft", Dim::Length),
        col("/q_psf", "q (psf)", "psf", Dim::Pressure),
        col("/add_plf", "+ plf", "plf", Dim::LineLoad),
    ];
    earth_cols.extend(row(span_help));

    let inputs = vec![
        // --- geometry -------------------------------------------------------
        num("/depth_ft", "Depth (between chords)", "geometry", "ft", Dim::Length)
            .symbol("W")
            .sketch("W")
            .help("Measured along the wall lines; the chords run along the length."),
        num("/length_ft", "Length (along the load)", "geometry", "ft", Dim::Length)
            .symbol("L")
            .sketch("L")
            .help("Overall length. Diaphragm beyond the first or last wall line is a cantilever."),
        table(
            "/openings",
            "Openings",
            "geometry",
            vec![
                col("/x_ft", "x (ft)", "ft", Dim::Length),
                col("/length_ft", "Along L (ft)", "ft", Dim::Length),
                col("/width_ft", "Across W (ft)", "ft", Dim::Length),
                col("/y_ft", "y (ft)", "ft", Dim::Length),
            ],
            json!({ "x_ft": 10.0, "length_ft": 8.0, "width_ft": 8.0, "y_ft": 0.0 }),
        )
        .help("Openings cut the net depth and put drag forces at their edges. They may not cross a wall line.")
        .advanced(),
        // --- wall lines -----------------------------------------------------
        table(
            "/wall_lines",
            "Wall lines",
            "lines",
            vec![
                InputSpec::new("/label", "Line", "", Kind::Text { multiline: false }),
                col("/x_ft", "x (ft)", "ft", Dim::Length),
                opt_col("/rigidity", "Rigidity", "", Dim::Ratio)
                    .help("Rigid only. Blank: the line's shear wall length."),
            ],
            json!({ "label": "", "x_ft": 0.0, "rigidity": null }),
        )
        .help("x from the left end. A blank line name takes A, B, C... in order.")
        .code(sdpws("4.2", "Wood-frame diaphragms")),
        table(
            "/wall_segments",
            "Shear walls",
            "lines",
            vec![
                InputSpec::new("/line", "On line", "", Kind::Text { multiline: false }),
                col("/y_ft", "From y (ft)", "ft", Dim::Length),
                col("/length_ft", "Length (ft)", "ft", Dim::Length),
            ],
            json!({ "line": "A", "y_ft": 0.0, "length_ft": 10.0 }),
        )
        .help("Where the walls sit on each line, from the bottom chord. Sets the collector force and, for rigid, the line's rigidity."),
        // --- distribution ---------------------------------------------------
        InputSpec::new(
            "/distribution",
            "Diaphragm is",
            "fbd",
            Kind::choice(&[
                ("flexible", "Flexible (tributary): usual for wood"),
                ("rigid", "Rigid (by rigidity, with torsion)"),
                ("envelope", "Envelope: design for both"),
            ]),
        )
        .help("Flexible: each bay is a simple span and a line takes the load either side of it. Rigid: lines share by rigidity, and the offset between the load and the centre of rigidity twists the diaphragm. Envelope takes the larger force everywhere, for when you are not sure.")
        .code(asce("12.3.1", "Diaphragm flexibility"))
        .drives(GOV),
        InputSpec::new("/accidental_torsion", "Add 5% accidental torsion to seismic", "fbd", Kind::Toggle)
            .when(rigid_or_envelope())
            .code(asce("12.8.4.2", "Accidental torsion"))
            .drives(GOV),
        // --- loads ----------------------------------------------------------
        table(
            "/wind",
            "Wind",
            "wind",
            wind_cols,
            json!({ "p_psf": 20.0, "h_ft": 5.0, "add_plf": 0.0, "from_ft": null, "to_ft": null }),
        )
        .help("p: net wall pressure (windward plus leeward), psf. h: wall height the diaphragm carries (half the story below, half above or to the parapet top), ft.")
        .code(asce("2.4.1", "Basic combinations")),
        table(
            "/seismic",
            "Seismic",
            "seismic",
            seis_cols,
            json!({ "coef": 0.2, "dead_psf": 15.0, "wall_plf": 0.0, "from_ft": null, "to_ft": null }),
        )
        .help("Walls (plf): weight of walls that move with this strip, per foot of length (usually half the height of walls above and below that run along the length).")
        .code(asce("12.10.1.1", "Diaphragm design forces"))
        .code(asce("2.4.5", "Basic combinations with seismic load effects")),
        table(
            "/earth",
            "Earth",
            "earth",
            earth_cols,
            json!({ "gamma_pcf": 60.0, "h_ft": 7.0, "span_ft": 9.0, "q_psf": 0.0, "add_plf": 0.0, "from_ft": null, "to_ft": null }),
        )
        .help("γ: equivalent fluid pressure (at rest, since the diaphragm stops the wall top from moving). Soil h: retained height above the wall's base support. Wall L: base support to this diaphragm. q: lateral pressure from surcharge. The top reaction is γh³/(6L) + qh²/(2L).")
        .code(asce("2.4.1", "Basic combinations")),
        InputSpec::new(
            "/earth_basis",
            "Earth allowable basis",
            "earth",
            Kind::choice(&[
                ("wind", "Wind basis: vn/2.0 × 0.9/1.6"),
                ("seismic", "Seismic basis: vn/2.8 × 0.9/1.6 (conservative)"),
            ]),
        )
        .help("SDPWS 4.1.4 gives the ASD factor for wind (2.0) and seismic (2.8) only; soil is your call. 0.9/1.6 moves the 10-minute table value to permanent duration (NDS Table 2.3.2).")
        .code(sdpws("4.1.4", "Shear capacity"))
        .drives(GOV),
        table(
            "/point_loads",
            "Point loads",
            "points",
            vec![
                InputSpec::new(
                    "/kind",
                    "Type",
                    "",
                    Kind::choice(&[("wind", "Wind"), ("seismic", "Seismic"), ("earth", "Earth")]),
                ),
                col("/p_lb", "P (lb)", "lb", Dim::Force),
                col("/x_ft", "x (ft)", "ft", Dim::Length),
            ],
            json!({ "kind": "wind", "p_lb": 1000.0, "x_ft": 0.0 }),
        ),
        // --- sheathing ------------------------------------------------------
        InputSpec::new(
            "/panel_grade",
            "Panel grade",
            "sheathing",
            Kind::choice(&[("structural_i", "Structural I"), ("rated_sheathing", "Rated Sheathing")]),
        )
        .drives(GOV),
        InputSpec::new("/panel_material", "Panel", "sheathing", Kind::choice(&[("osb", "OSB"), ("plywood", "Plywood")]))
            .drives(GOV),
        InputSpec::new(
            "/thickness",
            "Thickness",
            "sheathing",
            Kind::choice(&[("t3_8", "3/8 in"), ("t7_16", "7/16 in"), ("t15_32", "15/32 in"), ("t19_32", "19/32 in")]),
        )
        .drives(GOV),
        InputSpec::new("/nail", "Nail", "sheathing", Kind::choice(&[("n6d", "6d common"), ("n8d", "8d common"), ("n10d", "10d common")]))
            .drives(GOV),
        InputSpec::new("/blocked", "Blocked", "sheathing", Kind::Toggle)
            .code(sdpws("4.2.2", "Diaphragm aspect ratios"))
            .drives(GOV),
        InputSpec::new(
            "/panel_case",
            "Panel layout",
            "sheathing",
            Kind::choice(&[
                ("case1", "Case 1"),
                ("case2", "Case 2"),
                ("case3", "Case 3"),
                ("case4", "Case 4"),
                ("case5", "Case 5"),
                ("case6", "Case 6"),
            ]),
        )
        .help("Case 1: continuous panel joints parallel to the load are not present... see the SDPWS figure; unblocked capacity depends on it.")
        .drives(GOV),
        InputSpec::new(
            "/framing_face",
            "Framing width",
            "sheathing",
            Kind::choice(&[("two_inch", "2 in nominal"), ("three_inch", "3 in nominal")]),
        )
        .drives(GOV),
        InputSpec::new(
            "/zone_mode",
            "Nailing zones",
            "sheathing",
            Kind::choice(&[("uniform", "One schedule"), ("two_zone", "Two zones: A near the wall lines, B in the field")]),
        )
        .help("Two zones: dense nailing (Zone A) where the shear is high, next to the wall lines, and lighter nailing (Zone B) in the middle of each bay. Choosing it fills Zone B and the Zone A length the loads need.")
        .drives(GOV),
        InputSpec::new(
            "/boundary_spacing",
            "Boundary nailing (Zone A with two zones)",
            "sheathing",
            Kind::choice(&[("s6", "6 in"), ("s4", "4 in"), ("s2_5", "2-1/2 in"), ("s2", "2 in")]),
        )
        .help("Boundary and continuous panel edge nail spacing. With two zones this is Zone A, next to the wall lines. 2-1/2 in and 2 in need 3 in framing, which is set for you.")
        .drives(GOV),
        InputSpec::new(
            "/zone_b_spacing",
            "Zone B nailing (field)",
            "sheathing",
            Kind::choice(&[("s6", "6 in"), ("s4", "4 in"), ("s2_5", "2-1/2 in"), ("s2", "2 in")]),
        )
        .help("The lighter schedule away from the wall lines. It sets how long Zone A must be.")
        .when(When::is("/zone_mode", &[json!("two_zone")]))
        .drives(GOV),
        num("/zone_a_length_ft", "Zone A length from each wall line", "sheathing", "ft", Dim::Length)
            .help("Checked against the shear diagram: Zone A must reach every point where the shear is more than Zone B can carry.")
            .when(When::is("/zone_mode", &[json!("two_zone")])),
        InputSpec::new("/high_load", "High-load (two or three lines of nails)", "sheathing", Kind::Toggle)
            .advanced()
            .drives(GOV),
        // --- framing --------------------------------------------------------
        InputSpec::new(
            "/framing_species",
            "Species",
            "framing",
            Kind::choice(&[("DougFirLarch", "Douglas Fir-Larch"), ("Spf", "Spruce-Pine-Fir")]),
        )
        .drives(GOV),
        InputSpec::new(
            "/chord_nominal",
            "Chord and collector",
            "framing",
            Kind::choice(&[
                ("N2x4", "2x4"),
                ("N2x6", "2x6"),
                ("N2x8", "2x8"),
                ("N2x10", "2x10"),
                ("N2x12", "2x12"),
                ("N4x4", "4x4"),
            ]),
        )
        .drives(GOV),
        num("/omega0", "Collector overstrength", "framing", "", Dim::Ratio)
            .symbol("Ω0")
            .help("Use 1.0 where the light-frame exception applies.")
            .code(asce("12.10.2.1", "Collector elements requiring load combinations with overstrength")),
        num("/chord_hole_area_in2", "Bolt hole area in chord", "framing", "in2", Dim::Area).advanced(),
        // --- open front / drift ------------------------------------------------
        InputSpec::new(
            "/wall_deflection_in",
            "Average wall-line drift",
            "openfront",
            Kind::Number { dim: Dim::Length, unit: "in".into(), min: Some(0.0), max: None, optional: true },
        )
        .symbol("ADVE")
        .help("Average story drift of the wall lines under the same seismic load. Compared with the diaphragm's deflection to tell flexible from rigid.")
        .code(asce("12.3.1.3", "Calculated flexible diaphragm condition")),
        InputSpec::new("/torsionally_irregular", "Torsionally irregular", "openfront", Kind::Toggle).advanced(),
        InputSpec::new("/multi_story", "More than one story", "openfront", Kind::Toggle).advanced(),
        InputSpec::new(
            "/cd",
            "Deflection amplification",
            "openfront",
            Kind::Number { dim: Dim::Ratio, unit: String::new(), min: None, max: None, optional: true },
        )
        .symbol("Cd")
        .advanced(),
        InputSpec::new(
            "/ie",
            "Importance factor",
            "openfront",
            Kind::Number { dim: Dim::Ratio, unit: String::new(), min: None, max: None, optional: true },
        )
        .symbol("Ie")
        .advanced(),
        InputSpec::new(
            "/allowable_drift_in",
            "Allowable story drift",
            "openfront",
            Kind::Number { dim: Dim::Length, unit: "in".into(), min: None, max: None, optional: true },
        )
        .advanced(),
    ];
    // Each pod shows only the ratios its own inputs move, so the header of a
    // pod says what changing it does (nailing moves Sheathing and Zone A, not
    // Chord), and a narrow pod keeps its title readable.
    let mut inputs = inputs;
    for i in &mut inputs {
        if !i.drives.is_empty() {
            i.drives = pod_ratios(&i.group).iter().map(|s| s.to_string()).collect();
        }
    }

    Schema {
        one_picture: None,
        loads: Vec::new(),
        named_cells: Vec::new(),
        groups,
        inputs,
        sketch: true,
        layout: Some(Layout {
            columns: vec![
                vec!["geometry".into(), "lines".into(), "sheathing".into(), "framing".into()],
                vec!["fbd".into(), "wind".into(), "seismic".into(), "earth".into(), "points".into(), "openfront".into()],
            ],
            sketch: SketchPlace::Top,
        }),
    }
}

// ---- pictures -------------------------------------------------------------

fn n0(v: f64) -> String {
    let r = v.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if r < 0 { format!("−{out}") } else { out }
}

fn ft(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 { format!("{v:.0}'") } else { format!("{v:.1}'") }
}

fn rect(id: String, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id, points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn label(id: &str, at: [f64; 2], text: String, input: Option<String>) -> Item {
    Item::Label { id: id.into(), at, text, input }
}

/// The plan: outline, wall lines with their shear walls, openings, the load
/// direction and dimensions.
pub fn plan(i: &WoodDiaphragmInput) -> Sketch {
    let l = i.length_ft.max(1.0);
    let w = i.depth_ft.max(1.0);
    let s = l.max(w);
    let mut items = Vec::new();
    let mut warnings = Vec::new();
    for (a, b) in [([0.0, 0.0], [l, 0.0]), ([l, 0.0], [l, w]), ([l, w], [0.0, w]), ([0.0, w], [0.0, 0.0])] {
        items.push(line(a, b, Stroke::Outline));
    }
    items.push(label("chord-top", [l / 2.0, w - 0.04 * s], "chord".into(), None));
    items.push(label("chord-bot", [l / 2.0, 0.04 * s], "chord".into(), None));

    for (k, o) in i.openings.iter().enumerate() {
        let (x0, x1, y0, y1) = (o.x_ft, o.x_ft + o.length_ft, o.y_ft, o.y_ft + o.width_ft);
        for (a, b) in [([x0, y0], [x1, y0]), ([x1, y0], [x1, y1]), ([x1, y1], [x0, y1]), ([x0, y1], [x0, y0])] {
            items.push(line(a, b, Stroke::Hidden));
        }
        items.push(label(&format!("open{k}"), [(x0 + x1) / 2.0, (y0 + y1) / 2.0], "opening".into(), Some(format!("/openings/{k}/x_ft"))));
    }

    let labels = i.labels();
    let t = 0.012 * s;
    for (k, wl) in i.wall_lines.iter().enumerate() {
        let x = wl.x_ft;
        items.push(line([x, 0.0], [x, w], Stroke::Hidden));
        items.push(label(&format!("line{k}"), [x, w + 0.06 * s], labels[k].clone(), Some(format!("/wall_lines/{k}/x_ft"))));
    }
    for (k, seg) in i.wall_segments.iter().enumerate() {
        let Some(li) = labels.iter().position(|l| l == seg.line.trim()) else {
            warnings.push(format!("Shear wall {} names line \"{}\", which does not exist.", k + 1, seg.line));
            continue;
        };
        let x = i.wall_lines[li].x_ft;
        items.push(rect(format!("seg{k}"), x - t, seg.y_ft, x + t, seg.y_ft + seg.length_ft, Fill::Structure));
    }

    // Load direction: arrows into the bottom edge.
    for k in 0..5 {
        let x = l * (0.1 + 0.2 * k as f64);
        items.push(Item::Arrow {
            id: format!("load{k}"),
            at: [x, 0.0],
            dir: [0.0, 0.08 * s],
            text: if k == 0 { "load".into() } else { String::new() },
            input: None,
        });
    }

    // Dimensions below the arrows: chain between lines, then overall.
    let mut xs: Vec<(usize, f64)> = i.wall_lines.iter().map(|w| w.x_ft).enumerate().collect();
    xs.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut chain: Vec<(f64, Option<usize>)> = vec![(0.0, None)];
    chain.extend(xs.iter().map(|(k, x)| (*x, Some(*k))));
    chain.push((l, None));
    for (j, pair) in chain.windows(2).enumerate() {
        let (a, b) = (pair[0].0, pair[1].0);
        if b - a > 1e-6 {
            items.push(Item::Dim {
                id: format!("chain{j}"),
                a: [a, 0.0],
                b: [b, 0.0],
                offset: -0.16 * s,
                text: ft(b - a),
                input: pair[1].1.map(|k| format!("/wall_lines/{k}/x_ft")),
            });
        }
    }
    items.push(Item::Dim { id: "L".into(), a: [0.0, 0.0], b: [l, 0.0], offset: -0.26 * s, text: format!("L = {}", ft(l)), input: Some("/length_ft".into()) });
    items.push(Item::Dim { id: "W".into(), a: [0.0, w], b: [0.0, 0.0], offset: -0.06 * s, text: format!("W = {}", ft(w)), input: Some("/depth_ft".into()) });
    Sketch { items, warnings, ..Default::default() }
}

/// The free body of the governing combination, with V and M below.
pub fn free_body(i: &WoodDiaphragmInput) -> Sketch {
    let r = match evaluate(i) {
        Ok(r) => r,
        Err(e) => return Sketch { items: vec![], warnings: vec![format!("No free body: {e}")], ..Default::default() },
    };
    let fb = r.free_body;
    if fb.stations.is_empty() {
        return Sketch { items: vec![], warnings: vec!["Enter a load to draw the free body.".into()], ..Default::default() };
    }
    let l = i.length_ft.max(1.0);
    let s = l;
    let hs = (i.depth_ft).min(0.25 * l).max(0.08 * l);
    let mut items = Vec::new();
    for (a, b) in [([0.0, 0.0], [l, 0.0]), ([l, 0.0], [l, hs]), ([l, hs], [0.0, hs]), ([0.0, hs], [0.0, 0.0])] {
        items.push(line(a, b, Stroke::Outline));
    }
    items.push(label("title", [l / 2.0, hs + 0.30 * s], format!("{} ({})", fb.combo, fb.basis), None));

    // Net distributed load, piecewise constant.
    let mut cuts: Vec<f64> = vec![0.0, l];
    for p in &fb.loads.pieces {
        cuts.push(p.x0);
        cuts.push(p.x1);
    }
    cuts.sort_by(|a, b| a.total_cmp(b));
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let w_at = |x: f64| -> f64 {
        fb.loads.pieces.iter().filter(|p| x > p.x0.min(p.x1) && x < p.x0.max(p.x1)).map(|p| p.w).sum()
    };
    let wmax = cuts.windows(2).map(|c| w_at((c[0] + c[1]) / 2.0).abs()).fold(0.0, f64::max);
    let pmax = fb.loads.points.iter().map(|p| p.p.abs()).fold(0.0, f64::max);
    let lh = 0.16 * s;
    let gap = 0.015 * s;
    if wmax > 0.0 {
        for (j, c) in cuts.windows(2).enumerate() {
            let wv = w_at((c[0] + c[1]) / 2.0);
            if wv.abs() < 1e-9 {
                continue;
            }
            let h = lh * wv.abs() / wmax;
            items.push(rect(format!("w{j}"), c[0], -gap - h, c[1], -gap, Fill::Diagram));
            let count = (((c[1] - c[0]) / l) * 12.0).ceil().max(1.0) as usize;
            for k in 0..count {
                let x = c[0] + (c[1] - c[0]) * (k as f64 + 0.5) / count as f64;
                let up = wv > 0.0;
                items.push(Item::Arrow {
                    id: format!("wa{j}-{k}"),
                    at: if up { [x, -gap * 0.2] } else { [x, -gap - h] },
                    dir: [0.0, if up { h * 0.9 } else { -h * 0.9 }],
                    text: String::new(),
                    input: None,
                });
            }
            items.push(label(&format!("wl{j}"), [(c[0] + c[1]) / 2.0, -gap - lh - 0.05 * s], format!("{} plf", n0(wv)), None));
        }
    }
    for (k, p) in fb.loads.points.iter().enumerate() {
        let len = lh * 1.2 * if pmax > 0.0 { p.p.abs() / pmax } else { 1.0 };
        items.push(Item::Arrow {
            id: format!("p{k}"),
            at: [p.x, if p.p > 0.0 { 0.0 } else { -len }],
            dir: [0.0, if p.p > 0.0 { len } else { -len }],
            text: format!("{} lb", n0(p.p)),
            input: None,
        });
    }

    // Reactions on the top edge, opposing the load.
    let rmax = fb.reactions.iter().map(|r| r.abs()).fold(0.0, f64::max).max(1e-9);
    for (k, (x, rv)) in fb.xs.iter().zip(&fb.reactions).enumerate() {
        items.push(line([*x, -gap], [*x, hs], Stroke::Hidden));
        let len = 0.06 * s + 0.12 * s * rv.abs() / rmax;
        let text = format!("{}: {} lb", fb.labels[k], n0(*rv));
        items.push(if *rv >= 0.0 {
            Item::Arrow { id: format!("r{k}"), at: [*x, hs], dir: [0.0, -len], text, input: None }
        } else {
            Item::Arrow { id: format!("r{k}"), at: [*x, hs + len], dir: [0.0, len], text, input: None }
        });
    }
    if let Some(xr) = fb.x_rigidity {
        items.push(label("cr", [xr, hs * 0.65], "CR".into(), None));
    }
    if let Some(xc) = fb.x_load {
        items.push(label("cl", [xc, hs * 0.3], "CL".into(), None));
    }

    // Shear and moment diagrams.
    let dh = 0.14 * s;
    let vmax = fb.stations.iter().map(|st| st.v.abs()).fold(0.0, f64::max);
    let mmax = fb.stations.iter().map(|st| st.m.abs()).fold(0.0, f64::max);
    let y_v = -gap - lh - 0.20 * s - dh;
    let y_m = y_v - dh - 0.24 * s - dh;
    for (id, base, peak, unit, get, note) in [
        ("V", y_v, vmax, "lb", 0usize, format!("v max = {} plf", n0(vmax / i.depth_ft.max(1e-9)))),
        ("M", y_m, mmax, "lb-ft", 1usize, format!("T max = {} lb", n0(mmax / i.depth_ft.max(1e-9)))),
    ] {
        items.push(line([0.0, base], [l, base], Stroke::Outline));
        if peak > 1e-9 {
            let mut pts = vec![[fb.stations[0].x, base]];
            let mut at_peak = [0.0, base];
            for st in &fb.stations {
                let val = if get == 0 { st.v } else { st.m };
                let y = base + dh * val / peak;
                if (val.abs() - peak).abs() < 1e-6 {
                    at_peak = [st.x, y];
                }
                pts.push([st.x, y]);
            }
            pts.push([fb.stations[fb.stations.len() - 1].x, base]);
            items.push(Item::Region { id: format!("{id}-diag"), points: pts, fill: Fill::Diagram });
            let off = if at_peak[1] >= base { 0.05 * s } else { -0.05 * s };
            items.push(label(&format!("{id}-max"), [at_peak[0].clamp(0.08 * l, 0.92 * l), at_peak[1] + off], format!("{} {unit}", n0(peak)), None));
        }
        items.push(label(&format!("{id}-name"), [-0.07 * s, base], id.into(), None));
        items.push(label(&format!("{id}-note"), [l / 2.0, base - dh - 0.08 * s], note, None));
    }
    Sketch { items, warnings: vec![], ..Default::default() }
}

/// A section through the first soil-loaded wall: soil, pressure, the
/// diaphragm propping the top, and the reaction it takes.
pub fn earth_section(i: &WoodDiaphragmInput) -> Sketch {
    let Some(e) = i.earth.first() else {
        return Sketch { items: vec![], warnings: vec!["Add an earth row to draw the wall section.".into()], ..Default::default() };
    };
    let lw = if e.span_ft > 0.0 { e.span_ft } else { 9.0 };
    let h = e.h_ft.clamp(0.0, lw);
    let t = 0.07 * lw;
    let mut items = vec![
        rect("soil".into(), 0.0, 0.0, 0.7 * lw, h, Fill::Soil),
        rect("wall".into(), -t, -0.05 * lw, 0.0, lw, Fill::Concrete),
        line([-0.6 * lw, lw], [-t, lw], Stroke::Outline),
        line([-0.6 * lw, lw + 0.03 * lw], [-t, lw + 0.03 * lw], Stroke::Outline),
        label("dia", [-0.35 * lw, lw + 0.09 * lw], "diaphragm".into(), None),
        line([-0.6 * lw, 0.0], [-t, 0.0], Stroke::Ground),
        label("slab", [-0.35 * lw, -0.07 * lw], "slab (base support)".into(), None),
        line([0.0, h], [0.7 * lw, h], Stroke::Ground),
    ];
    let p_base = e.gamma_pcf * h + e.q_psf;
    let scale = if p_base > 0.0 { 0.4 * lw / p_base } else { 0.0 };
    if p_base > 0.0 && h > 0.0 {
        let bq = e.q_psf * scale;
        items.push(Item::Region {
            id: "pressure".into(),
            points: vec![[0.0, h], [bq, h], [bq + e.gamma_pcf * h * scale, 0.0], [0.0, 0.0]],
            fill: Fill::Diagram,
        });
        for k in 0..4 {
            let y = h * (0.15 + 0.23 * k as f64);
            let p = e.q_psf + e.gamma_pcf * (h - y);
            let len = (p * scale).max(0.02 * lw);
            items.push(Item::Arrow { id: format!("pa{k}"), at: [0.0, y], dir: [-len, 0.0], text: String::new(), input: None });
        }
        items.push(label("pbase", [0.5 * lw, 0.06 * lw], format!("{} psf", n0(p_base)), None));
    }
    let r_top = e.w_plf().unwrap_or(0.0);
    items.push(Item::Arrow {
        id: "rtop".into(),
        at: [-t, lw - 0.02 * lw],
        dir: [0.3 * lw, 0.0],
        text: format!("R = {} plf", n0(r_top)),
        input: Some("/earth/0/gamma_pcf".into()),
    });
    items.push(Item::Dim { id: "eh".into(), a: [0.7 * lw, 0.0], b: [0.7 * lw, h], offset: -0.12 * lw, text: format!("h = {}", ft(h)), input: Some("/earth/0/h_ft".into()) });
    items.push(Item::Dim { id: "el".into(), a: [-t, lw], b: [-t, 0.0], offset: -0.65 * lw, text: format!("L = {}", ft(lw)), input: Some("/earth/0/span_ft".into()) });
    let mut warnings = Vec::new();
    if e.h_ft > lw {
        warnings.push("Soil is higher than the diaphragm: this wall model does not apply.".into());
    }
    if i.earth.len() > 1 {
        warnings.push(format!("Shows the first of {} earth rows.", i.earth.len()));
    }
    Sketch { items, warnings, ..Default::default() }
}

pub fn views(i: &WoodDiaphragmInput) -> Vec<View> {
    let dist = match i.distribution {
        Distribution::Flexible => "flexible",
        Distribution::Rigid => "rigid",
        Distribution::Envelope => "envelope",
    };
    vec![
        View { id: "plan".into(), title: "Plan (click a line or a dimension to edit it)".into(), sketch: plan(i).in_units(Unit::Feet).tinted("load", LoadKind::Combined) },
        View { id: "fbd".into(), title: format!("Free body diagram, governing combination ({dist})"), sketch: free_body(i).tinted("w", LoadKind::Combined).tinted("r", LoadKind::Reaction) },
        View { id: "earth".into(), title: "Basement wall propped by the diaphragm".into(), sketch: earth_section(i).in_units(Unit::Feet).tinted("p", LoadKind::Earth).tinted("rtop", LoadKind::Reaction) },
        View { id: "wind".into(), title: "Wind: the wall strip the diaphragm props".into(), sketch: wind_strip(i).tinted("p", LoadKind::Wind).tinted("w", LoadKind::Wind) },
        View { id: "seismic".into(), title: "Seismic: the diaphragm's own mass and the walls with it".into(), sketch: seismic_strip(i).tinted("e", LoadKind::Seismic).tinted("w", LoadKind::Seismic) },
        View { id: "points".into(), title: "Point loads along the length".into(), sketch: point_loads(i) },
        View { id: "nailing".into(), title: "Nailing zones (plan)".into(), sketch: nailing(i) },
        View { id: "chords".into(), title: "Chords and collectors (plan)".into(), sketch: chords(i) },
        View { id: "openfront".into(), title: "Overhang past the last wall line".into(), sketch: open_front(i) },
    ]
}

fn span_text(from: Option<f64>, to: Option<f64>) -> String {
    match (from, to) {
        (None, None) => "whole length".into(),
        (a, b) => format!("{} to {}", a.map(ft).unwrap_or_else(|| "0'".into()), b.map(ft).unwrap_or_else(|| "end".into())),
    }
}

fn outline(items: &mut Vec<Item>, l: f64, w: f64, stroke: Stroke) {
    for (a, b) in [([0.0, 0.0], [l, 0.0]), ([l, 0.0], [l, w]), ([l, w], [0.0, w]), ([0.0, w], [0.0, 0.0])] {
        items.push(line(a, b, stroke));
    }
}

/// The wall that wind pushes on, its tributary height to this diaphragm,
/// and the line load each row gives.
fn wind_strip(i: &WoodDiaphragmInput) -> Sketch {
    let Some(first) = i.wind.first() else {
        return Sketch { items: vec![], warnings: vec!["No wind rows.".into()], ..Default::default() };
    };
    let h = first.h_ft.max(1.0);
    let t = 0.06 * h;
    let pw = 0.5 * h;
    let mut items = vec![
        rect("wall".into(), 0.0, 0.0, t, h, Fill::Structure),
        line([-0.3 * h, h], [t + 0.9 * h, h], Stroke::Outline),
        label("diaphragm", [t + 0.6 * h, h + 0.06 * h], "diaphragm".into(), None),
        rect("pressure".into(), -pw, 0.0, 0.0, h, Fill::Diagram),
        label("p", [-pw / 2.0, h / 2.0], format!("p = {} psf", n0(first.p_psf)), Some("/wind/0/p_psf".into())),
        Item::Dim { id: "h".into(), a: [t, 0.0], b: [t, h], offset: -0.25 * h, text: format!("h = {}", ft(first.h_ft)), input: Some("/wind/0/h_ft".into()) },
        Item::Arrow { id: "w".into(), at: [t + 0.02 * h, h], dir: [0.25 * h, 0.0], text: String::new(), input: None },
    ];
    // What each row makes, on the diaphragm it pushes.
    for (k, r) in i.wind.iter().enumerate() {
        let add = if r.add_plf != 0.0 { format!(" + {}", n0(r.add_plf)) } else { String::new() };
        let text = format!("W{}: w = {} × {}{add} = {} plf, {}", k + 1, n0(r.p_psf), ft(r.h_ft), n0(r.p_psf * r.h_ft + r.add_plf), span_text(r.from_ft, r.to_ft));
        items.push(label(&format!("w{k}"), [t + 0.75 * h, (0.85 - 0.14 * k as f64) * h], text, Some(format!("/wind/{k}/p_psf"))));
    }
    Sketch { items, warnings: vec!["Strength-level W; the sheet applies 0.6W.".into()], ..Default::default() }
}

/// The plan with the seismic line load across it, and each row's w.
fn seismic_strip(i: &WoodDiaphragmInput) -> Sketch {
    let l = i.length_ft.max(1.0);
    let w = i.depth_ft.max(1.0);
    let s = l.max(w);
    let mut items = Vec::new();
    outline(&mut items, l, w, Stroke::Outline);
    for k in 0..5 {
        let x = l * (0.1 + 0.2 * k as f64);
        items.push(Item::Arrow { id: format!("e{k}"), at: [x, 0.0], dir: [0.0, 0.08 * s], text: String::new(), input: None });
    }
    items.push(Item::Dim { id: "W".into(), a: [0.0, w], b: [0.0, 0.0], offset: -0.06 * s, text: format!("W = {}", ft(w)), input: Some("/depth_ft".into()) });
    for (k, r) in i.seismic.iter().enumerate() {
        let w_line = r.coef * (r.dead_psf * w + r.wall_plf);
        let text = format!("E{}: w = {:.3} × ({} × {} + {}) = {} plf, {}", k + 1, r.coef, n0(r.dead_psf), ft(w), n0(r.wall_plf), n0(w_line), span_text(r.from_ft, r.to_ft));
        items.push(label(&format!("w{k}"), [l / 2.0, w * (0.75 - 0.18 * k as f64)], text, Some(format!("/seismic/{k}/coef"))));
    }
    let warnings = if i.seismic.is_empty() { vec!["No seismic rows.".into()] } else { vec!["Strength-level E; the sheet applies 0.7E.".into()] };
    Sketch { items, warnings, ..Default::default() }
}

/// The length as a line, wall lines as supports, point loads as arrows.
fn point_loads(i: &WoodDiaphragmInput) -> Sketch {
    let l = i.length_ft.max(1.0);
    let mut items = vec![line([0.0, 0.0], [l, 0.0], Stroke::Outline)];
    let labels = i.labels();
    for (k, wl) in i.wall_lines.iter().enumerate() {
        items.push(Item::Region {
            id: format!("support{k}"),
            points: vec![[wl.x_ft, 0.0], [wl.x_ft - 0.02 * l, -0.04 * l], [wl.x_ft + 0.02 * l, -0.04 * l]],
            fill: Fill::Structure,
        });
        items.push(label(&format!("line{k}"), [wl.x_ft, -0.08 * l], labels[k].clone(), Some(format!("/wall_lines/{k}/x_ft"))));
    }
    let big = i.point_loads.iter().map(|p| p.p_lb.abs()).fold(1.0, f64::max);
    for (k, p) in i.point_loads.iter().enumerate() {
        let len = 0.06 * l + 0.12 * l * p.p_lb.abs() / big;
        items.push(Item::Arrow {
            id: format!("p{k}"),
            at: [p.x_ft, 0.0],
            dir: [0.0, -len],
            text: format!("P{} {} {} lb", k + 1, p.kind.label(), n0(p.p_lb)),
            input: Some(format!("/point_loads/{k}/p_lb")),
        });
    }
    items.push(Item::Dim { id: "L".into(), a: [0.0, 0.0], b: [l, 0.0], offset: -0.14 * l, text: format!("L = {}", ft(l)), input: Some("/length_ft".into()) });
    let warnings = if i.point_loads.is_empty() { vec!["No point loads.".into()] } else { Vec::new() };
    Sketch { items, warnings, ..Default::default() }
}

/// Where the dense nailing goes: Zone A beside each wall line, Zone B in
/// the field; one schedule shades the whole plan.
fn nailing(i: &WoodDiaphragmInput) -> Sketch {
    use ses_wood::diaphragm::NailingZoneMode;
    let l = i.length_ft.max(1.0);
    let w = i.depth_ft.max(1.0);
    let s = l.max(w);
    let mut items = Vec::new();
    let boundary = i.boundary_spacing.label();
    match i.zone_mode {
        NailingZoneMode::Uniform => {
            items.push(rect("zone".into(), 0.0, 0.0, l, w, Fill::Diagram));
            items.push(label("boundary", [l / 2.0, w / 2.0], format!("{boundary} at boundaries and edges, 12 in field"), Some("/boundary_spacing".into())));
        }
        NailingZoneMode::TwoZone => {
            let a = i.zone_a_length_ft.max(0.0);
            for (k, wl) in i.wall_lines.iter().enumerate() {
                let (x0, x1) = ((wl.x_ft - a).max(0.0), (wl.x_ft + a).min(l));
                if x1 > x0 {
                    items.push(rect(format!("zone-a{k}"), x0, 0.0, x1, w, Fill::Diagram));
                }
            }
            let b = i.zone_b_spacing.map(|z| z.label()).unwrap_or("—");
            // Zone A beside the first line; Zone B in the field of the first bay.
            let mut xs: Vec<f64> = i.wall_lines.iter().map(|x| x.x_ft).collect();
            xs.sort_by(f64::total_cmp);
            let (xa, xb) = match xs.as_slice() {
                [x0, x1, ..] => ((*x0 + a.min((x1 - x0) / 2.0) / 2.0).min(l), (x0 + x1) / 2.0),
                [x0] => (*x0, l / 2.0),
                [] => (l / 4.0, l / 2.0),
            };
            items.push(label("boundary", [xa, w * 0.75], format!("Zone A: {boundary}"), Some("/boundary_spacing".into())));
            items.push(label("zone-b", [xb, w * 0.3], format!("Zone B: {b}"), Some("/zone_b_spacing".into())));
            if let Some(first) = i.wall_lines.first() {
                let x1 = (first.x_ft + a).min(l);
                if x1 > first.x_ft {
                    items.push(Item::Dim { id: "zone-a".into(), a: [first.x_ft, w], b: [x1, w], offset: 0.06 * s, text: format!("Zone A {}", ft(a)), input: Some("/zone_a_length_ft".into()) });
                }
            }
        }
    }
    outline(&mut items, l, w, Stroke::Outline);
    for wl in &i.wall_lines {
        items.push(line([wl.x_ft, 0.0], [wl.x_ft, w], Stroke::Hidden));
    }
    let panel = format!(
        "{} {} {}, {}, {}, {}.",
        i.panel_grade.label(),
        i.panel_material.label(),
        i.thickness.label(),
        i.nail.label(),
        if i.blocked { "blocked" } else { "unblocked" },
        format!("{:?}", i.panel_case).replace("Case", "Case "),
    );
    Sketch { items, warnings: vec![panel], ..Default::default() }
}

/// The chords along the two long edges (T = M/W) and a collector on each
/// wall line where its walls do not run the full depth.
fn chords(i: &WoodDiaphragmInput) -> Sketch {
    let l = i.length_ft.max(1.0);
    let w = i.depth_ft.max(1.0);
    let s = l.max(w);
    let mut items = vec![
        line([0.0, 0.0], [l, 0.0], Stroke::Rebar),
        line([0.0, w], [l, w], Stroke::Rebar),
        line([0.0, 0.0], [0.0, w], Stroke::Hidden),
        line([l, 0.0], [l, w], Stroke::Hidden),
        label("chord", [l / 2.0, w + 0.05 * s], format!("chord: {} {}, T = M/W", i.framing_species.label(), i.chord_nominal.label()), Some("/chord_nominal".into())),
        label("chord-b", [l / 2.0, -0.05 * s], "chord".into(), None),
    ];
    let labels = i.labels();
    let t = 0.012 * s;
    for (k, wl) in i.wall_lines.iter().enumerate() {
        let walls: f64 = i
            .wall_segments
            .iter()
            .filter(|g| g.line.trim() == labels[k])
            .map(|g| g.length_ft)
            .sum();
        let stroke = if walls + 1e-6 < w { Stroke::Rebar } else { Stroke::Hidden };
        items.push(line([wl.x_ft, 0.0], [wl.x_ft, w], stroke));
        for (j, g) in i.wall_segments.iter().enumerate().filter(|(_, g)| g.line.trim() == labels[k]) {
            items.push(rect(format!("seg{j}"), wl.x_ft - t, g.y_ft, wl.x_ft + t, g.y_ft + g.length_ft, Fill::Structure));
        }
        if walls + 1e-6 < w {
            items.push(label(&format!("collector{k}"), [wl.x_ft, w / 2.0], format!("collector {}", labels[k]), Some("/omega0".into())));
        }
    }
    Sketch { items, warnings: vec![format!("Collectors are checked with Ω0 = {}.", i.omega0)], ..Default::default() }
}

/// The part of the diaphragm past the outermost wall line, which cantilevers.
fn open_front(i: &WoodDiaphragmInput) -> Sketch {
    let l = i.length_ft.max(1.0);
    let w = i.depth_ft.max(1.0);
    let s = l.max(w);
    let mut items = Vec::new();
    let lo = i.wall_lines.iter().map(|x| x.x_ft).fold(f64::INFINITY, f64::min);
    let hi = i.wall_lines.iter().map(|x| x.x_ft).fold(f64::NEG_INFINITY, f64::max);
    let mut warnings = Vec::new();
    if lo.is_finite() && lo > 1e-6 {
        items.push(rect("over-left".into(), 0.0, 0.0, lo, w, Fill::Diagram));
        items.push(Item::Dim { id: "lo".into(), a: [0.0, 0.0], b: [lo, 0.0], offset: -0.08 * s, text: format!("L′ = {}, L′/W = {:.2}", ft(lo), lo / w), input: None });
    }
    if hi.is_finite() && hi < l - 1e-6 {
        items.push(rect("over-right".into(), hi, 0.0, l, w, Fill::Diagram));
        items.push(Item::Dim { id: "hi".into(), a: [hi, 0.0], b: [l, 0.0], offset: -0.08 * s, text: format!("L′ = {}, L′/W = {:.2}", ft(l - hi), (l - hi) / w), input: None });
    }
    if items.is_empty() {
        warnings.push("Wall lines at both ends: no overhang.".into());
    }
    outline(&mut items, l, w, Stroke::Outline);
    for wl in &i.wall_lines {
        items.push(line([wl.x_ft, 0.0], [wl.x_ft, w], Stroke::Hidden));
    }
    items.push(Item::Dim { id: "W".into(), a: [0.0, w], b: [0.0, 0.0], offset: -0.06 * s, text: format!("W = {}", ft(w)), input: Some("/depth_ft".into()) });
    if let Some(d) = i.wall_deflection_in {
        items.push(label("adve", [l / 2.0, w / 2.0], format!("ADVE = {d:.3} in"), Some("/wall_deflection_in".into())));
    }
    Sketch { items, warnings, ..Default::default() }
}
