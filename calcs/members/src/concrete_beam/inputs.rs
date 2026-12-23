//! Every input of the concrete beam and lintel, one card for each category,
//! the ones changed most at the top (ADR 0138). What the check assumes is a
//! blank box that shows the value in use; typing in it replaces that value.

use serde_json::json;
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, NamedCell, Schema, When};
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

const BARS: &[(&str, &str)] =
    &[("N3", "#3"), ("N4", "#4"), ("N5", "#5"), ("N6", "#6"), ("N7", "#7"), ("N8", "#8"), ("N9", "#9"), ("N10", "#10"), ("N11", "#11")];

const TMS: &str = "TMS 402 5.2.1.1, masonry over an opening.";

fn span() -> Vec<InputSpec> {
    let g = "span";
    vec![
        num("/span_ft", "Span", g, "ft", Dim::Length)
            .symbol("L")
            .sketch("span")
            .help("Centre to centre of the supports. For a lintel, the clear opening plus one bearing length.")
            .example("9'4\" for a 9 ft opening with 4 in. bearing each end.")
            .code(aci("9.4.3.2", "Critical section for shear"))
            .code(aci("9.9.1.1", "Deep beams")),
        toggle("/lintel", "Lintel", g)
            .help("Opens the lintel card: bearing, the wall above, and arching.")
            .example("Yes over a window in a masonry or concrete wall. No for a floor or grade beam.")
            .basis(TMS),
    ]
}

fn section() -> Vec<InputSpec> {
    let g = "section";
    vec![
        num("/b_in", "Width b", g, "in", Dim::Length)
            .symbol("b")
            .sketch("b")
            .help("Width of the compression face and of the web.")
            .example("7.625 for a lintel in an 8 in. block wall.")
            .code(aci("22.2.2.4.1", "Equivalent rectangular stress block")),
        num("/h_in", "Height h", g, "in", Dim::Length)
            .symbol("h")
            .sketch("h")
            .help("Overall depth.")
            .example("L*12/16 as a first size for a simple span.")
            .code(aci("9.9.1.1", "Clear span over h of 4 or less")),
        num("/cover_in", "Clear cover", g, "in", Dim::Length)
            .symbol("cover")
            .help("From the concrete face to the outside of the stirrup.")
            .example("1.5 indoors. 2 exposed to weather with #6 and larger. 3 cast against earth.")
            .code(aci("Table 20.5.1.3.1", "Specified concrete cover"))
            .picks(&[("1.5", "1.5"), ("2", "2"), ("3", "3")]),
        num("/fc", "f′c", g, "psi", Dim::Pressure)
            .symbol("fc")
            .help("Specified compressive strength. Follows the project's concrete when linked.")
            .example("2500 where no special inspection is wanted. 4500 for exposure to deicers.")
            .code(aci("19.2.1.1", "Limits on f′c"))
            .code(aci("19.2.2.1", "Modulus of elasticity"))
            .code(aci("19.2.3.1", "Modulus of rupture"))
            .picks(&[("2500", "2500"), ("3000", "3000"), ("4000", "4000")]),
        own("d_in", "d", "Effective depth d", g, "in", Dim::Length)
            .help("From the compression face to the centroid of the tension bars.")
            .example("h - 4.5 for two layers of bars.")
            .code(aci("20.5.1.3", "Specified concrete cover"))
            .note("The sheet places the bars in one layer. For two, type the depth to the centroid of both and count all the bars."),
    ]
}

