//! [`Field`]: a face as a place to draw on: how far a spot is from its
//! edges, the spots worth catching, and where the grid lies on it.

use glam::DVec2;
use ses_units::Length;
use ses_view::LVec3;

use crate::drawing::Plane;

fn q(l: Length) -> f64 {
    l.quanta() as f64
}

/// A face, its outline in its own axes (quanta).
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub plane: Plane,
    pub outline: Vec<[f64; 2]>,
}

/// A share of the way across a face, when the spot was caught there.
pub type Share = &'static str;

/// The shares worth catching: a middle, thirds and quarters.
pub(crate) const SHARES: [Caught; 5] = [
    Caught { share: (1, 2), name: "½" },
    Caught { share: (1, 3), name: "⅓" },
    Caught { share: (2, 3), name: "⅓" },
    Caught { share: (1, 4), name: "¼" },
    Caught { share: (3, 4), name: "¼" },
];

/// One of them: so many parts of so many, and its name from the nearer edge.
pub(crate) struct Caught {
    pub share: (u8, u8),
    name: Share,
}

impl Caught {
    fn way(&self) -> f64 {
        self.share.0 as f64 / self.share.1 as f64
    }
}

/// Across a face one way through a spot: from the edge behind it to the
/// edge ahead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub behind: f64,
    pub ahead: f64,
    /// Where the spot is, between them.
    pub at: f64,
}

impl Span {
    pub fn to_behind(&self) -> f64 {
        self.at - self.behind
    }
    pub fn to_ahead(&self) -> f64 {
        self.ahead - self.at
    }
    /// The share this spot is at, to the quantum.
    pub fn share(&self) -> Option<Share> {
        self.near_share().map(|c| c.name)
    }
    /// The same as parts of the way across.
    pub fn caught(&self) -> Option<(u8, u8)> {
        self.near_share().map(|c| c.share)
    }
    fn near_share(&self) -> Option<&'static Caught> {
        let size = self.ahead - self.behind;
        SHARES.iter().find(|c| (self.to_behind() - size * c.way()).abs() <= 1.0)
    }
    pub fn middle(&self) -> bool {
        self.share() == Some("½")
    }
}

