//! Wood-frame shear wall calculator (SDPWS 2021 / NDS 2024).

use serde_json::Value;
use ses_check::CalcError;

use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome, Port, PortKind};
use ses_wood::shearwall::own::assumed;

mod describe;
mod inputs;
mod opened;
pub mod sizing;
pub mod work;
pub use describe::views;
pub use inputs::schema;

pub const ID: &str = "wood_shearwall";
pub use ses_check::{Check, CodeRef, Source, Step};
pub use ses_wood::diaphragm::{
    CommonNail, FramingFace, PanelGrade, PanelMaterial, PanelThickness,
};
pub use ses_wood::shearwall::{
    AnchorBolts, DesignMethod, EdgeSpacing, FiberboardSpacing, FiberboardThickness, GypsumEdgeSpacing,
    GypsumFastener, GypsumOrientation, GypsumThickness, HoldownKind, HoldownPick, LumberLayout, MaterialKind, Opening,
    PierForces, PlasterFastener, PlasterSpacing, SheathingFace, StrapPick, StrapPlace, TransferStrap,
    WoodShearwallInput, WoodShearwallResult, evaluate as evaluate_wood_shearwall, wall_name,
};
pub use ses_wood::{Grade, Nominal, Species};

/// Every check's worst ratio: what the page header shows and QC reads.
pub fn governing(r: &WoodShearwallResult) -> Vec<Governing> {
    let mut out = vec![
        Governing::ratio("Aspect ratio", r.aspect_ratio),
        Governing::ratio("Shear", r.shear_ratio),
        Governing::ratio("Tension", r.tension_ratio),
        Governing::ratio("Compression", r.compression_ratio),
        Governing::ratio("Plate bearing", r.plate_ratio),
    ];
    let more = [
        ("Hold-down", r.holdown_ratio),
        ("Straps", r.strap.as_ref().map(|s| s.ratio)),
        ("Strap length", r.strap.as_ref().map(|s| s.length_ratio)),
        ("Anchorage", r.anchorage_ratio),
        ("Drift", r.drift_ratio),
    ];
    out.extend(more.into_iter().filter_map(|(name, v)| Some(Governing::ratio(name, v?))));
    // Another wall of the line speaks by its own worst check.
    for (k, o) in r.line.iter().flat_map(|l| &l.others).enumerate() {
        if let Some(g) = governing(o).into_iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)) {
            out.push(Governing::ratio(format!("Wall {}: {}", k + 1, g.label.to_lowercase()), g.ratio));
        }
    }
    out
}

fn refresh_typed(loads: &mut [ses_calc::loads::TypedLoad], inputs: &Inputs<'_>) {
    let criteria = inputs
        .port::<ses_criteria::DesignCriteria>("criteria")
        .unwrap_or_default();
    let docs = inputs
        .bound
        .get("diaphragms")
        .or(inputs.bound.get("diaphragm"));
    ses_criteria::loads::refresh_loads(loads, &criteria, docs);
}

/// What a face starts as when its material is picked.
fn usual_face(kind: &str) -> Option<SheathingFace> {
    Some(match kind {
        "wood_structural_panel" => WoodShearwallInput::default().side_a,
        "gypsum" => SheathingFace::Gypsum {
            thickness: GypsumThickness::Half,
            fastener: GypsumFastener::Nail,
            edge_spacing: GypsumEdgeSpacing::S7,
            blocked: true,
            orientation: GypsumOrientation::Perpendicular,
        },
        "fiberboard" => SheathingFace::Fiberboard { thickness: FiberboardThickness::Half, spacing: FiberboardSpacing::S4 },
        "plaster" => SheathingFace::Plaster { fastener: PlasterFastener::NailNo11, spacing: PlasterSpacing::S6 },
        "lumber" => SheathingFace::Lumber { layout: LumberLayout::Horizontal },
        _ => return None,
    })
}

/// Line 1 as the Bailey roof diaphragm passes it: strength level, without ρ,
/// from that sheet's own run, so ground snow carries through its seismic
/// weight. The wind counts the garage and the master suite both in full.
pub fn bailey_roof_lines() -> Value {
    roof_line(&crate::diaphragm::bailey(), "1")
}