fn reinforcement() -> Vec<InputSpec> {
    let g = "bars";
    vec![
        InputSpec::new("/bar", "Tension bar", g, Kind::choice(BARS))
            .help("Size of the bottom bars.")
            .example("#5 for a short lintel, #8 for a long beam.")
            .code(aci("9.6.1.2", "Minimum flexural reinforcement"))
            .code(aci("9.3.3.1", "Net tensile strain"))
            .drives(GOVERNING),
        num("/bar_count", "Number of bars", g, "", Dim::Ratio)
            .symbol("nbars")
            .sketch("tension")
            .help("Bars in tension at midspan.")
            .example("2, one in each stirrup corner, up to what fits with 1 in. or a bar diameter between.")
            .code(aci("Table 21.2.2", "φ from the net tensile strain"))
            .note("The sheet does not check that the bars fit in the width."),
        num("/fy", "fy", g, "psi", Dim::Pressure)
            .symbol("fy")
            .help("Yield strength of the bars. Follows the project's reinforcement when linked.")
            .example("60000 for Grade 60, the usual. 40000 in an old building.")
            .code(aci("Table 20.2.2.4a", "Nonprestressed reinforcement"))
            .code(aci("Table 21.2.2", "εty = fy / Es"))
            .picks(&[("Grade 60", "60000"), ("Grade 40", "40000")]),
        InputSpec::new("/stirrup", "Stirrup", g, Kind::choice(BARS))
            .help("Size of the stirrups. It moves the bars up, so it counts in d.")
            .example("#3 for most house beams.")
            .code(aci("Table 22.5.5.1", "Vc"))
            .drives(GOVERNING),
        num("/stirrup_legs", "Stirrup legs", g, "", Dim::Ratio)
            .symbol("legs")
            .help("Vertical legs that cross a shear crack.")
            .example("2 for a closed or U stirrup.")
            .code(aci("22.5.8.5.3", "Shear from perpendicular stirrups")),
        num("/stirrup_spacing_in", "Stirrup spacing", g, "in", Dim::Length)
            .symbol("s")
            .sketch("s")
            .help("Zero: no stirrups. A beam with h of 10 in. or less may omit Av,min until Vu exceeds φVc.")
            .example("d/2 is the most in ordinary shear.")
            .code(aci("9.6.3.1", "Where Av,min is required"))
            .code(aci("Table 9.6.3.1", "Beams that may omit Av,min"))
            .code(aci("Table 9.6.3.3", "Minimum shear reinforcement"))
            .code(aci("9.7.6.2.2", "Maximum stirrup spacing"))
            .code(aci("22.5.1.2", "Upper limit on Vs")),
        own("fyt", "fyt", "fyt, stirrups", g, "psi", Dim::Pressure)
            .help("Yield strength of the stirrups, where it is not the bars'.")
            .example("40000 for old Grade 40 stirrups with Grade 60 bars.")
            .code(aci("22.5.8.5.3", "Shear from perpendicular stirrups")),
    ]
}

fn loads() -> Vec<InputSpec> {
    vec![
        toggle("/own_weight", "Add the beam's weight", "loads")
            .help("Adds b × h × the unit weight to dead load. No: your dead load already has it.")
            .example("Yes when the loads typed are only what the beam carries.")
            .basis("Statics. The unit weight is on the Concrete properties card.")
            .note("A lintel's weight is always added, on its own card.")
            .when(When::is("/lintel", &[json!(false)])),
    ]
}

fn lintel() -> Vec<InputSpec> {
    let g = "lintel";
    vec![
        num("/bearing_in", "Bearing each end", g, "in", Dim::Length)
            .symbol("bearing")
            .help("Clear span is the centre-to-centre span minus this length.")
            .example("4 is the least for a masonry lintel. 8 is common.")
            .basis("TMS 402 5.2.1.3, bearing length."),
        num("/wall_above_in", "Wall above", g, "in", Dim::Length)
            .symbol("wall_above")
            .sketch("wall")
            .help("Height of masonry over the lintel.")
            .example("L*12/2 + 8 is the least height that can arch.")
            .basis(TMS),
        num("/wall_psf", "Wall weight", g, "psf", Dim::Pressure)
            .symbol("wall_weight")
            .help("Weight of that masonry on its face.")
            .example("84 for a solid grouted 8 in. block wall, 55 grouted at 32 in.")
            .basis("The wall's makeup, ASCE 7 Table C3.1-1."),
        num("/self_weight_plf", "Lintel weight", g, "plf", Dim::LineLoad)
            .symbol("lintel_weight")
            .help("Zero: b × h × the concrete's unit weight.")
            .example("61 for an 8 × 8 in. lintel.")
            .basis("Statics, or the precaster's sheet."),
        toggle("/running_bond", "Running bond", g)
            .help("The units above overlap, so the wall can arch over the opening.")
            .example("No for stack bond.")
            .basis(TMS),
        toggle("/bearing_held", "Bearing held", g)
            .help("The wall at each side holds the lintel's ends in place.")
            .example("No at the end of a wall with little masonry beside the opening.")
            .basis(TMS),
        toggle("/control_joint", "Control joint beside the opening", g)
            .help("A joint here turns arching off.")
            .example("Yes where the joint runs up from the jamb.")
            .basis(TMS),
        toggle("/jambs_take_thrust", "Jambs take the thrust", g)
            .help("An arch pushes sideways. The wall beside the opening has to take that push.")
            .example("No for an opening close to a corner.")
            .basis(TMS),
    ]
}

