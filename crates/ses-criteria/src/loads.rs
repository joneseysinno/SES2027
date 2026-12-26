//! Load types per building surface, and office material defaults.
//!
//! A surface used to carry one dead and one live load. Real surfaces carry
//! more: a roof sees roof live, snow, ice and rain; a wall sees wind and
//! seismic. Each extra load is a [`SurfaceLoad`]; its value is either
//! entered or derived from the rest of the criteria (snow from the flat
//! roof snow load, wall seismic from SDS), and [`load_lines`] says which.
//! Every resolved load also becomes a shared value node calculators can
//! link to (see [`crate::values`]).

use serde::{Deserialize, Serialize};

use crate::site::{BuildingSurface, DesignCriteria, SurfaceKind};

/// ASCE 7-22 Chapter 2 load types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadType {
    Dead,
    Live,
    RoofLive,
    Snow,
    Ice,
    Rain,
    Wind,
    Seismic,
}

impl LoadType {
    /// The types a surface lists besides its dead and live load.
    pub const EXTRA: [LoadType; 6] = [
        Self::RoofLive,
        Self::Snow,
        Self::Ice,
        Self::Rain,
        Self::Wind,
        Self::Seismic,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Dead => "dead",
            Self::Live => "live",
            Self::RoofLive => "roof_live",
            Self::Snow => "snow",
            Self::Ice => "ice",
            Self::Rain => "rain",
            Self::Wind => "wind",
            Self::Seismic => "seismic",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        [Self::Dead, Self::Live]
            .into_iter()
            .chain(Self::EXTRA)
            .find(|t| t.id() == s)
    }

    /// ASCE 7-22 §2.2 symbol.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Dead => "D",
            Self::Live => "L",
            Self::RoofLive => "Lr",
            Self::Snow => "S",
            Self::Ice => "Di",
            Self::Rain => "R",
            Self::Wind => "W",
            Self::Seismic => "E",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dead => "Dead",
            Self::Live => "Live",
            Self::RoofLive => "Roof live",
            Self::Snow => "Snow",
            Self::Ice => "Ice",
            Self::Rain => "Rain",
            Self::Wind => "Wind",
            Self::Seismic => "Seismic",
        }
    }

    /// Quantity concept in the code library (`ses-codes`).
    pub fn concept(self) -> &'static str {
        match self {
            Self::Dead => "load.dead",
            Self::Live => "load.live",
            Self::RoofLive => "load.roof_live",
            Self::Snow => "load.snow",
            Self::Ice => "load.ice",
            Self::Rain => "load.rain",
            Self::Wind => "load.wind",
            Self::Seismic => "load.seismic",
        }
    }
}

/// One extra load on a surface. `psf: None` means "derive it" where SES
/// can (see [`resolve`]); otherwise the engineer enters it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceLoad {
    pub load: LoadType,
    #[serde(default)]
    pub psf: Option<f64>,
}

impl SurfaceLoad {
    pub fn derived(load: LoadType) -> Self {
        Self { load, psf: None }
    }
}

/// What a new surface of `kind` carries besides dead and live.
pub fn default_loads(kind: SurfaceKind) -> Vec<SurfaceLoad> {
    use LoadType::*;
    let types: &[LoadType] = match kind {
        SurfaceKind::Roof => &[RoofLive, Snow, Ice, Rain],
        SurfaceKind::Wall => &[Wind, Seismic],
        SurfaceKind::Deck => &[Snow],
        _ => &[],
    };
    types.iter().map(|t| SurfaceLoad::derived(*t)).collect()
}

/// A resolved load for sheets and value nodes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadLine {
    pub load: LoadType,
    pub symbol: String,
    pub label: String,
    /// `None` when it must be entered and was not.
    pub psf: Option<f64>,
    pub source: String,
}

