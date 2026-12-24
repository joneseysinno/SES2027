//! Every input of the wood diaphragm, one card for each category (ADR 0138).
//! The page builds itself from this. What the check assumes is a blank box
//! that shows the value in use; typing in it replaces that value.

use serde_json::{Value, json};
use ses_calc::own_form;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Layout, NamedCell, Schema, SketchPlace, When};
use ses_calc::units::Dim;
use ses_wood::lumber::{grade_choices, species_choices};

const MAKER: &str = "Simpson Strong-Tie's allowable loads, 160 column.";
const GOV: &[&str] = &["Diaphragm", "Sheathing", "Zone A", "Chord", "Collector", "Splice", "Drag connection", "Open front", "Openings"];

/// The ratios each card's inputs drive (see `governing`): a card's header
/// says what changing it does.
fn pod_ratios(group: &str) -> &'static [&'static str] {
    match group {
        "geometry" => &["Diaphragm", "Aspect", "Open front", "Openings"],
        "sheathing" => &["Sheathing", "Zone A", "Drag connection", "Openings"],
        "framing" => &["Chord", "Collector", "Splice", "Drag connection", "Openings"],
        "joints" => &["Splice", "Drag connection"],
        "openfront" => &["Open front"],
        _ => &["Diaphragm", "Sheathing", "Openings"],
    }
}

fn sdpws(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("sdpws-2021", loc, title)
}

fn ibc(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("ibc-2024", loc, title)
}

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn nds(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("nds-2024", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOV)
}

fn opt(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::optional(dim, unit)).drives(GOV)
}

fn choice(path: &str, label: &str, group: &str, options: &[(&str, &str)]) -> InputSpec {
    InputSpec::new(path, label, group, Kind::choice(options)).drives(GOV)
}

fn toggle(path: &str, label: &str, group: &str) -> InputSpec {
    InputSpec::new(path, label, group, Kind::Toggle).drives(GOV)
}

fn own(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    own_form::own(field, symbol, label, group, unit, dim).drives(GOV)
}

fn col(path: &str, label: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, "", Kind::number(dim, unit))
}

fn opt_col(path: &str, label: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, "", Kind::Number { dim, unit: unit.into(), min: None, max: None, optional: true })
}

fn table(path: &str, label: &str, group: &str, columns: Vec<InputSpec>, blank: Value) -> InputSpec {
    InputSpec::new(path, label, group, Kind::Table { columns, blank }).drives(GOV)
}

fn rigid_or_envelope() -> When {
    When::is("/distribution", &[json!("rigid"), json!("envelope")])
}

fn two_zones() -> When {
    When::is("/zone_mode", &[json!("two_zone")])
}

const DRAWINGS: &str = "The drawings.";
const ANALOGY: &str = "Statics: the diaphragm as a deep beam.";

fn openings() -> ClauseRef {
    ibc("2305.1.1", "Openings in shear panels")
}

fn geometry() -> Vec<InputSpec> {
    let g = "geometry";
    vec![
        num("/depth_ft", "Depth (between chords)", g, "ft", Dim::Length)
            .symbol("W")
            .sketch("W")
            .help("Measured along the wall lines; the chords run along the length.")
            .example("30 for a 40 × 30 ft roof with the load along the 40 ft side.")
            .code(sdpws("Table 4.2.2", "Maximum diaphragm aspect ratios")),
        num("/length_ft", "Length (along the load)", g, "ft", Dim::Length)
            .symbol("L")
            .sketch("L")
            .help("Overall length. Diaphragm beyond the first or last wall line is a cantilever.")
            .example("40.")
            .code(sdpws("Table 4.2.2", "Maximum diaphragm aspect ratios")),
        table(
            "/openings",
            "Openings",
            g,
            vec![
                col("/x_ft", "x", "ft", Dim::Length).help("From the left end to the opening's left edge.").example("10.").basis(DRAWINGS),
                col("/length_ft", "Along L", "ft", Dim::Length).help("Size along the length.").example("10 for a stair.").basis(DRAWINGS),
                col("/width_ft", "Across W", "ft", Dim::Length).help("Size across the depth. It comes off the depth that carries shear.").example("4 for a stair.").basis(DRAWINGS),
                col("/y_ft", "y", "ft", Dim::Length).help("From the bottom chord to the opening. It sets the strips each side, which share the shear by depth.").example("0 against the wall.").basis(DRAWINGS),
                opt_col("/along_ft", "Straps along L", "ft", Dim::Length)
                    .help("Strap and blocking past each corner, along the length. Blank: the shortest that brings the shear down to what the sheathing may carry.")
                    .example("5.")
                    .code(openings()),
                opt_col("/across_ft", "Straps across W", "ft", Dim::Length)
                    .help("Strap and blocking past each corner, across the depth. Blank: the shortest that works.")
                    .example("6.")
                    .code(openings()),
            ],
            json!({ "x_ft": 10.0, "length_ft": 8.0, "width_ft": 8.0, "y_ft": 0.0, "along_ft": null, "across_ft": null }),
        )
        .help("Openings cut the net depth. Straps and blocking past their corners hand what is cut out to the sheathing around, the sub-diaphragm. They may not cross a wall line.")
        .example("A stair, a skylight or a chimney.")
        .code(openings())
        .basis(ANALOGY),
        toggle("/block_openings", "Block the sub-diaphragms", g)
            .help("Every panel edge blocked inside the straps' reach around each opening, where the rest of the diaphragm is not. More shear there means shorter straps.")
            .example("Yes for a stair in an unblocked floor.")
            .code(openings())
            .code(sdpws("Table 4.2A", "Nominal unit shear capacities for wood-frame diaphragms")),
        choice(
            "/opening_strap",
            "Straps at openings",
            g,
            &[("", "Lightest that works"), ("CS22", "CS22"), ("CS20", "CS20"), ("CS18", "CS18"), ("CS16", "CS16"), ("CS14", "CS14"), ("CMSTC16", "CMSTC16"), ("CMST14", "CMST14"), ("CMST12", "CMST12")],
        )
        .help("Coil strap, cut to run past both corners of the opening.")
        .example("CS16, 1,705 lb.")
        .basis(MAKER),
    ]
}

