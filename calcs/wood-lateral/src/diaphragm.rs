//! Wood structural panel diaphragm calculator (SDPWS 2021 / NDS 2024).

use serde_json::{Map, Value};
use ses_check::CalcError;

use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};
use ses_wood::diaphragm::own::assumed;

pub const ID: &str = "wood_diaphragm";

pub use ses_check::{Check, CodeRef, Source, Step};
pub use ses_wood::diaphragm::{
    ChordSplice, ComboRow, CommonNail, Distribution, DragClip, Joints, Schedule, ScheduleOption, SpliceKind, EarthBasis, EarthLoad, FramingFace, FreeBody,
    LineLoadKind, LineResult, NailSpacing, NailingZoneMode, Opening, OpeningResult, PanelCase, PanelGrade,
    PanelMaterial, PanelThickness, PointLoad, SeismicLoad, WallLine, WallSegment, WindLoad,
    WoodDiaphragmInput, WoodDiaphragmResult, default_label, evaluate as evaluate_wood_diaphragm, size_options,
};

mod around;
mod describe;
mod inputs;
mod opened;
pub mod work;
pub use around::{by_rule as opening_rule, runs as opening_runs, words as opening_words};
pub use describe::views;
pub use inputs::schema;
pub use ses_wood::{Grade, Nominal, Species};

/// The diaphragm ratio the page header shows and QC reads.
pub fn governing(result: &WoodDiaphragmResult) -> Vec<Governing> {
    let mut out = vec![Governing::new("Diaphragm", result.demand_capacity_ratio, result.passes)];
    // One chip per kind of check, so a ratio that nailing cannot change
    // (Zone A length, open front geometry) is not hidden under Sheathing.
    let parts: [(&str, fn(&str) -> bool); 9] = [
        ("Sheathing", |n| n.starts_with("3.") && n != "3.5"),
        ("Zone A", |n| n == "3.5"),
        ("Aspect", |n| n.starts_with("2.")),
        ("Chord", |n| n == "4.2"),
        ("Collector", |n| n == "4.3"),
        ("Splice", |n| n == "4.4"),
        ("Drag connection", |n| n == "4.5" || n == "4.6"),
        ("Open front", |n| n.starts_with("6.")),
        ("Openings", |n| n.starts_with("7.")),
    ];
    for (label, of) in parts {
        let worst = result
            .steps
            .iter()
            .filter(|s| of(&s.n))
            .filter_map(|s| s.check.as_ref())
            .filter_map(|c| c.ratio.map(|r| (r, c.ok)))
            .fold(None::<(f64, bool)>, |acc, (r, ok)| match acc {
                Some((a, aok)) if a >= r => Some((a, aok)),
                _ => Some((r, ok)),
            });
        if let Some((r, ok)) = worst {
            out.push(Governing::new(label, r, ok));
        }
    }
    out
}

/// The Bailey roof on the shared house ([`bailey_of`]).
pub fn bailey() -> WoodDiaphragmInput {
    bailey_of(&ses_criteria::examples::bailey())
}

/// The Bailey roof with the wind and seismic sheets' own loads for `c`: each
/// block's `wind_building/{block}/w_ns`, wind north-south, and each
/// diaphragm's Cp, Fx/wpx and wpx. The seismic weight counts snow, so the drags
/// follow the ground snow.
pub fn bailey_of(c: &ses_criteria::DesignCriteria) -> WoodDiaphragmInput {
    let pods = ses_criteria::criteria_work(ses_criteria::WIND_BUILDING_ID, c).and_then(Result::ok).map(|w| w.pods).unwrap_or_default();
    let w = |block: &str| {
        let key = format!("wind_building/{block}/w_ns");
        pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key).and_then(|l| l.value).map_or(0.0, |v| (v * 10.0).round() / 10.0)
    };
    let forces = ses_criteria::evaluate_seismic_building(c).map(|s| s.diaphragms).unwrap_or_default();
    let four = |x: f64| (x * 10_000.0).round() / 10_000.0;
    let e = |id: &str| forces.iter().find(|d| d.id == id).map_or((0.0, 0.0, 0.0), |d| (four(d.cpx), four(d.cx), d.wpx_kips));
    WoodDiaphragmInput::bailey_example(
        ["garage", "master", "link", "great", "east", "northeast"].map(w),
        ["garage", "master", "link", "great", "east", "porch"].map(e),
    )
}

/// The fields a nailing schedule is.
const CHOICE: &[&str] = &["/blocked", "/nail", "/boundary_spacing", "/framing_face", "/zone_mode"];

/// `s` as the sheet's choice.
pub fn choice_of(input: &WoodDiaphragmInput, s: &Schedule) -> Value {
    WoodDiaphragm.choice(&serde_json::to_value(input.with_schedule(s)).unwrap_or_default())
}

