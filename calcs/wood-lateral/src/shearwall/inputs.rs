//! Every input of the wood shear wall, one card for each category
//! (ADR 0138). The page builds itself from this. What the check assumes is a
//! blank box that shows the value in use; typing in it replaces that value.

use serde_json::{Value, json};
use ses_calc::loads::LoadList;
use ses_calc::own_form;
use ses_calc::schema::{Choice, ClauseRef, Group, InputSpec, Kind, Layout, Schema, SketchPlace, When};
use ses_calc::units::Dim;
use ses_wood::lumber::{grade_choices, species_choices};
use ses_wood::shearwall::HoldownKind;

const ALL: &[&str] = &["Aspect ratio", "Shear", "Hold-down", "Straps", "Tension", "Compression", "Plate bearing", "Anchorage", "Drift"];
const DRAWINGS: &str = "The drawings.";

fn sdpws(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("sdpws-2021", loc, title)
}

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn nds(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("nds-2024", loc, title)
}

fn table_a() -> ClauseRef {
    sdpws("Table 4.3A", "Nominal unit shear capacities for wood-frame shear walls")
}

fn table_c() -> ClauseRef {
    sdpws("Table 4.3C", "Nominal unit shear capacities for gypsum and plaster walls")
}

fn t4a() -> ClauseRef {
    nds("Table 4A", "Reference design values")
}

fn deflection() -> ClauseRef {
    sdpws("Eq. 4.3-1", "Shear wall deflection")
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(ALL)
}

fn opt(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::optional(dim, unit)).drives(ALL)
}

fn choice(path: &str, label: &str, group: &str, options: &[(&str, &str)]) -> InputSpec {
    InputSpec::new(path, label, group, Kind::choice(options)).drives(ALL)
}

fn toggle(path: &str, label: &str, group: &str) -> InputSpec {
    InputSpec::new(path, label, group, Kind::Toggle).drives(ALL)
}

fn own(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    own_form::own(field, symbol, label, group, unit, dim).drives(ALL)
}

fn col(path: &str, label: &str) -> InputSpec {
    InputSpec::new(path, label, "", Kind::number(Dim::Length, "ft")).basis(DRAWINGS)
}

fn method() -> Vec<InputSpec> {
    let mut m = choice(
        "/method",
        "Design method",
        "method",
        &[("segmented", "Segmented"), ("perforated", "Perforated"), ("force_transfer", "Force transfer around openings"), ("portal_frame", "Portal frame with hold-downs")],
    );
    if let Kind::Choice { options } = &mut m.kind {
        let about = [
            "Only full-height segments resist shear, each with its own hold-downs (SDPWS 4.3.5.1).",
            "The whole wall, openings and all, with the capacity reduced by Co for the openings; hold-downs at the wall ends only (SDPWS 4.3.5.3).",
            "Straps and blocking carry forces around each opening, so the piers and the sheathing above and below act together (SDPWS 4.3.5.2).",
            "Narrow legs beside a garage door, sheathed up over a deep wood header and strapped to the concrete. A tested assembly: its capacity is a table (APA TT-100).",
        ];
        for (o, a) in options.iter_mut().zip(about) {
            o.about = a.into();
        }
    }
    vec![
        m.help("How the wall resists shear around its openings. Perforated and force transfer need blocked wood structural panels.")
            .example("Segmented for a wall with doors; perforated to save hold-downs where windows are few; a portal frame where the legs are too narrow to stand alone.")
            .note("The results show the wall worked all four ways.")
            .code(sdpws("4.3.5", "Shear wall types")),
    ]
}

/// Every way but the portal frame, which brings its own sheathing.
fn panels() -> When {
    When::is_not("/method", &[json!("portal_frame")])
}

fn portal() -> When {
    When::is("/method", &[json!("portal_frame")])
}

fn geometry() -> Vec<InputSpec> {
    let g = "geometry";
    vec![
        num("/length_ft", "Wall length", g, "ft", Dim::Length).symbol("L").sketch("L").help("End to end, openings included.").example("16.").basis(DRAWINGS),
        num("/height_ft", "Wall height", g, "ft", Dim::Length)
            .symbol("h")
            .sketch("h")
            .help("From the sill plate to the top of the top plate.")
            .example("9 + 1.125/12 for a 9 ft stud wall with plates.")
            .code(sdpws("4.3.4", "Shear wall aspect ratios")),
        InputSpec::new(
            "/openings",
            "Openings",
            g,
            Kind::Table {
                columns: vec![
                    col("/x_ft", "x").help("From the left end of the wall to the opening's left edge.").example("4."),
                    col("/width_ft", "Width").help("Rough opening width.").example("3."),
                    col("/sill_ft", "Sill").help("Height of the sill above the floor.").example("0 for a door, 3 for a window."),
                    col("/height_ft", "Height").help("Of the opening.").example("6 + 8/12 for a door."),
                ],
                blank: json!({ "x_ft": 4.0, "width_ft": 3.0, "sill_ft": 0.0, "height_ft": 7.0 }),
            },
        )
        .drives(ALL)
        .help("The full-height pieces between openings are the piers.")
        .example("One row for each door and window.")
        .code(sdpws("4.3.5", "Shear wall types"))
        .note("The pieces above and below an opening count only in a perforated or force-transfer wall."),
        line_walls(),
        line_openings(),
        opt("/portal_height_ft", "Portal frame height", g, "ft", Dim::Length)
            .when(portal())
            .symbol("hp")
            .help("From the sill plate to the top of the header, where a short wall stands on the header. Blank: the wall's height.")
            .example("9.")
            .basis("APA Technical Topic TT-100, Table 1: 10 ft at most."),
    ]
}

