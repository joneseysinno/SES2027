//! What the sheet chooses when it is asked to: the web reinforcement, the
//! cover and the end zones. Each choice is the code minimum for this wall,
//! computed from the loads, and the sheet says why (ADR 0045).

use serde::{Deserialize, Serialize};
use ses_concrete::rebar::Bar;
use ses_concrete::wall::{
    EdgeNeed, MinimumWeb, WallAnswer, default_curtains, minimum_cover, minimum_web,
};

use super::forces::Facts;
use super::own::short;
use super::{
    CoverCondition, Curtains, ExtentMode, SpecialWallInput, Step, WebMode, aci, chk, step,
};

/// What the sheet decided, for the readout, the drawings and the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignView {
    pub web_minimum: bool,
    pub curtains: u32,
    pub vertical_bar: Bar,
    pub vertical_spacing_in: f64,
    pub horizontal_bar: Bar,
    pub horizontal_spacing_in: f64,
    pub rho_l: f64,
    pub rho_t: f64,
    /// The code minimum ρℓ and ρt for this wall (what Minimum would give).
    pub rho_l_min: f64,
    pub rho_t_min: f64,
    pub low_shear: bool,
    pub squat: bool,
    /// The minimum needed a spacing under 12 in or a bar above #5.
    pub web_tight: bool,
    /// Zero, or above 1 when 11.7.2.3 asks for two layers and one is entered.
    pub curtain_ratio: f64,
    pub web_text: String,
    pub cover_in: f64,
    pub cover_min_in: f64,
    pub cover_entered: bool,
    pub cover_exposed: bool,
    pub cover_row: String,
    pub cover_ratio: f64,
    pub cover_text: String,
    pub extent_auto: bool,
    /// cover + s/2, the default end zone.
    pub default_extent_in: f64,
    pub left_extent_in: f64,
    pub right_extent_in: f64,
    pub extent_text: String,
}

/// The input with every choice made, and the design it came from.
pub struct Effective {
    pub input: SpecialWallInput,
    pub minimum: MinimumWeb,
}

fn bar_at(bar: Bar, spacing: f64) -> String {
    format!("{} @ {} in.", bar.label(), trim(spacing))
}

