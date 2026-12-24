//! Every input of the connection sheet. A value the check assumes is a
//! blank box that shows what is used; typing in it replaces it (ADR 0138).

use serde_json::{Value, json};
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind as Field, Schema, When};
use ses_calc::units::Dim;
use ses_wood::connection::{CHECKS, Fastener, fasteners};

use crate::own_inputs::{self, nds};

const MAKER: &str = "Simpson Strong-Tie catalog C-C-2026.";
const DRAWN: &str = "The drawings.";

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Field::number(dim, unit)).drives(CHECKS)
}

fn choice(path: &str, label: &str, group: &str, options: &[(&str, &str)]) -> InputSpec {
    InputSpec::new(path, label, group, Field::choice(options)).drives(CHECKS)
}

fn toggle(path: &str, label: &str, group: &str) -> InputSpec {
    InputSpec::new(path, label, group, Field::Toggle).drives(CHECKS)
}

fn own(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    own_inputs::own(field, symbol, label, group, unit, dim).drives(CHECKS)
}

fn is(path: &str, any: &[&str]) -> When {
    let v: Vec<Value> = any.iter().map(|k| json!(k)).collect();
    When::is(path, &v)
}

fn kind(any: &[&str]) -> When {
    is("/kind", any)
}

fn fasteners_are(any: &[&str]) -> When {
    kind(&["fasteners"]).and(is("/fastener", any))
}

fn sizes(f: Fastener) -> Vec<(&'static str, &'static str)> {
    fasteners::sizes(f).into_iter().map(|s| (s, s)).collect()
}

fn what() -> Vec<InputSpec> {
    let g = "what";
    vec![
        choice(
            "/kind",
            "Connection",
            g,
            &[
                ("fasteners", "Nails, screws or bolts"),
                ("hanger", "Hanger"),
                ("strap", "Strap tie"),
                ("angle", "Framing angle or clip"),
                ("post_base", "Post base"),
                ("post_cap", "Post cap"),
            ],
        )
        .help("What holds the joint. Fasteners are worked out by the NDS; the rest are the maker's tested loads.")
        .example("Hanger for a joist on the side of a beam. Strap tie for a drag across a beam pocket.")
        .basis("The engineer's choice."),
        choice("/fastener", "Fastener", g, &[("nail", "Nails"), ("wood_screw", "Wood screws"), ("lag", "Lag screws"), ("bolt", "Bolts")])
            .help("The sizing list below compares all four.")
            .example("Lag screws for a deck ledger.")
            .code(nds("12.3", "Lateral design values"))
            .when(kind(&["fasteners"])),
        choice("/nail", "Nail", g, &sizes(Fastener::Nail))
            .help("Pennyweight and type. A box nail is thinner than a common nail of the same pennyweight.")
            .example("16d box is 0.135 x 3 1/2.")
            .code(nds("Table L4", "Nail sizes"))
            .when(fasteners_are(&["nail"])),
        choice("/screw", "Wood screw", g, &sizes(Fastener::WoodScrew))
            .help("Gauge of a cut thread wood screw. A structural screw such as an SDS has its own maker's values.")
            .example("#10 is 0.190 in, 0.152 in at the root.")
            .code(nds("Table L3", "Wood screw sizes"))
            .when(fasteners_are(&["wood_screw"])),
        choice("/lag", "Lag screw", g, &sizes(Fastener::Lag))
            .help("Nominal diameter, in.")
            .example("1/2 for a deck ledger.")
            .code(nds("Table L2", "Lag screw sizes"))
            .when(fasteners_are(&["lag"])),
        choice("/bolt", "Bolt", g, &sizes(Fastener::Bolt))
            .help("Nominal diameter, in. A307 or better, in holes 1/32 to 1/16 in larger.")
            .example("5/8 for a sill plate anchor.")
            .code(nds("12.1.3", "Bolts"))
            .when(fasteners_are(&["bolt"])),
        num("/length_in", "Screw length", g, "in", Dim::Length)
            .symbol("L")
            .help("From under the head to the point.")
            .example("4 through a 1 1/2 in ledger into a 3 in rim.")
            .code(nds("12.3.5", "Dowel bearing length"))
            .when(fasteners_are(&["wood_screw", "lag"])),
        InputSpec::new("/model", "Model", g, Field::Text { multiline: false })
            .drives(CHECKS)
            .help("Blank: the sheet picks the model that fits and has the least to spare. Type another maker's name and give its loads on the last card to use it.")
            .example("LUS28, MST37, A34, ABU66Z.")
            .basis(MAKER)
            .when(When::is_not("/kind", &[json!("fasteners")])),
        num("/count", "How many", g, "", Dim::Ratio)
            .symbol("n")
            .help("Connectors that share the force evenly.")
            .example("2 for a strap on each side of the beam.")
            .basis(DRAWN)
            .when(When::is_not("/kind", &[json!("fasteners")])),
    ]
}

