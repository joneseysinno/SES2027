//! Inputs and pictures for the wood beam and header. One field per row;
//! member fields show for the member kind picked.

use serde_json::{Value, json};
use ses_calc::loads::{LoadList, RowRule};
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::sketch::{Anchor, Fill, Item, LoadKind, Probe, Series, Sketch, Stroke, Unit, View};
use ses_calc::units::Dim;
use ses_wood::beam::{BearsOn, ComboCheck, MemberKind, WoodBeamInput, WoodBeamResult, check_beam, entered_loads};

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

fn end_inputs(end: &str, label: &str, extra: Option<When>) -> Vec<InputSpec> {
    let on_path = format!("/{end}/on");
    let with = |w: When| match extra.clone() {
        Some(e) => e.and(w),
        None => w,
    };
    let on = |kinds: &[&str]| When::is(&on_path, &kinds.iter().map(|k| json!(k)).collect::<Vec<_>>());
    let mut first = InputSpec::new(
        &on_path,
        &format!("{label} bears on"),
        "span",
        Kind::choice(&[
            ("jack_studs", "Jack studs in a wood wall (1.5 in each)"),
            ("post", "A post (its depth along the beam)"),
            ("plate", "A wood plate or sill"),
            ("hard", "Concrete, masonry or steel (beam Fc⊥ only)"),
            ("hanger", "A face-mount hanger (beam ends at the face)"),
        ]),
    )
    .help("The softer of the beam and studs or plate governs bearing. A hanger's own rating is the maker's.")
    .code(nds("3.10", "Design for bearing"))
    .drives(GOVERNING);
    if let Some(e) = extra.clone() {
        first = first.when(e);
    }
    vec![
        first,
        num(&format!("/{end}/studs"), &format!("{label} jack studs"), "span", "", Dim::Ratio)
            .help("0 = Auto: as many 1.5 in studs as bearing needs. The bearing length is studs × 1.5 in.")
            .when(with(on(&["jack_studs"]))),
        InputSpec::new(&format!("/{end}/species"), &format!("{label} stud or plate species"), "span", Kind::choice(&ses_wood::lumber::species_choices()))
            .help("Fc⊥ of the studs or plate (No.2 and stud grades share it).")
            .when(with(on(&["jack_studs", "plate"])))
            .drives(GOVERNING),
        num(&format!("/{end}/length_in"), &format!("{label} bearing length"), "span", "in", Dim::Length)
            .symbol("ℓb")
            .help("Along the beam: the post's depth (3.5 in for a 4x, 5.5 in for a 6x), the plate or wall seat, or the hanger seat.")
            .when(with(on(&["post", "plate", "hard", "hanger"]))),
    ]
}

