//! [`Profile`]: a cross-section as distance fields, with its measurements.

use ses_shapes::{Outline, Section};
use ses_units::Length;
use ses_view::{Pocket, Prim, Section2};

/// 1 - pi/4: what a rounded corner takes off (or a fillet adds), over r².
const CORNER: f64 = 1.0 - std::f64::consts::FRAC_PI_4;

/// A cross-section ready to draw and measure.
#[derive(Clone, Debug, PartialEq)]
pub enum Profile {
    /// A library shape, centred on its own box.
    Section(Section2),
    /// A closed outline someone drew.
    Polygon(Vec<[Length; 2]>),
}

/// One distance field that bounds a solid, for people to read.
#[derive(Clone, Debug, PartialEq)]
pub struct SdfEdge {
    pub name: &'static str,
    pub math: &'static str,
}

/// Area (in²), centroid (in, in the profile's own axes) and inertia about
/// the centroid (in⁴).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measure {
    pub area: f64,
    pub centroid: [f64; 2],
    /// About the horizontal axis (depth up): the strong axis of a W.
    pub ix: f64,
    pub iy: f64,
}

/// The fillet of a rolled shape. The library's table has no radius, so it
/// is the one that brings the area to the published area.
pub fn fillet(s: &Section) -> f64 {
    let (sharp, corners, most) = match s.outline {
        Outline::I { d, bf, tw, tf } => (
            2.0 * bf * tf + (d - 2.0 * tf) * tw,
            4.0,
            ((bf - tw) / 2.0).min(d / 2.0 - tf),
        ),
        Outline::Channel { d, bf, tw, tf } => (
            2.0 * bf * tf + (d - 2.0 * tf) * tw,
            2.0,
            (bf - tw).min(d / 2.0 - tf),
        ),
        Outline::Angle { d, b, t } => (b * t + (d - t) * t, 1.0, (b - t).min(d - t)),
        _ => return 0.0,
    };
    ((s.props.area - sharp).max(0.0) / (corners * CORNER))
        .sqrt()
        .min(most.max(0.0))
}

impl Profile {
    /// The library shape `name` (`W10x22`, `HSS6x6x1/4`, `2x10`).
    pub fn named(name: &str) -> Option<Profile> {
        ses_shapes::find(name).map(|s| Profile::of(&s))
    }

    /// Any AISC shape (or lumber) as one rounded box less one pocket.
    pub fn of(s: &Section) -> Profile {
        let l = Length::from_in_f64;
        let r = fillet(s);
        let (w, d) = s.outline.size();
        let half = [l(w / 2.0), l(d / 2.0)];
        // A pocket from `lo` to `hi`, measured from the section's centre.
        let pocket = |lo: [f64; 2], hi: [f64; 2], r: f64| {
            Some(Pocket {
                at: [l((lo[0] + hi[0]) / 2.0), l((lo[1] + hi[1]) / 2.0)],
                half: [l((hi[0] - lo[0]) / 2.0), l((hi[1] - lo[1]) / 2.0)],
                round: l(r),
            })
        };
        // Open sides run a whole width past the outside, so their far wall
        // is never the nearest one.
        let (round, pocket, mirror) = match s.outline {
            Outline::I { d, bf, tw, tf } => {
                let y = d / 2.0 - tf;
                (0.0, pocket([tw / 2.0, -y], [bf * 1.5, y], r), true)
            }
            Outline::Channel { d, bf, tw, tf } => {
                let y = d / 2.0 - tf;
                (0.0, pocket([tw - bf / 2.0, -y], [bf * 1.5, y], r), false)
            }
            Outline::Angle { d, b, t } => (
                0.0,
                pocket([t - b / 2.0, t - d / 2.0], [b * 1.5, d * 1.5], r),
                false,
            ),
            // Corners 2t outside and t inside: within 0.4% of every
            // published HSS area.
            Outline::Tube { ht, b, t } => {
                let (x, y) = (b / 2.0 - t, ht / 2.0 - t);
                (2.0 * t, pocket([-x, -y], [x, y], t), false)
            }
            Outline::Round { od, t } => {
                let x = od / 2.0 - t;
                (od / 2.0, pocket([-x, -x], [x, x], x), false)
            }
            Outline::Rect { .. } => (0.0, None, false),
        };
        Profile::Section(Section2 {
            half,
            round: l(round).min(half[0]).min(half[1]),
            pocket,
            mirror,
        })
    }

