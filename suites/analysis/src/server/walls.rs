//! Shear wall sheets as drafting asks for them (ADR 0143).

use ses_calc_store::dto::{CalcNodeDto, CheckOf, NewCheck, ThingInput};
use ses_ports::{CornerStraps, Hold, NodeRef, Principal, SesError, SesResult, WallCheck, WallChecks, WallHole};
use ses_wood::lumber::values;
use ses_wood::shearwall::{DesignMethod, Geometry, WoodShearwallInput, WoodShearwallResult};

use super::AnalysisService;

pub(super) const METHOD: &str = "wood_shearwall";
/// The role a wall plays for its shear wall check.
const ROLE: &str = "wall";

/// A sheet nobody has typed loads on still has the calculator's example.
fn example_loads(i: &WoodShearwallInput) -> bool {
    let e = WoodShearwallInput::default();
    i.loads.is_none() && (i.wind_lb, i.seismic_lb, i.dead_plf) == (e.wind_lb, e.seismic_lb, e.dead_plf)
}

/// Where the sheet's method holds the wall down (ADR 0162). Perforated and
/// force-transfer walls act as one length, held at the wall's two ends.
/// Otherwise each full-height length stands alone, held at both of its own.
fn holds(i: &WoodShearwallInput, r: &WoodShearwallResult) -> Vec<Hold> {
    let geom = Geometry { length_ft: i.length_ft, height_ft: i.height_ft, openings: i.openings.clone() };
    // The sheet ran, so it has lengths of wall.
    let piers = geom.piers().unwrap_or_default();
    let pair = |from: f64, to: f64, tension_lb: f64| [Hold { x_ft: from, ends: false, tension_lb }, Hold { x_ft: to, ends: true, tension_lb }];
    match (i.method, piers.first(), piers.last()) {
        (DesignMethod::Perforated | DesignMethod::ForceTransfer, Some(a), Some(b)) => pair(a.x_ft, b.x_ft + b.width_ft, r.governing_tension_lb).into(),
        _ => piers
            .iter()
            .flat_map(|p| {
                let own = r.piers.iter().find(|f| f.index == p.index).map_or(r.governing_tension_lb, |f| f.tension_lb);
                pair(p.x_ft, p.x_ft + p.width_ft, own)
            })
            .collect(),
    }
}

/// Its openings in order along the wall, each with its place in the input.
fn holes(i: &WoodShearwallInput) -> Vec<(usize, WallHole)> {
    let mut all: Vec<(usize, WallHole)> =
        i.openings.iter().map(|o| WallHole { x: [o.x_ft, o.right_ft()], z: [o.sill_ft, o.head_ft(i.height_ft)] }).enumerate().collect();
    all.sort_by(|a, b| a.1.x[0].total_cmp(&b.1.x[0]));
    all
}

/// The strap the sheet picked for its force-transfer corners (ADR 0165).
fn corners(i: &WoodShearwallInput, r: &WoodShearwallResult) -> Option<CornerStraps> {
    let (pick, t) = (r.strap.as_ref()?, r.transfer.as_ref()?);
    // The same table the sheet picked from.
    let dense = i.g_override.unwrap_or(values(i.framing_species, i.framing_grade).g) >= 0.5 - 1e-9;
    let s = ses_hardware::opening_straps(dense).into_iter().find(|s| s.model == pick.model)?;
    let pulls = holes(i).iter().map(|(k, _)| t.straps.iter().find(|s| s.opening_index == *k).map_or([0.0; 2], |s| [s.left_lb.abs(), s.right_lb.abs()])).collect();
    // A sheet saved before 4.0.0 has no lengths: half the strap, as then.
    let reach = |k: usize, left: bool| r.strap_zones.iter().find(|z| z.opening_index == k && z.left == left).map_or(s.length / 2.0, |z| z.reach_in);
    let reach_in = holes(i).iter().map(|(k, _)| [reach(*k, true), reach(*k, false)]).collect();
    Some(CornerStraps { reach_in, model: s.model, allowable_lb: pick.allowable_lb, fasteners: pick.fasteners.clone(), length_in: s.length, width_in: s.width, pulls })
}

