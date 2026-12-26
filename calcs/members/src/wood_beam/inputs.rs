//! Every input of the wood beam, one card for each category, the ones
//! changed most at the top (aj, 2026-12-23; ADR 0138). A value the check
//! works with and does not take from the drawing is a blank box here that
//! shows what the calculator uses; typing in it replaces that value.

use serde_json::json;
use ses_calc::loads::{LoadList, RowRule};
use ses_calc::schema::{Choice, ClauseRef, Group, InputSpec, Kind, NamedCell, Schema, When};
use ses_calc::units::Dim;
use ses_wood::beam::{Support, TIMBERS, products};

use super::describe::GOVERNING;
use crate::own_inputs::{self, SECTION, STOCK, nds};

fn ibc(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("ibc-2024", loc, title)
}

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn choice(path: &str, label: &str, group: &str, options: &[(&str, &str)]) -> InputSpec {
    InputSpec::new(path, label, group, Kind::choice(options)).drives(GOVERNING)
}

fn toggle(path: &str, label: &str, group: &str) -> InputSpec {
    InputSpec::new(path, label, group, Kind::Toggle).drives(GOVERNING)
}

/// A value of the engineer's that replaces the calculator's
/// (`ses_wood::beam::own::OwnValues`).
fn own(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    own_inputs::own(field, symbol, label, group, unit, dim).drives(GOVERNING)
}

/// The bearing support table: one row per support (ADR 0127).
fn support_table() -> InputSpec {
    let on = |kinds: &[&str]| When::is("/on", &kinds.iter().map(|k| json!(k)).collect::<Vec<_>>());
    let pick = |v: &str, label: &str, about: &str| Choice { value: json!(v), label: label.into(), about: about.into() };
    let columns = vec![
        InputSpec::new("/label", "Support", "span", Kind::Text { multiline: false })
            .help("A name or grid line. Blank: A, B, C from left to right, as the picture shows.")
            .example("Grid B, or Post P3.")
            .basis("The plan. It is a name only and changes no number."),
        InputSpec::new("/x_ft", "Position", "span", Kind::number(Dim::Length, "ft"))
            .help("Along the beam from the first support, measured as \"Positions to\" says. With two supports measured face to face, the second one's position is the opening.")
            .example("A 6'-0\" door opening: 0 for the first support, 6 for the second. A girder on posts at 10 ft and 22 ft: 0, 10, 22.")
            .code(nds("3.2.1", "Span of bending members")),
        InputSpec::new(
            "/on",
            "Bears on",
            "span",
            Kind::Choice {
                options: vec![
                    pick("jack_studs", "Jack studs", "Studs of a wood wall under the beam, 1.5 in of bearing each."),
                    pick("post", "Post", "Its depth along the beam is the bearing length. The beam's own Fc⊥ governs."),
                    pick("plate", "Wood plate", "A plate or sill; its Fc⊥ is checked too."),
                    pick("hard", "Concrete", "Concrete, masonry or steel: only the beam's own Fc⊥ is checked."),
                    pick("hanger", "Hanger", "A face-mount hanger. The beam ends at the face, so only an end support can be one. The hanger's own rating is the maker's."),
                ],
            },
        )
        .help("The softer of the beam and the studs or plate governs bearing.")
        .example("A header in a 2x6 wall: Jack studs. A ridge on a 6x6: Post.")
        .code(nds("3.10", "Design for bearing"))
        .drives(GOVERNING),
        num("/studs", "Studs", "span", "", Dim::Ratio)
            .help("Jack studs under the beam. 0 = Auto: as many 1.5 in studs as bearing needs.")
            .example("2 for two jack studs, 3 in of bearing.")
            .code(nds("3.10.2", "Bearing perpendicular to grain"))
            .when(on(&["jack_studs"])),
        num("/length_in", "Bearing", "span", "in", Dim::Length)
            .help("Bearing length along the beam: the post's depth, the plate or wall seat, or the hanger seat.")
            .example("3.5 for a 4x post, 5.5 for a 6x post, 3 for most face-mount hangers.")
            .code(nds("3.10.2", "Bearing perpendicular to grain"))
            .when(on(&["post", "plate", "hard", "hanger"])),
        InputSpec::new("/species", "Stud or plate species", "span", Kind::choice(&ses_wood::lumber::species_choices()))
            .help("Fc⊥ of the studs or plate (No.2 and stud grades share it).")
            .example("SPF for ordinary wall studs in Utah.")
            .code(nds("Table 4A", "Reference design values, dimension lumber"))
            .when(on(&["jack_studs", "plate"]))
            .drives(GOVERNING),
    ];
    InputSpec::new("/supports", "Supports", "span", Kind::Table { columns, blank: serde_json::to_value(Support::default()).unwrap_or_default() })
        .help("One row per support. Two are a simple span; each one more adds a span.")
        .example("Three posts at 0, 10 and 22 ft make a two-span beam of 10 ft and 12 ft.")
        .code(nds("3.2.1", "Span of bending members"))
}