pub struct WoodDiaphragm;

impl Method for WoodDiaphragm {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood diaphragm"
    }

    fn description(&self) -> &'static str {
        "Wood structural panel diaphragm (SDPWS 2021 / NDS 2024): wind, seismic and earth over any number of wall lines, flexible, rigid or both."
    }

    fn version(&self) -> MethodVersion {
        // 3.0.0 (2026-12-09): Zone A and Open front get their own ratios,
        // and a Zone B denser than Zone A fails. Inputs are unchanged.
        // 4.0.0 (2026-12-09): earth allowable basis is a choice, default the
        // wind basis vn/2.0 × 0.9/1.6 (2.0/3.0 used vn/2.8 for everyone).
        // 5.0.0 (2026-12-10): each line also reports its strength-level wind
        // and seismic, which it passes to the shear walls on that line.
        // Inputs and existing numbers are unchanged; the result gained
        // fields, which the golden rule counts as a result change.
        // 6.0.0 (2026-12-14): chord tension uses the Table 4A Ft size factor
        // from the code library (2x6 1.3, 2x8 1.2, 2x10 1.1, 2x12 1.0); the
        // old table had 1.5/1.5/1.4/1.4 (finding F4). Inputs are unchanged.
        // 6.1.0 (2026-12-23): every factor, table value and limit the check
        // works with is an input. Left alone, no number changes (ADR 0138).
        // 7.0.0 (2026-12-23): Tables 4.2A and 4.2C retyped from AWC's
        // published table and compared with APA L350. The old rows for 8d
        // nails and 19/32 in. panels on 2x framing were those for 3x
        // framing, up to 12% high; the high-load rows matched nothing
        // printed and are gone (type vn and Ga). Chord force beside an
        // opening was in lb-ft. New: the plate splice, drag clips and drag
        // nails, 25% on irregular buildings' collectors, a line shorter than
        // the depth, and load factors from the project's ASCE 7 edition.
        // 8.0.0 (2026-12-24): around each opening, the straps and blocking past
        // its corners, the sub-diaphragm that takes them and its shear
        // (ADR 0176). A diaphragm with no opening is unchanged; one with an
        // opening now answers for it, and its y places it.
        // 9.0.0 (2026-12-24): the wall lines pass on the story force Fx, from
        // Fx/w beside Cp, and no longer Fpx (ADR 0184). With Fx/w blank every
        // number is as before. The diaphragm, chords and drags keep Fpx.
        MethodVersion::new(9, 0, 0)
    }

    fn ports(&self) -> &'static [ses_calc::Port] {
        const PORTS: &[ses_calc::Port] = &[ses_calc::Port::CRITERIA];
        PORTS
    }

    /// The nailing schedule is what the contractor may trade (ADR 0131).
    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    fn choice(&self, input: &Value) -> Value {
        ses_calc::pick_fields(input, CHOICE)
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.pointer("/schedule").and_then(Value::as_str).map(str::to_string)
    }

    /// Each wall line's force goes to the walls on it: a flow end whose
    /// port is the line's label takes that line's entry.
    fn passes(&self) -> &'static [ses_calc::Pass] {
        const P: &[ses_calc::Pass] =
            &[ses_calc::Pass::keyed("lateral", "/lines", "label", ses_calc::PortKind::Json)];
        P
    }

    /// Project values this sheet follows (ADR 0005, ADR 0047): the roof
    /// diaphragm pick on Building criteria sets the distribution
    /// (semi-rigid designs for the envelope of flexible and rigid), and
    /// Cd comes from the seismic system. Ω0 for collectors is offered but
    /// not linked by itself, since the light-frame exception of 12.10.2.1
    /// often lets it be 1.0.
    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::pick(
                "/distribution",
                "Diaphragm is",
                "roof_diaphragm",
                &[("flexible", "flexible"), ("rigid", "rigid"), ("semi_rigid", "envelope")],
            ),
            ses_calc::LinkField::new("/cd", "Deflection amplification Cd", "seismic.cd", ""),
            ses_calc::LinkField::new("/omega0", "Collector overstrength Ω0", "seismic.omega0", "").manual(),
        ];
        LINKS
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        for l in result.get("lines").and_then(Value::as_array).into_iter().flatten() {
            let label = l.get("label").and_then(Value::as_str).unwrap_or_default();
            let (key, group) = (format!("line_{label}"), format!("Wall line {label}"));
            g.read(l, "/wind_lb", &format!("{key}/wind"), &group, "Wind force into the walls, strength (1.0W)", "lb");
            g.read(l, "/seismic_lb", &format!("{key}/seismic"), &group, "Seismic force into the walls, story force Fx, strength (1.0E)", "lb");
            g.read(l, "/seismic_fpx_lb", &format!("{key}/seismic_fpx"), &group, "Seismic force of the diaphragm, Fpx, strength (1.0E)", "lb");
            g.read(l, "/reaction_lb", &format!("{key}/reaction"), &group, "Largest force into the walls, ASD", "lb");
            g.read(l, "/wall_shear_plf", &format!("{key}/unit_shear"), &group, "Unit shear in the walls, ASD", "plf");
            g.read(l, "/collector_lb", &format!("{key}/drag"), &group, "Drag force, ASD", "lb");
        }
        g.read(result, "/chord_governs_lb", "chord", "Diaphragm", "Chord force, ASD", "lb");
        g.read(result, "/v_wind_plf", "shear_wind", "Diaphragm", "Unit shear, wind, ASD", "plf");
        g.read(result, "/v_seismic_plf", "shear_seismic", "Diaphragm", "Unit shear, seismic, ASD", "plf");
        for (k, o) in result.get("openings").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let (key, group) = (format!("opening_{}", k + 1), format!("Opening {}", k + 1));
            g.read(o, "/strap_lb", &format!("{key}/strap"), &group, "Largest corner strap force, ASD", "lb");
            g.read(o, "/border_lb", &format!("{key}/border"), &group, "Force in the sub-diaphragm's edge framing, ASD", "lb");
        }
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodDiaphragmInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        let mut v = input;
        if from < MethodVersion::new(1, 1, 0) {
            v = migrate_v1_0_to_v1_1(v)?;
        }
        if from < MethodVersion::new(2, 0, 0) {
            v = migrate_v1_1_to_v2_0(v)?;
        }
        // 2.0 -> 3.0 -> 4.0 -> 5.0: same input. 4.0 adds earth_basis, which reads
        // as the wind basis when absent (aj's practice, and what 1.x used).
        Ok(v)
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(schema())
    }

    fn in_use(&self, input: &Value) -> Vec<InUse> {
        thread_local!(static LAST: ses_calc::recent::Recent<Vec<InUse>> = const { ses_calc::recent::Recent::new() });
        LAST.with(|l| {
            l.get(input, || {
                let Ok(i) = serde_json::from_value::<WoodDiaphragmInput>(input.clone()) else { return Vec::new() };
                let mut out = ses_calc::own_form::in_use(assumed(&i), &i.left_out());
                let v = ses_wood::lumber::values(i.framing_species, i.framing_grade);
                let what = format!("NDS Table 4A, {}", i.framing_species.label());
                out.push(InUse::new("/g_override", v.g, what.clone()));
                out.push(InUse::new("/chord_e_psi", v.e, format!("{what} {}", i.framing_grade.label())));
                out
            })
        })
    }

    fn sketch(&self, input: &Value) -> Option<ses_calc::Sketch> {
        let i: WoodDiaphragmInput = serde_json::from_value(input.clone()).ok()?;
        Some(describe::plan(&i))
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        serde_json::from_value::<WoodDiaphragmInput>(input.clone())
            .map(|i| describe::views(&i))
            .unwrap_or_default()
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    /// Input coupling (aj 2026-12-09):
    /// - choosing two nailing zones fills Zone B with the next lighter
    ///   schedule and Zone A's length with what the loads need, so the check
    ///   starts from something real instead of a blank schedule and 0 ft;
    /// - 2-1/2 in or 2 in nailing needs 3 in framing at panel edges
    ///   (SDPWS Table 4.2A), so picking it on 2 in framing switches the
    ///   framing width, which shows on the screen next to it.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value);
        let Ok(mut i) = serde_json::from_value::<WoodDiaphragmInput>(input.clone()) else {
            return;
        };
        let close = |s: NailSpacing| matches!(s, NailSpacing::S2 | NailSpacing::S2_5);
        match path {
            p if p.starts_with("/own/") => i.claim(&p["/own/".len()..]),
            "/zone_mode" if i.zone_mode == NailingZoneMode::TwoZone => {
                if i.zone_b_spacing.is_none() {
                    i.zone_b_spacing = Some(lighter(i.boundary_spacing));
                }
                if i.zone_a_length_ft <= 0.0 {
                    i.zone_a_length_ft = zone_a_needed(&i);
                }
            }
            "/boundary_spacing" | "/zone_b_spacing" => {
                let picked = if path == "/boundary_spacing" {
                    Some(i.boundary_spacing)
                } else {
                    i.zone_b_spacing
                };
                if picked.is_some_and(close) && i.framing_face == FramingFace::TwoInch {
                    i.framing_face = FramingFace::ThreeInch;
                }
            }
            _ => return,
        }
        if let Ok(v) = serde_json::to_value(&i) {
            *input = v;
        }
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut parsed: WoodDiaphragmInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            parsed.asce7 = k;
        }
        let result = evaluate_wood_diaphragm(&parsed)?;
        let passes = result.passes;
        Ok(Outcome::of(&result)?.governing(governing(&result)).passes(passes))
    }
}

