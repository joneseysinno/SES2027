//! Inputs and pictures for the wood beam and header. One field per row;
//! member fields show for the member kind picked.

use serde_json::{Value, json};
use ses_calc::loads::{LoadList, RowRule};
use ses_calc::schema::{Choice, ClauseRef, Group, InputSpec, Kind, NamedCell, Schema, When};
use ses_calc::sketch::{Anchor, Fill, Item, LoadKind, Probe, Series, Sketch, Stroke, Unit, View};
use ses_calc::units::Dim;
use ses_wood::beam::{BearsOn, ComboCheck, MemberKind, Support, PositionsTo, letter, reactions_under, WoodBeamInput, WoodBeamResult, check_beam, entered_loads};

pub const GOVERNING: &[&str] = &["Bending", "Shear", "Bearing", "Live deflection", "Total deflection"];

fn nds(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("nds-2024", loc, title)
}

fn ibc(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("ibc-2024", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

/// The bearing support table: one row per support (ADR 0127).
fn support_table() -> InputSpec {
    let on = |kinds: &[&str]| When::is("/on", &kinds.iter().map(|k| json!(k)).collect::<Vec<_>>());
    let choice = |v: &str, label: &str, about: &str| Choice { value: json!(v), label: label.into(), about: about.into() };
    let columns = vec![
        InputSpec::new("/label", "Support", "span", Kind::Text { multiline: false }).help("A name or grid line. Blank: A, B, C from left to right, as the picture shows."),
        InputSpec::new("/x_ft", "Position", "span", Kind::number(Dim::Length, "ft"))
            .help("Along the beam from the first support, measured as \"Positions to\" says. With two supports measured face to face, the second one's position is the opening."),
        InputSpec::new(
            "/on",
            "Bears on",
            "span",
            Kind::Choice {
                options: vec![
                    choice("jack_studs", "Jack studs", "Studs of a wood wall under the beam, 1.5 in of bearing each."),
                    choice("post", "Post", "Its depth along the beam is the bearing length. The beam's own Fc⊥ governs."),
                    choice("plate", "Wood plate", "A plate or sill; its Fc⊥ is checked too."),
                    choice("hard", "Concrete", "Concrete, masonry or steel: only the beam's own Fc⊥ is checked."),
                    choice("hanger", "Hanger", "A face-mount hanger. The beam ends at the face, so only an end support can be one. The hanger's own rating is the maker's."),
                ],
            },
        )
        .help("The softer of the beam and the studs or plate governs bearing.")
        .code(nds("3.10", "Design for bearing"))
        .drives(GOVERNING),
        num("/studs", "Studs", "span", "", Dim::Ratio).help("Jack studs under the beam. 0 = Auto: as many 1.5 in studs as bearing needs.").when(on(&["jack_studs"])),
        num("/length_in", "Bearing", "span", "in", Dim::Length)
            .help("Bearing length along the beam: the post's depth (3.5 in for a 4x, 5.5 in for a 6x), the plate or wall seat, or the hanger seat.")
            .when(on(&["post", "plate", "hard", "hanger"])),
        InputSpec::new("/species", "Stud or plate species", "span", Kind::choice(&ses_wood::lumber::species_choices()))
            .help("Fc⊥ of the studs or plate (No.2 and stud grades share it).")
            .when(on(&["jack_studs", "plate"]))
            .drives(GOVERNING),
    ];
    InputSpec::new("/supports", "Supports", "span", Kind::Table { columns, blank: serde_json::to_value(Support::default()).unwrap_or_default() })
        .help("One row per support. Two are a simple span; each one more adds a span.")
        .code(nds("3.2.1", "Span of bending members"))
}

/// Positions an expression may name: `opening` (the second support, as a
/// header's opening is) and `x1`, `x2`, ... by row.
fn support_names() -> Vec<NamedCell> {
    let mut out = vec![NamedCell::new("opening", "/supports/1/x_ft", "Opening (position of support 2)", "ft")];
    out.extend((0..12).map(|k| NamedCell::new(&format!("x{}", k + 1), &format!("/supports/{k}/x_ft"), &format!("Position of support {}", k + 1), "ft")));
    out
}

pub fn schema() -> Schema {
    let mut inputs = vec![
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
        .code(nds("3.2.1", "Span of bending members"))
        .drives(GOVERNING),
        num("/overhang_left_ft", "Overhang past the first support", "span", "ft", Dim::Length).help("From the first reaction to the left end of the beam. Zero: the beam stops at the support."),
        num("/overhang_right_ft", "Overhang past the last support", "span", "ft", Dim::Length).help("From the last reaction to the right end of the beam. Zero: the beam stops at the support."),
    ];
    inputs.extend([
        num("/unbraced_ft", "Unbraced length of top edge", "span", "ft", Dim::Length)
            .symbol("ℓu")
            .help("Zero when joists, rafters, or sheathing brace the top edge along its length.")
            .code(nds("3.3.3", "Beam stability factor"))
            .code(nds("Table 3.3.3", "Effective length for bending members"))
            .advanced(),
        InputSpec::new("/bottom_unbraced_ft", "Unbraced length of bottom edge", "span", Kind::Number { dim: Dim::Length, unit: "ft".into(), min: Some(0.0), max: None, optional: true })
            .help("The bottom edge is in compression over a support the beam runs across, and along an overhang. Blank: the longest span or overhang. Zero: braced along its length. Not used on a simple span.")
            .code(nds("3.3.3", "Beam stability factor"))
            .drives(GOVERNING)
            .advanced(),
        InputSpec::new(
            "/span_rule",
            "Span measured",
            "span",
            Kind::choice(&[
                ("center_of_bearing", "Centre to centre of the bearing provided"),
                ("half_required", "Opening + half the bearing required at the two ends (NDS 3.2.1, shorter)"),
            ]),
        )
        .when(When::is("/positions_to", &[json!("near_face")]))
        .code(nds("3.2.1", "Span of bending members"))
        .drives(GOVERNING)
        .advanced(),
        InputSpec::new("/self_weight", "Add beam weight", "loads", Kind::Toggle).drives(GOVERNING).advanced(),
        InputSpec::new("/max_width_in", "Widest section that fits", "size", Kind::number(Dim::Length, "in"))
            .help("3.5 in for a 2x4 wall, 5.5 in for a 2x6 wall. Zero: any width."),
        InputSpec::new("/max_depth_in", "Deepest section that fits", "size", Kind::number(Dim::Length, "in"))
            .help("The room between the opening and the plates or floor above. Zero: any depth."),
        InputSpec::new("/wet", "Wet service", "size", Kind::Toggle)
            .help("Over 19% moisture in service (16% for glulam): exposed or in contact with concrete or soil.")
            .code(nds("Table 4A", "Wet service factor"))
            .code(nds("Table 5A", "Glulam wet service factor"))
            .drives(GOVERNING)
            .advanced(),
        InputSpec::new("/incised", "Incised (treated sawn)", "size", Kind::Toggle)
            .help("Applies to sawn lumber and timbers.")
            .code(nds("4.3.8", "Incising factor"))
            .drives(GOVERNING)
            .advanced(),
        InputSpec::new("/repetitive", "Plies share load (Cr)", "size", Kind::Toggle)
            .help("Three or more plies in contact, fastened together. Off by default: many engineers do not take Cr for a built-up beam.")
            .code(nds("4.3.9", "Repetitive member factor"))
            .code(nds("8.3.7", "Repetitive member factor for SCL"))
            .drives(GOVERNING)
            .advanced(),
        num("/live_limit", "Transient limit L/", "deflection", "", Dim::Ratio).code(ibc("Table 1604.3", "Deflection limits")),
        num("/total_limit", "Total limit L/", "deflection", "", Dim::Ratio),
        InputSpec::new(
            "/total_basis",
            "Total deflection uses",
            "deflection",
            Kind::choice(&[
                ("dead_plus_live", "D + transient"),
                ("half_dead", "0.5D + transient (IBC 1604.3 note d, dry)"),
                ("creep", "Kcr·D + transient (NDS 3.5.2 creep)"),
            ]),
        )
        .code(nds("3.5.2", "Long-term loading"))
        .drives(GOVERNING)
        .advanced(),
    ]);
    Schema {
        loads: vec![
            LoadList::new("/loads", "Loads", "", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")])
                .rows(RowRule::Kind)
                .tapers(),
        ],
        named_cells: support_names(),
        one_picture: Some("elevation".into()),
        groups: vec![
            Group::new("span", "Bearing supports").view("supports").note(
                "One row per support: where it is and what the beam bears on. Two supports are a simple span; fill the empty row to add a span. Jack studs left at 0 are Auto: as many as bearing needs. Each span is checked centre to centre of the bearing.",
            ),
            Group::new("loads", "Loads").view("loads").report("elevation").note(
                "One list: an area load (psf × load width), a line load over the whole beam or from–to (plf), or a point load at x (lb). The tapered kinds take a second value, at To: the load runs straight from one to the other. x, from and to are measured from the first support; left of it is negative. Add a building surface to follow the project's loads. Wind and seismic are drawn and not added to the gravity combinations.",
            ),
            Group::new("size", "Size these").view("section").note(
                "Tick the families to size. The table below checks every section of each and the sheet follows the lightest that passes (Suggested) until you click Use on one. Tick Option on others the contractor may build: each prints with the results.",
            ),
            Group::new("deflection", "Deflection").view("deflected").note(
                "Transient is live, snow, or roof live (the largest of the combinations). IBC Table 1604.3: floors L/360 and L/240; roofs with no ceiling L/240 and L/180. Headers under brittle finishes often use L/600.",
            ),
        ],
        inputs,
        sketch: false,
        layout: None,
    }
}

pub fn views(i: &WoodBeamInput) -> Vec<View> {
    let r = check_beam(i);
    vec![
        View { id: "supports".into(), title: "Supports, bearing, spans and beam length".into(), sketch: supports(i, r.as_ref().ok()) },
        View { id: "loads".into(), title: "Loads as entered (service)".into(), sketch: loads(i, r.as_ref().ok()) },
        View { id: "elevation".into(), title: "Loads as entered (service) and reactions".into(), sketch: elevation(i, r.as_ref().ok()) },
        View { id: "section".into(), title: "Section".into(), sketch: section(i, r.as_ref().ok()) },
        View { id: "diagrams".into(), title: "Shear, moment, and deflection".into(), sketch: diagrams(i, r.as_ref().ok()) },
        View { id: "factors".into(), title: "Section and the adjustment factors applied".into(), sketch: factors(i, r.as_ref().ok()) },
        View { id: "deflected".into(), title: "Deflected shape against the limits".into(), sketch: deflected(i, r.as_ref().ok()) },
    ]
}

/// The section with the NDS factors this run applies, so a service switch
/// shows what it changed.
fn factors(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let mut sk = section(i, r);
    if let Some(r) = r {
        let f = &r.factors;
        let g = |x: f64| format!("{x:.3}");
        sk.warnings.push(format!("On Fb: CM {} · Ct {} · Ci {} · CF or CV {} · Cr {}", g(f.cm_fb), g(f.ct), g(f.ci_fb), g(f.cf * f.cv), g(f.cr)));
        sk.warnings.push(format!("On Fv: CM {} · Ct {} · Ci {}", g(f.cm_fv), g(f.ct), g(f.ci_fb)));
        sk.warnings.push(format!("On Fc⊥: CM {} · Ct {}. On E and Emin: CM {} · Ct {} · Ci {}", g(f.cm_fc_perp), g(f.ct), g(f.cm_e), g(f.ct), g(f.ci_e)));
    }
    sk
}

/// Where a span or overhang moves the most, down or up, `(x, Δ)`.
fn farthest(d: &ses_wood::beam::Deflection, seg: &ses_calc::continuous::Segment) -> (f64, f64) {
    d.shape.iter().chain(&d.shape_up).filter(|p| seg.holds(p.0)).copied().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap_or((seg.x0, 0.0))
}

/// The upper line of the picture, in pieces long enough to show as dashes.
fn dashes(d: &ses_wood::beam::Deflection, l: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (q, p) in d.shape_up.iter().enumerate() {
        // A support, where two spans meet, and the ends stay.
        let ends = q == 0 || q + 1 == d.shape_up.len() || d.shape_up[q + 1].0 == p.0 || d.shape_up[q - 1].0 == p.0;
        if ends || out.last().is_none_or(|o| p.0 - o.0 >= l / 50.0) {
            out.push(*p);
        }
    }
    out
}

/// What the lines of a deflection picture over several spans are.
const REACH: &str = "Solid: the most the beam goes down at each point, with live and snow load on the spans that make it worst there. Dashed: the least it goes down, or the most it goes up. All spans do not reach this at the same time.";

/// The total deflected shape, exaggerated, with the two limits.
fn deflected(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the deflection.".into()], ..Default::default() };
    };
    let line_of = &r.geometry.line;
    let (lo, hi) = (line_of.start, line_of.end);
    let l = (hi - lo).max(0.5);
    let dfl = &r.deflection;
    let peak = dfl.shape.iter().chain(&dfl.shape_up).map(|p| p.1.abs()).fold(0.0, f64::max).max(1e-9);
    let k = 0.12 * l / peak;
    let mut items = vec![line([lo, 0.0], [hi, 0.0], Stroke::Hidden)];
    for (e, x) in line_of.supports.iter().enumerate() {
        items.push(Item::Region { id: format!("support-{}", letter(e).to_lowercase()), points: vec![[*x, 0.0], [x - 0.03 * l, -0.05 * l], [x + 0.03 * l, -0.05 * l]], fill: Fill::Concrete });
    }
    for w in dfl.shape.windows(2) {
        items.push(line([w[0].0, -w[0].1 * k], [w[1].0, -w[1].1 * k], Stroke::Outline));
    }
    for w in dashes(dfl, l).windows(2) {
        items.push(line([w[0].0, -w[0].1 * k], [w[1].0, -w[1].1 * k], Stroke::Hidden));
    }
    let ts = 0.032 * l;
    if r.geometry.is_continuous() {
        // Each span's own largest, where it happens.
        for (n, (seg, s)) in line_of.segments().iter().zip(&dfl.spans).enumerate() {
            let (x, d) = farthest(dfl, seg);
            items.push(note(format!("total-{n}"), [x, -d * k + ts * if d < 0.0 { 0.6 } else { -1.2 }], format!("{:.3} in (limit {:.3})", s.total_in, s.total_limit_in), ts, Anchor::Middle));
        }
    }
    let mid = (lo + hi) / 2.0;
    // The span (or twice the overhang) each limit is taken over.
    let over = |at: usize| match dfl.spans.get(at) {
        Some(s) if r.geometry.is_continuous() => format!(", {} (L = {:.2} ft)", s.name, s.limit_ft),
        _ => String::new(),
    };
    let total = format!("Δ total {:.3} in ≤ L/{} = {:.3} in{}", dfl.total_in, trim(i.total_limit), dfl.total_limit_in, over(dfl.total_at));
    let live = format!("Δ transient {:.3} in ≤ L/{} = {:.3} in ({}){}", dfl.live_in, trim(i.live_limit), dfl.live_limit_in, dfl.live_combo, over(dfl.live_at));
    let mut warnings = Vec::new();
    if r.geometry.is_continuous() {
        // The drawing has each span's own total; the governing ones go below.
        let word = |ok: bool, t: String| if ok { t } else { t.replace('≤', ">") };
        warnings.push(format!("Governing: {}. {}.", word(dfl.total_in <= dfl.total_limit_in, total), word(dfl.live_in <= dfl.live_limit_in, live)));
        warnings.push(format!("Shape exaggerated. {REACH}"));
    } else {
        items.push(note("total".into(), [mid, -0.12 * l - 2.2 * ts], total, ts, Anchor::Middle));
        items.push(note("live".into(), [mid, -0.12 * l - 3.6 * ts], live, ts, Anchor::Middle));
        warnings.push("Shape exaggerated.".into());
    }
    Sketch { items, warnings, ..Default::default() }
}

/// Opening, beam length and span in one line; every span when there are
/// more.
pub fn lengths_text(g: &ses_wood::beam::Geometry) -> String {
    use ses_wood::beam::ft_in;
    if !g.is_continuous() {
        return format!("opening {} · beam {} · span {:.2} ft", ft_in(g.opening_ft), ft_in(g.beam_length_ft), g.span_ft);
    }
    let parts: Vec<String> = g.line.segments().iter().enumerate().map(|(k, s)| format!("{} {:.2} ft", g.segment_name(k), s.length())).collect();
    format!("{} · beam {}", parts.join(" · "), ft_in(g.beam_length_ft))
}

fn trim(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 { format!("{x:.0}") } else { format!("{x:.2}") }
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<WoodBeamInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&WoodBeamInput::default()),
    }
}

