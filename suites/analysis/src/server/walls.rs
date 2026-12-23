//! Shear wall sheets as drafting asks for them (ADR 0143).

use ses_calc_store::dto::{CalcNodeDto, CheckOf, NewCheck, ThingInput};
use ses_ports::{NodeRef, Principal, SesError, SesResult, WallCheck, WallChecks};
use ses_wood::shearwall::{DesignMethod, WoodShearwallInput, WoodShearwallResult};

use super::AnalysisService;

pub(super) const METHOD: &str = "wood_shearwall";
/// The role a wall plays for its shear wall check.
const ROLE: &str = "wall";

/// A sheet nobody has typed loads on still has the calculator's example.
fn example_loads(i: &WoodShearwallInput) -> bool {
    let e = WoodShearwallInput::default();
    i.loads.is_none() && (i.wind_lb, i.seismic_lb, i.dead_plf) == (e.wind_lb, e.seismic_lb, e.dead_plf)
}

fn read(c: CalcNodeDto) -> SesResult<WallCheck> {
    let odd = |e: serde_json::Error| SesError::Internal(format!("shear wall sheet {} did not read: {e}", c.id));
    let input: WoodShearwallInput = serde_json::from_value(c.input).map_err(odd)?;
    let r: WoodShearwallResult = serde_json::from_value(c.result).map_err(odd)?;
    let shear = r.v_wind_plf.max(r.v_seismic_plf);
    let not_ready = if example_loads(&input) {
        Some("still has the example loads".to_string())
    } else if shear <= 0.0 {
        Some("has no wind or seismic load yet".to_string())
    } else {
        None
    };
    Ok(WallCheck {
        sheet: c.id,
        title: c.title,
        tension_lb: r.governing_tension_lb,
        shear_plf: shear,
        length_ft: input.length_ft,
        height_ft: input.height_ft,
        segments: if r.method == DesignMethod::Segmented { r.piers.len() } else { 1 },
        stale: c.stale || c.needs_upgrade,
        not_ready,
    })
}

impl WallChecks for AnalysisService {
    fn checks(&self, wall: NodeRef) -> SesResult<Vec<WallCheck>> {
        self.calcs.checks_on(wall)?.into_iter().filter(|c| c.method == METHOD).map(read).collect()
    }

    fn sheets(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<(NodeRef, String)>> {
        Ok(self.calcs.list(p, project)?.into_iter().filter(|c| c.method == METHOD).map(|c| (c.id, c.title)).collect())
    }

    fn start(&self, p: &Principal, project: NodeRef, wall: NodeRef, name: &str) -> SesResult<NodeRef> {
        let blank = WoodShearwallInput { wind_lb: 0.0, seismic_lb: 0.0, dead_plf: 0.0, ..WoodShearwallInput::default() };
        let input = serde_json::to_value(blank).map_err(|e| SesError::Internal(e.to_string()))?;
        let reads = [("/length_ft", "size.x", true), ("/height_ft", "size.z", false)]
            .map(|(field, reading, low)| ThingInput { field: field.into(), thing: wall, reading: reading.into(), unit: "ft".into(), low });
        // Walls mostly share a name; their sheets must not.
        let name: String = format!("Shear wall: {name}").chars().take(110).collect();
        let taken = self.sheets(p, project)?;
        let title = (1..)
            .map(|n| if n == 1 { name.clone() } else { format!("{name} ({n})") })
            .find(|t| taken.iter().all(|(_, have)| have != t))
            .unwrap_or(name);
        let new = NewCheck { method: METHOD.into(), title, input: Some(input), of: vec![CheckOf { thing: wall, role: ROLE.into() }], reads: reads.into() };
        Ok(self.calcs.create_check(p, project, new)?.id)
    }

    fn link(&self, p: &Principal, project: NodeRef, wall: NodeRef, sheet: NodeRef) -> SesResult<()> {
        let c = self.calcs.get(p, sheet)?;
        if c.method != METHOD || c.project != project {
            return Err(SesError::Invalid("Pick one of this project's wood shear wall sheets.".into()));
        }
        self.calcs.cover(p, sheet, &CheckOf { thing: wall, role: ROLE.into() })
    }

    fn unlink(&self, p: &Principal, _project: NodeRef, wall: NodeRef, sheet: NodeRef) -> SesResult<()> {
        self.calcs.uncover(p, sheet, wall)
    }
}