fn wall_lines() -> Vec<InputSpec> {
    let g = "lines";
    vec![
        table(
            "/wall_lines",
            "Wall lines",
            g,
            vec![
                InputSpec::new("/label", "Line", "", Kind::Text { multiline: false }).help("Grid name. Blank: A, B, C in order.").example("A, or 1.").basis(DRAWINGS),
                col("/x_ft", "x", "ft", Dim::Length).help("From the left end.").example("0, and L for the last.").basis(DRAWINGS),
                opt_col("/rigidity", "Rigidity", "", Dim::Ratio)
                    .help("Rigid only. Blank: the line's shear wall length.")
                    .example("2 for a line twice as stiff as one of 1.")
                    .code(asce("12.8.4", "Horizontal distribution of forces")),
                opt_col("/depth_ft", "Length", "ft", Dim::Length)
                    .help("Length of the roof or floor edge on this line. Blank: the whole depth W.")
                    .example("41.7 where an L-shaped plan is shorter there.")
                    .basis(DRAWINGS),
            ],
            json!({ "label": "", "x_ft": 0.0, "rigidity": null, "depth_ft": null }),
        )
        .help("Where shear walls hold the diaphragm.")
        .example("0 and L for a simple box; add one at L/2 for a wall in the middle.")
        .code(sdpws("4.2", "Wood-frame diaphragms")),
        table(
            "/wall_segments",
            "Shear walls",
            g,
            vec![
                InputSpec::new("/line", "On line", "", Kind::Text { multiline: false }).help("The wall line's name.").example("A.").basis(DRAWINGS),
                col("/y_ft", "From y", "ft", Dim::Length).help("From the bottom chord to the start of the wall.").example("0 at the corner.").basis(DRAWINGS),
                col("/length_ft", "Length", "ft", Dim::Length).help("Length of the wall along the line.").example("10.").basis(DRAWINGS),
            ],
            json!({ "line": "A", "y_ft": 0.0, "length_ft": 10.0 }),
        )
        .help("Where the walls sit on each line. Sets the collector force and, for rigid, the line's rigidity.")
        .example("Two 6 ft walls on line A with a door between them.")
        .code(asce("12.10.2.1", "Collector elements requiring load combinations with overstrength")),
    ]
}

fn sharing() -> Vec<InputSpec> {
    let g = "fbd";
    vec![
        choice(
            "/distribution",
            "Diaphragm is",
            g,
            &[
                ("flexible", "Flexible (tributary): usual for wood"),
                ("rigid", "Rigid (by rigidity, with torsion)"),
                ("envelope", "Envelope: design for both"),
            ],
        )
        .help("Flexible: each bay is a simple span and a line takes the load either side of it. Rigid: lines share by rigidity, and the offset between the load and the centre of rigidity twists the diaphragm. Envelope takes the larger force everywhere.")
        .example("Envelope when you are not sure.")
        .code(asce("12.3.1", "Diaphragm flexibility")),
        toggle("/accidental_torsion", "Add accidental torsion to seismic", g)
            .when(rigid_or_envelope())
            .help("Moves the seismic load off its centre, both ways.")
            .example("Yes for every rigid diaphragm in seismic.")
            .code(asce("12.8.4.2", "Accidental torsion")),
        own("torsion", "e", "Accidental offset, part of L", g, "", Dim::Ratio)
            .when(rigid_or_envelope())
            .help("How far the load moves, as a part of the length.")
            .example("0.05*1.5 for a torsional amplification Ax of 1.5.")
            .code(asce("12.8.4.2", "Accidental torsion")),
    ]
}

