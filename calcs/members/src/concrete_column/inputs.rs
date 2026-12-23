//! Every input of the concrete column, one card for each category, the ones
//! changed most at the top (ADR 0138). What the check assumes is a blank box
//! that shows the value in use; typing in it replaces that value.

use serde_json::json;
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::units::Dim;

use super::describe::GOVERNING;
use crate::own_inputs;

fn aci(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("aci-318-19", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn toggle(path: &str, label: &str, group: &str) -> InputSpec {
    InputSpec::new(path, label, group, Kind::Toggle).drives(GOVERNING)
}

fn own(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    own_inputs::own(field, symbol, label, group, unit, dim).drives(GOVERNING)
}

fn shape_is(s: &str) -> When {
    When::is("/shape", &[json!(s)])
}

fn steel_is(s: &str) -> When {
    When::is("/transverse", &[json!(s)])
}

const BARS: &[(&str, &str)] =
    &[("N3", "#3"), ("N4", "#4"), ("N5", "#5"), ("N6", "#6"), ("N7", "#7"), ("N8", "#8"), ("N9", "#9"), ("N10", "#10"), ("N11", "#11")];

fn length() -> Vec<InputSpec> {
    let g = "length";
    vec![
        num("/height_ft", "Unsupported length", g, "ft", Dim::Length)
            .symbol("lu")
            .sketch("height")
            .help("Clear height between the floors or beams that hold the column. Follows the drawn column when linked.")
            .example("10 - 16/12 under a 16 in. beam in a 10 ft story.")
            .code(aci("6.2.5.1", "Slenderness effects may be neglected")),
        num("/k", "Effective length factor", g, "", Dim::Ratio)
            .symbol("k")
            .help("The part of the length that bends as a pin-ended column.")
            .example("1.0 braced, 2.0 or more for a post fixed at its base and free at the top.")
            .code(aci("6.6.4.4.2", "Critical buckling load"))
            .note("A braced column may be as low as 0.5. ACI allows 1.0 for any braced column."),
        toggle("/sway", "Sway (unbraced) frame", g)
            .help("Off when shear walls or braces stop the floor from moving sideways.")
            .example("Yes for a carport held up only by its columns.")
            .code(aci("6.6.4.6", "Moment magnification method: sway frames")),
        own("k_weak", "kw", "k, weak axis", g, "", Dim::Ratio)
            .when(shape_is("rect"))
            .help("For bending across the narrow side.")
            .example("1.0 where a wall braces that side and the other sways.")
            .code(aci("6.6.4.4.2", "Critical buckling load")),
        own("lu_weak_ft", "luw", "Unsupported length, weak axis", g, "ft", Dim::Length)
            .when(shape_is("rect"))
            .help("The narrow side may be held at closer points than the wide one.")
            .example("lu/2 for a girt at mid-height.")
            .code(aci("6.2.5.1", "Slenderness effects may be neglected")),
    ]
}

fn section() -> Vec<InputSpec> {
    let g = "section";
    vec![
        InputSpec::new("/shape", "Shape", g, Kind::choice(&[("rect", "Rectangular"), ("round", "Round")]))
            .help("The outline of the concrete.")
            .example("Round for a tube form or a drilled pier.")
            .code(aci("10.3.1", "Dimensional limits"))
            .drives(GOVERNING),
        num("/b_in", "b (narrow side)", g, "in", Dim::Length)
            .symbol("b")
            .when(shape_is("rect"))
            .sketch("b")
            .help("The side across the bending.")
            .example("8 for a column inside an 8 in. wall.")
            .code(aci("10.3.1", "Dimensional limits")),
        num("/h_in", "h (bending side)", g, "in", Dim::Length)
            .symbol("h")
            .when(shape_is("rect"))
            .sketch("h")
            .help("The side the end moments bend.")
            .example("b for a square column.")
            .code(aci("6.2.5.2", "Radius of gyration")),
        num("/dia_in", "Diameter", g, "in", Dim::Length)
            .symbol("D")
            .when(shape_is("round"))
            .sketch("dia")
            .help("Outside of the concrete.")
            .example("12, 16 or 18: common tube forms.")
            .code(aci("10.3.1", "Dimensional limits")),
        num("/cover_in", "Clear cover to ties", g, "in", Dim::Length)
            .symbol("cover")
            .help("From the concrete face to the outside of the tie or spiral.")
            .example("1.5 indoors. 2 exposed to weather with #6 and larger. 3 cast against earth.")
            .code(aci("Table 20.5.1.3.1", "Specified concrete cover"))
            .picks(&[("1.5", "1.5"), ("2", "2"), ("3", "3")]),
        num("/fc", "f′c", g, "psi", Dim::Pressure)
            .symbol("fc")
            .help("Specified compressive strength. Follows the project's concrete when linked.")
            .example("4000 for a loaded column. The office minimum is 2500.")
            .code(aci("19.2.1.1", "Limits on f'c by application"))
            .picks(&[("2500", "2500"), ("3000", "3000"), ("4000", "4000"), ("5000", "5000")]),
    ]
}

fn reinforcement() -> Vec<InputSpec> {
    let g = "bars";
    let steel = "Table 22.4.2.1";
    vec![
        InputSpec::new("/bar", "Bar", g, Kind::choice(BARS))
            .help("Size of the upright bars.")
            .example("#6 for a 12 in. column.")
            .code(aci("10.6.1.1", "Minimum and maximum longitudinal reinforcement"))
            .drives(GOVERNING),
        num("/bars_b", "Bars on each b face", g, "", Dim::Ratio)
            .symbol("nb")
            .when(shape_is("rect"))
            .help("Corners included.")
            .example("2 on each b face and 3 on each h face is 6 bars.")
            .code(aci("10.7.3.1", "Minimum number of longitudinal bars")),
        num("/bars_h", "Bars on each h face", g, "", Dim::Ratio)
            .symbol("nh")
            .when(shape_is("rect"))
            .help("Corners included.")
            .example("3 for an 18 in. side.")
            .code(aci("10.7.3.1", "Minimum number of longitudinal bars")),
        num("/bars_round", "Bars", g, "", Dim::Ratio)
            .symbol("n")
            .when(shape_is("round"))
            .help("Evenly spaced round the circle.")
            .example("6, the least with a spiral.")
            .code(aci("10.7.3.1", "Minimum number of longitudinal bars")),
        num("/fy", "fy", g, "psi", Dim::Pressure)
            .symbol("fy")
            .help("Yield strength of the bars. Follows the project's reinforcement when linked.")
            .example("60000 for Grade 60, the usual.")
            .code(aci("Table 20.2.2.4a", "Nonprestressed reinforcement"))
            .picks(&[("Grade 60", "60000"), ("Grade 40", "40000")]),
        InputSpec::new("/transverse", "Transverse steel", g, Kind::choice(&[("ties", "Ties"), ("spiral", "Spiral")]))
            .help("A spiral holds the core together after the cover spalls, so φ and the axial cap are higher.")
            .example("Ties for nearly every building column.")
            .code(aci("Table 21.2.2", "Strength reduction factor"))
            .code(aci(steel, "Maximum axial strength"))
            .drives(GOVERNING),
        InputSpec::new("/tie", "Tie or spiral bar", g, Kind::choice(BARS))
            .help("Size of the ties or of the spiral.")
            .example("#3 around bars up to #10, #4 around #11.")
            .code(aci("25.7.2.2", "Tie bar size"))
            .drives(GOVERNING),
        num("/tie_spacing_in", "Tie spacing or spiral pitch", g, "in", Dim::Length)
            .symbol("s")
            .help("Centre to centre, up the column.")
            .example("12 for #6 bars in a 12 in. column. 2.5 for a spiral.")
            .code(aci("25.7.2.1", "Tie spacing"))
            .code(aci("25.7.3.1", "Spiral pitch")),
        own("legs", "legs", "Tie legs in shear", g, "", Dim::Ratio)
            .help("Legs that cross a shear crack, for Vs.")
            .example("3 with one cross-tie.")
            .code(aci("22.5.8.5.3", "Shear strength from perpendicular stirrups")),
        own("fyt", "fyt", "fyt, ties or spiral", g, "psi", Dim::Pressure)
            .help("Yield strength of the ties or spiral, where it is not the bars'.")
            .example("40000 for old Grade 40 ties around Grade 60 bars.")
            .code(aci("22.5.8.5.3", "Shear strength from perpendicular stirrups"))
            .code(aci("25.7.3.3", "Minimum spiral ratio"))
            .note("Held to 60,000 psi in shear and 100,000 psi for the spiral ratio, whatever is typed."),
    ]
}

fn loads() -> Vec<InputSpec> {
    vec![
        toggle("/self_weight", "Add column weight", "loads")
            .help("Adds the gross area × the unit weight × the length to dead load.")
            .example("No when the load from above already has it.")
            .basis("Statics. The unit weight is on the Concrete properties card."),
    ]
}

fn moments() -> Vec<InputSpec> {
    let g = "moments";
    vec![
        toggle("/double_curvature", "Double curvature", g)
            .help("On when the end moments bend the column into an S (common in a braced frame with beams at both ends).")
            .example("No when you are not sure. Single curvature is the severe case.")
            .code(aci("6.6.4.5.3", "Factor Cm")),
        toggle("/transverse_load", "Loads between the ends (Cm = 1)", g)
            .help("Something pushes on the column between its ends.")
            .example("Yes for wind on the face of an outside column.")
            .code(aci("6.6.4.5.3", "Factor Cm")),
    ]
}

fn sizing() -> Vec<InputSpec> {
    let g = "optimizer";
    vec![
        InputSpec::new("/min_size_in", "Smallest side to try", g, Kind::number(Dim::Length, "in"))
            .help("The sizing table starts here. It tries nothing under 8 in.")
            .example("12, so a beam's bars pass through.")
            .basis("The engineer's choice."),
        InputSpec::new("/max_width_in", "Keep b at (0: square)", g, Kind::number(Dim::Length, "in"))
            .help("The table holds b at this width and lets h grow.")
            .example("8 for a column inside an 8 in. wall.")
            .basis("The engineer's choice."),
    ]
}

fn factors() -> Vec<InputSpec> {
    let g = "factors";
    vec![
        own("phi_c", "phic", "φ, compression", g, "", Dim::Ratio)
            .help("Where the concrete crushes before the steel yields.")
            .example("0.65 with ties, 0.75 with a spiral.")
            .code(aci("Table 21.2.2", "Strength reduction factor"))
            .note("Between the two φ, the sheet follows the strain in the farthest bar."),
        own("phi_t", "phit", "φ, tension", g, "", Dim::Ratio)
            .help("Where the steel yields well before the concrete crushes.")
            .example("0.9.")
            .code(aci("Table 21.2.2", "Strength reduction factor")),
        own("cap", "cap", "Axial cap, part of Po", g, "", Dim::Ratio)
            .help("No column is loaded exactly on its axis. The cap stands for that.")
            .example("0.80 with ties, 0.85 with a spiral.")
            .code(aci("Table 22.4.2.1", "Maximum axial strength")),
        own("phi_v", "phiv", "φ, shear", g, "", Dim::Ratio)
            .help("On Vc + Vs.")
            .example("0.75. 0.6 where 21.2.4 asks for it in earthquake design.")
            .code(aci("Table 21.2.1", "Strength reduction factors"))
            .code(aci("21.2.4", "Shear factor for earthquake effects")),
        own("beta1", "beta1", "Stress block β1", g, "", Dim::Ratio)
            .help("Depth of the stress block over the depth to the neutral axis.")
            .example("0.85 to 4,000 psi, 0.80 at 5,000 psi.")
            .code(aci("Table 22.2.2.4.3", "Values of β1")),
        own("d_h", "dh", "Shear depth d / h", g, "", Dim::Ratio)
            .help("The depth that carries shear, as a part of h or of the diameter.")
            .example("0.8 for a round column.")
            .code(aci("22.5.2.2", "Round sections in shear")),
    ]
}

fn slenderness() -> Vec<InputSpec> {
    let g = "slender";
    vec![
        own("r_h", "rh", "Radius of gyration r / h", g, "", Dim::Ratio)
            .help("Turns the length into a slenderness: kℓu / r.")
            .example("0.289 is √(I/A) of a plain rectangle.")
            .code(aci("6.2.5.2", "Radius of gyration"))
            .note("Used on both axes."),
        own("limit", "limit", "Slenderness neglected to kℓu/r of", g, "", Dim::Ratio)
            .help("Below this the end moments are not magnified.")
            .example("0 magnifies every column. 22 is the sway limit.")
            .code(aci("6.2.5.1", "Slenderness effects may be neglected"))
            .note("Blank: worked for each combination from its own M1/M2. The grey value is the governing combination's. A value you type is used for all."),
        own("limit_weak", "limitw", "The same, weak axis", g, "", Dim::Ratio)
            .when(shape_is("rect"))
            .help("Only the minimum moment acts on this axis, so it is taken as single curvature.")
            .example("22.")
            .code(aci("6.2.5.1", "Slenderness effects may be neglected")),
        own("klu_max", "klumax", "Most kℓu/r this sheet covers", g, "", Dim::Ratio)
            .help("A column over this fails here, because it needs a second-order analysis.")
            .example("100.")
            .basis("The limit of the moment magnifier in older ACI 318 editions, kept as this sheet's own.")
            .code(aci("6.2.6", "Second-order analysis for very slender columns")),
        own("ei", "Kei", "Stiffness EI / EcIg", g, "", Dim::Ratio)
            .help("What cracking leaves of the gross stiffness. EIeff = this × Ec Ig / (1 + βdns).")
            .example("0.4. Higher with much steel: 0.2 + Es*Ise/(Ec*Ig), worked by hand.")
            .code(aci("6.6.4.4.4", "Effective flexural stiffness")),
        own("beta_dns", "bdns", "Sustained load βdns", g, "", Dim::Ratio)
            .help("Factored sustained axial load over the factored axial load. Creep lowers the stiffness with it.")
            .example("0.6, ACI's simple value.")
            .code(aci("6.6.4.4.4", "Effective flexural stiffness"))
            .note("Blank: 1.2 PD / Pu of each combination, 0 in a sway frame."),
        own("cm", "Cm", "Moment factor Cm", g, "", Dim::Ratio)
            .help("Turns unequal end moments into one equal moment.")
            .example("1.0 is always safe.")
            .code(aci("6.6.4.5.3", "Factor Cm"))
            .note("Blank: worked for each combination from M1/M2. Not used in a sway frame."),
        own("phi_k", "phiK", "Stiffness reduction φK", g, "", Dim::Ratio)
            .help("On Pc, in δ = Cm / (1 − Pu / φK Pc).")
            .example("0.75.")
            .code(aci("6.6.4.5.2", "Magnified moment")),
        own("e_min_in", "emin", "Least eccentricity", g, "in", Dim::Length)
            .help("M2 is at least Pu × this in a slender column.")
            .example("0.6 + 0.03*h.")
            .code(aci("6.6.4.5.4", "Minimum factored moment")),
        own("e_min_weak_in", "eminw", "Least eccentricity, weak axis", g, "in", Dim::Length)
            .when(shape_is("rect"))
            .help("The only moment on the weak axis of a slender column.")
            .example("0.6 + 0.03*b.")
            .code(aci("6.6.4.5.4", "Minimum factored moment")),
    ]
}

fn concrete() -> Vec<InputSpec> {
    let g = "concrete";
    vec![
        own("lambda", "lam", "Lightweight factor λ", g, "", Dim::Ratio)
            .help("On √f′c in shear.")
            .example("0.85 for sand-lightweight, 0.75 for all-lightweight concrete.")
            .code(aci("19.2.4", "Lightweight concrete"))
            .picks(&[("Normal", "1.0"), ("Sand-light", "0.85"), ("All-light", "0.75")]),
        own("wc_pcf", "wc", "Unit weight wc", g, "pcf", Dim::UnitWeight)
            .help("For the weight of the column, and for Ec under 135 pcf.")
            .example("150 with its steel, 110 lightweight.")
            .code(aci("19.2.2.1", "Modulus of elasticity")),
        own("ec", "Ec", "Modulus Ec", g, "psi", Dim::Pressure)
            .help("Stiffness of the concrete, for buckling.")
            .example("57000*sqrt(fc) for normalweight concrete.")
            .code(aci("19.2.2.1", "Modulus of elasticity")),
    ]
}

fn limits() -> Vec<InputSpec> {
    let g = "limits";
    vec![
        own("rho_min", "rhomin", "Least steel ratio", g, "", Dim::Ratio)
            .help("Steel over gross area, at least.")
            .example("0.005 for a column larger than its load needs, where 10.3.1.2 allows half the area to be counted.")
            .code(aci("10.6.1.1", "Minimum and maximum longitudinal reinforcement")),
        own("rho_max", "rhomax", "Most steel ratio", g, "", Dim::Ratio)
            .help("Steel over gross area, at most.")
            .example("0.04 where the bars are lapped, so the splice stays under 0.08.")
            .code(aci("10.6.1.1", "Minimum and maximum longitudinal reinforcement")),
        own("bars_min", "nmin", "Fewest bars", g, "", Dim::Ratio)
            .help("Bars the cage must have.")
            .example("4 inside ties, 6 inside a spiral.")
            .code(aci("10.7.3.1", "Minimum number of longitudinal bars")),
        own("clear_in", "clear", "Least clear space between bars", g, "in", Dim::Length)
            .help("So the concrete can flow between them.")
            .example("4/3 of the aggregate size, where that is more than 1.5 in.")
            .code(aci("25.2.3", "Minimum spacing of longitudinal bars in columns")),
        own("s_max_in", "smax", "Largest tie spacing", g, "in", Dim::Length)
            .when(steel_is("ties"))
            .help("So the ties hold the bars from buckling.")
            .example("6 where the project asks for closer ties.")
            .code(aci("25.7.2.1", "Tie spacing"))
            .note("The sizing table spaces its ties by this too."),
        own("pitch_min_in", "pmin", "Least clear spiral pitch", g, "in", Dim::Length)
            .when(steel_is("spiral"))
            .help("Clear space between two turns.")
            .example("1.")
            .code(aci("25.7.3.1", "Spiral pitch")),
        own("pitch_max_in", "pmax", "Most clear spiral pitch", g, "in", Dim::Length)
            .when(steel_is("spiral"))
            .help("Clear space between two turns.")
            .example("3.")
            .code(aci("25.7.3.1", "Spiral pitch")),
        own_inputs::why(g),
    ]
}

/// The checks a value of the engineer's moves.
fn moves(field: &str) -> &'static [&'static str] {
    const PM: &[&str] = &["Axial and bending", "Axial, weak axis"];
    match field {
        "phi_c" | "phi_t" | "cap" | "beta1" | "ec" | "ei" | "beta_dns" | "phi_k" => PM,
        "k_weak" | "lu_weak_ft" => &["Axial, weak axis", "Slenderness kℓu/r"],
        "limit_weak" | "e_min_weak_in" => &["Axial, weak axis"],
        "limit" | "cm" | "e_min_in" => &["Axial and bending"],
        "r_h" | "klu_max" => &["Axial and bending", "Axial, weak axis", "Slenderness kℓu/r"],
        "phi_v" | "lambda" | "legs" | "d_h" => &["Shear"],
        "wc_pcf" => &["Axial and bending", "Axial, weak axis", "Shear"],
        "fyt" => &["Shear", "Ties or spiral"],
        "rho_min" | "rho_max" => &["Steel ratio"],
        "bars_min" | "clear_in" => &["Bars"],
        "s_max_in" | "pitch_min_in" | "pitch_max_in" => &["Ties or spiral"],
        _ => GOVERNING,
    }
}

pub fn schema() -> Schema {
    let mut inputs = Vec::new();
    for card in [length(), section(), reinforcement(), loads(), moments(), sizing(), factors(), slenderness(), concrete(), limits()] {
        inputs.extend(card);
    }
    for i in &mut inputs {
        if let Some(labels) = i.path.strip_prefix("/own/").filter(|f| *f != "why").map(moves) {
            *i = i.clone().drives(labels);
        }
    }
    let gravity = &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr")];
    let all = &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")];
    Schema {
        one_picture: None,
        named_cells: Vec::new(),
        loads: vec![
            LoadList::new("/areas", "Tributary areas", "psf", gravity),
            LoadList::new("/axial", "Point loads", "lb", all),
            LoadList::new("/moments", "End moments", "ft·lb", all),
        ],
        groups: vec![
            Group::new("length", "Length and frame").view("length").note(
                "ℓu is the clear height between floors or beams. Braced (nonsway) frames use k = 1.0 conservatively. From drafting, the height follows the column.",
            ),
            Group::new("section", "Section").view("section").note(
                "For a rectangle, h is the side the entered moments bend (strong axis) and b the other. f′c links to the project; the office minimum is 2,500 psi.",
            ),
            Group::new("bars", "Bars and ties").view("section").note("Bars are counted per face, corners included. fy links to the project."),
            Group::new("loads", "Axial loads").view("loads").report("interaction").note(
                "Loads from the beam, floor or column above come along the force flow when it is linked in drafting. Add tributary areas (psf × width × length) or point loads in lb. The interaction diagram is with the results.",
            ),
            Group::new("moments", "End moments").view("moments").report("elevation").note(
                "Unfactored end moments by case, ft·lb: x = 0 is the bottom, any other x the top. Single curvature (moments bending the column one way) is the severe case.",
            ),
            Group::new("optimizer", "Optimizer").view("section").note(
                "The optimizer tries square (or round) sections from the smallest side up, each with the least steel that passes, and stops at the first that works. Use puts a row of the table on the sheet; Option adds one to the results and the print.",
            ),
            Group::new("factors", "Strength factors").folded().note("A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back."),
            Group::new("slender", "Slenderness factors").folded().note("How the sheet magnifies the end moments of a slender column."),
            Group::new("concrete", "Concrete properties").folded().note("Worked from f′c and the unit weight until you type your own."),
            Group::new("limits", "Code limits").folded().note("The limits the checks hold the column to. A blank box shows the code's."),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}