/// The rest of the line: walls that share its shear with this one.
fn line_walls() -> InputSpec {
    let mut kind = choice("/method", "Kind", "", &[("segmented", "Segmented"), ("perforated", "Perforated"), ("force_transfer", "Force transfer"), ("portal_frame", "Portal frame")])
        .help("How this wall carries its shear past its openings.")
        .example("Perforated.")
        .code(sdpws("4.3.5", "Shear wall types"));
    kind.drives.clear();
    InputSpec::new(
        "/line_walls",
        "Other walls in this line",
        "line",
        Kind::Table {
            columns: vec![
                kind,
                col("/length_ft", "Length").help("End to end, its openings included.").example("12."),
                col("/height_ft", "Height").help("From its sill plate to the top of its top plate.").example("11 beside a 9 ft wall."),
                InputSpec::new("/dead_plf", "Dead", "", Kind::optional(Dim::LineLoad, "plf")).help("On this wall. Blank: the same as the main wall.").example("120.").basis(DRAWINGS),
            ],
            blank: json!({ "method": "segmented", "length_ft": 8.0, "height_ft": 9.0, "dead_plf": null }),
        },
    )
    .drives(ALL)
    .help("The wall described above is the main wall; these are walls 1, 2 and so on. Leave it empty when this wall stands alone in its line.")
    .example("One row for each wall that is built apart: another kind, or another height.")
    .code(sdpws("4.3.5.5.1", "Shear distribution to shear walls in a line"))
    .note("They all move the same at the top, so the stiffer wall takes more. Each has this sheet's sheathing, posts, kind of hold-down and sill bolts, and is checked in full.")
}

fn line_openings() -> InputSpec {
    InputSpec::new(
        "/line_openings",
        "Openings in the other walls",
        "line",
        Kind::Table {
            columns: vec![
                InputSpec::new("/wall", "Wall", "", Kind::Number { dim: Dim::Ratio, unit: String::new(), min: Some(1.0), max: None, optional: false }).help("Number of the wall it is in.").example("1 for the first row above.").basis(DRAWINGS),
                col("/x_ft", "x").help("From the left end of that wall to the opening's left edge.").example("4."),
                col("/width_ft", "Width").help("Rough opening width.").example("3."),
                col("/sill_ft", "Sill").help("Height of the sill above the floor.").example("0 for a door, 3 for a window."),
                col("/height_ft", "Height").help("Of the opening.").example("4."),
            ],
            blank: json!({ "wall": 1, "x_ft": 3.0, "width_ft": 3.0, "sill_ft": 3.0, "height_ft": 4.0 }),
        },
    )
    .drives(ALL)
    .help("Doors and windows of walls 1, 2 and so on in the table above.")
    .example("One row for each.")
    .code(sdpws("4.3.5", "Shear wall types"))
}