fn loads() -> Vec<InputSpec> {
    let row = || -> Vec<InputSpec> {
        vec![
            opt_col("/from_ft", "From x", "ft", Dim::Length).help("Blank: the whole length.").example("0.").basis(DRAWINGS),
            opt_col("/to_ft", "To x", "ft", Dim::Length).help("Blank: the whole length.").example("20 for a load on the first 20 ft.").basis(DRAWINGS),
        ]
    };
    let extra = || {
        col("/add_plf", "+ plf", "plf", Dim::LineLoad)
            .help("Any other line load, added to the row's own.")
            .example("50 from a parapet worked by hand.")
            .basis("The engineer's own load.")
    };
    let mut wind = vec![
        col("/p_psf", "p", "psf", Dim::Pressure)
            .help("Net wall pressure, windward plus leeward, strength level.")
            .example("20.")
            .code(asce("27.3", "Wind loads on buildings")),
        col("/h_ft", "h", "ft", Dim::Length)
            .help("Wall height the diaphragm carries: half the story below, and half above or up to the parapet top.")
            .example("9/2 + 3 for a 9 ft wall and a 3 ft parapet.")
            .basis("Tributary height."),
        extra(),
    ];
    wind.extend(row());
    let mut seismic = vec![
        col("/coef", "Cp", "", Dim::Ratio)
            .help("Fpx/wpx from the seismic sheet, between 0.2 and 0.4 SDS·Ie.")
            .example("0.2.")
            .code(asce("12.10.1.1", "Diaphragm design forces")),
        opt_col("/story_coef", "Fx/w", "", Dim::Ratio)
            .help("The story force over the same weight, from the seismic sheet: what the shear walls take. Blank gives them Cp's force, which is usually more.")
            .example("0.154.")
            .code(asce("12.8.3", "Vertical distribution of seismic forces")),
        col("/dead_psf", "Dead", "psf", Dim::Pressure).help("Weight of the floor or roof.").example("15.").basis("The project's surface loads."),
        col("/wall_plf", "Walls", "plf", Dim::LineLoad)
            .help("Weight of the walls that move with this strip, per foot of length: usually half the height above and below.")
            .example("2*12*4.5 for two 12 psf walls, half of 9 ft high.")
            .code(asce("12.10.1.1", "Diaphragm design forces")),
    ];
    seismic.extend(row());
    let mut earth = vec![
        col("/gamma_pcf", "γ", "pcf", Dim::UnitWeight)
            .help("Equivalent fluid pressure, at rest, since the diaphragm stops the wall top from moving.")
            .example("60.")
            .basis("The soils report."),
        col("/h_ft", "Soil h", "ft", Dim::Length).help("Retained height above the wall's base support.").example("7.").basis(DRAWINGS),
        col("/span_ft", "Wall L", "ft", Dim::Length).help("From the wall's base support up to this diaphragm.").example("9.").basis(DRAWINGS),
        col("/q_psf", "q", "psf", Dim::Pressure).help("Lateral pressure from a surcharge.").example("0.5*100 for a 100 psf surcharge at K0 = 0.5.").basis("The soils report."),
        extra(),
    ];
    earth.extend(row());
    vec![
        table("/wind", "Wind", "wind", wind, json!({ "p_psf": 20.0, "h_ft": 5.0, "add_plf": 0.0, "from_ft": null, "to_ft": null }))
            .help("One row for each strip of wall. w = p × h + the extra line load.")
            .example("p 20, h 6 is 120 plf.")
            .code(asce("2.4.1", "Basic combinations")),
        table("/seismic", "Seismic", "seismic", seismic, json!({ "coef": 0.2, "story_coef": null, "dead_psf": 15.0, "wall_plf": 0.0, "from_ft": null, "to_ft": null }))
            .help("One row for each strip. w = Cp × (dead × W + walls).")
            .example("Cp 0.2, 10 psf over 30 ft and 100 plf of wall is 80 plf.")
            .code(asce("12.10.1.1", "Diaphragm design forces"))
            .code(asce("2.4.5", "Basic combinations with seismic load effects")),
        table("/earth", "Earth", "earth", earth, json!({ "gamma_pcf": 60.0, "h_ft": 7.0, "span_ft": 9.0, "q_psf": 0.0, "add_plf": 0.0, "from_ft": null, "to_ft": null }))
            .help("Soil against a wall that spans from its base up to this diaphragm. The top reaction is γh³/(6L) + qh²/(2L).")
            .example("γ 60, soil 7, wall 9 is 381 plf.")
            .code(asce("2.4.1", "Basic combinations")),
        table(
            "/point_loads",
            "Point loads",
            "points",
            vec![
                InputSpec::new("/kind", "Type", "", Kind::choice(&[("wind", "Wind"), ("seismic", "Seismic"), ("earth", "Earth")]))
                    .help("Sets which combinations the load is in.")
                    .example("Seismic for a drag strut's force.")
                    .code(asce("2.4.1", "Basic combinations")),
                col("/p_lb", "P", "lb", Dim::Force).help("Strength level for wind and seismic, service for earth.").example("1000.").basis("The engineer's own load."),
                col("/x_ft", "x", "ft", Dim::Length).help("From the left end.").example("L/2 at the middle.").basis(DRAWINGS),
            ],
            json!({ "kind": "wind", "p_lb": 1000.0, "x_ft": 0.0 }),
        )
        .help("Concentrated loads, such as a drag strut or a cantilevered bay's reaction.")
        .example("1000 lb of wind at the right end.")
        .basis(ANALOGY),
    ]
}

