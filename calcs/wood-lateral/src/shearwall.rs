//! Wood-frame shear wall calculator (SDPWS 2021 / NDS 2024).

use serde_json::Value;
use ses_check::CalcError;

use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome, Port, PortKind};
use ses_wood::shearwall::own::assumed;

mod describe;
mod inputs;
pub mod work;
pub use describe::views;
pub use inputs::schema;

pub const ID: &str = "wood_shearwall";
pub const VERSION: u32 = 1;

pub use ses_check::{Check, CodeRef, Source, Step};
pub use ses_wood::diaphragm::{
    CommonNail, FramingFace, PanelGrade, PanelMaterial, PanelThickness,
};
pub use ses_wood::shearwall::{
    DesignMethod, EdgeSpacing, FiberboardSpacing, FiberboardThickness, GypsumEdgeSpacing,
    GypsumFastener, GypsumOrientation, GypsumThickness, LumberLayout, MaterialKind, Opening,
    PierForces, PlasterFastener, PlasterSpacing, SheathingFace, TransferStrap, TransferZone,
    WoodShearwallInput, WoodShearwallResult, evaluate as evaluate_wood_shearwall,
};
pub use ses_wood::{Grade, Nominal, Species};

/// Shear, tension, compression, anchorage and drift ratios: what the page
/// header shows and QC reads.
pub fn governing(result: &WoodShearwallResult) -> Vec<Governing> {
    let mut shear = 0.0_f64;
    if result.v_allow_wind_plf > 0.0 {
        shear = shear.max(result.v_wind_plf / result.v_allow_wind_plf);
    } else if result.v_wind_plf > 0.0 {
        shear = f64::INFINITY;
    }
    if result.v_allow_seismic_plf > 0.0 {
        shear = shear.max(result.v_seismic_plf / result.v_allow_seismic_plf);
    } else if result.v_seismic_plf > 0.0 {
        shear = f64::INFINITY;
    }
    let mut out = vec![
        Governing::ratio("Shear", shear),
        Governing::ratio("Tension", result.tension_ratio),
        Governing::ratio("Compression", result.compression_ratio),
    ];
    if let Some(r) = result.anchorage_ratio {
        out.push(Governing::ratio("Anchorage", r));
    }
    if let Some(r) = result.drift_ratio {
        out.push(Governing::ratio("Drift", r));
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
        MethodVersion::new(2, 1, 0)
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[
            Port::CRITERIA,
            Port::optional("diaphragm", PortKind::Json, "Wood diaphragm"),
        ];
        PORTS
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
                out.push(InUse::new("/end_post_unbraced_ft", i.height_ft, "the wall's height".to_string()));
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

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut parsed: WoodShearwallInput = inputs.parse()?;
        if let Some(loads) = parsed.loads.as_mut() {
            refresh_typed(loads, &inputs);
        }
        let result = evaluate_wood_shearwall(&parsed)?;
        let gov = governing(&result);
        let passes = gov.iter().all(|g| g.ok);
        Ok(Outcome::of(&result)?.governing(gov).passes(passes))
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                let boxes = schema.inputs.iter().filter(|s| s.group == side[1..] && s.applies(&v)).count();
                let fields = v.pointer(side).and_then(Value::as_object).unwrap().len();
                assert_eq!(boxes, fields, "{side} {kind}");
                assert!(calc.run(&v, &[]).is_ok(), "{side} {kind}");
            }
        }
        calc.edit(&mut v, "/side_b/kind", Value::Null);
        assert_eq!(v["side_b"], Value::Null);
        assert_eq!(schema.inputs.iter().filter(|s| s.group == "side_b" && s.applies(&v)).count(), 1);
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
