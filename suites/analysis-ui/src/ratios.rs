//! Governing demand/capacity ratios shown in the analysis page header.

use suite_analysis::crane_pad::CranePadResult;
use suite_analysis::retaining_wall::{Group, Results};
use suite_analysis::wood_diaphragm::WoodDiaphragmResult;
use suite_analysis::wood_shearwall::WoodShearwallResult;

/// One chip in the analysis header: label and demand/capacity as a fraction.
#[derive(Debug, Clone, PartialEq)]
pub struct RatioChip {
    pub label: &'static str,
    /// Demand / capacity. Display as percent.
    pub ratio: f64,
    pub ok: bool,
}

impl RatioChip {
    pub fn percent(&self) -> String {
        if self.ratio.is_finite() {
            format!("{:.0}%", self.ratio * 100.0)
        } else {
            "—".into()
        }
    }

    pub fn bad(&self) -> bool {
        !self.ok || self.ratio > 1.0
    }
}

fn keep_worst(slots: &mut [Option<RatioChip>], idx: usize, label: &'static str, ratio: f64, ok: bool) {
    let chip = RatioChip { label, ratio, ok };
    match &slots[idx] {
        None => slots[idx] = Some(chip),
        Some(prev) if ratio > prev.ratio || (!ok && prev.ok) => slots[idx] = Some(chip),
        _ => {}
    }
}

/// Worst moment, shear, bearing, overturning, and sliding from a retaining-wall sheet.
pub fn retaining_wall_ratios(sheet: &Results) -> Vec<RatioChip> {
    // 0 Moment, 1 Shear, 2 Bearing, 3 Overturning, 4 Sliding
    let mut slots: [Option<RatioChip>; 5] = [None, None, None, None, None];

    for step in sheet.steps.iter().filter(|s| s.check.is_some()) {
        let c = step.check.as_ref().unwrap();
        let Some(ratio) = c.ratio.filter(|x| x.is_finite()) else {
            continue;
        };
        let title = step.title.to_ascii_lowercase();
        let text = c.text.to_ascii_lowercase();
        let blob = format!("{title} {text}");

        match step.group {
            Group::WallFlexure => keep_worst(&mut slots, 0, "Moment", ratio, c.ok),
            Group::WallShear => keep_worst(&mut slots, 1, "Shear", ratio, c.ok),
            Group::Stability => {
                if blob.contains("overturn") {
                    keep_worst(&mut slots, 3, "Overturning", ratio, c.ok);
                } else if blob.contains("slid") {
                    keep_worst(&mut slots, 4, "Sliding", ratio, c.ok);
                } else if blob.contains("q_max")
                    || blob.contains("bearing")
                    || blob.contains("q_a")
                {
                    keep_worst(&mut slots, 2, "Bearing", ratio, c.ok);
                }
            }
            Group::Footing => {
                if blob.contains("v_u") || blob.contains("shear") || blob.contains("φv") {
                    keep_worst(&mut slots, 1, "Shear", ratio, c.ok);
                } else if blob.contains("m_u") || blob.contains("moment") || blob.contains("φm") {
                    keep_worst(&mut slots, 0, "Moment", ratio, c.ok);
                } else if blob.contains("q_max") || blob.contains("bearing") {
                    keep_worst(&mut slots, 2, "Bearing", ratio, c.ok);
                }
            }
            _ => {}
        }
    }

    slots.into_iter().flatten().collect()
}

pub fn wood_diaphragm_ratios(result: &WoodDiaphragmResult) -> Vec<RatioChip> {
    vec![RatioChip {
        label: "Diaphragm",
        ratio: result.demand_capacity_ratio,
        ok: result.passes,
    }]
}

pub fn wood_shearwall_ratios(result: &WoodShearwallResult) -> Vec<RatioChip> {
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
    let mut chips = vec![
        RatioChip {
            label: "Shear",
            ratio: shear,
            ok: shear <= 1.0,
        },
        RatioChip {
            label: "Tension",
            ratio: result.tension_ratio,
            ok: result.tension_ratio <= 1.0,
        },
        RatioChip {
            label: "Compression",
            ratio: result.compression_ratio,
            ok: result.compression_ratio <= 1.0,
        },
    ];
    if let Some(r) = result.anchorage_ratio {
        chips.push(RatioChip {
            label: "Anchorage",
            ratio: r,
            ok: r <= 1.0,
        });
    }
    if let Some(r) = result.drift_ratio {
        chips.push(RatioChip {
            label: "Drift",
            ratio: r,
            ok: r <= 1.0,
        });
    }
    chips
}

pub fn crane_pad_ratios(result: &CranePadResult) -> Vec<RatioChip> {
    vec![RatioChip {
        label: "Bearing",
        ratio: result.demand_capacity_ratio,
        ok: result.passes,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_criteria::DesignCriteria;
    use suite_analysis::retaining_wall::{Inputs, evaluate_retaining_wall};

    #[test]
    fn cantilever_example_reports_governing_ratios() {
        let r = evaluate_retaining_wall(&Inputs::cantilever_example(), &DesignCriteria::default());
        assert!(r.designed, "{}", r.message);
        let chips = retaining_wall_ratios(&r.sheet);
        let labels: Vec<_> = chips.iter().map(|c| c.label).collect();
        assert!(labels.contains(&"Moment"), "{labels:?}");
        assert!(labels.contains(&"Shear"), "{labels:?}");
        assert!(labels.contains(&"Bearing"), "{labels:?}");
        assert!(labels.contains(&"Overturning"), "{labels:?}");
        for c in &chips {
            assert!(c.ratio.is_finite() && c.ratio > 0.0, "{c:?}");
        }
    }
}