/// The value of one load on `surface` and where it comes from.
pub fn resolve(surface: &BuildingSurface, load: &SurfaceLoad, c: &DesignCriteria) -> (Option<f64>, String) {
    if let Some(v) = load.psf {
        return (Some(v), "entered".into());
    }
    let asce = || c.frame().edition_id("ASCE 7");
    match load.load {
        LoadType::Dead => (Some(surface.dead_psf), "entered".into()),
        LoadType::Live => (Some(surface.resolved_live_psf(&c.surfaces)), "Table 4.3-1".into()),
        LoadType::RoofLive => (Some(20.0), "Table 4.3-1, ordinary roofs".into()),
        LoadType::Snow => match surface.kind {
            SurfaceKind::Wall | SurfaceKind::Floor | SurfaceKind::Stairs | SurfaceKind::Garage => {
                (None, "enter (not a roof)".into())
            }
            _ => {
                let source = if c.snow.flat_roof_snow_psf.is_some() {
                    "flat roof snow pf (entered on Roof snow)".to_string()
                } else {
                    format!("flat roof snow pf, {}", crate::sheet::flat_roof(c, &c.frame()).pf.cite.label())
                };
                (Some(c.flat_roof_psf()), source)
            }
        },
        LoadType::Seismic => match (&c.motion().values, surface.kind) {
            (Some(s), SurfaceKind::Wall) if surface.dead_psf > 0.0 => {
                let ie = c.site.risk_category.seismic_importance();
                let k = (0.4 * s.sds * ie).max(0.1);
                (
                    Some(k * surface.dead_psf),
                    format!("{} §12.11.1: {k:.3} × wall weight (0.4 SDS Ie, ≥ 0.1)", asce()),
                )
            }
            (None, SurfaceKind::Wall) => (None, "needs SDS (look up Seismic) or enter".into()),
            (_, SurfaceKind::Wall) => (None, "needs the wall dead load, or enter".into()),
            _ => (None, "enter".into()),
        },
        LoadType::Ice => (None, format!("enter ({} Ch. 10 ice weight)", asce())),
        LoadType::Rain => (None, format!("enter ({} Ch. 8)", asce())),
        LoadType::Wind => (None, format!("enter design pressure ({} Ch. 27–30)", asce())),
    }
}

/// Dead, live, and every resolved extra load on the surface named `surface_id`,
/// in psf. The name is the surface's. `None` when the project has no such surface.
pub fn surface_amounts(c: &DesignCriteria, surface_id: &str) -> Option<(String, Vec<(String, f64)>)> {
    let surface = c.surfaces.iter().find(|s| s.id == surface_id)?;
    let mut out = vec![("dead".into(), surface.dead_psf)];
    let lines = load_lines(surface, c);
    // An ordinary roof's live load is its roof live load (ASCE 7 table
    // 4.3-1): listed as Lr, it is not there a second time as L.
    let is_lr = surface.occupancy == crate::LiveLoadOccupancy::OrdinaryRoof && lines.iter().any(|l| l.load == LoadType::RoofLive && l.psf.is_some());
    if !is_lr {
        out.push(("live".into(), surface.resolved_live_psf(&c.surfaces)));
    }
    // Wind and earthquake on a wall push it sideways (ASCE 7 ch. 30 and
    // 12.11.1). They are not weight on what stands under it (ADR 0174).
    let sideways = |l: &LoadLine| surface.kind == SurfaceKind::Wall && matches!(l.load, LoadType::Wind | LoadType::Seismic);
    for line in lines.into_iter().filter(|l| !sideways(l)) {
        if let Some(v) = line.psf {
            if !out.iter().any(|(id, _)| id == line.load.id()) {
                out.push((line.load.id().into(), v));
            }
        }
    }
    Some((surface.name.clone(), out))
}

/// Copy linked building surfaces and diaphragm lines onto `loads`.
///
/// A load that is typed by hand is left as it is. A missing surface or line
/// leaves the stored magnitudes.
pub fn refresh_loads(
    loads: &mut [ses_calc::loads::TypedLoad],
    c: &DesignCriteria,
    diaphragms: Option<&serde_json::Value>,
) {
    for load in loads {
        if let Some(docs) = diaphragms {
            ses_calc::loads::refresh_diaphragm(load, docs);
        }
        refresh_building(load, c);
    }
}

