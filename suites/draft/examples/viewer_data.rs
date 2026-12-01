//! Writes the data the drafting viewer draws: clouds, relations, joint
//! neighbours, two field slices. `cargo run -p suite-draft --example
//! viewer_data -- out.json`
use base64::Engine;
use serde_json::json;
use suite_draft::fingerprint;
use suite_draft::index::{MemoryIndex, ShapeIndex};
use suite_draft::relate::{self, Options};
use suite_draft::{cloud, slice, starters};

fn pack(points: &[[f64; 3]]) -> String {
    // 1/50 in resolution in i16: plenty for a view.
    let mut bytes = Vec::with_capacity(points.len() * 6);
    for p in points {
        for c in p {
            bytes.extend_from_slice(&((c * 50.0).round() as i16).to_le_bytes());
        }
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or("viewer.json".into());
    let asm = starters::spreader_bar_100t();
    let opt = Options::default();
    let t = std::time::Instant::now();
    let rel = relate::relate(&asm, &opt);
    eprintln!("relations in {:?}", t.elapsed());

    let parts_index = MemoryIndex::default();
    let mut parts = Vec::new();
    for (i, p) in asm.parts.iter().enumerate() {
        let spacing = if p.role == "web" { 1.0 } else { 0.6 };
        let c = cloud::sample(&p.shape, spacing, i as u64 + 1);
        parts_index.upsert(&p.mark, "part", fingerprint::part_vector(&c, &p.shape, 1));
        let b = p.shape.bounds();
        let (thk, holes) = match &p.shape {
            suite_draft::sdf::Shape::Extrusion { depth, holes, .. } => (*depth, holes.len()),
            _ => (0.0, 0),
        };
        parts.push(json!({
            "mark": p.mark, "name": p.name, "role": p.role, "thickness": thk, "holes": holes,
            "bounds": [b.min, b.max], "count": c.len(), "points": pack(&c.points),
        }));
    }
    for (i, p) in asm.parts.iter().enumerate() {
        let c = cloud::sample(&p.shape, 0.75, 500 + i as u64);
        let v = fingerprint::part_vector(&c, &p.shape, 1);
        let hits: Vec<_> = parts_index
            .nearest("part", &v, 6)
            .into_iter()
            .filter(|h| h.key != p.mark)
            .take(4)
            .map(|h| json!([h.key, h.score]))
            .collect();
        parts[i]["similar"] = json!(hits);
    }
    let beads: Vec<_> = asm
        .beads
        .iter()
        .zip(&rel.beads)
        .map(|(b, l)| json!({"mark": b.mark, "leg": b.leg, "root": b.root, "parts": l.parts, "length": l.length}))
        .collect();

    let joints = MemoryIndex::default();
    let key = |c: &relate::Contact, i: usize| format!("{}|{}|{}", i, c.a, c.b);
    let vecs: Vec<Vec<f32>> = rel
        .contacts
        .iter()
        .map(|c| {
            fingerprint::joint_vector(
                c,
                &asm.part(&c.a).unwrap().shape,
                &asm.part(&c.b).unwrap().shape,
            )
        })
        .collect();
    for (i, c) in rel.contacts.iter().enumerate() {
        joints.upsert(&key(c, i), "joint", vecs[i].clone());
    }
    let contacts: Vec<_> = rel
        .contacts
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let near: Vec<_> = joints
                .nearest("joint", &vecs[i], 6)
                .into_iter()
                .filter(|h| h.key != key(c, i))
                .take(5)
                .map(|h| {
                    json!([
                        h.key.split('|').next().unwrap().parse::<usize>().unwrap(),
                        h.score
                    ])
                })
                .collect();
            // Thin the patch for drawing.
            let step = (c.patch.len() / 600).max(1);
            let patch: Vec<[f64; 3]> = c.patch.iter().step_by(step).copied().collect();
            json!({
                "a": c.a, "b": c.b, "form": c.form, "length": c.length, "width": c.width,
                "area": c.area, "centroid": c.centroid, "normal": c.normal, "axis": c.axis,
                "beads": c.beads, "weld_length": c.weld_length, "bores": c.bores,
                "patch": pack(&patch), "patch_count": patch.len(), "similar": near,
            })
        })
        .collect();

    let x_cut = asm.part("P5-N3").unwrap().shape.bounds().center()[0];
    let s1 = slice::slice(
        &asm,
        &format!("Cross-section at x = {x_cut:.2} (through stiffeners P5-N3 / P5-F3)"),
        [x_cut, -14.0, -2.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        28.0,
        24.0,
        0.1,
    );
    let s2 = slice::slice(
        &asm,
        "Elevation at the web mid-plane (y = 0)",
        [-190.0, 0.0, -4.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        380.0,
        62.0,
        0.5,
    );
    let s3 = slice::slice(
        &asm,
        "Lift lug detail, section at y = -1.6 (through cheek P2-N)",
        [-14.0, -1.6, 34.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        28.0,
        24.0,
        0.08,
    );
    let slices: Vec<_> = [s1, s2, s3]
        .iter()
        .map(|s| {
            let mut d = Vec::with_capacity(s.dist.len() * 2);
            for v in &s.dist {
                d.extend_from_slice(&((v * 1000.0).clamp(-32000.0, 32000.0) as i16).to_le_bytes());
            }
            let o: Vec<u8> = s.owner.iter().map(|x| *x as u8).collect();
            let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
            json!({"name": s.name, "origin": s.origin, "u": s.u, "v": s.v, "step": s.step,
                   "nu": s.nu, "nv": s.nv, "dist": b64(&d), "owner": b64(&o)})
        })
        .collect();
    let mut solids: Vec<String> = asm.parts.iter().map(|p| p.mark.clone()).collect();
    solids.extend(asm.beads.iter().map(|b| b.mark.clone()));
    let doc = json!({
        "name": asm.name, "units": asm.units, "datum": asm.datum, "source": asm.source,
        "bounds": asm.bounds(),
        "parts": parts, "beads": beads, "contacts": contacts, "bores": rel.bores,
        "zones": asm.zones, "zone_checks": rel.zones, "findings": rel.findings,
        "solids": solids, "slices": slices,
        "dims": {"part": fingerprint::PART_DIM, "joint": fingerprint::JOINT_DIM},
    });
    std::fs::write(&out, serde_json::to_string(&doc).unwrap()).unwrap();
    eprintln!("wrote {out} in {:?}", t.elapsed());
}
