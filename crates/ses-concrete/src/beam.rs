//! Simply supported rectangular beam, and a lintel as that beam with opening loads.
//!
//! ACI 318-19. A deep member (clear span / h of 4 or less) is reported and
//! is not given φMn as its design strength. A coupling beam in a special
//! wall is a different check.

use serde::{Deserialize, Serialize};
use ses_calc::loads::TypedLoad;
use ses_calc::own::{own_note, own_step};

use ses_check::{Check, Step, aci, asce};
use ses_codes::combos::{Combo, Loads, Set, governing};

use crate::ES;
use crate::flexure::{FlexureOwn, RectSection, as_min, phi_mn_with};
use crate::rebar::Bar;
use crate::shear::{OneWayShear, ShearOwn, one_way_shear_with};

pub mod own;
use own::OwnValues;

/// What the sheet checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcreteBeamInput {
    /// Center-to-center span, ft. For a lintel this is the clear opening plus one bearing length.
    pub span_ft: f64,
    /// Opening lintel. Self-weight, wall load, and arching apply.
    #[serde(default)]
    pub lintel: bool,
    /// Bearing at each end, in. Used when `lintel` is on. Clear span is `span` minus this length.
    #[serde(default)]
    pub bearing_in: f64,
    pub b_in: f64,
    pub h_in: f64,
    pub cover_in: f64,
    pub bar: Bar,
    pub bar_count: f64,
    pub stirrup: Bar,
    /// Legs in one stirrup.
    pub stirrup_legs: f64,
    /// Center-to-center spacing, in. Zero means no stirrups.
    pub stirrup_spacing_in: f64,
    pub fc: f64,
    pub fy: f64,
    /// Superimposed dead, plf. A lintel's own weight is added separately.
    pub dead_plf: f64,
    pub live_plf: f64,
    /// Named uniform loads. `None` keeps `dead_plf` and `live_plf`.
    /// `Some` replaces them, including an empty list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uniform_loads: Option<Vec<TypedLoad>>,
    /// Masonry above the member, in.
    #[serde(default)]
    pub wall_above_in: f64,
    /// Weight of that masonry, psf.
    #[serde(default)]
    pub wall_psf: f64,
    /// Lintel weight, plf. Zero means b·h/144 × 150.
    #[serde(default)]
    pub self_weight_plf: f64,
    #[serde(default)]
    pub running_bond: bool,
    #[serde(default)]
    pub bearing_held: bool,
    /// A control joint beside the opening. Arching is then off.
    #[serde(default)]
    pub control_joint: bool,
    #[serde(default)]
    pub jambs_take_thrust: bool,
    /// ASCE 7 edition of the load combinations (`asce-7-22`): the project's.
    #[serde(default = "default_asce7")]
    pub asce7: String,
    /// Add the beam's own weight (b h wc). A lintel's is always added.
    #[serde(default)]
    pub own_weight: bool,
    /// The engineer's own factors, properties and limits (ADR 0138).
    #[serde(default, skip_serializing_if = "own::is_blank")]
    pub own: OwnValues,
}

fn default_asce7() -> String {
    ses_codes::combos::DEFAULT_ASCE7.into()
}

impl ConcreteBeamInput {
    /// The loads typed on the sheet by case, plf: the load list, or the two
    /// numbers a sheet from before it holds. The checks and the picture both
    /// read this.
    pub fn uniform_by_case(&self) -> Loads {
        let Some(list) = &self.uniform_loads else {
            return Loads { d: self.dead_plf.max(0.0), l: self.live_plf.max(0.0), ..Default::default() };
        };
        let sum = |case: &str| list.iter().map(|t| t.in_unit(case, "plf", self.span_ft).max(0.0)).sum::<f64>();
        Loads { d: sum("dead"), l: sum("live"), lr: sum("roof_live"), s: sum("snow"), ..Default::default() }
    }
}

impl Default for ConcreteBeamInput {
    fn default() -> Self {
        Self {
            span_ft: 20.0,
            lintel: false,
            bearing_in: 4.0,
            b_in: 12.0,
            h_in: 24.0,
            cover_in: 1.5,
            bar: Bar::N8,
            bar_count: 3.0,
            stirrup: Bar::N3,
            stirrup_legs: 2.0,
            stirrup_spacing_in: 8.0,
            fc: 4_000.0,
            fy: 60_000.0,
            dead_plf: 1_000.0,
            live_plf: 600.0,
            uniform_loads: None,
            wall_above_in: 0.0,
            wall_psf: 0.0,
            self_weight_plf: 0.0,
            running_bond: true,
            bearing_held: true,
            control_joint: false,
            jambs_take_thrust: true,
            asce7: default_asce7(),
            own_weight: false,
            own: OwnValues::default(),
        }
    }
}

/// The check, in the units a sheet shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcreteBeamResult {
    pub span_in: f64,
    pub clear_in: f64,
    pub d_in: f64,
    pub as_in2: f64,
    pub a_in: f64,
    pub c_in: f64,
    pub et: f64,
    pub phi_flexure: f64,
    pub mn_kip_ft: f64,
    pub phi_mn_kip_ft: f64,
    pub mu_kip_ft: f64,
    pub as_min_in2: f64,
    pub vc_kip: f64,
    pub vs_kip: f64,
    pub phi_vn_kip: f64,
    pub vu_kip: f64,
    pub wu_plf: f64,
    pub ie_in4: f64,
    pub deflection_in: f64,
    pub deflection_limit_in: f64,
    pub arching: bool,
    pub deep: bool,
    pub flexure_ratio: f64,
    pub shear_ratio: f64,
    pub steel_ratio: f64,
    pub strain_ratio: f64,
    pub deflection_ratio: f64,
    pub deep_ratio: f64,
    pub strain_ok: bool,
    pub shear_ok: bool,
    pub notes: Vec<String>,
    /// The calculation, step by step, as printed and audited.
    #[serde(default)]
    pub steps: Vec<Step>,
    /// The factored loads the free body carries, plf: uniform (γ_D w_D +
    /// the governing row's transient loads) and the peak of the arching
    /// triangle (γ_D w_t, zero at the supports, peak at midspan).
    #[serde(default)]
    pub wu_uniform_plf: f64,
    #[serde(default)]
    pub wu_peak_plf: f64,
    /// Where shear is taken, from the support centre, in.
    #[serde(default)]
    pub x_shear_in: f64,
    /// The reaction at each end, unfactored, lb: dead, live, roof live,
    /// snow. `None` where the wall arches over the lintel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_lb: Option<[f64; 4]>,
}

