//! Real houses the sheets are proved on.
//!
//! A house here is one [`DesignCriteria`] every method's golden cases start
//! from, so a load made on one sheet is the load the next sheet is checked
//! with. The numbers are the plans'; a number the plans do not give says so
//! beside it.

use crate::geometry::{Axis, Block, RoofForm};
use crate::seismic_building::{SeismicBuildingCriteria, StoryItem, StoryLevel, WeightFrom};
use crate::roof_snow::{RoofMembers, SnowRoof, Thermal};
use crate::seismic_motion::TypedMotion;
use crate::site::{DesignCriteria, SeismicSnapshot, SiteClass, WindExposure};
use crate::{Adoption, BuildingCode};

/// Bailey residence, Sanpete County, Utah (plans of December 2026): a one
/// story truss-roof house with an attic loft, a garage and a wrapped porch.
///
/// On IBC 2024 and ASCE 7-22, the office's main code. The plans give their
/// site values on ASCE 7-16, so three of these are not the plans':
///
/// - `pg` 46 psf (strength level, Risk Category II) and `W2` 0.35 are the
///   ASCE Hazard Tool's for ASCE 7-22 at 39.44, -111.60, read 2026-12-25.
///   Utah law has no ground snow of its own for the IBC since H.B. 65
///   (2026), so the map governs unless the county asks for more: the plans'
///   40 psf is an allowable-stress value, 64 psf at strength level.
/// - The seismic values are the USGS service's for ASCE 7-22, Site Class D.
///
/// Sizes are scaled from sheets S-2, A-3 and A-4 (1/4 in. = 1 ft), good to
/// about 0.3 ft. Heights are above grade.
pub fn bailey() -> DesignCriteria {
    let mut c = house();
    c.code = BuildingCode::Ibc;
    c.adoption = Adoption::Ibc2024;
    c.snow.ground_snow_psf = 46.0;
    c.snow.winter_wind_w2 = Some(0.35);
    c.snow.snow_ct = 1.2;
    c.seismic = Some(SeismicSnapshot {
        ss: 0.59,
        s1: 0.17,
        sds: 0.52,
        sd1: 0.30,
        sms: 0.78,
        sm1: 0.45,
        sdc: "D".into(),
        pgam: 0.31,
        tl: 8.0,
        ts: 0.579,
        t0: 0.116,
        // The point asked for, rounded to 0.01 degree.
        request_url: "https://earthquake.usgs.gov/ws/designmaps/asce7-22.json?latitude=39.44&longitude=-111.60&riskCategory=II&siteClass=D".into(),
        response_date: String::new(),
        typed: None,
    });
    c
}

/// The same house on the basis its plans were drawn to: ASCE 7-16 with the
/// printed ground snow and seismic values.
pub fn bailey_2021() -> DesignCriteria {
    let mut c = house();
    c.code = BuildingCode::Irc;
    c.adoption = Adoption::Ibc2021;
    c.snow.ground_snow_psf = 40.0;
    c.snow.snow_ct = 1.1;
    // Ss, S1 and SDS as printed on the notes. The printed SDS is more than Ss
    // gives (Fa 1.18: 0.629), and the sheet says so. SD1 is not printed: the
    // sheet works it with Fv 2.08 (11.4.8 allows it for short buildings).
    c.seismic = Some(SeismicSnapshot::typed(TypedMotion { ss: Some(0.80), s1: Some(0.26), sds: Some(0.667), ..Default::default() }));
    c
}