/// The boxes of one side's sheathing. Which show depends on its material.
fn side(s: &str, group: &str) -> Vec<InputSpec> {
    let at = |f: &str| format!("/side_{s}/{f}");
    let is = |kind: &str| When::is(&at("kind"), &[json!(kind)]);
    let (panel, gypsum, fiber, plaster) = (is("wood_structural_panel"), is("gypsum"), is("fiberboard"), is("plaster"));
    let mut kind = choice(
        &at("kind"),
        "Sheathing",
        group,
        &[
            ("wood_structural_panel", "Wood structural panel"),
            ("gypsum", "Gypsum"),
            ("fiberboard", "Structural fiberboard"),
            ("plaster", "Portland cement plaster"),
            ("lumber", "Lumber sheathing"),
        ],
    );
    let mut kind_example = "Wood structural panel: OSB or plywood.";
    if s == "b" {
        if let Kind::Choice { options } = &mut kind.kind {
            options.insert(0, Choice { value: Value::Null, label: "None".into(), about: "Only side A is counted.".into() });
        }
        kind_example = "None for most outside walls; gypsum on the inside face may be added to wood panels.";
    }
    let kind = kind
        .help("Material that carries the shear on this face.")
        .example(kind_example)
        .code(sdpws("4.3.3", "Unit shear capacities"))
        .note("Two faces alike add up. Gypsum or plaster adds to wood panels on piers up to 2:1. Otherwise only the stronger face counts.");
    vec![
        kind,
        choice(&at("grade"), "Panel grade", group, &[("structural_i", "Structural I"), ("rated_sheathing", "Rated Sheathing")])
            .when(panel.clone())
            .help("The grade stamp on the panel.")
            .example("Rated Sheathing for ordinary OSB.")
            .code(table_a()),
        choice(&at("material"), "Panel", group, &[("osb", "OSB"), ("plywood", "Plywood")])
            .when(panel.clone())
            .help("Strength is the same; stiffness Ga is not.")
            .example("OSB for most walls.")
            .code(table_a()),
        choice(&at("thickness"), "Thickness", group, &[("t3_8", "3/8 in"), ("t7_16", "7/16 in"), ("t15_32", "15/32 in"), ("t19_32", "19/32 in")])
            .when(panel.clone())
            .help("Nominal panel thickness.")
            .example("7/16 in.")
            .code(table_a()),
        choice(&at("nail"), "Nail", group, &[("n6d", "6d common"), ("n8d", "8d common"), ("n10d", "10d common")])
            .when(panel.clone())
            .help("Common nails, or galvanized box. A sinker of the same pennyweight is thinner.")
            .example("8d common is 0.131 × 2-1/2 in.")
            .code(table_a()),
        choice(&at("spacing"), "Edge nailing", group, &[("s6", "6 in"), ("s4", "4 in"), ("s3", "3 in"), ("s2", "2 in")])
            .when(panel.clone())
            .help("Nail spacing along every panel edge. The field is 12 in.")
            .example("6 in for light loads, 4 in for more.")
            .code(table_a())
            .note("3 in and 2 in need 3 in framing at panel edges, which is set for you."),
        choice(&at("face"), "Framing at panel edges", group, &[("two_inch", "2 in nominal"), ("three_inch", "3 in nominal")])
            .when(panel.clone())
            .help("Width of the framing that two panels share.")
            .example("3 in nominal, or two 2x studs nailed together, with nails at 3 in or closer.")
            .code(table_a()),
        toggle(&at("blocked"), "Blocked", group)
            .when(panel.clone())
            .help("Every horizontal panel edge is nailed to blocking.")
            .example("Yes for panels on their side; panels as tall as the wall need none and count as blocked.")
            .code(table_a()),
        toggle(&at("inside_face_holdown"), "Hold-down on the inside face", group)
            .when(panel)
            .help("Takes 0.92 of the capacity with 10d nails.")
            .example("No for a hold-down centred on the post.")
            .code(table_a()),
        choice(&at("thickness"), "Thickness", group, &[("half", "1/2 in"), ("five_eighths", "5/8 in")])
            .when(gypsum.clone())
            .help("Of the gypsum board.")
            .example("5/8 in in a one-hour wall.")
            .code(table_c()),
        choice(&at("fastener"), "Fastener", group, &[("nail", "Nail"), ("screw", "Screw")])
            .when(gypsum.clone())
            .help("What holds the board to the studs.")
            .example("Screw for most drywall.")
            .code(table_c()),
        choice(&at("edge_spacing"), "Edge spacing", group, &[("s7", "7 in"), ("s4", "4 in")])
            .when(gypsum.clone())
            .help("Fastener spacing along the board's edges.")
            .example("7 in.")
            .code(table_c()),
        toggle(&at("blocked"), "Blocked", group)
            .when(gypsum.clone())
            .help("Every board edge is on framing or blocking.")
            .example("No for most drywall.")
            .code(table_c()),
        choice(&at("orientation"), "Board direction", group, &[("parallel", "Parallel to studs"), ("perpendicular", "Perpendicular to studs")])
            .when(gypsum)
            .help("For the record: the table values used do not depend on it.")
            .example("Perpendicular for most drywall.")
            .code(table_c()),
        choice(&at("thickness"), "Thickness", group, &[("half", "1/2 in"), ("twenty_five_thirty_seconds", "25/32 in")])
            .when(fiber.clone())
            .help("Of the fiberboard.")
            .example("1/2 in.")
            .code(table_a()),
        choice(&at("spacing"), "Edge nailing", group, &[("s4", "4 in"), ("s3", "3 in"), ("s2", "2 in")])
            .when(fiber)
            .help("Nail spacing along the panel edges. The wider spacings count for wind only.")
            .example("4 in.")
            .code(table_a()),
        choice(&at("fastener"), "Fastener", group, &[("nail_no11", "No.11 gage nail"), ("nail_no12", "No.12 gage nail")])
            .when(plaster.clone())
            .help("What holds the lath.")
            .example("No.11 gage, 1-1/2 in long.")
            .code(table_c()),
        choice(&at("spacing"), "Fastener spacing", group, &[("s6", "6 in"), ("s4", "4 in")])
            .when(plaster)
            .help("Along the studs.")
            .example("6 in.")
            .code(table_c()),
        choice(&at("layout"), "Boards run", group, &[("horizontal", "Horizontal"), ("single_diagonal", "Single diagonal"), ("double_diagonal", "Double diagonal")])
            .when(is("lumber"))
            .help("Direction of the board sheathing.")
            .example("Horizontal in many houses built before 1950.")
            .code(sdpws("Table 4.3D", "Nominal unit shear capacities for lumber sheathing")),
    ]
}

fn studs_16() -> InputSpec {
    toggle("/studs_16", "Studs at 16 in or panels across the studs", "side_a")
        .when(When::is("/side_a/kind", &[json!("wood_structural_panel")]))
        .help("Lets 7/16 in panels with 8d nails, on either side, take the strength of 15/32 in ones.")
        .example("Yes for a 2x6 wall at 16 in on centre.")
        .code(table_a())
}