/// Immediate deflection of a uniform simple span. Lengths in inches, load in plf.
///
/// Ec is Eq. 19.2.2.1a at 150 pcf. Ie is the Bischoff form in Table 24.2.3.5,
/// which replaced the older cubic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImmediateDeflection {
    pub ec: f64,
    pub fr: f64,
    pub ig: f64,
    pub mcr: f64,
    pub ma: f64,
    pub n: f64,
    pub rho: f64,
    pub c: f64,
    pub icr: f64,
    pub ie: f64,
    pub immediate_in: f64,
}

pub fn long_term_factor(xi: f64, rho_prime: f64) -> f64 {
    xi / (1.0 + 50.0 * rho_prime.max(0.0))
}

/// What the stiffness is worked from. `None`: the code's equation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StiffnessBasis {
    pub wc: f64,
    pub lambda: f64,
    pub ec: Option<f64>,
    pub fr: Option<f64>,
}

impl Default for StiffnessBasis {
    fn default() -> Self {
        Self { wc: own::WC, lambda: 1.0, ec: None, fr: None }
    }
}

impl StiffnessBasis {
    pub fn of(i: &ConcreteBeamInput) -> Self {
        Self { wc: i.own.wc_pcf.unwrap_or(own::WC), lambda: i.own.lambda.unwrap_or(1.0), ec: i.own.ec, fr: i.own.fr }
    }
}

pub fn immediate_deflection(
    b: f64,
    h: f64,
    d: f64,
    as_: f64,
    fc: f64,
    span_in: f64,
    w_plf: f64,
) -> ImmediateDeflection {
    immediate_deflection_with(b, h, d, as_, fc, span_in, w_plf, &StiffnessBasis::default())
}

/// [`immediate_deflection`] with the engineer's own wc, λ, Ec and fr.
#[allow(clippy::too_many_arguments)]
pub fn immediate_deflection_with(b: f64, h: f64, d: f64, as_: f64, fc: f64, span_in: f64, w_plf: f64, basis: &StiffnessBasis) -> ImmediateDeflection {
    let ec = basis.ec.unwrap_or_else(|| basis.wc.powf(1.5) * 33.0 * fc.max(0.0).sqrt());
    let fr = basis.fr.unwrap_or_else(|| 7.5 * basis.lambda * fc.max(0.0).sqrt());
    let ig = b * h.powi(3) / 12.0;
    let yt = h / 2.0;
    let mcr = if yt > 0.0 { fr * ig / yt } else { 0.0 };
    let ma = uniform_moment_lb_in(w_plf, span_in);
    let n = if ec > 0.0 { ES / ec } else { 0.0 };
    let rho = if b * d > 0.0 { as_ / (b * d) } else { 0.0 };
    let np = n * rho;
    let c = if np > 0.0 {
        np * d * ((1.0 + 2.0 / np).sqrt() - 1.0)
    } else {
        0.0
    };
    let icr = b * c.powi(3) / 3.0 + n * as_ * (d - c).powi(2);
    let ie = if ma <= (2.0 / 3.0) * mcr || icr <= 0.0 {
        ig
    } else {
        let k = (2.0 / 3.0 * mcr / ma).powi(2) * (1.0 - icr / ig);
        (icr / (1.0 - k)).min(ig)
    };
    let w_per_in = w_plf / 12.0;
    let immediate_in = if ec > 0.0 && ie > 0.0 {
        5.0 * w_per_in * span_in.powi(4) / (384.0 * ec * ie)
    } else {
        0.0
    };
    ImmediateDeflection {
        ec,
        fr,
        ig,
        mcr,
        ma,
        n,
        rho,
        c,
        icr,
        ie,
        immediate_in,
    }
}

fn uniform_moment_lb_in(w_plf: f64, span_in: f64) -> f64 {
    w_plf * span_in * span_in / 96.0
}

fn uniform_shear_lb(w_plf: f64, span_in: f64, x_in: f64) -> f64 {
    let r = w_plf * span_in / 24.0;
    let x = x_in.clamp(0.0, span_in / 2.0);
    (r - w_plf * x / 12.0).max(0.0)
}

fn triangle_moment_lb_in(w_peak_plf: f64, span_in: f64) -> f64 {
    w_peak_plf * span_in * span_in / 144.0
}

fn triangle_shear_lb(w_peak_plf: f64, span_in: f64, x_in: f64) -> f64 {
    if span_in <= 0.0 {
        return 0.0;
    }
    let r = w_peak_plf * span_in / 48.0;
    let x = x_in.clamp(0.0, span_in / 2.0);
    (r - w_peak_plf * x * x / (12.0 * span_in)).max(0.0)
}

fn effective_depth(h: f64, cover: f64, stirrup: Option<Bar>, bar: Bar) -> f64 {
    let stir = stirrup.map(|b| b.dia()).unwrap_or(0.0);
    h - cover - stir - bar.dia() / 2.0
}

/// The effective depth the check uses.
fn depth_of(i: &ConcreteBeamInput) -> f64 {
    let stirrups = i.stirrup_spacing_in > 0.0 && i.stirrup_legs > 0.0;
    i.own.d_in.unwrap_or_else(|| effective_depth(i.h_in, i.cover_in, stirrups.then_some(i.stirrup), i.bar))
}

fn steel_of(i: &ConcreteBeamInput) -> f64 {
    i.bar_count * i.bar.area()
}

/// Av of one stirrup; zero without stirrups.
fn stirrup_area(i: &ConcreteBeamInput) -> f64 {
    if i.stirrup_spacing_in > 0.0 && i.stirrup_legs > 0.0 { i.stirrup_legs * i.stirrup.area() } else { 0.0 }
}

