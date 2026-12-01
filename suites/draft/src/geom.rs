//! Small 3D vector helpers. Points and directions are plain `[f64; 3]` so
//! they serialize as `[x, y, z]` and need no extra dependency.

use serde::{Deserialize, Serialize};

pub type V3 = [f64; 3];
pub type V2 = [f64; 2];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn normalize(a: V3) -> V3 {
    let l = len(a);
    if l < 1e-12 {
        [0.0, 0.0, 0.0]
    } else {
        scale(a, 1.0 / l)
    }
}
pub fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, scale(sub(b, a), t))
}

/// A local coordinate system: `u`, `v` span a sketch plane through
/// `origin`, `n` is the direction a profile is extruded in. All three are
/// unit length and mutually perpendicular.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub n: V3,
}

impl Frame {
    pub fn to_local(&self, p: V3) -> V3 {
        let d = sub(p, self.origin);
        [dot(d, self.u), dot(d, self.v), dot(d, self.n)]
    }
    pub fn to_world(&self, l: V3) -> V3 {
        add(
            self.origin,
            add(
                add(scale(self.u, l[0]), scale(self.v, l[1])),
                scale(self.n, l[2]),
            ),
        )
    }
}

/// Axis-aligned bounding box.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: V3,
    pub max: V3,
}

impl Aabb {
    pub const EMPTY: Aabb = Aabb {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };

    pub fn of_points(pts: impl IntoIterator<Item = V3>) -> Aabb {
        let mut b = Aabb::EMPTY;
        for p in pts {
            b = b.with(p);
        }
        b
    }
    pub fn with(mut self, p: V3) -> Aabb {
        for i in 0..3 {
            self.min[i] = self.min[i].min(p[i]);
            self.max[i] = self.max[i].max(p[i]);
        }
        self
    }
    pub fn union(self, o: Aabb) -> Aabb {
        self.with(o.min).with(o.max)
    }
    pub fn intersect(self, o: Aabb) -> Aabb {
        let mut b = self;
        for i in 0..3 {
            b.min[i] = self.min[i].max(o.min[i]);
            b.max[i] = self.max[i].min(o.max[i]);
        }
        b
    }
    pub fn is_empty(&self) -> bool {
        (0..3).any(|i| self.min[i] > self.max[i])
    }
    pub fn expand(self, r: f64) -> Aabb {
        Aabb {
            min: sub(self.min, [r; 3]),
            max: add(self.max, [r; 3]),
        }
    }
    pub fn size(&self) -> V3 {
        sub(self.max, self.min)
    }
    pub fn center(&self) -> V3 {
        scale(add(self.min, self.max), 0.5)
    }
    pub fn contains(&self, p: V3) -> bool {
        (0..3).all(|i| p[i] >= self.min[i] && p[i] <= self.max[i])
    }
    pub fn surface_area(&self) -> f64 {
        let s = self.size();
        2.0 * (s[0] * s[1] + s[1] * s[2] + s[2] * s[0])
    }
}

/// Symmetric 3x3 eigen decomposition (Jacobi). Returns eigenvalues sorted
/// largest first with their unit eigenvectors.
pub fn eigen_sym(m: [[f64; 3]; 3]) -> ([f64; 3], [V3; 3]) {
    let mut a = m;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..50 {
        let (mut p, mut q, mut big) = (0, 1, 0.0);
        for i in 0..3 {
            for j in i + 1..3 {
                if a[i][j].abs() > big {
                    big = a[i][j].abs();
                    p = i;
                    q = j;
                }
            }
        }
        if big < 1e-15 {
            break;
        }
        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let t = if theta == 0.0 { 1.0 } else { t };
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;
        let mut b = a;
        for k in 0..3 {
            b[k][p] = c * a[k][p] - s * a[k][q];
            b[k][q] = s * a[k][p] + c * a[k][q];
        }
        let b2 = b;
        for k in 0..3 {
            b[p][k] = c * b2[p][k] - s * b2[q][k];
            b[q][k] = s * b2[p][k] + c * b2[q][k];
        }
        a = b;
        for row in v.iter_mut() {
            let (x, y) = (row[p], row[q]);
            row[p] = c * x - s * y;
            row[q] = s * x + c * y;
        }
    }
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&i, &j| {
        a[j][j]
            .partial_cmp(&a[i][i])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let vals = [a[idx[0]][idx[0]], a[idx[1]][idx[1]], a[idx[2]][idx[2]]];
    let vecs = idx.map(|i| normalize([v[0][i], v[1][i], v[2][i]]));
    (vals, vecs)
}

/// Mean and principal axes of a set of points.
pub fn pca(pts: &[V3]) -> (V3, [f64; 3], [V3; 3]) {
    let n = pts.len().max(1) as f64;
    let mut c = [0.0; 3];
    for p in pts {
        c = add(c, *p);
    }
    c = scale(c, 1.0 / n);
    let mut m = [[0.0; 3]; 3];
    for p in pts {
        let d = sub(*p, c);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += d[i] * d[j] / n;
            }
        }
    }
    let (vals, vecs) = eigen_sym(m);
    (c, vals, vecs)
}

/// Deterministic random numbers (SplitMix64), so a cloud sampled twice is
/// the same cloud: tests and stored embeddings stay stable.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}