fn post() -> Vec<InputSpec> {
    let g = "post";
    vec![
        choice("/framing_species", "Species", g, &species_choices())
            .help("Of the end posts and of the framing the nails are in.")
            .example("Douglas Fir-Larch in most of the West.")
            .code(t4a()),
        choice("/framing_grade", "Grade", g, &grade_choices()).help("Of the end posts.").example("No.2.").code(t4a()),
        choice("/end_post_nominal", "End post", g, &[("N2x4", "2x4"), ("N2x6", "2x6"), ("N2x8", "2x8"), ("N2x10", "2x10"), ("N2x12", "2x12"), ("N4x4", "4x4")])
            .help("One ply of the post at each end of a pier.")
            .example("2x6 with 2 plies.")
            .code(sdpws("4.3.6.1", "Framing requirements")),
        InputSpec::new("/end_post_plies", "Plies", g, Kind::Number { dim: Dim::Ratio, unit: String::new(), min: Some(1.0), max: Some(6.0), optional: false })
            .drives(ALL)
            .symbol("plies")
            .help("Members nailed together at each end.")
            .example("2.")
            .code(nds("3.7.1", "Column stability factor")),
        num("/end_post_hole_area_in2", "Hold-down bolt holes", g, "in²", Dim::Area)
            .symbol("Ahole")
            .help("Area the bolts take out of the post, for tension.")
            .example("3*0.6875 for a 5/8 in. bolt through two 2x plies; 0 for a screwed hold-down.")
            .code(nds("3.8", "Tension members")),
        opt("/end_post_unbraced_ft", "Free length along the wall", g, "ft", Dim::Length)
            .symbol("lpost")
            .help("Of a post whose thin side no sheathing holds. Blank: the sheathing nailed to it holds it, and it can buckle only out of the wall, over the wall's height.")
            .example("h for a post outside the sheathing.")
            .picks(&[("h", "Wall height"), ("h/2", "Braced at mid-height")])
            .code(nds("3.7.1", "Column stability factor")),
    ]
}

const SIMPSON: &str = "Simpson Strong-Tie C-C-2026, ESR-2920 (cast-in straps) and ESR-2330 (HDU).";

fn holdown() -> Vec<InputSpec> {
    let g = "holdown";
    let cast = || When::is_not("/holdown_kind", &[json!("screwed")]);
    let mut out = vec![
        choice("/holdown_kind", "Hold-down", g, &[("cast_strap", "Strap cast in the concrete"), ("rim_strap", "Cast-in strap past a rim joist"), ("screwed", "Bracket screwed to the post")])
            .help("What holds the ends of the piers down.")
            .example("A cast-in strap (STHD) on most houses; a bracket (HDUE) for more load or where the concrete is already there.")
            .basis(SIMPSON),
    ];
    for (kind, value) in [(HoldownKind::CastStrap, "cast_strap"), (HoldownKind::RimStrap, "rim_strap"), (HoldownKind::Screwed, "screwed")] {
        let mut m = choice("/holdown_model", "Model", g, &[])
            .when(When::is("/holdown_kind", &[json!(value)]))
            .help("The sheet picks the lightest that holds. Name one to check it.")
            .example(match kind {
                HoldownKind::CastStrap => "STHD14.",
                HoldownKind::RimStrap => "STHD14RJ.",
                HoldownKind::Screwed => "HDUE5-SDS3.",
            })
            .basis(SIMPSON);
        if let Kind::Choice { options } = &mut m.kind {
            options.push(Choice { value: Value::Null, label: "Sheet picks".into(), about: "The lightest of the table that holds the tension.".into() });
            options.extend(kind.models().into_iter().map(|p| Choice {
                value: json!(p.model),
                label: p.model.clone(),
                about: p.replaced_by.as_ref().map(|r| format!("An older model; the maker sells {r} in its place.")).unwrap_or_default(),
            }));
        }
        out.push(m);
    }
    out.extend([
        num("/stem_in", "Concrete thickness", g, "in", Dim::Length)
            .symbol("tstem")
            .when(cast())
            .help("Of the foundation wall or stem the strap is cast into.")
            .example("6 or 8.")
            .basis(SIMPSON)
            .note("Under 6 in. the table has no value. 8 in. holds far more at the end of a wall."),
        choice("/holdown_place", "Where the strap stands", g, &[("end_of_wall", "End of the concrete"), ("corner", "Corner"), ("midwall", "Midwall")])
            .when(cast())
            .help("How much concrete stands beside the strap.")
            .example("End of the concrete at a garage door where the stem stops; midwall where it runs on under the door.")
            .basis(SIMPSON),
        toggle("/cracked", "Cracked concrete", g)
            .when(cast())
            .help("Whether the concrete may crack at the strap.")
            .example("Yes, unless you can show it stays in compression.")
            .basis(SIMPSON),
        choice("/strap_model", "Corner straps", g, &[])
            .when(When::is("/method", &[json!("force_transfer")]))
            .help("Straps across the corners of the openings. The sheet picks the lightest that holds.")
            .example("MSTA30, 2,050 lb in Douglas fir-larch.")
            .code(sdpws("4.3.5.2", "Force-transfer shear walls"))
            .basis("Simpson straps, ICC-ES ESR-2105."),
        opt("/strap_reach_in", "Strap past the corner", g, "in", Dim::Length)
            .symbol("s")
            .when(When::is("/method", &[json!("force_transfer")]))
            .help("Length of the corner straps, and the blocking behind them, into the pier. Blank: what hands the strap's force to the sheathing.")
            .example("32 to end on the second stud past the corner.")
            .code(sdpws("4.3.5.2", "Force-transfer shear walls")),
        opt("/delta_a_in", "Hold-down slip", g, "in", Dim::Length)
            .symbol("Da")
            .help("Stretch of the hold-down, its bolt and any crushing of the plate, at the load. For the deflection.")
            .example("0.125. 0 leaves it out.")
            .code(deflection()),
    ]);
    for i in out.iter_mut().filter(|i| i.path == "/strap_model") {
        if let Kind::Choice { options } = &mut i.kind {
            options.push(Choice { value: Value::Null, label: "Sheet picks".into(), about: "The lightest that holds.".into() });
            options.extend(ses_wood::shearwall::anchors::strap_models().into_iter().map(|(model, load)| Choice { value: json!(model), label: model.clone(), about: format!("{load:.0} lb") }));
        }
    }
    out
}