fn n0(x: f64) -> String {
    let r = x.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if r < 0 { format!("-{out}") } else { out }
}

fn rect(id: String, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id, points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn note(id: String, at: [f64; 2], text: String, size: f64, anchor: Anchor) -> Item {
    Item::Note { id, at, text, size, anchor }
}

/// The supports, the beam over them, and what it bears on at each (studs drawn
/// 1.5 in each, a post at its depth), with the beam length, the opening
/// and the span. No loads: the Loads pod draws those.
pub fn supports(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    picture(i, r, Show::Supports, None, None)
}

/// The loads as entered, on the beam and its supports: what the Loads pod is
/// responsible for. No reactions and no beam sizes: those follow from the
/// section, which has its own pod. The report prints [`elevation`].
pub fn loads(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    picture(i, r, Show::Loads, None, None)
}

/// The loads as entered, like a load diagram from a beam program: one
/// labelled band per distributed load over its extent (name, load width,
/// what was entered and the plf it makes), the beam's own weight at the
/// bottom, point loads as arrows as long as their load, a ruler of the
/// distance from the first support, and the reactions. Drawn from
/// [`entered_loads`], so every edit moves it, even while the check cannot
/// run.
pub fn elevation(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let gov = r.and_then(|r| r.combos.iter().find(|c| c.name == r.governing_combo));
    picture(i, r, Show::Body, None, gov.map(|c| (c, c.r.as_slice())))
}

/// The free body of one combination: each load factored and added, on the
/// spans where it makes the largest moment, and the reactions that hold
/// them up.
pub fn free_body(i: &WoodBeamInput, r: &WoodBeamResult, c: &ComboCheck) -> Sketch {
    body_of(i, r, Placed { c, on: &c.on, r: c.r.clone() })
}

/// The same with the loads placed for the design shear.
pub fn shear_body(i: &WoodBeamInput, r: &WoodBeamResult, c: &ComboCheck) -> Sketch {
    body_of(i, r, Placed { c, on: &c.on_v, r: reactions_under(i, r, &c.k, &c.on_v).unwrap_or_else(|_| c.r.clone()) })
}

fn body_of(i: &WoodBeamInput, r: &WoodBeamResult, p: Placed) -> Sketch {
    picture(i, Some(r), Show::Body, Some(&p), Some((p.c, &p.r)))
}

const CASE_NAMES: [&str; 4] = ["D", "L", "S", "Lr"];

/// What `k` makes of `v` (D, L, S, Lr), and how ("1.0D + 0.7S").
fn factored(k: [f64; 4], v: [f64; 4]) -> (f64, String) {
    let total = (0..4).map(|c| k[c] * v[c]).sum();
    let parts: Vec<String> = (0..4)
        .filter(|c| k[*c] != 0.0 && v[*c] != 0.0)
        .map(|c| if k[c] == 1.0 { CASE_NAMES[c].to_string() } else { format!("{}{}", trim(k[c]), CASE_NAMES[c]) })
        .collect();
    (total, parts.join(" + "))
}

/// "D 15, S 30 psf; W 10 psf (not in gravity combinations)".
/// A tapered amount says both ends: "S 40 to 0 psf".
fn amounts_text(amounts: &[ses_wood::beam::EnteredAmount]) -> String {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    let mut other = Vec::new();
    for a in amounts {
        let unit = if a.unit.is_empty() { "plf".to_string() } else { a.unit.clone() };
        let value = match a.to {
            Some(to) if to != a.value => format!("{} to {}", trim(a.value), trim(to)),
            _ => trim(a.value),
        };
        if a.not_gravity {
            other.push(format!("{} {value} {unit}", a.case));
            continue;
        }
        match groups.iter_mut().find(|(u, _)| *u == unit) {
            Some((_, v)) => v.push(format!("{} {value}", a.case)),
            None => groups.push((unit, vec![format!("{} {value}", a.case)])),
        }
    }
    let mut out: Vec<String> = groups.into_iter().map(|(u, v)| format!("{} {u}", v.join(", "))).collect();
    if !other.is_empty() {
        out.push(format!("{} (not in gravity combinations)", other.join(", ")));
    }
    out.join("; ")
}

/// The line load by case: "D 120, S 280 plf", with both ends when it tapers
/// ("D 120 to 0, S 280 to 0 plf").
fn plf_text(w: [f64; 4], w_to: [f64; 4]) -> String {
    let parts: Vec<String> = (0..4).filter(|c| w[*c] != 0.0 || w_to[*c] != 0.0).map(|c| format!("{} {}", CASE_NAMES[c], ends(w[c], w_to[c]))).collect();
    if parts.is_empty() { "0 plf".into() } else { format!("{} plf", parts.join(", ")) }
}

/// "120", or "120 to 0" when the two ends differ.
fn ends(a: f64, b: f64) -> String {
    if n0(a) == n0(b) { n0(a) } else { format!("{} to {}", n0(a), n0(b)) }
}

/// A distributed load over `x0`–`x1` standing on `y`, as high at each end as
/// its share of `h`.
fn band(id: String, x0: f64, x1: f64, y: f64, h: f64, share: [f64; 2]) -> Item {
    Item::Region { id, points: vec![[x0, y], [x1, y], [x1, y + h * share[1]], [x0, y + h * share[0]]], fill: Fill::Diagram }
}

/// The height a band is drawn to at `x`: every gravity case added, or for
/// wind and seismic alone their amounts.
fn height_at(b: &ses_wood::beam::EnteredBand, x: f64) -> f64 {
    if b.w.iter().chain(&b.w_to).any(|w| *w != 0.0) {
        return b.w_at(x).iter().sum();
    }
    let t = if b.to_ft > b.from_ft { (x - b.from_ft) / (b.to_ft - b.from_ft) } else { 0.0 };
    let at = |a: f64, z: f64| a + (z - a) * t;
    let width = if b.width_ft != b.width_to_ft { at(b.width_ft, b.width_to_ft) } else { 1.0 };
    if b.amounts.iter().all(|m| m.value == 0.0 && m.to.unwrap_or(0.0) == 0.0) {
        // Nothing typed yet: the load width alone gives the shape.
        return width;
    }
    b.amounts.iter().map(|m| at(m.value, m.to.unwrap_or(m.value))).sum::<f64>() * width
}

/// Whether tapered band `b` starts where `a` ends, or the other way round: a
/// gable wall in two rows. They stand side by side, on one scale.
fn meets(a: &ses_wood::beam::EnteredBand, b: &ses_wood::beam::EnteredBand) -> bool {
    let touch = (a.to_ft - b.from_ft).abs() < 1e-6 || (b.to_ft - a.from_ft).abs() < 1e-6;
    a.is_tapered() && b.is_tapered() && touch
}

/// The geometry of the result, or a first guess while the check cannot run.
fn geometry_of(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> ses_wood::beam::Geometry {
    r.map(|r| r.geometry.clone()).unwrap_or_else(|| ses_wood::beam::first_layout(i))
}

/// What a picture of the beam shows. Each pod shows its own part; the report
/// shows the whole free body.
#[derive(Clone, Copy, PartialEq)]
enum Show {
    /// The beam, its supports and its dimensions.
    Supports,
    /// The beam, its supports and the loads on it.
    Loads,
    /// The free body: supports, loads, reactions and dimensions.
    Body,
}

/// Where the beam and its supports sit, in feet on the axis the loads are
/// measured on (zero at the first support, unless it was given a position).
struct Frame {
    g: ses_wood::beam::Geometry,
    /// The loaded length: from the first reaction to the last, and past
    /// them over an overhang.
    lo: f64,
    hi: f64,
    /// Both edges of each support, left to right.
    edge: Vec<[f64; 2]>,
    /// Ends of the beam.
    x: [f64; 2],
    /// Beam length, the size everything drawn is a part of.
    s: f64,
    /// Depth of the beam and height of a support, as drawn.
    h: f64,
    sh: f64,
    ts: f64,
}

impl Frame {
    fn of(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Frame {
        let g = geometry_of(i, r);
        let rows = i.in_order();
        let n = g.line.supports.len();
        let edge: Vec<[f64; 2]> = (0..n)
            .map(|k| {
                let (x, face, lb) = (g.line.supports[k], g.face_in[k] / 12.0, g.bearing_in[k] / 12.0);
                match (rows[k].1.on == BearsOn::Hanger, k == 0) {
                    // A hanger seat is inside the opening.
                    (true, true) => [x, x + lb],
                    (true, false) => [x - lb, x],
                    (false, true) => [x + face - lb, x + face],
                    (false, false) => [x - face, x - face + lb],
                }
            })
            .collect();
        let (lo, hi) = (g.line.start, g.line.end.max(g.line.start + 0.5));
        // The beam covers a bearing it stops on.
        let x = [edge.first().map_or(lo, |e| e[0].min(lo)), edge.last().map_or(hi, |e| e[1].max(hi))];
        let s = (x[1] - x[0]).max(0.5);
        let depth_in = r.map(|r| r.section.d).unwrap_or(11.25);
        Frame { g, lo, hi, edge, x, s, h: (depth_in / 12.0).clamp(0.035 * s, 0.07 * s), sh: 0.10 * s, ts: 0.028 * s }
    }

    fn mid(&self) -> f64 {
        (self.lo + self.hi) / 2.0
    }

    /// "0 to 12 ft", the length a load can sit on.
    fn extent(&self) -> String {
        format!("{} to {} ft from the first support", trim(self.lo), trim(self.hi))
    }
}

/// One combination with its loads placed: the factors on each length of
/// beam (live load may be on some spans only), and what holds it up.
struct Placed<'a> {
    c: &'a ComboCheck,
    on: &'a [[f64; 4]],
    r: Vec<f64>,
}

impl Placed<'_> {
    /// The factors on each length of the beam: `(from, to, factors)`.
    fn factors(&self, f: &Frame) -> Vec<(f64, f64, [f64; 4])> {
        let segs = f.g.line.segments();
        segs.iter().enumerate().map(|(n, s)| (s.x0, s.x1, std::array::from_fn(|c| self.c.k[c] * self.on.get(n).map_or(1.0, |o| o[c])))).collect()
    }
}

fn picture(i: &WoodBeamInput, r: Option<&WoodBeamResult>, show: Show, placed: Option<&Placed>, react: Option<(&ComboCheck, &[f64])>) -> Sketch {
    let f = Frame::of(i, r);
    let mut sk = Sketch { items: vec![rect("member".into(), f.x[0], 0.0, f.x[1], f.h, Fill::Structure)], ..Default::default() };
    draw_supports(&mut sk, i, &f, show);
    if show == Show::Supports {
        // With loads on it the picture is a diagram, not a drawing to scale.
        sk.unit = Unit::Feet;
    }
    if show != Show::Supports {
        draw_loads(&mut sk, i, r, &f, show, placed);
        draw_ruler(&mut sk, &f, show);
    }
    if let Some((c, react)) = react {
        draw_reactions(&mut sk, &f, c, react);
    }
    if show != Show::Loads {
        draw_dims(&mut sk, i, &f, show);
    }
    sk
}

/// What the beam bears on at each support, at true width, under the name
/// its row in the table shows.
fn draw_supports(sk: &mut Sketch, i: &WoodBeamInput, f: &Frame, show: Show) {
    let (g, s, h, sh, ts) = (&f.g, f.s, f.h, f.sh, f.ts);
    let last = f.edge.len().saturating_sub(1);
    for (e, (_, sup)) in i.in_order().into_iter().enumerate() {
        let [a, b] = f.edge[e];
        let name = &g.names[e];
        let id = |n: &str| format!("support-{}-{n}", letter(e).to_lowercase());
        let what = match sup.on {
            BearsOn::JackStuds => {
                let n = g.studs[e].max(1) as usize;
                let w = (b - a) / n as f64;
                for k in 0..n {
                    sk.items.push(rect(id(&format!("stud-{k}")), a + k as f64 * w, -sh, a + (k + 1) as f64 * w, 0.0, Fill::Structure));
                }
                format!("{n} jack{}", if sup.studs < 1.0 { " (Auto)" } else { "" })
            }
            BearsOn::Post => {
                sk.items.push(rect(id("post"), a, -sh, b, 0.0, Fill::Structure));
                format!("post {}\"", (g.bearing_in[e] * 100.0).round() / 100.0)
            }
            BearsOn::Plate => {
                sk.items.push(rect(id("plate"), a, -0.25 * sh, b, 0.0, Fill::Structure));
                sk.items.push(rect(id("below"), a, -sh, b, -0.25 * sh, Fill::Concrete));
                String::new()
            }
            BearsOn::Hard => {
                sk.items.push(rect(id("wall"), a, -sh, b, 0.0, Fill::Concrete));
                String::new()
            }
            BearsOn::Hanger => {
                let (face, out) = if e == 0 { (a, -0.04 * s) } else { (b, 0.04 * s) };
                sk.items.push(rect(id("girder"), face.min(face + out), -sh, face.max(face + out), h * 1.6, Fill::Structure));
                sk.items.push(line([a, -0.01 * s], [b, -0.01 * s], Stroke::Outline));
                "hanger".into()
            }
        };
        // Its name and what it is, inside the opening beside it.
        // A crowded free body leaves the rest to the supports' own picture.
        let text = if what.is_empty() || (show == Show::Body && last > 1) { name.clone() } else { format!("{name}: {what}") };
        let (x, anchor) = if e == last && e > 0 { (a - 0.02 * s, Anchor::End) } else { (b + 0.02 * s, Anchor::Start) };
        sk.items.push(note(id("t"), [x, -0.5 * sh], text, ts, anchor));
    }
}

/// Every load as entered, stacked on the beam; factored, and on the lengths
/// it is placed on, for a combination.
fn draw_loads(sk: &mut Sketch, i: &WoodBeamInput, r: Option<&WoodBeamResult>, f: &Frame, show: Show, placed: Option<&Placed>) {
    let (lo, hi, s, h, ts) = (f.lo, f.hi, f.s, f.h, f.ts);
    let parts = placed.map(|p| p.factors(f));
    // Loads, stacked above the beam: the beam's own weight first.
    let mut kinds = std::collections::BTreeMap::new();
    let mut tint = |id: String, w: &[f64]| {
        if let Some(kind) = if placed.is_some() { Some(LoadKind::Combined) } else { LoadKind::of_cases(w) } {
            kinds.insert(id, kind);
        }
    };
    let e = entered_loads(i, &f.g.line);
    let self_plf = if i.self_weight { r.map(|r| r.section.weight_plf).unwrap_or(0.0) } else { 0.0 };
    let bh = 0.08 * s;
    let gap = 0.012 * s;
    // Over a tapered band, for its label: on the band the slope would cross it.
    let strip = 0.055 * s;
    let mut y = h + gap;
    let own = show == Show::Loads && i.self_weight;
    if own || self_plf > 0.0 {
        sk.items.push(rect("self".into(), lo, y, hi, y + bh, Fill::Diagram));
        tint("self".into(), &[1.0]);
        let text = match placed.map(|p| p.c.k) {
            // How heavy it is belongs to the section's pod.
            _ if own => "Self-weight: D, from the section".to_string(),
            Some(k) => format!("Self-weight: {} × {:.1} = {} plf", trim(k[0]), self_plf, n0(k[0] * self_plf)),
            None => format!("Self-weight: D {:.1} plf", self_plf),
        };
        sk.items.push(note("self-t".into(), [f.mid(), y + bh / 2.0], text, ts, Anchor::Middle));
        y += bh + gap;
    }
    let mut bands: Vec<&ses_wood::beam::EnteredBand> = e.bands.iter().filter(|b| b.full).collect();
    bands.extend(e.bands.iter().filter(|b| !b.full));
    // What the band drawn last was, and the height it stands on.
    let mut before: Option<(&ses_wood::beam::EnteredBand, f64)> = None;
    for (n, b) in bands.iter().copied().enumerate() {
        let (a, z) = (b.from_ft.clamp(lo, hi), b.to_ft.clamp(lo, hi));
        if !b.full && (b.from_ft < lo || b.from_ft >= hi || b.to_ft > hi + 1e-9) {
            sk.warnings.push(format!("{} runs past the beam ({}).", b.label, f.extent()));
        }
        let width = if b.width_ft != b.width_to_ft {
            format!("load width {} to {} ft, ", trim(b.width_ft), trim(b.width_to_ft))
        } else if b.width_ft > 0.0 {
            format!("load width {} ft, ", trim(b.width_ft))
        } else {
            String::new()
        };
        let at = if b.full { String::new() } else { format!(" [{} to {} ft]", trim(b.from_ft), trim(b.to_ft)) };
        let none = b.w.iter().chain(&b.w_to).all(|w| *w == 0.0);
        let tapered = b.is_tapered();
        // The band, or for a combination its parts of one intensity: a live
        // load is left off the spans where it would help.
        let mut runs: Vec<(f64, f64, String, [f64; 2])> = Vec::new();
        match &parts {
            // What it makes on the beam; how it was entered is in its row.
            None => runs.push((a, z, if none { amounts_text(&b.amounts) } else { plf_text(b.w, b.w_to) }, [height_at(b, a), height_at(b, z)])),
            Some(parts) => {
                for (x0, x1, k) in parts {
                    let (x0, x1) = (x0.max(a), x1.min(z));
                    if x1 <= x0 {
                        continue;
                    }
                    let (w, how) = factored(*k, b.w_at(x0));
                    let (w1, how1) = factored(*k, b.w_at(x1));
                    if w.abs().max(w1.abs()) < 1e-9 {
                        continue;
                    }
                    // A case that is zero at one end is still in the sum.
                    let how = if how1.len() > how.len() { how1 } else { how };
                    match runs.last_mut() {
                        // The next length under the same factors: one band.
                        Some(last) if (last.1 - x0).abs() < 1e-9 && last.2 == how => {
                            last.1 = x1;
                            last.3[1] = w1;
                        }
                        _ => runs.push((x0, x1, how, [w, w1])),
                    }
                }
            }
        }
        if parts.is_some() {
            for run in &mut runs {
                run.2 = format!("{} = {} plf", run.2, ends(run.3[0], run.3[1]));
            }
        }
        if runs.is_empty() {
            continue;
        }
        // A tapered band is as high as its load, on its own scale, or on one
        // scale with the band it meets, which stands beside it.
        let peak = |b: &ses_wood::beam::EnteredBand| -> f64 {
            let ends = [b.from_ft.max(lo), b.to_ft.min(hi)];
            match &parts {
                None => ends.map(|x| height_at(b, x).abs()).into_iter().fold(0.0, f64::max),
                Some(parts) => parts.iter().flat_map(|(_, _, k)| ends.map(|x| factored(*k, b.w_at(x)).0.abs())).fold(0.0, f64::max),
            }
        };
        let beside = before.filter(|(p, _)| meets(p, b));
        let other = beside.map(|(p, _)| p).or(bands.get(n + 1).copied().filter(|q| meets(b, q)));
        let top = peak(b).max(other.map_or(0.0, peak));
        let share = |w: f64| if !tapered || top <= 0.0 { 1.0 } else { (w.abs() / top).min(1.0) };
        if let Some((_, row)) = beside {
            y = row;
        }
        before = Some((b, y));
        sk.tips.insert(format!("band-{}", b.row), format!("{}{at}: {width}{} = {}", b.label, amounts_text(&b.amounts), plf_text(b.w, b.w_to)));
        for (n, (a, z, text, w)) in runs.into_iter().enumerate() {
            if z <= a {
                continue;
            }
            let id = if n == 0 { format!("band-{}", b.row) } else { format!("band-{}-{n}", b.row) };
            sk.items.push(band(id.clone(), a, z, y, bh, w.map(share)));
            // Wind and seismic are drawn in their colors, though no
            // gravity combination takes them.
            let other = |case: &str| if b.amounts.iter().any(|a| a.not_gravity && a.case == case) { 1.0 } else { 0.0 };
            let case = |k: usize| b.w[k].abs().max(b.w_to[k].abs());
            tint(id.clone(), &[case(0), case(1), case(2), case(3), other("W"), other("E")]);
            sk.items.push(Item::Label { id: format!("{id}-t"), at: [(a + z) / 2.0, if tapered { y + bh + strip / 2.0 } else { y + bh / 2.0 }], text: if text.is_empty() { format!("{}{at}", b.label) } else { format!("{}{at}: {text}", b.label) }, input: Some(format!("/loads/{}", b.row)) });
        }
        y += bh + gap + if tapered { strip } else { 0.0 };
    }
    // Point loads: arrows onto the top of the beam, through the bands,
    // longer for a larger load.
    let factors_at = |x: f64| parts.as_ref().map(|p| p.iter().find(|(x0, x1, _)| x >= *x0 && x < *x1).or(p.last()).map_or([0.0; 4], |(_, _, k)| *k));
    let total = |p: &ses_wood::beam::EnteredPoint| match factors_at(p.x_ft) {
        Some(k) => factored(k, p.p).0,
        None => p.p.iter().map(|x| x.max(0.0)).sum(),
    };
    let pmax = e.points.iter().map(total).fold(0.0, f64::max).max(1.0);
    let clear = y - h + 0.03 * s;
    for p in &e.points {
        let t = total(p);
        if !(lo..=hi).contains(&p.x_ft) {
            sk.warnings.push(format!("{} at {} ft is off the beam ({}).", p.label, trim(p.x_ft), f.extent()));
            continue;
        }
        if t <= 0.0 {
            continue;
        }
        let len = clear + 0.16 * s * t / pmax;
        let text = match factors_at(p.x_ft) {
            None => format!("{} @ {} ft: {}", p.label, trim(p.x_ft), amounts_text(&p.amounts)),
            Some(k) => format!("{} = {} lb ({})", p.label, n0(t), factored(k, p.p).1),
        };
        tint(format!("p-{}", p.row), &p.p);
        sk.items.push(Item::Arrow { id: format!("p-{}", p.row), at: [p.x_ft, h], dir: [0.0, -len], text, input: Some(format!("/loads/{}/x_ft", p.row)) });
    }
    if e.bands.is_empty() && e.points.is_empty() && placed.is_none() {
        sk.warnings.push("No loads yet: add an area, line or point load.".into());
    }
    sk.loads.append(&mut kinds);
}

/// Where the ruler is drawn: under the supports, and the reactions when the
/// picture has them.
fn ruler_y(f: &Frame, show: Show) -> f64 {
    -f.sh - if show == Show::Body { 0.17 } else { 0.03 } * f.s
}

/// Distance from the first support, where x, from and to are measured.
fn draw_ruler(sk: &mut Sketch, f: &Frame, show: Show) {
    let (lo, hi, ts, yr) = (f.lo, f.hi, f.ts, ruler_y(f, show));
    let l = hi - lo;
    let step = if l <= 12.0 { 1.0 } else if l <= 30.0 { 2.0 } else if l <= 75.0 { 5.0 } else { 10.0 };
    sk.items.push(line([lo, yr], [hi, yr], Stroke::Outline));
    // (+ 0.0: a tick at zero is not "-0".)
    let first = (lo / step - 1e-9).ceil() * step + 0.0;
    let mut x = first;
    while x <= hi + 1e-9 {
        sk.items.push(line([x, yr], [x, yr - 0.6 * ts], Stroke::Outline));
        sk.items.push(note(format!("tick-{}", (x * 10.0).round() as i64), [x, yr - 1.8 * ts], trim(x), 0.8 * ts, Anchor::Middle));
        x += step;
    }
    if (hi - (x - step)).abs() > 0.2 * step {
        sk.items.push(line([hi, yr], [hi, yr - 0.6 * ts], Stroke::Outline));
    }
    if (first - lo).abs() > 0.2 * step {
        sk.items.push(line([lo, yr], [lo, yr - 0.6 * ts], Stroke::Outline));
    }
    let from = if f.g.line.supports.first().is_none_or(|x| x.abs() < 1e-9) { "Distance from the first support (ft)" } else { "Position along the beam (ft)" };
    sk.items.push(note("ruler".into(), [f.mid(), yr - 3.2 * ts], from.into(), ts, Anchor::Middle));
}

/// The forces that hold the beam up in one combination; a support that
/// holds the beam down is drawn pulling.
fn draw_reactions(sk: &mut Sketch, f: &Frame, c: &ComboCheck, r: &[f64]) {
    let (s, sh) = (f.s, f.sh);
    for (e, (x, v)) in f.g.line.supports.iter().zip(r).enumerate() {
        let name = &f.g.names[e];
        let id = format!("r-{}", letter(e).to_lowercase());
        sk.loads.insert(id.clone(), LoadKind::Reaction);
        let (at, dir) = if *v < -0.5 { ([*x, -sh - 0.13 * s], -0.13 * s) } else { ([*x, -sh], 0.13 * s) };
        sk.items.push(Item::Arrow { id, at, dir: [0.0, dir], text: if f.edge.len() > 2 { format!("{} lb", n0(*v)) } else { format!("R_{name} = {} lb", n0(*v)) }, input: None });
    }
    sk.warnings.push(format!("Reactions for {}.", c.name));
}

/// Clear lengths, spans and beam length, under everything. The one the
/// engineer typed goes to its row.
fn draw_dims(sk: &mut Sketch, i: &WoodBeamInput, f: &Frame, show: Show) {
    let (g, ts, sh) = (&f.g, f.ts, f.sh);
    let yd = if show == Show::Body { ruler_y(f, show) - 7.0 * ts } else { -sh - 3.0 * ts };
    let rows = i.in_order();
    let typed = |k: usize, rule: PositionsTo| (i.positions_to == rule).then(|| rows.get(k + 1).map(|(row, _)| format!("/supports/{row}/x_ft"))).flatten();
    let mut dim = |id: String, a: f64, b: f64, row: f64, text: String, input: Option<String>| {
        let y = yd - row * 3.2 * ts;
        sk.items.push(Item::Dim { id, a: [a, y], b: [b, y], offset: 0.0, text, input });
    };
    let one = !g.is_continuous();
    for (k, (e, clear)) in f.edge.windows(2).zip(g.clear_ft()).enumerate() {
        // A hanger seat is inside the opening: the opening runs to its face.
        let a = if rows[k].1.on == BearsOn::Hanger { e[0][0] } else { e[0][1] };
        let b = if rows[k + 1].1.on == BearsOn::Hanger { e[1][1] } else { e[1][0] };
        let (id, word) = if one { ("opening".to_string(), "opening") } else { (format!("clear-{k}"), "clear") };
        dim(id, a, b, 0.0, format!("{word} {}", ses_wood::beam::ft_in(clear)), typed(k, PositionsTo::NearFace));
    }
    let mut span = 0;
    for (k, seg) in g.line.segments().iter().enumerate() {
        if seg.overhang {
            let (id, path) = if k == 0 { ("overhang-left", "/overhang_left_ft") } else { ("overhang-right", "/overhang_right_ft") };
            dim(id.into(), seg.x0, seg.x1, 1.0, format!("{} ft", trim(seg.length())), Some(path.into()));
            continue;
        }
        let (id, text) = if one { ("span".to_string(), format!("L = {:.2} ft (span)", seg.length())) } else { (format!("span-{span}"), format!("L = {:.2} ft", seg.length())) };
        dim(id, seg.x0, seg.x1, 1.0, text, typed(span, PositionsTo::Center));
        span += 1;
    }
    dim("length".into(), f.x[0], f.x[1], 2.0, format!("beam {}", ses_wood::beam::ft_in(g.beam_length_ft)), None);
}

/// The cross-section: each ply drawn, with b and d.
pub fn section(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the section.".into()], ..Default::default() };
    };
    let (b, d) = (r.section.b, r.section.d);
    let plies = match i.member {
        MemberKind::Glulam => 1,
        _ => i.plies.round().max(1.0) as usize,
    };
    let pw = b / plies as f64;
    let mut items: Vec<Item> = (0..plies)
        .map(|k| rect(format!("ply-{k}"), k as f64 * pw, 0.0, (k + 1) as f64 * pw, d, Fill::Structure))
        .collect();
    if i.member == MemberKind::Glulam {
        // Lamination lines every 1.5 in.
        let mut y = 1.5;
        while y < d - 0.1 {
            items.push(line([0.0, y], [b, y], Stroke::Hidden));
            y += 1.5;
        }
    }
    let ts = 0.06 * d.max(b);
    items.push(Item::Dim { id: "b".into(), a: [0.0, 0.0], b: [b, 0.0], offset: -0.12 * d, text: format!("b = {b:.3} in"), input: Some("/width_in".into()) });
    items.push(Item::Dim { id: "d".into(), a: [b, 0.0], b: [b, d], offset: -0.15 * d.max(b), text: format!("d = {d:.3} in"), input: Some("/depth_in".into()) });
    items.push(note("label".into(), [b / 2.0, d + 0.12 * d], r.section.label.clone(), ts, Anchor::Middle));
    Sketch { items, warnings: vec![], unit: Unit::Inches, ..Default::default() }
}