fn forces() -> Vec<InputSpec> {
    let g = "forces";
    let side = |path, label, what: &str| {
        num(path, label, g, "lb", Dim::Force)
            .help("Strength level. ASD combinations take their part of it.")
            .example(what)
            .code(ClauseRef::new("asce-7-22", "2.4.1", "ASD load combinations"))
            .when(kind(&["post_base", "post_cap"]))
    };
    vec![side("/lateral_w_lb", "Sideways, wind", "600 from wind on a porch beam."), side("/lateral_e_lb", "Sideways, seismic", "400 from a porch roof's own weight.")]
}

fn layout() -> Vec<InputSpec> {
    let g = "layout";
    let f = || kind(&["fasteners"]);
    let line = || is("/layout", &["line"]);
    vec![
        choice("/layout", "Layout", g, &[("group", "A counted group"), ("line", "At a spacing along a run")])
            .help("A group shares one force. A line spreads the force over its length, like plate nailing.")
            .example("A line for 16d at 8 in through a bottom plate.")
            .basis(DRAWN)
            .when(kind(&["fasteners", "angle"])),
        num("/run_ft", "Length of the run", g, "ft", Dim::Length)
            .help("The length the force is spread over.")
            .example("The length of the shear wall.")
            .basis(DRAWN)
            .when(kind(&["fasteners", "angle"]).and(line())),
        num("/rows", "Rows", g, "", Dim::Ratio)
            .help("Lines of fasteners side by side, each along the force.")
            .example("2 for a staggered ledger pattern.")
            .code(nds("11.3.6", "Group action factor"))
            .when(f()),
        num("/per_row", "Fasteners in a row", g, "", Dim::Ratio)
            .help("Along the direction of the force.")
            .example("3 for three 10d in a stud.")
            .code(nds("11.3.6", "Group action factor"))
            .when(f().and(is("/layout", &["group"]))),
        num("/spacing_in", "Spacing along the row", g, "in", Dim::Length)
            .symbol("s")
            .sketch("s")
            .help("Center to center along the row, or along the run.")
            .example("4D: 2 1/2 in for a 5/8 in bolt.")
            .code(nds("Table 12.5.1B", "Spacing in a row"))
            .when(kind(&["fasteners", "angle"])),
        num("/row_spacing_in", "Spacing between rows", g, "in", Dim::Length)
            .help("Center to center, across the force.")
            .example("5D across the grain when the members are thick.")
            .code(nds("Table 12.5.1D", "Spacing between rows"))
            .when(f()),
        num("/end_in", "End distance", g, "in", Dim::Length)
            .sketch("end")
            .help("From the last fastener to the end of either member, along the grain. The shorter one.")
            .example("7D pulling toward the end: 4 3/8 in for a 5/8 in bolt.")
            .code(nds("Table 12.5.1A", "End distance"))
            .when(f()),
        num("/edge_in", "Edge distance", g, "in", Dim::Length)
            .help("From the fastener to the nearest edge of either member, across the grain.")
            .example("4D toward a loaded edge: 2 1/2 in for a 5/8 in bolt.")
            .code(nds("Table 12.5.1C", "Edge distance"))
            .when(f()),
        toggle("/toward_end", "Pushes toward an end", g)
            .help("The fastener pushes toward the end of a member, as in a tension splice. It needs a longer end distance.")
            .example("Yes for a splice in tension or a post held down.")
            .code(nds("Table 12.5.1A", "End distance"))
            .when(f()),
        toggle("/toward_edge", "Pushes toward an edge", g)
            .help("The force is across the grain and toward the near edge, which can split off.")
            .example("Yes for a ledger bolted near its bottom edge.")
            .code(nds("Table 12.5.1C", "Edge distance"))
            .when(f()),
        toggle("/double_shear", "Double shear", g)
            .help("A side member on each face of the main member, both of the same thickness.")
            .example("Yes for a beam sandwiched between two 2x pieces.")
            .code(nds("Table 12.3.1A", "Yield limit equations"))
            .when(fasteners_are(&["bolt"])),
    ]
}

