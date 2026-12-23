//! The default web reinforcement of a special wall and the cover it needs.
//!
//! Both are what the code asks for and nothing more: the minimum ratios of
//! 18.10.2.1 (or Table 11.6.1 when Vu is low), the 18 in spacing limit, and
//! the specified cover of Table 20.5.1.3.1. The caller decides whether a
//! wall uses them; a wall that needs more than the minimum for shear says so
//! in its own checks.

use crate::rebar::Bar;

use super::checks::rho_table_11_6;
use super::own::Factors;

/// Largest bar spacing of the web, in (18.10.2.1).
pub const MAX_WEB_SPACING_IN: f64 = 18.0;

/// A wall at most this thick gets one curtain by default, in. A wall that
/// 18.10.2.2 or 11.7.2.3 puts in two layers is judged by its own checks.
pub const SINGLE_CURTAIN_MAX_IN: f64 = 6.0;

/// Bars tried for a web, smallest first.
const WEB_BARS: [Bar; 3] = [Bar::N4, Bar::N5, Bar::N6];
/// Spacings tried, widest first, in.
const SPACINGS: [f64; 8] = [18.0, 16.0, 14.0, 12.0, 10.0, 9.0, 8.0, 6.0];
/// A default that needs a spacing tighter than this is reported as tight.
const COMFORTABLE_IN: f64 = 12.0;

/// One direction of the web.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WebLayer {
    pub bar: Bar,
    pub spacing_in: f64,
    pub required_rho: f64,
    pub provided_rho: f64,
    /// The spacing is tighter than 12 in to reach the ratio.
    pub tight: bool,
}

/// The minimum web, vertical and horizontal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinimumWeb {
    pub curtains: u32,
    pub vertical: WebLayer,
    pub horizontal: WebLayer,
    /// Vu is low enough for Table 11.6.1 ratios.
    pub low_shear: bool,
}

/// Curtains by default: one for a wall at most 6 in thick, two otherwise.
pub fn default_curtains(tw_in: f64) -> u32 {
    if tw_in <= SINGLE_CURTAIN_MAX_IN + 1e-9 {
        1
    } else {
        2
    }
}

/// Required ratios (ρℓ, ρt) for `vertical` and `horizontal` bars.
fn required(low_shear: bool, vertical: Bar, horizontal: Bar, fy: f64, f: &Factors) -> (f64, f64) {
    let (l, t) = if low_shear {
        (
            rho_table_11_6(vertical, fy).0,
            rho_table_11_6(horizontal, fy).1,
        )
    } else {
        (0.0025, 0.0025)
    };
    (f.rho_l.unwrap_or(l), f.rho_t.unwrap_or(t))
}

fn rho(curtains: u32, bar: Bar, spacing: f64, tw: f64) -> f64 {
    curtains as f64 * bar.area() / (tw * spacing)
}

/// The smallest bar that reaches `need` at a comfortable spacing; else the
/// widest spacing any of the bars reaches it at; else #6 at 6 in, which then
/// fails its own check. `need_for` gives the ratio a bar must reach.
fn pick(curtains: u32, tw: f64, s_max: f64, need_for: impl Fn(Bar) -> f64) -> WebLayer {
    let mut best: Option<WebLayer> = None;
    for bar in WEB_BARS {
        let need = need_for(bar);
        let Some(spacing) = SPACINGS
            .iter()
            .copied()
            .find(|s| *s <= s_max + 1e-9 && rho(curtains, bar, *s, tw) >= need - 1e-9)
        else {
            continue;
        };
        let layer = WebLayer {
            bar,
            spacing_in: spacing,
            required_rho: need,
            provided_rho: rho(curtains, bar, spacing, tw),
            tight: spacing < COMFORTABLE_IN - 1e-9,
        };
        if !layer.tight {
            return layer;
        }
        if best.is_none_or(|b| layer.spacing_in > b.spacing_in) {
            best = Some(layer);
        }
    }
    best.unwrap_or_else(|| {
        let bar = Bar::N6;
        let spacing = *SPACINGS.last().unwrap_or(&6.0);
        WebLayer {
            bar,
            spacing_in: spacing,
            required_rho: need_for(bar),
            provided_rho: rho(curtains, bar, spacing, tw),
            tight: true,
        }
    })
}

