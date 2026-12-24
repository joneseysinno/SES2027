//! Nailing schedules that work: the sheet's panel with every nail, blocking,
//! spacing and framing width the tables list, each run through the whole
//! check, least work to build first.

use serde::{Deserialize, Serialize};

use super::{CommonNail, FramingFace, NailSpacing, NailingZoneMode, WoodDiaphragmInput, evaluate, lookup, table_key};

/// One schedule for the sheathing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub blocked: bool,
    pub nail: CommonNail,
    pub boundary_spacing: NailSpacing,
    pub framing_face: FramingFace,
    pub zone_mode: NailingZoneMode,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleOption {
    pub schedule: Schedule,
    pub label: String,
    /// Sheathing capacity, wind and seismic, plf.
    pub v_wind_plf: f64,
    pub v_seismic_plf: f64,
    /// The worst ratio nailing can change: unit shear, aspect ratio, the
    /// nails into the drag.
    pub ratio: f64,
    pub governs: String,
    pub passes: bool,
}

impl WoodDiaphragmInput {
    pub fn with_schedule(&self, s: &Schedule) -> Self {
        Self {
            blocked: s.blocked,
            nail: s.nail,
            boundary_spacing: s.boundary_spacing,
            framing_face: s.framing_face,
            zone_mode: s.zone_mode,
            ..self.clone()
        }
    }
}

/// The steps nailing changes.
fn nailing(n: &str) -> Option<&'static str> {
    match n {
        "3.5" => Some("Zone A"),
        "4.6" => Some("Drag nails"),
        _ if n.starts_with("3.") => Some("Sheathing"),
        _ if n.starts_with("2.") => Some("Aspect"),
        _ => None,
    }
}

/// Every schedule of the sheet's panel, in the order they are cheaper to
/// build: unblocked, then blocked with fewer nails, then 3x framing.
pub fn size_options(i: &WoodDiaphragmInput) -> Vec<ScheduleOption> {
    use FramingFace::{ThreeInch, TwoInch};
    use NailSpacing::{S2, S2_5, S4, S6};
    let builds = [
        (false, S6, TwoInch),
        (true, S6, TwoInch),
        (true, S4, TwoInch),
        (true, S4, ThreeInch),
        (true, S2_5, ThreeInch),
        (true, S2, ThreeInch),
    ];
    let mut out = Vec::new();
    for (blocked, boundary_spacing, framing_face) in builds {
        for nail in [CommonNail::N6d, CommonNail::N8d, CommonNail::N10d] {
            let schedule = Schedule { blocked, nail, boundary_spacing, framing_face, zone_mode: NailingZoneMode::Uniform };
            let one = WoodDiaphragmInput { high_load: false, ..i.with_schedule(&schedule) };
            if lookup(table_key(&one)).is_err() {
                continue;
            }
            let Ok(r) = evaluate(&one) else { continue };
            let worst = r
                .steps
                .iter()
                .filter_map(|s| Some((nailing(&s.n)?, s.check.as_ref()?)))
                .map(|(what, c)| (c.ratio.unwrap_or(0.0), c.ok, what))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((ratio, ok, what)) = worst else { continue };
            out.push(ScheduleOption {
                schedule,
                label: one.nailing(),
                v_wind_plf: r.v_allow_wind_plf,
                v_seismic_plf: r.v_allow_seismic_plf,
                ratio,
                governs: what.into(),
                passes: ok,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_that_passes_is_the_least_work() {
        let light = size_options(&WoodDiaphragmInput::bailey_example(crate::diaphragm::BAILEY_W, crate::diaphragm::BAILEY_E));
        assert!(light[0].passes && !light[0].schedule.blocked, "{light:?}");
        // Four times the wind: unblocked no longer works, and what the list
        // offers first is what the whole check says.
        let mut heavy = WoodDiaphragmInput::bailey_example(crate::diaphragm::BAILEY_W, crate::diaphragm::BAILEY_E);
        heavy.wind.iter_mut().for_each(|w| {
            w.p_psf *= 4.0;
            w.add_plf *= 4.0;
        });
        let all = size_options(&heavy);
        assert!(!all[0].passes);
        let first = all.iter().find(|o| o.passes).unwrap();
        assert!(first.schedule.blocked);
        let r = evaluate(&heavy.with_schedule(&first.schedule)).unwrap();
        assert!(r.v_wind_plf <= r.v_allow_wind_plf);
        assert_eq!(r.schedule, first.label);
    }
}