fn flexure_of(i: &ConcreteBeamInput, d: f64, as_: f64) -> crate::flexure::WhitneyResult {
    phi_mn_with(
        RectSection { b: i.b_in, d, as_, fc: i.fc, fy: i.fy, pu: 0.0 },
        FlexureOwn { phi: i.own.phi_m, beta1: i.own.beta1, et_min: i.own.et_min },
    )
}

fn shear_of(i: &ConcreteBeamInput, d: f64, as_: f64, vu: f64) -> crate::shear::OneWayShearResult {
    let av = stirrup_area(i);
    one_way_shear_with(
        OneWayShear {
            bw: i.b_in,
            d,
            h: i.h_in,
            fc: i.fc,
            fyt: i.own.fyt.unwrap_or(i.fy),
            as_,
            av,
            spacing: if av > 0.0 { i.stirrup_spacing_in } else { 0.0 },
            lambda: i.own.lambda.unwrap_or(1.0),
            vu,
        },
        ShearOwn { phi: i.own.phi_v, lambda_s: i.own.lambda_s },
    )
}

struct Parts {
    bearing: f64,
    self_weight: f64,
    dead_uniform: f64,
    /// Uniform loads by case, plf: dead, live, roof live, snow.
    by_case: [f64; 4],
    live: f64,
    superimposed: f64,
    w_peak: f64,
    x: f64,
    span_in: f64,
    clear_in: f64,
    arching: bool,
    deep: bool,
    deep_ratio: f64,
    mu: f64,
    vu: f64,
    wu: f64,
    w_service: f64,
    w_sustained: f64,
    /// Governing strength combination and its factored live/roof/snow, plf.
    strength: Combo,
    wt_u: f64,
    service: Combo,
}

fn demand(input: &ConcreteBeamInput, d: f64) -> Result<Parts, String> {
    if !(input.span_ft.is_finite() && input.span_ft > 0.0) {
        return Err("Span must be greater than zero.".into());
    }
    let span_in = input.span_ft * 12.0;
    let bearing = if input.lintel {
        input.bearing_in.max(0.0)
    } else {
        0.0
    };
    if bearing >= span_in {
        return Err("Bearing is longer than the span.".into());
    }
    let clear_in = span_in - bearing;
    let deep_at = input.own.deep.unwrap_or(own::DEEP);
    let deep = input.h_in > 0.0 && clear_in / input.h_in <= deep_at;
    let depth_ratio = if input.h_in > 0.0 {
        clear_in / input.h_in
    } else {
        0.0
    };
    let deep_ratio = if deep {
        (deep_at / depth_ratio.max(1e-6)).max(1.001)
    } else if depth_ratio > 0.0 {
        deep_at / depth_ratio
    } else {
        0.0
    };

    let self_weight = if input.lintel {
        if input.self_weight_plf > 0.0 {
            input.self_weight_plf
        } else {
            input.b_in * input.h_in / 144.0 * input.own.wc_pcf.unwrap_or(own::WC)
        }
    } else if input.own_weight {
        input.b_in * input.h_in / 144.0 * input.own.wc_pcf.unwrap_or(own::WC)
    } else {
        0.0
    };
    let arching = input.lintel
        && input.running_bond
        && input.bearing_held
        && !input.control_joint
        && input.jambs_take_thrust
        && input.wall_above_in + 1e-9 >= span_in / 2.0 + 8.0;

    let wall = if input.lintel && !arching {
        input.wall_psf.max(0.0) * input.wall_above_in.max(0.0) / 12.0
    } else {
        0.0
    };
    // Uniform loads by case: dead, live, roof live, snow.
    let (dead_uniform, l, lr, sn, w_peak, superimposed) = if arching {
        let peak = input.wall_psf.max(0.0) * (span_in / 2.0) / 12.0;
        (self_weight, 0.0, 0.0, 0.0, peak, 0.0)
    } else {
        let u = input.uniform_by_case();
        (self_weight + wall + u.d, u.l, u.lr, u.s, 0.0, u.d)
    };
    // The combinations of the project's ASCE 7 edition (2.3.1 strength,
    // 2.4.1 service), read from the code library. The triangle counts by
    // its moment: w L²/12 is 2/3 of a uniform w L²/8.
    let g = Loads { d: dead_uniform + w_peak * 2.0 / 3.0, l, lr, s: sn, ..Default::default() };
    let strength = governing(&input.asce7, Set::Strength, &g)?;
    let service = governing(&input.asce7, Set::Asd, &g)?;
    let wt_u = strength.transient(&g);
    let live = service.transient(&g);

    let x = input.own.x_in.unwrap_or(bearing / 2.0 + d);
    let mu_service =
        uniform_moment_lb_in(dead_uniform + live, span_in) + triangle_moment_lb_in(w_peak, span_in);
    let mu_dead =
        uniform_moment_lb_in(dead_uniform, span_in) + triangle_moment_lb_in(w_peak, span_in);
    let mu = strength.d * mu_dead + uniform_moment_lb_in(wt_u, span_in);
    let vu = strength.d
        * (uniform_shear_lb(dead_uniform, span_in, x) + triangle_shear_lb(w_peak, span_in, x))
        + uniform_shear_lb(wt_u, span_in, x);
    let wu = if span_in > 0.0 {
        mu * 96.0 / (span_in * span_in)
    } else {
        0.0
    };
    let w_service = if span_in > 0.0 {
        mu_service * 96.0 / (span_in * span_in)
    } else {
        0.0
    };
    let w_sustained = if span_in > 0.0 {
        (mu_dead + input.own.sustained.unwrap_or(0.0) * uniform_moment_lb_in(live, span_in)) * 96.0 / (span_in * span_in)
    } else {
        0.0
    };
    Ok(Parts {
        bearing,
        self_weight,
        dead_uniform,
        by_case: [dead_uniform, l, lr, sn],
        live,
        superimposed,
        w_peak,
        x,
        span_in,
        clear_in,
        arching,
        deep,
        deep_ratio,
        mu,
        vu,
        wu,
        w_service,
        w_sustained,
        strength,
        wt_u,
        service,
    })
}

/// The factored moment Mu (lb-in), the factored shear Vu at the critical
/// section (lb), and the equivalent uniform service and sustained loads
/// (plf) for effective depth `d`: what `check_beam` works out before the
/// section is checked. A page's demand node runs this (ADR 0108).
pub fn demands(input: &ConcreteBeamInput, d: f64) -> Result<[f64; 4], String> {
    let p = demand(input, d)?;
    Ok([p.mu, p.vu, p.w_service, p.w_sustained])
}

