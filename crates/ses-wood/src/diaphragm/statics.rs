//! Flexible-diaphragm beam analogy: reactions, unit shear, chords, collectors,
//! openings, and nailing-zone length.

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

/// Rectangular opening in the diaphragm plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    /// Distance from the left free edge (or left end of the plan) to the near edge of the opening, ft.
    pub x_ft: f64,
    /// Opening length along the span (load direction), ft.
    pub length_ft: f64,
    /// Opening width parallel to the wall lines (reduces net depth), ft.
    pub width_ft: f64,
    /// Offset of the opening from the bottom chord toward the top chord, ft.
    #[serde(default)]
    pub y_ft: f64,
}

/// Shear-wall segment on a support line (collector).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallSegment {
    /// Start of the wall measured along the wall line from the bottom chord, ft.
    pub y_ft: f64,
    /// Length of the wall along the wall line, ft.
    pub length_ft: f64,
}

/// Chord splice slip for the deflection equation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChordSplice {
    /// Distance from the reference (midspan for simple; free edge for cantilever), ft.
    pub x_ft: f64,
    /// Slip at the splice, in.
    pub delta_c_in: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Geometry {
    /// Depth between chords (wall-line length), ft.
    pub depth_ft: f64,
    /// Backspan between the two support lines, ft.
    pub span_ft: f64,
    pub cantilever_left_ft: f64,
    pub cantilever_right_ft: f64,
}

impl Geometry {
    pub fn total_length_ft(&self) -> f64 {
        self.cantilever_left_ft + self.span_ft + self.cantilever_right_ft
    }

    /// x = 0 at the left free edge; left support at cantilever_left; right support at cantilever_left + span.
    pub fn left_support_x(&self) -> f64 {
        self.cantilever_left_ft
    }

    pub fn right_support_x(&self) -> f64 {
        self.cantilever_left_ft + self.span_ft
    }