fn sheathing() -> Vec<InputSpec> {
    let g = "sheathing";
    let nails = &[("s6", "6 in"), ("s4", "4 in"), ("s2_5", "2-1/2 in"), ("s2", "2 in")];
    let t = || sdpws("Table 4.2A", "Nominal unit shear capacities for wood-frame diaphragms");
    vec![
        choice("/panel_grade", "Panel grade", g, &[("structural_i", "Structural I"), ("rated_sheathing", "Rated Sheathing")])
            .help("The grade stamp on the panel.")
            .example("Rated Sheathing for ordinary OSB.")
            .code(t()),
        choice("/panel_material", "Panel", g, &[("osb", "OSB"), ("plywood", "Plywood")])
            .help("Strength is the same; stiffness Ga is not.")
            .example("OSB for most floors and roofs.")
            .code(t()),
        choice("/thickness", "Thickness", g, &[("t3_8", "3/8 in"), ("t7_16", "7/16 in"), ("t15_32", "15/32 in"), ("t19_32", "19/32 in")])
            .help("Nominal panel thickness.")
            .example("7/16 in on roofs, 19/32 in or more on floors.")
            .code(t()),
        choice("/nail", "Nail", g, &[("n6d", "6d common"), ("n8d", "8d common"), ("n10d", "10d common")])
            .help("Common nails. A box nail or a sinker of the same pennyweight is thinner.")
            .example("8d common is 0.131 × 2-1/2 in.")
            .code(t()),
        toggle("/blocked", "Blocked", g)
            .help("Every panel edge is nailed to framing or blocking.")
            .example("No for a roof with panel clips and no blocks.")
            .code(sdpws("Table 4.2.2", "Maximum diaphragm aspect ratios"))
            .code(t()),
        choice(
            "/panel_case",
            "Panel layout",
            g,
            &[("case1", "Case 1"), ("case2", "Case 2"), ("case3", "Case 3"), ("case4", "Case 4"), ("case5", "Case 5"), ("case6", "Case 6")],
        )
        .help("How the panel joints run against the load. Unblocked capacity depends on it.")
        .example("Case 1: load across the framing, with the panel joints staggered.")
        .code(t()),
        choice("/framing_face", "Framing width", g, &[("two_inch", "2 in nominal"), ("three_inch", "3 in nominal")])
            .help("Width of the framing the panel edges are nailed to.")
            .example("3 in nominal with nails at 2-1/2 in or closer.")
            .code(t()),
        choice("/zone_mode", "Nailing zones", g, &[("uniform", "One schedule"), ("two_zone", "Two zones: A near the wall lines, B in the field")])
            .help("Two zones: dense nailing (Zone A) next to the wall lines, and lighter nailing (Zone B) in the middle of each bay. Choosing it fills Zone B and the Zone A length the loads need.")
            .example("Two zones on a long roof, to save nails.")
            .code(t()),
        choice("/boundary_spacing", "Boundary nailing (Zone A with two zones)", g, nails)
            .help("Boundary and continuous panel edge nail spacing. With two zones this is Zone A.")
            .example("6 in for light loads.")
            .code(t())
            .note("2-1/2 in and 2 in need 3 in framing, which is set for you."),
        choice("/zone_b_spacing", "Zone B nailing (field)", g, nails)
            .help("The lighter schedule away from the wall lines. It sets how long Zone A must be.")
            .example("6 in with 4 in in Zone A.")
            .code(t())
            .when(two_zones()),
        num("/zone_a_length_ft", "Zone A length from each wall line", g, "ft", Dim::Length)
            .symbol("LA")
            .help("Checked against the shear diagram: Zone A must reach every point where the shear is more than Zone B can carry.")
            .example("L/4.")
            .code(t())
            .when(two_zones()),
        toggle("/high_load", "High-load (two or three lines of nails)", g)
            .help("Several lines of nails at each panel edge, with special inspection. Type vn and Ga from Table 4.2B under Sheathing capacity factors.")
            .example("No for a house.")
            .code(sdpws("Table 4.2B", "High-load blocked diaphragms")),
    ]
}