fn wood() -> Vec<InputSpec> {
    let g = "wood";
    let f = || kind(&["fasteners"]);
    let angle = |path, label, what: &str| {
        num(path, label, g, "deg", Dim::Angle)
            .symbol("θ")
            .help("0 along the grain, 90 across it. No effect under 1/4 in diameter.")
            .example(what)
            .code(nds("Table 12.3.3", "Dowel bearing strengths"))
            .when(f())
    };
    vec![
        choice("/main", "Main member", g, &[("wood", "Wood"), ("concrete", "Concrete (sill anchor bolts)")])
            .help("The member that holds the point. For an anchor bolt through a sill, the concrete.")
            .example("Wood for a stud or a rim.")
            .code(nds("12.3", "Lateral design values"))
            .when(f()),
        choice("/species", "Species", g, &ses_wood::lumber::species_choices())
            .help("Of the main member. It sets G for fasteners, and the maker's column for connectors: DF-L and Southern Pine, or SPF and Hem-Fir.")
            .example("Douglas Fir-Larch, G = 0.50.")
            .code(nds("Table 12.3.3", "Dowel bearing strengths")),
        num("/main_t_in", "Main member thickness", g, "in", Dim::Length)
            .symbol("tm")
            .sketch("tm")
            .help("Along the fastener. In concrete, the anchor's embedment.")
            .example("3.5 for the narrow way of a 4x, 7 for a 5/8 in anchor.")
            .code(nds("12.3.5", "Dowel bearing length"))
            .when(f()),
        num("/main_w_in", "Main member width", g, "in", Dim::Length)
            .help("Across the force. It sets how much the member stretches along a row of bolts or lags.")
            .example("5.5 for a 2x6 stud.")
            .code(nds("11.3.6", "Group action factor"))
            .when(f()),
        angle("/main_angle", "Main member, force to grain", "0 for a stud loaded down its length."),
        choice("/side", "Side member", g, &[("wood", "Wood"), ("osb", "OSB"), ("plywood", "Plywood"), ("steel", "Steel plate")])
            .help("The member the fastener goes through first.")
            .example("OSB for wall sheathing.")
            .code(nds("Table 12.3.3B", "Specific gravity of panels"))
            .when(f()),
        choice("/side_species", "Side member species", g, &ses_wood::lumber::species_choices())
            .help("Sets G of the side member.")
            .example("Hem-Fir for a treated ledger or sill.")
            .code(nds("Table 12.3.3", "Dowel bearing strengths"))
            .when(f().and(is("/side", &["wood"]))),
        num("/side_t_in", "Side member thickness", g, "in", Dim::Length)
            .symbol("ts")
            .sketch("ts")
            .help("Along the fastener. A toe-nail takes a third of its length instead.")
            .example("1.5 for a 2x, 0.4375 for 7/16 in OSB.")
            .code(nds("12.3.5", "Dowel bearing length"))
            .when(f()),
        num("/side_w_in", "Side member width", g, "in", Dim::Length)
            .help("Across the force.")
            .example("9.25 for a 2x10 ledger.")
            .code(nds("11.3.6", "Group action factor"))
            .when(f()),
        angle("/side_angle", "Side member, force to grain", "90 for a ledger: the load goes down, the grain runs along."),
        toggle("/toe_nail", "Toe-nailed", g)
            .help("Driven at about 30° through the end of one piece into the other. Lateral value takes 0.83, withdrawal 0.67.")
            .example("Yes for (3) 16d through a joist into a plate.")
            .code(nds("12.5.4", "Toe-nail factor"))
            .when(fasteners_are(&["nail"]).and(is("/side", &["wood"]))),
        toggle("/end_grain", "Into end grain", g)
            .help("The point runs along the main member's grain. Lateral value takes 0.67.")
            .example("Yes for a plate nailed down into the top of a stud.")
            .code(nds("12.5.2", "End grain factor"))
            .when(f()),
        num("/member_b_in", "Member width", g, "in", Dim::Length)
            .symbol("b")
            .help("Of the joist or beam held. For a strap, the thickness of the lumber it is nailed to.")
            .example("1.5 for a 2x, 3.5 for an LVL pair.")
            .basis(DRAWN)
            .when(kind(&["hanger", "strap", "post_cap"])),
        num("/member_d_in", "Member depth", g, "in", Dim::Length)
            .symbol("d")
            .help("A hanger must be at least 60% as tall, so the member cannot roll.")
            .example("9.25 for a 2x10, 11.875 for an I-joist.")
            .basis(MAKER)
            .when(kind(&["hanger"])),
        toggle("/i_joist", "I-joist, LVL, LSL or PSL", g)
            .help("Uses the maker's table for engineered members.")
            .example("Yes for a TJI, or an LVL beam in a hanger.")
            .basis(MAKER)
            .when(kind(&["hanger"])),
        num("/carrier_t_in", "Carrying member thickness", g, "in", Dim::Length)
            .symbol("tc")
            .help("What the hanger is nailed to. Under 3 in the nails must be shorter, and only double shear hangers have a load.")
            .example("1.5 for a single 2x rim, 3 for a double.")
            .basis(MAKER)
            .when(kind(&["hanger"])),
        choice("/direction", "Force direction", g, &[("least", "Not decided: the lower"), ("first", "F1 or G"), ("second", "F2 or H")])
            .help("The arrow in the maker's figure that matches the force.")
            .example("F1 of an A34 with the force along the plate.")
            .basis(MAKER)
            .when(kind(&["angle"])),
        num("/post_b_in", "Post width", g, "in", Dim::Length)
            .help("Actual size.")
            .example("5.5 for a 6x6.")
            .basis(DRAWN)
            .when(kind(&["post_base", "post_cap"])),
        num("/post_d_in", "Post depth", g, "in", Dim::Length)
            .help("Actual size, the other way.")
            .example("3.5 for a 4x6 post.")
            .basis(DRAWN)
            .when(kind(&["post_base", "post_cap"])),
        toggle("/beam_ends", "Beam ends on the post", g)
            .help("An end cap has a strap on one side only.")
            .example("Yes at the corner of a porch.")
            .basis(DRAWN)
            .when(kind(&["post_cap"])),
        toggle("/base_bolts", "Bolted, not nailed", g)
            .help("Some bases take either, with different uplift loads.")
            .example("Yes for (2) 1/2 in bolts through an ABU66Z.")
            .basis(MAKER)
            .when(kind(&["post_base"])),
    ]
}