/// Positions an expression may name: `opening` (the second support, as a
/// header's opening is) and `x1`, `x2`, ... by row.
fn support_names() -> Vec<NamedCell> {
    let mut out = vec![
        // The name the unbraced length went by before it had a symbol.
        NamedCell::new("unbraced", "/unbraced_ft", "Unbraced length, top edge", "ft"),
        NamedCell::new("opening", "/supports/1/x_ft", "Opening (position of support 2)", "ft"),
    ];
    out.extend((0..12).map(|k| NamedCell::new(&format!("x{}", k + 1), &format!("/supports/{k}/x_ft"), &format!("Position of support {}", k + 1), "ft")));
    out
}

/// Where it bears, and how the span is measured.
fn span() -> Vec<InputSpec> {
    vec![
        support_table(),
        InputSpec::new(
            "/positions_to",
            "Positions to",
            "span",
            Kind::Choice {
                options: vec![
                    Choice { value: json!("near_face"), label: "Near face (clear opening)".into(), about: "From the inside face of the first support to the near face of each other one. With two supports this is the opening.".into() },
                    Choice { value: json!("center"), label: "Centre to centre".into(), about: "From the centre of the first bearing to the centre of each other one, as a framing plan is dimensioned.".into() },
                ],
            },
        )
        .help("What the positions in the table are measured to.")
        .example("A door header from the architect's plan: Near face. A girder dimensioned grid to grid: Centre to centre.")
        .code(nds("3.2.1", "Span of bending members"))
        .drives(GOVERNING),
        num("/overhang_left_ft", "Overhang past the first support", "span", "ft", Dim::Length)
            .help("From the first reaction to the left end of the beam. Zero: the beam stops at the support.")
            .example("2 for a deck beam that runs 2 ft past its first post. L/4 also works.")
            .basis("The drawings."),
        num("/overhang_right_ft", "Overhang past the last support", "span", "ft", Dim::Length)
            .help("From the last reaction to the right end of the beam. Zero: the beam stops at the support.")
            .example("2 for a deck beam that runs 2 ft past its last post.")
            .basis("The drawings."),
    ]
}

