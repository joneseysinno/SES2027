//! Every input of the wood column, one card for each category, the ones
//! changed most at the top (aj, 2026-12-23; ADR 0138). A value the check
//! works with and does not take from the drawing is a blank box here that
//! shows what the calculator uses; typing in it replaces that value.

use serde_json::{Value, json};
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, NamedCell, Schema, When};
use ses_calc::units::Dim;
use ses_wood::beam::products;

use super::describe::GOVERNING;
use crate::own_inputs::{self, SECTION, STOCK, nds};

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

fn kind_is(kinds: &[&str]) -> When {
    let v: Vec<Value> = kinds.iter().map(|k| json!(k)).collect();
    When::is("/kind", &v)
}

fn length() -> Vec<InputSpec> {
    let g = "length";
    vec![
        num("/height_ft", "Height (unbraced, strong axis)", g, "ft", Dim::Length)
            .symbol("lu")
            .sketch("height")
            .help("Top of footing to the underside of the beam, between points that hold the post in the strong direction.")
            .example("9 for a porch post on a pier under a beam at 9 ft.")
            .code(nds("3.7.1", "Column stability factor")),
        num("/weak_unbraced_ft", "Weak axis unbraced length", g, "ft", Dim::Length)
            .symbol("luw")
            .help("Between points that hold the post in the weak direction. Zero: the full height.")
            .example("lu/2 with blocking or a girt at mid height.")
            .code(nds("3.7.1", "Column stability factor"))
            .picks(&[("Full height", "0"), ("lu/2", "lu/2"), ("lu/3", "lu/3")])
            .when(When::is("/sheathed", &[json!(false)])),
        toggle("/sheathed", "Braced by wall sheathing (weak axis)", g)
            .help("A king, trimmer or post pack inside a sheathed wall cannot buckle in the plane of the wall.")
            .example("Yes for a trimmer pack in an exterior wall. No for a porch post.")
            .code(nds("3.7.1", "Column stability factor")),
        choice(
            "/ends",
            "End conditions",
            g,
            &[
                ("pinned", "Pinned both ends, braced (Ke 1.0)"),
                ("fixed_pinned", "Fixed base, pinned top (Ke 0.80)"),
                ("fixed", "Fixed both ends (Ke 0.65)"),
                ("fixed_free", "Fixed base, free top (Ke 2.10)"),
                ("custom", "Typed Ke"),
            ],
        )
        .help("Almost every wood post is pinned at both ends: a post base and a cap are not moment connections.")
        .example("Fixed base, free top for a post cast in a pier that holds up a pergola by itself.")
        .code(nds("Table G1", "Buckling length coefficients")),
        num("/ke", "Ke", g, "", Dim::Ratio)
            .symbol("Ke")
            .help("Effective length over unbraced length, about both axes.")
            .example("1.2 for a base that only partly holds, with a free sway top braced by a stiff frame.")
            .code(nds("Table G1", "Buckling length coefficients"))
            .when(When::is("/ends", &[json!("custom")])),
    ]
}

