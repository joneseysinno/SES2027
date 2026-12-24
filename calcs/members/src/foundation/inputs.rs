//! Every input of the footing, one card for each category, the ones changed
//! most at the top (ADR 0138). What the check assumes is a blank box that
//! shows the value in use; typing in it replaces that value.

use serde_json::json;
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::units::Dim;

use ses_concrete::footing::WallPoint;

use super::GOVERNING;
use crate::own_inputs;

fn aci(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("aci-318-19", loc, title)
}

fn ibc(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("ibc-2024", loc, title)
}

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn toggle(path: &str, label: &str, group: &str) -> InputSpec {
    InputSpec::new(path, label, group, Kind::Toggle).drives(GOVERNING)
}

fn own(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    own_inputs::own(field, symbol, label, group, unit, dim).drives(moves(field))
}

fn spot() -> When {
    When::is("/kind", &[json!("spot")])
}

fn wall() -> When {
    When::is("/kind", &[json!("continuous")])
}

fn plate() -> When {
    When::is("/support", &[json!("base_plate")])
}

const BARS: &[(&str, &str)] =
    &[("N3", "#3"), ("N4", "#4"), ("N5", "#5"), ("N6", "#6"), ("N7", "#7"), ("N8", "#8"), ("N9", "#9"), ("N10", "#10"), ("N11", "#11")];

fn size() -> Vec<InputSpec> {
    let g = "size";
    vec![
        InputSpec::new("/kind", "Footing", g, Kind::choice(&[("spot", "Spot, under a post"), ("continuous", "Continuous, under a wall")]))
            .help("A continuous footing is worked one foot at a time.")
            .example("Continuous for the 18 x 10 in. footing under a stem wall.")
            .code(aci("13.3.1.1", "Base area from unfactored loads"))
            .drives(GOVERNING),
        num("/width_ft", "Width B", g, "ft", Dim::Length)
            .symbol("B")
            .sketch("b")
            .help("Across the wall. On a spot footing, the way the moment tips it.")
            .example("18/12 for an 18 in. footing.")
            .code(aci("13.3.1.1", "Base area from unfactored loads"))
            .code(ibc("1809.4", "Depth and width of footings")),
        num("/length_ft", "Length L", g, "ft", Dim::Length)
            .symbol("L")
            .when(spot())
            .sketch("l")
            .help("The other side.")
            .example("B for a square footing.")
            .code(aci("13.3.1.1", "Base area from unfactored loads")),
        num("/thickness_in", "Thickness t", g, "in", Dim::Length)
            .symbol("t")
            .sketch("t")
            .help("Top to bottom of the concrete.")
            .example("10. 12 where bars must be 6 in. or more from the top.")
            .code(aci("14.3.2.1", "Least thickness of plain footings"))
            .code(aci("13.3.1.2", "Overall depth for bottom reinforcement")),
        num("/depth_in", "Bottom below grade", g, "in", Dim::Length)
            .symbol("D")
            .sketch("depth")
            .help("Finished grade to the underside of the footing. The soil over the footing is counted as weight.")
            .example("30 at the frost depth of a mountain valley.")
            .code(ibc("1809.4", "Depth and width of footings"))
            .code(ibc("1809.5", "Frost protection")),
        num("/frost_in", "Frost depth", g, "in", Dim::Length)
            .symbol("frost")
            .help("From the building department. Blank takes the project's; a footing with a seismic load does not pass without one. Zero leaves it out.")
            .example("30 in Sanpete County, Utah. 0 where the ground does not freeze.")
            .code(ibc("1809.5", "Frost protection")),
    ]
}