/// The section on the sheet, by the kind of member.
fn section() -> Vec<InputSpec> {
    let is = |kinds: &[&str]| When::is("/member", &kinds.iter().map(|k| json!(k)).collect::<Vec<_>>());
    let glulams: Vec<(&str, &str)> = products::glulams().iter().map(|p| (p.key.as_str(), p.label.as_str())).collect();
    let scl: Vec<(&str, &str)> = products::beam_scl().map(|p| (p.key.as_str(), p.label.as_str())).collect();
    let timbers: Vec<(&str, &str)> = TIMBERS.iter().map(|t| (*t, *t)).collect();
    let g = "section";
    vec![
        choice("/member", "Kind of member", g, &[("sawn", "Built-up 2x lumber"), ("timber", "Solid timber"), ("glulam", "Glulam"), ("scl", "LVL, PSL or LSL")])
            .help("What the beam is made of. Changing anything on this card keeps the section, as Use does in the sizing table.")
            .example("(3) 2x10: Built-up 2x lumber. A 6x12: Solid timber.")
            .basis("The engineer's choice. The sizing table compares the kinds."),
        num("/plies", "Plies", g, "", Dim::Ratio)
            .help("Pieces side by side.")
            .example("2 for a header in a 2x4 wall (2 × 1.5 in = 3 in, plus 1/2 in sheathing).")
            .note("Check the ply connection when the load comes in from one side.")
            .basis("The engineer's choice.")
            .when(is(&["sawn", "scl"])),
        choice("/nominal", "Size", g, &[("N2x4", "2x4"), ("N2x6", "2x6"), ("N2x8", "2x8"), ("N2x10", "2x10"), ("N2x12", "2x12")])
            .help("Nominal size of each ply. The check uses the dressed size.")
            .example("2x10 is 1.5 × 9.25 in.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .when(is(&["sawn"])),
        choice("/timber", "Size", g, &timbers)
            .help("Nominal size. The check uses the dressed size, 1/2 in less each way.")
            .example("6x12 is 5.5 × 11.5 in.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .when(is(&["timber"])),
        crate::wood_from(g),
        choice("/species", "Species", g, &ses_wood::lumber::species_choices())
            .help("Picks the row of the NDS Supplement table.")
            .example("Douglas Fir-Larch for most headers in the West.")
            .code(nds("Table 4A", "Reference design values, dimension lumber"))
            .when(is(&["sawn", "timber"])),
        choice("/grading", "Graded", g, &[("visual", "Visually"), ("msr", "By machine (MSR)")])
            .help("Visual grades are in Table 4A and 4B, machine stress rated lumber in Table 4C.")
            .example("Visually, unless the plans call out MSR lumber such as 2400f-2.0E.")
            .code(nds("Table 4C", "Mechanically graded lumber"))
            .when(is(&["sawn"])),
        choice("/grade", "Grade", g, &ses_wood::lumber::grade_choices())
            .help("The grade stamped on the piece.")
            .example("No.2 is what a yard stocks. Dense grades are for Southern Pine and DF-L.")
            .code(nds("Table 4A", "Reference design values, dimension lumber"))
            .code(nds("Table 4D", "Reference design values, timbers"))
            .when(is(&["sawn", "timber"]).and(When::is_not("/grading", &[json!("msr")]))),
        choice("/msr", "MSR grade", g, &ses_wood::lumber::msr_choices())
            .help("The number before f is Fb in psi, the one before E is E in millions of psi.")
            .example("2400f-2.0E: Fb = 2,400 psi, E = 2,000,000 psi.")
            .code(nds("Table 4C", "Mechanically graded lumber"))
            .when(is(&["sawn"]).and(When::is("/grading", &[json!("msr")]))),
        choice("/glulam", "Combination", g, &glulams)
            .help("The number is Fb over 100 in psi. V4 is weaker with its top edge in tension, V8 is the same both ways.")
            .example("24F-V4 for a simple span, 24F-V8 for a beam over several supports.")
            .code(nds("Table 5A", "Reference design values, glulam"))
            .when(is(&["glulam"])),
        num("/width_in", "Width", g, "in", Dim::Length)
            .help("Finished width of the glulam.")
            .example("5.125 or 5.5 in for a 6x wall or post.")
            .code(nds("Table 1C", "Section properties of western species glulam"))
            .when(is(&["glulam"])),
        choice("/scl", "Product", g, &scl)
            .help("The maker's product. Picking one also sets its usual ply width.")
            .example("Microllam 2.0E LVL in 1.75 in plies.")
            .code(nds("8.2", "Reference design values, structural composite lumber"))
            .note("Values come from the maker's evaluation report in the code library, not from the NDS.")
            .when(is(&["scl"])),
        num("/ply_width_in", "Width of a ply", g, "in", Dim::Length)
            .help("Thickness of one piece as made.")
            .example("1.75 for LVL; 3.5, 5.25 or 7 for PSL.")
            .basis("The maker's catalog.")
            .when(is(&["scl"])),
        num("/depth_in", "Depth", g, "in", Dim::Length)
            .help("Finished depth of the member.")
            .example("11.875 for LVL under an 11 7/8 in floor; 16.5 for an eleven lamination glulam.")
            .basis("The maker's catalog, and the room there is.")
            .when(is(&["glulam", "scl"])),
        toggle("/self_weight", "Add beam weight", g)
            .help("Adds the beam's own weight to the dead load.")
            .example("A (3) 2x10 adds about 10 plf.")
            .code(asce("3.1", "Dead loads"))
            .note("Turn it off when the dead load you entered already has it."),
        own("density_pcf", "density", "Density", g, "pcf", Dim::UnitWeight)
            .help("Weight of the member per cubic foot, for its own weight.")
            .example("50 for wet pressure treated lumber.")
            .code(asce("3.1", "Dead loads"))
            .note(STOCK),
        own("b_in", "b", "Actual width", g, "in", Dim::Length)
            .help("The width in the check, all plies together. Blank: the dressed or listed width.")
            .example("5 for an old rough 5 in timber, measured on site.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .note("CF still reads the size picked above. Enter CF too when it should change.")
            .note(SECTION),
        own("d_in", "d", "Actual depth", g, "in", Dim::Length)
            .help("The depth in the check. Blank: the dressed or listed depth.")
            .example("9.0 for a 2x10 planed down 1/4 in.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .note("This is the full depth along the beam. A notch at a support has its own shear rule (NDS 3.4.3.2), which this sheet does not check.")
            .note(SECTION),
    ]
}

/// What holds the edges, and CL.
fn bracing() -> Vec<InputSpec> {
    let g = "bracing";
    let picks = &[("Braced", "0"), ("L", "L"), ("L/2", "L/2"), ("L/3", "L/3"), ("L/4", "L/4")];
    vec![
        num("/unbraced_ft", "Unbraced length, top edge", g, "ft", Dim::Length)
            .symbol("lu")
            .help("Distance between points that hold the top edge sideways. The top edge is in compression between supports.")
            .example("0 with joists or sheathing along the top. L when only the ends are held. L/2 with one brace at midspan.")
            .note("The name L is the design span this sheet works out. With several spans it is the longest, and L1, L2 are each span.")
            .code(nds("3.3.3", "Beam stability factor"))
            .code(nds("Table 3.3.3", "Effective length for bending members"))
            .picks(picks),
        InputSpec::new("/bottom_unbraced_ft", "Unbraced length, bottom edge", g, Kind::optional(Dim::Length, "ft"))
            .symbol("lub")
            .help("The bottom edge is in compression over a support the beam runs across, and along an overhang. Blank: the longest span or overhang. On a simple span it is used only where wind lifts the beam.")
            .example("L/2 with a kicker to the bottom edge at midspan. 0 with a ceiling fastened to it.")
            .code(nds("3.3.3", "Beam stability factor"))
            .picks(picks)
            .drives(GOVERNING),
        own("le_ft", "le", "Effective length, top edge", g, "ft", Dim::Length)
            .help("Replaces ℓu × the coefficient of NDS Table 3.3.3. The calculator uses the row for any loading, which is the safe one.")
            .example("1.11*lu for a point load at midspan that is itself braced. lu is the unbraced length above.")
            .code(nds("Table 3.3.3", "Effective length for bending members"))
            .note(SECTION),
        own("le_bottom_ft", "leb", "Effective length, bottom edge", g, "ft", Dim::Length)
            .help("The same for the bottom edge, over supports and along overhangs.")
            .example("1.44*lub + 3*d for a cantilever with a point load at its free end.")
            .code(nds("Table 3.3.3", "Effective length for bending members"))
            .note(SECTION),
        own("cl", "CL", "Beam stability factor, top edge", g, "", Dim::Ratio)
            .help("Replaces the CL worked out for each combination. 1.0 says the beam cannot roll.")
            .example("1.0 where NDS 4.4.1 (depth to breadth rules) holds the beam.")
            .code(nds("3.3.3", "Beam stability factor"))
            .code(nds("4.4.1", "Stability of bending members"))
            .picks(&[("1.0", "1")])
            .note(SECTION),
        own("cl_bottom", "CLb", "Beam stability factor, bottom edge", g, "", Dim::Ratio)
            .help("The same for the bottom edge.")
            .example("1.0 where blocking and a ceiling hold the bottom edge.")
            .code(nds("3.3.3", "Beam stability factor"))
            .picks(&[("1.0", "1")])
            .note(SECTION),
    ]
}

fn deflection() -> Vec<InputSpec> {
    let g = "deflection";
    vec![
        num("/live_limit", "Transient limit L/", g, "", Dim::Ratio)
            .help("The most the live, snow or roof live load may move the beam, as a part of the span.")
            .example("360 for a floor beam. 600 over a door or a brittle finish.")
            .code(ibc("Table 1604.3", "Deflection limits"))
            .picks(&[("L/240", "240"), ("L/360", "360"), ("L/480", "480"), ("L/600", "600")]),
        num("/total_limit", "Total limit L/", g, "", Dim::Ratio)
            .help("The same with dead load added.")
            .example("240 for a floor beam. 180 for a roof with no ceiling.")
            .code(ibc("Table 1604.3", "Deflection limits"))
            .picks(&[("L/180", "180"), ("L/240", "240"), ("L/360", "360")]),
        choice(
            "/total_basis",
            "Total deflection uses",
            g,
            &[
                ("dead_plus_live", "D + transient"),
                ("half_dead", "0.5D + transient (IBC 1604.3 note d, dry)"),
                ("creep", "Kcr·D + transient (NDS 3.5.2 creep)"),
            ],
        )
        .help("How much of the dead load deflection counts toward the total limit.")
        .example("Kcr·D for a long girder with a tile floor, where sag over the years matters.")
        .code(nds("3.5.2", "Long-term loading"))
        .code(ibc("Table 1604.3", "Deflection limits")),
        own("kcr", "Kcr", "Creep factor", g, "", Dim::Ratio)
            .help("How much long-term load sags over time, against its first deflection. Used when the total takes Kcr·D.")
            .example("2.0 for green lumber that dries in place.")
            .code(nds("3.5.2", "Long-term loading"))
            .picks(&[("1.5", "1.5"), ("2.0", "2")]),
        num("/overhang_limit", "Overhang limit length", g, "", Dim::Ratio)
            .help("An overhang's limit is taken over this many times its length.")
            .example("2: a 3 ft overhang at L/360 may move 6 × 12 / 360 = 0.20 in.")
            .code(ibc("Table 1604.3", "Deflection limits, cantilevers"))
            .picks(&[("1", "1"), ("2", "2")]),
    ]
}

/// The conditions the factors follow.
fn service() -> Vec<InputSpec> {
    let g = "service";
    vec![
        toggle("/wet", "Wet service", g)
            .help("Over 19% moisture in service (16% for glulam). Sets every CM, and Kcr.")
            .example("Yes for an uncovered deck beam, or a beam on concrete with no barrier.")
            .code(nds("Table 4A", "Wet service factor"))
            .code(nds("Table 5A", "Glulam wet service factor")),
        own_inputs::temperature(g).drives(GOVERNING),
        toggle("/incised", "Incised (treated sawn)", g)
            .help("Small cuts that let the preservative in. Sets Ci on sawn lumber and timbers.")
            .example("Yes for most treated Douglas Fir and Hem-Fir. No for Southern Pine, which takes treatment without cuts.")
            .code(nds("4.3.8", "Incising factor")),
        toggle("/repetitive", "Plies share load (Cr)", g)
            .help("Three or more plies in contact and fastened together. Sets Cr.")
            .example("Yes for a (3) 2x12 nailed so that all three plies carry the load.")
            .note("Off by default: many engineers do not take Cr for a built-up beam.")
            .code(nds("4.3.9", "Repetitive member factor"))
            .code(nds("8.3.7", "Repetitive member factor for SCL")),
    ]
}

/// Every adjustment factor that is not on another card.
fn factors() -> Vec<InputSpec> {
    let g = "factors";
    let f = |field: &str, symbol: &str, label: &str| own(field, symbol, label, g, "", Dim::Ratio);
    let sawn = When::is("/member", &[json!("sawn"), json!("timber")]);
    let made = When::is("/member", &[json!("glulam"), json!("scl")]);
    let wet = "Blank: 1.0 dry, or the wet value of the material's table when Wet service is on.";
    let cm = |field, symbol, label, example: &str| {
        f(field, symbol, label)
            .help(wet)
            .example(example)
            .code(nds("Table 4A", "Wet service factor"))
            .code(nds("Table 5A", "Glulam wet service factor"))
            .note("LVL, PSL and LSL makers give no wet values. To check one wet, enter all four CM factors from the maker.")
            .note(STOCK)
    };
    let [ct, ct_e] = own_inputs::ct(g, "Fb, Fv and Fc⊥", "E and Emin").map(|c| c.drives(GOVERNING));
    vec![
        cm("cm_fb", "CMb", "Wet service CM, Fb", "0.85 for wet dimension lumber with Fb·CF over 1,150 psi."),
        cm("cm_fv", "CMv", "Wet service CM, Fv", "0.97 for wet dimension lumber."),
        cm("cm_fc_perp", "CMc", "Wet service CM, Fc⊥", "0.67 for wet dimension lumber."),
        cm("cm_e", "CMe", "Wet service CM, E and Emin", "0.9 for wet dimension lumber."),
        ct,
        ct_e,
        f("cf", "CF", "Size factor CF")
            .help("On Fb of sawn lumber and timbers.")
            .example("1.1 for a 2x10 and 1.0 for a 2x12 of DF-L No.2.")
            .code(nds("4.3.6", "Size factor"))
            .code(nds("Table 4A", "Size factor for dimension lumber"))
            .note(SECTION)
            .when(sawn.clone()),
        f("cv", "CV", "Volume or depth factor CV")
            .help("On Fb of glulam (volume) and of LVL, PSL and LSL (depth). The lesser of CV and CL is used.")
            .example("(21/L)^(1/10) · (12/d)^(1/10) · (5.125/b)^(1/10), at most 1.0, for western glulam.")
            .code(nds("5.3.6", "Volume factor"))
            .note(SECTION)
            .when(made),
        f("ci", "Ci", "Incising Ci, Fb and Fv")
            .help("Blank: 0.80 when Incised is on, 1.0 when it is off.")
            .example("0.80 for the standard incising pattern.")
            .code(nds("4.3.8", "Incising factor"))
            .note(STOCK)
            .when(sawn.clone()),
        f("ci_e", "CiE", "Incising Ci, E and Emin")
            .help("Blank: 0.95 when Incised is on, 1.0 when it is off.")
            .example("0.95 for the standard incising pattern.")
            .code(nds("4.3.8", "Incising factor"))
            .note(STOCK)
            .when(sawn),
        f("cr", "Cr", "Repetitive member Cr")
            .help("On Fb. Blank: from Plies share load.")
            .example("1.15 for three or more sawn plies; 1.04 for three plies of LVL.")
            .code(nds("4.3.9", "Repetitive member factor"))
            .code(nds("8.3.7", "Repetitive member factor for SCL"))
            .note(STOCK),
        f("cb", "Cb", "Bearing area Cb")
            .help("On the beam's Fc⊥, at every support. Blank: 1.0, right at a member end and safe elsewhere.")
            .example("(ℓb + 0.375)/ℓb for a bearing under 6 in long and 3 in or more from the end: 1.11 on a 3.5 in post.")
            .note("It is used at the end supports too. Check that every support qualifies before raising it.")
            .code(nds("3.10.4", "Bearing area factor")),
        f("other_fb", "Cob", "Any other factor on Fb")
            .help("Multiplies Fb. For a factor this sheet has no box for.")
            .example("The flat use factor Cfu when the plies lie flat, or a reduction for old timber found on site.")
            .code(nds("4.3.7", "Flat use factor")),
        f("other_fv", "Cov", "Any other factor on Fv")
            .help("Multiplies Fv. For a factor this sheet has no box for.")
            .example("Cvr = 0.72 for a glulam with notches or an impact load.")
            .code(nds("5.3.10", "Shear reduction factor")),
        own_inputs::why(g),
    ]
}

/// The reference design values.
fn values() -> Vec<InputSpec> {
    let g = "values";
    let v = |field: &str, symbol: &str, label: &str| {
        own(field, symbol, label, g, "psi", Dim::Pressure).code(nds("Table 4A", "Reference design values, dimension lumber")).note(STOCK)
    };
    vec![
        v("fb", "Fb", "Bending Fb").help("Reference value before any factor. Blank: from the supplement table or the maker's report.").example("900 for DF-L No.2 dimension lumber."),
        v("fb_neg", "Fbn", "Bending Fb, top edge in tension")
            .help("Over a support or along an overhang. Blank: the same as Fb, or the weaker top edge of an unbalanced glulam.")
            .example("1,850 for a 24F-V4 glulam.")
            .code(nds("Table 5A", "Reference design values, glulam")),
        v("fv", "Fv", "Shear Fv").help("Reference value before any factor.").example("180 for DF-L; 285 for most LVL."),
        v("fc_perp", "Fcp", "Bearing Fc⊥").help("Compression across the grain of the beam, before any factor.").example("625 for DF-L; 405 for Hem-Fir."),
        own("fc_perp_support", "Fcps", "Bearing Fc⊥, studs or plates", g, "psi", Dim::Pressure)
            .help("Of the studs or plates under the beam. Blank: from the species picked at each support. It replaces the value at all of them.")
            .example("425 for SPF studs.")
            .code(nds("Table 4A", "Reference design values, dimension lumber")),
        v("e", "E", "Modulus of elasticity E").help("For deflection.").example("1,600,000 for DF-L No.2. You may type 1.6e6."),
        v("e_min", "Emin", "Modulus for stability Emin").help("For CL.").example("580,000 for DF-L No.2."),
        v("g_shear", "G", "Shear modulus G")
            .help("Set it to add shear deflection. Blank: none for sawn lumber and glulam, whose E already allows for it, and the maker's G for LVL, PSL and LSL.")
            .example("E/16 for LVL with a true E of 2,000,000 psi: 125,000.")
            .code(nds("3.5.1", "Deflection calculations")),
    ]
}

/// Choices in the analysis itself.
fn method() -> Vec<InputSpec> {
    let g = "method";
    vec![
        choice(
            "/span_rule",
            "Span measured",
            g,
            &[
                ("center_of_bearing", "Centre to centre of the bearing provided"),
                ("half_required", "Opening + half the bearing required at the two ends (NDS 3.2.1, shorter)"),
            ],
        )
        .help("Where the reactions act, which sets the design span L.")
        .example("A 6 ft opening on two jack studs each side: 6.25 ft centre to centre.")
        .code(nds("3.2.1", "Span of bending members"))
        .when(When::is("/positions_to", &[json!("near_face")])),
        toggle("/shear_at_d", "Reduce shear near supports", g)
            .help("Leaves out uniform load within a beam depth d of a support face, and counts a point load there at x/d.")
            .example("No for a beam notched at the support, or loaded from below.")
            .code(nds("3.4.3.1", "Shear design, loads near supports")),
        toggle("/pattern_live", "Place live load for the worst effect", g)
            .help("On a beam of several spans, puts live and roof live load on the spans that make each result largest.")
            .example("No for a load that is always on every span at once, such as a tank.")
            .code(asce("4.3.3", "Partial loading"))
            .note("A simple span gives the same numbers either way."),
        toggle("/pattern_snow", "Partial snow loading", g)
            .help("On a beam of several spans, also checks half the snow on some spans.")
            .example("No only when the snow you entered already includes the unbalanced case.")
            .code(asce("7.5", "Partial loading"))
            .note("A simple span gives the same numbers either way."),
    ]
}

/// The checks an input moves, where that is not all of them.
fn moves(path: &str, group: &str) -> Option<&'static [&'static str]> {
    let defl: &[&str] = &["Live deflection", "Total deflection"];
    Some(match path.rsplit('/').next().unwrap_or_default() {
        "live_limit" => &["Live deflection"],
        "total_limit" | "kcr" => &["Total deflection"],
        "cb" | "fc_perp_support" | "fc_perp" | "cm_fc_perp" => &["Bearing"],
        "fv" | "cm_fv" | "other_fv" | "shear_at_d" => &["Shear"],
        "fb" | "fb_neg" | "cm_fb" | "other_fb" | "cr" | "repetitive" | "cf" | "cv" | "e_min" => &["Bending"],
        "e" | "g_shear" => defl,
        "ci" => &["Bending", "Shear"],
        "ct" => &["Bending", "Shear", "Bearing"],
        "ct_e" | "cm_e" | "ci_e" => &["Bending", "Live deflection", "Total deflection"],
        _ => match group {
            "bracing" => &["Bending"],
            "deflection" => defl,
            "duration" => &["Bending", "Shear"],
            _ => return None,
        },
    })
}

pub fn schema() -> Schema {
    let mut inputs = span();
    inputs.extend([
        InputSpec::new("/max_width_in", "Widest section that fits", "size", Kind::number(Dim::Length, "in"))
            .help("Zero: any width.")
            .example("3.5 in a 2x4 wall, 5.5 in a 2x6 wall.")
            .basis("The wall the beam sits in.")
            .picks(&[("Any", "0"), ("2x4 wall", "3.5"), ("2x6 wall", "5.5")]),
        InputSpec::new("/max_depth_in", "Deepest section that fits", "size", Kind::number(Dim::Length, "in"))
            .help("Zero: any depth.")
            .example("11.25 for the room between a 6'-8\" door and the plates of an 8 ft wall.")
            .basis("The room between the opening and the plates or floor above.")
            .picks(&[("Any", "0"), ("9 1/4", "9.25"), ("11 1/4", "11.25")]),
    ]);
    for more in [section(), bracing(), deflection(), service(), own_inputs::duration("duration").into_iter().map(|c| c.drives(GOVERNING)).collect(), factors(), values(), method()] {
        inputs.extend(more);
    }
    for i in &mut inputs {
        if let Some(labels) = moves(&i.path, &i.group) {
            *i = i.clone().drives(labels);
        }
    }
    Schema {
        one_picture: Some("elevation".into()),
        loads: vec![
            LoadList::new("/loads", "Loads", "", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")])
                .rows(RowRule::Kind)
                .tapers(),
        ],
        named_cells: support_names(),
        groups: vec![
            Group::new("span", "Bearing supports").view("supports").note(
                "One row per support: where it is and what the beam bears on. Two supports are a simple span; fill the empty row to add a span. Jack studs left at 0 are Auto: as many as bearing needs. Each span is checked centre to centre of the bearing.",
            ),
            Group::new("loads", "Loads").view("loads").report("elevation").note(
                "One list: an area load (psf × load width), a line load over the whole beam or from–to (plf), or a point load at x (lb). The tapered kinds take a second value, at To: the load runs straight from one to the other. x, from and to are measured from the first support; left of it is negative. Add a building surface to follow the project's loads. Wind is positive down and negative up, and is checked in its own combinations. Seismic is drawn and not checked.",
            ),
            Group::new("size", "Size these").view("section").note(
                "Tick the families to size. The table below checks every section of each and the sheet follows the lightest that passes (Suggested) until you click Use on one. Tick Option on others the contractor may build: each prints with the results.",
            ),
            Group::new("bracing", "Bracing").note(
                "How far apart the beam is held from rolling. Type a length or a part of the span: L, L/2. A blank box shows the value in use.",
            ),
            Group::new("deflection", "Deflection").view("deflected").note(
                "Transient is live, snow, or roof live (the largest of the combinations). IBC Table 1604.3: floors L/360 and L/240; roofs with no ceiling L/240 and L/180. Headers under brittle finishes often use L/600.",
            ),
            Group::new("service", "Service conditions").note("Moisture, heat, treatment and load sharing. They set the factors on the cards below."),
            Group::new("section", "Section on the sheet").folded().note(
                "The section being checked. It follows the sizing table until you change something here or click Use.",
            ),
            Group::new("duration", "Load duration, CD").folded().note("A blank box shows the value in use. Type in it to use your own."),
            Group::new("factors", "Adjustment factors").folded().note(
                "Every other factor the check uses. A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back.",
            ),
            Group::new("values", "Design values").folded().note("Reference values before any factor. A blank box shows the table value in use."),
            Group::new("method", "How it is analysed").folded(),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}