fn sized(path: &str, label: &str, group: &str, options: &[(f64, &str)]) -> InputSpec {
    let mut i = choice(path, label, group, &[]);
    if let Kind::Choice { options: list } = &mut i.kind {
        list.extend(options.iter().map(|(v, l)| Choice { value: json!(v), label: l.to_string(), about: String::new() }));
    }
    i
}

fn anchorage() -> Vec<InputSpec> {
    let g = "anchorage";
    let yields = || nds("Table 12.3.1A", "Yield limit equations");
    vec![
        sized("/sill_bolt_dia_in", "Sill bolts", g, &[(0.5, "1/2 in"), (0.625, "5/8 in")])
            .help("Cast-in anchor bolts through the sill plate.")
            .example("1/2 in with 7 in of embedment; 5/8 in for more load.")
            .code(yields()),
        sized("/sill_in", "Sill plate", g, &[(1.5, "2x"), (2.5, "3x")])
            .help("Thickness of the plate the bolts go through.")
            .example("2x for walls sheathed on one side; 3x is usual with sheathing on both.")
            .code(yields()),
        opt("/bolt_spacing_in", "Spacing of sill bolts", g, "in", Dim::Length)
            .symbol("sbolt")
            .help("Centre to centre. Blank: the widest usual spacing that holds, 48 in. at most.")
            .example("32.")
            .code(sdpws("4.3.6", "Construction requirements")),
        opt("/bolt_allowable_lb", "Allowable of one sill bolt", g, "lb", Dim::Force)
            .symbol("Fbolt")
            .help("ASD lateral value with CD in it. Blank: worked from the bolt, plate and concrete.")
            .example("1,040 for a 1/2 in bolt in a 2x DF-L plate; or the value of a screw anchor from its report.")
            .code(yields()),
        own("embed", "lm", "Embedment", g, "in", Dim::Length).help("Of the sill bolts in the concrete.").example("7.").code(yields()),
        own("fem", "Fem", "Concrete dowel bearing", g, "psi", Dim::Pressure).help("Bearing strength of the concrete against the bolt.").example("7500 for 2,500 psi concrete or stronger.").code(yields()),
        own("fyb", "Fyb", "Bolt bending yield", g, "psi", Dim::Pressure).help("Bending yield strength of the bolt.").example("45000 for A307.").code(yields()),
    ]
}

fn drift() -> Vec<InputSpec> {
    let g = "drift";
    vec![
        opt("/cd", "Deflection amplification", g, "", Dim::Ratio)
            .symbol("Cd")
            .help("Turns the elastic drift into the real one. Blank: drift is not checked.")
            .example("4 for light-frame walls with wood panels.")
            .code(asce("Table 12.2-1", "Design coefficients")),
        opt("/ie", "Importance factor", g, "", Dim::Ratio)
            .symbol("Ie")
            .help("Of the building, in seismic.")
            .example("1.0 for a house, 1.5 for a fire station.")
            .code(asce("Table 1.5-2", "Importance factors by risk category")),
        opt("/allowable_drift_in", "Allowable story drift", g, "in", Dim::Length)
            .symbol("Dallow")
            .help("The most the top of the wall may move.")
            .example("0.025*h*12 for a building of four stories or fewer.")
            .picks(&[("0.025*h*12", "2.5% of h"), ("0.020*h*12", "2% of h")])
            .code(asce("12.12", "Drift and deformation")),
    ]
}

