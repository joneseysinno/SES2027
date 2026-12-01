//! Point clouds sampled from fields.
//!
//! A cloud is not stored geometry; it is a *view* of a field at a chosen
//! density, regenerated whenever the field changes. That makes clouds cheap
//! to throw away and safe to feed to learning code: every point carries the
//! field's normal, and the same field and seed always give the same points.
//!
//! Sampling: scatter candidates through the shape's box, pull each onto the
//! surface along the gradient (`Shape::project`), then keep one point per
//! `spacing`-sized voxel so density is even no matter how the candidates
//! fell.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::geom::*;
use crate::sdf::Shape;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Cloud {
    pub spacing: f64,
    pub points: Vec<V3>,
    /// Unit outward normals, one per point.
    pub normals: Vec<V3>,
}

impl Cloud {
    pub fn len(&self) -> usize {
        self.points.len()
    }
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

/// Sample the whole surface of `shape`.
pub fn sample(shape: &Shape, spacing: f64, seed: u64) -> Cloud {
    sample_in(shape, shape.bounds(), spacing, seed)
}

/// Sample only the part of the surface inside `region` (plus one spacing),
/// e.g. where two parts' boxes overlap.
pub fn sample_in(shape: &Shape, region: Aabb, spacing: f64, seed: u64) -> Cloud {
    let mut out = Cloud {
        spacing,
        ..Cloud::default()
    };
    let region = region
        .intersect(shape.bounds().expand(spacing))
        .expand(spacing * 0.5);
    if region.is_empty() || spacing <= 0.0 {
        return out;
    }
    let size = region.size();
    let area = region.surface_area().max(spacing * spacing);
    let candidates = ((area / (spacing * spacing)) * 3.0).clamp(64.0, 4.0e6) as usize;
    let keep = region.expand(spacing);
    let tol = (spacing * 1e-3).max(1e-6);
    let mut rng = Rng::new(seed);
    let mut seen = HashSet::new();
    for _ in 0..candidates {
        let p = [
            region.min[0] + rng.f64() * size[0],
            region.min[1] + rng.f64() * size[1],
            region.min[2] + rng.f64() * size[2],
        ];
        let Some(q) = shape.project(p, tol) else {
            continue;
        };
        if !keep.contains(q) {
            continue;
        }
        let key = (
            (q[0] / spacing).floor() as i64,
            (q[1] / spacing).floor() as i64,
            (q[2] / spacing).floor() as i64,
        );
        if seen.insert(key) {
            out.points.push(q);
            out.normals.push(normalize(shape.grad(q)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sphere_cloud_is_on_the_surface_and_even() {
        let s = Shape::Sphere {
            c: [0.0; 3],
            r: 5.0,
        };
        let c = sample(&s, 0.5, 7);
        assert!(c.len() > 800, "{}", c.len());
        for (p, n) in c.points.iter().zip(&c.normals) {
            assert!(s.dist(*p).abs() < 1e-3);
            assert!((dot(*n, normalize(*p)) - 1.0).abs() < 1e-3);
        }
        // Same seed, same cloud.
        assert_eq!(sample(&s, 0.5, 7).points, c.points);
    }
}