fn deflection() -> Vec<InputSpec> {
    let g = "deflection";
    vec![
        own("deflection", "defl_limit", "Limit, L over", g, "", Dim::Ratio)
            .help("The most the beam may bend, as a part of its span.")
            .example("480 under a brittle wall or tile. 600 under masonry veneer.")
            .code(aci("Table 24.2.2", "Maximum permissible calculated deflections"))
            .note("The sheet compares the whole service deflection with it, long-term part included.")
            .picks(&[("L/240", "240"), ("L/360", "360"), ("L/480", "480"), ("L/600", "600")]),
        own("xi", "xi", "Time-dependent factor ξ", g, "", Dim::Ratio)
            .help("How much a sustained load's deflection grows with time.")
            .example("1.0 at three months, 1.2 at six, 1.4 at a year, 2.0 at five years or more.")
            .code(aci("24.2.4.1.3", "Time-dependent factor"))
            .picks(&[("3 months", "1.0"), ("1 year", "1.4"), ("5 years", "2.0")]),
        own("rho_prime", "rhop", "Compression steel ratio ρ′", g, "", Dim::Ratio)
            .help("Top bars at midspan over b d. They slow the growth: λΔ = ξ/(1 + 50ρ′).")
            .example("2*0.31/(b*d) for two #5 top bars.")
            .code(aci("24.2.4.1.3", "Time-dependent factor"))
            .note("Used for deflection only. The strength does not count top bars."),
        own("sustained", "sustained", "Part of L, Lr and S that stays", g, "", Dim::Ratio)
            .help("From 0 to 1. This part creeps with the dead load.")
            .example("0.25 for ordinary floors, 1 for storage.")
            .basis("The engineer's judgement of the use.")
            .code(aci("24.2.4.1.3", "Time-dependent factor")),
    ]
}

fn factors() -> Vec<InputSpec> {
    let g = "factors";
    vec![
        own("phi_m", "phi", "φ, moment", g, "", Dim::Ratio)
            .help("On Mn. From the net tensile strain: 0.9 where the steel yields well before the concrete crushes, down to 0.65.")
            .example("0.9 for nearly every beam.")
            .code(aci("Table 21.2.2", "Strength reduction factor from strain")),
        own("phi_v", "phiv", "φ, shear", g, "", Dim::Ratio)
            .help("On Vc + Vs.")
            .example("0.75. 0.6 where 21.2.4 asks for it in earthquake design.")
            .code(aci("Table 21.2.1", "Strength reduction factors"))
            .code(aci("21.2.4", "Shear factor for earthquake effects")),
        own("beta1", "beta1", "Stress block β1", g, "", Dim::Ratio)
            .help("Depth of the stress block over the depth to the neutral axis.")
            .example("0.85 to 4,000 psi, 0.80 at 5,000 psi.")
            .code(aci("Table 22.2.2.4.3", "Values of β1")),
        own("lambda_s", "lambdas", "Size effect λs", g, "", Dim::Ratio)
            .help("Lowers Vc in a deep member with fewer stirrups than Av,min.")
            .example("0.82 at d = 20 in.")
            .code(aci("22.5.5.1.3", "Size effect factor"))
            .note("Not used while the stirrups meet Av,min."),
    ]
}

fn concrete() -> Vec<InputSpec> {
    let g = "concrete";
    vec![
        own("lambda", "lam", "Lightweight factor λ", g, "", Dim::Ratio)
            .help("On √f′c in shear and cracking.")
            .example("0.85 for sand-lightweight, 0.75 for all-lightweight concrete.")
            .code(aci("19.2.4", "Lightweight concrete"))
            .picks(&[("Normal", "1.0"), ("Sand-light", "0.85"), ("All-light", "0.75")]),
        own("wc_pcf", "wc", "Unit weight wc", g, "pcf", Dim::UnitWeight)
            .help("For Ec, and for the weight of the beam or lintel.")
            .example("145 plain, 150 with its steel, 110 lightweight.")
            .code(aci("19.2.2.1", "Modulus of elasticity")),
        own("ec", "Ec", "Modulus Ec", g, "psi", Dim::Pressure)
            .help("Stiffness of the concrete, for deflection.")
            .example("57000*sqrt(fc) for normalweight concrete.")
            .code(aci("19.2.2.1", "Modulus of elasticity")),
        own("fr", "fr", "Modulus of rupture fr", g, "psi", Dim::Pressure)
            .help("The tension at which the concrete cracks. A cracked beam bends much more.")
            .example("5*sqrt(fc) where shrinkage is restrained.")
            .code(aci("19.2.3.1", "Modulus of rupture")),
    ]
}