fn support() -> Vec<InputSpec> {
    let g = "support";
    let face = || aci("Table 13.2.7.1", "Location of the critical section");
    vec![
        InputSpec::new("/support", "What stands on it", g, Kind::choice(&[("concrete", "Concrete stem, pedestal or column"), ("masonry", "Masonry wall"), ("base_plate", "Post on a base plate")]))
            .help("Bending is checked at the face of concrete, halfway to the face of masonry, and halfway from a post's face to its plate's edge.")
            .example("Concrete for a porch post on a pedestal.")
            .code(face())
            .drives(GOVERNING),
        num("/support_b_in", "Support along B", g, "in", Dim::Length)
            .symbol("cb")
            .sketch("cb")
            .help("The wall's thickness, or the side of the pedestal or post along B.")
            .example("6 for a 6 in. stem wall. 8 for a pedestal.")
            .code(face()),
        num("/support_l_in", "Support along L", g, "in", Dim::Length)
            .symbol("cl")
            .when(spot())
            .help("The other side of the pedestal or post.")
            .example("cb for a square pedestal.")
            .code(face()),
        num("/plate_b_in", "Base plate along B", g, "in", Dim::Length)
            .symbol("pb")
            .when(plate())
            .help("Side of the steel plate the post stands on.")
            .example("5.5 under a 6x6 post base.")
            .code(face()),
        num("/plate_l_in", "Base plate along L", g, "in", Dim::Length)
            .symbol("pl")
            .when(plate())
            .help("The plate's other side.")
            .example("pb for a square plate.")
            .code(face()),
        num("/offset_in", "Off centre along B", g, "in", Dim::Length)
            .symbol("off")
            .help("From the middle of the footing to the middle of the support. The load then tips the footing.")
            .example("4 where the property line keeps the footing to one side.")
            .code(aci("13.3.1.1", "Base area from unfactored loads")),
        num("/stem_ft", "Height of the stem or pedestal", g, "ft", Dim::Length)
            .symbol("hs")
            .sketch("stem")
            .help("Concrete between the footing and the wood. A shear at its top tips the footing with this arm.")
            .example("26/12 for a footing 30 in. down with the concrete 6 in. out of the ground, 10 in. thick.")
            .basis("The foundation section."),
    ]
}

fn soil() -> Vec<InputSpec> {
    let g = "soil";
    vec![
        num("/allowable_pressure_psf", "Allowable bearing qa", g, "psf", Dim::Pressure)
            .symbol("qa")
            .help("What the soil may carry under unfactored loads. Follows the project's soil when linked.")
            .example("1500 for clay and silt without a soils report.")
            .code(ibc("1806.2", "Presumptive load-bearing values"))
            .picks(&[("1,500", "1500"), ("2,000", "2000"), ("3,000", "3000")]),
        toggle("/net", "qa is a net pressure", g)
            .help("A net allowable leaves out the weight of the soil that was dug away. The table in the code does not say it is net, so this starts off.")
            .example("Yes when the soils report says net allowable bearing.")
            .code(ibc("1806.2", "Presumptive load-bearing values")),
        own("lateral_increase", "Cq", "Increase for wind or seismic", g, "", Dim::Ratio)
            .help("On qa, in combinations with wind or seismic.")
            .example("4/3 where the soils report allows one third more.")
            .code(ibc("1806.1", "Load combinations")),
        own("mu", "mu", "Friction μ", g, "", Dim::Ratio)
            .help("Of concrete on the soil, against sliding.")
            .example("0.35 on sandy gravel.")
            .code(ibc("Table 1806.2", "Presumptive load-bearing values")),
        own("q_lat", "qlat", "Lateral bearing per foot down", g, "pcf", Dim::UnitWeight)
            .help("Soil pushing back on the footing's side. It grows with depth.")
            .example("150 for sand and silty sand. 0 to leave it out.")
            .code(ibc("Table 1806.2", "Presumptive load-bearing values")),
        own("gamma_s", "gs", "Soil over the footing", g, "pcf", Dim::UnitWeight)
            .help("Its weight presses on the soil below, and holds the footing down.")
            .example("120 for compacted fill.")
            .code(asce("3.1", "Dead loads")),
    ]
}