/// Copy a building surface's pressures onto a load that points at it.
pub fn refresh_building(load: &mut ses_calc::loads::TypedLoad, c: &DesignCriteria) {
    if load.source != ses_calc::loads::source_building() {
        return;
    }
    let Some((name, amounts)) = surface_amounts(c, &load.surface_id) else {
        return;
    };
    if load.label.is_empty() {
        load.label = name;
    }
    load.cases = amounts
        .into_iter()
        .map(|(id, v)| ses_calc::loads::CaseAmount::new(&id, v, "psf"))
        .collect();
}

/// Every extra load on `surface`, resolved.
pub fn load_lines(surface: &BuildingSurface, c: &DesignCriteria) -> Vec<LoadLine> {
    surface
        .extra_loads()
        .iter()
        .map(|l| {
            let (psf, source) = resolve(surface, l, c);
            LoadLine {
                load: l.load,
                symbol: l.load.symbol().into(),
                label: l.load.label().into(),
                psf,
                source,
            }
        })
        .collect()
}

/// Material values the office designs with unless a project says otherwise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialCriteria {
    /// f′c. Office default 2500 psi for everything (aj, 2026-12-02: conservative).
    #[serde(default = "fc_default")]
    pub concrete_fc_psi: f64,
    /// fy of reinforcement, Grade 60.
    #[serde(default = "fy_default")]
    pub rebar_fy_psi: f64,
    /// Allowable soil bearing. 1500 psf is IBC Table 1806.2's lowest
    /// presumptive value (clay and silt); use the geotech report when there is one.
    #[serde(default = "q_default")]
    pub soil_bearing_psf: f64,
    /// Sawn lumber, glulam and LVL the member sheets take (ADR 0222).
    #[serde(default)]
    pub wood: ses_wood::WoodStock,
}

fn fc_default() -> f64 {
    2500.0
}
fn fy_default() -> f64 {
    60_000.0
}
fn q_default() -> f64 {
    1500.0
}