fn trim(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

fn rho(curtains: u32, bar: Bar, spacing: f64, tw: f64) -> f64 {
    if spacing <= 0.0 || tw <= 0.0 {
        0.0
    } else {
        curtains as f64 * bar.area() / (tw * spacing)
    }
}

/// The wall with the web, cover and end zones the mode asks for. Boundary
/// lengths start at cover + s/2; `grown` raises them where 18.10.6 asks.
pub fn effective(input: &SpecialWallInput, facts: &Facts) -> Effective {
    let mut eff = input.clone();
    let tw = input.tw_in;
    let squat = input.hw_ft / input.lw_ft.max(1e-9) <= 2.0 + 1e-9;
    let curtains = if facts.two_required || default_curtains(tw) >= 2 {
        2
    } else {
        1
    };
    let minimum = minimum_web(tw, curtains, input.fy_psi, facts.low_shear, squat, &input.factors());
    if input.web_mode == WebMode::Minimum {
        eff.curtains = if curtains >= 2 {
            Curtains::Two
        } else {
            Curtains::One
        };
        eff.vertical_bar = minimum.vertical.bar;
        eff.vertical_spacing_in = minimum.vertical.spacing_in;
        eff.horizontal_bar = minimum.horizontal.bar;
        eff.horizontal_spacing_in = minimum.horizontal.spacing_in;
    }
    let exposed = input.cover_condition == CoverCondition::Exposed;
    let outer = if eff.horizontal_bar.number() >= eff.tie_bar.number() {
        eff.horizontal_bar
    } else {
        eff.tie_bar
    };
    let (min_cover, _) = minimum_cover(exposed, outer);
    let cover = input.cover_in.unwrap_or(min_cover);
    eff.cover_in = Some(cover);
    if input.extent_mode == ExtentMode::Auto {
        let zone = round_up(cover + eff.vertical_spacing_in / 2.0);
        eff.left.length_in = zone;
        eff.right.length_in = zone;
    }
    Effective {
        input: eff,
        minimum,
    }
}

fn round_up(v: f64) -> f64 {
    (v * 2.0).ceil() / 2.0
}

/// The end zones lengthened to what 18.10.6 asks of an end that needs
/// special elements or ordinary ties, in 0.5 in steps. `None` when no end
/// grows (or the lengths are typed).
pub fn grown(eff: &SpecialWallInput, answer: &WallAnswer) -> Option<SpecialWallInput> {
    if eff.extent_mode != ExtentMode::Auto {
        return None;
    }
    let mut want = [eff.left.length_in, eff.right.length_in];
    for c in &answer.combos {
        let b = &c.boundary;
        for (k, w) in want.iter_mut().enumerate() {
            let asked = match b.need {
                EdgeNeed::Special => true,
                EdgeNeed::Ordinary => b.ends[k].confinement,
                EdgeNeed::None => false,
            };
            if asked && b.ends[k].length_req.is_finite() {
                *w = w.max(round_up(b.ends[k].length_req));
            }
        }
    }
    let lw = eff.lw_ft * 12.0;
    want[0] = want[0].min(lw);
    want[1] = want[1].min((lw - want[0]).max(0.0));
    if want[0] > eff.left.length_in + 1e-6 || want[1] > eff.right.length_in + 1e-6 {
        let mut next = eff.clone();
        next.left.length_in = want[0].max(eff.left.length_in);
        next.right.length_in = want[1].max(eff.right.length_in);
        Some(next)
    } else {
        None
    }
}

/// The readout, from the final effective input and the final answer.
pub fn view(
    input: &SpecialWallInput,
    eff: &Effective,
    facts: &Facts,
    answer: &WallAnswer,
) -> DesignView {
    let e = &eff.input;
    let tw = e.tw_in;
    let curtains = e.curtains.count();
    let min = &eff.minimum;
    let rho_l = rho(curtains, e.vertical_bar, e.vertical_spacing_in, tw);
    let rho_t = rho(curtains, e.horizontal_bar, e.horizontal_spacing_in, tw);
    let exposed = input.cover_condition == CoverCondition::Exposed;
    let outer = if e.horizontal_bar.number() >= e.tie_bar.number() {
        e.horizontal_bar
    } else {
        e.tie_bar
    };
    let (cover_min, cover_row) = minimum_cover(exposed, outer);
    let cover = e.cover_in.unwrap_or(cover_min);
    let cover_ratio = if cover > 1e-9 {
        (cover_min / cover).max(0.0)
    } else {
        f64::MAX
    };
    let curtain_ratio = if tw > input.factors().t_two + 1e-9 && curtains < 2 {
        2.0
    } else {
        0.0
    };
    let web_text = if input.web_mode == WebMode::Minimum {
        format!(
            "{} curtain{}: vertical {}, horizontal {} (ρℓ = {:.4}, ρt = {:.4}; code minimum {:.4} and {:.4})",
            curtains,
            if curtains == 1 { "" } else { "s" },
            bar_at(e.vertical_bar, e.vertical_spacing_in),
            bar_at(e.horizontal_bar, e.horizontal_spacing_in),
            rho_l,
            rho_t,
            min.vertical.required_rho,
            min.horizontal.required_rho
        )
    } else {
        format!(
            "{} curtain{} entered: vertical {}, horizontal {} (ρℓ = {:.4}, ρt = {:.4})",
            curtains,
            if curtains == 1 { "" } else { "s" },
            bar_at(e.vertical_bar, e.vertical_spacing_in),
            bar_at(e.horizontal_bar, e.horizontal_spacing_in),
            rho_l,
            rho_t
        )
    };
    let cover_text = format!(
        "{} in. {} ({}; Table 20.5.1.3.1 asks {} in.)",
        trim(cover),
        if input.cover_in.is_some() {
            "entered"
        } else {
            "the specified minimum"
        },
        if exposed {
            "exposed to weather or ground"
        } else {
            "ICF core, not exposed"
        },
        trim(cover_min)
    );
    let default_extent = cover + e.vertical_spacing_in / 2.0;
    let (l, r) = (e.left.length_in, e.right.length_in);
    let extent_text = if input.extent_mode == ExtentMode::Auto {
        let governs = |k: usize, len: f64| -> String {
            if len > round_up(default_extent) + 1e-6 {
                let case = answer
                    .combos
                    .iter()
                    .filter(|c| {
                        matches!(c.boundary.need, EdgeNeed::Special)
                            || (matches!(c.boundary.need, EdgeNeed::Ordinary)
                                && c.boundary.ends[k].confinement)
                    })
                    .max_by(|a, b| {
                        a.boundary.ends[k]
                            .length_req
                            .total_cmp(&b.boundary.ends[k].length_req)
                    })
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                format!("{} in. (18.10.6.4(a), {case})", trim(len))
            } else {
                format!("{} in. (cover + s/2)", trim(len))
            }
        };
        format!("left {}; right {}", governs(0, l), governs(1, r))
    } else {
        format!("left {} in., right {} in. entered", trim(l), trim(r))
    };
    DesignView {
        web_minimum: input.web_mode == WebMode::Minimum,
        curtains,
        vertical_bar: e.vertical_bar,
        vertical_spacing_in: e.vertical_spacing_in,
        horizontal_bar: e.horizontal_bar,
        horizontal_spacing_in: e.horizontal_spacing_in,
        rho_l,
        rho_t,
        rho_l_min: min.vertical.required_rho,
        rho_t_min: min.horizontal.required_rho,
        low_shear: facts.low_shear,
        squat: answer.hw_over_lw <= 2.0 + 1e-9,
        web_tight: min.vertical.tight || min.horizontal.tight,
        curtain_ratio,
        web_text,
        cover_in: cover,
        cover_min_in: cover_min,
        cover_entered: input.cover_in.is_some(),
        cover_exposed: exposed,
        cover_row: cover_row.into(),
        cover_ratio,
        cover_text,
        extent_auto: input.extent_mode == ExtentMode::Auto,
        default_extent_in: default_extent,
        left_extent_in: l,
        right_extent_in: r,
        extent_text,
    }
}

impl SpecialWallInput {
    /// This input with the choices of a result applied: what was designed.
    pub fn with_design(&self, d: &DesignView) -> SpecialWallInput {
        let mut i = self.clone();
        i.cover_in = Some(d.cover_in);
        i.curtains = if d.curtains >= 2 {
            Curtains::Two
        } else {
            Curtains::One
        };
        i.vertical_bar = d.vertical_bar;
        i.vertical_spacing_in = d.vertical_spacing_in;
        i.horizontal_bar = d.horizontal_bar;
        i.horizontal_spacing_in = d.horizontal_spacing_in;
        i.left.length_in = d.left_extent_in;
        i.right.length_in = d.right_extent_in;
        i
    }
}

/// Steps 3, 4 and 5: cover, web reinforcement, end zones. What was chosen,
/// by which provision, and why that fits an ICF wall of low force with
/// openings.
pub fn steps(input: &SpecialWallInput, d: &DesignView, facts: &Facts, answer: &WallAnswer) -> Vec<Step> {
    vec![
        cover_step(input, d),
        web_step(input, d, facts, answer),
        extent_step(input, d, facts, answer),
    ]
}

fn cover_step(input: &SpecialWallInput, d: &DesignView) -> Step {
    step(
        "3",
        "Cover",
        vec![
            aci("Table 20.5.1.3.1", "Specified cover, cast-in-place nonprestressed"),
            aci("20.5.1.3.1", "Specified cover for nonprestressed cast-in-place members"),
        ],
        "cover ≥ Table 20.5.1.3.1 for the exposure and the largest outermost bar",
        &format!(
            "{}. Outermost bars are the horizontal web bars and the boundary ties; the larger is {}. Table row: {}. Minimum {} in.",
            if d.cover_exposed {
                "Exposed to weather or ground"
            } else {
                "ICF core, not exposed"
            },
            d.cover_row_bar(input),
            d.cover_row,
            trim(d.cover_min_in)
        ),
        &format!("cover = {}", d.cover_text),
        Some(chk(
            d.cover_ratio <= 1.0 + 1e-9,
            "Cover at least the specified minimum",
            d.cover_ratio,
        )),
        if d.cover_exposed {
            "Why: cover protects the steel from corrosion and fire and gives the bars the concrete they develop bond in. A wall face that sees weather or ground takes the exposed row of Table 20.5.1.3.1: 1.5 in. for #5 and smaller, 2 in. for #6 and larger. Cover is measured to the outermost steel, which is the horizontal bar (or the boundary tie where it is larger), not to the vertical bar inside it."
        } else {
            "Why: an ICF core is cast inside foam forms that keep weather and ground off the concrete, so the row of Table 20.5.1.3.1 for a wall not exposed to either applies: 0.75 in. for #11 and smaller. ACI 318 does not name ICF. Where the project's form system, the manufacturer or the engineer of record asks for more (to hold bars off the foam on the form ties, say), enter it: the entered cover is used and only checked against this minimum. Choose Exposed for a face that sees weather or ground (the earth side of a basement wall, a parapet)."
        },
    )
}

impl DesignView {
    fn cover_row_bar(&self, input: &SpecialWallInput) -> String {
        let e = input.with_design(self);
        let outer = if e.horizontal_bar.number() >= e.tie_bar.number() {
            e.horizontal_bar
        } else {
            e.tie_bar
        };
        outer.label()
    }
}

fn web_step(input: &SpecialWallInput, d: &DesignView, facts: &Facts, answer: &WallAnswer) -> Step {
    let f = input.factors();
    let typed = f.rho_l.is_some() || f.rho_t.is_some();
    let tw = input.tw_in;
    let acv = answer.acv;
    let sq = input.lambda * input.fc_psi.max(0.0).sqrt();
    let curtain_why = if d.curtains >= 2 {
        if !facts.two_reason.is_empty() {
            format!("two curtains: {}", facts.two_reason)
        } else {
            format!(
                "two curtains: tw = {} in. is over {} in., so the sheet does not default to one (neither 18.10.2.2 nor 11.7.2.3 asks for two)",
                trim(tw),
                trim(ses_concrete::wall::SINGLE_CURTAIN_MAX_IN)
            )
        }
    } else {
        format!(
            "one curtain: tw = {} in. is at most {} in. and neither 18.10.2.2 (hw/ℓw ≥ 2, or Vu or a wall segment's V over {} Acv λ√f′c) nor 11.7.2.3 (tw over {} in.) asks for two",
            trim(tw),
            trim(ses_concrete::wall::SINGLE_CURTAIN_MAX_IN),
            short(f.v_two),
            short(f.t_two)
        )
    };
    let basis = if typed {
        format!("minimum ratios with the engineer's values: ρℓ ≥ {:.4}, ρt ≥ {:.4}", d.rho_l_min, d.rho_t_min)
    } else if facts.low_shear {
        format!(
            "Vu = {:.1} kip ≤ Acv λ√f′c = {:.1} kip at the wall and every pier, so Table 11.6.1 replaces 0.0025: ρℓ ≥ {:.4}, ρt ≥ {:.4} (18.10.2.1)",
            facts.vu_wall_lb / 1000.0,
            acv * sq / 1000.0,
            d.rho_l_min,
            d.rho_t_min
        )
    } else {
        format!(
            "shear is above Acv λ√f′c somewhere (wall Vu = {:.1} kip against {:.1} kip, or a pier), so ρℓ and ρt are not below 0.0025 (18.10.2.1)",
            facts.vu_wall_lb / 1000.0,
            acv * sq / 1000.0
        )
    };
    let squat = if d.squat {
        format!(
            " hw/ℓw = {:.2} ≤ 2, so ρℓ is not taken below ρt (18.10.4.3).",
            answer.hw_over_lw
        )
    } else {
        String::new()
    };
    let tight = if d.web_tight && d.web_minimum {
        " The minimum needed a spacing under 12 in. or a bar over #5 to reach the ratio on this thickness: consider a thicker core or a different bar."
    } else {
        ""
    };
    let (title, formula) = if d.web_minimum {
        (
            "Web reinforcement: code minimum",
            if typed {
                format!("ρ = (curtains × Ab)/(tw × s) ≥ ρ,min; s ≤ min(3h, {} in.)", short(f.s_max))
            } else {
                format!("ρ = (curtains × Ab)/(tw × s) ≥ 0.0025, or Table 11.6.1 when Vu ≤ Acv λ√f′c; s ≤ min(3h, {} in.)", short(f.s_max))
            },
        )
    } else {
        (
            "Web reinforcement entered",
            "ρ = (curtains × Ab)/(tw × s); checked against 18.10.2 in each load case".into(),
        )
    };
    step(
        "4",
        title,
        vec![
            aci("18.10.2.1", "Distributed web reinforcement"),
            aci("18.10.2.2", "Two curtains"),
            aci("Table 11.6.1", "Lower minimum when Vu is small"),
            aci("11.7.2.1", "Maximum spacing of longitudinal bars"),
            aci("11.7.2.3", "Two layers for walls thicker than 10 in."),
            aci("18.10.4.3", "ρℓ at least ρt when hw/ℓw ≤ 2"),
        ],
        &formula,
        &format!("{curtain_why}. {basis}.{squat}"),
        &d.web_text,
        Some(chk(
            d.curtain_ratio <= 1.0,
            &format!("Two layers over {} in. (11.7.2.3)", short(f.t_two)),
            d.curtain_ratio,
        )),
        &format!(
            "{}Why: a wall must carry distributed steel both ways so a diagonal crack is held shut (18.10.2.1). ICF walls are usually 6 in. cores with light seismic or wind force and many windows and doors. For those, the code lets a wall with low shear use the Table 11.6.1 ratios, and does not ask for two curtains until the wall is slender, highly stressed or over 10 in. thick. One centered curtain is then the compliant and buildable layout in a 6 in. core. The curtain count follows the whole wall where a horizontal cut is solid, and each pier that is a wall segment (h/ℓ ≥ 2 but ℓ/tw over 6); a wall pier (18.10.8) is column-like and is not counted. Entered bars are checked the same way, so choosing 'Entered' never lowers a requirement.{tight}",
            if d.web_minimum {
                ""
            } else {
                "The bars are typed, not chosen. "
            }
        ),
    )
}

fn extent_step(input: &SpecialWallInput, d: &DesignView, facts: &Facts, answer: &WallAnswer) -> Step {
    let _ = facts;
    let lw = input.lw_ft * 12.0;
    let worst_c = answer
        .combos
        .iter()
        .map(|c| c.boundary.c_max)
        .fold(0.0_f64, f64::max);
    let lbe = input.own.be_in.unwrap_or((worst_c - 0.1 * lw).max(worst_c / 2.0));
    let long = if input.own.be_in.is_some() { "the length set by the engineer" } else { "max(c − 0.1ℓw, c/2)" };
    let needs: Vec<&str> = answer
        .combos
        .iter()
        .map(|c| match c.boundary.need {
            EdgeNeed::Special => "special boundary elements",
            EdgeNeed::Ordinary => "ordinary edge ties",
            EdgeNeed::None => "no boundary elements",
        })
        .collect();
    let any_special = answer
        .combos
        .iter()
        .any(|c| matches!(c.boundary.need, EdgeNeed::Special));
    step(
        "5",
        if d.extent_auto {
            "Boundary zone extent: cover + s/2, or the code length"
        } else {
            "Boundary zone extent entered"
        },
        vec![
            aci("18.10.6.1", "Two ways to decide: 18.10.6.2 or 18.10.6.3"),
            aci("18.10.6.4", "Length of a special boundary element"),
            aci("18.10.6.5", "Edges where special elements are not required"),
            aci("18.10.6.3", "Stress check, applied to a pier edge"),
            aci("18.10.8", "Wall piers"),
        ],
        &format!("default zone = cover + s/2; where 18.10.6 asks for an element or ties, ℓbe ≥ {long}"),
        &format!(
            "cover = {} in., s (vertical) = {} in., so cover + s/2 = {} in. Deepest neutral axis c = {:.2} in., so {long} = {:.2} in. Result of the edge decision, by case: {}",
            trim(d.cover_in),
            trim(d.vertical_spacing_in),
            trim(d.default_extent_in),
            worst_c,
            lbe,
            if needs.is_empty() {
                "none".to_string()
            } else {
                needs.join(", ")
            }
        ),
        &format!("end zones: {}", d.extent_text),
        None,
        &format!(
            "Why: the end zone is the width over which the end bars sit. With bars at the cover line and the next vertical bar s away, the end bar owns half the spacing, so the zone is cover + s/2 unless the code asks for more. The code asks for more only where an end needs a special element or ties (18.10.6.4(a), 18.10.6.5(a)): the length is then max(c − 0.1ℓw, c/2), measured from the compression face. A lightly stressed ICF wall has a shallow neutral axis, so that length is small and the default governs; a wall that triggers 18.10.6.2 or 18.10.6.3 grows to the code length automatically{}. Walls with many openings are piers between openings: each pier edge is held to {} f′c at 18.10.6.3 on the pier steps, and a wall pier (18.10.8) is column-like and not detailed here. A typed zone is used as entered and checked against the same length.",
            if any_special {
                " (a special element applies here, so ℓbe, width and confinement are checked in the edge step)"
            } else {
                ""
            },
            short(input.factors().sigma)
        ),
    )
}
