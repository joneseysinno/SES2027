//! Every input of the roof framing sheet, one card for each category, the
//! ones changed most at the top. A blank box shows what the sheet uses.

use serde_json::{Value, json};
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::units::Dim;
use ses_hardware::roof::{girder_ties, ties};

use crate::own_inputs::{self, SECTION, STOCK, nds};

/// Every check the sheet can report, in the order it reports them.
pub const GOVERNING: &[&str] = &[
    "Bearing on the plate",
    "Uplift tie",
    "Rafter bending",
    "Shear at the birdsmouth",
    "Shear at the top",
    "Rafter live deflection",
    "Rafter total deflection",
    "Birdsmouth depth",
    "Rafter tail",
    "Rafter bending in uplift",
    "Slenderness in uplift",
    "Hanger, down",
    "Hanger, uplift",
    "Ledger nails, down",
    "Ledger nails, uplift",
    "Ledger depth",
    "Ridge beam",
];

const BENDS: &[&str] = &["Rafter bending", "Rafter tail", "Rafter bending in uplift", "Slenderness in uplift"];
const SAGS: &[&str] = &["Rafter live deflection", "Rafter total deflection"];
const SHEARS: &[&str] = &["Shear at the birdsmouth", "Shear at the top"];
const TIES: &[&str] = &["Uplift tie", "Rafter bending in uplift", "Hanger, uplift", "Ledger nails, uplift"];
const LEDGER: &[&str] = &["Ledger nails, down", "Ledger nails, uplift", "Ledger depth"];

