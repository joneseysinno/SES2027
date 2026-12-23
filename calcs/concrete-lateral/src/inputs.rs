//! Every input of the special structural wall, one card for each category
//! (ADR 0138). The page builds itself from this. What the check assumes is a
//! blank box that shows the value in use; typing in it replaces that value.

use serde_json::json;
use ses_calc::loads::LoadList;
use ses_calc::own_form;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::units::Dim;

use crate::describe::GOVERNING;

const DRAWINGS: &str = "The drawings.";
const ANALYSIS: &str = "The structural analysis.";
const BLANK: &str = "A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back.";

fn aci(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("aci-318-19", loc, title)
}

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn opt(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::optional(dim, unit)).drives(GOVERNING)
}

fn choice(path: &str, label: &str, group: &str, options: &[(&str, &str)]) -> InputSpec {
    InputSpec::new(path, label, group, Kind::choice(options)).drives(GOVERNING)
}

fn toggle(path: &str, label: &str, group: &str) -> InputSpec {
    InputSpec::new(path, label, group, Kind::Toggle).drives(GOVERNING)
}

/// A number with no unit in the engineer's own values.
fn own(field: &str, symbol: &str, label: &str, group: &str, drives: &[&str]) -> InputSpec {
    own_form::own(field, symbol, label, group, "", Dim::Ratio).drives(drives)
}

fn own_in(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim, drives: &[&str]) -> InputSpec {
    own_form::own(field, symbol, label, group, unit, dim).drives(drives)
}

fn col(path: &str, label: &str, unit: &str) -> InputSpec {
    InputSpec::new(path, label, "", Kind::number(if unit.is_empty() { Dim::Ratio } else { Dim::Length }, unit)).basis(DRAWINGS)
}

