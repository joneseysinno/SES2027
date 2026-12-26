//! The retaining wall described as data: every engineer input with its
//! unit, limits, symbol, governing clause, sketch item and the checks it
//! drives, plus a sketch drawn from the values. Screens and reports are
//! generated from this (see `ses_calc::schema`).

use serde_json::{Value, json};
use ses_calc::loads::{LoadList, RowRule};
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Layout, Schema, SketchPlace, When};
use ses_calc::sketch::{Anchor, Fill, Item, LoadKind as Load, Sketch, Stroke, Unit, View};
use ses_calc::units::Dim;

use crate::inputs::{Inputs, LateralMode, LoadPlace, SeismicMethod, WallType};

const MOMENT: &str = "Moment";
const SHEAR: &str = "Shear";
const BEARING: &str = "Bearing";
const OVERTURNING: &str = "Overturning";
const SLIDING: &str = "Sliding";
const ALL: &[&str] = &[MOMENT, SHEAR, BEARING, OVERTURNING, SLIDING];
const STABILITY: &[&str] = &[BEARING, OVERTURNING, SLIDING];

fn aci(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("aci-318-19", loc, title)
}
fn ibc(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("ibc-2021", loc, title)
}
fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}
fn bowles(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("bowles-5", loc, title)
}

fn cantilever() -> When {
    When::is("/kind", &[json!("Cantilever")])
}
fn propped() -> When {
    When::is("/kind", &[json!("Propped")])
}

fn bars() -> Kind {
    Kind::choice(&[
        ("N3", "#3"),
        ("N4", "#4"),
        ("N5", "#5"),
        ("N6", "#6"),
        ("N7", "#7"),
        ("N8", "#8"),
        ("N9", "#9"),
        ("N10", "#10"),
        ("N11", "#11"),
    ])
}

/// A bar size the engineer may fix, or "Designer" (null) to leave it to the search.
fn bars_or_designer() -> Kind {
    let Kind::Choice { mut options } = bars() else {
        unreachable!()
    };
    options.insert(
        0,
        ses_calc::schema::Choice {
            value: Value::Null,
            label: "Designer".into(),
            about: "Let the design search pick it.".into(),
        },
    );
    Kind::Choice { options }
}

/// A spacing the engineer may fix; blank leaves it to the search.
fn spacing_or_designer() -> Kind {
    Kind::Number {
        dim: Dim::Length,
        unit: "in".into(),
        min: Some(3.0),
        max: Some(24.0),
        optional: true,
    }
}

/// The Bowles soil presets, then "Entered values".
fn soil_presets() -> Kind {
    let mut options: Vec<ses_calc::schema::Choice> = crate::soil::presets()
        .into_iter()
        .map(|p| ses_calc::schema::Choice {
            value: Value::String(p.id.clone()),
            label: format!("{} ({})", p.name, p.uscs),
            about: p.note.clone(),
        })
        .collect();
    options.push(ses_calc::schema::Choice {
        value: Value::String("custom".into()),
        label: "Entered values (report or engineer)".into(),
        about: "Type the soil numbers from the geotechnical report or your own judgement.".into(),
    });
    Kind::Choice { options }
}

fn cover() -> Kind {
    Kind::range(Dim::Length, "in", Some(0.75), Some(4.0))
}