impl Field {
    /// The box round the outline.
    pub fn bounds(&self) -> ([f64; 2], [f64; 2]) {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for p in &self.outline {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    /// The edges either side of `p` along axis `k`: None off the face.
    pub fn span(&self, p: [f64; 2], k: usize) -> Option<Span> {
        self.run(p, k).filter(|s| s.at >= s.behind - 1.0 && s.at <= s.ahead + 1.0)
    }

    /// The same, or the nearest run of the face when `p` is off it.
    pub fn run(&self, p: [f64; 2], k: usize) -> Option<Span> {
        let (o, n) = (1 - k, self.outline.len());
        let cross = |level: f64| -> Vec<f64> {
            (0..n)
                .filter_map(|i| {
                    let (a, b) = (self.outline[i], self.outline[(i + 1) % n]);
                    // Half open, so a corner is met once.
                    ((a[o] <= level) != (b[o] <= level))
                        .then(|| a[k] + (b[k] - a[k]) * (level - a[o]) / (b[o] - a[o]))
                })
                .collect()
        };
        // Along an edge there is nothing to cross: look just inside.
        let (lo, hi) = self.bounds();
        let level = p[o].clamp(lo[o] + 1.0, (hi[o] - 1.0).max(lo[o] + 1.0));
        let at = p[k];
        let mut met = cross(level);
        met.sort_by(f64::total_cmp);
        // Crossings pair up into the runs of the face.
        met.chunks_exact(2)
            .min_by(|a, b| {
                let off = |r: &[f64]| (r[0] - at).max(at - r[1]).max(0.0);
                off(a).total_cmp(&off(b))
            })
            .map(|r| Span { behind: r[0], ahead: r[1], at })
    }

    /// `x` along axis `k` through `p`, caught by an edge, a middle, a third
    /// or a quarter within `near`, else whole `step`s from the nearer edge.
    fn catch(&self, p: [f64; 2], k: usize, near: f64, step: f64) -> f64 {
        let Some(s) = self.span(p, k) else {
            return (p[k] / step).round() * step;
        };
        let size = s.ahead - s.behind;
        for edge in [s.behind, s.ahead] {
            if (s.at - edge).abs() < near {
                return edge;
            }
        }
        for f in SHARES.iter().map(Caught::way) {
            // Shares too close together on screen would catch everything.
            let crowded = f != 0.5 && size / 12.0 < near * 1.5;
            if !crowded && (s.to_behind() - size * f).abs() < near {
                return s.behind + size * f;
            }
        }
        self.stepped(p, k, step)
    }

    /// Whole `step`s from the nearer edge along `k`, or from the zero when
    /// `p` is off the face.
    pub fn stepped(&self, p: [f64; 2], k: usize, step: f64) -> f64 {
        let Some(s) = self.span(p, k) else {
            return (p[k] / step).round() * step;
        };
        if s.to_behind() <= s.to_ahead() {
            (s.behind + (s.to_behind() / step).round() * step).min(s.ahead)
        } else {
            (s.ahead - (s.to_ahead() / step).round() * step).max(s.behind)
        }
    }

    /// The spot `p` settles on. `held` axes stay as they are.
    pub fn settle(&self, p: [f64; 2], held: [bool; 2], near: f64, step: f64) -> [f64; 2] {
        let mut out = p;
        for k in 0..2 {
            if !held[k] {
                out[k] = self.catch(out, k, near, step).round();
            }
        }
        out
    }

    /// `p` moved so it is `dist` from the edge it is nearer to, along `k`.
    pub fn from_edge(&self, p: [f64; 2], k: usize, dist: f64) -> Option<[f64; 2]> {
        let s = self.span(p, k)?;
        if dist > s.ahead - s.behind {
            return None;
        }
        let mut out = p;
        out[k] = if s.to_behind() <= s.to_ahead() { s.behind + dist } else { s.ahead - dist };
        Some(out)
    }

    pub fn point(&self, p: [f64; 2]) -> LVec3 {
        self.plane.frame.pos + LVec3::from_q(self.plane.u() * p[0] + self.plane.v() * p[1])
    }

    /// The corner of the box round it nearest `p`: the grid's zero, so its
    /// lines read as distances from the edges.
    pub fn corner(&self, p: [f64; 2]) -> [f64; 2] {
        let (lo, hi) = self.bounds();
        [0, 1].map(|k| if p[k] - lo[k] <= hi[k] - p[k] { lo[k] } else { hi[k] })
    }

    pub fn contains(&self, p: [f64; 2]) -> bool {
        let n = self.outline.len();
        let p = DVec2::from(p);
        (0..n).fold(false, |inside, i| {
            let (a, b) = (DVec2::from(self.outline[i]), DVec2::from(self.outline[(i + 1) % n]));
            let crosses = (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y);
            inside != crosses
        })
    }

    /// A rectangle's corners from its box.
    pub fn rect(lo: [f64; 2], hi: [f64; 2]) -> Vec<[f64; 2]> {
        vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
    }

    pub fn drawn(pts: &[[Length; 2]], flip: f64) -> Vec<[f64; 2]> {
        pts.iter().map(|p| [q(p[0]), q(p[1]) * flip]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IN: f64 = 16256.0;

    fn face(pts: &[[f64; 2]]) -> Field {
        Field {
            plane: Plane::GROUND,
            outline: pts.iter().map(|p| [p[0] * IN, p[1] * IN]).collect(),
        }
    }
    fn settled(f: &Field, p: [f64; 2]) -> [f64; 2] {
        f.settle([p[0] * IN, p[1] * IN], [false; 2], 0.4 * IN, IN).map(|v| v / IN)
    }

    #[test]
    fn a_spot_settles_on_edges_middles_thirds_and_whole_steps_from_the_near_edge() {
        let f = face(&[[0.5, 0.0], [48.5, 0.0], [48.5, 24.0], [0.5, 24.0]]);
        assert_eq!(settled(&f, [24.8, 11.7]), [24.5, 12.0], "both middles");
        assert_eq!(settled(&f, [16.7, 0.2]), [16.5, 0.0], "a third, on the edge");
        assert_eq!(settled(&f, [5.9, 21.1]), [5.5, 21.0], "5 from the left, 3 from the top");
        let s = f.span([24.5 * IN, 5.0 * IN], 0).unwrap();
        assert!(s.middle());
        assert_eq!((s.to_behind() / IN, s.to_ahead() / IN), (24.0, 24.0));
    }

    #[test]
    fn an_l_shaped_face_is_measured_to_the_edge_really_there() {
        let f = face(&[[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [4.0, 4.0], [4.0, 10.0], [0.0, 10.0]]);
        let across = |x: f64, y: f64| f.span([x * IN, y * IN], 0).map(|s| s.ahead / IN);
        assert_eq!(across(1.0, 2.0), Some(10.0));
        assert_eq!(across(1.0, 8.0), Some(4.0));
        assert_eq!(across(7.0, 8.0), None, "off the face");
        assert_eq!(across(1.0, 0.0), Some(10.0), "along its bottom edge");
        assert_eq!(across(1.0, 10.0), Some(4.0), "along its top edge");
        assert!(f.contains([2.0 * IN, 8.0 * IN]) && !f.contains([7.0 * IN, 8.0 * IN]));
    }

    #[test]
    fn a_typed_distance_is_from_the_nearer_edge() {
        let f = face(&[[0.0, 0.0], [48.0, 0.0], [48.0, 24.0], [0.0, 24.0]]);
        let p = [40.0 * IN, 3.0 * IN];
        assert_eq!(f.from_edge(p, 0, 6.0 * IN), Some([42.0 * IN, 3.0 * IN]));
        assert_eq!(f.from_edge(p, 1, 6.0 * IN), Some([40.0 * IN, 6.0 * IN]));
        assert_eq!(f.from_edge(p, 1, 25.0 * IN), None);
        assert_eq!(f.corner(p), [48.0 * IN, 0.0]);
    }
}