    /// The primitive the window draws, pulled `depth` along z.
    pub fn prim(&self, depth: Length) -> Prim {
        match self {
            Profile::Section(s) => Prim::Section { section: *s, depth },
            Profile::Polygon(pts) => Prim::Extrusion {
                outer: pts.clone(),
                holes: Vec::new(),
                depth,
            },
        }
    }

    /// The distance fields that bound a solid of this profile. A point is
    /// inside when every one of them is negative.
    pub fn edges(&self) -> Vec<SdfEdge> {
        let e = |name, math| SdfEdge { name, math };
        let mut out = match self {
            Profile::Section(s) => {
                let mut v = if s.round == s.half[0] && s.half[0] == s.half[1] {
                    vec![e("outside", "√(x² + y²) − R")]
                } else {
                    vec![e("width", "|x| − b/2"), e("depth", "|y| − d/2")]
                };
                if s.pocket.is_some() {
                    v.push(e("pocket", "−pocket(x, y)"));
                }
                v
            }
            Profile::Polygon(_) => vec![e("outline", "outline(x, y)")],
        };
        out.push(e("length", "|z − L/2| − L/2"));
        out
    }

    /// Integrated exactly: every field here is made of straight lines and
    /// round corners.
    pub fn measure(&self) -> Measure {
        let mut m = Moments::default();
        match self {
            Profile::Polygon(pts) => m.polygon(pts),
            Profile::Section(s) => {
                let i = |a: Length| a.to_in_f64();
                let (x, y, r) = (i(s.half[0]), i(s.half[1]), i(s.round));
                m.rect(1.0, [-x, -y], [x, y]);
                for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    m.corner(-1.0, [sx * x, sy * y], [-sx, -sy], r);
                }
                if let Some(p) = &s.pocket {
                    let (cx, cy) = (i(p.at[0]), i(p.at[1]));
                    let (px, py, r) = (i(p.half[0]), i(p.half[1]), i(p.round));
                    let sides: &[f64] = if s.mirror { &[1.0, -1.0] } else { &[1.0] };
                    for side in sides {
                        let (a, b) = (side * (cx - px), side * (cx + px));
                        let lo = [a.min(b).max(-x), (cy - py).max(-y)];
                        let hi = [a.max(b).min(x), (cy + py).min(y)];
                        m.rect(-1.0, lo, hi);
                        // A fillet for each pocket corner inside the outside.
                        for (qx, dx) in [(a.min(b), 1.0), (a.max(b), -1.0)] {
                            for (qy, dy) in [(cy - py, 1.0), (cy + py, -1.0)] {
                                if qx.abs() < x && qy.abs() < y {
                                    m.corner(1.0, [qx, qy], [dx, dy], r);
                                }
                            }
                        }
                    }
                }
            }
        }
        m.done()
    }
}

/// Area and its moments about the axes.
#[derive(Default)]
struct Moments {
    a: f64,
    ax: f64,
    ay: f64,
    axx: f64,
    ayy: f64,
}

impl Moments {
    fn rect(&mut self, sign: f64, lo: [f64; 2], hi: [f64; 2]) {
        let (w, h) = ((hi[0] - lo[0]).max(0.0), (hi[1] - lo[1]).max(0.0));
        self.a += sign * w * h;
        self.ax += sign * h * (hi[0].powi(2) - lo[0].powi(2)) / 2.0;
        self.ay += sign * w * (hi[1].powi(2) - lo[1].powi(2)) / 2.0;
        self.axx += sign * h * (hi[0].powi(3) - lo[0].powi(3)) / 3.0;
        self.ayy += sign * w * (hi[1].powi(3) - lo[1].powi(3)) / 3.0;
    }

    /// The bit between a square corner at `at` and an arc of radius `r`
    /// touching both its sides; `dir` points from the corner into it.
    fn corner(&mut self, sign: f64, at: [f64; 2], dir: [f64; 2], r: f64) {
        use std::f64::consts::PI;
        let a = CORNER * r * r;
        let first = (5.0 / 6.0 - PI / 4.0) * r.powi(3);
        let second = (1.0 - 5.0 * PI / 16.0) * r.powi(4);
        let about = |c: f64, s: f64| (a * c + s * first, a * c * c + 2.0 * c * s * first + second);
        let (x1, x2) = about(at[0], dir[0]);
        let (y1, y2) = about(at[1], dir[1]);
        self.a += sign * a;
        self.ax += sign * x1;
        self.ay += sign * y1;
        self.axx += sign * x2;
        self.ayy += sign * y2;
    }