fn asce(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("asce-7-22", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn blank(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::optional(dim, unit)).drives(GOVERNING)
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

fn sized() -> When {
    kind_is(&["rafter", "jack"]).and(When::is("/by_maker", &[json!(false)]))
}

fn frame() -> Vec<InputSpec> {
    let g = "frame";
    vec![
        choice("/kind", "Member", g, &[("truss", "Truss, wall to wall"), ("girder", "Girder truss"), ("rafter", "Rafter and ridge beam"), ("jack", "Jack on a ledger (porch)")])
            .help("What this sheet works out. Trusses get reactions, bearing and ties: the truss itself is its manufacturer's design. Rafters, ridge beams and ledgers are sized here.")
            .example("Jack on a ledger for a porch roof that leans on the house wall.")
            .basis("The framing plan."),
        num("/span_ft", "Span between bearings, on the plan", g, "ft", Dim::Length)
            .symbol("L")
            .sketch("span")
            .help("Level distance from bearing to bearing: wall to wall, wall to ridge, or eave beam to ledger. For a girder, its own span.")
            .example("38 for trusses across a 38 ft great room.")
            .code(nds("3.2.1", "Span of bending members")),
        num("/overhang_ft", "Overhang, low or left end", g, "ft", Dim::Length)
            .symbol("a")
            .sketch("over0")
            .help("Level distance from the bearing to the fascia. On a girder's sheet it is the tail of the trusses it carries, at their far end.")
            .example("1 for a 12 in eave.")
            .basis("The roof plan."),
        num("/overhang_right_ft", "Overhang, right end", g, "ft", Dim::Length)
            .sketch("over1")
            .help("The same at the other wall.")
            .example("1 for a 12 in eave. 0 where the truss stops at a beam.")
            .basis("The roof plan.")
            .when(kind_is(&["truss"])),
        num("/slope_in12", "Slope, rise in 12", g, "", Dim::Ratio)
            .sketch("slope")
            .help("Inches up for each 12 in level.")
            .example("6 for a 6:12 roof.")
            .basis("The elevations."),
        num("/spacing_in", "Spacing", g, "in", Dim::Length)
            .symbol("s")
            .help("Center to center.")
            .example("24 for trusses, 16 or 24 for rafters.")
            .code(nds("4.3.9", "Repetitive member factor"))
            .picks(&[("12", "12"), ("16", "16"), ("24", "24")]),
        num("/carried_ft", "Span of the trusses it carries", g, "ft", Dim::Length)
            .help("The girder holds the end of each of these. It also carries half a space of roof on its other side.")
            .example("34 for a girder at the end of 34 ft trusses.")
            .basis("The framing plan.")
            .when(kind_is(&["girder"])),
        num("/plies", "Plies", g, "", Dim::Ratio)
            .help("Trusses side by side acting as one. Sets the bearing width and which girder tiedown fits.")
            .example("2 for a common girder. The truss maker decides.")
            .basis("The truss submittal.")
            .when(kind_is(&["truss", "girder"])),
        toggle("/by_maker", "The jacks are manufactured trusses", g)
            .help("Then the jack is its maker's design and only the ledger, the tie and the reactions are worked out.")
            .example("On for jack trusses. Off for 2x jacks cut on site.")
            .basis("The framing plan.")
            .when(kind_is(&["jack"])),
    ]
}

fn gravity() -> Vec<InputSpec> {
    let g = "gravity";
    vec![
        num("/dead_psf", "Roof dead load", g, "psf", Dim::Pressure)
            .symbol("D")
            .help("Roofing, sheathing, framing, insulation and ceiling.")
            .example("15 for shingles on trusses with a gypsum ceiling.")
            .code(asce("3.1", "Dead loads")),
        choice("/dead_on", "Dead load is measured on", g, &[("slope", "The roof surface"), ("plan", "The plan")])
            .help("On the roof surface it is divided by cosθ, because a steep roof has more surface over each foot of plan.")
            .example("The roof surface for a build-up of materials. The plan for a truss designer's TCDL + BCDL.")
            .code(asce("3.1", "Dead loads")),
        num("/roof_live_psf", "Roof live load", g, "psf", Dim::Pressure)
            .symbol("Lr")
            .help("On the plan. Not reduced here for area or slope.")
            .example("20 for an ordinary roof.")
            .code(asce("4.8.2", "Ordinary roofs, awnings and canopies")),
        num("/snow_psf", "Balanced roof snow", g, "psf", Dim::Pressure)
            .symbol("ps")
            .help("Sloped roof snow on the plan. Under ASCE 7-22 it is at strength level and combinations take 0.7 of it.")
            .example("53.8 = 0.7 × 1.0 × 1.2 × 64 for pg = 64 psf.")
            .note("Do not type an ASCE 7-16 snow load into an ASCE 7-22 sheet: it is about 1.6 times too small.")
            .code(asce("7.4", "Sloped roof snow loads")),
        num("/attic_dead_psf", "Attic or ceiling dead load", g, "psf", Dim::Pressure)
            .help("On the bottom chord or the attic floor, where it is not in the roof dead load already.")
            .example("10 for the floor and ceiling of an attic truss room.")
            .code(asce("3.1", "Dead loads")),
        blank("/attic_live_psf", "Attic live load", g, "psf", Dim::Pressure)
            .symbol("La")
            .help("Blank: 10 for a truss or girder (attic with no storage), 0 for a rafter or jack.")
            .example("30 for a bedroom in an attic truss, 20 for storage, 40 for other rooms.")
            .code(asce("Table 4.3-1", "Minimum uniformly distributed live loads")),
        num("/attic_from_ft", "Attic loads from", g, "ft", Dim::Length)
            .help("From the left bearing.")
            .example("7 for a 13 ft room in the middle of a 27 ft attic truss.")
            .basis("The section."),
        blank("/attic_to_ft", "Attic loads to", g, "ft", Dim::Length)
            .help("Blank: the whole span.")
            .example("20 for a 13 ft room that starts at 7 ft.")
            .basis("The section."),
    ]
}

fn wind() -> Vec<InputSpec> {
    let g = "wind";
    vec![
        num("/wind_up_psf", "Wind uplift on the roof", g, "psf", Dim::Pressure)
            .symbol("p")
            .help("Components and cladding pressure at strength level, with internal pressure, for the member's own area (span × the larger of spacing and span/3). Either sign means up.")
            .example("25 for a 38 ft truss at 115 mph, Exposure C.")
            .note("A member with more than 700 ft² of area may use the main wind force pressures.")
            .code(asce("Eq. 30.3-1", "Design wind pressure, components and cladding")),
        blank("/wind_up_overhang_psf", "Wind uplift on the overhang", g, "psf", Dim::Pressure)
            .help("Suction on top and push from below. Blank: the same as the roof.")
            .example("40 at the eaves of an Exposure C house.")
            .code(asce("30", "Wind loads: components and cladding")),
        blank("/wind_corner_psf", "Wind uplift at a roof corner", g, "psf", Dim::Pressure)
            .help("The corner zone (zone 3), put on the whole member. Every tie on the sheet is then good for a corner. Blank: corners are not checked, and the sheet says so.")
            .example("34 where the roof away from the corners has 29.")
            .code(asce("30", "Wind loads: components and cladding")),
        blank("/wind_corner_overhang_psf", "Wind uplift on the overhang at a corner", g, "psf", Dim::Pressure)
            .help("Blank: the larger of the corner's roof uplift and the overhang's away from corners.")
            .example("85 where the overhang away from the corners has 75.")
            .code(asce("30", "Wind loads: components and cladding"))
            .when(When::is_not("/wind_corner_psf", &[Value::Null])),
        blank("/wind_down_psf", "Wind downward", g, "psf", Dim::Pressure)
            .help("Strength level. Blank: 16, the least the code allows for components and cladding.")
            .example("20 on a steep windward slope.")
            .code(asce("30", "Wind loads: components and cladding")),
        blank("/dead_uplift_psf", "Dead load that resists uplift", g, "psf", Dim::Pressure)
            .help("The least dead load that is sure to be there, used with the 0.6D combination. Blank: the roof dead load. Overbuild and attic dead are never counted.")
            .example("10 where the roof dead load carries an allowance for future roofing.")
            .code(asce("2.4.1", "Basic combinations")),
        num("/lateral_along_lb", "Tie load along the wall", g, "lb", Dim::Force)
            .symbol("F1")
            .help("ASD load each tie passes along the plate, when the ties are the shear path. 0 where blocking and clips take it.")
            .example("60 where each truss passes 30 plf of diaphragm shear.")
            .basis("The diaphragm sheet.")
            .drives(&["Uplift tie"]),
        num("/lateral_across_lb", "Tie load across the wall", g, "lb", Dim::Force)
            .symbol("F2")
            .help("ASD wind push on the top of the wall that comes to each tie.")
            .example("90 for a 9 ft wall at 20 psf strength level: 0.6 × 20 × 4.5 × 2 is 108.")
            .basis("The stud sheet's top reaction times the spacing.")
            .drives(&["Uplift tie"]),
    ]
}

fn snow() -> Vec<InputSpec> {
    let g = "snow";
    let gable = || kind_is(&["truss", "girder", "rafter"]);
    let unbalanced = || gable().and(When::is("/unbalanced", &[json!(true)]));
    let step = || When::is_not("/step_at", &[json!("none")]);
    vec![
        toggle("/unbalanced", "Check unbalanced snow", g)
            .help("Wind moves snow from one side of a gable to the other. Applies from 1/2 to 7 on 12; outside that the sheet leaves it out.")
            .example("On for a 6:12 gable.")
            .code(asce("7.6.1", "Unbalanced snow loads for hip and gable roofs"))
            .when(gable()),
        blank("/lee_psf", "Leeward side snow", g, "psf", Dim::Pressure)
            .help("Before the surcharge. Blank: the balanced snow.")
            .example("pg itself for a roof up to 20 ft from eave to ridge with simple rafters.")
            .code(asce("7.6.1", "Unbalanced snow loads for hip and gable roofs"))
            .when(unbalanced()),
        blank("/windward_psf", "Windward side snow", g, "psf", Dim::Pressure)
            .help("Blank: 0.3 of the balanced snow.")
            .example("0 with pg on the leeward side, for a narrow roof.")
            .code(asce("7.6.1", "Unbalanced snow loads for hip and gable roofs"))
            .when(unbalanced()),
        blank("/surcharge_psf", "Leeward surcharge", g, "psf", Dim::Pressure)
            .help("hd γ / √S, on top of the leeward snow, next to the ridge. Blank takes the project's, where it has one roof that gives it; a gable does not pass without one.")
            .example("28 from the snow criteria sheet.")
            .code(asce("7.6.1", "Unbalanced snow loads for hip and gable roofs"))
            .when(unbalanced()),
        blank("/surcharge_ft", "Surcharge width from the ridge", g, "ft", Dim::Length)
            .help("8/3 hd √S, measured level from the ridge.")
            .example("7 from the snow criteria sheet.")
            .code(asce("7.6.1", "Unbalanced snow loads for hip and gable roofs"))
            .when(unbalanced()),
        choice("/step_at", "Higher roof or wall at", g, &[("none", "No roof step"), ("low", "The left or low end"), ("high", "The right or high end"), ("beside", "Beside it, along its whole length")])
            .help("Where this roof meets a higher one. Snow drifts and slides there. The high end of a jack is its ledger. Beside: the member runs along the step, so its whole length is in the drift.")
            .example("The right or high end for a porch against the house wall.")
            .code(asce("7.7.1", "Lower roof of a structure")),
        num("/drift_psf", "Drift, at the step", g, "psf", Dim::Pressure)
            .symbol("pd")
            .help("Highest surcharge, at the wall, on top of the balanced snow. It falls to nothing over the drift width.")
            .example("70 from the snow criteria sheet.")
            .code(asce("7.7.1", "Lower roof of a structure"))
            .when(step()),
        num("/drift_ft", "Drift width", g, "ft", Dim::Length)
            .symbol("w")
            .help("From the step to where the drift ends. A drift wider than the roof is cut off, not squeezed.")
            .example("12 from the snow criteria sheet.")
            .code(asce("7.7.1", "Lower roof of a structure"))
            .when(step()),
        num("/sliding_psf", "Sliding snow", g, "psf", Dim::Pressure)
            .help("From a higher roof that slopes toward this one. Checked with the balanced snow, not with the drift.")
            .example("0.4 pf W / 15 = 27 for pf = 54 psf and W = 19 ft.")
            .code(asce("7.9", "Sliding snow"))
            .when(step()),
        num("/sliding_ft", "Sliding snow width", g, "ft", Dim::Length)
            .help("Spread over 15 ft from the upper eave, or the lower roof when it is narrower.")
            .example("15.")
            .code(asce("7.9", "Sliding snow"))
            .when(step()),
        num("/beside_ft", "Step to this member", g, "ft", Dim::Length)
            .help("Level, from the wall of the step to the middle of this member. The sheet takes the mean drift over the strip the member carries.")
            .example("2 for the first truss off the wall at 24 in spacing.")
            .code(asce("7.7.1", "Lower roof of a structure"))
            .when(When::is("/step_at", &[json!("beside")])),
        num("/ice_psf", "Ice on the eaves", g, "psf", Dim::Pressure)
            .help("2 pf on the overhang of a heated roof that is not ventilated (Ct under 1.1). 0 where it does not apply.")
            .example("0 for a cold, ventilated attic. 90 for pf = 45 psf on an unvented roof.")
            .code(asce("7.4.5", "Ice dams and icicles along eaves")),
    ]
}

fn overbuild() -> Vec<InputSpec> {
    let g = "overbuild";
    vec![
        num("/overbuild_psf", "Overbuild dead load", g, "psf", Dim::Pressure)
            .help("A roof framed on top of this one, to make a valley: its framing, sheathing and roofing.")
            .example("7 for 2x4 overbuild at 24 in with sheathing and shingles.")
            .code(asce("3.1", "Dead loads")),
        num("/overbuild_from_ft", "Overbuild from", g, "ft", Dim::Length)
            .help("From the left bearing.")
            .example("10 where the valley starts 10 ft in.")
            .basis("The roof plan."),
        blank("/overbuild_to_ft", "Overbuild to", g, "ft", Dim::Length)
            .help("Blank: the end of the roof.")
            .example("28.")
            .basis("The roof plan."),
    ]
}

fn wall() -> Vec<InputSpec> {
    let g = "wall";
    let one = ties().iter().map(|t| (t.model.as_str(), format!("{}, {}", t.model, t.wall_fasteners)));
    let many = girder_ties().iter().map(|t| (t.model.as_str(), format!("{}, {} plies", t.model, t.plies)));
    let list: Vec<(&str, String)> = std::iter::once(("auto", "The lightest that holds".to_string())).chain(one).chain(many).collect();
    let list: Vec<(&str, &str)> = list.iter().map(|(a, b)| (*a, b.as_str())).collect();
    let catalog = "Simpson Strong-Tie catalog C-C-2026, pp. 300 and 307. No engineer has checked the typed values against the printed page yet.";
    vec![
        choice("/tie", "Uplift tie", g, &list)
            .help("The sheet takes the lightest tie that holds the net uplift, or the one you pick. A girder of two plies or more uses a girder tiedown.")
            .example("H2.5A on every truss.")
            .basis(catalog)
            .drives(&["Uplift tie"]),
        num("/ties_each", "Ties on each member", g, "", Dim::Ratio)
            .help("At each bearing.")
            .example("2 where one is not enough.")
            .basis("The detail.")
            .drives(&["Uplift tie"]),
        choice("/plate_species", "Plate species", g, &ses_wood::lumber::species_choices())
            .help("The wood the member sits on. Sets the bearing stress, the ties' column and the ledger's studs.")
            .example("Spruce-Pine-Fir for most plates and studs.")
            .code(nds("Table 4A", "Dimension lumber")),
        num("/seat_in", "Bearing length", g, "in", Dim::Length)
            .symbol("lb")
            .help("Along the member, on the plate or beam.")
            .example("3.5 on a 2x4 wall, 5.5 on a 2x6 wall.")
            .code(nds("3.10.2", "Bearing perpendicular to grain"))
            .drives(&["Bearing on the plate"])
            .picks(&[("2x4 wall", "3.5"), ("2x6 wall", "5.5")]),
    ]
}

fn member() -> Vec<InputSpec> {
    let g = "member";
    vec![
        choice("/nominal", "Size", g, &[("N2x4", "2x4"), ("N2x6", "2x6"), ("N2x8", "2x8"), ("N2x10", "2x10"), ("N2x12", "2x12")])
            .help("The size you kept. Until then the sheet follows the smallest one that passes.")
            .example("2x10 for a 14 ft rafter in snow country.")
            .code(nds("Table 1B", "Section properties of standard dressed lumber"))
            .when(sized().and(When::is("/kept", &[json!(true)]))),
        crate::wood_from(g).when(kind_is(&["rafter", "jack"])),
        choice("/species", "Species", g, &ses_wood::lumber::species_choices())
            .help("Picks the row of the NDS Supplement table.")
            .example("Douglas Fir-Larch for most rafters in the West.")
            .code(nds("Table 4A", "Dimension lumber"))
            .when(kind_is(&["rafter", "jack"])),
        choice("/grade", "Grade", g, &ses_wood::lumber::grade_choices())
            .help("Construction, Standard and Utility are 4 in wide only.")
            .example("No.2.")
            .code(nds("Table 4A", "Dimension lumber"))
            .when(kind_is(&["rafter", "jack"])),
        num("/cut_in", "Birdsmouth seat cut", g, "in", Dim::Length)
            .sketch("cut")
            .help("Level length of the cut over the wall. Its depth square to the rafter is this times sinθ, and may be a quarter of the rafter at most.")
            .example("3.5 for a full 2x4 plate.")
            .code(nds("4.4.3", "Notches"))
            .drives(&["Shear at the birdsmouth", "Birdsmouth depth", "Rafter tail"])
            .when(sized()),
        num("/live_limit", "Live deflection limit, L over", g, "", Dim::Ratio)
            .help("For snow or roof live load, on the sloped length. Also used for the ridge beam.")
            .example("240 for a ceiling that is not plaster, 360 for plaster, 180 with no ceiling.")
            .code(ClauseRef::new("ibc-2024", "Table 1604.3", "Deflection limits"))
            .drives(SAGS)
            .when(sized()),
        num("/total_limit", "Total deflection limit, L over", g, "", Dim::Ratio)
            .help("For dead load with snow or roof live load.")
            .example("180 for a ceiling that is not plaster, 240 for plaster, 120 with no ceiling.")
            .code(ClauseRef::new("ibc-2024", "Table 1604.3", "Deflection limits"))
            .drives(SAGS)
            .when(sized()),
    ]
}

fn ridge() -> Vec<InputSpec> {
    let g = "ridge";
    let on = &["Ridge beam"][..];
    vec![
        num("/ridge_span_ft", "Ridge beam span", g, "ft", Dim::Length)
            .help("Between the posts that hold the ridge beam up.")
            .example("14 between a gable wall post and an inside post.")
            .code(nds("3.2.1", "Span of bending members"))
            .drives(on),
        toggle("/ridge_both_sides", "Rafters on both sides", g)
            .help("Both sides are taken as the same span.")
            .example("On for a gable. Off for a shed roof on a high beam.")
            .basis("The framing plan.")
            .drives(on),
        choice("/ridge_family", "Ridge beam material", g, &[("auto", "First that works: 2x, LVL, glulam"), ("sawn", "Built-up 2x"), ("scl", "LVL"), ("glulam", "Glulam")])
            .help("The sheet picks the lightest section of the material that passes.")
            .example("LVL to match the headers.")
            .basis("The engineer's choice.")
            .drives(on),
        num("/ridge_seat_in", "Ridge beam bearing length", g, "in", Dim::Length)
            .help("On the post at each end.")
            .example("5.5 on a 6x6 post.")
            .code(nds("3.10.2", "Bearing perpendicular to grain"))
            .drives(on),
        num("/ridge_max_depth_in", "Deepest ridge beam", g, "in", Dim::Length)
            .help("0: any depth.")
            .example("11.875 to stay above the ceiling.")
            .basis("The section.")
            .drives(on),
    ]
}

fn ledger() -> Vec<InputSpec> {
    let g = "ledger";
    vec![
        choice("/ledger_nail", "Ledger nail", g, &[("16d common", "16d common, 0.162 × 3 1/2"), ("12d common", "12d common, 0.148 × 3 1/4"), ("10d common", "10d common, 0.148 × 3")])
            .help("Through the ledger and the wall sheathing into each stud. For a structural screw, enter its value under Load duration and factors.")
            .example("16d common.")
            .code(nds("12.3", "Lateral design values"))
            .drives(LEDGER),
        num("/stud_spacing_in", "Stud spacing", g, "in", Dim::Length)
            .help("The ledger is fastened at every stud.")
            .example("16.")
            .basis("The wall framing.")
            .drives(LEDGER)
            .picks(&[("16", "16"), ("24", "24")]),
        num("/ledger_gap_in", "Sheathing behind the ledger", g, "in", Dim::Length)
            .help("It takes length from the nail in the stud and is not counted as wood that bears.")
            .example("0.4375 for 7/16 in OSB.")
            .code(nds("12.3", "Lateral design values"))
            .drives(LEDGER),
        blank("/nails_per_stud", "Nails in each stud", g, "", Dim::Ratio)
            .help("Blank: as many as the load needs, two at least.")
            .example("4 in a 2x10 ledger.")
            .code(nds("Table 11.3.1", "Applicability of adjustment factors for connections"))
            .drives(LEDGER),
        num("/heel_in", "Depth of the jack truss at the wall", g, "in", Dim::Length)
            .help("The ledger is at least this deep. For a 2x jack the sheet uses its plumb cut, d / cosθ.")
            .example("7.25.")
            .basis("The truss submittal.")
            .drives(&["Ledger depth"])
            .when(When::is("/by_maker", &[json!(true)])),
    ]
}

fn factors() -> Vec<InputSpec> {
    let g = "factors";
    let f = |field: &str, symbol: &str, label: &str| own(field, symbol, label, g, "", Dim::Ratio);
    let psi = |field: &str, symbol: &str, label: &str| own(field, symbol, label, g, "psi", Dim::Pressure).code(nds("Table 4A", "Dimension lumber"));
    let lb = |field: &str, symbol: &str, label: &str| own(field, symbol, label, g, "lb", Dim::Force).basis("The maker's catalog or evaluation report.");
    let mut out: Vec<InputSpec> = own_inputs::duration(g).into_iter().map(|c| c.drives(GOVERNING)).collect();
    out.extend([
        f("cd_wind", "CDw", "CD, wind").help("For every combination with wind.").example("1.6 for ten minutes.").code(nds("Table 2.3.2", "Frequently used load duration factors")),
        psi("fc_perp", "Fcp", "Bearing Fc⊥ at the plate").help("Blank: No.2 of the plate species.").example("425 for SPF, 625 for DF-L.").drives(&["Bearing on the plate"]),
        lb("tie_up_lb", "Tup", "Uplift of one tie").help("Replaces the catalog value of the tie on the sheet.").example("260 for an H2.5A on a 2x4 bottom chord with 1 1/2 in nails.").drives(&["Uplift tie"]),
        psi("fb", "Fb", "Bending Fb").help("Before any factor.").example("900 for DF-L No.2.").note(STOCK).drives(BENDS).when(sized()),
        psi("fv", "Fv", "Shear Fv").help("Before any factor.").example("180 for DF-L.").note(STOCK).drives(SHEARS).when(sized()),
        psi("e", "E", "Modulus E").help("For deflection.").example("1,600,000 for DF-L No.2.").note(STOCK).drives(SAGS).when(sized()),
        psi("e_min", "Emin", "Modulus Emin").help("For the bottom edge buckling in uplift.").example("580,000 for DF-L No.2.").note(STOCK).drives(&["Rafter bending in uplift"]).when(sized()),
        f("cf", "CF", "Size factor CF, Fb").help("Blank: from the supplement for this size.").example("1.1 for a 2x10.").code(nds("4.3.6", "Size factor")).note(SECTION).drives(BENDS).when(sized()),
        f("cr", "Cr", "Repetitive factor Cr").help("Blank: 1.15 at 24 in or less, 1.0 when wider.").example("1.0 for one rafter alone.").code(nds("4.3.9", "Repetitive member factor")).drives(BENDS).when(sized()),
        own("lu_up_ft", "luu", "Bottom edge unbraced length in uplift", g, "ft", Dim::Length)
            .help("Along the slope. Net uplift puts the bottom edge in compression. Blank: the whole rafter. 0 with a gypsum ceiling on it.")
            .example("4 with blocking every 4 ft.")
            .code(nds("Table 3.3.3", "Effective length for bending members"))
            .drives(&["Rafter bending in uplift", "Slenderness in uplift"])
            .when(sized()),
        lb("hanger_down_lb", "Hdn", "Rafter hanger, download").help("Replaces the catalog value at every load duration.").example("1,340 for an LRU28Z in snow.").note(SECTION).drives(&["Hanger, down"]).when(sized()),
        lb("hanger_up_lb", "Hup", "Rafter hanger, uplift").help("Replaces the catalog value.").example("810 for an LRU28Z.").note(SECTION).drives(&["Hanger, uplift"]).when(sized()),
        lb("nail_z_lb", "Zn", "Ledger fastener, lateral value")
            .help("At CD = 1. Blank: the nail's yield equations. Enter a structural screw's value here.")
            .example("405 for a 5 in SDWS22 in DF-L (confirm in the maker's report).")
            .drives(LEDGER)
            .when(kind_is(&["jack"])),
        own_inputs::why(g),
    ]);
    out
}

pub fn schema() -> Schema {
    let mut inputs = frame();
    for more in [gravity(), wind(), wall(), member(), ridge(), ledger(), snow(), overbuild(), factors()] {
        inputs.extend(more);
    }
    for i in &mut inputs {
        if matches!(i.path.as_str(), "/wind_up_psf" | "/wind_up_overhang_psf" | "/wind_corner_psf" | "/wind_corner_overhang_psf" | "/dead_uplift_psf") {
            *i = i.clone().drives(TIES);
        }
    }
    Schema {
        one_picture: None,
        named_cells: vec![],
        loads: vec![],
        groups: vec![
            Group::new("frame", "Member and span").view("frame").note(
                "One sheet for each kind of member on the roof plan. Lengths are level, not along the slope.",
            ),
            Group::new("gravity", "Dead, live and snow").view("gravity").note(
                "Snow, drift and roof live load come from the project's criteria when they are linked. Reactions go on to the beam or stud sheets by case, unfactored.",
            ),
            Group::new("wind", "Wind and uplift").view("uplift").note(
                "Net uplift is 0.6 of the wind less 0.6 of the dead load. The wind sheet gives the pressure.",
            ),
            Group::new("wall", "Bearing and tie").view("wall"),
            Group::new("member", "Rafter").view("section").when(sized()).note(
                "The table below lists the smallest size that passes at each spacing. Use puts one on the sheet.",
            ),
            Group::new("ridge", "Ridge beam").view("ridge").when(kind_is(&["rafter"])).note(
                "The ridge beam holds up the top of every rafter, so the walls are not pushed out. Its loads are the rafters' top reactions.",
            ),
            Group::new("ledger", "Ledger").view("ledger").when(kind_is(&["jack"])),
            Group::new("snow", "Unbalanced snow, drift and sliding").view("snow"),
            Group::new("overbuild", "Overbuild").folded(),
            Group::new("factors", "Load duration, factors and maker's values").folded(),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}