fn point_columns() -> Vec<InputSpec> {
    let g = "loads";
    let n = |path: &str, label: &str, unit: &str, dim: Dim| InputSpec::new(path, label, g, Kind::number(dim, unit));
    let mut out = vec![
        InputSpec::new("/label", "Load", g, Kind::Text { multiline: false }).help("What brings the load, and which end of it.").example("Garage door header, left end.").basis("The framing plan."),
    ];
    for (path, label, what, eg) in [
        ("/dead", "D", "Dead load", "3100"),
        ("/live", "L", "Floor live load", "1200"),
        ("/snow", "S", "Snow load", "7900"),
        ("/roof_live", "Lr", "Roof live load", "2900"),
        ("/wind", "W", "Wind load", "-1500 for a net uplift"),
        ("/seismic", "E", "Earthquake load", "2000 at a shear wall's end"),
    ] {
        out.push(n(path, label, "lb", Dim::Force).help(&format!("{what} it brings, unfactored; up is negative.")).example(&format!("{eg}.")).code(asce("2.4.1", "Allowable stress combinations")));
    }
    let room = |s: InputSpec, help: &str, eg: &str| s.help(help).example(eg).basis("The floor and foundation plans.");
    out.push(room(n("/near_ft", "Wall beside it", "ft", Dim::Length), "Wall on the side away from the opening; half of it where another opening is past it. With no opening, to the nearer end.", "2 for a short return beside a garage door."));
    out.push(room(n("/far_ft", "Wall the other way", "ft", Dim::Length), "Footing the other way, past the opening if there is one.", "20."));
    out.push(room(n("/open_ft", "Opening beside it", "ft", Dim::Length), "Clear width. Zero: wall both sides.", "18 beside an 18 ft garage door."));
    out.push(room(n("/pier_ft", "Narrow pier", "ft", Dim::Length), "Length of a pier between two openings that brings both headers' ends down as one load; the footing beside it is then half the pier and half the opening. Zero: not one.", "2 between two windows."));
    out
}

fn loads() -> Vec<InputSpec> {
    let g = "loads";
    vec![
        InputSpec::new("/sds", "SDS", g, Kind::optional(Dim::Ratio, ""))
            .symbol("SDS")
            .help("Adds 0.2 SDS D up and down to the seismic rows of the concrete checks. Blank takes the project's; a footing with a seismic load does not pass without one. Zero leaves it out.")
            .example("0.52 at the Bailey house.")
            .code(asce("12.4.2.2", "Vertical seismic load effect")),
        num("/near_ft", "Point load to the nearer end of the wall", g, "ft", Dim::Length)
            .symbol("a")
            .when(wall())
            .help("Straight wall and footing on that side of the post or hold-down, up to a corner without lapped bars or a step.")
            .example("0.5 for a hold-down at an outside corner, if the bars do not turn it.")
            .basis("The foundation plan."),
        num("/far_ft", "Point load to the farther end", g, "ft", Dim::Length)
            .symbol("b")
            .when(wall())
            .help("The other way along the wall.")
            .example("20.")
            .basis("The foundation plan."),
        num("/open_ft", "Opening beside the point load", g, "ft", Dim::Length)
            .symbol("Lo")
            .when(wall())
            .help("Clear width of a door or window on one side of the point load, for a header's end. The wall load over it came down through the header, so it is left off that side, and the point load to the nearer end is then the wall on the other side. Zero: wall both sides.")
            .example("18 beside the garage door.")
            .basis("The floor plan."),
        num("/pier_ft", "Narrow pier under the point load", g, "ft", Dim::Length)
            .symbol("c")
            .when(wall())
            .help("Length of a pier between two openings, when the point load is both headers' ends on it. No wall load is put on the soil past the pier; the point load to the nearer end is then half the pier and half the smaller opening. Zero: wall both sides.")
            .example("2 between two 3 ft windows.")
            .basis("The floor plan."),
        InputSpec::new("/points", "Point loads along the wall", g, Kind::Table { columns: point_columns(), blank: json!(WallPoint { near_ft: 10.0, far_ft: 10.0, ..Default::default() }) })
            .when(wall())
            .drives(GOVERNING)
            .help("One row for each header end, post or beam on this wall, unfactored; up is negative. Every row is checked where it stands, and the worst is worked in the steps. Leave the wall load over an opening out of the line loads: it is in the header's reaction.")
            .example("Garage door header, each end: 3,100 lb dead, 7,900 lb snow, 8 ft of wall, 18 ft of opening.")
            .code(asce("2.4.1", "Allowable stress combinations")),
    ]
}