/// Shear and moment of the combination that governs bending, and the
/// deflected shape used for the total limit.
pub fn diagrams(_i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the diagrams.".into()], ..Default::default() };
    };
    let st = &r.stations;
    let (Some(first), Some(last)) = (st.first(), st.last()) else {
        return Sketch::default();
    };
    let (lo, l) = (first.x, last.x);
    let s = (l - lo).max(0.5);
    let dh = 0.12 * s;
    let ts = 0.045 * s;
    let gap = 0.14 * s;
    let vmax = st.iter().map(|p| p.v.abs()).fold(0.0, f64::max);
    let mmax = st.iter().map(|p| p.m.abs()).fold(0.0, f64::max);
    let dmax = r.deflection.shape.iter().chain(&r.deflection.shape_up).map(|p| p.1.abs()).fold(0.0, f64::max);
    let mut items = Vec::new();
    let rows: [(&str, f64, String); 3] = [
        ("V", 0.0, format!("V max = {} lb ({})", n0(vmax), r.governing_combo)),
        ("M", -(2.0 * dh + gap), format!("M max = {} ft·lb ({})", n0(mmax), r.governing_combo)),
        ("Δ", -(4.0 * dh + 2.0 * gap), format!("Δ total = {:.3} in (limit {:.3} in)", r.deflection.total_in, r.deflection.total_limit_in)),
    ];
    for (k, (name, base, text)) in rows.iter().enumerate() {
        items.push(line([lo, *base], [l, *base], Stroke::Outline));
        // The supports the beam runs over.
        for x in r.geometry.line.supports.iter().filter(|x| **x > lo + 1e-9 && **x < l - 1e-9) {
            items.push(line([*x, base - 0.25 * dh], [*x, base + 0.25 * dh], Stroke::Hidden));
        }
        let pts: Vec<[f64; 2]> = match k {
            0 if vmax > 0.0 => st.iter().map(|p| [p.x, base + dh * p.v / vmax]).collect(),
            1 if mmax > 0.0 => st.iter().map(|p| [p.x, base + dh * p.m / mmax]).collect(),
            2 if dmax > 0.0 => r.deflection.shape.iter().map(|p| [p.0, base - dh * p.1 / dmax]).collect(),
            _ => Vec::new(),
        };
        if !pts.is_empty() {
            let mut poly = vec![[pts[0][0], *base]];
            poly.extend(pts);
            poly.push([l, *base]);
            items.push(Item::Region { id: format!("{name}-diag"), points: poly, fill: Fill::Diagram });
        }
        if k == 2 && dmax > 0.0 {
            for w in dashes(&r.deflection, s).windows(2) {
                items.push(line([w[0].0, base - dh * w[0].1 / dmax], [w[1].0, base - dh * w[1].1 / dmax], Stroke::Hidden));
            }
        }
        items.push(note(format!("{name}-name"), [lo - 0.04 * s, *base], (*name).into(), ts * 1.2, Anchor::End));
        // The largest value stands at the point where it happens.
        let far = |x: &f64, y: f64| (y.abs(), *x, y);
        let peak = match k {
            0 => st.iter().map(|p| far(&p.x, p.v / vmax.max(1e-12))).max_by(|a, b| a.0.total_cmp(&b.0)),
            1 => st.iter().map(|p| far(&p.x, p.m / mmax.max(1e-12))).max_by(|a, b| a.0.total_cmp(&b.0)),
            _ => r.deflection.shape.iter().chain(&r.deflection.shape_up).map(|p| far(&p.0, -p.1 / dmax.max(1e-12))).max_by(|a, b| a.0.total_cmp(&b.0)),
        };
        let (_, x, y) = peak.unwrap_or((0.0, (lo + l) / 2.0, 0.0));
        items.push(note(format!("{name}-note"), [x, base + dh * y + 0.03 * s * if y < 0.0 { -1.0 } else { 1.0 }], text.clone(), ts, Anchor::Middle));
        // The largest moment the other way, where the beam runs over a
        // support.
        if k == 1
            && r.geometry.is_continuous()
            && let Some(p) = st.iter().filter(|p| p.m * y < 0.0).max_by(|a, b| a.m.abs().total_cmp(&b.m.abs()))
            && p.m.abs() > 0.02 * mmax
        {
            let up = if p.m < 0.0 { -1.0 } else { 1.0 };
            items.push(note("M-other".into(), [p.x, base + dh * p.m / mmax + 0.03 * s * up], format!("{} ft·lb", n0(p.m)), ts, Anchor::Middle));
        }
    }
    // Read V, M and the deflection anywhere along the beam.
    let bent = |x: f64| {
        let sh = &r.deflection.shape;
        let k = sh.partition_point(|p| p.0 < x).clamp(1, sh.len().max(2) - 1);
        match (sh.get(k - 1), sh.get(k)) {
            (Some(a), Some(b)) if b.0 > a.0 => a.1 + (b.1 - a.1) * ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0),
            (Some(a), _) => a.1,
            _ => 0.0,
        }
    };
    let series = |name: &str, unit: &str, values: Vec<f64>| Series { name: name.into(), unit: unit.into(), values };
    let probe = Some(Probe {
        up: false,
        at: st.iter().map(|p| p.x).collect(),
        name: "x".into(),
        unit: "ft".into(),
        series: vec![
            series("V", "lb", st.iter().map(|p| p.v).collect()),
            series("M", "ft·lb", st.iter().map(|p| p.m).collect()),
            series("Δ", "in", st.iter().map(|p| bent(p.x)).collect()),
        ],
    });
    let warnings = if r.geometry.is_continuous() {
        vec![format!("V and M are for {} with the load placed for the largest bending ratio, so a span without live load shows little.", r.governing_combo), format!("Δ. {REACH}")]
    } else {
        vec![]
    };
    Sketch { items, warnings, probe, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood_beam::WoodBeamCalc;
    use ses_calc::Method;

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let blank = serde_json::to_value(WoodBeamInput::default()).unwrap();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&WoodBeamInput::default());
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        for spec in &s.inputs {
            assert!(s.groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
            assert!(blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            if let Some(id) = &spec.sketch {
                let drawn = pictures.iter().any(|v| v.sketch.items.iter().any(|item| item.id() == Some(id.as_str())));
                assert!(drawn, "sketch {id} is not drawn");
            }
            for d in &spec.drives {
                assert!(GOVERNING.contains(&d.as_str()), "{d}");
            }
        }
        let out = WoodBeamCalc.evaluate(ses_calc::Inputs::new(&blank, &Default::default())).unwrap();
        let labels: Vec<_> = out.governing.iter().map(|g| g.label.clone()).collect();
        assert_eq!(labels, GOVERNING);
        for v in &pictures {
            assert!(v.sketch.bounds().is_some(), "{} is empty", v.id);
        }
    }

    #[test]
    fn choosing_a_psl_sets_its_ply() {
        let mut v = serde_json::to_value(WoodBeamInput::default()).unwrap();
        WoodBeamCalc.edit(&mut v, "/member", json!("scl"));
        WoodBeamCalc.edit(&mut v, "/scl", json!("psl-2.2e-2900"));
        let i: WoodBeamInput = serde_json::from_value(v).unwrap();
        assert_eq!((i.ply_width_in, i.plies), (3.5, 1.0));
    }

    #[test]
    fn the_load_pod_shows_supports_and_loads_only() {
        let g: Value = serde_json::from_str(include_str!("../../../../crates/ses-calcs/goldens/wood.beam/header_on_studs_and_hanger.json")).unwrap();
        let v = views_value(&g["input"]);
        let ids = |id: &str| v.iter().find(|v| v.id == id).unwrap().sketch.items.iter().filter_map(|i| i.id().map(String::from)).collect::<Vec<_>>();
        let (pod, body) = (ids("loads"), ids("elevation"));
        assert!(pod.iter().any(|i| i.starts_with("support-")) && pod.iter().any(|i| i.starts_with("band-")));
        for only_in_report in ["r-a", "r-b", "opening", "span", "length"] {
            assert!(!pod.iter().any(|i| i == only_in_report), "{only_in_report}");
            assert!(body.iter().any(|i| i == only_in_report), "{only_in_report}");
        }
        // The report prints the whole free body where the pod shows the loads.
        let s = schema();
        let loads = s.groups.iter().find(|g| g.id == "loads").unwrap();
        assert_eq!((loads.view.as_deref(), loads.report.as_deref()), (Some("loads"), Some("elevation")));
    }
}