/// Every input a designer sets, grouped as the report reads.
pub fn schema() -> Schema {
    let mut groups = vec![
        Group::new("system", "Wall").view("supports"),
        Group::new("geometry", "Geometry (your design)").view("geometry").note(
            "Click a dimension on the sketch to edit it. These are your sizes: the sheet checks them as entered and the designer never changes them. The optimized design beside them shows the designer's sizes; Use optimized sizes copies them here.",
        ),
        Group::new("soil", "Soil").view("pressure"),
        Group::new("seismic", "Seismic earth pressure")
            .view("seismic")
            .note("IBC 1803.5.12 requires it in Seismic Design Category D, E and F where the wall supports more than 6 ft of backfill."),
        Group::new("stability", "Stability (cantilever)").view("stability").when(cantilever()),
        Group::new("loads", "Loads")
            .view("loads")
            .report("section")
            .note("Add a building surface, link a diaphragm line, or label a load and type D, L, Lr, and S. Top of wall is plf; backfill is psf. Roof live and snow are never added together. Wind and seismic on a gravity line are shown and are not in the stability combinations."),
        Group::new("concrete", "Concrete and reinforcement").view("bars"),
        Group::new("design", "Designer limits"),
        Group::new("whatif", "Your reinforcement").view("bars").note(
            "Bars for your design. Leave a size on Designer and a spacing blank to let the designer choose it for your sizes. Anything you set is used as is and every check runs against it. The optimized design ignores these.",
        ),
    ];
    groups.extend(crate::explain::groups());

    let inputs = vec![
        // --- system ---------------------------------------------------------
        InputSpec::new(
            "/kind",
            "Wall type",
            "system",
            Kind::choice(&[
                ("Cantilever", "Cantilever retaining wall"),
                ("Propped", "Supported at the top (basement wall)"),
            ]),
        )
        .help("Switching type also switches the usual earth pressure: at rest for a wall that cannot yield, active for one that can.")
        .drives(ALL),
        InputSpec::new(
            "/wall/base",
            "Stem base",
            "system",
            Kind::choice(&[("Pinned", "Pinned (free to rotate)"), ("Fixed", "Fixed in the footing")]),
        )
        .when(propped())
        .help("A basement wall is usually taken as pinned at the footing and the floor above.")
        .drives(&[MOMENT, SHEAR]),
        InputSpec::new("/cant/slab", "Slab against the stem at the base", "system", Kind::Toggle)
            .when(cantilever())
            .help("A basement slab cast against the exposed face holds the base horizontally, so sliding is carried by the slab.")
            .drives(&[SLIDING]),
        // --- geometry -------------------------------------------------------
        InputSpec::new(
            "/wall/height",
            "Stem height",
            "geometry",
            Kind::range(Dim::Length, "ft", Some(2.0), Some(30.0)),
        )
        .symbol("H")
        .help("Top of footing to the top of the stem (to the floor that props it, for a basement wall).")
        .sketch("H")
        .drives(ALL),
        InputSpec::new(
            "/wall/backfill",
            "Retained height",
            "geometry",
            Kind::range(Dim::Length, "ft", Some(0.0), Some(30.0)),
        )
        .symbol("h")
        .help("Soil height above the top of footing on the backfill side.")
        .sketch("hb")
        .drives(ALL),
        InputSpec::new(
            "/wall/thickness",
            "Stem thickness",
            "geometry",
            Kind::range(Dim::Length, "in", Some(6.0), Some(36.0)),
        )
        .symbol("t")
        .code(aci("11.3.1.1", "Minimum wall thickness"))
        .sketch("t")
        .drives(&[MOMENT, SHEAR, OVERTURNING]),
        InputSpec::new(
            "/footing/width",
            "Footing width",
            "geometry",
            Kind::range(Dim::Length, "ft", Some(1.0), Some(30.0)),
        )
        .symbol("B")
        .code(aci("13.3.1.1", "Base area from unfactored loads and permissible bearing pressure"))
        .sketch("B")
        .drives(STABILITY),
        InputSpec::new(
            "/footing/heel",
            "Heel (beyond the soil face)",
            "geometry",
            Kind::range(Dim::Length, "in", Some(0.0), Some(240.0)),
        )
        .symbol("L_heel")
        .sketch("heel")
        .drives(&[BEARING, OVERTURNING, SLIDING, MOMENT]),
        InputSpec::new(
            "/footing/thickness",
            "Footing thickness",
            "geometry",
            Kind::range(Dim::Length, "in", Some(8.0), Some(48.0)),
        )
        .symbol("h_f")
        .code(aci("13.3.1.2", "Depth of footing above bottom reinforcement at least 6 in."))
        .sketch("tf")
        .drives(&[SHEAR, MOMENT, OVERTURNING]),
        InputSpec::new(
            "/cant/toe_soil",
            "Soil height on the other side",
            "geometry",
            Kind::range(Dim::Length, "ft", Some(0.0), Some(10.0)),
        )
        .symbol("h_s")
        .when(cantilever())
        .sketch("hs")
        .drives(&[SLIDING, BEARING]),
        InputSpec::new("/cant/both_sides", "Filled on both sides", "geometry", Kind::Toggle)
            .when(cantilever())
            .help("The soil on the other side pushes back. Off: it is weight on the footing only, as while one side is being filled.")
            .drives(ALL),
        InputSpec::new(
            "/cant/slope",
            "Backfill slope",
            "geometry",
            Kind::range(Dim::Angle, "deg", Some(0.0), Some(45.0)),
        )
        .symbol("β")
        .when(cantilever())
        .help("Must be flatter than the soil's friction angle.")
        .code(bowles("11", "Lateral earth pressure: sloping backfill"))
        .sketch("beta")
        .drives(ALL),
        InputSpec::new(
            "/footing/slab",
            "Slab on grade",
            "geometry",
            Kind::range(Dim::Length, "in", Some(0.0), Some(12.0)),
        )
        .help("Drawn; for a basement wall it provides the sliding restraint.")
        .sketch("slab")
        .advanced(),
        // --- soil -----------------------------------------------------------
        InputSpec::new("/soil/preset", "Soil type", "soil", soil_presets())
            .help("A general value from Bowles fills unit weight, friction angle, cohesion and allowable bearing. Entered values keeps what you type.")
            .code(bowles("Table 3-4", "Representative soil values"))
            .drives(ALL),
        InputSpec::new("/footing/gross_bearing", "Bearing on a gross basis", "soil", Kind::Toggle)
            .help("Off (net, the usual reading of a report's qₐ): the soil and surcharge over the soil-side projection are overburden. On (gross): they are footing load. For a basement wall, gross with a deep backfill can need a very wide footing or none at all; the sheet says why.")
            .code(ibc("1806.2", "Presumptive load-bearing values"))
            .drives(&[BEARING]),
        InputSpec::new(
            "/soil/gamma",
            "Unit weight",
            "soil",
            Kind::range(Dim::UnitWeight, "pcf", Some(80.0), Some(150.0)),
        )
        .symbol("γ")
        .drives(ALL),
        InputSpec::new(
            "/soil/phi",
            "Friction angle",
            "soil",
            Kind::range(Dim::Angle, "deg", Some(0.0), Some(45.0)),
        )
        .symbol("φ")
        .code(bowles("11", "Rankine and at-rest coefficients from φ"))
        .drives(ALL),
        InputSpec::new(
            "/soil/cohesion",
            "Cohesion",
            "soil",
            Kind::range(Dim::Pressure, "psf", Some(0.0), Some(2000.0)),
        )
        .symbol("c")
        .advanced()
        .drives(&[SLIDING]),
        InputSpec::new(
            "/soil/q_allow",
            "Allowable bearing pressure",
            "soil",
            Kind::range(Dim::Pressure, "psf", Some(500.0), Some(12000.0)),
        )
        .symbol("q_a")
        .code(ibc("1806.2", "Presumptive load-bearing values"))
        .drives(&[BEARING]),
        InputSpec::new(
            "/soil/lateral",
            "Lateral pressure",
            "soil",
            Kind::choice(&[
                ("AtRest", "At rest, K₀ = 1 − sin φ (wall cannot yield)"),
                ("Active", "Active, Rankine Kₐ (wall can yield)"),
                ("EquivalentFluid", "Equivalent fluid pressure from the report"),
                ("IbcTable", "IBC Table 1610.1 (no geotechnical report)"),
            ]),
        )
        .code(bowles("11", "At-rest and active earth pressure"))
        .drives(ALL),
        InputSpec::new(
            "/soil/ibc_class",
            "Backfill class",
            "soil",
            Kind::choice(&[
                ("GW_GP", "GW, GP: clean gravel"),
                ("GM", "GM: silty gravel"),
                ("GC", "GC: clayey gravel"),
                ("SW_SP", "SW, SP: clean sand"),
                ("SM", "SM: silty sand"),
                ("SM_SC", "SM-SC: silty clayey sand"),
                ("SC", "SC: clayey sand"),
                ("ML", "ML: silt"),
                ("ML_CL", "ML-CL: silt and clay"),
                ("CL", "CL: lean clay"),
            ]),
        )
        .when(When::is("/soil/lateral", &[json!("IbcTable")]))
        .code(ibc("Table 1610.1", "Lateral soil load by soil class"))
        .drives(ALL),
        InputSpec::new("/soil/flexible_top", "Flexible (wood) floor at the top", "soil", Kind::Toggle)
            .when(propped())
            .code(ibc("1610.1", "Flexible diaphragm exception for walls to 8 ft below grade"))
            .drives(ALL),
        InputSpec::new(
            "/soil/efp",
            "Equivalent fluid pressure",
            "soil",
            Kind::range(Dim::UnitWeight, "pcf", Some(20.0), Some(150.0)),
        )
        .symbol("EFP")
        .when(When::is("/soil/lateral", &[json!("EquivalentFluid")]))
        .drives(ALL),
        InputSpec::new(
            "/cant/friction",
            "Base friction coefficient",
            "soil",
            Kind::Number {
                dim: Dim::Ratio,
                unit: String::new(),
                min: Some(0.1),
                max: Some(0.8),
                optional: true,
            },
        )
        .symbol("μ")
        .when(cantilever())
        .help("Leave blank to use tan(⅔ φ).")
        .code(ibc("1806.2", "Lateral sliding resistance"))
        .drives(&[SLIDING]),
        InputSpec::new("/cant/passive", "Count passive resistance at the toe", "soil", Kind::Toggle)
            .when(cantilever())
            .help("Needs soil over the toe that will not be dug out. The sliding factor of safety rises to 2.0.")
            .drives(&[SLIDING]),
        InputSpec::new("/soil/report", "Geotechnical report", "soil", Kind::Text { multiline: false })
            .advanced(),
        // --- seismic --------------------------------------------------------
        InputSpec::new(
            "/soil/seismic",
            "Method",
            "seismic",
            Kind::choice(&[
                ("None", "None (static only)"),
                ("MononobeOkabe", "Mononobe–Okabe"),
                ("SeedWhitman", "Seed–Whitman"),
                ("Wood", "Wood (wall that cannot yield)"),
                ("ReportPressure", "Seismic pressure c·H from the report"),
                ("ReportUniform", "Constant seismic pressure (psf) from the report"),
                ("IncludedInReport", "Included in the reported lateral pressure"),
            ]),
        )
        .code(ibc("1803.5.12", "Seismic lateral earth pressure, SDC D–F"))
        .drives(ALL),
        InputSpec::new(
            "/soil/kh",
            "Horizontal seismic coefficient",
            "seismic",
            Kind::range(Dim::Ratio, "g", Some(0.0), Some(1.0)),
        )
        .symbol("k_h")
        .when(When::is(
            "/soil/seismic",
            &[json!("MononobeOkabe"), json!("SeedWhitman"), json!("Wood"), json!("ReportPressure"), json!("ReportUniform")],
        ))
        .help("⅔ PGA_M for the design earthquake, halved for a wall that can slide or tilt a little.")
        .code(asce("11.8.3", "PGA_M for the geotechnical investigation"))
        .drives(ALL),
        InputSpec::new(
            "/soil/seismic_coef",
            "Seismic pressure coefficient",
            "seismic",
            Kind::range(Dim::UnitWeight, "pcf", Some(0.0), Some(100.0)),
        )
        .symbol("c")
        .when(When::is("/soil/seismic", &[json!("ReportPressure")]))
        .help("Seismic pressure p = c·H, psf per ft of retained height.")
        .drives(ALL),
        InputSpec::new(
            "/soil/seismic_psf",
            "Seismic pressure",
            "seismic",
            Kind::range(Dim::Pressure, "psf", Some(0.0), Some(2000.0)),
        )
        .symbol("p_E")
        .when(When::is("/soil/seismic", &[json!("ReportUniform")]))
        .help("The report's constant seismic pressure, applied as a uniform block over the retained height.")
        .drives(ALL),
        InputSpec::new("/soil/inertia", "Include wall inertia", "seismic", Kind::Toggle)
            .when(When::is_not("/soil/seismic", &[json!("None")]))
            .code(ClauseRef::new("aashto-lrfd-9", "11.6.5.1", "Seismic inertia of the wall and the soil over the heel"))
            .drives(ALL),
        // --- stability (cantilever) ------------------------------------------
        InputSpec::new(
            "/cant/fs_overturning",
            "Required FS, overturning",
            "stability",
            Kind::range(Dim::Ratio, "", Some(1.0), Some(3.0)),
        )
        .symbol("FS_OT")
        .code(ibc("1807.2.3", "Safety factor 1.5 against overturning and sliding"))
        .drives(&[OVERTURNING]),
        InputSpec::new(
            "/cant/fs_sliding",
            "Required FS, sliding",
            "stability",
            Kind::range(Dim::Ratio, "", Some(1.0), Some(3.0)),
        )
        .symbol("FS_S")
        .code(ibc("1807.2.3", "Safety factor 1.5 against overturning and sliding"))
        .drives(&[SLIDING]),
        InputSpec::new(
            "/cant/top_ecc",
            "Eccentricity of loads on top",
            "stability",
            Kind::range(Dim::Length, "in", Some(-24.0), Some(24.0)),
        )
        .symbol("e")
        .help("From the stem centreline, positive toward the exposed face.")
        .advanced()
        .drives(&[MOMENT, OVERTURNING]),
        InputSpec::new(
            "/cant/wind_top",
            "Wind at the top of the stem",
            "stability",
            Kind::range(Dim::LineLoad, "plf", Some(0.0), Some(5000.0)),
        )
        .symbol("W")
        .help("Strength level, from a wall or building above. Checked in both directions.")
        .code(asce("2.3.1", "Strength load combinations"))
        .sketch("wind")
        .drives(ALL),
        InputSpec::new(
            "/cant/seismic_top",
            "Seismic at the top of the stem",
            "stability",
            Kind::range(Dim::LineLoad, "plf", Some(0.0), Some(5000.0)),
        )
        .symbol("E")
        .code(asce("2.3.6", "Load combinations with seismic load effects"))
        .drives(ALL),
        // --- loads ----------------------------------------------------------
        // --- concrete -------------------------------------------------------
        InputSpec::new(
            "/wall/fc",
            "Concrete strength",
            "concrete",
            Kind::range(Dim::Pressure, "psi", Some(2500.0), Some(10000.0)),
        )
        .symbol("f′c")
        .code(aci("19.2.1.1", "Limits for f′c"))
        .drives(&[MOMENT, SHEAR]),
        InputSpec::new(
            "/wall/fy",
            "Reinforcement yield strength",
            "concrete",
            Kind::range(Dim::Pressure, "psi", Some(40000.0), Some(80000.0)),
        )
        .symbol("f_y")
        .code(aci("20.2.2.4", "Nonprestressed deformed reinforcement"))
        .drives(&[MOMENT]),
        InputSpec::new(
            "/wall/gamma_c",
            "Concrete unit weight",
            "concrete",
            Kind::range(Dim::UnitWeight, "pcf", Some(90.0), Some(160.0)),
        )
        .symbol("w_c")
        .advanced()
        .drives(STABILITY),
        InputSpec::new("/wall/cover_inside", "Cover, exposed / interior face", "concrete", cover())
            .code(aci("20.5.1.3.1", "Specified concrete cover"))
            .drives(&[MOMENT, SHEAR]),
        InputSpec::new("/wall/cover_outside", "Cover, soil face", "concrete", cover())
            .code(aci("20.5.1.3.1", "Specified concrete cover: exposed to earth"))
            .drives(&[MOMENT, SHEAR]),
        InputSpec::new("/footing/cover", "Cover, footing bottom", "concrete", cover())
            .code(aci("20.5.1.3.1", "Cast against and permanently in contact with ground: 3 in."))
            .drives(&[MOMENT, SHEAR]),
        InputSpec::new("/footing/top_cover", "Cover, footing top", "concrete", cover())
            .when(cantilever())
            .drives(&[MOMENT]),

        // --- designer -------------------------------------------------------
        InputSpec::new(
            "/design/thickness",
            "Optimized: hold stem thickness",
            "design",
            Kind::Number {
                dim: Dim::Length,
                unit: "in".into(),
                min: Some(6.0),
                max: Some(36.0),
                optional: true,
            },
        )
        .help("For the optimized design only: hold the designer to this stem thickness. Blank lets it choose. Your design always uses the stem thickness under Geometry.")
        .drives(&[MOMENT, SHEAR]),
        InputSpec::new("/design/max_bar", "Largest bar allowed", "design", bars()),
        InputSpec::new(
            "/design/curtain",
            "Stem curtains",
            "design",
            Kind::Choice {
                options: vec![
                    ses_calc::schema::Choice { value: Value::Null, label: "Usual for the wall type".into(), about: "Cantilever: one curtain at the soil face, where the stem is in tension. Basement wall: a curtain at each face.".into() },
                    ses_calc::schema::Choice { value: json!("Double"), label: "Two curtains".into(), about: "A curtain at each face.".into() },
                    ses_calc::schema::Choice { value: json!("Center"), label: "One, centered".into(), about: "A single curtain in the middle of the wall, as most house foundation walls are built.".into() },
                ],
            },
        )
        .help("Usual: one curtain at the soil face of a cantilever, or two when no single-curtain stem passes; two in a basement wall. A cantilever may have one curtain at any thickness (11.7.2.3); the sheet holds one curtain in a basement wall to 10 in.")
        .code(aci("11.7.2.3", "Two layers for walls over 10 in., except cantilever retaining walls"))
        .drives(&[MOMENT]),
        InputSpec::new("/design/curtain_cheapest", "Let the designer pick the cheapest curtain layout", "design", Kind::Toggle)
            .help("Tries two curtains, one at the soil face and one centered, and keeps the cheapest that passes. Overrides the choice above.")
            .when(cantilever())
            .advanced()
            .drives(&[MOMENT]),
        InputSpec::new("/design/utah_table", "Compare with Utah's empirical wall table", "design", Kind::Toggle)
            .code(ClauseRef::new("utah-ibc-2024", "Table 1807.1.6.4", "Empirical foundation walls")),
        // --- reinforcement what-if ----------------------------------------------
        InputSpec::new("/design/overrides/stem_soil/bar", "Stem bars, soil face", "whatif", bars_or_designer())
            .drives(&[MOMENT]),
        InputSpec::new("/design/overrides/stem_soil/spacing", "spacing", "whatif", spacing_or_designer())
            .symbol("s")
            .code(aci("11.7.2.1", "Maximum spacing of longitudinal reinforcement"))
            .drives(&[MOMENT]),
        InputSpec::new("/design/overrides/stem_front/bar", "Stem bars, exposed (interior) face", "whatif", bars_or_designer())
            .drives(&[MOMENT]),
        InputSpec::new("/design/overrides/stem_front/spacing", "spacing", "whatif", spacing_or_designer())
            .symbol("s_front")
            .drives(&[MOMENT]),
        InputSpec::new("/design/overrides/horiz/bar", "Horizontal bars, each face", "whatif", bars_or_designer()),
        InputSpec::new("/design/overrides/horiz/spacing", "spacing", "whatif", spacing_or_designer())
            .symbol("s_horiz")
            .code(aci("11.6.1", "Minimum wall reinforcement")),
        InputSpec::new("/design/overrides/footing_bottom/bar", "Footing bottom bars", "whatif", bars_or_designer())
            .drives(&[MOMENT]),
        InputSpec::new("/design/overrides/footing_bottom/spacing", "spacing", "whatif", spacing_or_designer())
            .symbol("s_bottom")
            .drives(&[MOMENT]),
        InputSpec::new("/design/overrides/footing_top/bar", "Heel top bars", "whatif", bars_or_designer())
            .when(cantilever())
            .drives(&[MOMENT]),
        InputSpec::new("/design/overrides/footing_top/spacing", "spacing", "whatif", spacing_or_designer())
            .symbol("s_top")
            .when(cantilever())
            .drives(&[MOMENT]),
        InputSpec::new("/design/overrides/long_bar", "Footing longitudinal bars", "whatif", bars_or_designer()),
        InputSpec::new(
            "/design/overrides/long_count",
            "number of bars",
            "whatif",
            Kind::Number {
                dim: Dim::Ratio,
                unit: "".into(),
                min: Some(2.0),
                max: Some(40.0),
                optional: true,
            },
        ),
    ];
    let mut inputs = crate::explain::explained(inputs);
    inputs.extend(crate::explain::own_inputs());

    Schema {
        one_picture: None,
        named_cells: Vec::new(),
        loads: vec![
            LoadList::new("/loads/lines", "Loads", "", &[("dead", "D"), ("live", "L"), ("roof_live", "Lr"), ("snow", "S"), ("wind", "W"), ("seismic", "E")])
                .rows(RowRule::Place),
        ],
        groups,
        inputs,
        sketch: true,
        layout: Some(Layout {
            columns: vec![
                vec!["system".into(), "geometry".into(), "loads".into(), "whatif".into(), "design".into()],
                vec![
                    "soil".into(),
                    "seismic".into(),
                    "stability".into(),
                    "concrete".into(),
                    "coefficients".into(),
                    "margins".into(),
                    "factors".into(),
                    "strength".into(),
                    "minimums".into(),
                ],
            ],
            sketch: SketchPlace::Top,
        }),
    }
}

