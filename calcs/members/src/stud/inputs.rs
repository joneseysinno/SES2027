//! Every input of the stud wall, one card for each category, the ones
//! changed most at the top (ADR 0138). A value the check works with and does
//! not take from the drawing is a blank box here that shows what the
//! calculator uses; typing in it replaces that value.

use serde_json::json;
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::units::Dim;
use ses_wood::stud::Opening;

use super::describe::GOVERNING;
use crate::own_inputs::{self, SECTION, STOCK, nds};

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn ibc(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("ibc-2024", loc, title)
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

fn own(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    own_inputs::own(field, symbol, label, group, unit, dim).drives(GOVERNING)
}

fn wall() -> Vec<InputSpec> {
    let g = "wall";
    vec![
        num("/height_ft", "Stud height", g, "ft", Dim::Length)
            .symbol("h")
            .sketch("height")
            .help("Between the bottom plate and the double top plate: the length that buckles and that the wind bends.")
            .example("8.63 for a 9'-0\" plate height, less three 1 1/2 in plates. 13 for a tall garage wall, on the safe side.")
            .code(nds("3.7.1", "Column stability factor")),
        toggle("/sheathed", "Sheathed", g)
            .help("Wood panels or gypsum nailed to the studs hold their narrow way and the edge that wind puts in compression. Turns on Cr too.")
            .example("Yes for any finished wall. No for a pole barn wall with girts.")
            .code(nds("4.4.1", "Stability of bending members"))
            .code(nds("4.3.9", "Repetitive member factor")),
        num("/weak_unbraced_ft", "Between blocks", g, "ft", Dim::Length)
            .symbol("lub")
            .help("With no sheathing, the length between points that hold the stud the narrow way. Zero: the full height.")
            .example("4 with one row of blocking at the middle of an 8 ft wall.")
            .code(nds("3.7.1", "Column stability factor"))
            .code(nds("3.3.3", "Beam stability factor"))
            .picks(&[("Full height", "0"), ("h/2", "h/2"), ("h/3", "h/3")])
            .when(When::is("/sheathed", &[json!(false)])),
    ]
}

fn stud() -> Vec<InputSpec> {
    let g = "stud";
    vec![
        choice("/nominal", "Stud", g, &[("N2x4", "2x4"), ("N2x6", "2x6"), ("N2x8", "2x8"), ("N2x10", "2x10"), ("N2x12", "2x12")])
            .help("Nominal size. Kings and trimmers are cut from the same.")
            .example("2x6 is 1.5 × 5.5 in.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber")),
        num("/spacing_in", "Spacing", g, "in", Dim::Length)
            .symbol("s")
            .sketch("spacing")
            .help("Centre to centre. One stud takes this width of wall.")
            .example("16 for most bearing walls. 12 for a tall one.")
            .code(nds("4.3.9", "Repetitive member factor"))
            .picks(&[("12", "12"), ("16", "16"), ("19.2", "19.2"), ("24", "24")]),
        crate::wood_from(g),
        choice("/species", "Species", g, &ses_wood::lumber::species_choices())
            .help("Picks the row of the NDS Supplement table.")
            .example("Douglas Fir-Larch or SPF in Utah.")
            .code(nds("Table 4A", "Reference design values, dimension lumber")),
        choice("/grading", "Graded", g, &[("visual", "Visually"), ("msr", "By machine (MSR)")])
            .help("Visual grades are in Table 4A and 4B, machine stress rated lumber in Table 4C.")
            .example("Visually, unless the plans call out MSR lumber.")
            .code(nds("Table 4C", "Mechanically graded lumber")),
        choice("/grade", "Grade", g, &ses_wood::lumber::grade_choices())
            .help("The grade stamped on the stud.")
            .example("No.2 for 2x6. Stud grade is common in 2x4 walls to 10 ft.")
            .code(nds("Table 4A", "Reference design values, dimension lumber"))
            .when(When::is_not("/grading", &[json!("msr")])),
        choice("/msr", "MSR grade", g, &ses_wood::lumber::msr_choices())
            .help("Fv and Fc⊥ come from the species (Table 4C footnote).")
            .example("2100f-1.8E: Fb = 2,100 psi, E = 1,800,000 psi.")
            .code(nds("Table 4C", "Mechanically graded lumber"))
            .when(When::is("/grading", &[json!("msr")])),
        choice("/plate", "Plates", g, &[("same", "Same species as the studs"), ("spf", "SPF"), ("hem_fir", "Hem-Fir"), ("doug_fir", "Douglas Fir-Larch"), ("southern_pine", "Southern Pine")])
            .help("The plate crushes across its grain under a stud long before the stud's end does. No.2 is used.")
            .example("Hem-Fir where the treated sill is Hem-Fir under Douglas Fir studs.")
            .code(nds("3.10.2", "Bearing perpendicular to grain")),
        own("b_in", "b", "Actual thickness", g, "in", Dim::Length)
            .help("Blank: the dressed size.")
            .example("2 for full-sawn studs in an old house.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .note(SECTION),
        own("d_in", "d", "Actual depth", g, "in", Dim::Length)
            .help("Blank: the dressed size.")
            .example("4 for a full-sawn 2x4. Less than the dressed depth for a stud notched for a pipe.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .note(SECTION),
    ]
}

fn face() -> Vec<InputSpec> {
    let g = "face";
    let block = InputSpec::new("/wind_block", "Wind from the wind sheet", g, Kind::Text { multiline: false }).drives(GOVERNING);
    vec![
        block
            .help("The block of the building this wall is on. Its component and cladding wind is read at the area of a stud, and of each pack of kings. Blank: type the wind.")
            .example("garage, for the walls under the garage roof. A sheet started from the 3D window takes the part with the most wind.")
            .code(asce("30", "Wind loads: components and cladding")),
        choice("/wind_zone", "Part of the wall", g, &[("corner", "Near a corner (zone 5)"), ("field", "Away from corners (zone 4)")])
            .help("Suction is strongest near the corners of a building. Zone 5 is safe for the whole wall.")
            .example("Near a corner, unless the whole wall is farther from one than the width a on the wind sheet.")
            .code(asce("Fig. 30.3-1", "External pressure coefficients, walls"))
            .when(When::is_not("/wind_block", &[json!("")])),
        num("/wind_psf", "Wind on the face (C&C)", g, "psf", Dim::Pressure)
            .symbol("pw")
            .sketch("wind")
            .help("Components and cladding pressure on the wall at strength level, inward or outward, whichever is larger, with internal pressure in. ASD combinations take 0.6 of it.")
            .example("From the wind sheet: zone 5 at an effective area of h × h/3, which the code lets a stud use.")
            .note("Zero for an interior wall.")
            .when(When::is("/wind_block", &[json!("")]))
            .code(asce("30", "Wind loads: components and cladding")),
        num("/wall_psf", "Weight of the wall", g, "psf", Dim::Pressure)
            .symbol("ww")
            .help("Studs, sheathing, finishes and siding, per square foot of face. Added to dead load, and the mass an earthquake shakes.")
            .example("12 for siding and gypsum, about 25 with adhered stone veneer.")
            .code(asce("3.1", "Dead loads")),
        InputSpec::new("/sds", "SDS", g, Kind::optional(Dim::Ratio, ""))
            .symbol("SDS")
            .help("Design spectral acceleration, for the wall's own earthquake force: 0.4·SDS·Ie of its weight, at least a tenth. Blank takes the project's; the wall does not pass without one. Zero leaves the earthquake out.")
            .example("0.667 at the Bailey house. It governs over wind only with heavy veneer.")
            .code(asce("12.11.1", "Design for out-of-plane forces")),
        num("/ie", "Importance factor Ie", g, "", Dim::Ratio)
            .symbol("Ie")
            .help("Seismic importance factor.")
            .example("1.0 for a house.")
            .code(asce("12.11.1", "Design for out-of-plane forces")),
        num("/defl_limit", "Deflection limit h/", g, "", Dim::Ratio)
            .help("The most wind may bow the wall, as a part of its height. It follows the finish.")
            .example("360 behind stucco or plaster, 240 with other brittle finishes such as adhered stone, 120 with siding and gypsum.")
            .code(ibc("Table 1604.3", "Deflection limits"))
            .picks(&[("h/120", "120"), ("h/180", "180"), ("h/240", "240"), ("h/360", "360")]),
        own("defl_share", "kW", "Part of the wind for deflection", g, "", Dim::Ratio)
            .help("Deflection may use less than the strength wind, because it is a matter of service.")
            .example("0.42, from the note to the table. 0.6 to use the ASD wind.")
            .code(ibc("Table 1604.3", "Deflection limits, wind on components and cladding")),
    ]
}

fn openings() -> InputSpec {
    let g = "openings";
    const KINGS: &[&str] = &["King studs"];
    const TRIMMERS: &[&str] = &["Trimmer studs"];
    let n = |path: &str, label: &str, unit: &str, dim: Dim| InputSpec::new(path, label, g, Kind::number(dim, unit)).drives(&["King studs", "Trimmer studs"]);
    let lb = |path: &str, label: &str, case: &str| {
        n(path, label, "lb", Dim::Force)
            .help(&format!("{case} on the header that the wall's own loads do not have: this side's reaction."))
            .example("The end reaction of a girder truss that lands on the header. Zero for most openings.")
            .basis("The beam or truss sheet.")
            .drives(TRIMMERS)
    };
    let columns = vec![
        InputSpec::new("/label", "Opening", g, Kind::Text { multiline: false })
            .help("A name or mark. It is a name only and changes no number.")
            .example("Garage door, or B2-5.")
            .basis("The plan."),
        n("/width_ft", "Width", "ft", Dim::Length)
            .help("Rough opening between trimmers. The kings on each side hold half of its wind, the trimmers half of what the header carries.")
            .example("18 for a two car garage door.")
            .basis("The plan."),
        n("/head_ft", "Header bottom", "ft", Dim::Length)
            .help("Height of the underside of the header above the bottom plate: how tall the trimmers are.")
            .example("6.83 for a 6'-8\" door, 8 for most windows.")
            .basis("The elevations."),
        n("/kings", "Kings", "", Dim::Ratio)
            .help("Full-height studs on each side. 0 = Auto: the fewest that pass.")
            .example("2 where the plans call for (2) king studs.")
            .code(nds("3.9.2", "Bending and axial compression"))
            .drives(KINGS),
        n("/trimmers", "Trimmers", "", Dim::Ratio)
            .help("Studs under each end of the header. 0 = Auto: the fewest that pass.")
            .example("2 for a header 16 ft long.")
            .code(nds("3.10.2", "Bearing perpendicular to grain")),
        InputSpec::new("/wind_psf", "Wind", g, Kind::optional(Dim::Pressure, "psf"))
            .help("Wind on these kings, strength level. Blank: the wind sheet at the area these kings hold, or the wind typed for the wall. Kings hold more area than a stud, so their pressure may be lower.")
            .example("30.8 for the kings of an 18 ft door where a stud has 34.")
            .code(asce("30", "Wind loads: components and cladding"))
            .drives(KINGS),
        lb("/dead_lb", "+ D", "Dead load"),
        lb("/live_lb", "+ L", "Floor live load"),
        lb("/snow_lb", "+ S", "Snow"),
        lb("/roof_live_lb", "+ Lr", "Roof live load"),
    ];
    InputSpec::new("/openings", "Openings", g, Kind::Table { columns, blank: serde_json::to_value(Opening::default()).unwrap_or_default() })
        .help("One row for each window and door. Alike ones need one row.")
        .example("Garage door, 18 ft wide, header at 8 ft.")
        .basis("The plan and elevations.")
}

fn service() -> Vec<InputSpec> {
    let g = "service";
    vec![
        toggle("/wet", "Wet service", g)
            .help("Over 19% moisture in service. Sets every CM.")
            .example("No for a wall in a house. Yes for an open porch wall.")
            .code(nds("Table 4A", "Wet service factor")),
        toggle("/incised", "Incised (treated) studs", g)
            .help("Small cuts that let the preservative in. Sets Ci.")
            .example("Yes for treated Douglas Fir studs on a pony wall. No for the studs of a house.")
            .code(nds("4.3.8", "Incising factor")),
        own_inputs::temperature(g).drives(GOVERNING),
    ]
}

fn duration() -> Vec<InputSpec> {
    let g = "duration";
    let mut out: Vec<InputSpec> = own_inputs::duration(g).into_iter().map(|c| c.drives(GOVERNING)).collect();
    out.push(
        own("cd_wind", "CDw", "CD, wind or seismic", g, "", Dim::Ratio)
            .help("For every combination with wind or seismic.")
            .example("1.6 for ten minutes.")
            .code(nds("2.3.2", "Load duration factor"))
            .code(nds("Table 2.3.2", "Frequently used load duration factors")),
    );
    out
}

fn factors() -> Vec<InputSpec> {
    let g = "factors";
    let f = |field: &str, symbol: &str, label: &str| own(field, symbol, label, g, "", Dim::Ratio);
    let cm = |field, symbol, label, example: &str| {
        f(field, symbol, label)
            .help("Blank: 1.0 dry, or the wet value of the table when Wet service is on.")
            .example(example)
            .code(nds("Table 4A", "Wet service factor"))
            .note(STOCK)
    };
    let cf = |field, symbol, label, example: &str| {
        f(field, symbol, label)
            .help("Blank: from the supplement for this size.")
            .example(example)
            .code(nds("4.3.6", "Size factor"))
            .code(nds("Table 4A", "Size factor for dimension lumber"))
            .note(SECTION)
    };
    let [ct, ct_e] = own_inputs::ct(g, "Fc, Fb, Fv and Fc⊥", "E and Emin").map(|c| c.drives(GOVERNING));
    vec![
        f("cr", "Cr", "Repetitive Cr, studs")
            .help("Studs side by side share a weak one's load. Blank: 1.15 for sheathed studs at 24 in or less.")
            .example("1.0 for a wall of only two studs.")
            .code(nds("4.3.9", "Repetitive member factor")),
        f("cr_king", "Crk", "Repetitive Cr, kings")
            .help("Blank: 1.15 for three kings or more nailed together, 1.0 for one or two.")
            .example("1.0 where the kings are not nailed to each other.")
            .code(nds("4.3.9", "Repetitive member factor")),
        f("ke", "Ke", "Effective length Ke")
            .help("Blank: 1.0, a stud pinned at both plates.")
            .example("1.0. Plates do not hold a stud's ends from turning.")
            .code(nds("Table G1", "Buckling length coefficients")),
        f("cb", "Cb", "Bearing area Cb, plate")
            .help("On the plate's Fc⊥. Blank: 1.0, safe at any place.")
            .example("1.25 for a single 1 1/2 in stud 3 in or more from the end of its plate: (1.5 + 0.375)/1.5.")
            .code(nds("3.10.4", "Bearing area factor")),
        cm("cm_fc", "CMc", "Wet service CM, Fc", "0.8 for wet dimension lumber."),
        cm("cm_fb", "CMb", "Wet service CM, Fb", "0.85 with Fb·CF over 1,150 psi."),
        cm("cm_fv", "CMv", "Wet service CM, Fv", "0.97 for wet dimension lumber."),
        cm("cm_e", "CMe", "Wet service CM, E and Emin", "0.9 for wet dimension lumber."),
        cm("cm_perp", "CMp", "Wet service CM, Fc⊥", "0.67 for a sill plate that stays wet."),
        ct,
        ct_e,
        cf("cf_fc", "CFc", "Size factor CF, Fc", "1.1 for a 2x6 of DF-L No.2."),
        cf("cf_fb", "CFb", "Size factor CF, Fb", "1.3 for a 2x6 of DF-L No.2."),
        f("ci", "Ci", "Incising Ci, Fc, Fb and Fv")
            .help("Blank: 0.80 when Incised is on, 1.0 when it is off.")
            .example("0.80 for the standard incising pattern.")
            .code(nds("4.3.8", "Incising factor"))
            .note(STOCK),
        f("ci_e", "CiE", "Incising Ci, E and Emin")
            .help("Blank: 0.95 when Incised is on, 1.0 when it is off.")
            .example("0.95 for the standard incising pattern.")
            .code(nds("4.3.8", "Incising factor"))
            .note(STOCK),
        f("c", "c", "Column constant c")
            .help("How straight and even the wood is, in the CP equation.")
            .example("0.8 for sawn lumber.")
            .code(nds("3.7.1", "Column stability factor"))
            .note(STOCK),
        f("cp", "CP", "Column stability factor CP")
            .help("Replaces the CP worked out for each combination, on studs, kings and trimmers alike.")
            .example("1.0 for a stud held along its length both ways.")
            .code(nds("3.7.1", "Column stability factor"))
            .note(SECTION),
        f("cl", "CL", "Beam stability factor CL")
            .help("On Fb. Blank: 1.0 with sheathing, worked out from the blocking without.")
            .example("0.9 where wind suction puts the inside edge in compression and nothing is fastened to it.")
            .code(nds("3.3.3", "Beam stability factor"))
            .code(nds("4.4.1", "Stability of bending members"))
            .note(SECTION),
        f("other_fc", "Coc", "Any other factor on Fc")
            .help("Multiplies Fc. For a factor this sheet has no box for.")
            .example("0.9 for old studs with checks, found on site.")
            .code(nds("4.3", "Adjustment of reference design values")),
        f("other_fb", "Cob", "Any other factor on Fb")
            .help("Multiplies Fb. For a factor this sheet has no box for.")
            .example("SDPWS 3.1.1.1 gives sheathed studs more than Cr in some walls: enter its factor over Cr.")
            .code(nds("4.3", "Adjustment of reference design values")),
        own_inputs::why(g),
    ]
}

fn values() -> Vec<InputSpec> {
    let g = "values";
    let v = |field: &str, symbol: &str, label: &str, help: &str, example: &str| {
        own(field, symbol, label, g, "psi", Dim::Pressure).help(help).example(example).code(nds("Table 4A", "Reference design values, dimension lumber"))
    };
    vec![
        v("fc", "Fc", "Compression Fc", "Along the grain, before any factor.", "1,350 for DF-L No.2.").note(STOCK),
        v("fb", "Fb", "Bending Fb", "Before any factor.", "900 for DF-L No.2.").note(STOCK),
        v("fv", "Fv", "Shear Fv", "Along the grain, before any factor.", "180 for DF-L.").note(STOCK),
        v("e", "E", "Modulus E", "For deflection.", "1,600,000 for DF-L No.2.").note(STOCK),
        v("e_min", "Emin", "Modulus Emin", "For buckling.", "580,000 for DF-L No.2.").note(STOCK),
        v("fc_perp", "Fcp", "Bearing Fc⊥ of the plate", "Across the grain of the plate, before any factor. Blank: No.2 of the plate's species.", "625 for DF-L, 425 for SPF, 405 for Hem-Fir."),
    ]
}

/// The checks an input moves, where that is not all of them.
fn moves(path: &str, group: &str) -> Option<&'static [&'static str]> {
    const BEND: &[&str] = &["Compression and bending", "King studs"];
    const BUCKLE: &[&str] = &["Compression", "Compression and bending", "King studs", "Trimmer studs"];
    const STIFF: &[&str] = &["Compression", "Compression and bending", "Wind deflection", "King studs", "Trimmer studs"];
    const PLATE: &[&str] = &["Bearing on the plate", "King studs", "Trimmer studs"];
    Some(match path.rsplit('/').next().unwrap_or_default() {
        "cb" | "fc_perp" | "cm_perp" | "plate" => PLATE,
        "fb" | "cm_fb" | "cf_fb" | "cl" | "other_fb" => BEND,
        "cr" => &["Compression and bending"],
        "cr_king" => &["King studs"],
        "fv" | "cm_fv" => &["Shear", "King studs"],
        "fc" | "cm_fc" | "cf_fc" | "other_fc" | "cp" | "c" | "e_min" => BUCKLE,
        "e" | "defl_share" | "defl_limit" => &["Wind deflection", "King studs"],
        "cm_e" | "ci_e" | "ct_e" => STIFF,
        "ke" => &["Slenderness ℓe/d", "Compression", "Compression and bending", "King studs", "Trimmer studs"],
        "ci" => &["Compression", "Compression and bending", "Shear", "King studs", "Trimmer studs"],
        "wind_psf" | "wind_block" | "wind_zone" => &["Compression and bending", "Shear", "Wind deflection", "King studs"],
        "wall_psf" | "sds" | "ie" => &["Compression", "Compression and bending", "Shear", "Bearing on the plate", "King studs", "Trimmer studs"],
        "ct" => &["Compression", "Compression and bending", "Shear", "Bearing on the plate", "King studs", "Trimmer studs"],
        _ if group == "duration" => &["Compression", "Compression and bending", "Shear", "King studs", "Trimmer studs"],
        _ => return None,
    })
}

pub fn schema() -> Schema {
    let mut inputs = wall();
    inputs.extend(stud());
    inputs.extend(face());
    inputs.push(openings());
    for more in [service(), duration(), factors(), values()] {
        inputs.extend(more);
    }
    for i in &mut inputs {
        if let Some(labels) = moves(&i.path, &i.group) {
            *i = i.clone().drives(labels);
        }
    }
    let cases = &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr")];
    Schema {
        one_picture: Some("wall".into()),
        named_cells: vec![],
        loads: vec![LoadList::new("/areas", "Floors and roofs", "psf", cases), LoadList::new("/lines", "Line loads", "plf", cases)],
        groups: vec![
            Group::new("wall", "Height and bracing").view("height").note("From drafting the height follows the stud."),
            Group::new("loads", "Load on the top plate").view("loads").note(
                "Unfactored. A floor or roof is its pressure over the width that comes to this wall: half the span, and the eave. Add a line load for a wall above or a reaction in plf. The picture shows one stud's share, the wall's own weight in.",
            ),
            Group::new("face", "Wind, weight and earthquake").view("wind"),
            Group::new("stud", "Stud").view("section").note(
                "The table below checks the common studs and spacings for this wall. Use puts one on the sheet, and Option adds one to the results and the print.",
            ),
            Group::new("openings", "Openings").view("wall").note(
                "Kings run from plate to plate beside an opening and hold the wind that reaches it. Trimmers stand under the header. Each count is for one side.",
            ),
            Group::new("service", "Service conditions").folded().note("Moisture, treatment and heat. They set the factors on the cards below."),
            Group::new("duration", "Load duration, CD").folded().note("A blank box shows the value in use. Type in it to use your own."),
            Group::new("factors", "Adjustment factors").folded().note("A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back."),
            Group::new("values", "Design values").folded().note("Reference values before any factor. A blank box shows the table value in use."),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}