fn capacity() -> Vec<InputSpec> {
    let g = "capacity";
    const SHEATHING: &str = "It goes with the sheathing on the sheet when you type it. Other sheathing takes the table's value.";
    let asd = || sdpws("4.1.4", "Shear capacity");
    let slim = || sdpws("Table 4.3.4", "Maximum shear wall aspect ratios");
    let narrow = || sdpws("4.3.3.2", "Aspect ratio factor");
    let two_sides = || When::is_not("/side_b/kind", &[Value::Null]);
    vec![
        own("vn_a", "vnA", "Nominal unit shear vn, side A", g, "plf", Dim::LineLoad)
            .help("Before the species and ASD factors.")
            .example("670 for 7/16 in., 8d at 6 in.")
            .code(table_a())
            .note(SHEATHING)
            .note("With vn and Ga typed, sheathing the tables do not list can be used, such as a tested or proprietary panel."),
        own("ga_a", "GaA", "Shear stiffness Ga, side A", g, "kips/in", Dim::LineLoad)
            .help("Panel shear and nail slip together, for the deflection.")
            .example("15 for 7/16 in. OSB with 8d at 6 in.")
            .code(table_a())
            .note(SHEATHING),
        own("vn_b", "vnB", "Nominal unit shear vn, side B", g, "plf", Dim::LineLoad)
            .when(two_sides())
            .help("The same for side B.")
            .example("200 for 1/2 in. gypsum.")
            .code(sdpws("4.3.3", "Unit shear capacities"))
            .note(SHEATHING)
            .note("Two faces of one material add up only where vn and Ga are the same on both."),
        own("ga_b", "GaB", "Shear stiffness Ga, side B", g, "kips/in", Dim::LineLoad)
            .when(two_sides())
            .help("The same for side B.")
            .example("5 for 1/2 in. gypsum.")
            .code(sdpws("4.3.3", "Unit shear capacities"))
            .note(SHEATHING),
        opt("/g_override", "Specific gravity G", g, "", Dim::Ratio)
            .symbol("G")
            .help("Of the framing the nails are in.")
            .example("0.42 for SPF, 0.50 for DF-L and LVL.")
            .code(nds("Table 12.3.3", "Specific gravity and dowel bearing")),
        own("species", "SG", "Species factor on vn", g, "", Dim::Ratio)
            .help("1 − (0.5 − G) for framing lighter than 0.50.")
            .example("0.92 for SPF.")
            .code(table_a()),
        own("omega_w", "OmW", "ASD factor, wind", g, "", Dim::Ratio).help("vn is divided by it.").example("2.0.").code(asd()),
        own("omega_e", "OmE", "ASD factor, seismic", g, "", Dim::Ratio).help("vn is divided by it.").example("2.8.").code(asd()),
        own("slim_w", "SlimW", "Narrow-pier factor, wind", g, "", Dim::Ratio)
            .help("On the wind capacity of piers taller than 2:1.")
            .example("1.25 - 0.125*3 for a pier of 3:1.")
            .code(narrow())
            .note("1.25 − 0.125 h/b. Piers share the shear by equal deflection, so the larger 2b/h cut is not taken as well. A perforated wall takes 2b/h on the length of its narrow pieces."),
        own("slim_e", "SlimE", "Narrow-pier factor, seismic", g, "", Dim::Ratio)
            .help("On the seismic capacity of piers taller than 2:1.")
            .example("1.25 - 0.125*3 for a pier of 3:1.")
            .code(narrow()),
        own("co", "Co", "Perforated wall factor", g, "", Dim::Ratio)
            .when(When::is("/method", &[json!("perforated")]))
            .help("What the openings leave of the wall's capacity.")
            .example("0.83 for 60% full-height sheathing and openings half the wall's height.")
            .code(sdpws("Table 4.3.5.6", "Shear capacity adjustment factor Co")),
        own("aspect", "hbmax", "Aspect ratio limit h/b", g, "", Dim::Ratio)
            .help("The tallest a pier may be for its width.")
            .example("3.5 for blocked wood panels, 2 for gypsum.")
            .code(slim()),
        own("pier_min", "bmin", "Narrowest pier", g, "ft", Dim::Length)
            .when(When::is("/method", &[json!("force_transfer")]))
            .help("Of a force-transfer wall.")
            .example("2.")
            .code(sdpws("4.3.5.2", "Force-transfer shear walls")),
        own("strap_slim", "hsmax", "Strap sub-region limit ho/s", g, "", Dim::Ratio)
            .when(When::is("/method", &[json!("force_transfer")]))
            .help("Makes the strap and blocking at least the opening's height over this. Blank: statics alone sets the length.")
            .example("3.5, as for a pier beside an opening.")
            .code(slim()),
        own("portal_v", "Vleg", "Portal leg, seismic", g, "lb", Dim::Force)
            .when(portal())
            .help("ASD shear of each leg.")
            .example("1125 for a 24 in. leg 10 ft tall.")
            .basis("APA Technical Topic TT-100, Table 1."),
        own("portal_w", "kWleg", "Portal factor for wind", g, "", Dim::Ratio)
            .when(portal())
            .help("On the leg's seismic value, for wind.")
            .example("1.4.")
            .basis("APA Technical Topic TT-100, Table 1 footnote."),
        own("portal_t", "Tleg", "Portal hold-down", g, "lb", Dim::Force)
            .when(portal())
            .help("What the strap at each edge of each leg must hold.")
            .example("3500.")
            .basis("APA Technical Topic TT-100, Figure 1."),
    ]
}

