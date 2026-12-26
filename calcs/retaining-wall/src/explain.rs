//! What the info button of each input says beyond its description: an
//! example, where the value comes from when no code gives it, and notes
//! (aj, 2026-12-23: "need info button for every input with code, example
//! and other notes"; ADR 0138). And the boxes for the engineer's own values.

use ses_calc::own_form::{own, why};
use ses_calc::schema::{ClauseRef, Group, InputSpec, When};
use ses_calc::units::Dim;
use serde_json::json;

const MOMENT: &str = "Moment";
const SHEAR: &str = "Shear";
const BEARING: &str = "Bearing";
const OVERTURNING: &str = "Overturning";
const SLIDING: &str = "Sliding";

/// path, help (blank keeps the input's own), example, basis (blank when the
/// input cites a code), note.
type Info = (&'static str, &'static str, &'static str, &'static str, &'static str);

const INFO: &[Info] = &[
    ("/kind", "", "Yard wall holding a bank: cantilever. Basement wall under a floor: supported at the top.", "How the wall is held at the top.", "Backfilling a basement wall before the floor is on makes it a cantilever for that stage."),
    ("/wall/base", "", "Pinned for a wall doweled to a strip footing.", "How the wall is built into the footing.", "Fixed saves steel in the span, but only if the footing cannot rotate: it needs hooked bars and a wider footing."),
    ("/cant/slab", "", "Garage slab poured against the stem: on.", "The floor plan and the pour sequence.", "Until the slab is in, the wall must slide on its own friction; the sheet shows that stage."),
    ("/wall/height", "", "12 ft for a full basement; or an expression such as h + 0.5.", "The architectural section.", ""),
    ("/wall/backfill", "", "11.5 ft with the grade 6 in. below the top. You can type H - 0.5.", "The grading plan.", "This drives the moment more than anything else: it grows with its cube."),
    ("/wall/thickness", "Concrete thickness of the stem, the same over its height.", "8 in. for a house foundation wall (where a new sheet starts); 10 or 12 in. for a tall basement or retaining wall.", "", "A common first guess is a tenth of the retained height."),
    ("/footing/width", "Full width of the footing, toe to heel.", "0.6H for a cantilever wall: 7 ft for 12 ft retained. You can type 0.6*H.", "", ""),
    ("/footing/heel", "Footing past the soil face of the stem, under the backfill.", "48 in. You can type B*2/3 - t.", "Your layout.", "Soil on the heel is what holds a cantilever wall down, so a longer heel helps overturning and sliding."),
    ("/footing/thickness", "Depth of the footing.", "12 in., more where the stem bars need a deeper hook.", "", ""),
    ("/cant/toe_soil", "Soil that stays on the side away from the backfill, above the footing.", "1 ft where the footing is set for frost; 3.5 ft inside a stem wall under a slab on grade.", "The grading plan.", "Leave out soil that can be dug away later. By itself it is only weight on the footing; switch on 'Filled on both sides' to count its push."),
    ("/cant/both_sides", "The soil on the other side pushes back against the backfill.", "On for a house stem wall with soil on both faces.", "The wall section and the grading plan.", "Off shows the wall filled on one side only, which it must stand while it is being backfilled. Put the higher side in as the backfill."),
    ("/cant/slope", "", "18.4° is 3 horizontal to 1 vertical; 26.6° is 2 to 1.", "", "A slope raises the push quickly: at 2 to 1 with φ = 34° it is about half again the level value."),
    ("/footing/slab", "", "4 in.", "The floor plan.", ""),
    ("/soil/preset", "", "Silty sand (SM) until the report arrives.", "", "Preset values are for preliminary design."),
    ("/footing/gross_bearing", "", "A report that says 'net allowable 2,000 psf': off.", "", ""),
    ("/soil/gamma", "Moist weight of the backfill.", "120 pcf for silty sand.", "Geotechnical report, or Bowles Table 3-4.", "It both pushes on the wall and holds the heel down."),
    ("/soil/phi", "Internal friction angle of the backfill.", "30° for silty sand, 34° for clean gravel.", "", "Three degrees less raises the active push by about an eighth."),
    ("/soil/cohesion", "Recorded with the soil. The sheet neglects it: cohesion near a wall is lost when the soil dries and cracks.", "0 psf for granular backfill.", "Geotechnical report.", ""),
    ("/soil/q_allow", "Service pressure the soil may carry under the footing.", "1,500 psf where there is no report.", "", ""),
    ("/soil/lateral", "How hard the soil pushes for its weight.", "Active for a yard wall, at rest for a basement wall.", "", ""),
    ("/soil/efp", "The report's lateral pressure, as if the soil were a fluid of this weight.", "35 pcf active, 55 pcf at rest.", "Geotechnical report.", "Check that the report's value covers your slope and drainage."),
    ("/soil/ibc_class", "The backfill's class picks the row of the code's lateral load table.", "SM for silty sand.", "", "Without a geotechnical report the table is the least load the code allows. Organic soils and fat clays are not in it: they are unsuitable as backfill."),
    ("/soil/flexible_top", "The floor that holds the top of the wall is wood sheathing on joists or trusses.", "On under a wood main floor; off under a concrete slab.", "", "On, and with the wall no more than 8 ft below grade, the code lets the wall take the active pressure. It changes the table's column at once; for a pressure from φ, choose Active above."),
    ("/cant/friction", "", "0.35 for concrete on silty sand.", "", "Many reports give an ultimate value: ask before using it with a safety factor of 1.5."),
    ("/cant/passive", "", "Off where a utility trench may be cut in front of the wall.", "Practice; Bowles §12-6.", ""),
    ("/soil/report", "The report the soil values came from. It prints with them.", "GeoStrata 24-118, 3 March 2026.", "Your project file.", ""),
    ("/soil/seismic", "How the extra push in an earthquake is worked out.", "Mononobe–Okabe for a cantilever, Wood for a basement wall.", "", ""),
    ("/soil/kh", "", "0.20 where PGA_M is 0.6 and the wall can slide a little.", "", "With a report pressure it is used only for the wall's own inertia."),
    ("/soil/seismic_coef", "", "8 for a report that says 8H psf.", "Geotechnical report.", ""),
    ("/soil/seismic_psf", "", "150 psf.", "Geotechnical report.", ""),
    ("/soil/inertia", "Adds k_h times the weight of the concrete, and for a cantilever the soil on the heel.", "On in Seismic Design Category D and above.", "", ""),
    ("/cant/fs_overturning", "Least ratio of the moment that holds the wall to the one that tips it.", "1.5, or 2.0 on clay.", "", ""),
    ("/cant/fs_sliding", "Least ratio of the resistance at the base to the push.", "1.5.", "", ""),
    ("/cant/top_ecc", "", "2 in. where a wall above lines up with the exposed face.", "The wall section.", ""),
    ("/cant/wind_top", "", "80 plf from a 6 ft fence on the wall.", "", "Entered at strength level; the sheet takes 0.6 of it for stability."),
    ("/cant/seismic_top", "Strength level, from a wall or building above. Checked in both directions.", "60 plf from the wall above.", "", "The sheet takes 0.7 of it for stability."),
    ("/wall/fc", "Specified strength of the concrete at 28 days.", "2,500 psi is the office minimum; 4,000 psi where the wall is exposed to salt.", "", ""),
    ("/wall/fy", "Specified yield strength of the bars.", "60,000 psi for Grade 60.", "", ""),
    ("/wall/gamma_c", "Weight of the concrete with its bars.", "150 pcf for normal weight.", "ACI 318-19 R19.2.2; practice.", ""),
    ("/wall/cover_inside", "Clear concrete over the bars on the face away from the soil.", "1.5 in. outdoors, 0.75 in. inside a basement.", "", ""),
    ("/wall/cover_outside", "Clear concrete over the bars on the soil side, formed.", "2 in. for #6 and larger, 1.5 in. for smaller.", "", "Use 3 in. where the wall is cast straight against the cut."),
    ("/footing/cover", "Clear concrete under the bottom bars.", "3 in.", "", ""),
    ("/footing/top_cover", "Clear concrete over the top bars of the heel.", "2 in.", "ACI 318-19 Table 20.5.1.3.1.", ""),
    ("/design/thickness", "", "10 in. to match the wall next to it.", "Your choice.", ""),
    ("/design/max_bar", "The designer uses no bar larger than this.", "#6 where the crew bends on site.", "Your choice, or the contractor's.", ""),
    ("/design/curtain", "", "Two curtains on a wall that is seen.", "", ""),
    ("/design/utah_table", "Sets the wall beside the row Utah gives for its height and says what matches. It changes no check.", "On for a house or garage in Utah.", "", "Group R-3 to three stories and Group U, with repetitive wood or cold-formed framing."),
    ("/design/curtain_cheapest", "", "On to compare layouts for price.", "Your choice.", "The price ratio of steel to concrete is a rough one."),
    ("/design/overrides/stem_soil/bar", "The vertical bars that carry the soil. Leave on Designer to have them chosen.", "#5.", "Your choice; checked by ACI 318-19 22.3.", ""),
    ("/design/overrides/stem_soil/spacing", "Centre to centre. Blank lets the designer choose.", "12 in.", "", ""),
    ("/design/overrides/stem_front/bar", "The vertical bars on the open side. They carry a basement wall's span.", "#4.", "Your choice; checked by ACI 318-19 22.3.", ""),
    ("/design/overrides/stem_front/spacing", "Centre to centre. Blank lets the designer choose.", "18 in.", "ACI 318-19 11.7.2.1: 3h or 18 in. at most.", ""),
    ("/design/overrides/horiz/bar", "Horizontal bars, for shrinkage and cracking.", "#4.", "ACI 318-19 Table 11.6.1.", ""),
    ("/design/overrides/horiz/spacing", "Centre to centre. Blank lets the designer choose.", "12 in.", "", ""),
    ("/design/overrides/footing_bottom/bar", "Bars across the bottom of the footing, for the toe.", "#5.", "Your choice; checked by ACI 318-19 13.3.2.", ""),
    ("/design/overrides/footing_bottom/spacing", "Centre to centre. Blank lets the designer choose.", "12 in.", "ACI 318-19 7.7.2.3: 3h or 18 in. at most.", ""),
    ("/design/overrides/footing_top/bar", "Bars across the top of the footing, which carry the soil on the heel.", "#5.", "Your choice; checked by ACI 318-19 13.3.2.", ""),
    ("/design/overrides/footing_top/spacing", "Centre to centre. Blank lets the designer choose.", "12 in.", "ACI 318-19 7.7.2.3: 3h or 18 in. at most.", ""),
    ("/design/overrides/long_bar", "Bars along the wall in the footing, for shrinkage.", "#5.", "ACI 318-19 24.4.3.2.", ""),
    ("/design/overrides/long_count", "How many bars along the wall, top and bottom together.", "4.", "ACI 318-19 24.4.3.2.", ""),
];

/// Every input with the rest of its info.
pub(crate) fn explained(inputs: Vec<InputSpec>) -> Vec<InputSpec> {
    inputs
        .into_iter()
        .map(|mut s| {
            let Some((_, help, example, basis, note)) = INFO.iter().find(|i| i.0 == s.path) else { return s };
            if !help.is_empty() {
                s = s.help(help);
            }
            s = s.example(example);
            if !basis.is_empty() {
                s = s.basis(basis);
            }
            if note.is_empty() { s } else { s.note(note) }
        })
        .collect()
}

/// The cards of the engineer's own values.
pub(crate) fn groups() -> Vec<Group> {
    let note = "A blank box shows the calculator's value in grey. Type over it to use yours; clear it to go back.";
    vec![
        Group::new("coefficients", "Earth pressure coefficients").folded().note(note),
        Group::new("margins", "Stability limits and service factors").folded().note(note),
        Group::new("factors", "Load factors").folded().note(note),
        Group::new("strength", "Strength and stiffness of the concrete").folded().note(note),
        Group::new("minimums", "Minimums and bar development").folded().note(note),
    ]
}

/// field, symbol, label, card, unit, help, example, source (code, location,
/// title; a blank code makes the title the basis), note.
type Own = (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, (&'static str, &'static str, &'static str), &'static str);

const ACI: &str = "aci-318-19";
const CM: &str = "Lightweight concrete also changes the unit weight: set that under Concrete.";

const OWN: &[Own] = &[
    ("k", "K", "Lateral pressure coefficient", "coefficients", "", "Horizontal push of the soil over its weight above.", "0.33 for φ = 30° active; 0.50 at rest.", ("bowles-5", "11", "Rankine and at-rest coefficients"), "It replaces the value from φ, or the report's fluid pressure."),
    ("kq", "Kq", "Coefficient for the surcharge", "coefficients", "", "Horizontal push over the surcharge on the backfill.", "0.50 for a truck close to the wall.", ("bowles-5", "11", "Surcharge loads"), "Blank follows K."),
    ("kp", "Kp", "Passive coefficient at the toe", "coefficients", "", "Resistance of the soil in front of the footing over its weight.", "1.5 where the report halves the Rankine 3.0.", ("bowles-5", "11", "Rankine passive pressure"), "Used only where passive resistance is counted."),
    ("dk", "dK", "Seismic increment of K", "coefficients", "", "Horizontal, so that the extra push is ½ γ H² ΔK.", "0.15 for k_h = 0.20 by Seed and Whitman.", ("aashto-lrfd-9", "11.6.5", "Seismic earth pressure on walls"), "The formula of the method still prints, with your value beside it."),
    ("arm", "yE", "Height of the seismic push over H", "coefficients", "", "Where the extra push acts, above the base.", "0.6 of the height; 0.5 for a uniform pressure.", ("", "", "Seed and Whitman (1970)."), "Between 0.334 and 0.666."),
    ("half", "share", "Reduced part in the inertia cases", "coefficients", "", "The part of the inertia taken with the full soil push, and the other way round.", "0.5.", ("aashto-lrfd-9", "11.6.5.1", "Seismic inertia of the wall and the soil over the heel"), "1 takes both peaks at once."),
    ("fs_passive", "FSp", "Least FS on sliding with passive counted", "margins", "", "Passive resistance needs more movement than friction, so more margin is asked for.", "2.0; 1.5 where the report already reduced it.", ("", "", "Practice."), ""),
    ("fs_seismic", "FSe", "FS with earthquake", "margins", "", "For overturning and sliding in the earthquake cases.", "1.1.", ("ibc-2021", "1807.2.3", "Safety factor with earthquake loads"), "Never more than the factors above."),
    ("e_div", "Bke", "Resultant within B over", "margins", "", "How far the resultant may sit from the middle of the footing.", "6 is the middle third: the whole base bears.", ("", "", "Bowles §12-6."), "4 lets a quarter of the base lift."),
    ("e_div_t", "Bkt", "The same with wind or earthquake", "margins", "", "How far the resultant may sit from the middle for a short load.", "4 is the middle half; 6 for soft soil.", ("", "", "Practice for short loads."), ""),
    ("asd_w", "aW", "Service factor on wind", "margins", "", "Brings strength-level wind to service for stability and bearing.", "0.6.", ("asce-7-22", "2.4.1", "Allowable stress combinations"), "1.0 where you enter a service load."),
    ("asd_h", "aH", "Service factor on soil that pushes back", "margins", "", "Scales the push of the soil on the other side for stability and bearing.", "1.0; 0.6 to follow ASCE 7 to the letter; 0 to leave the push out.", ("ibc-2024", "1807.2.3", "1.0 times nominal loads for retaining walls"), "The push is taken at the least pressure soil gives, and it grows if the wall leans into it."),
    ("asd_e", "aE", "Service factor on earthquake", "margins", "", "Brings strength-level earthquake to service for stability and bearing.", "0.7.", ("asce-7-22", "2.4.5", "Allowable stress combinations with seismic load effects"), ""),
    ("asd_s", "aS", "Service factor on snow", "margins", "", "Brings the snow to service level for bearing, stability and deflection.", "0.7 in ASCE 7-22, where snow is at strength level; 1.0 in 7-16.", ("asce-7-22", "2.4.1", "Allowable stress combinations"), "1.0 where you enter a service snow load."),
    ("q_up", "qup", "Bearing increase, wind or earthquake", "margins", "", "Multiplies the allowable bearing for a short load.", "1.33 where the report allows a third more.", ("", "", "Geotechnical report only."), ""),
    ("f_h", "gH", "Earth pressure, adding", "factors", "", "Load factor on H where it adds to the other loads.", "1.6.", (ACI, "5.3.8", "Load factor on lateral earth pressure"), ""),
    ("f_h_rev", "gHr", "Earth pressure, resisting", "factors", "", "Load factor on H where it works against the load at the top.", "0.9; 0 to leave the soil out.", (ACI, "5.3.8", "Load factor on lateral earth pressure"), ""),
    ("f_d_only", "gD1", "Dead load alone", "factors", "", "Load factor on D in the first combination.", "1.4.", (ACI, "5.3.1", "Load combinations"), ""),
    ("f_d", "gD", "Dead load with others", "factors", "", "Load factor on D in the combinations with other loads.", "1.2.", (ACI, "5.3.1", "Load combinations"), ""),
    ("f_d_min", "gDm", "Dead load, resisting", "factors", "", "Load factor on D where it holds the wall down.", "0.9.", (ACI, "5.3.1", "Load combinations"), ""),
    ("f_l", "gL", "Live load, leading", "factors", "", "Load factor on L in the live load combination.", "1.6.", (ACI, "5.3.1", "Load combinations"), ""),
    ("f_l_with", "gL2", "Live load with others", "factors", "", "Load factor on L beside roof, wind or earthquake.", "1.0; 0.5 for floors of 100 psf or less.", (ACI, "5.3.3", "Reduction of the live load factor"), ""),
    ("f_lr", "gLr", "Roof live load, leading", "factors", "", "Load factor on Lr where the roof leads.", "1.6.", (ACI, "5.3.1", "Load combinations"), ""),
    ("f_lr_with", "gLr2", "Roof live load with others", "factors", "", "Load factor on Lr beside live load or wind.", "0.5.", (ACI, "5.3.1", "Load combinations"), ""),
    ("f_s", "gS", "Snow, leading", "factors", "", "Load factor on S where the snow leads.", "1.0 in ASCE 7-22, 1.6 in 7-16.", ("asce-7-22", "2.3.1", "Strength load combinations"), "Snow is at strength level in 7-22, so its factors are lower."),
    ("f_s_l", "gSL", "Snow with live load", "factors", "", "Load factor on S beside a leading live load.", "0.3 in ASCE 7-22, 0.5 in 7-16.", ("asce-7-22", "2.3.1", "Strength load combinations"), ""),
    ("f_s_w", "gSW", "Snow with wind", "factors", "", "Load factor on S beside wind.", "0.3 in ASCE 7-22, 0.5 in 7-16.", ("asce-7-22", "2.3.1", "Strength load combinations"), ""),
    ("f_s_e", "gSE", "Snow with earthquake", "factors", "", "Load factor on S beside earthquake.", "0.15 in ASCE 7-22, 0.2 in 7-16.", ("asce-7-22", "2.3.6", "Load combinations with seismic load effects"), ""),
    ("f_w", "gW", "Wind", "factors", "", "Load factor on W where the wind leads.", "1.0 for strength-level wind.", (ACI, "5.3.1", "Load combinations"), ""),
    ("f_w_with", "gW2", "Wind with the roof load leading", "factors", "", "Load factor on W beside a leading roof load.", "0.5.", (ACI, "5.3.1", "Load combinations"), ""),
    ("f_e", "gE", "Earthquake", "factors", "", "Load factor on E, the soil's and the load at the top.", "1.0.", (ACI, "5.3.1", "Load combinations"), ""),
    ("phi_t", "phi_b", "φ, bending", "strength", "", "Strength reduction where the steel yields well before the concrete crushes.", "0.90.", (ACI, "Table 21.2.2", "φ for moment and axial force"), ""),
    ("phi_c", "phi_cc", "φ, compression-controlled", "strength", "", "Strength reduction where the concrete crushes first. Between the two, φ is a straight line.", "0.65.", (ACI, "Table 21.2.2", "φ for moment and axial force"), ""),
    ("phi_v", "phi_v", "φ, shear", "strength", "", "Strength reduction for shear in the stem and footing.", "0.75.", (ACI, "Table 21.2.1", "Strength reduction factors"), ""),
    ("phi_p", "phi_p", "φ, plain concrete", "strength", "", "Used where the footing bends with no bars on the tension side.", "0.60.", (ACI, "Table 21.2.1", "Strength reduction factors"), ""),
    ("beta1", "beta1", "Stress block factor β₁", "strength", "", "Depth of the stress block over the depth to the neutral axis.", "0.85 to 4,000 psi, 0.80 at 5,000 psi.", (ACI, "22.2.2.4", "β₁"), ""),
    ("block", "alpha1", "Stress block intensity", "strength", "", "Stress in the block over f′c.", "0.85.", (ACI, "22.2.2.4.1", "Equivalent rectangular stress block"), ""),
    ("ecu", "ecu", "Crushing strain of the concrete", "strength", "", "Strain at the compression face at nominal strength.", "0.003.", (ACI, "22.2.2.1", "Maximum strain at the extreme concrete fibre"), ""),
    ("lambda", "lambda", "Lightweight factor λ", "strength", "", "Lowers shear, cracking and bond strength of lightweight concrete.", "0.75 for all-lightweight, 0.85 for sand-lightweight.", (ACI, "19.2.4", "Lightweight concrete"), CM),
    ("lambda_s", "lambda_s", "Size effect factor λs", "strength", "", "Lowers the shear strength of deep sections without stirrups.", "0.95 for d = 12 in.; 1.0 to d = 10 in.", (ACI, "22.5.5.1.3", "Size effect factor"), "The footing takes 1.0 (13.2.6.2)."),
    ("es", "Es", "Modulus of the bars", "strength", "psi", "Stiffness of the reinforcement.", "29,000,000 psi.", (ACI, "20.2.2.2", "Modulus of elasticity of reinforcement"), ""),
    ("ec", "Ec", "Modulus of the concrete", "strength", "psi", "Stiffness of the concrete, for deflection and slenderness.", "3,605,000 psi for 4,000 psi concrete.", (ACI, "19.2.2.1", "Modulus of elasticity of concrete"), ""),
    ("fr", "fr", "Modulus of rupture", "strength", "psi", "Bending stress at which the concrete cracks.", "474 psi for 4,000 psi concrete.", (ACI, "19.2.3.1", "Modulus of rupture"), ""),
    ("k_stem", "k", "Effective length factor of the stem", "strength", "", "For the magnifier on a stem that carries a load on top.", "2.1 with a footing that turns a little; 2.0 in theory.", (ACI, "6.6.4.4.2", "Critical buckling load"), ""),
    ("bdns", "beta_ds", "Part of the load that is sustained", "strength", "", "Softens the stem for creep in the magnifier.", "1.0: soil pushes all the time.", (ACI, "6.6.4.4.4", "Effective stiffness (EI)eff"), ""),
    ("phi_k", "phi_K", "Stiffness reduction in the magnifier", "strength", "", "Allows for a member weaker than calculated.", "0.75.", (ACI, "6.6.4.5.2", "Moment magnification"), ""),
    ("p_lim", "Pcap", "Axial limit of the slender-wall method", "strength", "", "Pu over f′c Ag may not pass this at midheight.", "0.06.", (ACI, "11.8.1.1", "Limits of the slender-wall method"), ""),
    ("deflection", "defl", "Deflection limit, height over", "strength", "", "The wall may bow by its height over this under service load.", "150; 360 behind a brittle finish.", (ACI, "11.8.1.1", "Limits of the slender-wall method"), ""),
    ("rho_v", "rho_v", "Vertical steel of the wall", "minimums", "", "Least steel area over the gross area of the wall.", "0.0018 in a cantilever stem, 0.0012 in a basement wall with #5 bars.", (ACI, "11.6.1", "Minimum wall reinforcement"), ""),
    ("rho_h", "rho_h", "Horizontal steel of the wall", "minimums", "", "Least steel area over the gross area of the wall.", "0.0020 with #5 bars; 0.0050 for a watertight wall.", (ACI, "11.6.1", "Minimum wall reinforcement"), "Raise it where cracks would be seen or would leak."),
    ("rho_f", "rho_f", "Steel across the footing", "minimums", "", "Least steel area over the gross area of the footing.", "0.0018.", (ACI, "7.6.1.1", "Minimum flexural reinforcement"), ""),
    ("rho_long", "rho_l", "Steel along the footing", "minimums", "", "Least steel area over the gross area of the footing.", "0.0018.", (ACI, "24.4.3.2", "Shrinkage and temperature reinforcement"), ""),
    ("s_wall", "smax", "Largest bar spacing, wall", "minimums", "in", "Both ways, before crack control.", "18 in., or 3h if less; 12 in. is a common office limit.", (ACI, "11.7.2.1", "Maximum spacing of longitudinal reinforcement"), ""),
    ("s_ftg", "sfmax", "Largest bar spacing, footing", "minimums", "in", "Bars across the footing.", "18 in., or 3h if less.", (ACI, "7.7.2.3", "Maximum spacing"), ""),
    ("fs_share", "fsr", "Bar stress for crack control, over fy", "minimums", "", "Service stress in the bars. A lower one lets them sit wider apart. Blank: worked out from the service moment, not above ⅔ of fy.", "0.2 to 0.667.", (ACI, "24.3.2", "Bar spacing for crack control"), ""),
    ("h_min", "hmin", "Least wall thickness", "minimums", "in", "The designer goes no thinner, and the sheet fails a thinner wall.", "8 in. for room for dowels; 10 in. where two curtains are poured.", (ACI, "11.3.1.1", "Minimum wall thickness"), ""),
    ("b_min", "Bmin", "Least footing width", "minimums", "in", "The designer goes no narrower.", "24 in.: one excavator bucket.", ("", "", "Practice."), ""),
    ("proj_min", "amin", "Least footing past each face", "minimums", "in", "Room to set forms and dowels.", "6 in.", ("", "", "Practice."), ""),
    ("hf_min", "hfmin", "Least footing thickness", "minimums", "in", "The designer goes no thinner.", "10 in.: 3 in. of cover, a bar, and 6 in. above it.", ("", "", "Practice."), ""),
    ("d_min", "dmin", "Least effective depth of the footing", "minimums", "in", "From the bottom bars to the top of the footing.", "6 in.", (ACI, "13.3.1.2", "Depth of footing above bottom reinforcement"), ""),
    ("cover_ground", "cg", "Cover cast against earth", "minimums", "in", "What the cover under the footing is checked against.", "3 in.; 2 in. on a mud slab.", (ACI, "20.5.1.3.1", "Specified concrete cover"), ""),
    ("cover_face", "cf", "Cover on formed faces", "minimums", "in", "What the wall covers and the top of the footing are checked against.", "2 in. for #6 and larger, 1.5 in. for smaller.", (ACI, "20.5.1.3.1", "Specified concrete cover"), ""),
    ("ldh", "ldh", "Hook development length", "minimums", "in", "Embedment the hooked bars need in the footing.", "8.5 in. for #5 at 12 in. in 4,000 psi concrete.", (ACI, "25.4.3.1", "Development of standard hooks"), "Shorter with ties around the hooks, or where there is more steel than needed (25.4.10)."),
    ("ld", "ld", "Straight development length", "minimums", "in", "For the lap of the dowels and the cutoff of base bars.", "19 in. for #5 in 4,000 psi concrete.", (ACI, "25.4.2.4", "Development of deformed bars in tension"), "Epoxy-coated bars need 1.2 to 1.5 times as much."),
    ("lap", "lap", "Lap over development length", "minimums", "", "Class B is 1.3; Class A, 1.0, needs half the bars lapped elsewhere.", "1.3.", (ACI, "25.5.2.1", "Lap splices of deformed bars in tension"), ""),
];

/// The boxes for the engineer's own values, and the reason for them.
pub(crate) fn own_inputs() -> Vec<InputSpec> {
    let is = |path: &str, v: serde_json::Value| When::is(path, &[v]);
    let cant = || is("/kind", json!("Cantilever"));
    let prop = || is("/kind", json!("Propped"));
    let shakes = || When::is_not("/soil/seismic", &[json!("None"), json!("IncludedInReport")]);
    let mut v = vec![why("coefficients")];
    v.extend(OWN.iter().map(|&(field, symbol, label, card, unit, help, example, (code, loc, title), note)| {
        let dim = match unit {
            "in" => Dim::Length,
            "psi" => Dim::Pressure,
            _ => Dim::Ratio,
        };
        let mut s = own(field, symbol, label, card, unit, dim).help(help).example(example);
        s = if code.is_empty() { s.basis(title) } else { s.code(ClauseRef::new(code, loc, title)) };
        if !note.is_empty() {
            s = s.note(note);
        }
        s = match field {
            "kp" | "fs_passive" => s.when(cant().and(is("/cant/passive", json!(true)))),
            "dk" | "arm" => s.when(shakes()),
            "half" => s.when(cant().and(shakes()).and(is("/soil/inertia", json!(true)))),
            "asd_h" => s.when(cant().and(is("/cant/both_sides", json!(true)))),
            "fs_seismic" | "e_div_t" | "asd_w" | "asd_e" | "q_up" | "f_h_rev" | "f_s_w" | "f_w" | "f_w_with" | "k_stem" | "bdns" | "s_ftg" | "fs_share" | "lap" => s.when(cant()),
            "phi_p" | "p_lim" | "deflection" => s.when(prop()),
            _ => s,
        };
        s.drives(match card {
            "coefficients" => &[MOMENT, SHEAR, BEARING, OVERTURNING, SLIDING],
            "margins" => &[BEARING, OVERTURNING, SLIDING],
            "factors" | "strength" => &[MOMENT, SHEAR],
            _ => &[],
        })
    }));
    v
}