pub fn schema() -> Schema {
    let not_same = When::is("/same_ends", &[json!(false)]);
    let mut inputs = vec![
        num("/opening_ft", "Opening", "span", "ft", Dim::Length)
            .symbol("opening")
            .help("Clear, face to face of the supports (the rough opening for a header). The beam is longer by the bearing at each end; the span checked is centre to centre of the bearing.")
            .sketch("opening"),
        InputSpec::new("/same_ends", "Both ends the same", "span", Kind::Toggle).help("Off to give the right end (B) its own support."),
    ];
    inputs.extend(end_inputs("left", "End A", None));
    inputs.extend(end_inputs("right", "End B", Some(not_same)));
    inputs.extend([
        num("/unbraced_ft", "Unbraced length of top edge", "span", "ft", Dim::Length)
            .symbol("ℓu")
            .help("Zero when joists, rafters, or sheathing brace the top edge along its length.")
            .code(nds("3.3.3", "Beam stability factor"))
            .code(nds("Table 3.3.3", "Effective length for bending members"))
            .advanced(),
        InputSpec::new(
            "/span_rule",
            "Span measured",
            "span",
            Kind::choice(&[
                ("center_of_bearing", "Centre to centre of the bearing provided"),
                ("half_required", "Opening + half the bearing required each end (NDS 3.2.1, shorter)"),
            ]),
        )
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
                .rows(RowRule::Kind),
        ],
        groups: vec![
            Group::new("span", "Opening and supports").view("supports").note(
                "Enter the clear opening and what each end bears on. Jack studs left at 0 are Auto: as many as bearing needs. The beam is the opening plus the bearing at each end; it is checked over the span centre to centre of the bearing.",
            ),
            Group::new("loads", "Loads").view("loads").report("elevation").note(
                "One list: an area load (psf × load width), a line load over the span or from–to (plf), or a point load at x (lb). x, from and to are measured from the left reaction. Add a building surface to follow the project's loads. Wind and seismic are drawn and not added to the gravity combinations.",
            ),
            Group::new("size", "Size these").view("section").note(
                "Tick the families to size. The table on the right checks every section of each and the sheet follows the lightest that passes (Suggested) until you click Use on one.",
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
        View { id: "supports".into(), title: "Opening, bearing, beam length and span".into(), sketch: supports(i, r.as_ref().ok()) },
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

/// The total deflected shape, exaggerated, with the two limits.
fn deflected(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the deflection.".into()], ..Default::default() };
    };
    let l = r.geometry.span_ft.max(0.5);
    let dfl = &r.deflection;
    let peak = dfl.shape.iter().map(|p| p.1.abs()).fold(0.0, f64::max).max(1e-9);
    let k = 0.12 * l / peak;
    let mut items = vec![
        line([0.0, 0.0], [l, 0.0], Stroke::Hidden),
        Item::Region { id: "support-left".into(), points: vec![[0.0, 0.0], [-0.03 * l, -0.05 * l], [0.03 * l, -0.05 * l]], fill: Fill::Concrete },
        Item::Region { id: "support-right".into(), points: vec![[l, 0.0], [l - 0.03 * l, -0.05 * l], [l + 0.03 * l, -0.05 * l]], fill: Fill::Concrete },
    ];
    for w in dfl.shape.windows(2) {
        items.push(line([w[0].0, -w[0].1.abs() * k], [w[1].0, -w[1].1.abs() * k], Stroke::Outline));
    }
    let ts = 0.032 * l;
    items.push(note("total".into(), [l / 2.0, -0.12 * l - 2.2 * ts], format!("Δ total {:.3} in ≤ L/{} = {:.3} in", dfl.total_in, trim(i.total_limit), dfl.total_limit_in), ts, Anchor::Middle));
    items.push(note("live".into(), [l / 2.0, -0.12 * l - 3.6 * ts], format!("Δ transient {:.3} in ≤ L/{} = {:.3} in ({})", dfl.live_in, trim(i.live_limit), dfl.live_limit_in, dfl.live_combo), ts, Anchor::Middle));
    Sketch { items, warnings: vec!["Shape exaggerated.".into()], ..Default::default() }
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

/// The opening, the beam over it, and what each end bears on (studs drawn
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
/// distance from the left reaction, and the reactions. Drawn from
/// [`entered_loads`], so every edit moves it, even while the check cannot
/// run.
pub fn elevation(i: &WoodBeamInput, r: Option<&WoodBeamResult>) -> Sketch {
    let gov = r.and_then(|r| r.combos.iter().find(|c| c.name == r.governing_combo));
    picture(i, r, Show::Body, None, gov)
}

/// The free body of one combination: each load factored and added, and the
/// reactions that hold them up.
pub fn free_body(i: &WoodBeamInput, r: &WoodBeamResult, c: &ComboCheck) -> Sketch {
    picture(i, Some(r), Show::Body, Some(c.k), Some(c))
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
fn amounts_text(amounts: &[ses_wood::beam::EnteredAmount]) -> String {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    let mut other = Vec::new();
    for a in amounts {
        let unit = if a.unit.is_empty() { "plf".to_string() } else { a.unit.clone() };
        if a.not_gravity {
            other.push(format!("{} {} {unit}", a.case, trim(a.value)));
            continue;
        }
        match groups.iter_mut().find(|(u, _)| *u == unit) {
            Some((_, v)) => v.push(format!("{} {}", a.case, trim(a.value))),
            None => groups.push((unit, vec![format!("{} {}", a.case, trim(a.value))])),
        }
    }
    let mut out: Vec<String> = groups.into_iter().map(|(u, v)| format!("{} {u}", v.join(", "))).collect();
    if !other.is_empty() {
        out.push(format!("{} (not in gravity combinations)", other.join(", ")));
    }
    out.join("; ")
}

fn plf_text(w: [f64; 4]) -> String {
    let parts: Vec<String> = (0..4).filter(|c| w[*c] != 0.0).map(|c| format!("{} {}", CASE_NAMES[c], n0(w[c]))).collect();
    if parts.is_empty() { "0 plf".into() } else { format!("{} plf", parts.join(", ")) }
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

/// Where the beam and its supports sit, in feet from the left reaction.
struct Frame {
    g: ses_wood::beam::Geometry,
    /// The span.
    l: f64,
    /// Faces of the opening, and ends of the beam.
    face: [f64; 2],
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
        let l = g.span_ft.max(0.5);
        let hanger = i.ends().map(|e| e.on == BearsOn::Hanger);
        let face = [g.face_in[0] / 12.0, l - g.face_in[1] / 12.0];
        let x0 = if hanger[0] { 0.0 } else { face[0] - g.bearing_in[0] / 12.0 };
        let x1 = if hanger[1] { l } else { face[1] + g.bearing_in[1] / 12.0 };
        let s = (x1 - x0).max(0.5);
        let depth_in = r.map(|r| r.section.d).unwrap_or(11.25);
        Frame { g, l, face, x: [x0, x1], s, h: (depth_in / 12.0).clamp(0.035 * s, 0.07 * s), sh: 0.10 * s, ts: 0.028 * s }
    }
}

fn picture(i: &WoodBeamInput, r: Option<&WoodBeamResult>, show: Show, k: Option<[f64; 4]>, react: Option<&ComboCheck>) -> Sketch {
    let f = Frame::of(i, r);
    let mut sk = Sketch { items: vec![rect("member".into(), f.x[0], 0.0, f.x[1], f.h, Fill::Structure)], ..Default::default() };
    draw_supports(&mut sk, i, &f);
    if show == Show::Supports {
        // With loads on it the picture is a diagram, not a drawing to scale.
        sk.unit = Unit::Feet;
    }
    if show != Show::Supports {
        draw_loads(&mut sk, i, r, &f, show, k);
        draw_ruler(&mut sk, &f, show);
    }
    if let Some(c) = react {
        draw_reactions(&mut sk, &f, c);
    }
    if show != Show::Loads {
        draw_dims(&mut sk, &f, show);
    }
    sk
}

/// What the beam bears on at each end, at true width.
fn draw_supports(sk: &mut Sketch, i: &WoodBeamInput, f: &Frame) {
    let Frame { g, l, face: [face_a, face_b], x: [x0, x1], s, h, sh, ts } = f;
    let (l, face_a, face_b, x0, x1, s, h, sh, ts) = (*l, *face_a, *face_b, *x0, *x1, *s, *h, *sh, *ts);
    let ends = i.ends();
    let hanger = [ends[0].on == BearsOn::Hanger, ends[1].on == BearsOn::Hanger];
    // What each support is, inside the opening beside it.
    let beside = |items: &mut Vec<Item>, id: String, e: usize, a: f64, b: f64, text: String| {
        let (x, anchor) = if e == 0 { (b + 0.02 * s, Anchor::Start) } else { (a - 0.02 * s, Anchor::End) };
        items.push(note(id, [x, -0.5 * sh], text, ts, anchor));
    };
    // Supports at true width.
    for e in 0..2 {
        let lb = g.bearing_in[e] / 12.0;
        let (a, b) = if e == 0 { if hanger[0] { (0.0, lb) } else { (x0, face_a) } } else if hanger[1] { (l - lb, l) } else { (face_b, x1) };
        let id = |n: &str| format!("support-{}-{n}", ["a", "b"][e]);
        match ends[e].on {
            BearsOn::JackStuds => {
                let n = g.studs[e].max(1) as usize;
                let w = (b - a) / n as f64;
                for k in 0..n {
                    sk.items.push(rect(id(&format!("stud-{k}")), a + k as f64 * w, -sh, a + (k + 1) as f64 * w, 0.0, Fill::Structure));
                }
                let auto = if ends[e].studs < 1.0 { " (Auto)" } else { "" };
                beside(&mut sk.items, id("t"), e, a, b, format!("{n} jack{auto}"));
            }
            BearsOn::Post => {
                sk.items.push(rect(id("post"), a, -sh, b, 0.0, Fill::Structure));
                beside(&mut sk.items, id("t"), e, a, b, format!("post {}\"", trim(g.bearing_in[e])));
            }
            BearsOn::Plate => {
                sk.items.push(rect(id("plate"), a, -0.25 * sh, b, 0.0, Fill::Structure));
                sk.items.push(rect(id("below"), a, -sh, b, -0.25 * sh, Fill::Concrete));
            }
            BearsOn::Hard => sk.items.push(rect(id("wall"), a, -sh, b, 0.0, Fill::Concrete)),
            BearsOn::Hanger => {
                let face = if e == 0 { 0.0 } else { l };
                let out = if e == 0 { -0.04 * s } else { 0.04 * s };
                sk.items.push(rect(id("girder"), face.min(face + out), -sh, face.max(face + out), h * 1.6, Fill::Structure));
                sk.items.push(line([a, -0.01 * s], [b, -0.01 * s], Stroke::Outline));
                beside(&mut sk.items, id("t"), e, a, b, "hanger".into());
            }
        }
    }
}

/// Every load as entered, stacked on the beam; factored by `k` when given.
fn draw_loads(sk: &mut Sketch, i: &WoodBeamInput, r: Option<&WoodBeamResult>, f: &Frame, show: Show, k: Option<[f64; 4]>) {
    let (l, s, h, ts) = (f.l, f.s, f.h, f.ts);
    // Loads, stacked above the beam: the beam's own weight first.
    let mut kinds = std::collections::BTreeMap::new();
    let mut tint = |id: String, w: &[f64]| {
        if let Some(kind) = if k.is_some() { Some(LoadKind::Combined) } else { LoadKind::of_cases(w) } {
            kinds.insert(id, kind);
        }
    };
    let e = entered_loads(i, l);
    let self_plf = if i.self_weight { r.map(|r| r.section.weight_plf).unwrap_or(0.0) } else { 0.0 };
    let bh = 0.08 * s;
    let gap = 0.012 * s;
    let mut y = h + gap;
    let own = show == Show::Loads && i.self_weight;
    if own || self_plf > 0.0 {
        sk.items.push(rect("self".into(), 0.0, y, l, y + bh, Fill::Diagram));
        tint("self".into(), &[1.0]);
        let text = match k {
            // How heavy it is belongs to the section's pod.
            _ if own => "Self-weight: D, from the section".to_string(),
            Some(k) => format!("Self-weight: {} × {:.1} = {} plf", trim(k[0]), self_plf, n0(k[0] * self_plf)),
            None => format!("Self-weight: D {:.1} plf", self_plf),
        };
        sk.items.push(note("self-t".into(), [l / 2.0, y + bh / 2.0], text, ts, Anchor::Middle));
        y += bh + gap;
    }
    let mut bands: Vec<&ses_wood::beam::EnteredBand> = e.bands.iter().filter(|b| b.full).collect();
    bands.extend(e.bands.iter().filter(|b| !b.full));
    for b in bands {
        let (a, z) = (b.from_ft.clamp(0.0, l), b.to_ft.clamp(0.0, l));
        if !b.full && (b.from_ft < 0.0 || b.from_ft >= l || b.to_ft > l + 1e-9) {
            sk.warnings.push(format!("{} runs past the span (0 to {} ft from the left reaction).", b.label, trim(l)));
        }
        let width = if b.width_ft > 0.0 { format!("load width {} ft, ", trim(b.width_ft)) } else { String::new() };
        let at = if b.full { String::new() } else { format!(" [{} to {} ft]", trim(b.from_ft), trim(b.to_ft)) };
        if k.is_some_and(|k| factored(k, b.w).0.abs() < 1e-9) {
            continue;
        }
        let none = b.w.iter().all(|w| *w == 0.0);
        sk.tips.insert(format!("band-{}", b.row), format!("{}{at}: {width}{} = {}", b.label, amounts_text(&b.amounts), plf_text(b.w)));
        // What it makes on the beam; how it was entered is in its row.
        let text = match k {
            None => format!("{}{at}: {}", b.label, if none { amounts_text(&b.amounts) } else { plf_text(b.w) }),
            Some(k) => {
                let (w, how) = factored(k, b.w);
                format!("{}{at}: {how} = {} plf", b.label, n0(w))
            }
        };
        if z > a {
            sk.items.push(rect(format!("band-{}", b.row), a, y, z, y + bh, Fill::Diagram));
            // Wind and seismic are drawn in their colors, though no
            // gravity combination takes them.
            let other = |case: &str| if b.amounts.iter().any(|a| a.not_gravity && a.case == case && a.value != 0.0) { 1.0 } else { 0.0 };
            tint(format!("band-{}", b.row), &[b.w[0], b.w[1], b.w[2], b.w[3], other("W"), other("E")]);
            sk.items.push(Item::Label { id: format!("band-{}-t", b.row), at: [(a + z) / 2.0, y + bh / 2.0], text, input: Some(format!("/loads/{}", b.row)) });
        }
        y += bh + gap;
    }
    // Point loads: arrows onto the top of the beam, through the bands,
    // longer for a larger load.
    let total = |p: &ses_wood::beam::EnteredPoint| match k {
        Some(k) => factored(k, p.p).0,
        None => p.p.iter().map(|x| x.max(0.0)).sum(),
    };
    let pmax = e.points.iter().map(total).fold(0.0, f64::max).max(1.0);
    let clear = y - h + 0.03 * s;
    for p in &e.points {
        let t = total(p);
        if !(0.0..=l).contains(&p.x_ft) {
            sk.warnings.push(format!("{} at {} ft is off the span (0 to {} ft from the left reaction).", p.label, trim(p.x_ft), trim(l)));
            continue;
        }
        if t <= 0.0 {
            continue;
        }
        let len = clear + 0.16 * s * t / pmax;
        let text = match k {
            None => format!("{} @ {} ft: {}", p.label, trim(p.x_ft), amounts_text(&p.amounts)),
            Some(k) => format!("{} = {} lb ({})", p.label, n0(t), factored(k, p.p).1),
        };
        tint(format!("p-{}", p.row), &p.p);
        sk.items.push(Item::Arrow { id: format!("p-{}", p.row), at: [p.x_ft, h], dir: [0.0, -len], text, input: Some(format!("/loads/{}/x_ft", p.row)) });
    }
    if e.bands.is_empty() && e.points.is_empty() && k.is_none() {
        sk.warnings.push("No loads yet: add an area, line or point load.".into());
    }
    sk.loads.append(&mut kinds);
}

/// Where the ruler is drawn: under the supports, and the reactions when the
/// picture has them.
fn ruler_y(f: &Frame, show: Show) -> f64 {
    -f.sh - if show == Show::Body { 0.17 } else { 0.03 } * f.s
}

/// Distance from the left reaction, where x, from and to are measured.
fn draw_ruler(sk: &mut Sketch, f: &Frame, show: Show) {
    let (l, ts, yr) = (f.l, f.ts, ruler_y(f, show));
    let step = if l <= 12.0 { 1.0 } else if l <= 30.0 { 2.0 } else { 5.0 };
    sk.items.push(line([0.0, yr], [l, yr], Stroke::Outline));
    let mut x = 0.0;
    while x <= l + 1e-9 {
        sk.items.push(line([x, yr], [x, yr - 0.6 * ts], Stroke::Outline));
        sk.items.push(note(format!("tick-{}", (x * 10.0) as i64), [x, yr - 1.8 * ts], trim(x), 0.8 * ts, Anchor::Middle));
        x += step;
    }
    if (l - (x - step)).abs() > 0.2 * step {
        sk.items.push(line([l, yr], [l, yr - 0.6 * ts], Stroke::Outline));
    }
    sk.items.push(note("ruler".into(), [l / 2.0, yr - 3.2 * ts], "Distance from the left reaction (ft)".into(), ts, Anchor::Middle));
}

/// The forces that hold the beam up in one combination.
fn draw_reactions(sk: &mut Sketch, f: &Frame, c: &ComboCheck) {
    let (l, s, sh) = (f.l, f.s, f.sh);
    for (id, x, v) in [("r-left", 0.0, c.r_left), ("r-right", l, c.r_right)] {
        let name = if x == 0.0 { "R_A" } else { "R_B" };
        sk.loads.insert(id.to_string(), LoadKind::Reaction);
        sk.items.push(Item::Arrow { id: id.into(), at: [x, -sh], dir: [0.0, 0.13 * s], text: format!("{name} = {} lb", n0(v)), input: None });
    }
    sk.warnings.push(format!("Reactions for {}.", c.name));
}

/// Opening, span and beam length, under everything.
fn draw_dims(sk: &mut Sketch, f: &Frame, show: Show) {
    let (g, l, ts, sh) = (&f.g, f.l, f.ts, f.sh);
    let ([face_a, face_b], [x0, x1]) = (f.face, f.x);
    let yd = if show == Show::Body { ruler_y(f, show) - 7.0 * ts } else { -sh - 3.0 * ts };
    sk.items.push(Item::Dim { id: "opening".into(), a: [face_a, yd], b: [face_b, yd], offset: 0.0, text: format!("opening {}", ses_wood::beam::ft_in(g.opening_ft)), input: Some("/opening_ft".into()) });
    sk.items.push(Item::Dim { id: "span".into(), a: [0.0, yd - 3.2 * ts], b: [l, yd - 3.2 * ts], offset: 0.0, text: format!("L = {:.2} ft (span)", l), input: None });
    sk.items.push(Item::Dim { id: "length".into(), a: [x0, yd - 6.4 * ts], b: [x1, yd - 6.4 * ts], offset: 0.0, text: format!("beam {}", ses_wood::beam::ft_in(g.beam_length_ft)), input: None });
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
    let Some(last) = st.last() else {
        return Sketch::default();
    };
    let l = last.x.max(0.5);
    let s = l;
    let dh = 0.12 * s;
    let ts = 0.045 * s;
    let gap = 0.14 * s;
    let vmax = st.iter().map(|p| p.v.abs()).fold(0.0, f64::max);
    let mmax = st.iter().map(|p| p.m.abs()).fold(0.0, f64::max);
    let dmax = r.deflection.shape.iter().map(|p| p.1.abs()).fold(0.0, f64::max);
    let mut items = Vec::new();
    let rows: [(&str, f64, String); 3] = [
        ("V", 0.0, format!("V max = {} lb ({})", n0(vmax), r.governing_combo)),
        ("M", -(2.0 * dh + gap), format!("M max = {} ft·lb ({})", n0(mmax), r.governing_combo)),
        ("Δ", -(4.0 * dh + 2.0 * gap), format!("Δ total = {:.3} in (limit {:.3} in)", r.deflection.total_in, r.deflection.total_limit_in)),
    ];
    for (k, (name, base, text)) in rows.iter().enumerate() {
        items.push(line([0.0, *base], [l, *base], Stroke::Outline));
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
        items.push(note(format!("{name}-name"), [-0.04 * s, *base], (*name).into(), ts * 1.2, Anchor::End));
        // The largest value stands at the point where it happens.
        let far = |x: &f64, y: f64| (y.abs(), *x, y);
        let peak = match k {
            0 => st.iter().map(|p| far(&p.x, p.v / vmax.max(1e-12))).max_by(|a, b| a.0.total_cmp(&b.0)),
            1 => st.iter().map(|p| far(&p.x, p.m / mmax.max(1e-12))).max_by(|a, b| a.0.total_cmp(&b.0)),
            _ => r.deflection.shape.iter().map(|p| far(&p.0, -p.1 / dmax.max(1e-12))).max_by(|a, b| a.0.total_cmp(&b.0)),
        };
        let (_, x, y) = peak.unwrap_or((0.0, l / 2.0, 0.0));
        items.push(note(format!("{name}-note"), [x, base + dh * y + 0.03 * s * if y < 0.0 { -1.0 } else { 1.0 }], text.clone(), ts, Anchor::Middle));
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
    Sketch { items, warnings: vec![], probe, ..Default::default() }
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
        for only_in_report in ["r-left", "r-right", "opening", "span", "length"] {
            assert!(!pod.iter().any(|i| i == only_in_report), "{only_in_report}");
            assert!(body.iter().any(|i| i == only_in_report), "{only_in_report}");
        }
        // The report prints the whole free body where the pod shows the loads.
        let s = schema();
        let loads = s.groups.iter().find(|g| g.id == "loads").unwrap();
        assert_eq!((loads.view.as_deref(), loads.report.as_deref()), (Some("loads"), Some("elevation")));
    }
}