fn framing() -> Vec<InputSpec> {
    let g = "framing";
    let chord = &[("N2x4", "2x4"), ("N2x6", "2x6"), ("N2x8", "2x8"), ("N2x10", "2x10"), ("N2x12", "2x12"), ("N4x4", "4x4")];
    let t4a = || nds("Table 4A", "Reference design values");
    vec![
        choice("/framing_species", "Species", g, &species_choices())
            .help("Of the framing under the panels, and of the chord.")
            .example("Douglas Fir-Larch in most of the West.")
            .code(t4a()),
        choice("/framing_grade", "Grade", g, &grade_choices()).help("Of the chord and collector.").example("No.2.").code(t4a()),
        choice("/chord_nominal", "Chord and collector", g, chord)
            .help("One member takes the whole force.")
            .example("2x6 for one ply of a double top plate, so the other can be spliced.")
            .code(nds("3.8", "Tension members")),
        num("/omega0", "Collector overstrength", g, "", Dim::Ratio)
            .symbol("Ω0")
            .help("On the seismic part of the collector force.")
            .example("1.0 where the light-frame exception applies, otherwise 2.5 or 3.")
            .code(asce("12.10.2.1", "Collector elements requiring load combinations with overstrength")),
        toggle("/irregular", "Irregular, SDC D to F", g)
            .help("Adds 25% to the seismic force in collectors and their connections. A re-entrant corner (an L, T or U plan) is one of the irregularities.")
            .example("Yes for an L-shaped house in SDC D.")
            .code(asce("12.3.3.4", "Increase in forces caused by irregularities"))
            .note("Not added where Ω0 is more than 1."),
        num("/chord_hole_area_in2", "Bolt hole area in chord", g, "in²", Dim::Area)
            .symbol("Ahole")
            .help("Taken off the chord's area.")
            .example("1.5*0.6875 for a 5/8 in. bolt in a 2x.")
            .code(nds("3.8", "Tension members")),
        opt("/chord_e_psi", "Chord E", g, "psi", Dim::Pressure)
            .symbol("E")
            .help("For the bending part of the deflection.")
            .example("1600000 for DF-L No.2.")
            .code(t4a()),
        table(
            "/chord_splices",
            "Chord splices",
            g,
            vec![
                col("/x_ft", "x", "ft", Dim::Length)
                    .help("From the splice to the nearest support of the bay. For an overhang, to its free edge.")
                    .example("8.")
                    .code(sdpws("Eq. 4.2-1", "Deflection of a simple-span blocked diaphragm")),
                col("/delta_c_in", "Slip Δc", "in", Dim::Length)
                    .help("How far the splice slips under the load.")
                    .example("0.03 for a nailed top plate splice.")
                    .code(sdpws("Eq. 4.2-1", "Deflection of a simple-span blocked diaphragm")),
            ],
            json!({ "x_ft": 0.0, "delta_c_in": 0.03 }),
        )
        .help("Slip at each chord splice adds to the deflection. None: no slip.")
        .example("One row for each splice of the tension chord.")
        .code(sdpws("Eq. 4.2-1", "Deflection of a simple-span blocked diaphragm")),
    ]
}

fn joints() -> Vec<InputSpec> {
    let g = "joints";
    let lap = || When::is("/splice", &[json!("lap")]);
    let strap = || When::is("/splice", &[json!("strap")]);
    let yields = || nds("Table 12.3.1A", "Yield limit equations");
    vec![
        choice("/splice", "Plates cross a joint by", g, &[("lap", "Nailed lap of the double top plate"), ("strap", "Steel strap")])
            .help("Takes the larger of the chord force and the drag force.")
            .example("Strap where a beam cuts the plates or the plate height steps.")
            .code(sdpws("4.2", "Wood-frame diaphragms")),
        choice("/splice_nail", "Plate nail", g, &[("16d common", "16d common, 0.162 × 3-1/2 in"), ("16d box", "16d box, 0.135 × 3-1/2 in"), ("10d common", "10d common, 0.148 × 3 in")])
            .when(lap())
            .help("Nails through one plate into the other.")
            .example("16d box is what many general notes call 16d.")
            .code(yields()),
        opt("/splice_nails", "Nails each side of the joint", g, "", Dim::Ratio)
            .when(lap())
            .help("Blank: as many as the force needs.")
            .example("12.")
            .code(yields()),
        num("/splice_lap_ft", "Lap past the joint", g, "ft", Dim::Length)
            .when(lap())
            .help("Sets how close the nails are, in two rows.")
            .example("4.")
            .basis(DRAWINGS),
        choice(
            "/splice_strap",
            "Strap",
            g,
            &[("", "Lightest that works"), ("CS22", "CS22"), ("CS20", "CS20"), ("CS18", "CS18"), ("CS16", "CS16"), ("CS14", "CS14"), ("MSTC28", "MSTC28"), ("CMSTC16", "CMSTC16"), ("MSTC40", "MSTC40"), ("CMST14", "CMST14"), ("CMST12", "CMST12")],
        )
        .when(strap())
        .help("Every nail its catalog lists.")
        .example("MSTC40 for a 4 kip drag.")
        .basis(MAKER),
        choice("/drag_clip", "Clip, drag to top plate", g, &[("a34_f1", "A34, load F1"), ("a34_f2", "A34, load F2"), ("a35_f1", "A35, load F1"), ("a35_f2", "A35, load F2")])
            .help("Clips hold a drag truss, beam or strut to the plate of the wall it drags into. F1 and F2 are the catalog's two directions in the plane of the plate.")
            .example("A34, F2, the lower, until the detail shows the direction.")
            .basis(MAKER),
        opt("/drag_clips", "Clips on the most loaded drag", g, "", Dim::Ratio)
            .help("Blank: as many as the force needs.")
            .example("8.")
            .basis(MAKER),
        num("/drag_rows", "Rows of sheathing nails into the drag", g, "", Dim::Ratio)
            .help("Sheathing that runs over the drag has one row, loaded from both sides. Where panels meet on it, each has its own.")
            .example("2 where panels meet over a doubled truss.")
            .code(yields()),
    ]
}