pub fn check_beam(input: &ConcreteBeamInput) -> Result<ConcreteBeamResult, String> {
    if !(input.b_in > 0.0 && input.h_in > 0.0) {
        return Err("Width and height must be greater than zero.".into());
    }
    if !(input.fc > 0.0 && input.fy > 0.0) {
        return Err("f′c and fy must be greater than zero.".into());
    }
    if !(input.bar_count.is_finite() && input.bar_count > 0.0) {
        return Err("Enter at least one tension bar.".into());
    }
    own::refuse(&input.own)?;
    let d = depth_of(input);
    if d <= 0.0 {
        return Err("Effective depth is not positive. Use less cover or a deeper section.".into());
    }
    let as_ = steel_of(input);
    let parts = demand(input, d)?;
    let flex = flexure_of(input, d, as_);
    let amin = input.own.as_min.unwrap_or_else(|| as_min(input.b_in, d, input.fc, input.fy));
    let av = stirrup_area(input);
    let shear = shear_of(input, d, as_, parts.vu);
    let basis = StiffnessBasis::of(input);
    let bends = |w: f64| immediate_deflection_with(input.b_in, input.h_in, d, as_, input.fc, parts.span_in, w, &basis);
    let (full, sustained) = (bends(parts.w_service), bends(parts.w_sustained));
    let lambda_dt = long_term_factor(input.own.xi.unwrap_or(own::XI), input.own.rho_prime.unwrap_or(0.0));
    let deflection = full.immediate_in + lambda_dt * sustained.immediate_in;
    let limit = parts.span_in / input.own.deflection.unwrap_or(own::DEFLECTION);
    let flexure_ratio = if flex.phi_mn > 0.0 {
        (parts.mu / 12.0) / flex.phi_mn
    } else {
        f64::INFINITY
    };
    let steel_ratio = if as_ > 0.0 { amin / as_ } else { f64::INFINITY };
    let strain_ratio = if flex.et > 0.0 {
        input.own.et_min.unwrap_or(own::ET_MIN) / flex.et
    } else {
        f64::INFINITY
    };
    let deflection_ratio = if limit > 0.0 {
        deflection / limit
    } else {
        f64::INFINITY
    };

    let mut notes = vec![
        match input.own.x_in {
            None => "Simply supported. Shear is taken at d from the inside face of the bearing.".into(),
            Some(x) => format!("Simply supported. Shear is taken {} in from the support centre.", trim(x)),
        },
        format!("Strength uses {} ({}); deflection the service row {}. {}", parts.strength.name(), parts.strength.cite, parts.service.name(), match input.own.lambda {
            None => "Normalweight concrete, λ = 1.".to_string(),
            Some(l) => format!("λ = {}.", trim(l)),
        }),
        if shear.equation_a {
            "Vc is 2λ√f′c bw d. Stirrups meet Av,min, so λs is not in Vc.".into()
        } else {
            "Stirrups are below Av,min, so Vc is 8 λs λ (ρw)^(1/3) √f′c bw d.".into()
        },
        format!(
            "Ie is the ACI 318-19 form. A load that is not uniform is turned into an equivalent uniform load with the same simple-span moment before 5wL⁴/384. Long-term deflection adds ξ times the immediate dead-load deflection, with ξ = {} and ρ′ = {}.",
            trim(input.own.xi.unwrap_or(own::XI)),
            trim(input.own.rho_prime.unwrap_or(0.0))
        ),
        format!("Deflection is compared with L/{}. L/480 applies when the supported element is likely to be damaged.", trim(input.own.deflection.unwrap_or(own::DEFLECTION))),
    ];
    if input.lintel && parts.arching {
        notes.push(
            "Arching is assumed. The lintel carries its weight and the triangular wall load. Superimposed floor and roof loads are omitted.".into(),
        );
    } else if input.lintel {
        notes.push(
            "Arching is not assumed. The lintel carries its weight, the wall above the opening, and the superimposed loads.".into(),
        );
    }
    if parts.deep {
        notes.push(
            format!("Clear span / h is {} or less. ACI 9.9 designs this by strut-and-tie. φMn is reported and is not the design strength.", trim(input.own.deep.unwrap_or(own::DEEP))),
        );
    }
    if !flex.strain_ok {
        notes.push(
            format!("Net tensile strain is under {}, so 9.3.3.1 does not allow this as a beam.", trim(input.own.et_min.unwrap_or(own::ET_MIN))),
        );
    }

    let mut steps = beam_steps(&StepParts {
        input,
        d,
        as_,
        parts: &parts,
        flex: &flex,
        amin,
        av,
        shear: &shear,
        full: &full,
        sustained: &sustained,
        lambda_dt,
        deflection,
        limit,
    });
    let set = own::replaced(input);
    if !set.is_empty() {
        notes.push(own_note(&set, &input.own.why));
        let (title, formula, subst, result) = own_step(&set, &input.own.why);
        steps.insert(1, step("2", &title, vec![], &formula, subst, result));
        for (k, s) in steps.iter_mut().enumerate() {
            s.n = (k + 1).to_string();
        }
    }

    Ok(ConcreteBeamResult {
        end_lb: (!parts.arching).then(|| parts.by_case.map(|w| w * input.span_ft / 2.0)),
        span_in: parts.span_in,
        clear_in: parts.clear_in,
        d_in: d,
        as_in2: as_,
        a_in: flex.a,
        c_in: flex.c,
        et: flex.et,
        phi_flexure: flex.phi,
        mn_kip_ft: flex.mn / 1_000.0,
        phi_mn_kip_ft: flex.phi_mn / 1_000.0,
        mu_kip_ft: parts.mu / 12.0 / 1_000.0,
        as_min_in2: amin,
        vc_kip: shear.vc / 1_000.0,
        vs_kip: shear.vs / 1_000.0,
        phi_vn_kip: shear.phi_vn / 1_000.0,
        vu_kip: parts.vu / 1_000.0,
        wu_plf: parts.wu,
        wu_uniform_plf: parts.strength.d * parts.dead_uniform + parts.wt_u,
        wu_peak_plf: parts.strength.d * parts.w_peak,
        x_shear_in: parts.x,
        ie_in4: full.ie,
        deflection_in: deflection,
        deflection_limit_in: limit,
        arching: parts.arching,
        deep: parts.deep,
        flexure_ratio,
        shear_ratio: shear.ratio,
        steel_ratio,
        strain_ratio,
        deflection_ratio,
        deep_ratio: parts.deep_ratio,
        strain_ok: flex.strain_ok,
        shear_ok: shear.ok,
        notes,
        steps,
    })
}