/// One wall line of a diaphragm in the shape a load row reads, to 0.01 lb.
pub(crate) fn roof_line(roof: &ses_wood::diaphragm::WoodDiaphragmInput, label: &str) -> Value {
    let cents = |x: f64| (x * 100.0).round() / 100.0;
    let lines: Vec<Value> = ses_wood::diaphragm::evaluate(roof)
        .map(|r| r.lines)
        .unwrap_or_default()
        .iter()
        .filter(|l| l.label == label)
        .map(|l| serde_json::json!({ "label": l.label, "wind_lb": cents(l.wind_lb), "seismic_lb": cents(l.seismic_lb) }))
        .collect();
    serde_json::json!({ "lines": lines })
}

/// The west side of the Bailey house, line 1 of its roof diaphragm (sheets
/// S-1, S-2 and the foundation plan): a 3'-6" pier, the 18 ft garage door, a
/// 19'-7 1/2" wall with no hold-down where the garage meets the closet, the
/// tub bump-out (off the line, so an opening here), and 6'-4 1/2". SW6 on
/// 2x6 studs at 16 in., STHD14 straps in a 6 in. stem as S-1 calls out. S-1
/// shows none on the 6'-4 1/2" wall; it needs one at each end.
///
/// Wind and seismic are the diaphragm's own line 1. Its seismic is
/// the story force Fx (12.8.3). 0.7E carries ρ = 1.3; drift does not (ASCE 7 12.3.4.1).
///
/// S-2's trusses run east-west over the garage and the master suite, so this
/// line bears the roof: 15 psf on half the garage's 27.2 ft and a 1 ft eave.
/// The wall is 12 psf. The same north-south wind lifts that roof
/// ([`bailey_line_1_uplift`]), and takes back about all of it.
/// The plate is 9 ft at the garage and about 11 ft at the closet; the sheet
/// takes one height, the garage's.
pub fn bailey_line_1() -> WoodShearwallInput {
    use ses_calc::loads::{CaseAmount, TypedLoad, refresh_diaphragm, source_diaphragm};
    let mut line = TypedLoad { label: "Roof diaphragm, line 1 (E from Fx)".into(), source: source_diaphragm().into(), line: "1".into(), ..TypedLoad::default() };
    refresh_diaphragm(&mut line, &bailey_roof_lines());
    let dead = |label: &str, plf: f64| TypedLoad { cases: vec![CaseAmount::new("dead", plf, "plf")], ..TypedLoad::entered(label) };
    let roof = dead("Roof, 15 psf x (27.2/2 + 1) ft", 219.0);
    let wall = dead("Wall, 12 psf x 9 ft", 108.0);
    let door = Opening { x_ft: 3.5, width_ft: 18.0, sill_ft: 0.0, height_ft: 8.0 };
    let tub = Opening { x_ft: 41.125, width_ft: 7.0, sill_ft: 0.0, height_ft: 9.0 };
    let mut i = WoodShearwallInput {
        length_ft: 54.5,
        openings: vec![door, tub],
        holdown_model: Some("STHD14".into()),
        loads: Some(vec![line, roof, wall]),
        uplift_plf: bailey_line_1_uplift(&ses_criteria::examples::bailey()),
        // The roof alone: the wall over the headers is left out.
        header_dead_plf: Some(219.0),
        ..WoodShearwallInput::garage_door_example()
    };
    // 0.7 × 1.3. Written out: the product is not quite 0.91, and does not
    // come back from a saved sheet as the same number.
    i.own.f_e = Some(0.91);
    i.own.why = "redundancy factor 1.3, ASCE 7 12.3.4".into();
    i
}

/// The wind sheet's uplift on line 1, plf, strength level, wind north-south:
/// the larger of the garage's and the master suite's. A truss brings the wall
/// 3/4 of the load on the near slope and 1/4 of the far one's, with the end
/// zones' pressures (28.3) all along, since the walls at both corners stand in
/// them; the 1 ft eave takes the near slope's.
pub fn bailey_line_1_uplift(c: &ses_criteria::DesignCriteria) -> f64 {
    let pods = ses_criteria::criteria_work(ses_criteria::WIND_BUILDING_ID, c).and_then(Result::ok).map(|w| w.pods).unwrap_or_default();
    let v = |key: String| pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key).and_then(|l| l.value).unwrap_or(0.0);
    let on = |block: &str, half_ft: f64| {
        let near = v(format!("wind_building/{block}/upE"));
        let far = v(format!("wind_building/{block}/pi")) - v(format!("wind_building/{block}/ns/z3E"));
        half_ft * (0.75 * near + 0.25 * far) + near
    };
    on("garage", 13.6).max(on("master", 15.25)).round()
}