fn service() -> Vec<InputSpec> {
    let g = "service";
    vec![
        choice("/moisture", "Moisture", g, &[("dry", "Dry, always"), ("dried", "Installed green, dries in place"), ("wet", "Wet in service")])
            .help("Over 19% is wet. Sets CM.")
            .example("Wet for an uncovered deck.")
            .code(nds("Table 11.3.3", "Wet service factors for connections"))
            .when(kind(&["fasteners"])),
        own_inputs::temperature(g).code(nds("Table 11.3.4", "Temperature factors for connections")).drives(CHECKS).when(kind(&["fasteners"])),
    ]
}

fn duration() -> Vec<InputSpec> {
    let g = "duration";
    let mut out: Vec<InputSpec> = own_inputs::duration(g);
    out.push(
        own("cd_wind", "CDw", "CD, wind or seismic", g, "", Dim::Ratio)
            .help("For every combination with wind or seismic.")
            .example("1.6 for ten minutes.")
            .code(nds("Table 2.3.2", "Frequently used load duration factors")),
    );
    out.into_iter().map(|c| c.drives(CHECKS).when(kind(&["fasteners"]))).collect()
}

fn factors() -> Vec<InputSpec> {
    let g = "factors";
    let f = |field: &str, symbol: &str, label: &str, unit: &str, dim: Dim| own(field, symbol, label, g, unit, dim).when(kind(&["fasteners"]));
    let r = Dim::Ratio;
    let p = Dim::Pressure;
    let fits = "It goes with the fastener and species on the sheet when you type it. The sizing list keeps the calculator's value for the others.";
    vec![
        f("cm", "CM", "Wet service CM, lateral", "", r).help("Blank: from the moisture picked.").example("0.7 wet in service.").code(nds("Table 11.3.3", "Wet service factors for connections")),
        f("cm_w", "CMw", "Wet service CM, withdrawal", "", r)
            .help("Blank: from the moisture picked.")
            .example("0.25 for nails in wood that dries.")
            .code(nds("Table 11.3.3", "Wet service factors for connections")),
        f("ct", "Ct", "Temperature Ct", "", r).help("Blank: from the sustained temperature.").example("0.8 dry at 100 to 125 °F.").code(nds("Table 11.3.4", "Temperature factors for connections")),
        f("cg", "Cg", "Group action Cg", "", r).help("Blank: worked out by Eq. 11.3-1.").example("0.98 for three 5/8 in bolts in a row.").code(nds("11.3.6", "Group action factor")).note(fits),
        f("c_delta", "CΔ", "Geometry CΔ", "", r)
            .help("Blank: from the distances on the layout card. The least distances are still checked.")
            .example("0.5 at half the full end distance.")
            .code(nds("12.5.1", "Geometry factor"))
            .note(fits),
        f("other", "C", "Any other factor on Z", "", r)
            .help("Multiplies the lateral value. For a factor this sheet has no box for.")
            .example("The diaphragm factor Cdi = 1.1 for nails in a diaphragm.")
            .code(nds("12.5.3", "Diaphragm factor")),
        f("fyb", "Fyb", "Fastener bending strength Fyb", "psi", p).help("Blank: by type and diameter.").example("45,000 for an A307 bolt.").code(nds("12.3.6", "Dowel bending yield strength")).note(fits),
        f("fem", "Fem", "Bearing strength, main member", "psi", p).help("Blank: from G, the diameter and the angle.").example("4,650 for nails in DF-L.").code(nds("Table 12.3.3", "Dowel bearing strengths")).note(fits),
        f("fes", "Fes", "Bearing strength, side member", "psi", p)
            .help("Blank: from G, the diameter and the angle. Steel is taken as A653 Grade 33.")
            .example("87,000 for A36 plate.")
            .code(nds("Table 12.3.3", "Dowel bearing strengths"))
            .note(fits),
        f("w", "W", "Withdrawal value", "lb/in", Dim::LineLoad).help("For each inch in the main member. Blank: from G and the diameter.").example("36 for a 10d common in DF-L.").code(nds("12.2", "Withdrawal design values")).note(fits),
        f("wh", "WH", "Head pull-through value", "lb", Dim::Force).help("Blank: from the head and the side member.").example("Of a nail with a larger head, from its report.").code(nds("12.2.5", "Head pull-through")).note(fits),
        own_inputs::why(g),
    ]
}