    fn polygon(&mut self, pts: &[[Length; 2]]) {
        let p = |i: usize| pts[i % pts.len()].map(Length::to_in_f64);
        for i in 0..pts.len() {
            let ([x0, y0], [x1, y1]) = (p(i), p(i + 1));
            let c = x0 * y1 - x1 * y0;
            self.a += c / 2.0;
            self.ax += c * (x0 + x1) / 6.0;
            self.ay += c * (y0 + y1) / 6.0;
            self.axx += c * (x0 * x0 + x0 * x1 + x1 * x1) / 12.0;
            self.ayy += c * (y0 * y0 + y0 * y1 + y1 * y1) / 12.0;
        }
        if self.a < 0.0 {
            // Drawn clockwise.
            for v in [&mut self.a, &mut self.ax, &mut self.ay, &mut self.axx, &mut self.ayy] {
                *v = -*v;
            }
        }
    }

    fn done(self) -> Measure {
        if self.a <= 0.0 {
            return Measure::default();
        }
        let c = [self.ax / self.a, self.ay / self.a];
        Measure {
            area: self.a,
            centroid: c,
            ix: self.ayy - self.a * c[1] * c[1],
            iy: self.axx - self.a * c[0] * c[0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_shapes::Family;

    fn off(a: f64, b: f64) -> f64 {
        (a / b - 1.0).abs()
    }

    #[test]
    fn a_w10x22_measures_as_published() {
        let p = Profile::named("W10x22").unwrap();
        let m = p.measure();
        assert!(off(m.area, 6.49) < 1e-3, "{m:?}");
        assert!(off(m.ix, 118.0) < 0.01, "{m:?}");
        assert!(off(m.iy, 11.4) < 0.01, "{m:?}");
        let names: Vec<_> = p.edges().iter().map(|e| e.name).collect();
        assert_eq!(names, ["width", "depth", "pocket", "length"]);
    }

    /// Every steel shape in the library, against its published row.
    #[test]
    fn every_aisc_shape_measures_as_published() {
        for s in ses_shapes::steel() {
            let m = Profile::of(s).measure();
            // Pipe areas are published from a different wall than the one
            // the table gives, by up to 3.4%.
            let area = if s.family == Family::Pipe { 0.035 } else { 0.0075 };
            assert!(off(m.area, s.props.area) < area, "{} area {m:?} {:?}", s.name, s.props);
            let ix = if s.family == Family::Pipe { 0.045 } else { 0.03 };
            assert!(off(m.ix, s.props.ix) < ix, "{} Ix {m:?} {:?}", s.name, s.props);
            // S, C and MC flanges taper; ours are flat, so their weak axis
            // is not the published one.
            if !matches!(s.family, Family::S | Family::C | Family::MC) {
                assert!(off(m.iy, s.props.iy) < ix, "{} Iy {m:?} {:?}", s.name, s.props);
            }
        }
    }

    /// The field the window draws and the exact integral agree.
    #[test]
    fn the_field_and_the_integral_are_one_shape() {
        for name in ["W10x22", "C10x15.3", "L4x4x1/2", "HSS6x4x1/4", "Pipe4STD", "2x10"] {
            let p = Profile::named(name).unwrap();
            let Profile::Section(s) = &p else { panic!() };
            let (w, d) = (s.half[0].to_in_f64(), s.half[1].to_in_f64());
            let q = Length::inches(1).quanta() as f64;
            let n = 1200;
            let (mut a, mut ax) = (0, 0.0);
            for i in 0..n {
                for j in 0..n {
                    let x = (-1.0 + (2 * i + 1) as f64 / n as f64) * w;
                    let y = (-1.0 + (2 * j + 1) as f64 / n as f64) * d;
                    if s.distance(x * q, y * q) < 0.0 {
                        a += 1;
                        ax += x;
                    }
                }
            }
            let cell = 4.0 * w * d / (n * n) as f64;
            let m = p.measure();
            assert!(off(a as f64 * cell, m.area) < 0.01, "{name}: {} {m:?}", a as f64 * cell);
            assert!((ax / a as f64 - m.centroid[0]).abs() < 0.01, "{name} {m:?}");
        }
    }

    #[test]
    fn a_drawn_outline_measures_either_way_round() {
        let i = Length::inches;
        let mut pts = vec![[i(0), i(0)], [i(4), i(0)], [i(4), i(6)], [i(0), i(6)]];
        let m = Profile::Polygon(pts.clone()).measure();
        assert!(off(m.area, 24.0) < 1e-12 && off(m.ix, 72.0) < 1e-12 && off(m.iy, 32.0) < 1e-12);
        assert_eq!(m.centroid, [2.0, 3.0]);
        pts.reverse();
        assert!(off(Profile::Polygon(pts).measure().ix, 72.0) < 1e-12);
    }
}