fn member() -> Vec<InputSpec> {
    let g = "member";
    let glulams: Vec<(&str, &str)> = products::glulams().iter().map(|p| (p.key.as_str(), p.label.as_str())).collect();
    let scl: Vec<(&str, &str)> = products::column_scl().map(|p| (p.key.as_str(), p.label.as_str())).collect();
    vec![
        choice("/kind", "Kind", g, &[("sawn", "Solid sawn post"), ("built_up", "Built-up 2x plies"), ("glulam", "Glulam"), ("scl", "PSL, LVL, or LSL (maker library)")])
            .help("What the column is made of.")
            .example("Solid sawn post for a 6x6. Built-up for the studs under a header.")
            .basis("The engineer's choice. The sizing table compares the kinds."),
        choice("/post", "Size", g, &[("P4x4", "4x4"), ("P4x6", "4x6"), ("P4x8", "4x8"), ("P6x6", "6x6"), ("P6x8", "6x8"), ("P8x8", "8x8")])
            .help("Nominal size. 4x posts are dimension lumber; 6x6 and larger are timbers with their own values.")
            .example("6x6 is 5.5 × 5.5 in.")
            .code(nds("Table 4A", "Dimension lumber"))
            .code(nds("Table 4D", "Timbers"))
            .when(kind_is(&["sawn"])),
        num("/plies", "Plies", g, "", Dim::Ratio)
            .help("2 to 5 pieces side by side, all running the full height.")
            .example("3 for a (3) 2x6 post in a 2x6 wall.")
            .code(nds("15.3", "Built-up columns"))
            .when(kind_is(&["built_up"])),
        choice("/ply", "Ply", g, &[("P2x4", "2x4"), ("P2x6", "2x6"), ("P2x8", "2x8")])
            .help("Size of each piece.")
            .example("2x6 in a 2x6 wall.")
            .code(nds("15.3", "Built-up columns"))
            .when(kind_is(&["built_up"])),
        choice("/fastening", "Plies joined by", g, &[("nailed", "Nails (Kf 0.6)"), ("bolted", "Bolts (Kf 0.75)")])
            .help("Sets Kf, which lowers the column when it buckles across the plies.")
            .example("Nails, with 10d at the spacing of NDS 15.3.3.")
            .code(nds("15.3.2", "Column stability factor for built-up columns"))
            .when(kind_is(&["built_up"])),
        crate::wood_from(g).when(kind_is(&["sawn", "built_up"])),
        choice("/species", "Species", g, &ses_wood::lumber::species_choices())
            .help("Picks the row of the NDS Supplement table.")
            .example("Douglas Fir-Larch for most 6x6 posts in the West.")
            .code(nds("Table 4A", "Dimension lumber"))
            .when(kind_is(&["sawn", "built_up"])),
        choice("/grading", "Grading", g, &[("visual", "Visually graded"), ("msr", "Machine stress rated (MSR)")])
            .help("MSR is for 4x posts and 2x plies; timbers (6x6 and larger) are visually graded.")
            .example("Visually graded, unless the plans call out MSR lumber.")
            .code(nds("Table 4C", "Mechanically graded lumber"))
            .when(kind_is(&["sawn", "built_up"])),
        choice("/grade", "Grade", g, &ses_wood::lumber::grade_choices())
            .help("Dense grades are Southern Pine only; Construction, Standard and Utility are 4 in. wide only; timbers take Select Structural, No.1, No.2 (Dense for DF-L and Southern Pine).")
            .example("No.2 for 2x plies, No.1 for a 6x6 where the yard stocks it.")
            .code(nds("Table 4A", "Dimension lumber"))
            .code(nds("Table 4D", "Timbers"))
            .when(kind_is(&["sawn", "built_up"]).and(When::is_not("/grading", &[json!("msr")]))),
        choice("/msr", "MSR grade", g, &ses_wood::lumber::msr_choices())
            .help("Fv, Fc⊥ and G come from the species (Table 4C footnote).")
            .example("2100f-1.8E: Fb = 2,100 psi, E = 1,800,000 psi.")
            .code(nds("Table 4C", "Mechanically graded lumber"))
            .when(kind_is(&["sawn", "built_up"]).and(When::is("/grading", &[json!("msr")]))),
        choice("/glulam", "Combination", g, &glulams)
            .help("The bending combination, used here as a column.")
            .example("24F-V4.")
            .code(nds("Table 5A", "Glulam reference values"))
            .when(kind_is(&["glulam"])),
        choice("/scl", "Product", g, &scl)
            .help("The maker's column product.")
            .example("Parallam 1.8E PSL column.")
            .code(nds("8.2", "Reference design values, structural composite lumber"))
            .note("Values come from the maker's evaluation report in the code library, not from the NDS.")
            .when(kind_is(&["scl"])),
        num("/width_in", "Width", g, "in", Dim::Length)
            .help("Finished width.")
            .example("3.5 inside a 2x4 wall.")
            .basis("The maker's catalog, and the wall the post sits in.")
            .when(kind_is(&["glulam", "scl"]))
            .sketch("b"),
        num("/depth_in", "Depth", g, "in", Dim::Length)
            .help("Finished depth.")
            .example("5.25 for a 5 1/4 in PSL post.")
            .basis("The maker's catalog.")
            .when(kind_is(&["glulam", "scl"]))
            .sketch("d"),
        InputSpec::new("/max_width_in", "Widest the optimizer may use", g, Kind::number(Dim::Length, "in"))
            .help("Zero: any width.")
            .example("3.5 inside a 2x4 wall, 5.5 inside a 2x6 wall.")
            .basis("The wall the post sits in.")
            .picks(&[("Any", "0"), ("2x4 wall", "3.5"), ("2x6 wall", "5.5")]),
        own("b_in", "b", "Actual narrow side", g, "in", Dim::Length)
            .help("Blank: the dressed or listed size.")
            .example("5.25 for a 6x6 planed down on site.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .note(SECTION),
        own("d_in", "d", "Actual wide side", g, "in", Dim::Length)
            .help("Blank: the dressed or listed size.")
            .example("6 for an old full-sawn 6x6.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .note(SECTION),
    ]
}

fn bending() -> Vec<InputSpec> {
    let g = "bending";
    vec![
        num("/ecc_in", "Load eccentricity", g, "in", Dim::Length)
            .symbol("e")
            .sketch("ecc")
            .help("How far off centre the load sits, in the strong direction.")
            .example("d/6 for a beam that bears across the whole cap but rotates; d/2 plus half the ledger for a beam on one side.")
            .code(nds("3.9.2", "Bending and axial compression"))
            .picks(&[("Centred", "0"), ("d/6", "d/6"), ("d/2", "d/2")]),
        num("/ecc_weak_in", "Load eccentricity, weak way", g, "in", Dim::Length)
            .symbol("e2")
            .help("How far off centre the load sits the other way. The post then bends about both axes.")
            .example("1 for a corner porch post where two beams meet on part of the cap.")
            .code(nds("15.4.1", "General equations, eccentric load with side loads"))
            .picks(&[("Centred", "0"), ("b/6", "b/6"), ("b/2", "b/2")]),
        num("/ecc_share", "Part of P·e taken", g, "", Dim::Ratio)
            .help("The moment at the cap falls toward a pinned base. 1 takes all of it at the section checked, which is the safe side.")
            .example("0.5 for the moment at mid height of a post pinned at both ends.")
            .code(nds("15.4", "Columns with side loads and eccentricity"))
            .picks(&[("Whole", "1"), ("Half", "0.5")]),
        num("/wind_psf", "Wind on the face (C&C)", g, "psf", Dim::Pressure)
            .help("Components and cladding pressure at strength level. ASD combinations take 0.6 of it.")
            .example("25 for a king stud beside a window in Exposure C.")
            .code(ClauseRef::new("asce-7-22", "30", "Wind loads: components and cladding")),
        num("/wind_width_ft", "Width of wall on the post", g, "ft", Dim::Length)
            .help("Width of wall whose wind comes to this post.")
            .example("4 for a king stud beside a 7 ft window: half the window and half a stud space.")
            .basis("The drawings."),
    ]
}

fn service() -> Vec<InputSpec> {
    let g = "service";
    let bases: Vec<(&str, String)> = [("auto", "Least that holds the loads".to_string()), ("none", "None".to_string())]
        .into_iter()
        .chain(ses_hardware::bases::post_bases().iter().map(|b| (b.model.as_str(), format!("{} ({}, {} lb up, {} lb down)", b.model, b.nominal, b.uplift, b.down))))
        .collect();
    let bases: Vec<(&str, &str)> = bases.iter().map(|(k, l)| (*k, l.as_str())).collect();
    vec![
        toggle("/wet", "Wet service", g)
            .help("Over 19% moisture in service. Sets every CM.")
            .example("Yes for an uncovered deck post, or one on concrete with no barrier.")
            .code(nds("Table 4A", "Wet service factor")),
        own_inputs::temperature(g).drives(GOVERNING),
        toggle("/incised", "Incised (treated)", g)
            .help("Small cuts that let the preservative in. Sets Ci.")
            .example("Yes for most treated Douglas Fir and Hem-Fir posts. No for Southern Pine.")
            .when(kind_is(&["sawn", "built_up"]))
            .code(nds("4.3.8", "Incising factor")),
        choice(
            "/base",
            "Bears on",
            g,
            &[
                ("concrete", "Concrete or a steel post base (end grain)"),
                ("spf_plate", "SPF plate or beam"),
                ("hem_fir_plate", "Hem-Fir plate or beam"),
                ("df_plate", "DF-L plate or beam"),
            ],
        )
        .help("What is under the column. A wood plate crushes across its grain long before the post does.")
        .example("SPF plate for a trimmer in a stud wall.")
        .code(nds("3.10.1", "Bearing parallel to grain"))
        .code(nds("3.10.2", "Bearing perpendicular to grain")),
        choice("/post_base", "Post base", g, &bases)
            .help("The connector that holds the post off the concrete and holds it down. Its loads are the maker's for DF-L and Southern Pine.")
            .example("ABU66Z for a 6x6 porch post in the wind.")
            .basis("Simpson C-C-2026 p. 77 and ICC-ES ESR-1622, the lower of the two.")
            .when(kind_is(&["sawn"]).and(When::is("/base", &[json!("concrete")]))),
        toggle("/self_weight", "Add column weight", g)
            .help("Adds the column's own weight to the dead load.")
            .example("A 9 ft 6x6 weighs about 66 lb.")
            .code(ClauseRef::new("asce-7-22", "3.1", "Dead loads")),
        own("density_pcf", "density", "Density", g, "pcf", Dim::UnitWeight)
            .help("Weight per cubic foot, for the column's own weight.")
            .example("50 for wet pressure treated lumber.")
            .code(ClauseRef::new("asce-7-22", "3.1", "Dead loads"))
            .note(STOCK),
    ]
}

fn duration() -> Vec<InputSpec> {
    let g = "duration";
    let mut out: Vec<InputSpec> = own_inputs::duration(g).into_iter().map(|c| c.drives(GOVERNING)).collect();
    out.push(
        own("cd_wind", "CDw", "CD, wind or seismic", g, "", Dim::Ratio)
            .help("For every combination with wind or seismic, and for uplift.")
            .example("1.6 for ten minutes. 1.33 where an old local rule asks for it.")
            .code(nds("2.3.2", "Load duration factor"))
            .code(nds("Table 2.3.2", "Frequently used load duration factors")),
    );
    out
}

fn factors() -> Vec<InputSpec> {
    let g = "factors";
    let f = |field: &str, symbol: &str, label: &str| own(field, symbol, label, g, "", Dim::Ratio);
    let sawn = || kind_is(&["sawn", "built_up"]);
    let cm = |field, symbol, label, example: &str| {
        f(field, symbol, label)
            .help("Blank: 1.0 dry, or the wet value of the material's table when Wet service is on.")
            .example(example)
            .code(nds("Table 4A", "Wet service factor"))
            .code(nds("Table 5A", "Glulam wet service factor"))
            .note(STOCK)
    };
    let [ct, ct_e] = own_inputs::ct(g, "Fc, Fb, Ft and Fc⊥", "Emin").map(|c| c.drives(GOVERNING));
    vec![
        cm("cm_fc", "CMc", "Wet service CM, Fc", "0.8 for wet dimension lumber; 0.91 for wet timbers."),
        cm("cm_fb", "CMb", "Wet service CM, Fb", "0.85 for wet dimension lumber with Fb·CF over 1,150 psi."),
        cm("cm_ft", "CMt", "Wet service CM, Ft", "1.0 for sawn lumber."),
        cm("cm_e", "CMe", "Wet service CM, Emin", "0.9 for wet dimension lumber."),
        ct,
        ct_e,
        f("cf_fc", "CFc", "Size factor CF, Fc")
            .help("Blank: from the supplement for this size.")
            .example("1.15 for a 4x4 and 1.1 for a 2x6 of DF-L No.2.")
            .code(nds("4.3.6", "Size factor"))
            .code(nds("Table 4A", "Size factor for dimension lumber"))
            .note(SECTION)
            .when(sawn()),
        f("cf_fb", "CFb", "Size or depth factor, Fb")
            .help("Blank: from the supplement for this size, or the maker's depth factor.")
            .example("1.5 for a 4x4 of DF-L No.2.")
            .code(nds("4.3.6", "Size factor"))
            .note(SECTION),
        f("ci", "Ci", "Incising Ci, Fc, Fb and Ft")
            .help("Blank: 0.80 when Incised is on, 1.0 when it is off.")
            .example("0.80 for the standard incising pattern.")
            .code(nds("4.3.8", "Incising factor"))
            .note(STOCK)
            .when(sawn()),
        f("ci_e", "CiE", "Incising Ci, Emin")
            .help("Blank: 0.95 when Incised is on, 1.0 when it is off.")
            .example("0.95 for the standard incising pattern.")
            .code(nds("4.3.8", "Incising factor"))
            .note(STOCK)
            .when(sawn()),
        f("c", "c", "Column constant c")
            .help("How straight and even the material is, in the CP equation. Larger is better.")
            .example("0.8 for sawn lumber, 0.85 for round poles, 0.9 for glulam and structural composite lumber.")
            .code(nds("3.7.1", "Column stability factor"))
            .note(STOCK),
        f("kf", "Kf", "Built-up factor Kf")
            .help("Lowers CP when the column buckles across the plies.")
            .example("0.6 nailed, 0.75 bolted, 1.0 for plies glued by a maker.")
            .code(nds("15.3.2", "Column stability factor for built-up columns"))
            .note(STOCK)
            .when(kind_is(&["built_up"])),
        f("cp", "CP", "Column stability factor CP")
            .help("Replaces the CP worked out for each combination, before Kf. 1.0 says the column cannot buckle.")
            .example("1.0 for a post held along its length both ways.")
            .code(nds("3.7.1", "Column stability factor"))
            .note("The slenderness limit of 50 is still checked.")
            .note(SECTION),
        f("cl", "CL", "Beam stability factor CL")
            .help("On Fb. Blank: 1.0, right when d/b is 2 or less or the compression edge is held.")
            .example("0.95 for a 2x8 pack bent by wind with its inside edge free.")
            .code(nds("4.4.1", "Stability of bending members"))
            .note(SECTION),
        f("cb", "Cb", "Bearing area Cb, plate")
            .help("On the plate's Fc⊥. Blank: 1.0, safe at any place.")
            .example("(ℓb + 0.375)/ℓb for a post 3 in or more from the end of the plate: 1.11 for 3.5 in.")
            .code(nds("3.10.4", "Bearing area factor"))
            .when(When::is_not("/base", &[json!("concrete")])),
        f("other_fc", "Coc", "Any other factor on Fc")
            .help("Multiplies Fc. For a factor this sheet has no box for.")
            .example("0.9 for an old post with checks, found on site.")
            .code(nds("4.3", "Adjustment of reference design values")),
        f("other_fb", "Cob", "Any other factor on Fb")
            .help("Multiplies Fb. For a factor this sheet has no box for.")
            .example("The repetitive factor Cr = 1.15 for studs that share wind through sheathing.")
            .code(nds("4.3", "Adjustment of reference design values")),
        own_inputs::why(g),
    ]
}

fn values() -> Vec<InputSpec> {
    let g = "values";
    let v = |field: &str, symbol: &str, label: &str| {
        own(field, symbol, label, g, "psi", Dim::Pressure).code(nds("Table 4A", "Dimension lumber")).code(nds("Table 4D", "Timbers")).note(STOCK)
    };
    vec![
        v("fc", "Fc", "Compression Fc").help("Along the grain, before any factor. Blank: from the supplement table or the maker's report.").example("1,350 for DF-L No.2 dimension lumber; 700 for a DF-L No.2 post."),
        v("fb", "Fb", "Bending Fb").help("Before any factor.").example("900 for DF-L No.2 dimension lumber."),
        v("fb_weak", "Fbw", "Bending Fb, weak axis").help("For a load off centre the weak way. Blank on sawn lumber: Fb, with no flat use increase. Glulam and SCL need one.").example("1,450 for a 24F-V4 glulam bent about y-y."),
        v("ft", "Ft", "Tension Ft").help("Along the grain, for uplift.").example("575 for DF-L No.2 dimension lumber."),
        v("e_min", "Emin", "Modulus Emin, strong axis").help("For buckling and the P-Δ term. On sawn lumber it is used for both axes.").example("580,000 for DF-L No.2."),
        v("e_min_weak", "Eminw", "Modulus Emin, weak axis").help("For buckling the weak way. Blank: the maker's or glulam's weak axis value.").example("850,000 for a 24F-V4 glulam."),
        own("fc_perp_base", "Fcp", "Bearing Fc⊥ of the plate", g, "psi", Dim::Pressure)
            .help("Across the grain of the plate or beam under the column, before CM. Blank: No.2 of the species picked.")
            .example("425 for SPF, 625 for DF-L.")
            .code(nds("3.10.2", "Bearing perpendicular to grain"))
            .when(When::is_not("/base", &[json!("concrete")])),
    ]
}

/// The checks an input moves, where that is not all of them. End grain
/// bearing is held to Fc*, so what moves Fc* moves Bearing.
fn moves(path: &str, group: &str) -> Option<&'static [&'static str]> {
    Some(match path.rsplit('/').next().unwrap_or_default() {
        "cb" | "fc_perp_base" => &["Bearing"],
        "ft" | "cm_ft" => &["Uplift tension"],
        "fb" | "fb_weak" | "cm_fb" | "cf_fb" | "cl" | "other_fb" => &["Compression and bending", "Uplift tension"],
        "fc" | "cm_fc" | "cf_fc" | "other_fc" => &["Compression", "Compression and bending", "Bearing"],
        "cp" | "c" | "kf" | "e_min" | "e_min_weak" | "cm_e" | "ci_e" | "ct_e" => &["Compression", "Compression and bending"],
        "ci" | "ct" | "density_pcf" => &["Compression", "Compression and bending", "Bearing", "Post base", "Uplift tension"],
        "post_base" => &["Post base"],
        _ => match group {
            "bending" => &["Compression and bending", "Uplift tension"],
            "duration" => &["Compression", "Compression and bending", "Bearing", "Uplift tension"],
            _ => return None,
        },
    })
}

pub fn schema() -> Schema {
    let mut inputs = length();
    for more in [member(), bending(), service(), duration(), factors(), values()] {
        inputs.extend(more);
    }
    for i in &mut inputs {
        if let Some(labels) = moves(&i.path, &i.group) {
            *i = i.clone().drives(labels);
        }
    }
    Schema {
        one_picture: Some("elevation".into()),
        named_cells: vec![
            // The names these went by before they had symbols.
            NamedCell::new("height", "/height_ft", "Height", "ft"),
            NamedCell::new("weak_unbraced", "/weak_unbraced_ft", "Weak axis unbraced length", "ft"),
        ],
        loads: vec![
            LoadList::new("/areas", "Tributary areas", "psf", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W")]).runs(),
            LoadList::new("/axial", "Point loads", "lb", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")]),
        ],
        groups: vec![
            Group::new("length", "Height and bracing").view("height").note(
                "The height is the unbraced length about the strong axis: top of footing to the underside of the beam. A post in a sheathed wall is braced about its weak axis by the sheathing. From drafting the height follows the column.",
            ),
            Group::new("member", "Member").view("section").note(
                "A solid post, a built-up column of 2x plies, glulam, or a maker's PSL, LVL or LSL (Weyerhaeuser, Boise Cascade). 6x6 and larger are posts and timbers (Table 4D); 4x posts and plies are dimension lumber (Table 4A, Southern Pine 4B, MSR 4C). The table below lists the smallest that pass of every kind; Use puts one on the sheet, and Option adds one to the results and the print.",
            ),
            Group::new("loads", "Axial loads").view("loads").note(
                "Loads from the beam or header above come along the force flow when the column is linked in drafting. Add tributary areas (psf × width × length) or point loads in lb. The column's weight is added to dead. Wind that lifts a roof is typed as a minus.",
            ),
            Group::new("bending", "Bending").view("bending").report("elevation").note(
                "A beam bearing on one side of a cap puts the load off centre. Wind on an exterior post bends it about the strong axis; ASD uses 0.6W.",
            ),
            Group::new("service", "Service conditions and base").note("Moisture, heat, treatment and what the column stands on. They set the factors on the cards below."),
            Group::new("duration", "Load duration, CD").folded().note("A blank box shows the value in use. Type in it to use your own."),
            Group::new("factors", "Adjustment factors").folded().note(
                "Every other factor the check uses. A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back.",
            ),
            Group::new("values", "Design values").folded().note("Reference values before any factor. A blank box shows the table value in use."),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}