fn load_factors() -> Vec<InputSpec> {
    let g = "loadfactors";
    vec![
        own("f_w", "fW", "Factor on wind", g, "", Dim::Ratio)
            .help("Turns strength-level wind into ASD.")
            .example("1.0 where the load typed is already ASD.")
            .code(asce("2.4.1", "Basic combinations")),
        own("f_e", "fE", "Factor on seismic", g, "", Dim::Ratio)
            .help("Turns strength-level seismic into ASD.")
            .example("0.7*1.3 where redundancy ρ is 1.3.")
            .code(asce("2.4.5", "Basic combinations with seismic load effects")),
        own("f_d", "fD", "Dead resisting, with wind", g, "", Dim::Ratio)
            .help("On the dead load that holds the wall down.")
            .example("0.6; 0 to count no dead load.")
            .code(asce("2.4.1", "Basic combinations")),
        own("f_de", "fDe", "Dead resisting, with seismic", g, "", Dim::Ratio)
            .help("The same, less the vertical seismic part.")
            .example("0.6 - 0.14*1.0 for SDS of 1.0.")
            .code(asce("2.4.5", "Basic combinations with seismic load effects")),
        own("f_dc", "fDc", "Dead adding, with wind", g, "", Dim::Ratio)
            .help("On the dead load that adds to compression in the post.")
            .example("1.0.")
            .code(asce("2.4.1", "Basic combinations")),
        own("f_dce", "fDce", "Dead adding, with seismic", g, "", Dim::Ratio)
            .help("The same, plus the vertical seismic part.")
            .example("1.0 + 0.14*1.0 for SDS of 1.0.")
            .code(asce("2.4.5", "Basic combinations with seismic load effects")),
        own("end_off", "eoff", "Pier width less the arm", g, "in", Dim::Length)
            .when(When::is("/method", &[json!("segmented"), json!("force_transfer")]))
            .help("What the end posts and the hold-down take off the overturning arm.")
            .example("6 for a bracket on a 3 in. post; 0 to use the whole width.")
            .code(sdpws("4.3.6.1", "Framing requirements")),
    ]
}

/// What acts on the wall beside the loads in the list.
fn more_loads() -> Vec<InputSpec> {
    let g = "loads";
    vec![
        opt("/sds", "SDS", g, "", Dim::Ratio)
            .symbol("SDS")
            .help("Design short-period acceleration. Vertical seismic takes 0.14 SDS off the dead load that holds the wall down. A wall with a seismic load does not pass without one.")
            .example("0.667.")
            .code(asce("2.4.5", "Basic combinations with seismic load effects")),
        num("/uplift_plf", "Net roof uplift", g, "plf", Dim::LineLoad)
            .symbol("wup")
            .help("Wind uplift the roof framing puts on the wall, strength level, before any dead load is taken off.")
            .example("0 where the roof is tied to other walls.")
            .code(asce("2.4.1", "Basic combinations")),
        opt("/header_dead_plf", "Dead on the headers", g, "plf", Dim::LineLoad)
            .symbol("wH")
            .when(When::is("/method", &[json!("segmented")]))
            .help("Dead load over the openings, on the headers. It is taken off the roof uplift each header brings to the posts beside it. Blank: nothing is taken off.")
            .example("219 for 15 psf on 14.6 ft of roof.")
            .code(asce("2.4.1", "Basic combinations")),
    ]
}

fn post_factors() -> Vec<InputSpec> {
    let g = "postfactors";
    const POST: &str = "It goes with the post on the sheet when you type it. Another size, species or grade takes the calculator's value.";
    let cp = || nds("3.7.1", "Column stability factor");
    vec![
        own("ft", "Ft", "Tension Ft", g, "psi", Dim::Pressure).help("Reference value, before the factors below.").example("575 for DF-L No.2.").code(t4a()).note(POST),
        own("fc", "Fc", "Compression Fc", g, "psi", Dim::Pressure).help("Along the grain, before the factors below.").example("1350 for DF-L No.2.").code(t4a()).note(POST),
        own("fcp", "Fcp", "Plate bearing Fc⊥", g, "psi", Dim::Pressure).help("Of the sill plate under the end post.").example("625 for DF-L.").code(t4a()).note(POST),
        own("e", "E", "Modulus E", g, "psi", Dim::Pressure).help("Of the end posts, for the wall's deflection.").example("1600000 for DF-L No.2.").code(t4a()).note(POST),
        own("e_min", "Emin", "Modulus Emin", g, "psi", Dim::Pressure).help("For buckling.").example("580000 for DF-L No.2.").code(t4a()).note(POST),
        own("cd", "CD", "Load duration CD", g, "", Dim::Ratio).help("On Ft and Fc, for wind and seismic.").example("1.6 for ten minutes.").code(nds("Table 2.3.2", "Frequently used load duration factors")),
        own("cf_t", "CFt", "Size factor CF on Ft", g, "", Dim::Ratio).help("From the depth of one ply.").example("1.3 for a 2x6.").code(t4a()).note(POST),
        own("cf_c", "CFc", "Size factor CF on Fc", g, "", Dim::Ratio)
            .help("From the depth of one ply. The sheet leaves it at 1.0, which is on the safe side.")
            .example("1.1 for a 2x6, 1.15 for a 2x4.")
            .code(t4a())
            .note(POST),
        own("cm_t", "CMt", "Wet service CM on Ft", g, "", Dim::Ratio).help("Where the lumber stays over 19% moisture.").example("1.0 in Table 4A, wet or dry.").code(nds("2.3.3", "Wet service factor")).note(POST),
        own("cm_c", "CMc", "Wet service CM on Fc", g, "", Dim::Ratio).help("Where the lumber stays over 19% moisture.").example("0.8 wet.").code(nds("2.3.3", "Wet service factor")).note(POST),
        own("ct", "Ct", "Temperature Ct", g, "", Dim::Ratio).help("Where the wood stays hot.").example("0.9 on Ft over 100 °F.").code(nds("Table 2.3.3", "Temperature factor")),
        own("c", "cbuckle", "Buckling coefficient c", g, "", Dim::Ratio).help("How straight the member is made.").example("0.8 sawn, 0.9 glulam and LVL.").code(cp()),
        own("cp", "CP", "Column stability CP", g, "", Dim::Ratio)
            .help("What buckling leaves of Fc. Typing it skips the length, Emin and c.")
            .example("1.0 for a post the sheathing holds along its whole height.")
            .code(cp()),
        own_form::why(g),
    ]
}