/// What a sheet reads from its drawn wall: its size, and the openings in it
/// (ADR 0177), which mean nothing without the size.
fn reads_of(wall: NodeRef) -> Vec<ThingInput> {
    [("/length_ft", "size.x", true), ("/height_ft", "size.z", false), ("/openings", ses_ports::OPENINGS, false)]
        .map(|(field, reading, low)| ThingInput { field: field.into(), thing: wall, reading: reading.into(), unit: "ft".into(), low })
        .into()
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
        method: r.method.label().into(),
        holds: holds(&input, &r),
        shear_plf: shear,
        length_ft: input.length_ft,
        height_ft: input.height_ft,
        openings: holes(&input).into_iter().map(|(_, h)| h).collect(),
        corners: corners(&input, &r).filter(|_| not_ready.is_none()),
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
        let blank = WoodShearwallInput { wind_lb: 0.0, seismic_lb: 0.0, dead_plf: 0.0, ..self.load_criteria(project)?.sheet_starts.in_force().shearwall(&WoodShearwallInput::default()) };
        let input = serde_json::to_value(blank).map_err(|e| SesError::Internal(e.to_string()))?;
        // Walls mostly share a name; their sheets must not.
        let name: String = format!("Shear wall: {name}").chars().take(110).collect();
        let taken = self.sheets(p, project)?;
        let title = (1..)
            .map(|n| if n == 1 { name.clone() } else { format!("{name} ({n})") })
            .find(|t| taken.iter().all(|(_, have)| have != t))
            .unwrap_or(name);
        let new = NewCheck { method: METHOD.into(), title, input: Some(input), of: vec![CheckOf { thing: wall, role: ROLE.into() }], reads: reads_of(wall) };
        Ok(self.calcs.create_check(p, project, new)?.id)
    }

    fn link(&self, p: &Principal, project: NodeRef, wall: NodeRef, sheet: NodeRef) -> SesResult<()> {
        let c = self.calcs.get(p, sheet)?;
        if c.method != METHOD || c.project != project {
            return Err(SesError::Invalid("Pick one of this project's wood shear wall sheets.".into()));
        }
        self.calcs.cover(p, sheet, &CheckOf { thing: wall, role: ROLE.into() })
    }

    fn follow_openings(&self, p: &Principal, project: NodeRef, wall: NodeRef, sheet: NodeRef) -> SesResult<()> {
        self.link(p, project, wall, sheet)?;
        self.calcs.read_also(p, sheet, wall, reads_of(wall))
    }

    fn drawing_changed(&self, p: &Principal, project: NodeRef) -> bool {
        // One who may not run analyses leaves them stale, and they say so.
        self.calcs.refresh(p, project).is_ok_and(|r| !r.updated.is_empty())
    }

    fn unlink(&self, p: &Principal, _project: NodeRef, wall: NodeRef, sheet: NodeRef) -> SesResult<()> {
        self.calcs.uncover(p, sheet, wall)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_wood::shearwall::{Opening, evaluate};

    fn at(i: &WoodShearwallInput) -> Vec<(f64, bool, f64)> {
        holds(i, &evaluate(i).unwrap()).iter().map(|h| (h.x_ft, h.ends, h.tension_lb.round())).collect()
    }

    #[test]
    fn a_force_transfer_sheet_says_its_corner_straps() {
        let mut i = WoodShearwallInput::force_transfer_example();
        // Typed out of order, as an engineer adds them.
        i.length_ft = 24.0;
        i.openings = [15.0, 4.0].map(|x_ft| Opening { x_ft, width_ft: 4.0, sill_ft: 3.0, height_ft: 4.0 }).into();
        let r = evaluate(&i).unwrap();
        let c = corners(&i, &r).unwrap();
        assert_eq!(Some(&c.model), r.strap.as_ref().map(|s| &s.model));
        assert!(c.length_in > 0.0 && c.width_in > 0.0);
        // Beside the first opening are 4 ft and 7 ft: the wider is stiffer, so
        // it takes more than its width's part of the strap force (ADR 0172).
        let [a, b] = c.pulls[0];
        assert!(a / b < 4.0 / 7.0, "{:?}", c.pulls);
        assert_eq!(c.pulls.iter().flatten().fold(0.0_f64, |m, v| m.max(*v)), r.strap.as_ref().unwrap().force_lb);
        // The lengths come with the opening they are for, typed second here.
        let own = |left| r.strap_zones.iter().find(|z| z.opening_index == 1 && z.left == left).unwrap().reach_in;
        assert_eq!(c.reach_in[0], [own(true), own(false)]);
        assert_eq!(holes(&i)[0].1, WallHole { x: [4.0, 8.0], z: [3.0, 7.0] });
        let p = WoodShearwallInput::perforated_example();
        assert_eq!(corners(&p, &evaluate(&p).unwrap()), None);
    }

    #[test]
    fn the_method_says_where_a_wall_is_held_down() {
        // One length with a hole in it: the wall's two ends, whichever way.
        for i in [WoodShearwallInput::perforated_example(), WoodShearwallInput::force_transfer_example()] {
            let t = evaluate(&i).unwrap().governing_tension_lb.round();
            assert!(t > 0.0);
            assert_eq!(at(&i), [(0.0, false, t), (i.length_ft, true, t)]);
        }
        // Each length on its own: both ends of each, with its own pull.
        let door = Opening { x_ft: 4.0, width_ft: 4.0, sill_ft: 0.0, height_ft: 10.0 };
        let i = WoodShearwallInput { openings: vec![door], ..WoodShearwallInput::default() };
        let r = evaluate(&i).unwrap();
        let (a, b) = (r.piers[0].tension_lb.round(), r.piers[1].tension_lb.round());
        assert_ne!(a, b, "each length pulls up with its own");
        assert_eq!(at(&i), [(0.0, false, a), (4.0, true, a), (8.0, false, b), (16.0, true, b)]);
    }
}