struct StepParts<'a> {
    input: &'a ConcreteBeamInput,
    d: f64,
    as_: f64,
    parts: &'a Parts,
    flex: &'a crate::flexure::WhitneyResult,
    amin: f64,
    av: f64,
    shear: &'a crate::shear::OneWayShearResult,
    full: &'a ImmediateDeflection,
    sustained: &'a ImmediateDeflection,
    lambda_dt: f64,
    deflection: f64,
    limit: f64,
}

/// "0.75", "150", "2": a factor as a person writes it.
fn trim(v: f64) -> String {
    let s = format!("{v:.5}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// "12,345" for a whole number, else three significant decimals.
fn g(v: f64) -> String {
    if v.abs() >= 100.0 {
        let r = v.round() as i64;
        let s = r.abs().to_string();
        let mut out = String::new();
        for (k, ch) in s.chars().enumerate() {
            if k > 0 && (s.len() - k) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        if r < 0 { format!("−{out}") } else { out }
    } else if v.abs() >= 10.0 {
        format!("{v:.2}")
    } else if v.abs() >= 0.1 || v == 0.0 {
        format!("{v:.3}")
    } else {
        format!("{v:.5}")
    }
}

fn step(n: &str, title: &str, refs: Vec<ses_check::CodeRef>, formula: &str, subst: String, result: String) -> Step {
    Step {
        n: n.into(),
        title: title.into(),
        refs,
        formula: formula.into(),
        subst,
        result,
        check: None,
        note: String::new(),
    }
}

fn checked(mut s: Step, ok: bool, text: String, ratio: f64) -> Step {
    s.check = Some(Check { ok, text, ratio: ratio.is_finite().then_some(ratio) });
    s
}

/// The worked steps: section, loads, flexure, minimum steel, shear and
/// deflection, each printed so its numbers can be followed (and re-checked).
fn beam_steps(p: &StepParts) -> Vec<Step> {
    let i = p.input;
    let q = p.parts;
    let mut out = Vec::new();
    let stirrups = i.stirrup_spacing_in > 0.0 && i.stirrup_legs > 0.0;
    let ds = if stirrups { i.stirrup.dia() } else { 0.0 };
    out.push(step(
        "1",
        "Section",
        vec![aci("20.5.1.3", "Specified concrete cover")],
        if i.own.d_in.is_some() { "d as the engineer set it ;  A_s = n A_b" } else { "d = h − cover − d_s − d_b/2 ;  A_s = n A_b" },
        if i.own.d_in.is_some() {
            format!("A_s = {} × {}", g(i.bar_count), g(i.bar.area()))
        } else {
            format!(
            "d = {} − {} − {} − {}/2 ;  A_s = {} × {}",
            g(i.h_in), g(i.cover_in), g(ds), g(i.bar.dia()), g(i.bar_count), g(i.bar.area())
            )
        },
        format!("d = {} in ;  A_s = {} in²", g(p.d), g(p.as_)),
    ));
    let span = format!(
        "L = {} ft = {} in{}",
        g(i.span_ft),
        g(q.span_in),
        if i.lintel { format!("; clear span = {} − {} = {} in", g(q.span_in), g(q.bearing), g(q.clear_in)) } else { String::new() }
    );
    let combo = format!(
        "{} ({}); service {} ({})",
        q.strength.name(),
        q.strength.cite,
        q.service.name(),
        q.service.cite
    );
    let loads = if q.arching {
        format!(
            "{span}; arching: w_D = {} plf self-weight; w_t = {} × {}/2 / 12 = {} plf; {combo}; M_u = {} × ({} × {}²/96 + {} × {}²/144) / 12,000",
            g(q.self_weight), g(i.wall_psf), g(q.span_in), g(q.w_peak),
            g(q.strength.d), g(q.dead_uniform), g(q.span_in), g(q.w_peak), g(q.span_in)
        )
    } else {
        format!(
            "{span}; w_D = {} self + {} wall + {} superimposed = {} plf; service w_L+Lr+S = {} plf; {combo}; factored w_L+Lr+S = {} plf; M_u = ({} × {} + {}) × {}²/96 / 12,000",
            g(q.self_weight),
            g(q.dead_uniform - q.self_weight - q.superimposed),
            g(q.superimposed),
            g(q.dead_uniform),
            g(q.live),
            g(q.wt_u),
            g(q.strength.d), g(q.dead_uniform), g(q.wt_u), g(q.span_in)
        )
    };
    out.push(step(
        "2",
        "Loads and factored moment",
        vec![
            asce("2.3.1", "Strength load combinations of the adopted edition"),
            asce("2.4.1", "Service (allowable stress) combinations for deflection"),
            aci("5.3.1", "Load combinations"),
        ],
        if q.arching {
            "M_u = γ_D (w_D L²/8 + w_t L²/12) ;  arching per TMS 402 5.2.1.1"
        } else {
            "M_u = (γ_D w_D + Σ γ_i w_i) L²/8, governing row of ASCE 7 2.3.1"
        },
        loads,
        format!("M_u = {} kip-ft ;  w_u = {} plf (equivalent uniform)", g(q.mu / 12_000.0), g(q.wu)),
    ));
    let f = p.flex;
    let b1 = if f.c > 0.0 { f.a / f.c } else { 0.0 };
    let ety = i.fy / ES;
    out.push(checked(
        step(
            "3",
            "Flexural strength",
            vec![
                aci("22.2.2.4.1", "Equivalent rectangular stress block"),
                aci("Table 22.2.2.4.3", "β1"),
                aci("Table 21.2.2", "φ from net tensile strain"),
                aci("9.3.3.1", "εt ≥ 0.004 for beams"),
            ],
            "a = A_s f_y / (0.85 f′c b) ;  c = a/β_1 ;  ε_t = 0.003 (d − c)/c ;  φM_n = φ A_s f_y (d − a/2)",
            format!(
                "a = {} × {} / (0.85 × {} × {}) ;  c = {}/{} ;  ε_t = 0.003 × ({} − {})/{} ;  φM_n = {} × {} × {} × ({} − {}/2) / 12,000",
                g(p.as_), g(i.fy), g(i.fc), g(i.b_in),
                g(f.a), g(b1),
                g(p.d), g(f.c), g(f.c),
                g(f.phi), g(p.as_), g(i.fy), g(p.d), g(f.a)
            ),
            format!(
                "a = {} in ;  c = {} in ;  ε_t = {} (ε_ty = {}) ;  φ = {} ;  φM_n = {} kip-ft",
                g(f.a), g(f.c), g(f.et), g(ety), g(f.phi), g(f.phi_mn / 1_000.0)
            ),
        ),
        f.phi_mn > 0.0 && q.mu / 12.0 <= f.phi_mn && f.strain_ok,
        format!(
            "M_u = {} ≤ φM_n = {} kip-ft{}",
            g(q.mu / 12_000.0),
            g(f.phi_mn / 1_000.0),
            if f.strain_ok { String::new() } else { format!("; ε_t below {}", trim(i.own.et_min.unwrap_or(own::ET_MIN))) }
        ),
        if f.phi_mn > 0.0 { q.mu / 12.0 / f.phi_mn } else { f64::INFINITY },
    ));
    out.push(checked(
        step(
            "4",
            "Minimum flexural steel",
            vec![aci("9.6.1.2", "A_s,min")],
            if i.own.as_min.is_some() { "A_s,min as the engineer set it" } else { "A_s,min = max(3√f′c, 200) b_w d / f_y" },
            if i.own.as_min.is_some() {
                format!("A_s,min = {}", g(p.amin))
            } else {
                format!("A_s,min = max(3 × √{}, 200) × {} × {} / {}", g(i.fc), g(i.b_in), g(p.d), g(i.fy))
            },
            format!("A_s,min = {} in²", g(p.amin)),
        ),
        p.as_ + 1e-9 >= p.amin,
        format!("A_s = {} ≥ A_s,min = {} in²", g(p.as_), g(p.amin)),
        if p.as_ > 0.0 { p.amin / p.as_ } else { f64::INFINITY },
    ));
    let sh = p.shear;
    let root = i.fc.sqrt();
    let lambda = i.own.lambda.unwrap_or(1.0);
    let vc_text = if sh.equation_a {
        format!("V_c = 2 × {lambda:?} × √{} × {} × {} / 1,000", g(i.fc), g(i.b_in), g(p.d))
    } else {
        format!(
            "V_c = min(8 × {} × {}^(1/3), 5) × {}√{} × {} × {} / 1,000",
            g(sh.lambda_s), g(sh.rho_w), if lambda == 1.0 { String::new() } else { format!("{} × ", trim(lambda)) }, g(i.fc), g(i.b_in), g(p.d)
        )
    };
    let vs_text = if p.av > 0.0 {
        format!(" ;  V_s = {} × {} × {} / {} / 1,000", g(p.av), g(i.own.fyt.unwrap_or(i.fy)), g(p.d), g(i.stirrup_spacing_in))
    } else {
        String::new()
    };
    out.push(checked(
        step(
            "5",
            "One-way shear",
            vec![
                aci("9.4.3.2", "Critical section at d from the support face"),
                aci("Table 22.5.5.1", "V_c for nonprestressed members"),
                aci("22.5.8.5.3", "V_s = A_v f_yt d / s"),
                aci("Table 9.6.3.3", "A_v,min"),
            ],
            &format!(
                "{} ;  V_s = A_v f_yt d / s ;  φV_n = {} (V_c + V_s)",
                if sh.equation_a { "V_c = 2λ√f′c b_w d (A_v ≥ A_v,min)" } else { "V_c = 8 λ_s λ ρ_w^(1/3) √f′c b_w d ≤ 5λ√f′c b_w d (A_v < A_v,min)" },
                trim(i.own.phi_v.unwrap_or(0.75))
            ),
            if i.own.x_in.is_some() {
                format!("x = {} in from the support center; {vc_text}{vs_text}", g(q.x))
            } else {
                format!("x = {}/2 + {} = {} in from the support center; {vc_text}{vs_text}", g(q.bearing), g(p.d), g(q.x))
            },
            format!(
                "V_u = {} kip ;  V_c = {} kip ;  V_s = {} kip ;  φV_n = {} kip (5√f′c b_w d = {} kip)",
                g(q.vu / 1_000.0), g(sh.vc / 1_000.0), g(sh.vs / 1_000.0), g(sh.phi_vn / 1_000.0),
                g(5.0 * lambda * root * i.b_in * p.d / 1_000.0)
            ),
        ),
        sh.ok,
        format!("V_u = {} ≤ φV_n = {} kip", g(q.vu / 1_000.0), g(sh.phi_vn / 1_000.0)),
        sh.ratio,
    ));
    let fl = p.full;
    let wc = trim(i.own.wc_pcf.unwrap_or(own::WC));
    let (ec_eq, ec_sub) = match i.own.ec {
        Some(_) => ("E_c as the engineer set it".to_string(), String::new()),
        None => (format!("E_c = {wc}^1.5 × 33√f′c"), format!("E_c = {wc}^1.5 × 33 × √{} ;  ", g(i.fc))),
    };
    let lam = if lambda == 1.0 { String::new() } else { format!(" × {}", trim(lambda)) };
    let (fr_eq, fr_sub) = match i.own.fr {
        Some(_) => ("f_r as the engineer set it".to_string(), String::new()),
        None => (format!("f_r = 7.5{}√f′c", if lam.is_empty() { "" } else { "λ" }), format!("f_r = 7.5{lam} × √{} ;  ", g(i.fc))),
    };
    let over = trim(i.own.deflection.unwrap_or(own::DEFLECTION));
    out.push(step(
        "6",
        "Section properties for deflection",
        vec![
            aci("19.2.2.1", "E_c = w_c^1.5 33√f′c"),
            aci("19.2.3.1", "f_r = 7.5λ√f′c"),
            aci("Table 24.2.3.5", "Effective moment of inertia I_e"),
        ],
        &format!("{ec_eq} ;  {fr_eq} ;  I_g = b h³/12 ;  M_cr = f_r I_g / (h/2) ;  n = E_s/E_c ;  c = nρd (√(1 + 2/(nρ)) − 1) ;  I_cr = b c³/3 + n A_s (d − c)²"),
        format!(
            "{ec_sub}{fr_sub}I_g = {} × {}³/12 ;  M_cr = {} × {} / ({}/2) ;  n = 29,000,000 / {}",
            g(i.b_in), g(i.h_in), g(fl.fr), g(fl.ig), g(i.h_in), g(fl.ec)
        ),
        format!(
            "E_c = {} psi ;  f_r = {} psi ;  I_g = {} in⁴ ;  M_cr = {} lb-in ;  n = {} ;  c = {} in ;  I_cr = {} in⁴",
            g(fl.ec), g(fl.fr), g(fl.ig), g(fl.mcr), g(fl.n), g(fl.c), g(fl.icr)
        ),
    ));
    let ie_text = |d: &ImmediateDeflection| {
        if d.ma <= 2.0 / 3.0 * d.mcr || d.icr <= 0.0 {
            format!("M_a = {} ≤ ⅔M_cr, so I_e = I_g = {} in⁴", g(d.ma), g(d.ig))
        } else {
            format!(
                "I_e = {} / (1 − (⅔ × {} / {})² × (1 − {}/{})) = {} in⁴",
                g(d.icr), g(d.mcr), g(d.ma), g(d.icr), g(d.ig), g(d.ie)
            )
        }
    };
    let ec = fl.ec;
    out.push(checked(
        step(
            "7",
            "Deflection",
            vec![
                aci("Table 24.2.3.5", "Effective moment of inertia"),
                aci("24.2.4.1.3", "Time-dependent factor ξ = 2.0 at five years"),
                aci("Table 24.2.2", "Maximum permissible calculated deflections"),
            ],
            &format!("I_e = I_cr / (1 − (⅔M_cr/M_a)² (1 − I_cr/I_g)) ;  Δ = 5 w L⁴ / (384 E_c I_e) ;  Δ_total = Δ_D+L + λ_Δ Δ_D ;  limit L/{over}"),
            format!(
                "service: {} ;  Δ_D+L = 5 × {}/12 × {}⁴ / (384 × {} × {}) ;  sustained: {} ;  Δ_D = 5 × {}/12 × {}⁴ / (384 × {} × {}) ;  λ_Δ = {}/(1 + 50 × {}) = {}",
                ie_text(fl),
                g(q.w_service), g(q.span_in), g(ec), g(fl.ie),
                ie_text(p.sustained),
                g(q.w_sustained), g(q.span_in), g(p.sustained.ec), g(p.sustained.ie),
                trim(i.own.xi.unwrap_or(own::XI)), trim(i.own.rho_prime.unwrap_or(0.0)),
                g(p.lambda_dt)
            ),
            format!(
                "Δ_D+L = {} in ;  Δ_D = {} in ;  Δ_total = {} + {} × {} = {} in ;  L/{over} = {} in",
                g(fl.immediate_in),
                g(p.sustained.immediate_in),
                g(fl.immediate_in), g(p.lambda_dt), g(p.sustained.immediate_in),
                g(p.deflection),
                g(p.limit)
            ),
        ),
        p.deflection <= p.limit,
        format!("Δ_total = {} ≤ L/{over} = {} in", g(p.deflection), g(p.limit)),
        if p.limit > 0.0 { p.deflection / p.limit } else { f64::INFINITY },
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(got: f64, expect: f64, tol: f64) {
        assert!(
            (got - expect).abs() <= tol,
            "{got} is not within {tol} of {expect}"
        );
    }

    /// Demands on a 25 ft span. φVc is pinned in the shear tests.
    ///
    /// StructurePoint, "Simply Supported Reinforced Concrete Beam Analysis
    /// and Design (ACI 318-14)," after Chaallal. DL = 0.82 kip/ft,
    /// LL = 1.00 kip/ft, L = 25 ft, d = 17.56 in. The example prints
    /// wu = 2.58 kip/ft, Mu = 201.88 kip-ft, support Vu = 32.3 kip, and
    /// Vu at d = 28.52 kip. wu is 1.2×0.82 + 1.6×1.00 = 2.584 kip/ft before
    /// they round it. Self-weight is already outside DL, and this check does
    /// not add it for a beam.
    #[test]
    fn structurepoint_simple_span_demands() {
        let mut input = ConcreteBeamInput {
            span_ft: 25.0,
            lintel: false,
            b_in: 12.0,
            h_in: 20.0,
            cover_in: 1.5,
            bar: Bar::N9,
            bar_count: 3.0,
            stirrup: Bar::N3,
            stirrup_legs: 2.0,
            stirrup_spacing_in: 8.0,
            fc: 4_350.0,
            fy: 60_000.0,
            dead_plf: 820.0,
            live_plf: 1_000.0,
            ..ConcreteBeamInput::default()
        };
        // Their d is 17.56 in. Cover is set so this section lands on it:
        // d = 20 - cover - 0.375 - 1.128/2.
        input.cover_in = 20.0 - 17.56 - 0.375 - Bar::N9.dia() / 2.0;
        let r = check_beam(&input).unwrap();
        near(r.d_in, 17.56, 0.01);
        near(r.wu_plf / 1_000.0, 2.584, 0.001);
        near(r.mu_kip_ft, 201.88, 0.05);
        let support_vu = 2.584 * 25.0 / 2.0;
        near(support_vu, 32.3, 0.05);
        near(r.vu_kip, 28.52, 0.05);
    }

    /// Service-load deflection of the basement lintel. Strength factors differ.
    ///
    /// CMHA TEK 17-02A, Design Example, written to ACI 318-99. Opening 96 in.,
    /// an 8 in. lintel (7.625 in. actual), two No. 4 bars, d = 5.88 in.
    /// Service loads are LL = 300 plf and D = 186 plf (floor 75, lintel 61,
    /// bond beam 50). The note's span is the clear opening plus d, 101.9 in.
    /// Arching does not apply. Its Mu = 83,328 lb-in and Vu = 2,893 lb use
    /// 1.4D + 1.7L, so this check does not pin them.
    ///
    /// The mechanics that 318-19 kept are pinned within the note's rounding:
    /// Ec = 3,834,000 psi, fr = 474 psi, Ig = 282 in⁴, Mcr = 35,083 lb-in,
    /// Ma = 52,567 lb-in, c = 1.80 in., Icr = 65.4 in⁴. ξ = 2 when ρ′ = 0.
    /// The printed Ie = 130 in⁴, Δ = 0.114 in., and total Δ = 0.342 in. are
    /// the 318-99 cubic applied to the whole service load. Table 24.2.3.5
    /// uses the Bischoff form, so those three numbers are not pinned. This
    /// Ie is 76.85 in⁴ and the immediate deflection is 0.193 in.
    #[test]
    fn cmha_17_02a_deflection_mechanics() {
        let d = immediate_deflection(7.625, 7.625, 5.88, 0.40, 4_000.0, 101.9, 486.0);
        near(d.ec, 3_834_000.0, 1_000.0);
        near(d.fr, 474.0, 1.0);
        near(d.ig, 282.0, 1.0);
        near(d.mcr, 35_083.0, 50.0);
        near(d.ma, 52_567.0, 10.0);
        near(d.c, 1.80, 0.02);
        near(d.icr, 65.4, 0.4);
        near(d.ie, 76.85, 0.1);
        near(d.immediate_in, 0.193, 0.002);
        near(long_term_factor(2.0, 0.0), 2.0, 1e-12);
        let branson = {
            let ratio = (d.mcr / d.ma).powi(3);
            ratio * d.ig + (1.0 - ratio) * d.icr
        };
        near(branson, 130.0, 1.0);
        assert!((d.ie - 130.0).abs() > 40.0);
    }

    /// The same lintel under 1.2D + 1.6L. The note's factored Mu is not this Mu.
    #[test]
    fn cmha_17_02a_strength_uses_current_factors() {
        let input = ConcreteBeamInput {
            span_ft: 101.9 / 12.0,
            lintel: true,
            bearing_in: 0.0,
            b_in: 7.625,
            h_in: 7.625,
            cover_in: 1.5,
            bar: Bar::N4,
            bar_count: 2.0,
            stirrup_legs: 0.0,
            stirrup_spacing_in: 0.0,
            fc: 4_000.0,
            fy: 60_000.0,
            dead_plf: 125.0,
            live_plf: 300.0,
            wall_above_in: 16.0,
            wall_psf: 0.0,
            self_weight_plf: 61.0,
            running_bond: true,
            bearing_held: true,
            control_joint: false,
            jambs_take_thrust: true,
            ..ConcreteBeamInput::default()
        };
        let r = check_beam(&input).unwrap();
        assert!(!r.arching, "the wall above is less than L/2");
        assert!(!r.deep);
        near(r.mu_kip_ft, 6.338, 0.02);
        let printed_kip_ft = 83_328.0 / 12_000.0;
        assert!((r.mu_kip_ft - printed_kip_ft).abs() > 0.4);
        assert!((r.vu_kip - 2.893).abs() > 0.1);
    }

    /// Arching load shape. No masonry capacity is pinned.
    ///
    /// CMHA TEK 17-01D, Case 1. The effective span is 5.67 ft: a 5.33 ft clear
    /// opening plus 4 in. of bearing, center to center. Arching is on when the
    /// wall above is at least L/2 + 8 in., the masonry is running bond, the
    /// bearing is held, no control joint sits beside the opening, and the jambs
    /// can take the thrust. The lintel then carries the triangular wall weight
    /// and the superimposed load is omitted. The note designs a masonry lintel
    /// by allowable stress. This test checks the load shape only.
    #[test]
    fn cmha_17_01d_arching_drops_superimposed_load() {
        let span_ft = 5.33 + 4.0 / 12.0;
        near(span_ft, 5.67, 0.01);
        let base = ConcreteBeamInput {
            span_ft,
            lintel: true,
            bearing_in: 4.0,
            b_in: 7.625,
            h_in: 8.0,
            cover_in: 1.5,
            bar: Bar::N4,
            bar_count: 2.0,
            stirrup_spacing_in: 0.0,
            stirrup_legs: 0.0,
            fc: 4_000.0,
            fy: 60_000.0,
            dead_plf: 200.0,
            live_plf: 400.0,
            wall_above_in: 48.0,
            wall_psf: 80.0,
            self_weight_plf: 61.0,
            running_bond: true,
            bearing_held: true,
            control_joint: false,
            jambs_take_thrust: true,
            ..ConcreteBeamInput::default()
        };
        let arched = check_beam(&base).unwrap();
        assert!(arched.arching);
        let mut bare = base.clone();
        bare.dead_plf = 0.0;
        bare.live_plf = 0.0;
        let wall_only = check_beam(&bare).unwrap();
        near(arched.mu_kip_ft, wall_only.mu_kip_ft, 0.001);
        let mut short = base.clone();
        short.wall_above_in = 30.0;
        let full = check_beam(&short).unwrap();
        assert!(!full.arching);
        assert!(full.mu_kip_ft > arched.mu_kip_ft);
    }

    /// A short lintel is a deep beam. φMn is not treated as the design strength.
    #[test]
    fn short_lintel_is_a_deep_beam() {
        let input = ConcreteBeamInput {
            span_ft: 2.0,
            lintel: true,
            bearing_in: 0.0,
            b_in: 8.0,
            h_in: 16.0,
            bar: Bar::N5,
            bar_count: 2.0,
            stirrup_spacing_in: 0.0,
            dead_plf: 100.0,
            live_plf: 100.0,
            self_weight_plf: 50.0,
            wall_above_in: 0.0,
            ..ConcreteBeamInput::default()
        };
        let r = check_beam(&input).unwrap();
        assert!(r.deep);
        assert!(r.deep_ratio > 1.0);
        assert!(r.clear_in / input.h_in <= 4.0);
    }
}