/// What both editions share: the place, the wind, the weights and the shape.
fn house() -> DesignCriteria {
    let mut c = DesignCriteria::residential_preset();
    c.site.address = "39°26'23.8\"N 111°35'54.9\"W, Sanpete County, UT".into();
    c.site.latitude = Some(39.439_944);
    c.site.longitude = Some(-111.598_583);
    // Utah Snow Load Study elevation grid at the coordinates; not on the plans.
    c.site.elevation_ft = Some(5457.0);
    c.site.site_class = SiteClass::D;
    c.snow.snow_ce = 1.0;
    c.wind_site.wind_speed_mph = 115.0;
    c.wind_site.wind_exposure = WindExposure::C;

    c.materials.concrete_fc_psi = 3000.0;
    c.materials.soil_bearing_psf = 1500.0;
    c.soil.frost_depth_in = Some(30.0);

    for s in &mut c.surfaces {
        s.dead_psf = match s.id.as_str() {
            "roof" => 15.0,
            // Not on the plans: 2x6 wall with sheathing, siding and gypsum board.
            "wall" => 12.0,
            _ => 12.0,
        };
        // The notes give one floor live load for every room.
        if s.id == "sleep" {
            s.live_override_psf = Some(40.0);
        }
    }

    // Where one roof runs into another at a valley (no wall between them)
    // the blocks stand 0.1 ft apart: touching blocks would be read as a step.
    let gable = |id: &str, name: &str, at: [f64; 2], size: [f64; 2], eave_ft: f64, pitch: f64, ridge: Axis| Block {
        x: at[0],
        y: at[1],
        length: size[0],
        width: size[1],
        eave_ft,
        pitch,
        ridge,
        overhang: crate::parts::Overhangs { north: 1.0, south: 1.0, east: 1.0, west: 1.0 },
        ..Block::new(id, name)
    };
    c.building.blocks = vec![
        gable("great", "Great room", [36.7, 1.6], [34.5, 37.6], 15.15, 6.0, Axis::X),
        gable("east", "East bedrooms", [71.2, 5.1], [12.4, 34.3], 9.98, 6.0, Axis::X),
        gable("link", "Pantry and mud room", [30.6, 5.1], [6.1, 34.0], 10.05, 6.0, Axis::X),
        gable("garage", "Garage", [0.0, 0.0], [27.2, 25.2], 11.97, 10.0, Axis::Y),
        gable("master", "Master suite", [0.0, 25.3], [30.5, 27.2], 12.1, 6.0, Axis::Y),
        gable("northeast", "Northeast bedroom", [71.2, 39.5], [12.4, 7.5], 10.5, 6.0, Axis::Y),
        Block {
            x: 28.5,
            y: -5.8,
            length: 51.1,
            width: 7.4,
            eave_ft: 10.03,
            roof: RoofForm::Mono,
            pitch: 4.0,
            ridge: Axis::X,
            porch: true,
            ..Block::new("porch", "Front porch")
        },
    ];
    // Trusses over a ventilated attic with R-49. The porch is open below.
    c.roofs = c
        .building
        .blocks
        .iter()
        .map(|b| {
            let r = SnowRoof { members: RoofMembers::Trusses, ..SnowRoof::following(b) };
            if b.porch {
                SnowRoof { thermal: Thermal::Unheated, members: RoofMembers::Rafters, ..r }
            } else {
                SnowRoof { thermal: Thermal::ColdVentilated, r_value: Some(49.0), ventilated: true, ..r }
            }
        })
        .collect();
    c.building.blocks_edited();
    c.seismic_building = weights();
    c
}