/// Feet and inches to the nearest half inch: 12'-6", 8".
fn ft_in(ft: f64) -> String {
    let total = (ft * 24.0).round() / 2.0;
    let feet = (total / 12.0).trunc();
    let inches = total - feet * 12.0;
    let inch = if inches.fract() == 0.0 {
        format!("{inches:.0}")
    } else {
        format!("{inches:.1}")
    };
    if feet == 0.0 {
        format!("{inch}\"")
    } else {
        format!("{feet:.0}'-{inch}\"")
    }
}

/// The wall drawn from its inputs: footing, stem, backfill, toe soil,
/// slope, slab or diaphragm, loads, and a dimension for each sized input.
/// Origin at the toe end of the top of footing; feet; y up.
pub fn sketch(i: &Inputs) -> Sketch {
    let mut s = Sketch::default();
    let cant = i.kind == WallType::Cantilever;
    let h = i.wall.height.max(0.5);
    let hb = i.wall.backfill.clamp(0.0, h);
    let t = (i.wall.thickness / 12.0).max(0.25);
    let b = i.footing.width.max(t);
    let tf = (i.footing.thickness / 12.0).max(0.25);
    let heel = (i.footing.heel / 12.0).max(0.0);
    let mut toe = b - heel - t;
    if toe < -1e-9 {
        s.warnings.push(format!(
            "The heel ({}) and stem ({}) are wider than the footing ({}): there is no toe.",
            ft_in(heel),
            ft_in(t),
            ft_in(b)
        ));
        toe = 0.0;
    }
    if i.wall.backfill > i.wall.height + 1e-9 {
        s.warnings
            .push("The retained height is above the top of the stem.".into());
    }
    if cant && i.cant.both_sides && i.cant.toe_soil > hb + 1e-9 {
        s.warnings.push("The soil on the other side is higher than the backfill: enter the higher side as the backfill.".into());
    }
    let (x0, x1) = (toe, toe + t); // exposed face, soil face
    let size = h.max(b);
    let off = size * 0.07;

    // Soil behind (drawn first, under the concrete).
    let slope = if cant {
        i.cant.slope.clamp(0.0, 60.0)
    } else {
        0.0
    };
    let run = size * 0.35;
    let rise = run * slope.to_radians().tan();
    let back = b.max(x1 + run) + size * 0.15;
    s.items.push(Item::Region {
        id: "backfill".into(),
        points: vec![
            [x1, -tf],
            [back, -tf],
            [back, hb + rise],
            [x1 + run, hb + rise],
            [x1, hb],
        ],
        fill: Fill::Soil,
    });
    // Soil in front.
    let front = -size * 0.15;
    let hs = if cant { i.cant.toe_soil.max(0.0) } else { 0.0 };
    s.items.push(Item::Region {
        id: "front".into(),
        points: vec![[front, -tf], [x0, -tf], [x0, hs], [front, hs]],
        fill: Fill::Soil,
    });
    s.items.push(Item::Line {
        a: [front, hs],
        b: [x0, hs],
        stroke: Stroke::Ground,
    });
    s.items.push(Item::Line {
        a: [x1, hb],
        b: [x1 + run, hb + rise],
        stroke: Stroke::Ground,
    });
    s.items.push(Item::Line {
        a: [x1 + run, hb + rise],
        b: [back, hb + rise],
        stroke: Stroke::Ground,
    });

    // Concrete.
    s.items.push(Item::Region {
        id: "footing".into(),
        points: vec![[0.0, -tf], [b, -tf], [b, 0.0], [0.0, 0.0]],
        fill: Fill::Concrete,
    });
    s.items.push(Item::Region {
        id: "stem".into(),
        points: vec![[x0, 0.0], [x1, 0.0], [x1, h], [x0, h]],
        fill: Fill::Concrete,
    });

    // Slab on grade and, for a basement wall, the floor that props the top.
    let slab = (i.footing.slab / 12.0).max(0.0);
    let slab_here = !cant || i.cant.slab;
    if slab_here && slab > 0.0 {
        s.items.push(Item::Region {
            id: "slab".into(),
            points: vec![[front, 0.0], [x0, 0.0], [x0, slab], [front, slab]],
            fill: Fill::Concrete,
        });
        s.items.push(Item::Label {
            id: "slab".into(),
            at: [front + size * 0.02, slab + size * 0.02],
            text: format!("slab {}", ft_in(slab)),
            input: Some("/footing/slab".into()),
        });
    }
    if !cant {
        let d = (size * 0.04).max(0.5);
        s.items.push(Item::Region {
            id: "diaphragm".into(),
            points: vec![[front, h - d], [x0, h - d], [x0, h], [front, h]],
            fill: Fill::Structure,
        });
        s.items.push(Item::Label {
            id: "diaphragm".into(),
            at: [front + size * 0.02, h + size * 0.02],
            text: "floor (props the top)".into(),
            input: None,
        });
    }

    // Dimensions.
    s.items.push(Item::Dim {
        id: "H".into(),
        a: [x0, 0.0],
        b: [x0, h],
        offset: (x0 - front) + off * 0.5,
        text: format!("H = {}", ft_in(h)),
        input: Some("/wall/height".into()),
    });
    s.items.push(Item::Dim {
        id: "t".into(),
        a: [x0, h],
        b: [x1, h],
        // Above the load arrow on the stem, when there is one.
        offset: if top_load(i) > 0.0 {
            off * 1.5 + size * 0.12
        } else {
            off
        },
        text: format!("t = {}", ft_in(t)),
        input: Some("/wall/thickness".into()),
    });
    s.items.push(Item::Dim {
        id: "hb".into(),
        a: [back, hb],
        b: [back, 0.0],
        offset: off,
        text: format!("h = {}", ft_in(hb)),
        input: Some("/wall/backfill".into()),
    });
    s.items.push(Item::Dim {
        id: "B".into(),
        a: [b, -tf],
        b: [0.0, -tf],
        offset: off * 2.0,
        text: format!("B = {}", ft_in(b)),
        input: Some("/footing/width".into()),
    });
    if heel > 0.0 {
        s.items.push(Item::Dim {
            id: "heel".into(),
            a: [b, -tf],
            b: [x1, -tf],
            offset: off,
            text: format!("heel {}", ft_in(heel)),
            input: Some("/footing/heel".into()),
        });
    }
    s.items.push(Item::Dim {
        id: "tf".into(),
        a: [0.0, -tf],
        b: [0.0, 0.0],
        offset: off,
        text: ft_in(tf),
        input: Some("/footing/thickness".into()),
    });
    if cant && hs > 0.0 {
        s.items.push(Item::Dim {
            id: "hs".into(),
            a: [front, 0.0],
            b: [front, hs],
            offset: off * 0.6,
            text: format!("h_s = {}", ft_in(hs)),
            input: Some("/cant/toe_soil".into()),
        });
    }
    if cant {
        s.items.push(Item::Label {
            id: "beta".into(),
            at: [x1 + run * 0.55, hb + rise * 0.55 + size * 0.04],
            text: format!("β = {slope:.0}°"),
            input: Some("/cant/slope".into()),
        });
    }

    // Loads: vertical on top of the stem, surcharge on the backfill,
    // horizontal wind at the top of a cantilever stem.
    let top = top_load(i);
    let surcharge: f64 = i
        .loads
        .lines
        .iter()
        .filter(|l| l.place == LoadPlace::Backfill)
        .flat_map(|l| l.contributions())
        .map(|(_, v)| v)
        .sum();
    let arrow = size * 0.12;
    if top > 0.0 {
        s.items.push(Item::Arrow {
            id: "loads".into(),
            at: [(x0 + x1) / 2.0, h],
            dir: [0.0, -arrow],
            text: format!("{top:.0} plf"),
            input: Some("/loads/lines".into()),
        });
    }
    if surcharge > 0.0 {
        for k in 0..3 {
            let x = x1 + run * 0.2 + (back - x1 - run * 0.2) * (k as f64) / 2.0;
            let y = if x < x1 + run {
                hb + rise * (x - x1) / run
            } else {
                hb + rise
            };
            s.items.push(Item::Arrow {
                // The middle arrow carries the label and, when nothing sits on
                // the stem, the link to the load table.
                id: match (k, top > 0.0) {
                    (1, false) => "loads".into(),
                    (1, true) => "surcharge".into(),
                    _ => format!("surcharge{k}"),
                },
                at: [x, y],
                dir: [0.0, -arrow * 0.6],
                text: if k == 1 {
                    format!("{surcharge:.0} psf")
                } else {
                    String::new()
                },
                input: Some("/loads/lines".into()),
            });
        }
    }
    if cant && i.cant.wind_top > 0.0 {
        s.items.push(Item::Arrow {
            id: "wind".into(),
            at: [x0, h * 0.97],
            dir: [arrow, 0.0],
            text: format!("W {:.0} plf", i.cant.wind_top),
            input: Some("/cant/wind_top".into()),
        });
    }
    s
}