fn side() -> Vec<InputSpec> {
    let g = "moments";
    vec![
        toggle("/both_ways", "Wind and seismic act both ways", g)
            .help("Each row with wind or seismic is also run with it reversed.")
            .example("No where the wind load given already is the uplift case.")
            .code(asce("2.4.1", "Allowable stress combinations")),
        own("stability", "FS", "Extra factor on uplift, tipping, sliding", g, "", Dim::Ratio)
            .help("Multiplies what pushes. The combinations with 0.6D already hold a margin, so this starts at 1.")
            .example("1.5 where a building department asks for it.")
            .code(asce("2.4.1", "Allowable stress combinations")),
    ]
}

fn steel() -> Vec<InputSpec> {
    let g = "bars";
    let bend = || aci("7.6.1.1", "Minimum flexural reinforcement in one-way slabs");
    vec![
        InputSpec::new("/bar", "Bar", g, Kind::choice(BARS))
            .help("Size of the bottom bars.")
            .example("#4 for a house.")
            .code(aci("13.3.2.1", "One-way shallow foundations"))
            .drives(GOVERNING),
        num("/bars_b", "Bars along B", g, "", Dim::Ratio)
            .symbol("nb")
            .when(spot())
            .help("How many run the B way.")
            .example("3 in a 24 in. footing.")
            .code(aci("8.6.1.1", "Minimum flexural reinforcement in two-way slabs")),
        num("/bars_l", "Bars along L, or lengthwise", g, "", Dim::Ratio)
            .symbol("nl")
            .help("How many run the L way. In a wall footing, the bars that run with the wall.")
            .example("2 in an 18 in. wall footing.")
            .code(aci("14.1.4", "Plain concrete in Seismic Design Categories D to F")),
        num("/cross_spacing_in", "Spacing of bars across the footing (0: none)", g, "in", Dim::Length)
            .symbol("s")
            .when(wall())
            .help("Most house footings have none and carry the bend as plain concrete.")
            .example("12 under a tall retaining stem.")
            .code(bend()),
        toggle("/hooked", "Hooked ends", g)
            .help("A standard hook needs less room than a straight bar.")
            .example("Yes for a small, heavily loaded footing.")
            .code(aci("25.4.3.1", "Development length of a standard hook")),
        num("/top_bars", "Bars in the top of the stem", g, "", Dim::Ratio)
            .symbol("nt")
            .when(wall())
            .help("Same size as the footing's. They carry the wall over the spot a hold-down lifts.")
            .example("1 near the top of a short stem.")
            .code(aci("22.2", "Flexural strength")),
        num("/fc", "f′c", g, "psi", Dim::Pressure)
            .symbol("fc")
            .help("Specified compressive strength. Follows the project's concrete when linked.")
            .example("3000 for a footing in ground that freezes.")
            .code(aci("19.2.1.1", "Limits on f'c by application"))
            .picks(&[("2500", "2500"), ("3000", "3000"), ("4000", "4000")]),
        num("/fy", "fy", g, "psi", Dim::Pressure)
            .symbol("fy")
            .help("Yield strength of the bars. Follows the project's reinforcement when linked.")
            .example("60000 for Grade 60, the usual.")
            .code(aci("Table 20.2.2.4a", "Nonprestressed reinforcement"))
            .picks(&[("Grade 60", "60000"), ("Grade 40", "40000")]),
        own("cover_in", "cover", "Clear cover under the bars", g, "in", Dim::Length)
            .help("Concrete cast against the ground.")
            .example("3.")
            .code(aci("Table 20.5.1.3.1", "Specified concrete cover")),
    ]
}

fn sizing() -> Vec<InputSpec> {
    vec![
        InputSpec::new("/max_width_ft", "Widest to try (0: any)", "optimizer", Kind::number(Dim::Length, "ft"))
            .help("The sizing table stops at this width.")
            .example("3 beside a property line.")
            .basis("The engineer's choice."),
    ]
}

