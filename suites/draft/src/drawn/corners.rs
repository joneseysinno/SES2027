//! Where the straps and blocking go at the corners of a force-transfer
//! wall's openings (ADR 0165). The wall's shear wall sheet says which strap;
//! this lays it out. Inches in the wall's own frame: x along it, y across, z
//! up from its bottom. Nothing here is saved.

use super::hardware::{Part, Wall, say};

/// An opening: its two sides along the wall, its sill and its head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    pub x: [f64; 2],
    pub z: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strap {
    pub length: f64,
    pub width: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laid {
    pub straps: Vec<Part>,
    pub blocks: Vec<Part>,
    /// What does not fit, in words.
    pub wrong: Vec<String>,
}

const THICK: f64 = 0.06;

/// The blocking a strap this wide is nailed to: the edge of a 2x, or a 4x.
fn backing(width: f64) -> f64 {
    if width <= 1.5 { 1.5 } else { 3.5 }
}

/// A strap over each corner: half its length along the header above the
/// opening, and along the sill below it when there is wall there; and as far
/// into the wall beside it as its check says, `reach` (ADR 0168), its start
/// side and its end side. Blocking backs that part. `holes` are in order; `front`
/// is the face at y = 0, otherwise the straps are on the other one.
pub fn lay(holes: &[Hole], reach: &[[f64; 2]], strap: Strap, wall: &Wall, front: bool) -> Laid {
    let mut out = Laid::default();
    let [long, thick, tall] = wall.size;
    let (y0, y1) = if front { (-THICK, 0.0) } else { (thick, thick + THICK) };
    let (half, deep) = (strap.length / 2.0, backing(strap.width));
    let past = |k: usize| reach.get(k).copied().unwrap_or([half; 2]);
    for (k, h) in holes.iter().enumerate() {
        let name = if holes.len() > 1 { format!("Opening {}", k + 1) } else { "The opening".into() };
        let wide = h.x[1] - h.x[0];
        let before = h.x[0] - k.checked_sub(1).map_or(0.0, |p| holes[p].x[1]);
        let after = holes.get(k + 1).map_or(long, |n| n.x[0]) - h.x[1];
        let [from, to] = past(k);
        for (side, room, reach) in [("start", before, from), ("end", after, to)] {
            if reach > room + 0.01 {
                out.wrong.push(format!("{name}: the strap runs {} past the corner and the wall on its {side} side is {} wide", say(reach), say(room.max(0.0))));
            }
        }
        // Both as long as the wall between them is one strap across it; the
        // part in the wall is drawn with the opening before.
        let across = |room: f64, a: f64, b: f64| a >= room - 0.01 && b >= room - 0.01;
        let shared = k > 0 && across(before, past(k - 1)[1], from);
        if k + 1 < holes.len() && !across(after, to, past(k + 1)[0]) && after >= to && after < to + past(k + 1)[0] {
            out.wrong.push(format!("The wall between openings {} and {} is {} wide, so the straps from each side overlap", k + 1, k + 2, say(after)));
        }
        // Two would lie on each other: drawn as one across.
        let one = wide < strap.length;
        if one {
            out.wrong.push(format!("{name} is {} wide: too narrow for a strap at each corner; run one across it", say(wide)));
        }
        let (a, b) = (h.x[0] - if shared { 0.0 } else { from.min(before.max(0.0)) }, h.x[1] + to.min(after.max(0.0)));
        // Up into the wall above the head, down into the wall below the sill.
        let above = (tall - h.z[1] >= deep).then_some([h.z[1], h.z[1] + deep]);
        let below = (h.z[0] >= deep).then_some([h.z[0] - deep, h.z[0]]);
        for [z0, z1] in [above, below].into_iter().flatten() {
            let mid = (z0 + z1) / 2.0;
            let mut plate = |x0: f64, x1: f64| {
                out.straps.push(Part::Plate { lo: [x0, y0, mid - strap.width / 2.0], hi: [x1, y1, mid + strap.width / 2.0] });
            };
            if one {
                plate(a, b);
            } else {
                plate(a, h.x[0] + half);
                plate(h.x[1] - half, b);
            }
            for (x0, x1) in [(a, h.x[0]), (h.x[1], b)] {
                if x1 - x0 > 0.1 {
                    out.blocks.push(Part::Plate { lo: [x0, 0.0, z0], hi: [x1, wall.stud, z1] });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALL: Wall = Wall { size: [240.0, 5.9375, 109.125], stud: 5.5, plate: 1.5 };
    const MSTA36: Strap = Strap { length: 36.0, width: 1.25 };

    fn along(parts: &[Part]) -> Vec<[f64; 2]> {
        parts.iter().map(|p| match p { Part::Plate { lo, hi } => [lo[0], hi[0]], _ => panic!() }).collect()
    }

    #[test]
    fn a_window_has_one_at_each_corner_and_a_door_only_above() {
        let window = Hole { x: [84.0, 132.0], z: [36.0, 84.0] };
        let l = lay(&[window], &[], MSTA36, &WALL, false);
        assert!(l.wrong.is_empty(), "{:?}", l.wrong);
        assert_eq!(along(&l.straps), [[66.0, 102.0], [114.0, 150.0], [66.0, 102.0], [114.0, 150.0]]);
        assert_eq!(along(&l.blocks), [[66.0, 84.0], [132.0, 150.0], [66.0, 84.0], [132.0, 150.0]]);
        // On the far face, over the blocking just above the head.
        assert_eq!(l.straps[0], Part::Plate { lo: [66.0, 5.9375, 84.125], hi: [102.0, 5.9975, 85.375] });
        assert_eq!(l.blocks[2], Part::Plate { lo: [66.0, 0.0, 34.5], hi: [84.0, 5.5, 36.0] });
        let l = lay(&[Hole { z: [0.0, 84.0], ..window }], &[], MSTA36, &WALL, false);
        assert_eq!((l.straps.len(), l.blocks.len()), (2, 2));
        let l = lay(&[window], &[], MSTA36, &WALL, true);
        assert!(matches!(l.straps[0], Part::Plate { hi, .. } if hi[1] == 0.0));
        // No wall above or below is nothing to strap to.
        assert_eq!(lay(&[Hole { z: [0.0, 109.125], ..window }], &[], MSTA36, &WALL, false), Laid::default());
    }

    #[test]
    fn what_does_not_fit_is_said() {
        let at = |x: [f64; 2]| Hole { x, z: [36.0, 84.0] };
        let l = lay(&[at([12.0, 60.0])], &[], MSTA36, &WALL, false);
        assert!(l.wrong.len() == 1 && l.wrong[0].contains("start side is 1'"), "{:?}", l.wrong);
        assert_eq!(along(&l.blocks)[0], [0.0, 12.0]);
        // A narrow opening takes one strap across, above and below.
        let l = lay(&[at([84.0, 108.0])], &[], MSTA36, &WALL, false);
        assert!(l.wrong[0].contains("too narrow"), "{:?}", l.wrong);
        assert_eq!(along(&l.straps), [[66.0, 126.0], [66.0, 126.0]]);
        let l = lay(&[at([60.0, 100.0]), at([124.0, 164.0])], &[], MSTA36, &WALL, false);
        assert!(l.wrong.len() == 1 && l.wrong[0].contains("overlap"), "{:?}", l.wrong);
        // The check asks more of one side than of the other.
        let coil = Strap { length: 12.0, width: 1.25 };
        let l = lay(&[at([84.0, 132.0])], &[[14.0, 17.0]], coil, &WALL, false);
        assert!(l.wrong.is_empty() && along(&l.straps)[..2] == [[70.0, 90.0], [126.0, 149.0]] && along(&l.blocks)[..2] == [[70.0, 84.0], [132.0, 149.0]], "{l:?}");
        // One strap across the 24 in. between two windows.
        let l = lay(&[at([60.0, 100.0]), at([124.0, 164.0])], &[[20.0, 24.0], [24.0, 20.0]], coil, &WALL, false);
        assert!(l.wrong.is_empty() && along(&l.blocks) == [[40.0, 60.0], [100.0, 124.0], [40.0, 60.0], [100.0, 124.0], [164.0, 184.0], [164.0, 184.0]], "{l:?}");
        // A wide coil needs a 4x behind it.
        let l = lay(&[at([84.0, 132.0])], &[], Strap { length: 40.0, width: 3.0 }, &WALL, false);
        assert!(matches!(l.blocks[0], Part::Plate { lo, hi } if hi[2] - lo[2] == 3.5));
    }
}