fn maker() -> Vec<InputSpec> {
    let g = "maker";
    let v = |field, symbol, label, any: &[&str]| {
        own(field, symbol, label, g, "lb", Dim::Force)
            .help("For one connector, used as typed at every load duration. Blank: the maker's table.")
            .example("From another maker's catalog, or a newer report.")
            .basis("The maker's catalog or evaluation report.")
            .when(kind(any))
    };
    vec![
        v("hw_down", "P", "Download, one connector", &["hanger", "post_base", "post_cap"]),
        v("hw_up", "U", "Uplift, one connector", &["hanger", "post_base", "post_cap"]),
        v("hw_side", "F", "Tension, shear or sideways, one connector", &["strap", "angle", "post_base", "post_cap"]),
    ]
}

pub fn schema() -> Schema {
    let mut inputs = what();
    for more in [forces(), layout(), wood(), service(), duration(), factors(), maker()] {
        inputs.extend(more);
    }
    let all = &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")];
    Schema {
        one_picture: None,
        named_cells: vec![],
        loads: vec![LoadList::new("/forces", "Forces", "lb", all), LoadList::new("/pull", "Pull or uplift", "lb", all)],
        groups: vec![
            Group::new("what", "Connection").view("joint").note("Pick what holds the joint. The list below gives the fewest of each fastener that hold the forces, or every connector that fits. Use puts one on the sheet, and Option adds one to the results and the print."),
            Group::new("forces", "Forces").note(
                "Not factored, by case; wind and seismic at strength level. Forces are shear on fasteners and angles, download on hangers, bases and caps, and tension on straps. Pull is along the fastener, or uplift on a connector; it does not apply to straps and angles.",
            ),
            Group::new("wood", "Members").note("The pieces joined."),
            Group::new("layout", "Layout").when(kind(&["fasteners", "angle"])).note("How the fasteners are set out. Distances matter for bolts and lags; nails and screws only have to miss splitting the wood."),
            Group::new("service", "Service conditions").when(kind(&["fasteners"])),
            Group::new("duration", "Load duration, CD").folded().when(kind(&["fasteners"])).note("A blank box shows the value in use. Type in it to use your own."),
            Group::new("factors", "Factors and reference values").folded().note("A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back."),
            Group::new("maker", "Your own connector loads").folded().when(When::is_not("/kind", &[json!("fasteners")])).note("For a connector the table does not list, or a newer value."),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}