fn factors() -> Vec<InputSpec> {
    let g = "factors";
    vec![
        own("phi_f", "phif", "φ, bending with bars", g, "", Dim::Ratio)
            .help("Where the steel yields well before the concrete crushes.")
            .example("0.9.")
            .code(aci("Table 21.2.2", "Strength reduction factor"))
            .note("Blank: follows the strain in the bars."),
        own("phi_v", "phiv", "φ, shear with bars", g, "", Dim::Ratio)
            .help("On Vc, one-way and two-way.")
            .example("0.75.")
            .code(aci("Table 21.2.1", "Strength reduction factors")),
        own("phi_p", "phip", "φ, plain concrete", g, "", Dim::Ratio)
            .help("Bending and shear with no bars counted.")
            .example("0.6.")
            .code(aci("Table 21.2.1", "Strength reduction factors")),
        own("phi_b", "phib", "φ, bearing", g, "", Dim::Ratio)
            .help("The stem, pedestal or plate pressing on the footing.")
            .example("0.65.")
            .code(aci("Table 21.2.1", "Strength reduction factors")),
        own("lambda", "lam", "Lightweight factor λ", g, "", Dim::Ratio)
            .help("On √f′c.")
            .example("1. 0.75 for all-lightweight concrete.")
            .code(aci("19.2.4", "Lightweight concrete")),
        own("lambda_s", "lams", "Size effect λs in shear", g, "", Dim::Ratio)
            .help("Deep members without stirrups are weaker in shear. The code lets a shallow footing leave this out.")
            .example("sqrt(2/(1 + d/10)) to count it, worked by hand.")
            .code(aci("13.2.6.2", "Size effect in shallow foundations")),
        own("alpha_s", "as", "Column place factor αs", g, "", Dim::Ratio)
            .when(spot())
            .help("In two-way shear: 40 for a column inside the footing, 30 at an edge, 20 at a corner.")
            .example("30 for a footing on a property line.")
            .code(aci("22.6.5.3", "Column location factor")),
        own("gamma_c", "gc", "Unit weight of concrete", g, "pcf", Dim::UnitWeight)
            .help("For the footing and its stem.")
            .example("150 with its steel.")
            .code(asce("3.1", "Dead loads")),
    ]
}

fn limits() -> Vec<InputSpec> {
    let g = "limits";
    vec![
        own("ld_in", "ld", "Development length", g, "in", Dim::Length)
            .help("What a bottom bar needs past the critical section to reach yield. The bars count only as far as they are developed.")
            .example("12, the least the code allows for a straight bar.")
            .code(aci("25.4.2.4", "Development length")),
        own("h_loss_in", "dh", "Thickness not counted, plain concrete", g, "in", Dim::Length)
            .help("The bottom against the ground is rough, so plain concrete is figured this much thinner.")
            .example("2. 0 on a mud slab.")
            .code(aci("14.5.1.7", "Thickness where cast against soil")),
        own("t_min_in", "tmin", "Least thickness, plain footing", g, "in", Dim::Length)
            .help("Where bars do not count.")
            .example("8.")
            .code(aci("14.3.2.1", "Least thickness of plain footings")),
        own("d_min_in", "dmin", "Least depth to the bars", g, "in", Dim::Length)
            .help("Under this the bars do not count.")
            .example("6.")
            .code(aci("13.3.1.2", "Overall depth for bottom reinforcement")),
        own("rho_min", "rhomin", "Least steel ratio across the bend", g, "", Dim::Ratio)
            .help("Under this the bars do not count.")
            .example("0.0018.")
            .code(aci("7.6.1.1", "Minimum flexural reinforcement in one-way slabs")),
        own("s_max_in", "smax", "Widest bar spacing", g, "in", Dim::Length)
            .help("Over this the bars do not count.")
            .example("18.")
            .code(aci("7.7.2.3", "Maximum spacing of reinforcement")),
        own("rho_long", "rholong", "Least lengthwise steel ratio", g, "", Dim::Ratio)
            .when(wall())
            .help("Of the footing's cross section, in two #4 or more.")
            .example("0 in Seismic Design Category A to C.")
            .code(aci("14.1.4", "Plain concrete in Seismic Design Categories D to F")),
        own("b_min_in", "Bmin", "Least width", g, "in", Dim::Length)
            .help("Of any footing.")
            .example("12.")
            .code(ibc("1809.4", "Depth and width of footings")),
        own("depth_min_in", "Dmin", "Least depth below grade", g, "in", Dim::Length)
            .help("Even where frost does not reach.")
            .example("12.")
            .code(ibc("1809.4", "Depth and width of footings")),
        own_inputs::why(g),
    ]
}