/// The next lighter boundary schedule (the usual Zone B for a Zone A).
fn lighter(a: NailSpacing) -> NailSpacing {
    match a {
        NailSpacing::S2 => NailSpacing::S2_5,
        NailSpacing::S2_5 => NailSpacing::S4,
        NailSpacing::S4 | NailSpacing::S6 => NailSpacing::S6,
    }
}

/// Zone A length the loads need, rounded up to the next foot (at least 1 ft
/// so the field is not blank). Falls back to a quarter of the shortest bay.
fn zone_a_needed(i: &WoodDiaphragmInput) -> f64 {
    let mut probe = i.clone();
    probe.zone_a_length_ft = 0.0;
    match evaluate_wood_diaphragm(&probe) {
        Ok(r) => r.zone_a_required_ft.ceil().max(1.0),
        Err(_) => (i.length_ft / 4.0).ceil().max(1.0),
    }
}

/// Map the 1.0.0 two-support wind/seismic fields onto length, wall lines, and typed line loads.
fn migrate_v1_0_to_v1_1(input: Value) -> Result<Value, CalcError> {
    let mut obj: Map<String, Value> = match input {
        Value::Object(m) => m,
        other => {
            return Err(CalcError::Invalid(format!(
                "wood_diaphragm migrate expected an object, got {other}"
            )));
        }
    };

    // Already on the new shape.
    if obj.contains_key("length_ft") && obj.contains_key("wall_lines") {
        obj.remove("span_ft");
        obj.remove("cantilever_left_ft");
        obj.remove("cantilever_right_ft");
        obj.remove("wind");
        obj.remove("seismic");
        obj.remove("tip_left_wind_lb");
        obj.remove("tip_right_wind_lb");
        obj.remove("tip_left_seismic_lb");
        obj.remove("tip_right_seismic_lb");
        obj.remove("walls_left");
        obj.remove("walls_right");
        return Ok(Value::Object(obj));
    }

    let f64_at = |m: &Map<String, Value>, k: &str, default: f64| -> f64 {
        m.get(k).and_then(Value::as_f64).unwrap_or(default)
    };

    let span = f64_at(&obj, "span_ft", 40.0);
    let cant_l = f64_at(&obj, "cantilever_left_ft", 0.0);
    let cant_r = f64_at(&obj, "cantilever_right_ft", 0.0);
    let length = cant_l + span + cant_r;
    let wind = f64_at(&obj, "wind", 0.0);
    let seismic = f64_at(&obj, "seismic", 0.0);
    let tip_lw = f64_at(&obj, "tip_left_wind_lb", 0.0);
    let tip_rw = f64_at(&obj, "tip_right_wind_lb", 0.0);
    let tip_le = f64_at(&obj, "tip_left_seismic_lb", 0.0);
    let tip_re = f64_at(&obj, "tip_right_seismic_lb", 0.0);

    let walls_left = obj.get("walls_left").cloned().unwrap_or(Value::Array(vec![]));
    let walls_right = obj
        .get("walls_right")
        .cloned()
        .unwrap_or(Value::Array(vec![]));

    let mut line_loads = Vec::new();
    if wind != 0.0 || tip_lw != 0.0 || tip_rw != 0.0 {
        line_loads.push(serde_json::json!({
            "kind": "wind",
            "intensity": wind,
            "tip_left_lb": tip_lw,
            "tip_right_lb": tip_rw,
        }));
    }
    if seismic != 0.0 || tip_le != 0.0 || tip_re != 0.0 {
        line_loads.push(serde_json::json!({
            "kind": "seismic",
            "intensity": seismic,
            "tip_left_lb": tip_le,
            "tip_right_lb": tip_re,
        }));
    }

    obj.insert("length_ft".into(), Value::from(length));
    obj.insert(
        "wall_lines".into(),
        serde_json::json!([
            { "x_ft": cant_l, "segments": walls_left },
            { "x_ft": cant_l + span, "segments": walls_right },
        ]),
    );
    obj.insert("line_loads".into(), Value::Array(line_loads));

    for k in [
        "span_ft",
        "cantilever_left_ft",
        "cantilever_right_ft",
        "wind",
        "seismic",
        "tip_left_wind_lb",
        "tip_right_wind_lb",
        "tip_left_seismic_lb",
        "tip_right_seismic_lb",
        "walls_left",
        "walls_right",
    ] {
        obj.remove(k);
    }

    Ok(Value::Object(obj))
}