fn open_front() -> Vec<InputSpec> {
    let g = "openfront";
    vec![
        opt("/wall_deflection_in", "Average wall-line drift", g, "in", Dim::Length)
            .symbol("ADVE")
            .help("Average story drift of the wall lines under the same seismic load. Compared with the diaphragm's deflection to tell flexible from rigid.")
            .example("0.15, from the shear wall sheets.")
            .code(asce("12.3.1.3", "Calculated flexible diaphragm condition")),
        toggle("/torsionally_irregular", "Torsionally irregular", g)
            .help("One end of the building drifts more than 1.2 times the average. The open front's limits get tighter.")
            .example("Yes for most three-sided buildings.")
            .code(sdpws("4.2.5.2", "Torsional irregularity")),
        toggle("/multi_story", "More than one story", g).help("With torsional irregularity, L′/W′ drops again.").example("No for a garage.").code(sdpws("4.2.5.2", "Torsional irregularity")),
        opt("/cd", "Deflection amplification", g, "", Dim::Ratio)
            .symbol("Cd")
            .help("Turns the elastic drift into the real one. Blank: open-front drift is not checked.")
            .example("4 for light-frame wood panel shear walls.")
            .code(asce("Table 12.2-1", "Design coefficients")),
        opt("/ie", "Importance factor", g, "", Dim::Ratio)
            .symbol("Ie")
            .help("Of the building, in seismic.")
            .example("1.0 for a house, 1.5 for a fire station.")
            .code(asce("Table 1.5-2", "Importance factors by risk category")),
        opt("/allowable_drift_in", "Allowable story drift", g, "in", Dim::Length)
            .symbol("Da")
            .help("The most the open edge may drift.")
            .example("0.025*9*12 for a 9 ft story.")
            .code(asce("12.12", "Drift and deformation")),
        own("cantilever_ft", "Lmax", "Longest cantilever L′", g, "ft", Dim::Length)
            .help("How far the diaphragm may reach past its last wall line in seismic.")
            .example("35.")
            .code(sdpws("4.2.6.1", "Diaphragm aspect ratio limits")),
        own("cantilever_aspect", "LWopen", "L′/W′ limit", g, "", Dim::Ratio)
            .help("Reach over depth of the open front.")
            .example("1.5, or 1.0 when torsionally irregular.")
            .code(sdpws("4.2.6.1", "Diaphragm aspect ratio limits"))
            .note("0.67 for a torsionally irregular building of more than one story was typed from memory. Compare it with your printed SDPWS 4.2.5.2."),
    ]
}

fn load_factors() -> Vec<InputSpec> {
    let g = "loadfactors";
    vec![
        own("f_w", "fW", "Factor on wind", g, "", Dim::Ratio)
            .help("Turns strength-level wind into ASD.")
            .example("1.0 where the pressures typed are already ASD.")
            .code(asce("2.4.1", "Basic combinations"))
            .note("Walls below still get the strength-level load."),
        own("f_e", "fE", "Factor on seismic", g, "", Dim::Ratio)
            .help("Turns strength-level seismic into ASD.")
            .example("0.7*1.3 where redundancy ρ is 1.3.")
            .code(asce("2.4.5", "Basic combinations with seismic load effects")),
        own("f_h", "fH", "Factor on earth, adding", g, "", Dim::Ratio)
            .help("Where the soil pushes the same way as wind or seismic, or acts alone.")
            .example("1.0.")
            .code(asce("2.4.1", "Basic combinations")),
        own("f_h_resist", "fHr", "Factor on earth, resisting", g, "", Dim::Ratio)
            .help("Where the soil pushes against wind or seismic.")
            .example("0 where the soil may be dug away.")
            .code(asce("2.4.1", "Basic combinations")),
        own("irregular", "Kirr", "Irregular building, on collectors", g, "", Dim::Ratio)
            .when(When::is("/irregular", &[json!(true)]))
            .help("On the seismic part of the drag force.")
            .example("1.25.")
            .code(asce("12.3.3.4", "Increase in forces caused by irregularities")),
        own("cd_short", "CD", "CD, wind and seismic", g, "", Dim::Ratio)
            .help("Load duration on the chord and collector, and the base of the earth allowable.")
            .example("1.6 for ten minutes.")
            .code(nds("Table 2.3.2", "Frequently used load duration factors")),
        own("cd_perm", "CDH", "CD, earth alone", g, "", Dim::Ratio)
            .help("Soil stays, so its load is permanent.")
            .example("0.9.")
            .code(nds("Table 2.3.2", "Frequently used load duration factors")),
    ]
}