fn limits() -> Vec<InputSpec> {
    let g = "limits";
    vec![
        own("as_min", "Asmin", "Minimum steel As,min", g, "in²", Dim::Area)
            .help("The least tension steel, so the beam does not fail as it cracks.")
            .example("4/3 of the steel the moment needs, where 9.6.1.3 lets that govern.")
            .code(aci("9.6.1.2", "Minimum flexural reinforcement"))
            .code(aci("9.6.1.3", "Where a third more than needed is enough")),
        own("et_min", "etmin", "Least tensile strain", g, "", Dim::Ratio)
            .help("The steel must stretch at least this much when the concrete crushes.")
            .example("fy/29000000 + 0.003 is 0.00507 for Grade 60, the tension-controlled limit.")
            .code(aci("9.3.3.1", "Net tensile strain in a beam"))
            .note("0.004 is the older rule. ACI 318-19 asks a beam to be tension-controlled: type the example to hold it to that."),
        own("x_in", "xv", "Where shear is taken, x", g, "in", Dim::Length)
            .help("From the centre of the support.")
            .example("0 where a load hangs from the beam near the support, so d may not be taken off.")
            .code(aci("9.4.3.2", "Critical section for shear")),
        own("deep", "deep_at", "Deep beam at ℓn/h of", g, "", Dim::Ratio)
            .help("A beam no longer than this many depths carries load as a tied arch, so bending theory does not apply.")
            .example("4.")
            .code(aci("9.9.1.1", "Deep beams")),
        own_inputs::why(g),
    ]
}

/// The checks a value of the engineer's moves.
fn moves(field: &str) -> &'static [&'static str] {
    match field {
        "phi_m" => &["Flexure"],
        "beta1" => &["Flexure", "Tensile strain"],
        "et_min" => &["Flexure", "Tensile strain"],
        "phi_v" | "lambda_s" | "fyt" | "x_in" => &["Shear"],
        "lambda" => &["Shear", "Deflection"],
        "wc_pcf" => &["Flexure", "Shear", "Deflection"],
        "ec" | "fr" | "deflection" | "xi" | "rho_prime" | "sustained" => &["Deflection"],
        "as_min" => &["Minimum steel"],
        "deep" => &["Deep beam", "Flexure", "Shear"],
        _ => GOVERNING,
    }
}

pub fn schema() -> Schema {
    let mut inputs = Vec::new();
    for card in [span(), section(), reinforcement(), loads(), lintel(), deflection(), factors(), concrete(), limits()] {
        inputs.extend(card);
    }
    for i in &mut inputs {
        if let Some(labels) = i.path.strip_prefix("/own/").filter(|f| *f != "why").map(moves) {
            *i = i.clone().drives(labels);
        }
    }
    Schema {
        one_picture: None,
        named_cells: vec![
            // The names these went by before they had symbols.
            NamedCell::new("bar_count", "/bar_count", "Number of bars", ""),
            NamedCell::new("stirrup_legs", "/stirrup_legs", "Stirrup legs", ""),
        ],
        loads: vec![LoadList::new("/uniform_loads", "Loads", "plf", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr")])],
        groups: vec![
            Group::new("span", "Span")
                .view("elevation")
                .note("Centre to centre. For a lintel this is the clear opening plus one bearing length. Shear is taken at d from the inside face of the bearing."),
            Group::new("section", "Section").view("section").note("Rectangular, with one layer of tension bars."),
            Group::new("bars", "Bars").view("bars").note("One layer of tension bars. Stirrup spacing 0 means no stirrups."),
            Group::new("loads", "Loads").view("loads").report("factored").note(
                "Add a building surface or label a load and type D, L, S, and Lr, in plf. Factored by the governing strength row of the project's ASCE 7 edition (2.3.1), read from the code library.",
            ),
            Group::new("lintel", "Lintel")
                .view("lintel")
                .when(When::is("/lintel", &[json!(true)]))
                .note("Arching needs running bond, bearing held, no control joint beside the opening, jambs that can take the thrust, and masonry at least L/2 + 8 in above the member. The wall load is then the triangle of height L/2, and floor and roof loads are omitted."),
            Group::new("deflection", "Deflection").note("Service load now, plus the growth of the sustained part with time. A blank box shows the value in use."),
            Group::new("factors", "Strength factors").folded().note("A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back."),
            Group::new("concrete", "Concrete properties").folded().note("Worked from f′c and the unit weight until you type your own."),
            Group::new("limits", "Code limits").folded().note("The limits the checks hold the beam to. A blank box shows the code's."),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}