impl Default for MaterialCriteria {
    fn default() -> Self {
        Self {
            concrete_fc_psi: fc_default(),
            rebar_fy_psi: fy_default(),
            soil_bearing_psf: q_default(),
            wood: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::{LiveLoadOccupancy, SeismicSnapshot};

    fn wall(dead: f64) -> BuildingSurface {
        BuildingSurface {
            id: "w".into(),
            name: "Wall".into(),
            kind: SurfaceKind::Wall,
            dead_psf: dead,
            occupancy: LiveLoadOccupancy::NoLive,
            live_override_psf: None,
            serves: None,
            loads: None,
        }
    }

    fn snapshot(sds: f64) -> SeismicSnapshot {
        SeismicSnapshot {
            ss: 0.0, s1: 0.0, sds, sd1: 0.0, sms: 0.0, sm1: 0.0, sdc: "D".into(),
            pgam: 0.0, tl: 0.0, ts: 0.0, t0: 0.0,
            request_url: String::new(), response_date: String::new(), typed: None,
        }
    }

    #[test]
    fn roofs_and_walls_get_their_usual_loads() {
        let ids = |k| default_loads(k).iter().map(|l| l.load.id()).collect::<Vec<_>>();
        assert_eq!(ids(SurfaceKind::Roof), ["roof_live", "snow", "ice", "rain"]);
        assert_eq!(ids(SurfaceKind::Wall), ["wind", "seismic"]);
        assert!(ids(SurfaceKind::Floor).is_empty());
    }

    #[test]
    fn roof_snow_follows_the_flat_roof_snow_load() {
        let mut c = DesignCriteria::default();
        c.snow.ground_snow_psf = 43.0;
        c.use_residential_surfaces();
        let roof = &c.surfaces[0];
        let lines = load_lines(roof, &c);
        let snow = lines.iter().find(|l| l.load == LoadType::Snow).unwrap();
        assert_eq!(snow.psf, Some(c.flat_roof_psf()));
        assert!((snow.psf.unwrap() - 30.1).abs() < 1e-9, "0.7 × 43");
        let lr = lines.iter().find(|l| l.load == LoadType::RoofLive).unwrap();
        assert_eq!(lr.psf, Some(20.0));
        let ice = lines.iter().find(|l| l.load == LoadType::Ice).unwrap();
        assert_eq!(ice.psf, None, "ice is entered");
    }

    #[test]
    fn a_roofs_live_load_counts_once() {
        let mut c = DesignCriteria::residential_preset();
        let ids = |c: &DesignCriteria| surface_amounts(c, "roof").unwrap().1.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        let first = ids(&c);
        assert!(first.contains(&"roof_live".to_string()) && !first.contains(&"live".to_string()), "{first:?}");
        // With no Lr on its list, its live load is all there is.
        c.surfaces[0].loads = Some(vec![]);
        assert_eq!(ids(&c), ["dead", "live"]);
    }

    #[test]
    fn wall_seismic_is_0_4_sds_ie_times_the_wall_weight_with_a_floor() {
        let mut c = DesignCriteria::default();
        let w = wall(50.0);
        let e = SurfaceLoad::derived(LoadType::Seismic);
        assert_eq!(resolve(&w, &e, &c).0, None, "no SDS yet");
        c.seismic = Some(snapshot(1.0));
        assert!((resolve(&w, &e, &c).0.unwrap() - 20.0).abs() < 1e-9);
        c.site.risk_category = crate::site::RiskCategory::IV;
        assert!((resolve(&w, &e, &c).0.unwrap() - 30.0).abs() < 1e-9, "Ie 1.5");
        c.site.risk_category = crate::site::RiskCategory::II;
        c.seismic = Some(snapshot(0.1));
        assert!((resolve(&w, &e, &c).0.unwrap() - 5.0).abs() < 1e-9, "0.1 Wp minimum");
    }

    #[test]
    fn a_walls_wind_and_earthquake_are_not_weight_on_what_is_under_it() {
        let mut c = DesignCriteria { seismic: Some(snapshot(1.0)), ..DesignCriteria::default() };
        let mut w = wall(12.0);
        w.loads = Some(vec![SurfaceLoad { load: LoadType::Wind, psf: Some(25.0) }, SurfaceLoad::derived(LoadType::Seismic)]);
        c.surfaces.push(w.clone());
        assert_eq!(load_lines(&w, &c).iter().filter(|l| l.psf.is_some()).count(), 2, "the criteria still show both");
        let ids: Vec<_> = surface_amounts(&c, "w").unwrap().1.into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, ["dead", "live"]);
    }

    #[test]
    fn an_entered_value_wins_and_an_empty_list_means_none() {
        let c = DesignCriteria::default();
        let mut w = wall(10.0);
        w.loads = Some(vec![SurfaceLoad { load: LoadType::Wind, psf: Some(25.0) }]);
        let lines = load_lines(&w, &c);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].psf, Some(25.0));
        assert_eq!(lines[0].source, "entered");
        w.loads = Some(vec![]);
        assert!(load_lines(&w, &c).is_empty());
    }

    #[test]
    fn criteria_saved_before_materials_load_with_office_defaults() {
        let old = serde_json::json!({
            "revision": 3, "site": serde_json::to_value(crate::site::SiteCriteria::default()).unwrap(),
            "surfaces": [{"id": "r", "name": "Roof", "kind": "roof", "dead_psf": 15.0,
                          "occupancy": "ordinary_roof", "live_override_psf": null, "serves": null}]
        });
        let c: DesignCriteria = serde_json::from_value(old).unwrap();
        assert_eq!(c.materials.concrete_fc_psi, 2500.0);
        assert_eq!(c.surfaces[0].loads, None);
        assert_eq!(c.surfaces[0].extra_loads().len(), 4);
    }

    #[test]
    fn the_residential_surfaces_leave_the_site_alone() {
        let mut c = DesignCriteria::default();
        c.site.address = "Parcel 5".into();
        c.snow.ground_snow_psf = 43.0;
        c.seismic = Some(snapshot(0.5));
        c.use_residential_surfaces();
        assert_eq!(c.site.address, "Parcel 5");
        assert_eq!(c.snow.ground_snow_psf, 43.0);
        assert!(c.seismic.is_some());
        assert_eq!(c.surfaces.len(), 5);
    }
}