/// 1.1 → 2.0: typed `line_loads` (plf or psf×depth, with tip loads) become
/// wind / seismic / earth rows (their plf kept as the row's extra plf) and
/// point loads at the ends; each wall line gets a label and its nested
/// segments move to `wall_segments`, linked to the line by that label.
/// Numbers change in 2.0 (earth allowable on the seismic basis, ASCE 7 H at
/// 0.6 where it resists), hence the major bump.
fn migrate_v1_1_to_v2_0(input: Value) -> Result<Value, CalcError> {
    let Value::Object(mut obj) = input else {
        return Err(CalcError::Invalid("wood_diaphragm migrate expected an object".into()));
    };
    let depth = obj.get("depth_ft").and_then(Value::as_f64).unwrap_or(30.0);
    let length = obj.get("length_ft").and_then(Value::as_f64).unwrap_or(40.0);
    let psf = obj.get("load_mode").and_then(Value::as_str) == Some("psf");
    let mut wind = Vec::new();
    let mut seismic = Vec::new();
    let mut earth = Vec::new();
    let mut points = Vec::new();
    if let Some(Value::Array(loads)) = obj.remove("line_loads") {
        for l in loads {
            let kind = l.get("kind").and_then(Value::as_str).unwrap_or("wind").to_string();
            let x = l.get("intensity").and_then(Value::as_f64).unwrap_or(0.0);
            let w = if psf { x * depth } else { x };
            match kind.as_str() {
                "seismic" => seismic.push(serde_json::json!({ "coef": 1.0, "dead_psf": 0.0, "wall_plf": w })),
                "earth" => earth.push(serde_json::json!({ "gamma_pcf": 0.0, "h_ft": 0.0, "span_ft": 0.0, "add_plf": w })),
                _ => wind.push(serde_json::json!({ "p_psf": 0.0, "h_ft": 0.0, "add_plf": w })),
            }
            for (key, at) in [("tip_left_lb", 0.0), ("tip_right_lb", length)] {
                let p = l.get(key).and_then(Value::as_f64).unwrap_or(0.0);
                if p != 0.0 {
                    points.push(serde_json::json!({ "kind": kind, "p_lb": p, "x_ft": at }));
                }
            }
        }
    }
    obj.remove("load_mode");
    let mut segments = Vec::new();
    if let Some(Value::Array(lines)) = obj.get_mut("wall_lines") {
        for (i, line) in lines.iter_mut().enumerate() {
            let Value::Object(m) = line else { continue };
            let label = default_label(i);
            m.entry("label").or_insert(Value::String(label.clone()));
            if let Some(Value::Array(segs)) = m.remove("segments") {
                for s in segs {
                    segments.push(serde_json::json!({
                        "line": label,
                        "y_ft": s.get("y_ft").and_then(Value::as_f64).unwrap_or(0.0),
                        "length_ft": s.get("length_ft").and_then(Value::as_f64).unwrap_or(0.0),
                    }));
                }
            }
        }
    }
    obj.insert("wall_segments".into(), Value::Array(segments));
    obj.insert("wind".into(), Value::Array(wind));
    obj.insert("seismic".into(), Value::Array(seismic));
    obj.insert("earth".into(), Value::Array(earth));
    obj.insert("point_loads".into(), Value::Array(points));
    obj.entry("distribution").or_insert(Value::String("flexible".into()));
    Ok(Value::Object(obj))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_evaluate_round_trips() {
        let calc = WoodDiaphragm;
        let input = serde_json::to_value(WoodDiaphragmInput::simple_example()).unwrap();
        let out = calc.run(&input, &[]).unwrap();
        assert!(!out.governing.is_empty());
        let result: WoodDiaphragmResult = serde_json::from_value(out.result).unwrap();
        assert!(result.vn_plf > 0.0);
    }

    #[test]
    fn migrate_v1_0_preserves_simple_span_loads() {
        let old = serde_json::json!({
            "depth_ft": 30.0,
            "span_ft": 40.0,
            "cantilever_left_ft": 0.0,
            "cantilever_right_ft": 0.0,
            "load_mode": "plf",
            "wind": 120.0,
            "seismic": 80.0,
            "tip_left_wind_lb": 0.0,
            "tip_right_wind_lb": 0.0,
            "tip_left_seismic_lb": 0.0,
            "tip_right_seismic_lb": 0.0,
            "walls_left": [],
            "walls_right": [],
            "blocked": true,
            "panel_grade": "rated_sheathing",
            "panel_material": "osb",
            "thickness": "t15_32",
            "nail": "n10d",
            "panel_case": "case1",
            "framing_face": "two_inch",
            "boundary_spacing": "s6",
            "zone_mode": "uniform",
            "framing_species": "DougFirLarch",
            "chord_nominal": "N2x6",
            "omega0": 1.0
        });
        let migrated = WoodDiaphragm
            .migrate(MethodVersion::new(1, 0, 0), old)
            .unwrap();
        let parsed: WoodDiaphragmInput = serde_json::from_value(migrated).unwrap();
        assert!((parsed.length_ft - 40.0).abs() < 1e-9);
        assert_eq!(parsed.wall_lines.len(), 2);
        assert!((parsed.wall_lines[0].x_ft - 0.0).abs() < 1e-9);
        assert!((parsed.wall_lines[1].x_ft - 40.0).abs() < 1e-9);
        assert_eq!(parsed.wind.len(), 1);
        assert!((parsed.wind[0].w_plf() - 120.0).abs() < 1e-9);
        assert_eq!(parsed.seismic.len(), 1);
        assert!((parsed.seismic[0].w_plf(30.0) - 80.0).abs() < 1e-9);
        let r = evaluate_wood_diaphragm(&parsed).unwrap();
        assert!((r.v_wind_plf - 48.0).abs() < 0.1);
    }

    #[test]
    fn migrate_open_front_cantilever() {
        let old = serde_json::json!({
            "depth_ft": 40.0,
            "span_ft": 20.0,
            "cantilever_left_ft": 0.0,
            "cantilever_right_ft": 12.0,
            "load_mode": "plf",
            "wind": 100.0,
            "seismic": 180.0,
            "walls_left": [{ "y_ft": 5.0, "length_ft": 30.0 }],
            "walls_right": [{ "y_ft": 5.0, "length_ft": 30.0 }],
            "blocked": true,
            "panel_grade": "rated_sheathing",
            "panel_material": "osb",
            "thickness": "t15_32",
            "nail": "n10d",
            "panel_case": "case1",
            "framing_face": "two_inch",
            "boundary_spacing": "s6",
            "zone_mode": "uniform",
            "framing_species": "DougFirLarch",
            "chord_nominal": "N2x6",
            "omega0": 1.0
        });
        let migrated = WoodDiaphragm
            .migrate(MethodVersion::new(1, 0, 0), old)
            .unwrap();
        let parsed: WoodDiaphragmInput = serde_json::from_value(migrated).unwrap();
        assert!((parsed.length_ft - 32.0).abs() < 1e-9);
        assert!((parsed.wall_lines[0].x_ft - 0.0).abs() < 1e-9);
        assert!((parsed.wall_lines[1].x_ft - 20.0).abs() < 1e-9);
        assert_eq!(parsed.wall_segments.len(), 2);
        assert_eq!(parsed.wall_segments[1].line, "B");
        assert!(evaluate_wood_diaphragm(&parsed).is_ok());
    }

    #[test]
    fn migrate_v1_1_moves_loads_tips_and_segments() {
        let old = serde_json::json!({
            "depth_ft": 20.0, "length_ft": 50.0, "load_mode": "psf",
            "line_loads": [
                { "kind": "earth", "intensity": 5.0, "tip_left_lb": 0.0, "tip_right_lb": 300.0 },
                { "kind": "wind", "intensity": 2.0 }
            ],
            "wall_lines": [
                { "x_ft": 0.0, "segments": [{ "y_ft": 0.0, "length_ft": 8.0 }] },
                { "x_ft": 25.0, "segments": [] },
                { "x_ft": 50.0, "segments": [{ "y_ft": 2.0, "length_ft": 6.0 }] }
            ],
            "blocked": true, "panel_grade": "rated_sheathing", "panel_material": "osb",
            "thickness": "t15_32", "nail": "n10d", "panel_case": "case1", "framing_face": "two_inch",
            "boundary_spacing": "s6", "zone_mode": "uniform", "framing_species": "DougFirLarch",
            "chord_nominal": "N2x6", "omega0": 1.0
        });
        let v = WoodDiaphragm.migrate(MethodVersion::new(1, 1, 0), old).unwrap();
        let i: WoodDiaphragmInput = serde_json::from_value(v).unwrap();
        assert!((i.earth[0].w_plf().unwrap() - 100.0).abs() < 1e-9);
        assert!((i.wind[0].w_plf() - 40.0).abs() < 1e-9);
        assert_eq!(i.point_loads.len(), 1);
        assert!((i.point_loads[0].x_ft - 50.0).abs() < 1e-9);
        assert_eq!(i.labels(), vec!["A", "B", "C"]);
        assert_eq!(i.wall_segments.len(), 2);
        assert_eq!(i.wall_segments[1].line, "C");
        assert!(evaluate_wood_diaphragm(&i).is_ok());
    }

    #[test]
    fn every_schema_path_is_in_the_input() {
        let s = schema();
        let v = serde_json::to_value(WoodDiaphragmInput::three_lines_earth_example()).unwrap();
        for spec in &s.inputs {
            let at = v.pointer(&spec.path);
            assert!(at.is_some() || spec.path.starts_with("/own/"), "{} not in the input", spec.path);
            if let ses_calc::schema::Kind::Table { columns, blank } = &spec.kind {
                for c in columns {
                    assert!(blank.pointer(&c.path).is_some(), "{}{} not in the blank row", spec.path, c.path);
                }
                let mut rows = at.unwrap().as_array().cloned().unwrap_or_default();
                rows.push(blank.clone());
                let mut probe = v.clone();
                ses_calc::schema::set(&mut probe, &spec.path, Value::Array(rows));
                serde_json::from_value::<WoodDiaphragmInput>(probe)
                    .unwrap_or_else(|e| panic!("blank row of {} does not parse: {e}", spec.path));
            }
        }
        assert!(s.validate(&v).is_empty(), "{:?}", s.validate(&v));
    }

    #[test]
    fn every_example_draws_its_pictures() {
        for i in [
            bailey(),
            WoodDiaphragmInput::simple_example(),
            WoodDiaphragmInput::open_front_example(),
            WoodDiaphragmInput::three_lines_earth_example(),
        ] {
            let v = views(&i);
            assert_eq!(v.len(), 10);
            assert!(!v[0].sketch.items.is_empty());
            // Every pod's picture: nailing, chords and open front always draw the plan.
            for id in ["nailing", "chords", "openfront", "points"] {
                let pic = v.iter().find(|x| x.id == id).unwrap();
                assert!(!pic.sketch.items.is_empty(), "{id}");
            }
            // Every group that names a picture finds it.
            for g in &schema().groups {
                if let Some(id) = &g.view {
                    assert!(v.iter().any(|x| &x.id == id), "{id}");
                }
            }
            assert!(!v[1].sketch.items.is_empty(), "{:?}", v[1].sketch.warnings);
        }
        let v = views(&WoodDiaphragmInput::three_lines_earth_example());
        assert!(v[2].sketch.items.len() > 5);
    }

    /// Every value the check works with has a box, and typing in it moves
    /// only the checks the box names.
    #[test]
    fn a_box_names_every_check_it_moves() {
        use ses_wood::diaphragm::own::OwnValues;
        let s = schema();
        for (name, ..) in OwnValues::FIELDS {
            assert!(s.input(&format!("/own/{name}")).is_some(), "{name} has no box");
        }
        let envelope = WoodDiaphragmInput { distribution: Distribution::Envelope, ..WoodDiaphragmInput::three_lines_earth_example() };
        for i in [bailey(), WoodDiaphragmInput::simple_example(), WoodDiaphragmInput::open_front_example(), envelope] {
            let ratios = |i: &WoodDiaphragmInput| governing(&evaluate_wood_diaphragm(i).unwrap());
            let base = ratios(&i);
            for a in assumed(&i) {
                let path = format!("/own/{}", a.name);
                let spec = s.input(&path).unwrap();
                let t = apply(&i, &path, serde_json::json!(a.value * 0.9));
                for g in ratios(&t) {
                    let b = base.iter().find(|b| b.label == g.label).unwrap();
                    // "Diaphragm" is the worst of the others.
                    assert!((g.ratio - b.ratio).abs() < 1e-9 || g.label == "Diaphragm" || spec.drives.contains(&g.label), "{path} moves {}", g.label);
                }
            }
        }
    }

    /// What the page does with one edit: method edit, then back to the input.
    fn apply(i: &WoodDiaphragmInput, path: &str, v: Value) -> WoodDiaphragmInput {
        let mut val = serde_json::to_value(i).unwrap();
        WoodDiaphragm.edit(&mut val, path, v);
        serde_json::from_value(val).expect("edit keeps the input readable")
    }

    fn chip(r: &WoodDiaphragmResult, label: &str) -> f64 {
        governing(r).into_iter().find(|g| g.label == label).map(|g| g.ratio).unwrap_or(0.0)
    }

    /// aj 2026-12-09: moving a wall line must stick and move the numbers.
    #[test]
    fn wall_line_edit_sticks() {
        let i = WoodDiaphragmInput::simple_example();
        let n = apply(&i, "/wall_lines/1/x_ft", serde_json::json!(30.0));
        assert_eq!(n.wall_lines[1].x_ft, 30.0);
        let r0 = evaluate_wood_diaphragm(&i).unwrap();
        let r1 = evaluate_wood_diaphragm(&n).unwrap();
        assert!((r0.lines[1].reaction_lb - r1.lines[1].reaction_lb).abs() > 1.0);
    }

    /// aj 2026-12-09: changing the nailing moves the sheathing ratio.
    #[test]
    fn nailing_edit_moves_sheathing_ratio() {
        let i = WoodDiaphragmInput::three_lines_earth_example();
        let s6 = chip(&evaluate_wood_diaphragm(&i).unwrap(), "Sheathing");
        let n = apply(&i, "/boundary_spacing", serde_json::json!("s4"));
        let s4 = chip(&evaluate_wood_diaphragm(&n).unwrap(), "Sheathing");
        assert!(s4 < s6 - 0.05, "6 in {s6} vs 4 in {s4}");
    }

    /// 2-1/2 in on 2 in framing used to be a dead end (no table entry, no
    /// result); the edit now switches to 3 in framing, which the table needs.
    #[test]
    fn close_nailing_switches_to_three_inch_framing() {
        let i = WoodDiaphragmInput::three_lines_earth_example();
        assert_eq!(i.framing_face, FramingFace::TwoInch);
        let n = apply(&i, "/boundary_spacing", serde_json::json!("s2_5"));
        assert_eq!(n.framing_face, FramingFace::ThreeInch);
        assert!(evaluate_wood_diaphragm(&n).is_ok());
        // Asked for directly (API, older saves), the message says what to do.
        let mut bad = i.clone();
        bad.boundary_spacing = NailSpacing::S2;
        let e = evaluate_wood_diaphragm(&bad).unwrap_err().to_string();
        assert!(e.contains("Framing width to 3 in"), "{e}");
    }

    /// aj 2026-12-09: with two zones both schedules can be given, and Zone B
    /// (not Zone A) is what drives the Zone A length.
    #[test]
    fn two_zones_fill_and_respond() {
        let mut i = WoodDiaphragmInput::three_lines_earth_example();
        i.boundary_spacing = NailSpacing::S4;
        // Earth shear (300 plf) between the 6 in (228 plf) and 4 in (304 plf)
        // capacities on the default wind basis.
        i.earth[0].gamma_pcf = 150.0;
        i.drag_rows = 2.0;
        let n = apply(&i, "/zone_mode", serde_json::json!("two_zone"));
        assert_eq!(n.zone_b_spacing, Some(NailSpacing::S6), "Zone B filled with the next lighter");
        assert!(n.zone_a_length_ft >= 1.0, "Zone A length filled: {}", n.zone_a_length_ft);
        let r = evaluate_wood_diaphragm(&n).unwrap();
        assert!(r.passes, "filled Zone A passes");
        assert!(chip(&r, "Zone A") <= 1.0 + 1e-9);

        // A short Zone A fails; tightening Zone B shortens what is needed.
        let short = apply(&n, "/zone_a_length_ft", serde_json::json!(0.5));
        let rr = evaluate_wood_diaphragm(&short).unwrap();
        let z6 = chip(&rr, "Zone A");
        assert!(z6 > 1.0, "{z6} earth {} / {} req {}", rr.v_earth_plf, rr.v_allow_earth_plf, rr.zone_a_required_ft);
        let mut tighter = short.clone();
        tighter.boundary_spacing = NailSpacing::S2_5;
        tighter.framing_face = FramingFace::ThreeInch;
        let tighter = apply(&tighter, "/zone_b_spacing", serde_json::json!("s4"));
        let z4 = chip(&evaluate_wood_diaphragm(&tighter).unwrap(), "Zone A");
        assert!(z4 < z6, "Zone B 4 in {z4} vs 6 in {z6}");

        // Zone B denser than Zone A is an input mistake and says so.
        let mut wrong = n.clone();
        wrong.zone_b_spacing = Some(NailSpacing::S2_5);
        wrong.framing_face = FramingFace::ThreeInch;
        let r = evaluate_wood_diaphragm(&wrong).unwrap();
        let step = r.steps.iter().find(|s| s.n == "3.5").unwrap();
        let c = step.check.as_ref().unwrap();
        assert!(!c.ok && c.text.contains("closer than Zone A"), "{}", c.text);
    }

    /// Ground snow is in the seismic weight, so it has to reach the drags
    /// and, through line 1, the garage wall. No block may drop out by name.
    #[test]
    fn bailey_ground_snow_reaches_the_drags_and_the_garage_wall() {
        let run = |pg: f64| {
            let mut c = ses_criteria::examples::bailey();
            c.snow.ground_snow_psf = pg;
            let i = bailey_of(&c);
            assert!(i.wind.iter().all(|w| w.add_plf > 0.0) && i.seismic.iter().all(|e| e.coef > 0.0 && e.wall_plf > 0.0));
            let r = evaluate_wood_diaphragm(&i).unwrap();
            let line = crate::shearwall::roof_line(&i, "1");
            (r.lines[1].collector_lb, line["lines"][0]["seismic_lb"].as_f64().unwrap(), line["lines"][0]["wind_lb"].as_f64().unwrap())
        };
        let (now, more) = (run(64.0), run(100.0));
        assert!(more.0 > 1.05 * now.0 && more.1 > 1.05 * now.1, "{now:?} {more:?}");
        assert_eq!(now.2, more.2, "wind does not follow snow");
    }
}