/// The web a wall of thickness `tw` needs at least: ρt first, then ρℓ, which
/// is not taken below the provided ρt when hw/ℓw ≤ 2 (18.10.4.3). `low_shear`
/// is `Vu ≤ Acv λ √f′c` (18.10.2.1), which lets Table 11.6.1 replace 0.0025.
pub fn minimum_web(tw: f64, curtains: u32, fy: f64, low_shear: bool, squat: bool, f: &Factors) -> MinimumWeb {
    let tw = tw.max(1e-6);
    let horizontal = pick(curtains, tw, f.s_max, |b| required(low_shear, Bar::N4, b, fy, f).1);
    let vertical = pick(curtains, tw, f.s_max, |b| {
        let (rho_l, _) = required(low_shear, b, horizontal.bar, fy, f);
        if squat {
            rho_l.max(horizontal.provided_rho)
        } else {
            rho_l
        }
    });
    MinimumWeb {
        curtains,
        vertical,
        horizontal,
        low_shear,
    }
}

/// Specified cover, in, from Table 20.5.1.3.1 for a wall, and the row it
/// comes from. `exposed` is weather or ground; otherwise the wall is not
/// exposed (an ICF core behind its foam). `bar` is the largest of the
/// outermost bars.
pub fn minimum_cover(exposed: bool, bar: Bar) -> (f64, &'static str) {
    let n = bar.number();
    if exposed {
        if n <= 5 {
            (1.5, "exposed to weather or ground, #5 and smaller")
        } else {
            (2.0, "exposed to weather or ground, #6 and larger")
        }
    } else if n <= 11 {
        (0.75, "not exposed, walls, #11 and smaller")
    } else {
        (1.5, "not exposed, walls, #14 and #18")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_inch_wall_gets_one_curtain_and_a_thick_wall_two() {
        assert_eq!(default_curtains(6.0), 1);
        assert_eq!(default_curtains(5.5), 1);
        assert_eq!(default_curtains(6.5), 2);
        assert_eq!(default_curtains(12.0), 2);
    }

    #[test]
    fn a_six_inch_core_at_0025_is_number_4_at_12() {
        let w = minimum_web(6.0, 1, 60_000.0, false, false, &Factors::default());
        assert_eq!(w.vertical.bar, Bar::N4);
        // 0.20 / (6 × 12) = 0.00278 ≥ 0.0025, and 14 in gives 0.00238.
        assert_eq!(w.vertical.spacing_in, 12.0);
        assert_eq!(w.horizontal.spacing_in, 12.0);
        assert!(!w.horizontal.tight);
    }

    #[test]
    fn low_shear_uses_table_11_6_1_and_opens_the_spacing() {
        let w = minimum_web(6.0, 1, 60_000.0, true, false, &Factors::default());
        // ρt 0.0020: 0.20 / (6 s) ≥ 0.0020 gives s ≤ 16.7, so 16 in.
        assert_eq!(w.horizontal.spacing_in, 16.0);
        // ρℓ 0.0012: s ≤ 27.8, capped at 18 in.
        assert_eq!(w.vertical.spacing_in, 18.0);
    }

    #[test]
    fn a_squat_wall_keeps_rho_l_at_least_rho_t() {
        let w = minimum_web(6.0, 1, 60_000.0, true, true, &Factors::default());
        assert!(w.vertical.provided_rho >= w.horizontal.provided_rho - 1e-12);
        assert_eq!(w.vertical.spacing_in, 16.0);
    }

    #[test]
    fn a_thick_single_curtain_steps_up_the_bar_before_tightening() {
        let w = minimum_web(14.0, 1, 60_000.0, false, false, &Factors::default());
        // #4 and #5 would need 5 or 8 in; #6 at 12 in reaches 0.0026.
        assert_eq!(w.horizontal.bar, Bar::N6);
        assert_eq!(w.horizontal.spacing_in, 12.0);
        assert!(!w.horizontal.tight);
    }

    #[test]
    fn cover_follows_table_20_5_1_3_1() {
        assert_eq!(minimum_cover(true, Bar::N5).0, 1.5);
        assert_eq!(minimum_cover(true, Bar::N6).0, 2.0);
        assert_eq!(minimum_cover(false, Bar::N9).0, 0.75);
    }
}