/// One picture per input pod: the section (geometry and loads), how the
/// stem is held, the earth pressure, the seismic increment, the stability
/// forces of a cantilever, and the stem bars.
pub fn views(i: &Inputs) -> Vec<View> {
    let mut v = vec![
        View { id: "geometry".into(), title: "Section (click a dimension to edit it)".into(), sketch: sketch(i).in_units(Unit::Feet).without(&["loads", "surcharge*", "wind"]) },
        View { id: "loads".into(), title: "Loads on the wall and the backfill".into(), sketch: sketch(i).in_units(Unit::Feet).tinted("wind", Load::Wind).without(&["H", "t", "hb", "B", "heel", "tf", "hs", "beta"]) },
        View { id: "section".into(), title: "Section and loads".into(), sketch: sketch(i).in_units(Unit::Feet).tinted("wind", Load::Wind) },
        View { id: "supports".into(), title: "How the stem is held".into(), sketch: supports(i) },
        View { id: "pressure".into(), title: "Static earth pressure on the retained height".into(), sketch: pressure(i).tinted("triangle", Load::Earth).tinted("back", Load::Earth) },
        View { id: "seismic".into(), title: "Seismic earth pressure added to the static".into(), sketch: seismic(i).tinted("triangle", Load::Earth).tinted("increment", Load::Seismic).tinted("kh", Load::Seismic) },
        View { id: "bars".into(), title: "Stem bars (plan of a 1 ft strip)".into(), sketch: stem_bars(&with_picked_bars(i)) },
    ];
    if i.kind == WallType::Cantilever {
        v.push(View { id: "stability".into(), title: "Forces for overturning and sliding".into(), sketch: stability(i).tinted("pa", Load::Earth).tinted("pb", Load::Earth).tinted("passive", Load::Reaction).tinted("friction", Load::Reaction).tinted("wind", Load::Wind) });
    }
    v
}