fn name(help: &str, example: &str) -> InputSpec {
    InputSpec::new("/name", "Name", "", Kind::Text { multiline: false }).help(help).example(example).basis(DRAWINGS)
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

fn wall() -> Vec<InputSpec> {
    let g = "wall";
    vec![
        num("/hw_ft", "Height hw", g, "ft", Dim::Length)
            .symbol("hw")
            .sketch("hw")
            .help("From the base to the top of the wall. hw/ℓw sets the shear coefficient and which boundary check is used.")
            .example("10 for a one-story wall.")
            .code(aci("18.10.4.1", "hw/ℓw sets αc")),
        num("/lw_ft", "Length ℓw", g, "ft", Dim::Length)
            .symbol("ℓw")
            .sketch("lw")
            .help("End to end, openings included.")
            .example("12.")
            .basis(DRAWINGS),
        num("/tw_in", "Web thickness tw", g, "in", Dim::Length)
            .symbol("tw")
            .sketch("tw")
            .help("Thickness of the concrete.")
            .example("6 for a 6 in ICF form.")
            .code(aci("11.7.2.3", "Two layers over 10 in."))
            .note("For ICF, only the concrete core counts. The foam is not structure."),
        InputSpec::new(
            "/openings",
            "Openings",
            g,
            Kind::Table {
                columns: vec![
                    name("The mark on the plan.", "W1 or D2."),
                    col("/x_ft", "From left", "ft").help("From the left end of the wall to the opening.").example("4."),
                    col("/sill_ft", "Sill", "ft").help("From the base of the wall to the bottom of the opening.").example("3 for a window, 0 for a door."),
                    col("/width_ft", "Width", "ft").help("Rough opening width.").example("4."),
                    col("/height_ft", "Height", "ft").help("Rough opening height, sill to head.").example("6 + 8/12."),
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
        .drives(GOVERNING)
        .help("Windows and doors. A wall with openings is a set of piers and lintels, and the sheet checks each.")
        .example("One row for each opening.")
        .code(aci("18.10.7", "Coupling beams"))
        .code(aci("18.10.8", "Wall piers"))
        .note("Openings that overlap are refused. Their bars are in the Opening bars card."),
        choice(
            "/lintel_role",
            "Concrete over openings",
            g,
            &[
                ("coupling", "Coupling beams (in the lateral system)"),
                ("gravity", "Lintels for gravity only (piers uncoupled)"),
            ],
        )
        .help("Coupling beams tie the piers into one wall: each pier bends over half its height, and the rest of the overturning is a push-pull couple the lintels carry as shear. For gravity only, each pier is its own cantilever and takes its share of the whole moment.")
        .example("Gravity only where a shallow lintel cannot be detailed for the shear.")
        .code(aci("18.10.7", "Coupling beams"))
        .code(aci("18.14", "Members not designated as part of the seismic-force-resisting system"))
        .note("With gravity only, piers need more steel. The lintels need no 18.10.7 detailing but still follow the wall as it drifts."),
    ]
}

fn loads() -> Vec<InputSpec> {
    let g = "loading";
    let weight = When::is("/include_self_weight", &[json!(true)]);
    vec![
        toggle("/include_self_weight", "Include seismic self-weight", g)
            .help("Adds Cs times the wall's own weight, openings removed, at its centroid in the seismic case.")
            .example("On, unless the diaphragm force already has the wall's weight.")
            .code(asce("12.8.1", "Seismic base shear")),
        num("/cs", "Cs", g, "", Dim::Ratio)
            .symbol("Cs")
            .help("Seismic response coefficient, applied to the net wall weight.")
            .example("0.15.")
            .code(asce("12.8.1.1", "Calculation of seismic response coefficient"))
            .note("Linked to the design criteria until you unlink it.")
            .when(weight.clone()),
        num("/unit_weight_pcf", "Concrete unit weight", g, "pcf", Dim::UnitWeight)
            .symbol("wc")
            .help("Of the wall, with its steel. Used only for the seismic self-weight.")
            .example("150 for normalweight, 115 for lightweight.")
            .basis("Usual practice for reinforced concrete.")
            .when(weight),
    ]
}

fn gravity() -> Vec<InputSpec> {
    let g = "gravity";
    let force = |path: &str, label: &str, help: &str, example: &str| {
        InputSpec::new(path, label, "", Kind::number(Dim::Force, "kips"))
            .help(help)
            .example(example)
            .basis("The framing above, service level.")
            .nested("Load types")
    };
    vec![
        opt("/pu_kips", "Pu", g, "kips", Dim::Force)
            .symbol("Pu")
            .help("Axial force spread over the wall, strength level, compression positive, at the middle of the wall.")
            .example("25. Blank: no spread gravity.")
            .code(aci("18.10.5", "Flexure and axial force"))
            .note("Used as typed in every case, so enter the least where dead load helps against overturning."),
        InputSpec::new(
            "/point_loads",
            "Point loads",
            g,
            Kind::Table {
                columns: vec![
                    name("What bears here.", "Girder G2."),
                    col("/x_ft", "From left", "ft").help("From the left end of the wall to the centre of the load.").example("6."),
                    col("/bearing_in", "Bearing", "in").help("Length of the bearing along the wall.").example("3.5 for a double 2x."),
                    InputSpec::new("/bearing_depth_in", "Depth", "", Kind::optional(Dim::Length, "in"))
                        .help("Of the bearing across the wall. Blank: the full core.")
                        .example("5.5.")
                        .basis(DRAWINGS),
                    force("/dead_kips", "D", "Dead load.", "8."),
                    force("/live_kips", "L", "Live load.", "12."),
                    force("/roof_live_kips", "Lr", "Roof live load.", "3."),
                    force("/snow_kips", "S", "Snow load.", "10."),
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
        .drives(GOVERNING)
        .help("Concentrated gravity loads on the top of the wall: a girder, beam or post, in service kips by type. The sheet factors them into every case and checks the wall and the bearing under each.")
        .example("One row for each girder.")
        .code(aci("11.2.3.1", "Effective length for a concentrated load"))
        .code(aci("22.8.3.2", "Design bearing strength"))
        .note("Each load is taken centred on the core. A beam pocket at one face is an out-of-plane design."),
        choice(
            "/wall_ends",
            "Wall ends (for k)",
            g,
            &[
                ("restrained", "Braced, restrained at an end (k 0.8)"),
                ("pinned", "Braced top and bottom (k 1.0)"),
                ("unbraced", "Not braced (k 2.0)"),
            ],
        )
        .help("How the wall is held out of plane, for its axial strength under each point load.")
        .example("Braced top and bottom, between a slab and a floor.")
        .code(aci("Table 11.5.3.2", "Effective length factor k")),
    ]
}

fn materials() -> Vec<InputSpec> {
    let g = "materials";
    vec![
        num("/fc_psi", "f′c", g, "psi", Dim::Pressure)
            .symbol("f′c")
            .help("Specified compressive strength of the concrete at 28 days.")
            .example("3000.")
            .code(aci("18.2.5", "f′c for special walls"))
            .note("Below 3000 psi the analysis uses the entered value and warns that the drawings must require 3000."),
        num("/fy_psi", "fy", g, "psi", Dim::Pressure)
            .symbol("fy")
            .help("Yield strength of the vertical bars.")
            .example("60000 for Grade 60.")
            .code(aci("18.2.6", "Longitudinal fy")),
        num("/fyt_psi", "fyt", g, "psi", Dim::Pressure)
            .symbol("fyt")
            .help("Yield strength of the horizontal bars and ties. Unlink it when they are another grade.")
            .example("60000.")
            .code(aci("20.2.2.4", "Grades and maximum fy by usage")),
        num("/lambda", "λ", g, "", Dim::Ratio)
            .symbol("λ")
            .help("Factor for lightweight concrete.")
            .example("1.0 for normalweight, 0.75 for all-lightweight.")
            .code(aci("19.2.4", "Lightweight concrete")),
        choice(
            "/cover_condition",
            "Cover condition",
            g,
            &[("icf", "ICF core (not exposed)"), ("exposed", "Exposed to weather or ground")],
        )
        .help("Picks the row of the cover table.")
        .example("ICF: the foam keeps weather and ground off the core.")
        .code(aci("20.5.1.3.1", "Specified cover")),
        opt("/cover_in", "Clear cover", g, "in", Dim::Length)
            .symbol("cover")
            .help("To the outermost bar.")
            .example("1.5. Blank: the least the code allows for the condition and the bar.")
            .code(aci("20.5.1.3.1", "Specified cover"))
            .note("A typed cover is used and still checked against the least."),
    ]
}

fn web() -> Vec<InputSpec> {
    let g = "web";
    let entered = When::is("/web_mode", &[json!("entered")]);
    let b = bars();
    vec![
        choice("/web_mode", "Web reinforcement", g, &[("minimum", "Code minimum"), ("entered", "Entered")])
            .help("Code minimum: the sheet picks the bar, spacing and curtains, and shows why. Entered: the sheet checks the bars you type.")
            .example("Entered when the shear needs more than the minimum.")
            .code(aci("18.10.2.1", "Distributed web reinforcement")),
        choice("/curtains", "Curtains", g, &[("one", "One"), ("two", "Two")])
            .help("Layers of web steel through the thickness.")
            .example("One in a 6 in core with low shear.")
            .code(aci("18.10.2.2", "Two curtains"))
            .when(entered.clone()),
        choice("/vertical_bar", "Vertical bar", g, &b)
            .help("Of the web, between the end zones.")
            .example("#5.")
            .code(aci("18.10.2.1", "Distributed web reinforcement"))
            .when(entered.clone()),
        num("/vertical_spacing_in", "Vertical spacing", g, "in", Dim::Length)
            .symbol("s")
            .help("Between the vertical web bars, centre to centre.")
            .example("12.")
            .code(aci("18.10.2.1", "Spacing not over 18 in"))
            .when(entered.clone()),
        choice("/horizontal_bar", "Horizontal bar", g, &b)
            .help("Of the web. These bars carry the shear.")
            .example("#4.")
            .code(aci("18.10.4.1", "ρt in the shear strength"))
            .when(entered.clone()),
        num("/horizontal_spacing_in", "Horizontal spacing", g, "in", Dim::Length)
            .help("Between the horizontal web bars, centre to centre.")
            .example("16 to match ICF courses.")
            .code(aci("18.10.2.1", "Spacing not over 18 in"))
            .when(entered),
    ]
}

fn ends() -> Vec<InputSpec> {
    let g = "ends";
    let entered = When::is("/extent_mode", &[json!("entered")]);
    let b = bars();
    let mut out = vec![
        choice("/extent_mode", "End zone length", g, &[("auto", "Cover + s/2, or the code length"), ("entered", "Entered")])
            .help("Cover plus half the bar spacing, made longer only where the code asks for a special element or ties. Entered: the length you type is checked.")
            .example("Entered to match a jamb form.")
            .code(aci("18.10.6.4", "Horizontal length of the boundary element")),
        toggle("/symmetric", "Symmetric ends", g)
            .help("The right end follows the left. Changing the right end turns this off.")
            .example("Off where one end meets a cross wall.")
            .basis(DRAWINGS),
    ];
    for (side, of) in [("left", "Left"), ("right", "Right")] {
        let at = |f: &str| format!("/{side}/{f}");
        let length = num(&at("length_in"), &format!("{of} length"), g, "in", Dim::Length)
            .help("Length of the end zone along the wall.")
            .example("16.")
            .code(aci("18.10.6.4", "Horizontal length of the boundary element"))
            .when(entered.clone());
        out.push(if side == "left" { length.sketch("be") } else { length });
        out.push(
            opt(&at("thickness_in"), &format!("{of} thickness"), g, "in", Dim::Length)
                .help("Of the end zone. A zone thicker than the web is a barbell.")
                .example("12. Blank: the web thickness.")
                .code(aci("18.10.6.4", "Width of the boundary element")),
        );
        out.push(
            num(&at("count"), &format!("{of} bar count"), g, "", Dim::Ratio)
                .help("Vertical bars gathered in the end zone.")
                .example("2.")
                .code(aci("18.10.5", "Flexure and axial force")),
        );
        out.push(
            choice(&at("bar"), &format!("{of} bar"), g, &b)
                .help("Size of the end zone's vertical bars.")
                .example("#5.")
                .code(aci("18.10.5", "Flexure and axial force")),
        );
    }
    out
}

fn ties() -> Vec<InputSpec> {
    let g = "ties";
    vec![
        choice("/tie_bar", "Tie bar", g, &bars())
            .help("Hoops and crossties of the end zones.")
            .example("#3.")
            .code(aci("18.7.5.2", "Hoops and crossties")),
        num("/tie_spacing_in", "Tie spacing", g, "in", Dim::Length)
            .help("Up the wall, centre to centre.")
            .example("4.")
            .code(aci("18.7.5.3", "Tie spacing"))
            .note("Used only where the sheet finds that an end needs a special element or edge ties."),
        num("/legs_through_thickness", "Legs through the thickness", g, "", Dim::Ratio)
            .help("Tie legs that run across the wall's thickness, in one layer.")
            .example("4.")
            .code(aci("Eq. 18.7.5.4a", "Confinement Ash")),
        num("/legs_along_length", "Legs along the length", g, "", Dim::Ratio)
            .help("Tie legs that run along the wall's length, in one layer.")
            .example("2.")
            .code(aci("Eq. 18.7.5.4a", "Confinement Ash")),
        num("/hx_in", "hx", g, "in", Dim::Length)
            .symbol("hx")
            .help("Largest distance between bars held by a tie corner or hook, around the zone.")
            .example("6.")
            .code(aci("18.7.5.3", "hx between legs")),
        num("/confinement_ft", "Height of confinement", g, "ft", Dim::Length)
            .sketch("confinement")
            .help("How far up from the base the ties of a special element run.")
            .example("10.")
            .code(aci("18.10.6.4", "Vertical extent of the boundary element")),
        num("/hu_ft", "Unsupported height hu", g, "ft", Dim::Length)
            .symbol("hu")
            .sketch("hu")
            .help("Clear height between floors that brace the compression edge.")
            .example("9.")
            .code(aci("18.10.6.4", "Width at least hu/16")),
        opt("/drift", "δu/hw", g, "", Dim::Ratio)
            .symbol("δu/hw")
            .help("Design displacement at the top over the height. With hw/ℓw of 2 or more, it lets the neutral axis decide whether an end needs a special element.")
            .example("0.010. Blank: the stress check decides.")
            .basis(ANALYSIS)
            .code(aci("18.10.6.2", "Not taken below 0.005")),
    ]
}

/// The reinforcement columns of the same `/openings` rows. The Wall card
/// edits the geometry and owns adding and removing a row.
fn opening_bars() -> Vec<InputSpec> {
    let b = bars();
    let bar = |path: &str, label: &str, help: &str, example: &str| {
        InputSpec::new(path, label, "", Kind::choice(&b)).help(help).example(example).basis(DRAWINGS)
    };
    vec![
        InputSpec::new(
            "/openings",
            "Opening bars",
            "openings",
            Kind::Table {
                columns: vec![
                    name("The mark on the plan.", "W1."),
                    col("/jamb_count", "Jamb bars", "").help("Vertical bars on each side of the opening.").example("2."),
                    bar("/jamb_bar", "Jamb bar", "Size of the jamb bars. They are the end steel of the piers.", "#5."),
                    col("/lintel_count", "Lintel bars", "").help("Horizontal bars at the top of the lintel, and as many at the bottom.").example("2."),
                    bar("/lintel_bar", "Lintel bar", "Size of the lintel bars. They are the chords of the strut and tie.", "#5."),
                    bar("/hook_bar", "C-hook bar", "Size of the hooks around the lintel bars.", "#4."),
                    col("/hook_spacing_in", "C-hook spacing", "in").help("Along the lintel. 0: none.").example("8."),
                ],
                blank: json!({}),
            },
        )
        .drives(GOVERNING)
        .fixed_rows()
        .help("Bars around each opening of the Wall card. C-hooks wrap the lintel bars in the single curtain and are the vertical ties of the strut-and-tie lintel.")
        .example("2 #5 each side, 2 #5 top and bottom, #4 hooks at 8 in.")
        .code(aci("23.2.7", "Strut-and-tie lintel"))
        .code(aci("18.10.7", "Coupling beams")),
    ]
}

fn shear_limits() -> Vec<InputSpec> {
    let g = "shearlimits";
    let (shear, reinf) = (&["Shear"][..], &["Reinforcement"][..]);
    vec![
        own("alpha_c", "αc", "Shear coefficient αc", g, shear)
            .help("Share of √f′c the concrete carries in shear.")
            .example("3 for a squat wall, 2 for a slender one.")
            .code(aci("18.10.4.1", "Nominal in-plane shear"))
            .note("A typed value is used for the wall and for every pier. Blank: 3 at hw/ℓw of 1.5 or less, 2 at 2 or more, and between in a line, for each piece."),
        own("phi_v", "φv", "φ for shear", g, shear)
            .help("Strength reduction factor for shear.")
            .example("0.60 or 0.75.")
            .code(aci("21.2.4.1", "φ of 0.60 when shear governs"))
            .note("Blank: each piece gets 0.60 where it would fail in shear before it bends, else 0.75. A typed value is used for all."),
        own_in("fy_v", "fy,v", "Most fy counted in shear", g, "psi", Dim::Pressure, shear)
            .help("Cap on the horizontal bars' yield strength in Vn.")
            .example("60000.")
            .code(aci("20.2.2.4", "Grades and maximum fy by usage")),
        own("vn_max", "Vn,max", "Limit on Vn, over Acv √f′c", g, shear)
            .help("Upper limit on the nominal shear strength, to keep the web from crushing.")
            .example("8 for one wall segment.")
            .code(aci("18.10.4.4", "Upper limit on Vn")),
        own("rho_l", "ρℓ,min", "Minimum vertical ratio", g, reinf)
            .help("Least vertical web steel over the concrete area.")
            .example("0.0025.")
            .code(aci("18.10.2.1", "Distributed web reinforcement"))
            .code(aci("Table 11.6.1", "Lower minimum when Vu is small")),
        own("rho_t", "ρt,min", "Minimum horizontal ratio", g, reinf)
            .help("Least horizontal web steel over the concrete area.")
            .example("0.0025, or 0.0020 with #5 and low shear.")
            .code(aci("18.10.2.1", "Distributed web reinforcement"))
            .code(aci("Table 11.6.1", "Lower minimum when Vu is small")),
        own_in("s_max_in", "s,max", "Maximum bar spacing", g, "in", Dim::Length, reinf)
            .help("Of the web bars, both ways.")
            .example("18, or 16 for ICF courses.")
            .code(aci("18.10.2.1", "Spacing not over 18 in"))
            .note("The code-minimum web keeps to it too."),
        own("v_two", "V, two", "Shear that asks for two curtains", g, reinf)
            .help("Over Acv λ√f′c. Above it the web needs two layers.")
            .example("2.")
            .code(aci("18.10.2.2", "Two curtains")),
        own_in("t_two_in", "tw, two", "Thickness that asks for two layers", g, "in", Dim::Length, reinf)
            .help("A thicker wall needs two layers.")
            .example("10.")
            .code(aci("11.7.2.3", "Two layers over 10 in.")),
    ]
}

fn flexure() -> Vec<InputSpec> {
    let g = "flexure";
    let d = &["Flexure", "Axial"][..];
    let material = &["Reinforcement"][..];
    vec![
        own("phi_t", "φt", "φ, tension-controlled", g, d)
            .help("Strength reduction factor for bending where the far bars yield well before the concrete crushes.")
            .example("0.90.")
            .code(aci("Table 21.2.2", "φ for moment and axial force")),
        own("phi_c", "φc", "φ, compression-controlled", g, d)
            .help("Strength reduction factor where the concrete crushes first. Between the two, φ follows the strain in a line.")
            .example("0.65 with ties.")
            .code(aci("Table 21.2.2", "φ for moment and axial force")),
        own("beta1", "β1", "Stress block depth β1", g, d)
            .help("Depth of the stress block over the neutral axis depth.")
            .example("0.85 up to 4000 psi.")
            .code(aci("Table 22.2.2.4.3", "β1")),
        own("block", "α1", "Stress block intensity", g, d)
            .help("Uniform stress in the block, over f′c.")
            .example("0.85.")
            .code(aci("22.2.2.4.1", "Whitney stress block"))
            .note("Bearing and strut strength keep the code's own 0.85."),
        own("ecu", "εcu", "Crushing strain", g, d)
            .help("Strain at the compression edge at nominal strength.")
            .example("0.003.")
            .code(aci("22.2.2.1", "Maximum concrete strain")),
        own("cap", "Pn,max", "Axial limit, over Po", g, &["Axial"])
            .help("Share of the concentric strength allowed, for accidental eccentricity.")
            .example("0.80 with ties.")
            .code(aci("Table 22.4.2.1", "Pn,max")),
        own_in("fc_max", "f′c,max", "Maximum f′c", g, "psi", Dim::Pressure, material)
            .help("The sheet does not pass concrete above this.")
            .example("10000.")
            .code(aci("18.2.5", "f′c for special walls")),
        own_in("fy_max", "fy,max", "Maximum fy", g, "psi", Dim::Pressure, material)
            .help("The sheet does not pass vertical bars above this.")
            .example("80000, or 100000 for Grade 100 bars that meet 20.2.2.5.")
            .code(aci("20.2.2.4", "Grades and maximum fy by usage")),
    ]
}

fn edge() -> Vec<InputSpec> {
    let g = "edge";
    let d = &["Boundary"][..];
    vec![
        own("sigma", "σ/f′c", "Edge stress limit, over f′c", g, d)
            .help("Edge stress above which the stress check asks for a special element.")
            .example("0.2.")
            .code(aci("18.10.6.3", "Stress method"))
            .note("Pier edges use it too. The element may stop at three quarters of it, which is 0.15 in the code."),
        own("delta_min", "δu/hw,min", "Least δu/hw", g, d)
            .help("The drift ratio is not taken below this.")
            .example("0.005.")
            .code(aci("18.10.6.2", "Displacement method")),
        own("drift_x", "1.5", "Factor on δu/hw", g, d)
            .help("Allows for drift larger than the design drift.")
            .example("1.5 in 318-14 and 318-19, 1.0 before.")
            .code(aci("18.10.6.2", "Displacement method")),
        own("c_over", "600", "Divisor of the c limit", g, d)
            .help("A special element is needed where c is at least ℓw / (this × factor × δu/hw).")
            .example("600.")
            .code(aci("18.10.6.2", "Displacement method")),
        own("rho_edge", "ρ edge", "End steel ratio that asks for ties", g, d)
            .help("Above it, an end without a special element still needs ties so its bars do not buckle.")
            .example("400/60000 for Grade 60.")
            .code(aci("18.10.6.5", "Edges where special elements are not required")),
        own_in("be_in", "ℓbe", "Boundary element length", g, "in", Dim::Length, d)
            .help("Least length of the special element, or how far edge ties run.")
            .example("12.")
            .code(aci("18.10.6.4", "Horizontal length of the boundary element"))
            .note("Used at both ends."),
        own_in("b_in", "b", "Boundary element width", g, "in", Dim::Length, d)
            .help("Least width of the special element.")
            .example("12 where c/ℓw is 3/8 or more.")
            .code(aci("18.10.6.4", "Width of the boundary element")),
        own_in("zone_ft", "height", "Boundary element height", g, "ft", Dim::Length, d)
            .help("Least height of the special element above the critical section.")
            .example("12.")
            .code(aci("18.10.6.2", "Vertical extent of the boundary element")),
        own_in("hx_max_in", "hx,max", "Maximum hx", g, "in", Dim::Length, d)
            .help("Between bars held by a tie.")
            .example("14, or two thirds of the width in a special element.")
            .code(aci("18.10.6.4", "hx in a boundary element"))
            .code(aci("18.7.5.2", "Hoops and crossties")),
        own_in("s_tie_in", "s ties", "Maximum tie spacing", g, "in", Dim::Length, d)
            .help("Of the boundary ties.")
            .example("4.")
            .code(aci("18.7.5.3", "Tie spacing"))
            .code(aci("18.10.6.5", "Tie spacing at an ordinary edge")),
        own("ash_area", "0.3", "Tie steel coefficient, area", g, d)
            .help("On (Ag/Ach − 1) f′c/fyt.")
            .example("0.3.")
            .code(aci("Eq. 18.7.5.4a", "Confinement Ash")),
        own("ash_min", "0.09", "Tie steel coefficient, least", g, d)
            .help("On f′c/fyt.")
            .example("0.09.")
            .code(aci("Eq. 18.7.5.4b", "Confinement Ash, minimum")),
        own_in("ld_in", "ℓd", "Horizontal bar development", g, "in", Dim::Length, &["Reinforcement"])
            .help("Length the horizontal bars need inside the confined core.")
            .example("12, or less with a hook or a head.")
            .code(aci("Eq. 25.4.2.4a", "Development length")),
    ]
}

fn lintel() -> Vec<InputSpec> {
    let g = "lintel";
    let d = &["Shear", "Flexure"][..];
    vec![
        own("phi_s", "φs", "φ, strut and tie", g, d)
            .help("Strength reduction factor for struts, ties and nodes.")
            .example("0.75.")
            .code(aci("Table 21.2.1", "φ = 0.75 for strut-and-tie")),
        own_in("angle", "θ,min", "Least strut angle", g, "deg", Dim::Angle, d)
            .help("Between a strut and a tie. The sheet adds panels until every strut is steeper.")
            .example("25.")
            .code(aci("23.2.7", "Angle between a strut and a tie")),
        own("beta_s", "βs", "Strut coefficient βs", g, d)
            .help("For a strut that may split along its length.")
            .example("0.75 with web steel of 0.0025 both ways, else 0.4.")
            .code(aci("Table 23.4.3(a)", "βs"))
            .note("A typed value is used for every lintel."),
        own("beta_n", "βn", "Node coefficient βn", g, d)
            .help("For the node where the strut meets the chord.")
            .example("0.80 with one tie at the node.")
            .code(aci("Table 23.9.2", "βn")),
        own("fce_e", "0.8", "Seismic factor on struts", g, d)
            .help("On strut and node strength in a coupling beam.")
            .example("0.8.")
            .code(aci("23.11", "Earthquake-resistant strut-and-tie")),
        own("fy_e", "1.25", "Seismic factor on tie yield", g, d)
            .help("The chord bars are anchored for this times fy in a coupling beam.")
            .example("1.25.")
            .code(aci("23.11", "Earthquake-resistant strut-and-tie")),
        own("v_diag", "V, diagonal", "Shear that asks for diagonal bars", g, d)
            .help("Over λ√f′c Acw, for a coupling beam shorter than twice its depth.")
            .example("4.")
            .code(aci("18.10.7.2", "Diagonal bars")),
        own_in("anchor_in", "ℓd chord", "Lintel bar extension", g, "in", Dim::Length, d)
            .help("How far the lintel bars run past the jamb. Shown on the drawings and in the step; no check uses it.")
            .example("24.")
            .code(aci("Eq. 25.4.2.4a", "Development length")),
    ]
}

fn point_factors() -> Vec<InputSpec> {
    let g = "pointfactors";
    let d = &["Axial"][..];
    vec![
        own("phi_b", "φb", "φ, bearing", g, d).help("Strength reduction factor for bearing on concrete.").example("0.65.").code(aci("Table 21.2.1", "φ = 0.65 for bearing")),
        own("root", "√(A2/A1)", "Bearing increase", g, d)
            .help("For concrete wider than the bearing on all sides.")
            .example("1.0 to 2.0.")
            .code(aci("22.8.3.2", "Design bearing strength"))
            .note("A typed value is used under every load."),
        own("phi_w", "φw", "φ, wall axial", g, d)
            .help("Strength reduction factor in the simplified wall strength.")
            .example("0.65.")
            .code(aci("11.5.3.1", "Simplified axial strength of a wall")),
        own("wall", "0.55", "Wall strength coefficient", g, d)
            .help("Share of f′c Ag in the simplified wall strength.")
            .example("0.55.")
            .code(aci("11.5.3.1", "Simplified axial strength of a wall")),
        own("k", "k", "Effective length factor k", g, d)
            .help("Replaces the value the wall ends give.")
            .example("0.9.")
            .code(aci("Table 11.5.3.2", "Effective length factor k")),
        own_in("lc_ft", "ℓc", "Clear height ℓc", g, "ft", Dim::Length, d)
            .help("Between out-of-plane supports, for the slenderness of the wall under a load.")
            .example("9.")
            .code(aci("11.5.3.1", "Simplified axial strength of a wall")),
        own("spread", "4 tw", "Spread of a load, wall thicknesses", g, d)
            .help("Added to the bearing length to give the wall length that carries the load.")
            .example("4.")
            .code(aci("11.2.3.1", "Effective length for a concentrated load")),
    ]
}

fn load_factors() -> Vec<InputSpec> {
    let g = "loadfactors";
    let basic = || asce("2.3.1", "Basic combinations");
    let quake = || asce("2.3.6", "Combinations with seismic load effects");
    let f = |field: &str, symbol: &str, label: &str, help: &str, example: &str| own(field, symbol, label, g, GOVERNING).help(help).example(example);
    vec![
        f("f_d", "D", "Dead", "With the other gravity loads.", "1.2.").code(basic()),
        f("f_d_min", "D least", "Dead that resists", "The least dead load, which resists overturning.", "0.9.").code(basic()).code(quake()).note("Vertical seismic, 0.2 SDS D, is not added by this sheet. Lower this factor by 0.2 SDS to count it."),
        f("f_d_only", "D alone", "Dead alone", "Dead load with nothing else.", "1.4.").code(basic()),
        f("f_l", "L", "Live with another load", "With wind, seismic, snow or roof live.", "0.5, or 1.0 for a garage, an assembly area or over 100 psf.").code(basic()),
        f("f_l_main", "L main", "Live as the main load", "In the live load combination.", "1.6.").code(basic()),
        f("f_lr", "Lr", "Roof live with another load", "With floor live or wind.", "0.5.").code(basic()),
        f("f_lr_main", "Lr main", "Roof live as the main load", "In the roof combination.", "1.6.").code(basic()),
        f("f_s_e", "S with E", "Snow with seismic", "In the seismic combination.", "0.15 in ASCE 7-22, 0.2 in 7-16.").code(quake()),
        f("f_s_w", "S with W", "Snow with wind", "In the wind combination.", "0.3 in ASCE 7-22, 0.5 in 7-16.").code(basic()),
        f("f_s_l", "S with L", "Snow with live", "In the live load combination.", "0.3 in ASCE 7-22, 0.5 in 7-16.").code(basic()),
        f("f_s_main", "S main", "Snow as the main load", "In the snow combination.", "1.0 in ASCE 7-22, 1.6 in 7-16.").code(basic()),
        f("asd_w", "W ASD", "ASD wind factor of a diaphragm line", "A linked diaphragm gives ASD forces. They are divided by this to come back to strength level.", "0.6.")
            .code(asce("2.4.1", "ASD combinations"))
            .when(When::is("/load_source", &[json!("diaphragm")])),
        f("asd_e", "E ASD", "ASD seismic factor of a diaphragm line", "A linked diaphragm gives ASD forces. They are divided by this to come back to strength level.", "0.7.")
            .code(asce("2.4.5", "ASD combinations with seismic load effects"))
            .when(When::is("/load_source", &[json!("diaphragm")])),
        own_form::why(g),
    ]
}

pub fn schema() -> Schema {
    let groups = vec![
        Group::new("wall", "Wall and openings").view("geometry"),
        Group::new("loading", "Lateral loads").view("loads").report("fbd").note(
            "Add a load from the building, link a diaphragm wall line, or label one and type wind, seismic and earth. Each type is its own case, at strength level.",
        ),
        Group::new("gravity", "Gravity loads").note("They go into every lateral case, once at the most compression and once at the least."),
        Group::new("materials", "Materials and cover"),
        Group::new("web", "Web reinforcement").view("section").note("Minimum steel is the default, and the sheet shows why. Entered bars are held to the same limits."),
        Group::new("ends", "End zones").view("boundary").note("The vertical bars at each end of the wall carry most of the overturning."),
        Group::new("openings", "Opening bars").view("jamb").note("Add or remove an opening in the Wall and openings card."),
        Group::new("ties", "Boundary ties and drift").folded().note("Used only where the sheet finds that an end needs a special boundary element or edge ties."),
        Group::new("shearlimits", "Shear and web factors").folded().note(BLANK),
        Group::new("flexure", "Bending and material factors").folded().note(BLANK),
        Group::new("edge", "Boundary element limits").folded().note(BLANK),
        Group::new("lintel", "Lintel factors").folded().note("The strut-and-tie model of the concrete over openings uses these. A blank box shows the value in use."),
        Group::new("pointfactors", "Point load factors").folded().note("The checks under each point load use these. A blank box shows the value in use."),
        Group::new("loadfactors", "Load factors").folded().note("For the point loads and a linked diaphragm. A blank box shows the value in use."),
    ];
    let mut inputs = Vec::new();
    for card in [
        wall(),
        loads(),
        gravity(),
        materials(),
        web(),
        ends(),
        opening_bars(),
        ties(),
        shear_limits(),
        flexure(),
        edge(),
        lintel(),
        point_factors(),
        load_factors(),
    ] {
        inputs.extend(card);
    }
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