/// The checks a value of the engineer's moves.
fn moves(field: &str) -> &'static [&'static str] {
    const SOIL: &[&str] = &["Bearing", "Uplift", "Overturning", "Sliding", "Bending", "Bending, top", "One-way shear", "Two-way shear", "Bearing on concrete", "Point load on the soil", "Hold-down", "Grade beam"];
    match field {
        "gamma_c" | "gamma_s" => SOIL,
        "lateral_increase" => &["Bearing", "Point load on the soil", "Grade beam"],
        "stability" => &["Uplift", "Overturning", "Sliding", "Hold-down"],
        "mu" | "q_lat" => &["Sliding"],
        "phi_f" => &["Bending", "One-way shear", "Two-way shear", "Thickness and steel", "Grade beam"],
        "phi_v" => &["One-way shear", "Two-way shear", "Grade beam"],
        "phi_p" | "h_loss_in" => &["Bending", "Bending, top", "One-way shear", "Two-way shear", "Thickness and steel", "Grade beam"],
        "phi_b" => &["Bearing on concrete"],
        "lambda" | "cover_in" => &["Bending", "Bending, top", "One-way shear", "Two-way shear", "Thickness and steel", "Grade beam"],
        "lambda_s" => &["One-way shear", "Two-way shear", "Grade beam"],
        "alpha_s" => &["Two-way shear"],
        "ld_in" | "d_min_in" | "rho_min" | "s_max_in" => &["Bending", "One-way shear", "Two-way shear", "Thickness and steel"],
        "t_min_in" | "rho_long" => &["Thickness and steel"],
        "b_min_in" | "depth_min_in" => &["Depth and width"],
        _ => GOVERNING,
    }
}

pub fn schema() -> Schema {
    let mut inputs = Vec::new();
    for card in [size(), support(), soil(), loads(), side(), steel(), sizing(), factors(), limits()] {
        inputs.extend(card);
    }
    let gravity = &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr")];
    let all = &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")];
    Schema {
        one_picture: None,
        named_cells: Vec::new(),
        loads: vec![
            LoadList::new("/areas", "Tributary areas", "psf", gravity),
            LoadList::new("/lines", "Line loads", "plf", all),
            LoadList::new("/axial", "Point loads", "lb", all),
            LoadList::new("/shears", "Shears", "lb", all),
            LoadList::new("/moments", "Moments", "ft·lb", all),
        ],
        groups: vec![
            Group::new("size", "Footing").view("section").note("Sizes are in feet across and inches thick. Type 18/12 for 18 in."),
            Group::new("support", "Wall, pedestal or post").view("plan").note("Where bending and shear are checked depends on what stands on the footing."),
            Group::new("soil", "Soil").view("pressure").note(
                "Bearing is checked with everything the soil feels: the load from above, the concrete and the soil over the footing. The bearing value and frost depth follow the project when linked.",
            ),
            Group::new("loads", "Loads down and up").view("loads").note(
                "Unfactored, by case; up is negative. Loads from the post, column or wall above come along the force flow. On a wall footing, areas and line loads are per foot of wall, and a point load is a post beside an opening or a hold-down.",
            ),
            Group::new("moments", "Shear and moment").view("pressure").note(
                "At the top of the stem or pedestal, along B; per foot of wall on a wall footing. Shear tips the footing with the height of the stem and the footing as its arm.",
            ),
            Group::new("bars", "Concrete and bars").view("plan").note("The sheet counts bars in bending only where they are deep enough, close enough and developed. Otherwise the footing is checked as plain concrete, and the results say so."),
            Group::new("optimizer", "Optimizer").view("section").note(
                "The optimizer steps the width up and finds the least thickness and steel that passes at each. Use puts a row of the table on the sheet; Option adds one to the results and the print.",
            ),
            Group::new("factors", "Strength factors").folded().note("A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back."),
            Group::new("limits", "Code limits").folded().note("The limits the checks hold the footing to. A blank box shows the code's."),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}