/// The wall with the bars the design uses: those left on Designer are the
/// designer's picks, not what the input happens to hold.
fn with_picked_bars(i: &Inputs) -> Inputs {
    thread_local!(static LAST: ses_calc::recent::Recent<Inputs> = const { ses_calc::recent::Recent::new() });
    let Ok(v) = serde_json::to_value(i) else { return i.clone() };
    LAST.with(|l| l.get(&v, || crate::check_yours(i).inputs))
}

pub fn views_value(input: &Value) -> Vec<View> {
    serde_json::from_value::<Inputs>(input.clone()).map(|i| views(&i)).unwrap_or_default()
}

fn note(id: &str, at: [f64; 2], text: String, size: f64, anchor: Anchor) -> Item {
    Item::Note { id: id.into(), at, text, size, anchor }
}

/// The stem as a line with its supports: a basement wall propped by the
/// floor at the top, a cantilever fixed in its footing.
fn supports(i: &Inputs) -> Sketch {
    let h = i.wall.height.max(1.0);
    let ts = 0.035 * h;
    let mut items = vec![
        Item::Line { a: [0.0, 0.0], b: [0.0, h], stroke: Stroke::Rebar },
        Item::Region { id: "footing".into(), points: vec![[-0.3 * h, -0.12 * h], [0.3 * h, -0.12 * h], [0.3 * h, 0.0], [-0.3 * h, 0.0]], fill: Fill::Concrete },
    ];
    match i.kind {
        WallType::Propped => {
            items.push(Item::Region { id: "floor".into(), points: vec![[-0.45 * h, h - 0.04 * h], [0.0, h - 0.04 * h], [0.0, h], [-0.45 * h, h]], fill: Fill::Structure });
            items.push(note("kind", [0.08 * h, h * 0.97], "propped by the floor diaphragm".into(), ts, Anchor::Start));
            items.push(note("base", [0.08 * h, 0.05 * h], "base: footing and slab".into(), ts, Anchor::Start));
            items.push(Item::Arrow { id: "top-r".into(), at: [0.0, h], dir: [0.15 * h, 0.0], text: String::new(), input: None });
        }
        WallType::Cantilever => {
            items.push(note("kind", [0.08 * h, h * 0.97], "free at the top".into(), ts, Anchor::Start));
            items.push(note("base", [0.08 * h, 0.05 * h], "fixed in the footing".into(), ts, Anchor::Start));
        }
    }
    items.push(Item::Dim { id: "H".into(), a: [0.0, 0.0], b: [0.0, h], offset: 0.35 * h, text: format!("H = {}", ft_in(h)), input: Some("/wall/height".into()) });
    Sketch { items, warnings: Vec::new(), ..Default::default() }
}

