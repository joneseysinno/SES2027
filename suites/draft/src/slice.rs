//! A planar section through the assembly's field: the distance to the
//! nearest solid at every grid point, and which solid it is. Drawn as a
//! heat map with contour lines, it shows what the SDF "sees": the zero
//! contour is the section outline, the other contours are offsets
//! (clearances) for free.

use serde::{Deserialize, Serialize};

use crate::geom::*;
use crate::model::Assembly;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Slice {
    pub name: String,
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub step: f64,
    pub nu: usize,
    pub nv: usize,
    /// Row-major (v rows of u samples), model units.
    pub dist: Vec<f32>,
    /// Index of the nearest solid: parts first, then beads.
    pub owner: Vec<u16>,
}

pub fn slice(
    asm: &Assembly,
    name: &str,
    origin: V3,
    u: V3,
    v: V3,
    width: f64,
    height: f64,
    step: f64,
) -> Slice {
    let nu = (width / step).ceil() as usize + 1;
    let nv = (height / step).ceil() as usize + 1;
    let mut solids: Vec<crate::sdf::Shape> = asm.parts.iter().map(|p| p.shape.clone()).collect();
    solids.extend(asm.beads.iter().map(|b| b.shape()));
    let boxes: Vec<Aabb> = solids.iter().map(|s| s.bounds()).collect();
    let mut dist = Vec::with_capacity(nu * nv);
    let mut owner = Vec::with_capacity(nu * nv);
    for j in 0..nv {
        for i in 0..nu {
            let p = add(
                origin,
                add(scale(u, i as f64 * step), scale(v, j as f64 * step)),
            );
            let mut best = (f64::INFINITY, 0usize);
            for (k, s) in solids.iter().enumerate() {
                // Cheap lower bound first: distance to the box.
                let b = boxes[k];
                let q = [
                    (b.min[0] - p[0]).max(p[0] - b.max[0]).max(0.0),
                    (b.min[1] - p[1]).max(p[1] - b.max[1]).max(0.0),
                    (b.min[2] - p[2]).max(p[2] - b.max[2]).max(0.0),
                ];
                if len(q) >= best.0 {
                    continue;
                }
                let d = s.dist(p);
                if d < best.0 {
                    best = (d, k);
                }
            }
            dist.push(best.0 as f32);
            owner.push(best.1 as u16);
        }
    }
    Slice {
        name: name.into(),
        origin,
        u,
        v,
        step,
        nu,
        nv,
        dist,
        owner,
    }
}