/// The same line with the closet at its own height: the 6'-4 1/2" wall north
/// of the tub is a second wall 11 ft tall, under 15 psf x (30.5/2 + 1) ft of
/// roof and 12 psf x 11 ft of wall.
pub fn bailey_line_1_two_heights() -> WoodShearwallInput {
    let mut i = bailey_line_1();
    i.length_ft = 41.125;
    i.openings.truncate(1);
    i.line_walls = vec![ses_wood::shearwall::LineWall { method: DesignMethod::Segmented, length_ft: 6.375, height_ft: 11.0, dead_plf: Some(376.0) }];
    i
}

pub struct WoodShearwall;

impl Method for WoodShearwall {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood shear wall"
    }

    fn description(&self) -> &'static str {
        "Wood-frame shear wall (SDPWS 2021 / NDS 2024), ASD wind and seismic."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-14): end post tension uses the Table 4A Ft size
        // factor from the code library (finding F4). Inputs are unchanged.
        // 2.1.0 (2026-12-23): every factor, table value and limit the check
        // works with is an input. Left alone, no number changes (ADR 0138).
        // 3.0.0 (2026-12-23): narrow piers are cut for wind as well as
        // seismic, and share by strength when their widths differ
        // (SDPWS 4.3.3.2, 4.3.5.5.1); perforated walls take
        // T = V h / (Co ΣLi), not V h / L; overturning is on the arm between
        // the hold-down and the far post, with SDS and roof uplift; gypsum
        // adds to wood panels for wind only; force transfer is the
        // Diekmann method; a pier over the aspect limit fails the sheet.
        // New: the hold-down, sill bolts and corner straps are picked, the
        // plate under the post is checked, the post buckles out of the wall
        // only unless a free length is typed, and a portal frame is a fourth
        // way (ADR 0150).
        // 4.0.0 (2026-12-24): piers that stand alone, and the legs of a portal
        // frame, share the shear by equal deflection (SDPWS 4.3.5.5.1), with
        // each hold-down's stretch in it, not by strength or width; a narrow
        // pier takes the strength factor of 4.3.3.2 and no longer 2b/h; a
        // narrow piece of a perforated wall always counts 2b/h of its length.
        // New: how far a corner strap runs into the pier (ADR 0168).
        // 5.0.0 (2026-12-24): the line's other walls are on the sheet, each of
        // its own kind, length and height, and all share its shear by equal
        // deflection. So do the piers inside a force-transfer wall, and a
        // perforated wall shows that split beside the code's check. A
        // force-transfer wall deflects by the mean of its piers
        // with the load each way (APA T555), not by its worst pier at full
        // height. A wall with a seismic load and no SDS does not pass
        // (ADR 0172).
        // 6.0.0 (2026-12-24): a header brings its roof uplift, less the dead
        // load typed for it, to the hold-down beside the opening (ADR 0186).
        // A wall with no opening or no uplift is unchanged.
        MethodVersion::new(6, 0, 0)
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[
            Port::CRITERIA,
            Port::optional("diaphragm", PortKind::Json, "Wood diaphragm"),
        ];
        PORTS
    }

    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::new("/sds", "SDS", "seismic.sds", "").needed(),
            ses_calc::LinkField::new("/cd", "Deflection amplification Cd", "seismic.cd", ""),
        ];
        LINKS
    }

    /// Before 3.0.0 one factor on dead load served wind and seismic, and the
    /// hold-down's slip and the sill bolts were left out when not typed.
    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        let mut input = input;
        if from.major < 3
            && let Some(own) = input.get_mut("own").and_then(Value::as_object_mut)
        {
            for (old, new) in [("f_d", "f_de"), ("f_dc", "f_dce")] {
                if let Some(v) = own.get(old).cloned() {
                    own.entry(new).or_insert(v);
                }
            }
            own.remove("zone_aspect");
        }
        Ok(input)
    }

    /// A wall type: the sheathing on both sides (ADR 0079).
    fn choice_fields(&self) -> &'static [&'static str] {
        &["/side_a", "/side_b"]
    }

    fn choice(&self, input: &Value) -> Value {
        ses_calc::pick_fields(input, self.choice_fields())
    }

    fn chosen_label(&self, input: &Value, _outcome: &Outcome) -> Option<String> {
        serde_json::from_value::<WoodShearwallInput>(input.clone()).ok().map(|i| sizing::type_label(&i))
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        let wall = "Wall, worst pier";
        g.read(result, "/governing_tension_lb", "tension", wall, "Hold-down tension, ASD", "lb");
        g.read(result, "/governing_compression_lb", "compression", wall, "End post compression, ASD", "lb");
        g.read(result, "/v_wind_plf", "shear_wind", wall, "Unit shear, wind, ASD", "plf");
        g.read(result, "/v_seismic_plf", "shear_seismic", wall, "Unit shear, seismic, ASD", "plf");
        for (k, o) in result.pointer("/line/others").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let n = k + 1;
            let (key, group) = (format!("wall_{n}"), format!("Wall {n} of the line, worst pier"));
            g.read(o, "/governing_tension_lb", &format!("{key}/tension"), &group, "Hold-down tension, ASD", "lb");
            g.read(o, "/governing_compression_lb", &format!("{key}/compression"), &group, "End post compression, ASD", "lb");
        }
        for (i, p) in result.get("piers").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let n = i + 1;
            let (key, group) = (format!("pier_{n}"), format!("Pier {n}"));
            g.read(p, "/tension_wind_lb", &format!("{key}/tension_wind"), &group, "Hold-down tension, wind, ASD", "lb");
            g.read(p, "/tension_seismic_lb", &format!("{key}/tension_seismic"), &group, "Hold-down tension, seismic, ASD", "lb");
            g.read(p, "/compression_wind_lb", &format!("{key}/compression_wind"), &group, "End post compression, wind, ASD", "lb");
            g.read(p, "/compression_seismic_lb", &format!("{key}/compression_seismic"), &group, "End post compression, seismic, ASD", "lb");
        }
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodShearwallInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(schema())
    }

    fn in_use(&self, input: &Value) -> Vec<InUse> {
        thread_local!(static LAST: ses_calc::recent::Recent<Vec<InUse>> = const { ses_calc::recent::Recent::new() });
        LAST.with(|l| {
            l.get(input, || {
                let Ok(i) = serde_json::from_value::<WoodShearwallInput>(input.clone()) else { return Vec::new() };
                let mut out = ses_calc::own_form::in_use(assumed(&i), &i.left_out());
                let g = ses_wood::lumber::values(i.framing_species, i.framing_grade).g;
                out.push(InUse::new("/g_override", g, format!("NDS Table 4A, {}", i.framing_species.label())));
                out.push(InUse::new("/end_post_unbraced_ft", 0.0, "the sheathing holds the post along the wall".to_string()));
                if let Ok(r) = evaluate_wood_shearwall(&i) {
                    if let Some(b) = &r.bolts {
                        let bare = WoodShearwallInput { bolt_allowable_lb: None, bolt_spacing_in: None, ..i.clone() };
                        if let Some(b) = evaluate_wood_shearwall(&bare).ok().and_then(|r| r.bolts) {
                            out.push(InUse::new("/bolt_allowable_lb", b.allowable_lb, "the NDS yield equations, with CD".to_string()));
                        }
                        let free = WoodShearwallInput { bolt_spacing_in: None, ..i.clone() };
                        let spacing = evaluate_wood_shearwall(&free).ok().and_then(|r| r.bolts).map_or(b.spacing_in, |b| b.spacing_in);
                        out.push(InUse::new("/bolt_spacing_in", spacing, "the widest usual spacing that holds".to_string()));
                    }
                    let slip = r.holdown.as_ref().map_or(0.0, |h| h.device.stretch_in * h.ratio.min(1.0));
                    out.push(InUse::new("/delta_a_in", slip, "about: the hold-down's own stretch at its load, from the maker's table".to_string()));
                }
                out.push(InUse::new("/portal_height_ft", i.height_ft, "the wall's height".to_string()));
                out
            })
        })
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        serde_json::from_value::<WoodShearwallInput>(input.clone()).map(|i| views(&i)).unwrap_or_default()
    }

    /// - Another sheathing material starts from that material's usual
    ///   schedule, since each has its own boxes;
    /// - 3 in. or 2 in. panel nailing needs 3 in. framing (SDPWS Table 4.3A),
    ///   so picking it on 2 in. framing switches the framing width, which
    ///   shows next to it;
    /// - a value of the engineer's goes with the sheathing or post it was
    ///   typed for.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        for side in ["/side_a", "/side_b"] {
            if path == format!("{side}/kind") {
                let now = input.pointer(path).unwrap_or(&Value::Null);
                if *now != value {
                    let face = value.as_str().and_then(usual_face).and_then(|f| serde_json::to_value(f).ok());
                    ses_calc::schema::set(input, side, face.unwrap_or(Value::Null));
                }
                return;
            }
        }
        // Another kind of hold-down comes from another table.
        if path == "/holdown_kind" && input.pointer(path) != Some(&value) {
            ses_calc::schema::set(input, "/holdown_model", Value::Null);
        }
        // A count: 2, never 2.0.
        let value = match value.as_f64() {
            Some(n) if path == "/end_post_plies" => Value::from(n.round().max(1.0) as u32),
            _ => value,
        };
        ses_calc::schema::set(input, path, value);
        let Ok(mut i) = serde_json::from_value::<WoodShearwallInput>(input.clone()) else {
            return;
        };
        if let Some(field) = path.strip_prefix("/own/") {
            i.claim(field);
        } else if path.ends_with("/spacing") {
            let face = if path.starts_with("/side_a") { Some(&mut i.side_a) } else { i.side_b.as_mut() };
            let Some(SheathingFace::WoodStructuralPanel { spacing: EdgeSpacing::S3 | EdgeSpacing::S2, face, .. }) = face else { return };
            *face = FramingFace::ThreeInch;
        } else {
            return;
        }
        if let Ok(v) = serde_json::to_value(&i) {
            *input = v;
        }
    }

    /// The project's usual hold-down, on a new sheet (ADR 0221).
    fn starts_in_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        inputs.bound.get("criteria").filter(|c| !c.is_null())?;
        let starts = inputs.port::<ses_criteria::DesignCriteria>("criteria").ok()?.sheet_starts.in_force();
        let now: WoodShearwallInput = inputs.parse().ok()?;
        let next = starts.shearwall(&now);
        (next != now).then(|| serde_json::to_value(next).ok()).flatten()
    }

    fn start_fields(&self) -> &'static [&'static str] {
        &["/holdown_kind"]
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut parsed: WoodShearwallInput = inputs.parse()?;
        if let Some(loads) = parsed.loads.as_mut() {
            refresh_typed(loads, &inputs);
        }
        let result = evaluate_wood_shearwall(&parsed)?;
        Ok(Outcome::of(&result)?.governing(governing(&result)).passes(result.passes))
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 6'-4 1/2" wall by hand. Uplift: 15.25 x (0.75 x 25.38 + 0.25 x
    /// 14.41) + 25.38 = 371 plf. Wind takes the roof's and the wall's dead
    /// load back: 0.6 x 327 - 0.6 x 371 = -26 plf, so the pull stays near
    /// V h / arm. Without the uplift the dead load covers all but some 250 lb, and it
    /// does cover seismic within 160 lb.
    #[test]
    fn roof_uplift_is_why_the_tub_wall_needs_a_holddown() {
        let up = bailey_line_1_uplift(&ses_criteria::examples::bailey());
        assert!((up - 371.0).abs() < 1.5, "{up}");
        let run = |uplift_plf| {
            let r = evaluate_wood_shearwall(&WoodShearwallInput { uplift_plf, ..bailey_line_1() }).unwrap();
            assert!(r.passes);
            r.piers[2].clone()
        };
        let (with, without) = (run(up), run(0.0));
        // The tub's header: 0.6 x (371 - 219) x 7 / 2 = 319 lb.
        let hand = with.takes_wind_lb * 9.0 / with.arm_ft + 0.6 * (up - 327.0) * 6.375 / 2.0 + 0.6 * (up - 219.0) * 7.0 / 2.0;
        assert!((with.tension_wind_lb - hand).abs() < 1.0, "{} by hand {hand}", with.tension_wind_lb);
        assert!(with.tension_wind_lb > 700.0 && without.tension_wind_lb < 300.0 && with.tension_seismic_lb < 160.0, "{with:?} {without:?}");
    }

    #[test]
    fn registry_evaluate_round_trips() {
        let calc = WoodShearwall;
        let input = serde_json::to_value(WoodShearwallInput::simple_example()).unwrap();
        let out = calc.run(&input, &[]).unwrap();
        assert!(!out.governing.is_empty());
        let result: WoodShearwallResult = serde_json::from_value(out.result).unwrap();
        assert!(result.vn_plf > 0.0);
    }

    /// Every sheathing pick on both sides leaves a sheet that reads and
    /// whose boxes hold one of their own choices.
    #[test]
    fn each_material_brings_its_own_boxes() {
        let calc = WoodShearwall;
        let schema = calc.schema().unwrap();
        let mut v = calc.blank();
        for side in ["/side_a", "/side_b"] {
            for kind in ["gypsum", "fiberboard", "plaster", "lumber", "wood_structural_panel"] {
                calc.edit(&mut v, &format!("{side}/kind"), kind.into());
                assert!(schema.validate(&v).is_empty(), "{side} {kind}: {:?}", schema.validate(&v));
                let boxes = schema.inputs.iter().filter(|s| s.path.starts_with(&format!("{side}/")) && s.applies(&v)).count();
                let fields = v.pointer(side).and_then(Value::as_object).unwrap().len();
                assert_eq!(boxes, fields, "{side} {kind}");
                assert!(calc.run(&v, &[]).is_ok(), "{side} {kind}");
            }
        }
        calc.edit(&mut v, "/side_b/kind", Value::Null);
        assert_eq!(v["side_b"], Value::Null);
        assert_eq!(schema.inputs.iter().filter(|s| s.group == "side_b" && s.applies(&v)).count(), 1);
    }

    /// A 2 ft pier 10 ft tall is past every limit: the sheet fails, whatever
    /// its shear.
    #[test]
    fn a_pier_past_the_aspect_limit_fails_the_sheet() {
        let calc = WoodShearwall;
        let i = WoodShearwallInput { length_ft: 2.5, wind_lb: 100.0, seismic_lb: 100.0, ..WoodShearwallInput::simple_example() };
        let out = calc.run(&serde_json::to_value(i).unwrap(), &[]).unwrap();
        assert_eq!(out.passes, Some(false));
        assert!(out.governing.iter().any(|g| g.label == "Aspect ratio" && !g.ok));
    }

    #[test]
    fn an_old_dead_load_factor_serves_wind_and_seismic_still() {
        let calc = WoodShearwall;
        let mut v = calc.blank();
        v["own"] = serde_json::json!({ "f_d": 0.46, "zone_aspect": 3.0 });
        let v = calc.migrate(MethodVersion::new(2, 1, 0), v).unwrap();
        assert_eq!((&v["own"]["f_de"], v["own"].get("zone_aspect")), (&serde_json::json!(0.46), None));
        assert!(calc.run(&v, &[]).is_ok());
    }

    #[test]
    fn a_wall_number_typed_in_a_box_is_read() {
        let calc = WoodShearwall;
        let mut v = serde_json::to_value(bailey_line_1_two_heights()).unwrap();
        v["line_openings"] = serde_json::json!([{ "wall": 1.0, "x_ft": 2.0, "width_ft": 2.0, "sill_ft": 3.0, "height_ft": 3.0 }]);
        assert!(calc.run(&v, &[]).is_ok());
        v["line_openings"][0]["wall"] = 1.5.into();
        assert!(calc.run(&v, &[]).is_err());
    }

    #[test]
    fn close_nailing_takes_wide_framing_and_a_typed_vn_its_sheathing() {
        let calc = WoodShearwall;
        let mut v = calc.blank();
        calc.edit(&mut v, "/side_a/spacing", "s3".into());
        assert_eq!(v["side_a"]["face"], "three_inch");
        calc.edit(&mut v, "/own/vn_a", 1300.0.into());
        assert!(v["own"]["section"].as_str().unwrap().contains("@ 3 in"), "{}", v["own"]);
        calc.edit(&mut v, "/end_post_plies", 2.0.into());
        assert!(calc.run(&v, &[]).is_ok());
    }
}