/// The checks an input moves.
fn moves(path: &str, group: &str) -> &'static [&'static str] {
    let deflects = &["Drift"][..];
    // What moves the piers' stiffness moves how they share the shear.
    let shares = &["Shear", "Hold-down", "Tension", "Compression", "Plate bearing", "Anchorage", "Drift"][..];
    match path.strip_prefix("/own/").unwrap_or(path) {
        "vn_a" | "vn_b" | "species" | "omega_w" | "omega_e" | "slim_w" | "slim_e" | "/g_override" | "/studs_16" => &["Shear", "Strap length"],
        "portal_v" | "portal_w" => &["Shear", "Drift"],
        "ga_a" | "ga_b" | "/delta_a_in" | "e" | "f_d" | "f_de" | "/uplift_plf" | "/header_dead_plf" | "/sds" | "end_off" => shares,
        "portal_t" => &["Hold-down", "Tension", "Compression", "Plate bearing"],
        "f_dc" | "f_dce" => &["Compression", "Plate bearing"],
        "ft" | "cm_t" | "cf_t" | "/end_post_hole_area_in2" => &["Tension"],
        "fc" | "e_min" | "cm_c" | "cf_c" | "c" | "cp" | "/end_post_unbraced_ft" => &["Compression"],
        "fcp" => &["Plate bearing"],
        "cd" => &["Tension", "Compression", "Anchorage"],
        "ct" => &["Tension", "Compression"],
        "co" => &["Shear", "Hold-down", "Tension", "Compression", "Plate bearing", "Anchorage", "Drift"],
        "aspect" | "pier_min" | "/portal_height_ft" => &["Aspect ratio"],
        "/strap_model" => &["Straps", "Strap length"],
        "/strap_reach_in" | "strap_slim" => &["Strap length"],
        _ => match group {
            "side_a" | "side_b" => &["Shear", "Hold-down", "Tension", "Compression", "Plate bearing", "Anchorage", "Strap length", "Drift"],
            "post" => shares,
            "holdown" => shares,
            "anchorage" => &["Anchorage"],
            "drift" => deflects,
            _ => ALL,
        },
    }
}

pub fn schema() -> Schema {
    let groups = vec![
        Group::new("method", "Method"),
        Group::new("geometry", "Wall and openings").view("elevation"),
        Group::new("line", "Rest of the line").view("line").note("For a line of several walls. The wind and seismic loads are then the whole line's, and the sheet shares them."),
        Group::new("loads", "Loads (strength level)").view("loads").note(
            "Wind and seismic are strength level, in pounds at the top of the wall, or of the whole line. Dead is plf and resists overturning. Add a building surface, link a diaphragm line, or label the story and enter its load types.",
        ),
        Group::new("side_a", "Side A sheathing").when(panels()),
        Group::new("side_b", "Side B sheathing").when(panels()),
        Group::new("post", "End posts and framing"),
        Group::new("holdown", "Hold-downs and straps").note("The sheet picks the lightest of the maker's table that holds, and the results list the others."),
        Group::new("anchorage", "Sill bolts"),
        Group::new("drift", "Seismic drift").note("The check runs once all three are filled in."),
        Group::new("capacity", "Sheathing capacity factors and limits")
            .folded()
            .note("A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back."),
        Group::new("postfactors", "End post factors").folded().note("Ft′ = Ft CD CM Ct CF; Fc′ = Fc CD CM Ct CF CP."),
        Group::new("loadfactors", "Load factors").folded().note("The ASD combinations use these. A blank box shows the value in use."),
    ];
    let mut inputs = Vec::new();
    for card in [
        method(),
        geometry(),
        more_loads(),
        side("a", "side_a"),
        vec![studs_16()],
        side("b", "side_b"),
        post(),
        holdown(),
        anchorage(),
        drift(),
        capacity(),
        post_factors(),
        load_factors(),
    ] {
        inputs.extend(card);
    }
    for i in inputs.iter_mut().filter(|i| i.path != "/own/why") {
        i.drives = moves(&i.path, &i.group).iter().map(|s| s.to_string()).collect();
    }
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    Schema {
        one_picture: Some("elevation".into()),
        groups,
        inputs,
        sketch: false,
        loads: vec![LoadList::new("/loads", "Loads", "lb", &[("wind", "W"), ("seismic", "E"), ("dead", "D")]).unit("dead", "plf")],
        layout: Some(Layout {
            columns: vec![
                ids(&["method", "geometry", "line", "side_a", "side_b", "capacity"]),
                ids(&["loads", "post", "holdown", "anchorage", "drift", "postfactors", "loadfactors"]),
            ],
            sketch: SketchPlace::Top,
        }),
        ..Schema::default()
    }
}