fn capacity() -> Vec<InputSpec> {
    let g = "capacity";
    const SCHEDULE: &str = "It goes with the panel, nails and framing on the sheet when you type it. Another schedule takes the table's value.";
    let t = || sdpws("Table 4.2A", "Nominal unit shear capacities for wood-frame diaphragms");
    let asd = || sdpws("4.1.4", "Shear capacity");
    vec![
        own("vn", "vn", "Nominal unit shear vn", g, "plf", Dim::LineLoad)
            .help("Before the species and ASD factors.")
            .example("810 for 15/32 in., 10d at 6 in. on 2x framing.")
            .code(t())
            .note(SCHEDULE)
            .note("With vn and Ga typed, a schedule the table does not list can be used: a tested or proprietary diaphragm."),
        own("vn_b", "vnB", "Nominal unit shear vn, Zone B", g, "plf", Dim::LineLoad)
            .when(two_zones())
            .help("The same for the field nailing.")
            .example("810.")
            .code(t())
            .note(SCHEDULE),
        own("ga", "Ga", "Shear stiffness Ga", g, "kips/in", Dim::LineLoad)
            .help("Panel shear and nail slip together, for the deflection.")
            .example("25 for OSB, 15 for plywood, 15/32 in. with 10d at 6 in.")
            .code(t())
            .note(SCHEDULE),
        opt("/g_override", "Specific gravity G", g, "", Dim::Ratio)
            .symbol("G")
            .help("Of the framing the nails are in.")
            .example("0.42 for SPF, 0.50 for DF-L and LVL.")
            .code(nds("Table 12.3.3", "Specific gravity and dowel bearing")),
        own("species", "SG", "Species factor on vn", g, "", Dim::Ratio)
            .help("1 − (0.5 − G) for framing lighter than 0.50.")
            .example("0.92 for SPF.")
            .code(t()),
        own("omega_w", "OmW", "ASD factor, wind", g, "", Dim::Ratio).help("vn is divided by it.").example("2.0.").code(asd()),
        own("omega_e", "OmE", "ASD factor, seismic", g, "", Dim::Ratio).help("vn is divided by it.").example("2.8.").code(asd()),
        choice("/earth_basis", "Earth allowable basis", g, &[("wind", "Wind basis: vn/2.0 × 0.9/1.6"), ("seismic", "Seismic basis: vn/2.8 × 0.9/1.6 (conservative)")])
            .help("SDPWS gives the ASD factor for wind and seismic only; soil is your call. 0.9/1.6 moves the 10-minute table value to permanent duration.")
            .example("Wind basis, the office's usual.")
            .code(asd()),
        own("omega_h", "OmH", "ASD factor, earth", g, "", Dim::Ratio)
            .help("Used in place of the basis above.")
            .example("2.4, between the two.")
            .code(asd()),
    ]
}

fn chord_factors() -> Vec<InputSpec> {
    let g = "chordfactors";
    const CHORD: &str = "It goes with the chord on the sheet when you type it. Another size, species or grade takes the calculator's value.";
    let t4a = || nds("Table 4A", "Reference design values");
    vec![
        own("ft", "Ft", "Tension Ft", g, "psi", Dim::Pressure).help("Reference value, before the factors below.").example("575 for DF-L No.2.").code(t4a()).note(CHORD),
        own("cf", "CF", "Size factor CF", g, "", Dim::Ratio).help("On Ft.").example("1.3 for a 2x6.").code(t4a()).note(CHORD),
        own("cm", "CM", "Wet service CM", g, "", Dim::Ratio).help("On Ft, where the lumber stays over 19% moisture.").example("1.0 on Ft in Table 4A, wet or dry.").code(nds("2.3.3", "Wet service factor")).note(CHORD),
        own("ct", "Ct", "Temperature Ct", g, "", Dim::Ratio).help("On Ft, where the wood stays hot.").example("0.9 over 100 °F.").code(nds("Table 2.3.3", "Temperature factor")),
        own("aspect", "LWmax", "Aspect ratio limit L/W", g, "", Dim::Ratio)
            .help("The longest bay over the depth.")
            .example("4 blocked, 3 unblocked.")
            .code(sdpws("Table 4.2.2", "Maximum diaphragm aspect ratios")),
        own_form::why(g),
    ]
}

