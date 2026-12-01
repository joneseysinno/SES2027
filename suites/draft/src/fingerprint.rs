//! Fingerprints: fixed-length vectors that describe a part or a connection,
//! so similar things sit close together in a vector index (ruvector).
//!
//! Two kinds, both computed straight from the fields:
//!
//! * **Part** (`PART_DIM` numbers): a D2 shape distribution (how far apart
//!   random pairs of surface points are, as a histogram, scaled by the part's
//!   size) plus a few size and proportion terms. Plates with the same
//!   proportions land together whatever their position.
//! * **Connection** (`JOINT_DIM` numbers): both parts' distance values on a
//!   small grid laid out in the contact's own frame (along the joint,
//!   across it, through it). The grid is the joint's local SDF neighbourhood,
//!   so every 1/2" stiffener-to-web tee looks alike, and a lap joint looks
//!   nothing like it. This is the piece that lets an AI say "this joint is
//!   like the 14 you welded with a 5/16 fillet last time".

use crate::cloud::Cloud;
use crate::geom::*;
use crate::relate::{Contact, JointForm};
use crate::sdf::Shape;

pub const D2_BINS: usize = 24;
pub const PART_DIM: usize = D2_BINS + 8;
/// Grid points per axis in a connection fingerprint.
pub const GRID: usize = 4;
/// Two distance grids plus the joint's form and patch size.
pub const JOINT_DIM: usize = 2 * GRID * GRID * GRID + JOINT_EXTRA;
const JOINT_EXTRA: usize = 8;
/// Half-size of the connection grid, in model units.
pub const JOINT_REACH: f64 = 3.0;

pub fn part_vector(cloud: &Cloud, shape: &Shape, seed: u64) -> Vec<f32> {
    let pts = &cloud.points;
    let mut v = vec![0.0f32; PART_DIM];
    if pts.len() < 2 {
        return v;
    }
    let (_c, vals, _axes) = pca(pts);
    // Extents of a uniform slab are sqrt(12 * variance).
    let ext: Vec<f64> = vals.iter().map(|l| (12.0 * l.max(0.0)).sqrt()).collect();
    let size = ext[0].max(1e-9);
    let mut rng = Rng::new(seed);
    let pairs = 4000;
    let mut hist = [0u32; D2_BINS];
    for _ in 0..pairs {
        let a = pts[(rng.next_u64() % pts.len() as u64) as usize];
        let b = pts[(rng.next_u64() % pts.len() as u64) as usize];
        let t = (len(sub(a, b)) / (size * 1.2)).min(0.9999);
        hist[(t * D2_BINS as f64) as usize] += 1;
    }
    for (i, h) in hist.iter().enumerate() {
        v[i] = *h as f32 / pairs as f32;
    }
    let holes = match shape {
        Shape::Extrusion { holes, .. } => holes.len(),
        _ => 0,
    };
    let extra = [
        ext[1] / size,
        ext[2] / size,
        (size + 1.0).log10() / 3.0,
        (ext[1] + 1.0).log10() / 3.0,
        (ext[2] + 1.0).log10() / 2.0,
        (holes as f64 / 10.0).min(4.0),
        0.0,
        0.0,
    ];
    for (i, e) in extra.iter().enumerate() {
        v[D2_BINS + i] = *e as f32;
    }
    normalize_f32(&mut v);
    v
}

/// `a` and `b` are the contact's through member and stem (or the two lap
/// plates), in the contact's order.
pub fn joint_vector(contact: &Contact, a: &Shape, b: &Shape) -> Vec<f32> {
    let e3 = contact.normal;
    let mut e1 = contact.axis;
    e1 = normalize(sub(e1, scale(e3, dot(e1, e3))));
    let e2 = cross(e3, e1);
    let mut v = Vec::with_capacity(JOINT_DIM);
    for shape in [a, b] {
        let start = v.len();
        for i in 0..GRID {
            for j in 0..GRID {
                for k in 0..GRID {
                    let f = |n: usize| (n as f64 + 0.5) / GRID as f64 * 2.0 - 1.0;
                    let p = add(
                        contact.centroid,
                        add(
                            add(scale(e1, f(i) * JOINT_REACH), scale(e2, f(j) * JOINT_REACH)),
                            scale(e3, f(k) * JOINT_REACH),
                        ),
                    );
                    let d = shape.dist(p) / JOINT_REACH;
                    v.push(d.clamp(-1.0, 1.0) as f32);
                }
            }
        }
        // Centre and scale each grid so the shared "a flat plate is here"
        // signal does not swamp the detail that tells joints apart.
        let block = &mut v[start..];
        let mean = block.iter().sum::<f32>() / block.len() as f32;
        for x in block.iter_mut() {
            *x -= mean;
        }
        normalize_f32(block);
    }
    // The patch itself: which form, how long, how wide. Weighted so a
    // short stiffener tee and a full-length flange tee separate.
    let form = [
        JointForm::Lap,
        JointForm::Tee,
        JointForm::Butt,
        JointForm::Interference,
    ];
    for f in form {
        v.push(if contact.form == f { 0.5 } else { 0.0 });
    }
    v.push(((contact.length + 1.0).log10() * 0.6) as f32);
    v.push(((contact.width + 1.0).log10() * 0.6) as f32);
    v.push(0.0);
    v.push(0.0);
    normalize_f32(&mut v);
    v
}

pub fn normalize_f32(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        for x in v.iter_mut() {
            *x /= n;
        }
    }
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa == 0.0 || bb == 0.0 {
        0.0
    } else {
        ab / (aa.sqrt() * bb.sqrt())
    }
}