/// The coefficient the soil inputs give, and the triangle it makes.
fn pressure(i: &Inputs) -> Sketch {
    let h = i.wall.height.max(1.0);
    let hb = i.wall.backfill.clamp(0.0, h).max(0.1);
    let phi = i.soil.phi.to_radians();
    let (k, kname) = match i.soil.lateral {
        LateralMode::AtRest => (1.0 - phi.sin(), "K0 = 1 − sin φ"),
        LateralMode::Active => ((std::f64::consts::FRAC_PI_4 - phi / 2.0).tan().powi(2), "Ka = tan²(45° − φ/2)"),
        LateralMode::EquivalentFluid => (f64::NAN, "EFP from the report"),
        LateralMode::IbcTable => (f64::NAN, "IBC Table 1610.1"),
    };
    let efp = if k.is_finite() { k * i.soil.gamma } else { i.fluid_pcf() };
    let p = efp * hb;
    let w = 0.45 * h;
    let ts = 0.035 * h;
    let mut items = vec![
        Item::Region { id: "stem".into(), points: vec![[-0.06 * h, 0.0], [0.0, 0.0], [0.0, h], [-0.06 * h, h]], fill: Fill::Concrete },
        Item::Region { id: "triangle".into(), points: vec![[0.0, hb], [0.0, 0.0], [w, 0.0]], fill: Fill::Diagram },
        Item::Dim { id: "hb".into(), a: [0.0, 0.0], b: [0.0, hb], offset: 0.12 * h, text: format!("retained {}", ft_in(hb)), input: Some("/wall/backfill".into()) },
        note("p", [w + 0.03 * h, 0.03 * h], format!("{} psf", p.round()), ts, Anchor::Start),
    ];
    if crate::cantilever::pushes_back(i) {
        let hs = i.cant.toe_soil.min(h);
        let (x, wb) = (-0.06 * h, w * (hs / hb).min(1.0));
        items.push(Item::Region { id: "back".into(), points: vec![[x, hs], [x, 0.0], [x - wb, 0.0]], fill: Fill::Diagram });
        items.push(note("pb", [x - wb - 0.03 * h, 0.03 * h], format!("{} psf", (efp * hs).round()), ts, Anchor::End));
        items.push(Item::Dim { id: "hs".into(), a: [x - wb - 0.2 * h, 0.0], b: [x - wb - 0.2 * h, hs], offset: 0.12 * h, text: format!("other side {}", ft_in(hs)), input: Some("/cant/toe_soil".into()) });
        // Each height beside its own side, clear of the pressures.
        for it in &mut items {
            if let Item::Dim { id, a, b, offset, .. } = it
                && id.as_str() == "hb"
            {
                // Dimension lines stand to the left of their direction.
                (*a, *b) = ([w + 0.2 * h, hb], [w + 0.2 * h, 0.0]);
                *offset = 0.12 * h;
            }
        }
    }
    let lines = if k.is_finite() {
        vec![
            format!("{kname} = {k:.3}  (φ = {:.0}°)", i.soil.phi),
            format!("EFP = K·γ = {k:.3} × {:.0} = {efp:.1} pcf", i.soil.gamma),
        ]
    } else {
        vec![format!("{kname}: {efp:.0} pcf")]
    };
    for (n, t) in lines.into_iter().enumerate() {
        items.push(note(&format!("k{n}"), [0.0, -0.1 * h - n as f64 * 1.6 * ts], t, ts, Anchor::Start));
    }
    items.push(note("qa", [0.0, -0.1 * h - 2.0 * 1.6 * ts], format!("Allowable bearing {:.0} psf", i.soil.q_allow), ts, Anchor::Start));
    Sketch { items, warnings: Vec::new(), ..Default::default() }
}

