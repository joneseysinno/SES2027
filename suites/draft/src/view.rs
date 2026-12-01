//! Packing derived geometry for the screens: point clouds and sections,
//! sampled from the fields and encoded compactly. Nothing here is stored;
//! every byte can be rebuilt from the assembly.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::cloud;
use crate::dto::*;
use crate::geom::*;
use crate::model::{Assembly, ZoneKind};
use crate::relate::Relations;
use crate::slice::Slice;

/// Most points the view will send for one assembly.
pub const MAX_VIEW_POINTS: usize = 400_000;

/// Sample every part, bead and zone at `spacing` for the field view.
pub fn build_view(asm: &Assembly, revision: u32, spacing: f64, seed: u64) -> ViewDto {
    let b = asm.bounds();
    let reach = (0..3)
        .map(|i| b.min[i].abs().max(b.max[i].abs()))
        .fold(1.0, f64::max);
    // Keep every coordinate inside i16 with a little room.
    let quantum = (reach / 30_000.0).max(1e-4);
    let mut solids = Vec::new();
    let mut add_solid = |mark: &str,
                         kind: SolidKind,
                         role: &str,
                         shape: &crate::sdf::Shape,
                         step: f64,
                         seed: u64| {
        let c = cloud::sample(shape, step, seed);
        let mut pts = Vec::with_capacity(c.len() * 6);
        let mut nrm = Vec::with_capacity(c.len() * 3);
        for (p, n) in c.points.iter().zip(&c.normals) {
            for k in 0..3 {
                let q = (p[k] / quantum).round().clamp(-32767.0, 32767.0) as i16;
                pts.extend_from_slice(&q.to_le_bytes());
                nrm.push((n[k] * 127.0).round().clamp(-127.0, 127.0) as i8 as u8);
            }
        }
        solids.push(ViewSolid {
            mark: mark.into(),
            kind,
            role: role.into(),
            count: c.len(),
            points: STANDARD.encode(pts),
            normals: STANDARD.encode(nrm),
        });
    };
    for (i, p) in asm.parts.iter().enumerate() {
        add_solid(
            &p.mark,
            SolidKind::Part,
            &p.role,
            &p.shape,
            spacing,
            seed ^ i as u64,
        );
    }
    for (i, bd) in asm.beads.iter().enumerate() {
        // Beads are small; sample them finer so they read as beads.
        let step = (bd.leg * 0.5).clamp(spacing * 0.25, spacing);
        add_solid(
            &bd.mark,
            SolidKind::Bead,
            "fillet",
            &bd.shape(),
            step,
            seed ^ (1000 + i as u64),
        );
    }
    for (i, z) in asm.zones.iter().enumerate() {
        let role = match z.kind {
            ZoneKind::KeepOut => "keep_out",
            ZoneKind::Clear => "clear",
            ZoneKind::KeepIn => "keep_in",
        };
        add_solid(
            &z.mark,
            SolidKind::Zone,
            role,
            &z.shape,
            spacing,
            seed ^ (2000 + i as u64),
        );
    }
    ViewDto {
        revision,
        units: asm.units.clone(),
        spacing,
        quantum,
        min: b.min,
        max: b.max,
        solids,
    }
}

/// The spacing that keeps the view under [`MAX_VIEW_POINTS`]: points go as
/// area / spacing², so scale from the asked spacing.
pub fn view_spacing(asm: &Assembly, asked: f64) -> f64 {
    let area: f64 = asm
        .parts
        .iter()
        .map(|p| p.shape.bounds().surface_area())
        .sum::<f64>()
        .max(1e-9);
    let floor = (area / MAX_VIEW_POINTS as f64).sqrt();
    asked.max(floor)
}

pub fn encode_slice(s: &Slice, asm: &Assembly) -> SliceDto {
    let mut dist = Vec::with_capacity(s.dist.len() * 4);
    for d in &s.dist {
        dist.extend_from_slice(&d.to_le_bytes());
    }
    let mut owner = Vec::with_capacity(s.owner.len() * 2);
    for o in &s.owner {
        owner.extend_from_slice(&o.to_le_bytes());
    }
    let owners = asm
        .parts
        .iter()
        .map(|p| p.mark.clone())
        .chain(asm.beads.iter().map(|b| b.mark.clone()))
        .collect();
    SliceDto {
        name: s.name.clone(),
        origin: s.origin,
        u: s.u,
        v: s.v,
        step: s.step,
        nu: s.nu,
        nv: s.nv,
        dist: STANDARD.encode(dist),
        owner: STANDARD.encode(owner),
        owners,
    }
}

/// A stable key for each contact: `A|B`, then `A|B#2` ... when one pair
/// meets on more than one face.
pub fn joint_keys(rel: &Relations) -> Vec<String> {
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    rel.contacts
        .iter()
        .map(|c| {
            let base = format!("{}|{}", c.a, c.b);
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            if *n == 1 { base } else { format!("{base}#{n}") }
        })
        .collect()
}

/// Section sizes the server will compute in one go.
pub const MAX_SLICE_CELLS: usize = 400_000;

pub fn check_slice(r: &SliceRequest) -> Result<(), String> {
    let fin = |v: &[f64]| v.iter().all(|x| x.is_finite());
    if !(fin(&r.origin) && fin(&r.u) && fin(&r.v) && fin(&[r.width, r.height, r.step])) {
        return Err("The section has a bad number".into());
    }
    if !(r.step > 0.0 && r.width > 0.0 && r.height > 0.0) {
        return Err("A section needs a positive width, height and step".into());
    }
    let (lu, lv) = (len(r.u), len(r.v));
    if (lu - 1.0).abs() > 1e-6 || (lv - 1.0).abs() > 1e-6 || dot(r.u, r.v).abs() > 1e-6 {
        return Err("A section's u and v must be unit length and square to each other".into());
    }
    let cells = ((r.width / r.step).ceil() + 1.0) * ((r.height / r.step).ceil() + 1.0);
    if cells > MAX_SLICE_CELLS as f64 {
        return Err(format!(
            "That section is too fine ({cells:.0} cells, {MAX_SLICE_CELLS} at most): use a bigger step"
        ));
    }
    Ok(())
}
