//! The floor joist's inputs: the floor and the joist here, and the beam
//! sheet's own cards for everything the two share (supports, bracing,
//! limits, service, factors, design values).

use serde_json::json;
use ses_calc::schema::{Choice, ClauseRef, Group, InUse, InputSpec, Kind, Schema, When};
use ses_calc::units::Dim;
use ses_wood::floor_joist::{FloorJoistInput, JoistKind, LEAST_BEARING, end_reaction};
use ses_wood::joist::{IJOIST_KEY, ijoist, ijoists};

use super::GOVERNING;
use crate::own_inputs::nds;

/// Beam inputs a joist sheet does not have: they are set here, or belong to
/// members that are not joists.
const LEFT_OUT: &[&str] = &["/member", "/timber", "/glulam", "/width_in", "/max_width_in", "/repetitive", "/own/fb_neg", "/own/density_pcf"];

fn esr(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new(IJOIST_KEY, loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn floor() -> Vec<InputSpec> {
    let g = "floor";
    let asce = |loc: &str, title: &str| ClauseRef::new("asce-7-22", loc, title);
    vec![
        num("/spacing_in", "Joist spacing", g, "in", Dim::Length)
            .symbol("s")
            .help("Centre to centre of the joists. Each joist carries this width of floor. At 24 in or less the joists share load and take Cr.")
            .example("16 for most floors; 19.2 is five joists in an 8 ft sheet; 24 where the joists are attic trusses.")
            .code(nds("4.3.9", "Repetitive member factor"))
            .picks(&[("12", "12"), ("16", "16"), ("19.2", "19.2"), ("24", "24")]),
        num("/dead_psf", "Floor dead load", g, "psf", Dim::Pressure)
            .help("Everything that stays: finish, sheathing, joists, ceiling below. The joists' own weight is in it.")
            .example("12 for carpet or wood on 3/4 in sheathing with a drywall ceiling. 20 or more under tile on a mortar bed.")
            .code(asce("3.1", "Dead loads")),
        num("/live_psf", "Floor live load", g, "psf", Dim::Pressure)
            .help("People and furniture.")
            .example("40 for living areas; 30 for sleeping rooms and habitable attics; 20 for an attic with storage.")
            .code(asce("Table 4.3-1", "Minimum live loads")),
    ]
}

fn kinds() -> Vec<InputSpec> {
    let g = "section";
    let products: Vec<(&str, &str)> = ijoists().iter().map(|j| (j.key, j.label)).collect();
    vec![
        InputSpec::new("/kind", "Kind of joist", g, Kind::choice(&[("sawn", "2x lumber"), ("scl", "LVL or LSL"), ("i_joist", "I-joist (TJI)")]))
            .help("What the joist is made of. Changing anything on this card keeps the joist, as Use does in the sizing table.")
            .example("2x lumber for short spans; an I-joist where the span is long or the floor must stay flat.")
            .basis("The engineer's choice. The sizing table compares the kinds.")
            .drives(GOVERNING),
        InputSpec::new("/ijoist", "I-joist", g, Kind::choice(&products))
            .help("Depth and series. A wider flange and a deeper web cost more and are stiffer.")
            .example("11 7/8\" TJI 210 at 16 in is a common house floor.")
            .code(esr("Table IJoist", "TJI joist reference design values"))
            .when(When::is("/kind", &[json!("i_joist")]))
            .drives(GOVERNING),
    ]
}

/// The maker's values, each open to the engineer's own.
fn maker() -> Vec<InputSpec> {
    let g = "maker";
    let v = |field: &str, symbol: &str, label: &str, unit: &str, dim: Dim| {
        InputSpec::new(&format!("/ij/{field}"), label, g, Kind::optional(dim, unit)).symbol(symbol).code(esr("Table IJoist", "TJI joist reference design values"))
    };
    let defl = &["Live deflection", "Total deflection"];
    vec![
        v("moment_ft_lb", "Mr", "Moment", "lb-ft", Dim::Moment)
            .help("The maker's reference moment of one joist, before CD. No repetitive member increase applies (ESR-1153 4.9).")
            .example("3,795 for an 11 7/8 in TJI 210.")
            .drives(&["Bending"]),
        v("shear_lb", "Vr", "Shear", "lb", Dim::Force).help("The maker's reference shear of one joist, before CD.").example("1,655 for an 11 7/8 in TJI 210.").drives(&["Shear"]),
        v("reaction_lb", "Rr", "End reaction", "lb", Dim::Force)
            .help("What one joist end may bear at the bearing provided, before CD. Blank: between the maker's values at 1 3/4 and 3 1/2 in, with no web stiffeners.")
            .example("Type the maker's larger value where web stiffeners are installed.")
            .drives(&["Bearing"]),
        v("ei_e6", "EIr", "Stiffness EI, 10⁶ lb·in²", "", Dim::Ratio).help("Of the joist alone; glued sheathing would add to it.").example("315 for an 11 7/8 in TJI 210.").drives(defl),
        v("k", "K", "Shear deflection K", "", Dim::Ratio).help("In the maker's shear term, 12 w L² / (K d 10⁵).").example("4.5 for TJI 110 to 360; 5.3 for TJI 560.").drives(defl),
    ]
}

/// The beam's support table with the supports a joist has.
fn supports(mut spec: InputSpec) -> InputSpec {
    spec = spec
        .help("One row per support. Two are a simple span; each one more adds a span the joist runs over.")
        .example("A 13 ft wide room on 2x4 walls: 0 and 13, each on a 3.5 in plate.")
        .drives(&["Bearing", LEAST_BEARING]);
    spec.code.push(ClauseRef::new("ibc-2024", "2308.8.1", "Floor joists: bearing"));
    if let Kind::Table { columns, blank } = &mut spec.kind {
        blank["on"] = json!("plate");
        blank["length_in"] = json!(3.5);
        columns.retain(|c| c.path != "/studs");
        for c in columns {
            match c.path.as_str() {
                "/x_ft" => {
                    *c = c.clone().help("From the first support, measured as \"Positions to\" says. With two supports measured face to face, the second one's position is the clear span.").example("0 and 13 for a room 13 ft wide between walls.");
                }
                "/on" => {
                    let pick = |v: &str, label: &str, about: &str| Choice { value: json!(v), label: label.into(), about: about.into() };
                    c.kind = Kind::Choice {
                        options: vec![
                            pick("plate", "Wood plate or beam", "The top plate of a stud wall, a sill, or a wood beam under the joists. Its Fc⊥ is checked too."),
                            pick("hanger", "Hanger", "A face-mount hanger on a beam or ledger. The joist ends at the face; the hanger's own rating is the maker's."),
                            pick("hard", "Concrete or masonry", "Only the joist's own Fc⊥ is checked, and 3 in is the least bearing."),
                        ],
                    };
                    *c = c.clone().help("The softer of the joist and what it sits on governs bearing.").example("Wood plate or beam for joists over a stud wall. Hanger for joists flush with a beam.");
                }
                "/length_in" => {
                    *c = c.clone().help("Along the joist. Lumber needs 1.5 in on wood and 3 in on masonry; a TJI needs 1.75 in.").example("3.5 on a 2x4 plate, 1.5 where two joists butt over it, 2 in most joist hangers.");
                    c.when = None;
                }
                "/species" => {
                    *c = c.clone().help("Fc⊥ of the plate or beam under the joist.").example("DF-L where the walls are framed with it; SPF for ordinary studs and plates.");
                    c.when = Some(When::is("/on", &[json!("plate")]));
                }
                _ => {}
            }
        }
    }
    spec
}

pub fn schema() -> Schema {
    let mut s = crate::wood_beam::schema();
    let lumber = When::is_not("/kind", &[json!("i_joist")]);
    let mut inputs = floor();
    let mut section = kinds();
    for mut i in std::mem::take(&mut s.inputs) {
        if LEFT_OUT.contains(&i.path.as_str()) {
            continue;
        }
        if i.path == "/supports" {
            i = supports(i);
        }
        if i.path == "/self_weight" {
            i = i
                .help("Adds the joist's own weight to the floor dead load.")
                .example("Off: the 12 psf of an ordinary floor already has the joists in it.");
            i.label = "Add joist weight".into();
        }
        if i.path == "/plies" {
            i = i.help("Pieces nailed side by side at each joist line.").example("1 for ordinary joists; 2 for a doubled joist under a wall that runs along it.");
        } else if i.group == "section" {
            // A box of lumber, LVL or LSL: the beam's own rule, and not an I-joist.
            i.when = Some(i.when.take().map_or_else(|| lumber.clone(), |w| w.and(lumber.clone())));
        }
        if i.group == "section" { section.push(i) } else { inputs.push(i) }
    }
    inputs.extend(section);
    inputs.extend(maker());
    s.inputs = inputs;
    let mut groups = vec![Group::new("floor", "Floor").view("loads").note("What each joist carries: the floor load over one joist spacing. Link the loads to a building surface to follow the project's criteria.")];
    for mut g in std::mem::take(&mut s.groups) {
        match g.id.as_str() {
            "span" => g.note = Some("One row per support: where it is and what the joist bears on. Two supports are a simple span and its clear length is the second position; fill the empty row to run the joist over another support. An I-joist is checked on one simple span.".into()),
            "loads" => {
                g.label = "Other loads on a joist".into();
                g.note = Some("The floor load above is already on the joist. Add only what else sits on one joist line: a wall across the joists is a point load, its plf times the spacing; a wall along one joist is a line load. An I-joist is checked under the floor load alone, so this stays empty for one.".into());
            }
            "size" => g.note = Some("Tick the families to size. The table below checks every joist of each at this spacing and gives its longest clear span. The sheet follows the lightest that passes (Suggested) until you click Use on one.".into()),
            "section" => {
                g.label = "Joist on the sheet".into();
                g.note = Some("The joist being checked. It follows the sizing table until you change something here or click Use.".into());
            }
            "deflection" => g.note = Some("IBC Table 1604.3: L/360 live and L/240 total for floors. Many engineers and I-joist makers hold live load to L/480 for a floor that feels solid.".into()),
            "bracing" | "factors" | "values" | "method" => g.when = Some(lumber.clone()),
            _ => {}
        }
        groups.push(g);
    }
    groups.push(Group::new("maker", "I-joist values").folded().note("The maker's values for one joist. A blank box shows the value in use. Type in it to use your own; clear it to go back.").when(When::is("/kind", &[json!("i_joist")])));
    s.groups = groups;
    s
}

/// What each blank box means on this sheet.
pub fn in_use(i: &FloorJoistInput) -> Vec<InUse> {
    let Ok(b) = i.to_beam() else { return Vec::new() };
    if i.kind != JoistKind::IJoist {
        return crate::wood_beam::in_use(&b).into_iter().filter(|u| !LEFT_OUT.contains(&u.path.as_str())).collect();
    }
    let mut plain = b;
    plain.own = Default::default();
    let mut out: Vec<InUse> = crate::wood_beam::in_use(&plain).into_iter().filter(|u| ["/own/cd_dead", "/own/cd_live", "/own/kcr"].contains(&u.path.as_str())).collect();
    if let Some(j) = ijoist(&i.ijoist) {
        let lb = i.beam.supports.iter().map(|s| s.length_in).fold(f64::INFINITY, f64::min);
        let from = format!("ICC-ES ESR-1153 Table 3, {}", j.label);
        for (field, v) in [("moment_ft_lb", j.moment_ft_lb), ("shear_lb", j.shear_lb), ("reaction_lb", end_reaction(j, lb)), ("ei_e6", j.ei / 1e6), ("k", j.k)] {
            out.push(InUse::new(&format!("/ij/{field}"), v, &from));
        }
    }
    out
}