/// The added seismic pressure by method: an inverted triangle (Seed–Whitman,
/// Mononobe–Okabe increment), a resultant at 0.58H (Wood) or a block (report).
fn seismic(i: &Inputs) -> Sketch {
    let h = i.wall.height.max(1.0);
    let hb = i.wall.backfill.clamp(0.0, h).max(0.1);
    let w = 0.4 * h;
    let ts = 0.035 * h;
    let m = i.soil.seismic;
    let mut items = vec![
        Item::Region { id: "stem".into(), points: vec![[-0.06 * h, 0.0], [0.0, 0.0], [0.0, h], [-0.06 * h, h]], fill: Fill::Concrete },
    ];
    let mut warnings = Vec::new();
    match m {
        SeismicMethod::None | SeismicMethod::IncludedInReport => {
            warnings.push(format!("{}: no added seismic pressure.", m.name()));
        }
        SeismicMethod::SeedWhitman | SeismicMethod::MononobeOkabe => {
            items.push(Item::Region { id: "increment".into(), points: vec![[0.0, 0.0], [0.0, hb], [w, hb]], fill: Fill::Diagram });
            items.push(Item::Arrow { id: "kh".into(), at: [0.0, 0.6 * hb], dir: [-0.25 * h, 0.0], text: format!("ΔP_AE at 0.6H, k_h = {:.3}", i.soil.kh), input: Some("/soil/kh".into()) });
        }
        SeismicMethod::Wood => {
            items.push(Item::Region { id: "increment".into(), points: vec![[0.0, 0.0], [0.0, hb], [w, hb], [w, 0.0]], fill: Fill::Diagram });
            items.push(Item::Arrow { id: "kh".into(), at: [0.0, 0.58 * hb], dir: [-0.25 * h, 0.0], text: format!("ΔP_E = k_h γ H² at 0.58H, k_h = {:.3}", i.soil.kh), input: Some("/soil/kh".into()) });
        }
        SeismicMethod::ReportPressure | SeismicMethod::ReportUniform => {
            let p = if m == SeismicMethod::ReportUniform { i.soil.seismic_psf } else { i.soil.seismic_coef * hb };
            items.push(Item::Region { id: "increment".into(), points: vec![[0.0, 0.0], [0.0, hb], [w, hb], [w, 0.0]], fill: Fill::Diagram });
            items.push(note("p", [w / 2.0, hb / 2.0], format!("{p:.0} psf"), ts, Anchor::Middle));
        }
    }
    items.push(note("method", [0.0, -0.1 * h], m.name().to_string(), ts, Anchor::Start));
    if i.soil.inertia {
        items.push(note("inertia", [0.0, -0.1 * h - 1.6 * ts], "plus the wall's own inertia".into(), ts, Anchor::Start));
    }
    Sketch { items, warnings, ..Default::default() }
}

/// A cantilever's footing with the forces that tip and slide it.
fn stability(i: &Inputs) -> Sketch {
    let mut s = sketch(i);
    let h = i.wall.height.max(0.5);
    let b = i.footing.width.max(0.5);
    let size = h.max(b);
    let ts = 0.035 * size;
    let tf = (i.footing.thickness / 12.0).max(0.25);
    s.items.push(Item::Arrow { id: "pa".into(), at: [b * 0.98, (h + tf) / 3.0 - tf], dir: [-0.18 * size, 0.0], text: "Pa at H/3".into(), input: None });
    s.items.push(Item::Arrow { id: "friction".into(), at: [b / 2.0, -tf - 0.05 * size], dir: [0.18 * size, 0.0], text: "friction".into(), input: Some("/cant/friction".into()) });
    s.items.push(note("fs", [b / 2.0, -tf - 0.22 * size], format!("FS overturning ≥ {:.2}, FS sliding ≥ {:.2}", i.cant.fs_overturning, i.cant.fs_sliding), ts, Anchor::Middle));
    if crate::cantilever::pushes_back(i) {
        let hs = i.cant.toe_soil;
        s.items.push(Item::Arrow { id: "pb".into(), at: [0.0, (hs + tf) / 3.0 - tf], dir: [0.18 * size * ((hs + tf) / (i.wall.backfill.min(h) + tf)).min(1.0).powi(2).max(0.3), 0.0], text: "push back".into(), input: Some("/cant/toe_soil".into()) });
    }
    if i.cant.passive {
        s.items.push(Item::Arrow { id: "passive".into(), at: [0.0, -tf / 2.0], dir: [0.12 * size, 0.0], text: "passive".into(), input: Some("/cant/passive".into()) });
    }
    s
}

/// A 1 ft strip of the stem in plan: the layers at their covers.
fn stem_bars(i: &Inputs) -> Sketch {
    let t = (i.wall.thickness).max(4.0); // in
    let wd = 12.0;
    let ts = 0.045 * t.max(wd);
    let mut items = vec![
        Item::Region { id: "stem".into(), points: vec![[0.0, 0.0], [wd, 0.0], [wd, t], [0.0, t]], fill: Fill::Concrete },
        note("soil-face", [wd + 0.6, t], "soil face".into(), ts, Anchor::Start),
        note("exposed-face", [wd + 0.6, 0.0], "exposed face".into(), ts, Anchor::Start),
    ];
    let lay = |l: &crate::rebar::Layer| format!("{} @ {} in", l.bar.label(), crate::rebar::trim(l.spacing));
    // The soil face is at y = t, the exposed (interior) face at 0.
    if crate::cantilever::single(i) {
        let y = t - crate::cantilever::soil_layer_pos(i);
        items.push(Item::Line { a: [0.0, y], b: [wd, y], stroke: Stroke::Rebar });
        items.push(Item::Label { id: "outside".into(), at: [wd / 2.0, y + 1.2 * ts], text: format!("vertical, one curtain {}", lay(&i.wall.vert_outside)), input: Some("/wall/vert_outside".into()) });
        return bars_sketch(i, items, lay(&i.wall.horiz));
    }
    let yi = i.wall.cover_inside + i.wall.vert_inside.bar.dia() / 2.0;
    items.push(Item::Line { a: [0.0, yi], b: [wd, yi], stroke: Stroke::Rebar });
    items.push(Item::Label { id: "inside".into(), at: [wd / 2.0, yi + 1.2 * ts], text: format!("vertical, exposed side {}", lay(&i.wall.vert_inside)), input: Some("/wall/vert_inside".into()) });
    if i.wall.vert_outside.spacing > 0.0 {
        let yo = t - i.wall.cover_outside - i.wall.vert_outside.bar.dia() / 2.0;
        items.push(Item::Line { a: [0.0, yo], b: [wd, yo], stroke: Stroke::Rebar });
        items.push(Item::Label { id: "outside".into(), at: [wd / 2.0, yo - 1.2 * ts], text: format!("vertical, soil side {}", lay(&i.wall.vert_outside)), input: Some("/wall/vert_outside".into()) });
    }
    bars_sketch(i, items, lay(&i.wall.horiz))
}