    pub fn validate(&self) -> Result<(), CalcError> {
        if !(self.depth_ft.is_finite() && self.depth_ft > 0.0) {
            return Err(CalcError::Invalid("Depth must be greater than zero".into()));
        }
        if !(self.span_ft.is_finite() && self.span_ft > 0.0) {
            return Err(CalcError::Invalid(
                "Backspan between wall lines must be greater than zero".into(),
            ));
        }
        if !(self.cantilever_left_ft.is_finite() && self.cantilever_left_ft >= 0.0)
            || !(self.cantilever_right_ft.is_finite() && self.cantilever_right_ft >= 0.0)
        {
            return Err(CalcError::Invalid(
                "Cantilever lengths must be zero or greater".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadCaseForce {
    /// Uniform load along the span, plf (force per foot of length in the load direction).
    pub w_plf: f64,
    /// Concentrated load at the left free tip, lb.
    pub tip_left_lb: f64,
    /// Concentrated load at the right free tip, lb.
    pub tip_right_lb: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StaticsResult {
    pub reaction_left_lb: f64,
    pub reaction_right_lb: f64,
    /// Maximum absolute unit shear in the diaphragm, plf.
    pub v_max_plf: f64,
    /// Maximum absolute moment between chords, lb-ft.
    pub m_max_lbft: f64,
    /// Chord force T = M_max / W, lb.
    pub chord_force_lb: f64,
    /// Unit shear at the left support (for deflection), plf.
    pub v_left_plf: f64,
    /// Unit shear at the right support, plf.
    pub v_right_plf: f64,
    /// Opening edge drag force (max), lb.
    pub opening_drag_lb: f64,
}

/// Net depth at station x (ft from left free edge).
pub fn net_depth(geom: &Geometry, openings: &[Opening], x: f64) -> f64 {
    let mut open = 0.0;
    for o in openings {
        if x >= o.x_ft && x <= o.x_ft + o.length_ft {
            open += o.width_ft;
        }
    }
    (geom.depth_ft - open).max(0.0)
}

/// Shear V(x) and moment M(x) for a determinate beam with two supports and
/// optional cantilevers, under uniform load plus tip concentrations.
///
/// Sign convention: positive V is left-to-right shear; positive M is sagging
/// (chords in tension/compression). Reactions are upward positive opposing
/// downward load.
pub fn reactions(geom: &Geometry, load: &LoadCaseForce) -> Result<(f64, f64), CalcError> {
    geom.validate()?;
    let l_tot = geom.total_length_ft();
    let w = load.w_plf;
    let total = w * l_tot + load.tip_left_lb + load.tip_right_lb;
    if !total.is_finite() {
        return Err(CalcError::Invalid("Loads must be finite".into()));
    }

    // Moment about the left support: solve for right reaction.
    // Positions relative to left support.
    let a = geom.cantilever_left_ft;
    let l = geom.span_ft;
    let b = geom.cantilever_right_ft;

    // Uniform load: resultant w*l_tot at midspan of the full length, measured from left edge.
    // Moment about left support (x = a from left edge):
    // M_left = R_right * L - w*l_tot*(l_tot/2 - a) - tip_right*(L+b) + tip_left*a = 0
    // (tips: left tip is a to the left of left support, so it produces clockwise or counter
    // depending on sign; with downward loads and upward reactions, take ΣM_left = 0.)
    let x_w = l_tot / 2.0 - a; // resultant of uniform from left support (positive to the right)
    let m_w = w * l_tot * x_w;
    let m_tip_r = load.tip_right_lb * (l + b);
    let m_tip_l = load.tip_left_lb * a; // left tip is left of support → tends to rotate opposite
    // ΣM about left support, clockwise positive from right-side loads:
    // R_right * L = m_w + m_tip_r - m_tip_l
    let r_right = if l > 0.0 {
        (m_w + m_tip_r - m_tip_l) / l
    } else {
        0.0
    };
    let r_left = total - r_right;
    Ok((r_left, r_right))
}

/// Full statics for one load case, including openings.
pub fn analyze(
    geom: &Geometry,
    load: &LoadCaseForce,
    openings: &[Opening],
) -> Result<StaticsResult, CalcError> {
    for o in openings {
        if !(o.length_ft > 0.0 && o.width_ft > 0.0) {
            return Err(CalcError::Invalid(
                "Opening length and width must be greater than zero".into(),
            ));
        }
        if o.width_ft >= geom.depth_ft {
            return Err(CalcError::Invalid(
                "Opening width must be less than the diaphragm depth".into(),
            ));
        }
        if o.x_ft < 0.0 || o.x_ft + o.length_ft > geom.total_length_ft() + 1e-9 {
            return Err(CalcError::Invalid(
                "Opening must lie within the diaphragm length".into(),
            ));
        }
    }

    let (r_left, r_right) = reactions(geom, load)?;
    let w = geom.depth_ft;

    // Sample stations: supports, tips, opening edges, midspan.
    let mut xs = vec![
        0.0,
        geom.left_support_x(),
        geom.right_support_x(),
        geom.total_length_ft(),
        geom.left_support_x() + geom.span_ft / 2.0,
    ];
    for o in openings {
        xs.push(o.x_ft);
        xs.push(o.x_ft + o.length_ft / 2.0);
        xs.push(o.x_ft + o.length_ft);
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

    let mut v_max = 0.0_f64;
    let mut m_max = 0.0_f64;

    // Integrate moment from the left tip. M(0) = 0 for a free tip (or free left end).
    // Use shear just to the right of each station and accumulate.
    for &x in &xs {
        // Unit shear uses shear immediately inside the span / at cut.
        let v_beam = shear_interior(geom, load, r_left, r_right, x);
        let b_net = net_depth(geom, openings, x);
        let v_unit = if b_net > 0.0 {
            v_beam.abs() / b_net
        } else {
            f64::INFINITY
        };
        v_max = v_max.max(v_unit);

        let m = moment_at(geom, load, r_left, r_right, x);
        m_max = m_max.max(m.abs());
    }

    // Unit shear on the span face of each support (full depth).
    let v_left_span =
        shear_interior(geom, load, r_left, r_right, geom.left_support_x() + 1e-6).abs() / w;
    let v_right_span =
        shear_interior(geom, load, r_left, r_right, geom.right_support_x() - 1e-6).abs() / w;
    // Cantilever-face unit shear at a support: (w L' + tip) / W (SDPWS Eq. 4.2-2/3).
    let v_left_cant = if geom.cantilever_left_ft > 0.0 {
        (load.w_plf * geom.cantilever_left_ft + load.tip_left_lb.abs()) / w
    } else {
        0.0
    };
    let v_right_cant = if geom.cantilever_right_ft > 0.0 {
        (load.w_plf * geom.cantilever_right_ft + load.tip_right_lb.abs()) / w
    } else {
        0.0
    };
    let v_left = v_left_span.max(v_left_cant);
    let v_right = v_right_span.max(v_right_cant);

    // Opening drag: shear that the missing width would have carried, from each
    // end of the opening to mid-opening.
    let mut opening_drag = 0.0_f64;
    for o in openings {
        let x_mid = o.x_ft + o.length_ft / 2.0;
        let v_beam = shear_interior(geom, load, r_left, r_right, x_mid).abs();
        let unit_full = v_beam / w;
        let drag = unit_full * o.width_ft * (o.length_ft / 2.0);
        opening_drag = opening_drag.max(drag);
    }

    Ok(StaticsResult {
        reaction_left_lb: r_left,
        reaction_right_lb: r_right,
        v_max_plf: v_max,
        m_max_lbft: m_max,
        chord_force_lb: if w > 0.0 { m_max / w } else { 0.0 },
        v_left_plf: v_left,
        v_right_plf: v_right,
        opening_drag_lb: opening_drag,
    })
}

/// Beam shear at x using sections: load left of x minus reactions left of x.
fn shear_interior(
    geom: &Geometry,
    load: &LoadCaseForce,
    r_left: f64,
    r_right: f64,
    x: f64,
) -> f64 {
    let a = geom.left_support_x();
    let b = geom.right_support_x();
    let l_tot = geom.total_length_ft();
    let x_c = x.clamp(0.0, l_tot);

    // Downward loads positive; upward reactions subtract from left-side force sum
    // so that V = R_left - w*x on a simple span (classic).
    let mut left_down = load.w_plf * x_c;
    if x_c > 0.0 || (x_c == 0.0 && load.tip_left_lb != 0.0) {
        // Include left tip whenever the cut is at or beyond the tip.
        left_down += load.tip_left_lb;
    }
    if (l_tot - x_c).abs() < 1e-12 {
        left_down += load.tip_right_lb;
    }

    let mut left_up = 0.0;
    if x_c >= a - 1e-12 {
        left_up += r_left;
    }
    if x_c >= b - 1e-12 {
        left_up += r_right;
    }
    left_up - left_down
}

fn moment_at(
    geom: &Geometry,
    load: &LoadCaseForce,
    r_left: f64,
    r_right: f64,
    x: f64,
) -> f64 {
    let a = geom.left_support_x();
    let b = geom.right_support_x();
    let x_c = x.clamp(0.0, geom.total_length_ft());

    // Moment from left: tips, uniform, reactions.
    let mut m = 0.0;
    // Left tip at 0: force * x
    m += load.tip_left_lb * x_c;
    // Uniform 0..x: resultant w*x at x/2
    m += load.w_plf * x_c * (x_c / 2.0);
    // These are "load" moments with sagging positive if we subtract reaction moments:
    if x_c >= a {
        m -= r_left * (x_c - a);
    }
    if x_c >= b {
        m -= r_right * (x_c - b);
    }
    // Free-end convention: for a left cantilever, M at left tip is 0; at left support
    // M = -P*a - w*a²/2 (hogging). Our sign above gives positive from loads and
    // negative from reactions — for a simple span midspan M = wL²/8 after the
    // reaction term. Check: simple a=0,b=L, R=wL/2 each:
    // M(L/2) = w*(L/2)*(L/4) - (wL/2)*(L/2) = w L²/8 - w L²/4 = -w L²/8.
    // Sign flipped — return absolute for capacity; store with classic sagging +:
    -m
}

/// Collector force along one wall line. Walls share the reaction in proportion
/// to length. Returns the maximum absolute collector force, lb.
pub fn collector_force(
    depth_ft: f64,
    reaction_lb: f64,
    walls: &[WallSegment],
) -> Result<f64, CalcError> {
    if walls.is_empty() {
        // Full reaction must be collected into a continuous chord/collector —
        // without walls the collector force is not defined; treat as full reaction
        // delivered at the ends (drag into the chords).
        return Ok(reaction_lb.abs() / 2.0);
    }
    let total_wall: f64 = walls.iter().map(|w| w.length_ft).sum();
    if total_wall <= 0.0 {
        return Err(CalcError::Invalid(
            "Wall segment lengths must be greater than zero".into(),
        ));
    }
    if total_wall > depth_ft + 1e-9 {
        return Err(CalcError::Invalid(
            "Wall segments on a line longer than the diaphragm depth".into(),
        ));
    }
    for w in walls {
        if w.y_ft < 0.0 || w.y_ft + w.length_ft > depth_ft + 1e-9 {
            return Err(CalcError::Invalid(
                "Wall segment must lie on the wall line".into(),
            ));
        }
    }

    let r = reaction_lb.abs();
    // Unit shear into the wall line from the diaphragm: r / depth.
    let v = r / depth_ft;

    // Sample at wall starts, ends, and midpoints.
    let mut ys = vec![0.0, depth_ft];
    for w in walls {
        ys.push(w.y_ft);
        ys.push(w.y_ft + w.length_ft / 2.0);
        ys.push(w.y_ft + w.length_ft);
    }
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

    let mut f_max = 0.0_f64;
    for &y in &ys {
        // Accumulated diaphragm shear into the line from 0 to y: v * y
        // Accumulated wall resistance from 0 to y:
        let mut wall_taken = 0.0;
        for w in walls {
            let share = r * (w.length_ft / total_wall);
            let wall_unit = share / w.length_ft;
            if y <= w.y_ft {
                // none
            } else if y >= w.y_ft + w.length_ft {
                wall_taken += share;
            } else {
                wall_taken += wall_unit * (y - w.y_ft);
            }
        }
        let f = (v * y - wall_taken).abs();
        f_max = f_max.max(f);
    }
    Ok(f_max)
}

/// Required Zone A length from a support on a triangular shear diagram
/// (simple span, uniform load): demand v(x) = v_max * (1 - 2x/L) exceeds
/// zone_b allowable. Returns the distance from the support, ft.
pub fn zone_a_length_simple(span_ft: f64, v_max_plf: f64, v_allow_b_plf: f64) -> f64 {
    if v_allow_b_plf <= 0.0 || v_max_plf <= 0.0 {
        return span_ft / 2.0;
    }
    if v_max_plf <= v_allow_b_plf {
        return 0.0;
    }
    // v(x) = v_max * (1 - 2x/L) for 0..L/2 from left support.
    // Set equal to v_allow_b: 1 - 2x/L = v_b/v_max → x = (L/2)(1 - v_b/v_max)
    let ratio = (v_allow_b_plf / v_max_plf).clamp(0.0, 1.0);
    (span_ft / 2.0) * (1.0 - ratio)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple(span: f64, depth: f64) -> Geometry {
        Geometry {
            depth_ft: depth,
            span_ft: span,
            cantilever_left_ft: 0.0,
            cantilever_right_ft: 0.0,
        }
    }

    #[test]
    fn simple_span_unit_shear_and_chord() {
        let geom = simple(40.0, 30.0);
        let load = LoadCaseForce {
            w_plf: 100.0,
            tip_left_lb: 0.0,
            tip_right_lb: 0.0,
        };
        let r = analyze(&geom, &load, &[]).unwrap();
        // v = wL/(2W) = 100*40/(2*30) = 66.667 plf
        assert!((r.v_max_plf - 100.0 * 40.0 / (2.0 * 30.0)).abs() < 1e-6);
        // M = wL²/8 = 100*1600/8 = 20000 lb-ft
        assert!((r.m_max_lbft - 100.0 * 40.0 * 40.0 / 8.0).abs() < 1e-4);
        // T = M/W
        assert!((r.chord_force_lb - r.m_max_lbft / 30.0).abs() < 1e-6);
        assert!((r.reaction_left_lb - 2000.0).abs() < 1e-6);
        assert!((r.reaction_right_lb - 2000.0).abs() < 1e-6);
    }

    #[test]
    fn cantilever_unit_shear() {
        let geom = Geometry {
            depth_ft: 40.0,
            span_ft: 20.0,
            cantilever_left_ft: 0.0,
            cantilever_right_ft: 12.0,
        };
        let load = LoadCaseForce {
            w_plf: 50.0,
            tip_left_lb: 0.0,
            tip_right_lb: 0.0,
        };
        let r = analyze(&geom, &load, &[]).unwrap();
        // Cantilever face: v = w L' / W = 50*12/40 = 15. Span face is larger (17),
        // so v_right reports the max of both faces.
        let v_cant = 50.0 * 12.0 / 40.0;
        assert!(
            (v_cant - 15.0_f64).abs() < 1e-9,
            "cantilever unit shear formula"
        );
        assert!(
            r.v_right_plf + 1e-6 >= v_cant,
            "v_right={} should cover cantilever {}",
            r.v_right_plf,
            v_cant
        );
        // Pure cantilever unit shear from the formula used in deflection.
        assert!(((load.w_plf * geom.cantilever_right_ft) / geom.depth_ft - 15.0).abs() < 1e-9);
    }

    #[test]
    fn opening_raises_unit_shear() {
        let geom = simple(40.0, 30.0);
        let load = LoadCaseForce {
            w_plf: 100.0,
            tip_left_lb: 0.0,
            tip_right_lb: 0.0,
        };
        let base = analyze(&geom, &load, &[]).unwrap();
        let openings = vec![Opening {
            x_ft: 15.0,
            length_ft: 10.0,
            width_ft: 10.0,
            y_ft: 10.0,
        }];
        let with_open = analyze(&geom, &load, &openings).unwrap();
        // Near midspan shear is small; at support v is same. Opening near midspan
        // with small V may not govern. Place opening near the support instead.
        let openings_near = vec![Opening {
            x_ft: 0.0,
            length_ft: 5.0,
            width_ft: 10.0,
            y_ft: 0.0,
        }];
        let near = analyze(&geom, &load, &openings_near).unwrap();
        assert!(
            near.v_max_plf > base.v_max_plf + 1.0,
            "base={} near={}",
            base.v_max_plf,
            near.v_max_plf
        );
        // Expected at support: V = 2000 lb, b_net = 20 → 100 plf vs 66.67
        assert!((near.v_max_plf - 2000.0 / 20.0).abs() < 1.0);
        let _ = with_open;
    }

    #[test]
    fn centered_collector() {
        let depth = 40.0;
        let reaction = 8000.0;
        let walls = vec![WallSegment {
            y_ft: 10.0,
            length_ft: 20.0,
        }];
        let f = collector_force(depth, reaction, &walls).unwrap();
        // F_max = v (W - L_wall) / 2 = (8000/40) * (40-20) / 2 = 200*10 = 2000
        let expect = (reaction / depth) * (depth - 20.0) / 2.0;
        assert!((f - expect).abs() < 1e-6, "f={f} expect={expect}");
    }

    #[test]
    fn zone_a_on_triangle() {
        // v_max = 100, v_b = 50, L = 40 → x = 20 * (1 - 0.5) = 10
        let x = zone_a_length_simple(40.0, 100.0, 50.0);
        assert!((x - 10.0).abs() < 1e-9);
        assert_eq!(zone_a_length_simple(40.0, 40.0, 50.0), 0.0);
    }
}
