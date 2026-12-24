//! Beam member: one demand, options in concrete, wood, and steel.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_cfs::ColdFormed;
use ses_check::{
    BeamDemand, BeamMaterial, BeamOption, CaseLoad, CaseLoads, CalcError, LoadCase, MaterialId,
};
use ses_concrete::Concrete;
use ses_steel::Steel;
use ses_wood::Wood;

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub mod page;

pub const ID: &str = "beam";
/// 2 (2026-12-15): load combinations from the code library in the
/// project's ASCE 7 edition, every row (was 1.2D + 1.6L only).
pub const VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeamInput {
    /// Span, ft.
    pub span_ft: f64,
    /// Tributary width, ft (multiplies psf loads into plf).
    #[serde(default = "one")]
    pub tributary_ft: f64,
    /// Dead load, psf (or plf when tributary is 1 and used as line load).
    pub dead: f64,
    pub live: f64,
    #[serde(default)]
    pub snow: f64,
    #[serde(default)]
    pub roof_live: f64,
    /// Unbraced length, ft. Zero means continuously braced.
    #[serde(default)]
    pub unbraced_ft: f64,
    /// When true, `dead`/`live`/… are already plf line loads.
    #[serde(default)]
    pub line_loads: bool,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
}

fn one() -> f64 {
    1.0
}

impl Default for BeamInput {
    fn default() -> Self {
        Self {
            span_ft: 16.0,
            tributary_ft: 4.0,
            dead: 15.0,
            live: 40.0,
            snow: 0.0,
            roof_live: 0.0,
            unbraced_ft: 0.0,
            line_loads: false,
            asce7: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeamResult {
    pub demand: BeamDemand,
    pub options: Vec<BeamOption>,
    /// Unfactored left-support reactions from statics (same for every material).
    pub link: CaseLoads,
    pub assumptions: Vec<String>,
}

/// Every material's options for one demand: concrete and wood as each
/// offers them, the lightest passing steel shape, then cold-formed steel.
pub fn beam_options(demand: &BeamDemand) -> Vec<BeamOption> {
    let mut options = Vec::new();
    options.extend(Concrete.design_beam(demand));
    options.extend(Wood.design_beam(demand));
    // Prefer the lightest passing steel shape.
    let mut steel = Steel.design_beam(demand);
    steel.sort_by(|a, b| {
        match (a.option.passes, b.option.passes) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a
                .option
                .self_weight
                .partial_cmp(&b.option.self_weight)
                .unwrap_or(std::cmp::Ordering::Equal),
        }
    });
    if let Some(best) = steel.into_iter().next() {
        options.push(best);
    }
    options.extend(ColdFormed.design_beam(demand));
    options
}

pub fn evaluate_beam(input: &BeamInput) -> Result<BeamResult, CalcError> {
    if !(input.span_ft.is_finite() && input.span_ft > 0.0) {
        return Err(CalcError::Invalid("Span must be greater than zero".into()));
    }
    let trib = if input.line_loads {
        1.0
    } else if input.tributary_ft.is_finite() && input.tributary_ft > 0.0 {
        input.tributary_ft
    } else {
        return Err(CalcError::Invalid(
            "Tributary width must be greater than zero".into(),
        ));
    };
    let plf = |psf: f64| psf * trib;
    let mut loads = CaseLoads::default();
    loads.push(CaseLoad::new(LoadCase::Dead, plf(input.dead), 0.0, 0.0));
    loads.push(CaseLoad::new(LoadCase::Live, plf(input.live), 0.0, 0.0));
    loads.push(CaseLoad::new(LoadCase::Snow, plf(input.snow), 0.0, 0.0));
    loads.push(CaseLoad::new(
        LoadCase::RoofLive,
        plf(input.roof_live),
        0.0,
        0.0,
    ));

    let demand = BeamDemand {
        span_ft: input.span_ft,
        loads_plf: loads.clone(),
        unbraced_ft: input.unbraced_ft,
        asce7: input.asce7.clone(),
    };

    // Unfactored reactions from statics (simple span): R = wL/2 per case.
    let mut link = CaseLoads::default();
    for load in &loads.loads {
        link.push(CaseLoad::new(
            load.case,
            load.axial * input.span_ft / 2.0,
            0.0,
            0.0,
        ));
    }

    let mut options = beam_options(&demand);

    // Each material's own link should match statics; overwrite with the shared one.
    for opt in &mut options {
        if opt.option.material != MaterialId::ColdFormed {
            opt.option.link = link.clone();
        }
    }

    Ok(BeamResult {
        demand,
        options,
        link,
        assumptions: vec![
            "Simply supported single span; reactions are wL/2 per unfactored case.".into(),
            "Links carry unfactored case loads; receiving calculators apply their own factors.".into(),
            "Self-weight of a chosen section is reported on the option and not folded into the link.".into(),
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
        ],
    })
}

pub struct BeamCalc;

impl Method for BeamCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Beam"
    }

