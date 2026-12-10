//! Governing demand/capacity chips in the analysis page header.
//!
//! The numbers come from each method's own `governing` function (the same
//! [`ses_calc::Governing`] list the server stores on the calc node and QC
//! reads). This file only turns them into chips, so a new method needs no
//! code here.

use ses_calc::Governing;

/// One chip in the analysis header: label and demand/capacity as a fraction.
#[derive(Debug, Clone, PartialEq)]
pub struct RatioChip {
    pub label: String,
    /// Demand / capacity. Display as percent.
    pub ratio: f64,
    pub ok: bool,
}

impl RatioChip {
    pub fn percent(&self) -> String {
        // `Governing` clamps infinities to 1e99 so they survive JSON.
        if self.ratio.is_finite() && self.ratio < 1e98 {
            format!("{:.0}%", self.ratio * 100.0)
        } else {
            "—".into()
        }
    }

    pub fn bad(&self) -> bool {
        !self.ok || self.ratio > 1.0
    }
}

impl From<Governing> for RatioChip {
    fn from(g: Governing) -> Self {
        RatioChip {
            label: g.label,
            ratio: g.ratio,
            ok: g.ok,
        }
    }
}

pub fn chips(governing: Vec<Governing>) -> Vec<RatioChip> {
    governing.into_iter().map(RatioChip::from).collect()
}

pub fn retaining_wall_ratios(sheet: &calc_retaining_wall::Results) -> Vec<RatioChip> {
    chips(calc_retaining_wall::governing(sheet))
}

pub fn wood_diaphragm_ratios(result: &calc_wood_lateral::WoodDiaphragmResult) -> Vec<RatioChip> {
    chips(calc_wood_lateral::diaphragm::governing(result))
}

pub fn special_shearwall_ratios(
    result: &calc_concrete_lateral::SpecialWallResult,
) -> Vec<RatioChip> {
    chips(calc_concrete_lateral::governing(result))
}

pub fn wood_shearwall_ratios(result: &calc_wood_lateral::WoodShearwallResult) -> Vec<RatioChip> {
    chips(calc_wood_lateral::shearwall::governing(result))
}

pub fn crane_pad_ratios(result: &calc_crane_pad::CranePadResult) -> Vec<RatioChip> {
    chips(calc_crane_pad::governing(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use calc_retaining_wall::{Inputs, evaluate_retaining_wall};
    use ses_criteria::DesignCriteria;

    #[test]
    fn cantilever_example_reports_governing_ratios() {
        let r = evaluate_retaining_wall(
            &Inputs::cantilever_example().with_optimized_sizes(),
            &DesignCriteria::default(),
        );
        assert!(r.designed, "{}", r.message);
        let chips = retaining_wall_ratios(&r.sheet);
        let labels: Vec<_> = chips.iter().map(|c| c.label.as_str()).collect();
        assert!(labels.contains(&"Moment"), "{labels:?}");
        assert!(labels.contains(&"Shear"), "{labels:?}");
        assert!(labels.contains(&"Bearing"), "{labels:?}");
        assert!(labels.contains(&"Overturning"), "{labels:?}");
        for c in &chips {
            assert!(c.ratio.is_finite() && c.ratio > 0.0, "{c:?}");
        }
    }
}
