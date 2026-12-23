//! Inputs and pictures for the special structural wall. The generated page
//! builds itself from this: Wall, then Loading, then Construction. One field
//! per row. The elevation shows the openings; the result tabs add the
//! sections and the bar schedule.

use serde_json::{Value, json};
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::sketch::{Fill, Item, LoadKind as LoadColor, Sketch, Stroke, Unit, View};
use ses_calc::units::Dim;

use crate::shearwall::{ExtentMode, LoadKind, LoadSource, SpecialWallInput, WebMode};

pub const GOVERNING: &[&str] = &["Shear", "Flexure", "Axial", "Reinforcement", "Boundary"];

fn aci(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("aci-318-19", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn opt(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(
        path,
        label,
        group,
        Kind::Number {
            dim,
            unit: unit.into(),
            min: None,
            max: None,
            optional: true,
        },
    )
    .drives(GOVERNING)
}

fn choice(path: &str, label: &str, group: &str, options: &[(&str, &str)]) -> InputSpec {
    InputSpec::new(path, label, group, Kind::choice(options)).drives(GOVERNING)
}

fn bars() -> Vec<(&'static str, &'static str)> {
    vec![
        ("N3", "#3"),
        ("N4", "#4"),
        ("N5", "#5"),
        ("N6", "#6"),
        ("N7", "#7"),
        ("N8", "#8"),
        ("N9", "#9"),
        ("N10", "#10"),
        ("N11", "#11"),
    ]
}

fn when_is(path: &str, v: &str) -> When {
    When::is(path, &[json!(v)])
}

pub fn schema() -> Schema {
    let bar_opts = bars();
    let groups = vec![
        Group::new("wall", "Wall")
            .view("geometry")
            .note("Geometry only: height, length, thickness and openings. Openings are measured from the left end and from the base; openings that overlap are refused. Their reinforcement is under Construction."),
        Group::new("loading", "Loading")
            .view("loads")
            .report("fbd")
            .note("Add a load from the building, link a diaphragm wall line, or label one and type wind, seismic and earth. Each type is its own case. A diaphragm line is strength level. Cs comes from the design criteria. Point loads are gravity on the top of the wall (service D, L, Lr, S): they go into every case and get bearing and effective-length checks."),
        Group::new("construction", "Construction")
            .view("section")
            .note("Cover, web reinforcement and the end zones default to the code minimum for this wall, and the sheet shows why. Choose Entered to check bars you typed; an entered design is held to the same limits."),
        Group::new("construction.properties", "Properties")
            .under("construction")
            .note("Cover condition and material strengths. f′c below 3000 psi is used for the analysis and flagged: the drawings require 3000 psi for a special wall (18.2.5)."),
        Group::new("construction.web", "General wall properties")
            .under("construction")
            .note("Minimum reinforcement is the default: 0.0025 each way, or the Table 11.6.1 ratios when shear is low (18.10.2.1). One curtain is the default at 6 in. and under; two where 18.10.2.2 or 11.7.2.3 asks."),
        Group::new("construction.boundary", "Boundary reinforcement")
            .under("construction")
            .view("boundary")
            .note("The default end zone is cover + spacing/2, lengthened only where 18.10.6 asks for a special element or ties. The ties are used where the sheet finds that an end needs them. A zone thicker than the web is a barbell; leave the thickness blank for the web. While Symmetric is on, the right end follows the left."),
        Group::new("construction.openings", "Opening reinforcement")
            .under("construction")
            .view("jamb")
            .note("Jamb, lintel and C-hook bars of each opening. Add or remove an opening under Wall."),
    ];
    let entered_web = when_is("/web_mode", "entered");
    let entered_extent = when_is("/extent_mode", "entered");
    let weight = When::is("/include_self_weight", &[json!(true)]);
    let inputs = vec![
        num("/hw_ft", "Height hw", "wall", "ft", Dim::Length)
            .symbol("hw")
            .sketch("hw")
            .code(aci("18.10.4.1", "hw/ℓw sets αc")),
        num("/lw_ft", "Length ℓw", "wall", "ft", Dim::Length)
            .symbol("ℓw")
            .sketch("lw"),
        num("/tw_in", "Web thickness tw", "wall", "in", Dim::Length)
            .symbol("tw")
            .sketch("tw")
            .help("ICF: the concrete core (6 in for a 6 in form). The foam is not structure.")
            .code(aci("11.7.2.3", "Two layers over 10 in.")),
        InputSpec::new(
            "/openings",
            "Openings",
            "wall",
            Kind::Table {
                columns: vec![
                    InputSpec::new("/name", "Name", "", Kind::Text { multiline: false })
                        .help("The mark on the plan (W1, D2)."),
                    InputSpec::new("/x_ft", "From left", "", Kind::number(Dim::Length, "ft"))
                        .help("From the left end of the wall to the opening."),
                    InputSpec::new("/sill_ft", "Sill", "", Kind::number(Dim::Length, "ft"))
                        .help("From the base of the wall to the bottom of the opening. 0 for a door."),
                    InputSpec::new("/width_ft", "Width", "", Kind::number(Dim::Length, "ft"))
                        .help("Rough opening width."),
                    InputSpec::new("/height_ft", "Height", "", Kind::number(Dim::Length, "ft"))
                        .help("Rough opening height, sill to head."),
                ],
                blank: json!({
                    "name": "",
                    "x_ft": 8.0,
                    "sill_ft": 3.0,
                    "width_ft": 4.0,
                    "height_ft": 6.0,
                    "jamb_count": 2.0,
                    "jamb_bar": "N5",
                    "lintel_count": 2.0,
                    "lintel_bar": "N5",
                    "hook_bar": "N4",
                    "hook_spacing_in": 8.0
                }),
            },
        )
        .help("Windows and doors. A wall with many openings is a set of piers and lintels; the sheet checks each.")
        .code(aci("18.10.7", "Coupling beams"))
        .code(aci("18.10.8", "Wall piers")),
        choice(
            "/lintel_role",
            "Concrete over openings",
            "wall",
            &[
                ("coupling", "Coupling beams (in the lateral system)"),
                ("gravity", "Lintels for gravity only (piers uncoupled)"),
            ],
        )
        .help("Coupling beams tie the piers into one wall: each pier bends over half its height and the rest of the overturning is a push-pull couple the lintels carry as shear (18.10.7). Gravity only: the lintels are not counted in the lateral system, each pier with the wall above it is its own cantilever and takes its share of the whole moment, and the lintels carry only gravity. Piers then need more steel; lintels need no 18.10.7 detailing but must still follow the wall as it drifts.")
        .code(aci("18.10.7", "Coupling beams"))
        .code(aci("18.14", "Members not designated as part of the seismic-force-resisting system")),
        InputSpec::new(
            "/include_self_weight",
            "Include seismic self-weight",
            "loading",
            Kind::Toggle,
        ),
        num("/cs", "Cs", "loading", "", Dim::Ratio)
            .symbol("Cs")
            .help("Seismic response coefficient from the design criteria. Applied to the net wall weight in the seismic case.")
            .when(weight.clone()),
        num(
            "/unit_weight_pcf",
            "Concrete unit weight",
            "loading",
            "pcf",
            Dim::UnitWeight,
        )
        .when(weight),
        opt("/pu_kips", "Pu", "loading", "kips", Dim::Force)
            .symbol("Pu")
            .help("Compression positive, strength level, at the middle of the wall. Blank: no distributed gravity axial. Point loads go below."),
        InputSpec::new(
            "/point_loads",
            "Point loads",
            "loading",
            Kind::Table {
                columns: vec![
                    InputSpec::new("/name", "Name", "", Kind::Text { multiline: false })
                        .help("What bears here (girder, post)."),
                    InputSpec::new("/x_ft", "From left", "", Kind::number(Dim::Length, "ft"))
                        .help("From the left end of the wall to the centre of the load."),
                    InputSpec::new("/bearing_in", "Bearing", "", Kind::number(Dim::Length, "in"))
                        .help("Length of the bearing along the wall."),
                    InputSpec::new("/dead_kips", "D", "", Kind::number(Dim::Force, "kips"))
                        .help("Dead load, service level.")
                        .nested("Load types"),
                    InputSpec::new("/live_kips", "L", "", Kind::number(Dim::Force, "kips"))
                        .help("Live load, service level.")
                        .nested("Load types"),
                    InputSpec::new("/roof_live_kips", "Lr", "", Kind::number(Dim::Force, "kips"))
                        .help("Roof live load, service level.")
                        .nested("Load types"),
                    InputSpec::new("/snow_kips", "S", "", Kind::number(Dim::Force, "kips"))
                        .help("Snow load, service level.")
                        .nested("Load types"),
                ],
                blank: json!({
                    "name": "",
                    "x_ft": 4.0,
                    "bearing_in": 3.5,
                    "dead_kips": 0.0,
                    "live_kips": 0.0,
                    "roof_live_kips": 0.0,
                    "snow_kips": 0.0
                }),
            },
        )
        .help("Concentrated gravity loads on the top of the wall: a girder, beam or post. Service kips by type; the sheet factors them. Bearing is the length along the wall; the load is taken centred on the core.")
        .code(aci("11.2.3.1", "Effective length for a concentrated load"))
        .code(aci("22.8.3.2", "Design bearing strength")),
        choice(
            "/wall_ends",
            "Wall ends (for k)",
            "loading",
            &[
                ("restrained", "Braced, restrained at an end (k 0.8)"),
                ("pinned", "Braced top and bottom (k 1.0)"),
                ("unbraced", "Not braced (k 2.0)"),
            ],
        )
        .help("For the simplified axial strength under each point load.")
        .code(aci("Table 11.5.3.2", "Effective length factor k")),
        choice(
            "/cover_condition",
            "Cover condition",
            "construction.properties",
            &[
                ("icf", "ICF core (not exposed)"),
                ("exposed", "Exposed to weather or ground"),
            ],
        )
        .help("Picks the row of Table 20.5.1.3.1. ICF: the foam forms keep weather and ground off the core.")
        .code(aci("20.5.1.3.1", "Specified cover")),
        opt(
            "/cover_in",
            "Clear cover",
            "construction.properties",
            "in",
            Dim::Length,
        )
        .symbol("cover")
        .help("Blank: the specified minimum for the condition and the largest outer bar.")
        .code(aci("20.5.1.3.1", "Specified cover")),
        num("/fc_psi", "f′c", "construction.properties", "psi", Dim::Pressure)
            .symbol("f′c")
            .code(aci("18.2.5", "f′c for special walls")),
        num("/fy_psi", "fy", "construction.properties", "psi", Dim::Pressure)
            .symbol("fy")
            .code(aci("18.2.6", "Longitudinal fy")),
        num("/fyt_psi", "fyt", "construction.properties", "psi", Dim::Pressure)
            .symbol("fyt")
            .help("Unlink when the horizontal bars are a different grade."),
        num("/lambda", "λ", "construction.properties", "", Dim::Ratio).symbol("λ"),
        choice(
            "/web_mode",
            "Web reinforcement",
            "construction.web",
            &[
                ("minimum", "Code minimum"),
                ("entered", "Entered"),
            ],
        )
        .help("Code minimum: the sheet picks bar, spacing and curtains and shows why.")
        .code(aci("18.10.2.1", "Distributed web reinforcement")),
        choice(
            "/curtains",
            "Curtains",
            "construction.web",
            &[("one", "One"), ("two", "Two")],
        )
        .code(aci("18.10.2.2", "Two curtains"))
        .when(entered_web.clone()),
        choice("/vertical_bar", "Vertical bar", "construction.web", &bar_opts)
            .when(entered_web.clone()),
        num(
            "/vertical_spacing_in",
            "Vertical spacing",
            "construction.web",
            "in",
            Dim::Length,
        )
        .symbol("s")
        .code(aci("18.10.2.1", "Spacing not over 18 in"))
        .when(entered_web.clone()),
        choice(
            "/horizontal_bar",
            "Horizontal bar",
            "construction.web",
            &bar_opts,
        )
        .when(entered_web.clone()),
        num(
            "/horizontal_spacing_in",
            "Horizontal spacing",
            "construction.web",
            "in",
            Dim::Length,
        )
        .when(entered_web),
        choice(
            "/extent_mode",
            "End zone length",
            "construction.boundary",
            &[
                ("auto", "Cover + s/2, or the code length"),
                ("entered", "Entered"),
            ],
        )
        .code(aci("18.10.6.4", "Horizontal length of the boundary element")),
        InputSpec::new(
            "/symmetric",
            "Symmetric ends",
            "construction.boundary",
            Kind::Toggle,
        ),
        num(
            "/left/length_in",
            "Left length",
            "construction.boundary",
            "in",
            Dim::Length,
        )
        .sketch("be")
        .code(aci(
            "18.10.6.4",
            "Horizontal length of the boundary element",
        ))
        .when(entered_extent.clone()),
        opt(
            "/left/thickness_in",
            "Left thickness",
            "construction.boundary",
            "in",
            Dim::Length,
        )
        .help("Blank: the web thickness."),
        num(
            "/left/count",
            "Left bar count",
            "construction.boundary",
            "",
            Dim::Ratio,
        ),
        choice("/left/bar", "Left bar", "construction.boundary", &bar_opts),
        num(
            "/right/length_in",
            "Right length",
            "construction.boundary",
            "in",
            Dim::Length,
        )
        .when(entered_extent),
        opt(
            "/right/thickness_in",
            "Right thickness",
            "construction.boundary",
            "in",
            Dim::Length,
        )
        .help("Blank: the web thickness."),
        num(
            "/right/count",
            "Right bar count",
            "construction.boundary",
            "",
            Dim::Ratio,
        ),
        choice("/right/bar", "Right bar", "construction.boundary", &bar_opts),
        choice("/tie_bar", "Tie bar", "construction.boundary", &bar_opts),
        num(
            "/tie_spacing_in",
            "Tie spacing",
            "construction.boundary",
            "in",
            Dim::Length,
        )
        .help("Used only where the sheet finds a special boundary element (18.10.6.4) or edge ties (18.10.6.5) are required.")
        .code(aci("18.7.5.3", "Tie spacing")),
        num(
            "/legs_through_thickness",
            "Legs through the thickness",
            "construction.boundary",
            "",
            Dim::Ratio,
        ),
        num(
            "/legs_along_length",
            "Legs along the length",
            "construction.boundary",
            "",
            Dim::Ratio,
        ),
        num("/hx_in", "hx", "construction.boundary", "in", Dim::Length)
            .symbol("hx")
            .code(aci("18.7.5.3", "hx between legs")),
        num(
            "/confinement_ft",
            "Height of confinement",
            "construction.boundary",
            "ft",
            Dim::Length,
        )
        .sketch("confinement")
        .code(aci("18.10.6.4", "Vertical extent of the boundary element")),
        num(
            "/hu_ft",
            "Unsupported height hu",
            "construction.boundary",
            "ft",
            Dim::Length,
        )
        .symbol("hu")
        .sketch("hu"),
        opt("/drift", "δu/hw", "construction.boundary", "", Dim::Ratio)
            .symbol("δu/hw")
            .help("From the analysis, at the top of the wall. Used when hw/ℓw ≥ 2: a special element is required where c ≥ ℓw / (600 · 1.5 δu/hw). Blank: the stress check (18.10.6.3) is used instead.")
            .code(aci("18.10.6.2", "Not taken below 0.005")),
        opening_columns(&bar_opts),
    ];
    Schema {
        one_picture: None,
        named_cells: Vec::new(),
        loads: vec![LoadList::new("/loads", "Loads", "kips", &[("wind", "W"), ("seismic", "E"), ("earth", "H")])],
        groups,
        inputs,
        sketch: false,
        layout: None,
    }
}

/// The reinforcement columns of the same `/openings` rows. The Wall pod
/// edits the geometry and owns adding and removing a row.
fn opening_columns(bar_opts: &[(&'static str, &'static str)]) -> InputSpec {
    InputSpec::new(
        "/openings",
        "Opening bars",
        "construction.openings",
        Kind::Table {
            columns: vec![
                InputSpec::new("/name", "Name", "", Kind::Text { multiline: false }),
                InputSpec::new("/jamb_count", "Jamb bars", "", Kind::number(Dim::Ratio, "")),
                InputSpec::new("/jamb_bar", "Jamb bar", "", Kind::choice(bar_opts)),
                InputSpec::new(
                    "/lintel_count",
                    "Lintel bars",
                    "",
                    Kind::number(Dim::Ratio, ""),
                ),
                InputSpec::new("/lintel_bar", "Lintel bar", "", Kind::choice(bar_opts)),
                InputSpec::new("/hook_bar", "C-hook bar", "", Kind::choice(bar_opts)),
                InputSpec::new(
                    "/hook_spacing_in",
                    "C-hook spacing",
                    "",
                    Kind::number(Dim::Length, "in"),
                ),
            ],
            blank: json!({}),
        },
    )
    .drives(GOVERNING)
    .fixed_rows()
    .help("Lintel bars are top and bottom, the same count each. C-hooks wrap them in the single curtain and are the vertical ties of the strut-and-tie lintel. Spacing 0: none.")
    .code(aci("23.2.7", "Strut-and-tie lintel"))
}

/// The drawings of the input pods. Each shows what its pod edits and
/// nothing else: the wall, the loads on it, the construction, the end
/// zones and the bars at an opening's jamb.
pub fn views(i: &SpecialWallInput) -> Vec<View> {
    vec![
        View {
            id: "geometry".into(),
            title: "Wall".into(),
            sketch: geometry(i),
        },
        View {
            id: "loads".into(),
            title: "Loads on the wall".into(),
            sketch: fbd(i).without(&["reactions"]),
        },
        View {
            id: "fbd".into(),
            title: "Free body diagram".into(),
            sketch: fbd(i),
        },
        View {
            id: "section".into(),
            title: "Section".into(),
            sketch: section(i),
        },
        View {
            id: "boundary".into(),
            title: "Boundary elevation".into(),
            sketch: boundary_elevation(i),
        },
        View {
            id: "jamb".into(),
            title: "Jamb".into(),
            sketch: jamb(i),
        },
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<SpecialWallInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&SpecialWallInput::starter()),
    }
}

fn section(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let tw = (i.tw_in / 12.0).max(0.05);
    let left = (i.left.length_in / 12.0).clamp(0.0, lw);
    let right = (i.right.length_in / 12.0).clamp(0.0, (lw - left).max(0.0));
    let left_t = zone_t(i.left.thickness_in, i.tw_in);
    let right_t = zone_t(i.right.thickness_in, i.tw_in);
    let mut items = vec![Item::Region {
        id: "web".into(),
        points: rect(0.0, 0.0, lw, tw),
        fill: Fill::Concrete,
    }];
    if left > 0.01 && left_t > tw + 0.01 {
        let extra = (left_t - tw) / 2.0;
        items.push(Item::Region {
            id: "left-flange".into(),
            points: rect(0.0, -extra, left, tw + extra),
            fill: Fill::Concrete,
        });
    }
    if right > 0.01 && right_t > tw + 0.01 {
        let extra = (right_t - tw) / 2.0;
        items.push(Item::Region {
            id: "right-flange".into(),
            points: rect(lw - right, -extra, lw, tw + extra),
            fill: Fill::Concrete,
        });
    }
    items.push(Item::Dim {
        id: "lw".into(),
        a: [0.0, 0.0],
        b: [lw, 0.0],
        offset: -0.6,
        text: format!("ℓw = {lw:.1} ft"),
        input: Some("/lw_ft".into()),
    });
    items.push(Item::Dim {
        id: "tw".into(),
        a: [lw, 0.0],
        b: [lw, tw],
        offset: 0.5,
        text: format!("tw = {:.1} in", i.tw_in),
        input: Some("/tw_in".into()),
    });
    items.push(Item::Dim {
        id: "be".into(),
        a: [0.0, tw],
        b: [left.max(0.05), tw],
        offset: 0.45,
        text: match i.extent_mode {
            ExtentMode::Auto => "end zone: cover + s/2".into(),
            ExtentMode::Entered => format!("end zone {:.0} in", i.left.length_in),
        },
        input: Some("/extent_mode".into()),
    });
    items.push(Item::Label {
        id: "bars".into(),
        at: [lw / 2.0, tw / 2.0],
        text: match i.web_mode {
            WebMode::Minimum => "web: code minimum".into(),
            WebMode::Entered => format!(
                "{} @ {:.0} in., {}",
                i.vertical_bar.label(),
                i.vertical_spacing_in,
                if i.curtains.count() == 2 { "2 curtains" } else { "1 curtain" }
            ),
        },
        input: Some("/web_mode".into()),
    });
    items.push(Item::Label {
        id: "cover".into(),
        at: [lw / 2.0, tw + 0.35],
        text: match i.cover_in {
            Some(c) => format!("cover {c:.2} in."),
            None => "cover: Table 20.5.1.3.1".into(),
        },
        input: Some("/cover_condition".into()),
    });
    Sketch {
        items,
        warnings: Vec::new(), ..Default::default()
    }
}

fn wall_items(i: &SpecialWallInput, lw: f64, hw: f64) -> Vec<Item> {
    let mut items = vec![
        Item::Region {
            id: "wall".into(),
            points: rect(0.0, 0.0, lw, hw),
            fill: Fill::Concrete,
        },
        Item::Line {
            a: [0.0, 0.0],
            b: [lw, 0.0],
            stroke: Stroke::Ground,
        },
    ];
    for (n, o) in i.openings.iter().enumerate() {
        let x0 = o.x_ft.clamp(0.0, lw);
        let x1 = (o.x_ft + o.width_ft).clamp(x0, lw);
        let y0 = o.sill_ft.clamp(0.0, hw);
        let y1 = (o.sill_ft + o.height_ft).clamp(y0, hw);
        items.push(Item::Region {
            id: format!("opening-{n}"),
            points: rect(x0, y0, x1.max(x0 + 0.05), y1.max(y0 + 0.05)),
            fill: Fill::Opening,
        });
        let name = o.name.trim();
        items.push(Item::Label {
            id: format!("mark-o-{n}"),
            at: [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
            text: if name.is_empty() {
                format!("O{}", n + 1)
            } else {
                name.to_string()
            },
            input: Some("/openings".into()),
        });
    }
    items
}

/// The wall alone: its size and its openings.
fn geometry(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let hw = i.hw_ft.max(0.1);
    let mut items = wall_items(i, lw, hw);
    items.push(Item::Dim {
        id: "hw".into(),
        a: [0.0, 0.0],
        b: [0.0, hw],
        offset: -0.7,
        text: format!("hw = {hw:.1} ft"),
        input: Some("/hw_ft".into()),
    });
    items.push(Item::Dim {
        id: "lw".into(),
        a: [0.0, 0.0],
        b: [lw, 0.0],
        offset: -0.7,
        text: format!("ℓw = {lw:.1} ft"),
        input: Some("/lw_ft".into()),
    });
    items.push(Item::Label {
        id: "tw".into(),
        at: [lw / 2.0, hw + 0.4],
        text: format!("tw = {:.1} in", i.tw_in),
        input: Some("/tw_in".into()),
    });
    Sketch {
        items,
        warnings: Vec::new(),
        unit: Unit::Feet,
        ..Default::default()
    }
}

/// The loads on the wall, by type, and the reactions that hold them.
fn fbd(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let hw = i.hw_ft.max(0.1);
    let mut items = wall_items(i, lw, hw);
    let reach = lw.max(1.0) * 0.18;
    let mut at_height: Vec<f64> = Vec::new();
    let mut kinds = std::collections::BTreeMap::new();
    let forces: Vec<(String, LoadKind, f64, f64)> = match i.load_source {
        LoadSource::Point => {
            let mut out = Vec::new();
            for (n, l) in i.loads.iter().enumerate() {
                let name = if l.name.trim().is_empty() {
                    format!("{} {}", l.kind.label(), n + 1)
                } else {
                    l.name.trim().to_string()
                };
                let h = l.height_ft.unwrap_or(hw).clamp(0.0, hw);
                if l.cases.is_empty() {
                    out.push((name, l.kind, l.kips, h));
                } else {
                    for c in &l.cases {
                        let Some(kind) = LoadKind::from_id(&c.load) else {
                            continue;
                        };
                        let kips = ses_calc::loads::in_unit(c.value, &c.unit, "kips", l.width_ft, i.lw_ft);
                        if kips.abs() > 1e-9 {
                            out.push((name.clone(), kind, kips, h));
                        }
                    }
                }
            }
            out
        }
        LoadSource::Diaphragm => Vec::new(),
    };
    for (n, (name, kind, kips, h)) in forces.iter().enumerate() {
        let stack = at_height.iter().filter(|y| (**y - h).abs() < 1e-6).count() as f64;
        at_height.push(*h);
        let y = (h - stack * hw * 0.05).max(0.0);
        let from_right = *kind == LoadKind::Earth;
        let (x, dx) = if from_right {
            (lw, -reach)
        } else {
            (0.0, reach)
        };
        kinds.insert(
            format!("load-{n}"),
            match kind {
                LoadKind::Wind => LoadColor::Wind,
                LoadKind::Seismic => LoadColor::Seismic,
                LoadKind::Earth => LoadColor::Earth,
            },
        );
        items.push(Item::Arrow {
            id: format!("load-{n}"),
            at: [x, y],
            dir: [dx, 0.0],
            text: format!("{} {} {kips:.1} kip", kind.letter(), name),
            input: Some("/loads".into()),
        });
    }
    if i.load_source == LoadSource::Diaphragm {
        items.push(Item::Arrow {
            id: "load-diaphragm".into(),
            at: [0.0, hw],
            dir: [reach, 0.0],
            text: if i.line_label.trim().is_empty() {
                "diaphragm reaction".into()
            } else {
                format!("diaphragm {}", i.line_label.trim())
            },
            input: Some("/load_source".into()),
        });
    }
    if i.include_self_weight && i.cs > 0.0 {
        let rects = crate::shearwall::forces::rects_of(i);
        if let Ok(net) = ses_concrete::wall::net_wall(lw * 12.0, hw * 12.0, &rects) {
            let w = net.area * i.tw_in / 1728.0 * i.unit_weight_pcf.max(0.0) / 1000.0;
            kinds.insert("cs-w".into(), LoadColor::Seismic);
            items.push(Item::Arrow {
                id: "cs-w".into(),
                at: [0.0, net.y_cg / 12.0],
                // Lateral, like the other seismic forces: the wall's own
                // weight times Cs, at its centroid.
                dir: [reach, 0.0],
                text: format!("E Cs·W = {:.3} × {:.1} = {:.2} kip", i.cs, w, i.cs * w),
                input: Some("/cs".into()),
            });
        }
    }
    if let Some(p) = i.pu_kips.filter(|p| p.abs() > 1e-9) {
        items.push(Item::Arrow {
            id: "pu".into(),
            at: [lw / 2.0, hw],
            dir: [0.0, -hw * 0.18],
            text: format!("Pu {p:.1} kip"),
            input: Some("/pu_kips".into()),
        });
    }
    for (n, p) in i.point_loads.iter().enumerate() {
        let name = if p.name.trim().is_empty() { format!("G{}", n + 1) } else { p.name.trim().to_string() };
        let parts: Vec<String> = [("D", p.dead_kips), ("L", p.live_kips), ("Lr", p.roof_live_kips), ("S", p.snow_kips)]
            .iter()
            .filter(|(_, v)| v.abs() > 1e-9)
            .map(|(k, v)| format!("{k} {v:.1}"))
            .collect();
        items.push(Item::Arrow {
            id: format!("point-{n}"),
            at: [p.x_ft.clamp(0.0, lw), hw],
            dir: [0.0, -hw * 0.15],
            text: if parts.is_empty() { name } else { format!("{name}: {} kip", parts.join(" + ")) },
            input: Some("/point_loads".into()),
        });
    }
    items.push(Item::Label {
        id: "reactions".into(),
        at: [lw / 2.0, -0.5],
        text: "base reactions: V, M, P".into(),
        input: None,
    });
    Sketch {
        items,
        warnings: Vec::new(),
        loads: kinds,
        unit: Unit::Feet,
        ..Default::default()
    }
}

/// Where the end zones and the confinement sit on the elevation.
fn boundary_elevation(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let hw = i.hw_ft.max(0.1);
    let left = (i.left.length_in / 12.0).clamp(0.0, lw);
    let right = (i.right.length_in / 12.0).clamp(0.0, (lw - left).max(0.0));
    let conf = i.confinement_ft.clamp(0.0, hw);
    let hu = i.hu_ft.max(0.0);
    let mut items = wall_items(i, lw, hw);
    items.push(Item::Region {
        id: "confinement".into(),
        points: rect(0.0, 0.0, left.max(0.05), conf.max(0.05)),
        fill: Fill::Structure,
    });
    if right > 0.01 {
        items.push(Item::Region {
            id: "confinement-right".into(),
            points: rect(lw - right, 0.0, lw, conf.max(0.05)),
            fill: Fill::Structure,
        });
    }
    items.push(Item::Dim {
        id: "hu".into(),
        a: [lw, 0.0],
        b: [lw, hu.min(hw * 2.0).max(0.05)],
        offset: 0.7,
        text: format!("hu = {:.1} ft", i.hu_ft),
        input: Some("/hu_ft".into()),
    });
    items.push(Item::Label {
        id: "mark-bl".into(),
        at: [left.max(0.2) / 2.0, hw * 0.3],
        text: "BE-L".into(),
        input: Some("/left/bar".into()),
    });
    Sketch {
        items,
        warnings: Vec::new(), ..Default::default()
    }
}

/// One bar on the schedule. Lengths are clear lengths; hooks and laps are added in detailing.
#[derive(Debug, Clone, PartialEq)]
pub struct BarMark {
    pub mark: String,
    pub bar: String,
    pub how: String,
    pub length: String,
    pub place: String,
}

pub fn schedule(i: &SpecialWallInput) -> Vec<BarMark> {
    let cover = i.cover_in.unwrap_or(0.0);
    let v_len = (i.hw_ft * 12.0 - 2.0 * cover).max(0.0) / 12.0;
    let h_len = (i.lw_ft * 12.0 - 2.0 * cover).max(0.0) / 12.0;
    let curtains = if i.curtains.count() == 2 {
        "2 curtains"
    } else {
        "1 curtain"
    };
    let mut rows = vec![
        BarMark {
            mark: "V1".into(),
            bar: i.vertical_bar.label(),
            how: format!("{curtains} @ {:.0} in", i.vertical_spacing_in),
            length: format!("{v_len:.2} ft"),
            place: "Web, vertical".into(),
        },
        BarMark {
            mark: "H1".into(),
            bar: i.horizontal_bar.label(),
            how: format!("{curtains} @ {:.0} in", i.horizontal_spacing_in),
            length: format!("{h_len:.2} ft"),
            place: "Web, horizontal".into(),
        },
        end_mark("BE-L", &i.left, v_len, "Left boundary"),
        end_mark("BE-R", &i.right, v_len, "Right boundary"),
        BarMark {
            mark: "T".into(),
            bar: i.tie_bar.label(),
            how: format!(
                "@ {:.0} in, {} through the thickness, {} along the length",
                i.tie_spacing_in, i.legs_through_thickness, i.legs_along_length
            ),
            length: format!("{:.2} ft", i.confinement_ft.max(0.0)),
            place: "Boundary ties, only where the sheet requires them (18.10.6)".into(),
        },
    ];
    for (n, o) in i.openings.iter().enumerate() {
        let who = if o.name.trim().is_empty() {
            format!("opening {}", n + 1)
        } else {
            o.name.trim().to_string()
        };
        rows.push(BarMark {
            mark: format!("J{}", n + 1),
            bar: o.jamb_bar.label(),
            how: format!("{:.0} each side", o.jamb_count),
            length: format!("{:.2} ft", o.height_ft.max(0.0)),
            place: format!("Jambs of {who}"),
        });
        rows.push(BarMark {
            mark: format!("LA{}", n + 1),
            bar: o.lintel_bar.label(),
            how: format!("{:.0}", o.lintel_count),
            length: format!("{:.2} ft", o.width_ft.max(0.0)),
            place: format!("Above {who}"),
        });
        rows.push(BarMark {
            mark: format!("LB{}", n + 1),
            bar: o.lintel_bar.label(),
            how: format!("{:.0}", o.lintel_count),
            length: format!("{:.2} ft", o.width_ft.max(0.0)),
            place: format!("Below {who}"),
        });
    }
    rows
}

fn end_mark(mark: &str, end: &crate::shearwall::EndInput, length_ft: f64, place: &str) -> BarMark {
    BarMark {
        mark: mark.into(),
        bar: end.bar.label(),
        how: format!("{:.0}", end.count),
        length: format!("{length_ft:.2} ft"),
        place: place.into(),
    }
}

/// Elevation, base section, jamb section and schedule, for every result tab.
pub fn detail_views(i: &SpecialWallInput) -> Vec<View> {
    let mut views = views(i);
    views.push(View {
        id: "schedule".into(),
        title: "Bar schedule".into(),
        sketch: schedule_sketch(i),
    });
    views
}

fn jamb(i: &SpecialWallInput) -> Sketch {
    let tw = (i.tw_in / 12.0).max(0.05);
    let cover_in = i.cover_in.unwrap_or(0.75);
    let cover = (cover_in / 12.0).clamp(0.0, tw / 3.0);
    let opening = i.openings.first();
    let depth = opening.map(|o| o.height_ft.max(0.5)).unwrap_or(4.0);
    let items = vec![
        Item::Region {
            id: "jamb-wall".into(),
            points: rect(0.0, 0.0, 1.5, tw),
            fill: Fill::Concrete,
        },
        Item::Region {
            id: "jamb-opening".into(),
            points: rect(1.5, 0.0, 2.4, tw),
            fill: Fill::Opening,
        },
        Item::Line {
            a: [0.2, cover],
            b: [1.5 - cover, cover],
            stroke: Stroke::Outline,
        },
        Item::Line {
            a: [0.2, tw - cover],
            b: [1.5 - cover, tw - cover],
            stroke: Stroke::Outline,
        },
        Item::Line {
            a: [1.5 - cover, cover],
            b: [1.5 - cover, tw - cover],
            stroke: Stroke::Outline,
        },
        Item::Label {
            id: "jamb-hook".into(),
            at: [1.15, tw / 2.0],
            text: "hook at the opening".into(),
            input: Some("/openings".into()),
        },
        Item::Dim {
            id: "jamb-cover".into(),
            a: [1.5, 0.0],
            b: [1.5, cover.max(0.02)],
            offset: 0.35,
            text: format!("cover {cover_in:.2} in"),
            input: Some("/cover_condition".into()),
        },
        Item::Label {
            id: "jamb-bars".into(),
            at: [0.4, tw + 0.15],
            text: match opening {
                Some(o) => format!(
                    "J {} {:.0} each side, height {depth:.1} ft",
                    o.jamb_bar.label(),
                    o.jamb_count
                ),
                None => "No opening: the hook is the free-edge detail".into(),
            },
            input: Some("/openings".into()),
        },
    ];
    Sketch {
        items,
        warnings: vec![
            "Clear lengths are on the schedule. Add hooks and laps when detailing.".into(),
        ], ..Default::default()
    }
}

fn schedule_sketch(i: &SpecialWallInput) -> Sketch {
    let rows = schedule(i);
    let mut items = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        let y = rows.len() as f64 - n as f64;
        items.push(Item::Label {
            id: format!("sched-{}", row.mark),
            at: [0.0, y],
            text: format!(
                "{}  {}  {}  {}  {}",
                row.mark, row.bar, row.how, row.length, row.place
            ),
            input: None,
        });
    }
    Sketch {
        items,
        warnings: vec!["Mark, bar, count or spacing, clear length, where it goes.".into()], ..Default::default()
    }
}

fn zone_t(thickness: Option<f64>, tw: f64) -> f64 {
    match thickness {
        Some(t) if t > tw => t / 12.0,
        _ => tw / 12.0,
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_walls_own_seismic_force_is_lateral() {
        let i = SpecialWallInput { include_self_weight: true, cs: 0.15, ..SpecialWallInput::starter() };
        let sk = fbd(&i);
        let own = sk.items.iter().find(|x| x.id() == Some("cs-w")).expect("drawn");
        let Item::Arrow { at, dir, .. } = own else { panic!("{own:?}") };
        assert!(dir[0] > 0.0 && dir[1] == 0.0, "pushes sideways, like the other seismic forces: {dir:?}");
        assert!(at[1] > 0.0 && at[1] < i.hw_ft, "at the centroid: {at:?}");
        assert_eq!(sk.loads.get("cs-w"), Some(&LoadColor::Seismic));
    }

    use super::*;
    use crate::shearwall::{SpecialShearwall, SpecialWallInput};
    use ses_calc::Method;

    fn walk_inputs(specs: &[InputSpec], blank: &Value, views: &[View], groups: &[Group]) {
        for spec in specs {
            if spec.group.is_empty() {
                // A table column. Its path is relative to a row.
            } else {
                assert!(groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
                assert!(blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            }
            if let Some(id) = &spec.sketch {
                let drawn = views.iter().any(|v| {
                    v.sketch
                        .items
                        .iter()
                        .any(|item| item.id() == Some(id.as_str()))
                });
                assert!(drawn, "sketch {id} is not drawn");
            }
            for d in &spec.drives {
                assert!(GOVERNING.contains(&d.as_str()), "{d}");
            }
            if let Kind::Table { columns, .. } = &spec.kind {
                walk_inputs(columns, blank, views, groups);
            }
        }
    }

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let example = SpecialWallInput::example();
        let blank = serde_json::to_value(&example).unwrap();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&example);
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        walk_inputs(&s.inputs, &blank, &pictures, &s.groups);
        let out = SpecialShearwall.evaluate(ses_calc::Inputs::new(&blank, &Default::default()));
        assert!(out.is_ok(), "{out:?}");
    }

    #[test]
    fn symmetric_edits_copy_the_left_end() {
        let mut v = serde_json::to_value(SpecialWallInput::example()).unwrap();
        SpecialShearwall.edit(&mut v, "/left/count", json!(8.0));
        assert_eq!(v.pointer("/right/count").and_then(Value::as_f64), Some(8.0));
        SpecialShearwall.edit(&mut v, "/right/length_in", json!(30.0));
        assert_eq!(
            v.pointer("/symmetric").and_then(Value::as_bool),
            Some(false)
        );
        SpecialShearwall.edit(&mut v, "/symmetric", json!(true));
        assert_eq!(
            v.pointer("/right/length_in").and_then(Value::as_f64),
            Some(36.0)
        );
    }
}