/// The house as six diaphragms for the seismic sheet: the roof pieces that
/// S-2 steps apart or turns the trusses between, each with the walls that
/// lean on it. One story, so all at one height, the mean height of the great
/// room roof. The plan areas add to 4,203 ft2; A-4 prints 4,204 for the attic.
fn weights() -> SeismicBuildingCriteria {
    let mut sb = SeismicBuildingCriteria { weight_from: WeightFrom::Stories, ..Default::default() };
    // Roof on plan with its 1 ft overhangs, outside walls (upper half, and
    // gables), inside walls (upper half): ft2, measured on A-1, A-3, A-4.
    for (id, name, roof, outside, inside) in [
        ("garage", "Garage roof and loft", 741.0, 452.0, 276.0),
        ("master", "Master suite roof", 939.0, 594.0, 550.0),
        ("link", "Pantry and mud room roof", 286.0, 75.0, 338.0),
        ("great", "Great room and patio roof", 1465.0, 1018.0, 227.0),
        ("east", "East bedrooms roof", 668.0, 609.0, 441.0),
        ("porch", "Front porch roof", 514.0, 0.0, 0.0),
    ] {
        sb.levels.push(StoryLevel { id: id.into(), name: name.into(), elevation_ft: Some(20.0) });
        let mut row = |what: &str, surface: Option<&str>, psf: Option<f64>, area: f64| {
            if area > 0.0 {
                sb.items.push(StoryItem {
                    id: format!("{id}-{}", sb.items.len() + 1),
                    level: id.into(),
                    surface: surface.map(String::from),
                    psf,
                    area_ft2: Some(area),
                    name: what.into(),
                    storage: false,
                });
            }
        };
        row("Roof and ceiling", Some("roof"), None, roof);
        row("Outside walls", Some("wall"), None, outside);
        // Not on the plans: 2x4 studs with gypsum board both sides.
        row("Inside walls", None, Some(8.0), inside);
        if id == "garage" {
            // A-2: 325 ft2 on the attic trusses' bottom chords, 8 ft walls.
            row("Loft floor", Some("main"), None, 325.0);
            row("Loft walls", None, Some(8.0), 616.0);
        }
    }
    sb
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snow(c: DesignCriteria) -> impl Fn(&str) -> f64 {
        let w = crate::criteria_work(crate::SNOW_ID, &c).expect("a criteria sheet").expect("the sheet works");
        move |key| w.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key).and_then(|l| l.value).unwrap_or_else(|| panic!("no {key}"))
    }

    fn near(got: f64, want: f64) {
        assert!((got - want).abs() <= 0.005 * want.abs(), "{got} is not {want}");
    }

    /// Worked by hand from ASCE 7-22 7.3, 7.6.1, 7.7 and 7.9.
    #[test]
    fn bailey_snow_on_asce_7_22_matches_the_hand_calculation() {
        let v = snow(bailey());
        // 0.7 × 1.0 × 1.2 × 46, and Cs 1.0 at 26.6° on a cold roof.
        near(v("roof/great/ps"), 38.64);
        // hd = 1.5 √(46^0.74 × 18.8^0.7 × 0.35^1.7 / 19.98) = 1.583 ft;
        // 1.583 × 19.98 / √2 and 8 × √2 × 1.583 / 3.
        near(v("roof/great/pu_wind"), 11.59);
        near(v("roof/great/pu_sur"), 22.36);
        near(v("roof/great/pu_w"), 5.969);
        // lu 34.5 ft: hd 1.958 ft, w = 4 hd, pd = 19.98 hd.
        near(v("step/great-east/pd"), 39.11);
        near(v("step/great-east/w"), 7.830);
        // 0.4 × 38.64 × 18.8 = 290.6 plf over 15 ft; the porch is 7.4 ft.
        near(v("step/great-porch/sliding"), 143.3);
        near(v("step/great-porch/sliding_psf"), 19.37);
    }

    /// Worked by hand from ASCE 7-16: the plans round 30.8 psf to 30.
    #[test]
    fn bailey_snow_on_asce_7_16_matches_the_hand_calculation() {
        let v = snow(bailey_2021());
        near(v("roof/great/ps"), 30.8);
        // hd = 0.43 × 34.5^(1/3) × 50^(1/4) − 1.5 = 2.22 ft at 19.2 pcf.
        near(v("step/great-east/pd"), 42.7);
        near(v("step/great-east/w"), 8.89);
    }

    /// Worked by hand outside SES: W = 4,613 x (15 + snow) + 2,748 x 12 +
    /// 1,832 x 8 + 325 x 12 + 616 x 8, V = SDS W / 6.5.
    #[test]
    fn bailey_seismic_forces_match_the_hand_calculation() {
        let of = |c: DesignCriteria| crate::evaluate_seismic_building(&c).expect("the sheet works");
        let v = |s: &crate::SeismicBuildingSheet, k: &str| crate::seismic_building::line(s, &format!("seismic_building/{k}")).and_then(|l| l.value).unwrap_or_else(|| panic!("no {k}"));
        // Roof snow is 38.64 psf, not over Utah's 45 psf: none in W.
        let s = of(bailey());
        near(v(&s, "snow"), 0.0);
        near(v(&s, "w"), 125.66);
        near(v(&s, "t"), 0.189);
        near(v(&s, "cs"), 0.0800);
        near(v(&s, "v"), 10.05);
        // 0.7 x 1.3 x 10.05.
        near(v(&s, "v_asd"), 9.148);
        // Great room: 1,465 x 15 + 1,018 x 12 + 227 x 8 = 36.01 kips.
        let great = s.diaphragms.iter().find(|d| d.id == "great").expect("great room");
        near(great.wpx_kips, 36.01);
        near(great.fx_kips, 2.881);
        // 0.2 x 0.52 = 0.104 is more than Cs 0.080.
        near(great.fpx_kips, 3.745);
        assert_eq!(great.governs, "minimum");
        assert!((s.diaphragms.iter().map(|d| d.fx_kips).sum::<f64>() - v(&s, "v")).abs() < 1e-9);
        // As printed on the plans: (0.20 + 0.025 x 0.457) x 30.8 = 6.512 psf.
        let s = of(bailey_2021());
        near(v(&s, "snow"), 6.512);
        near(v(&s, "w"), 155.7);
        near(v(&s, "v"), 15.98);
    }

    #[test]
    fn the_drawing_keeps_every_block_and_only_the_real_steps() {
        for c in [bailey(), bailey_2021()] {
            assert_eq!(crate::BuildingGeometry::from_parts(c.building.parts.clone()).blocks.len(), 7);
            let steps = crate::building_steps(&c.building);
            assert_eq!(steps.len(), 3, "great room over the east wing, the link and the porch: {steps:?}");
        }
    }
}