    fn description(&self) -> &'static str {
        "Simply supported beam with concrete, wood, and steel options from one demand."
    }

    /// The project's design criteria pick the ASCE 7 edition of the load
    /// combinations.
    fn ports(&self) -> &'static [ses_calc::Port] {
        const PORTS: &[ses_calc::Port] = &[ses_calc::Port::CRITERIA];
        PORTS
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::legacy(VERSION)
    }

    /// Inputs that can read the project's shared criteria values.
    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::new("/dead", "Dead load", "load.dead", "psf"),
            ses_calc::LinkField::new("/live", "Live load", "load.live", "psf"),
            ses_calc::LinkField::new("/snow", "Snow load", "load.snow", "psf"),
            ses_calc::LinkField::new("/roof_live", "Roof live load", "load.roof_live", "psf"),
        ];
        LINKS
    }

    /// The load it passes on along a force flow, unfactored.
    fn passes(&self) -> &'static [ses_calc::Pass] {
        const P: &[ses_calc::Pass] = &[ses_calc::Pass::new("force", "/link", ses_calc::PortKind::CaseLoads)];
        P
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        g.cases(result.get("link").unwrap_or(&Value::Null), "end", "Each end", "lb");
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(BeamInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut parsed: BeamInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            parsed.asce7 = k;
        }
        let result = evaluate_beam(&parsed)?;
        // One ratio per material option.
        let gov = result
            .options
            .iter()
            .map(|o| Governing::new(o.option.material.label(), o.option.ratio, o.option.passes))
            .collect();
        Ok(Outcome::of(&result)?.governing(gov))
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, _outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: BeamInput = serde_json::from_value(input.clone()).ok()?;
        Some(page::kernels(&i))
    }

    fn work(&self, _input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        match serde_json::from_value::<BeamResult>(outcome.result.clone()) {
            Ok(r) => {
                let opts: Vec<_> = r.options.iter().map(|o| &o.option).collect();
                let mut w = crate::framing_work::options::beam_work(&r.demand, &opts);
                w.key = r.options.iter().map(|o| (format!("{} {}", o.option.material.label(), o.option.section), format!("{:.0}%", o.option.ratio * 100.0))).take(ses_calc::work::SUMMARY_KEY_ROWS).collect();
                w
            }
            Err(_) => ses_calc::work::Work::from_result(&outcome.result),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_concrete_wood_steel() {
        let r = evaluate_beam(&BeamInput::default()).unwrap();
        let mats: Vec<_> = r.options.iter().map(|o| o.option.material).collect();
        assert!(mats.contains(&MaterialId::Concrete));
        assert!(mats.contains(&MaterialId::Wood));
        assert!(mats.contains(&MaterialId::Steel));
        let dead_r = r.link.axial(LoadCase::Dead);
        assert!((dead_r - 15.0 * 4.0 * 16.0 / 2.0).abs() < 1e-6);
    }

    #[test]
    fn link_is_unfactored() {
        let r = evaluate_beam(&BeamInput {
            span_ft: 10.0,
            tributary_ft: 1.0,
            dead: 100.0,
            live: 0.0,
            snow: 0.0,
            roof_live: 0.0,
            unbraced_ft: 0.0,
            line_loads: true,
            asce7: String::new(),
        })
        .unwrap();
        // 100 plf × 10 / 2 = 500 lb, not 1.2×500
        assert!((r.link.axial(LoadCase::Dead) - 500.0).abs() < 1e-9);
    }
}