/// The checks a value of the engineer's moves.
fn moves(field: &str) -> &'static [&'static str] {
    match field {
        "irregular" => &["Collector", "Splice", "Drag connection"],
        "vn" | "omega_w" | "omega_e" | "omega_h" | "species" => &["Sheathing", "Zone A", "Openings"],
        "vn_b" => &["Zone A"],
        "ga" => &["Open front"],
        "ft" | "cm" | "ct" | "cf" => &["Chord", "Collector", "Openings"],
        "aspect" => &["Aspect"],
        "cantilever_ft" | "cantilever_aspect" => &["Open front"],
        "torsion" | "f_w" | "f_e" | "f_h" | "f_h_resist" => &["Sheathing", "Zone A", "Chord", "Collector", "Splice", "Drag connection", "Open front", "Openings"],
        "cd_short" | "cd_perm" => &["Sheathing", "Zone A", "Chord", "Collector", "Splice", "Drag connection", "Openings"],
        _ => GOV,
    }
}

pub fn schema() -> Schema {
    let groups = vec![
        Group::new("geometry", "Geometry").view("plan").note(
            "Plan of one load direction: the load acts across the depth W and travels along the length L to the wall lines. Swap L and W (and the wall lines) for the other direction.",
        ),
        Group::new("lines", "Wall lines").view("plan").note(
            "Three or more lines are fine. Shear walls name their line by its label, so a line can have several walls (or none: the full reaction then drags along the line into the chords).",
        ),
        Group::new("sheathing", "Sheathing and nailing").view("nailing"),
        Group::new("framing", "Chords, collectors and framing").view("chords"),
        Group::new("joints", "Plate splices and drag connections").view("joints"),
        Group::new("capacity", "Sheathing capacity factors").folded().note("A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back."),
        Group::new("chordfactors", "Chord factors and limits").folded().note("Ft′ = Ft CD CM Ct CF."),
        Group::new("fbd", "Free body diagram and load sharing").view("fbd").note(
            "The governing combination: loads below, wall-line reactions above, then the shear V and moment M along the length (v = V/W, chord force T = M/W).",
        ),
        Group::new("wind", "Wind").view("wind").note("Strength-level wind on the walls this diaphragm props: w = p × h. The sheet applies the ASD factor."),
        Group::new("seismic", "Seismic").view("seismic").note(
            "Strength-level diaphragm force: w = Cp × (dead psf × W + wall plf). Cp is Fpx/wpx from the seismic sheet (between 0.2 and 0.4 SDS·Ie). The shear walls take the story force instead, from Fx/w on the same weight. The sheet applies 0.7E.",
        ),
        Group::new("earth", "Earth").view("earth").note(
            "Soil against a wall that spans from its base up to this diaphragm (a basement wall). The diaphragm takes the wall's top reaction. Leave γ at 0 and use the extra plf to enter a known top reaction (a retaining wall run).",
        ),
        Group::new("points", "Point loads").view("points").note("Concentrated loads such as a drag strut or a cantilevered bay's reaction."),
        Group::new("loadfactors", "Load and duration factors").folded().note("The ASD combinations use these. A blank box shows the value in use."),
        Group::new("openfront", "Open front and drift (seismic)").view("openfront").note(
            "Used when a wall line sits in from an end (an overhang carries seismic load) and to tell flexible from rigid.",
        ),
    ];
    let mut inputs = Vec::new();
    for card in [geometry(), wall_lines(), sharing(), loads(), sheathing(), framing(), joints(), open_front(), load_factors(), capacity(), chord_factors()] {
        inputs.extend(card);
    }
    for i in &mut inputs {
        if i.drives.is_empty() {
            continue;
        }
        let labels = match i.path.as_str() {
            "/earth_basis" => &["Sheathing", "Zone A", "Openings"][..],
            "/g_override" => &["Sheathing", "Zone A", "Splice", "Drag connection", "Openings"][..],
            "/block_openings" | "/opening_strap" => &["Openings"][..],
            "/chord_e_psi" | "/chord_splices" => &["Open front"][..],
            p => p.strip_prefix("/own/").map_or_else(|| pod_ratios(&i.group), moves),
        };
        i.drives = labels.iter().map(|s| s.to_string()).collect();
    }
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    Schema {
        one_picture: None,
        loads: Vec::new(),
        named_cells: (0..12).map(|k| NamedCell::new(&format!("x{}", k + 1), &format!("/wall_lines/{k}/x_ft"), &format!("Position of wall line {}", k + 1), "ft")).collect(),
        groups,
        inputs,
        sketch: true,
        layout: Some(Layout {
            columns: vec![
                ids(&["geometry", "lines", "sheathing", "framing", "joints", "capacity", "chordfactors"]),
                ids(&["fbd", "wind", "seismic", "earth", "points", "loadfactors", "openfront"]),
            ],
            sketch: SketchPlace::Top,
        }),
    }
}