/// The bar section with its thickness and the notes under it.
fn bars_sketch(i: &Inputs, mut items: Vec<Item>, horiz: String) -> Sketch {
    let t = i.wall.thickness.max(4.0);
    items.push(Item::Dim { id: "t".into(), a: [0.0, 0.0], b: [0.0, t], offset: 1.5, text: format!("t = {} in", crate::rebar::trim(i.wall.thickness)), input: Some("/wall/thickness".into()) });
    let mut warnings = vec![format!("Horizontal {horiz}; f′c = {:.0} psi, fy = {:.0} psi.", i.wall.fc, i.wall.fy)];
    if i.wall.thickness <= 0.0 {
        warnings.push("Enter a stem thickness.".into());
    }
    Sketch { items, warnings, ..Default::default() }
}

/// Draw from stored JSON; unreadable input draws nothing.
/// Line load on top of the stem, plf (the sum of the top load lines).
fn top_load(i: &Inputs) -> f64 {
    i.loads
        .lines
        .iter()
        .filter(|l| l.place == LoadPlace::WallTop)
        .flat_map(|l| l.contributions())
        .map(|(_, v)| v)
        .sum()
}

pub fn sketch_value(input: &Value) -> Option<Sketch> {
    serde_json::from_value::<Inputs>(input.clone())
        .ok()
        .map(|i| sketch(&i))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::Inputs;

    /// The picture of the stem names the bars the design uses.
    #[test]
    fn the_stem_picture_shows_the_picked_bars() {
        let i = Inputs::foundation_example().with_optimized_sizes();
        let picked = crate::check_yours(&i).inputs.wall.vert_outside;
        assert_ne!(picked, i.wall.vert_outside, "the case needs a pick that differs");
        let text = format!("one curtain {} @ {} in", picked.bar.label(), crate::rebar::trim(picked.spacing));
        let bars = views(&i).into_iter().find(|v| v.id == "bars").unwrap();
        assert!(bars.sketch.items.iter().any(|x| matches!(x, Item::Label { text: t, .. } if t.contains(&text))), "{text}");
    }

    #[test]
    fn every_path_in_the_schema_exists_in_both_examples() {
        let s = schema();
        for example in [Inputs::cantilever_example(), Inputs::default()] {
            let v = serde_json::to_value(&example).unwrap();
            for spec in &s.inputs {
                if spec.path.starts_with("/design/overrides/") || spec.path.starts_with("/own/") {
                    // Left out until the engineer fixes a bar (see the next
                    // test) or sets a value of their own.
                    continue;
                }
                if spec.path == "/design/curtain"
                    || spec.path == "/design/curtain_cheapest"
                    || spec.path == "/soil/seismic_psf"
                {
                    // Left out until the engineer fixes the layout.
                    continue;
                }
                if spec.path == "/cant/friction" || spec.path == "/design/thickness" {
                    // Option<f64>: present as null.
                    assert!(v.pointer(&spec.path).is_some(), "{}", spec.path);
                    continue;
                }
                assert!(v.pointer(&spec.path).is_some(), "missing {}", spec.path);
            }
            assert!(s.validate(&v).is_empty(), "{:?}", s.validate(&v));
        }
    }

    #[test]
    fn every_what_if_field_can_be_set_and_cleared_from_the_form() {
        use ses_calc::Method;
        let m = crate::RetainingWall;
        let s = schema();
        for spec in s
            .inputs
            .iter()
            .filter(|i| i.path.starts_with("/design/overrides/"))
        {
            let mut v = serde_json::to_value(Inputs::cantilever_example()).unwrap();
            let value = if spec.path.ends_with("/spacing") || spec.path.ends_with("long_count") {
                json!(8.0)
            } else {
                json!("N6")
            };
            m.edit(&mut v, &spec.path, value);
            let i: Inputs = serde_json::from_value(v.clone()).expect(&spec.path);
            assert!(!i.design.overrides.is_empty(), "{}", spec.path);
            assert!(s.validate(&v).is_empty(), "{:?}", s.validate(&v));
            m.edit(&mut v, &spec.path, Value::Null);
            let i: Inputs = serde_json::from_value(v).expect(&spec.path);
            assert!(i.design.overrides.is_empty(), "{}", spec.path);
        }
    }

    #[test]
    fn every_group_and_sketch_link_is_real() {
        let s = schema();
        let sketch = sketch(&Inputs::cantilever_example());
        for spec in &s.inputs {
            assert!(
                s.groups.iter().any(|g| g.id == spec.group),
                "{}",
                spec.group
            );
            if let Some(id) = &spec.sketch {
                if id == "slab" || id == "wind" {
                    continue; // drawn only when present
                }
                assert!(
                    sketch.items.iter().any(|i| i.id() == Some(id.as_str())),
                    "no sketch item {id}"
                );
            }
        }
        let labels: Vec<_> = crate::governing(
            &crate::evaluate_retaining_wall(
                &Inputs::cantilever_example(),
                &ses_criteria::DesignCriteria::default(),
            )
            .sheet,
        )
        .into_iter()
        .map(|g| g.label)
        .collect();
        for spec in &s.inputs {
            for d in &spec.drives {
                assert!(ALL.contains(&d.as_str()), "{d}");
            }
        }
        for l in labels {
            assert!(
                ALL.contains(&l.as_str()),
                "governing label {l} is not in the schema"
            );
        }
    }

    #[test]
    fn the_sketch_follows_the_inputs() {
        let mut i = Inputs::cantilever_example();
        let a = sketch(&i);
        i.wall.height = 20.0;
        let b = sketch(&i);
        let h = |s: &Sketch| match s.item_for_input("/wall/height") {
            Some(Item::Dim { b, .. }) => b[1],
            _ => panic!("no H"),
        };
        assert_eq!(h(&a), 12.0);
        assert_eq!(h(&b), 20.0);
        assert!(a.warnings.is_empty());
        i.footing.heel = 200.0;
        assert!(!sketch(&i).warnings.is_empty(), "heel wider than footing");
    }

    #[test]
    fn feet_and_inches() {
        assert_eq!(ft_in(12.0), "12'-0\"");
        assert_eq!(ft_in(14.0 / 12.0), "1'-2\"");
        assert_eq!(ft_in(8.0 / 12.0), "8\"");
        assert_eq!(ft_in(12.5), "12'-6\"");
    }
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    #[test]
    fn every_group_finds_its_picture() {
        for i in [Inputs::default(), Inputs::cantilever_example()] {
            let v = views(&i);
            let value = serde_json::to_value(&i).unwrap();
            for g in schema().groups.iter().filter(|g| g.applies(&value)) {
                if let Some(id) = &g.view {
                    let pic = v.iter().find(|x| &x.id == id);
                    assert!(pic.is_some(), "{} has no picture {id}", g.id);
                }
            }
        }
    }
}
