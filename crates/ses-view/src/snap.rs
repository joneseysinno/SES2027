//! Snapping proposes relationships. A click never makes a coordinate: it
//! proposes "offset 2'-0" from P3 top", and only that is saved.

use serde::{Deserialize, Serialize};
use ses_units::{Format, Length};

use crate::camera::Camera;
use crate::grid::Grid;
use crate::lvec::LVec3;

/// A named face of a part: the graph id of the part and the face's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FaceRef {
    pub part: u64,
    pub face: u16,
}

/// What accepting a snap would create.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Proposal {
    /// Face on face.
    Coincident { a: FaceRef, b: FaceRef },
    /// Face to face at a distance.
    Offset { from: FaceRef, by: Length },
    /// Offsets from the grid's reference along its two directions (a grid
    /// line or crossing). `reference` is `None` when the grid faces the
    /// screen with nothing picked: then it places nothing on its own.
    GridOffset {
        reference: Option<FaceRef>,
        u: Length,
        v: Length,
    },
    /// Axis to axis.
    AlignedAxis { a: FaceRef, b: FaceRef },
    /// Centred between two faces.
    CentredBetween { a: FaceRef, b: FaceRef },
}

/// Kinds in priority order: a point beats an edge beats a face beats the
/// grid, whatever the pixel distances.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SnapKind {
    Point,
    Axis,
    Edge,
    Face,
    GridCrossing,
    GridLine,
    Inferred,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub kind: SnapKind,
    /// Where it is on screen.
    pub px: (f64, f64),
    pub proposal: Proposal,
    /// The chip beside the cursor: "Offset 2'-0" from grid zero".
    pub label: String,
}

/// Snap reach in pixels.
pub const RADIUS_PX: f64 = 10.0;

/// Candidates within reach of the cursor, best first: by kind, then by
/// pixel distance. Tab cycles through the list.
pub fn rank(cursor: (f64, f64), candidates: Vec<Candidate>) -> Vec<Candidate> {
    let dist = |c: &Candidate| ((c.px.0 - cursor.0).powi(2) + (c.px.1 - cursor.1).powi(2)).sqrt();
    let mut near: Vec<_> = candidates
        .into_iter()
        .filter(|c| dist(c) <= RADIUS_PX)
        .collect();
    near.sort_by(|a, b| a.kind.cmp(&b.kind).then(dist(a).total_cmp(&dist(b))));
    near
}

/// Grid candidates near the cursor at the visible `step`: the nearest
/// crossing and the nearest line each way.
pub fn grid_candidates(
    grid: &Grid,
    cam: &Camera,
    cursor: (f64, f64),
    step: Length,
    format: Format,
) -> Vec<Candidate> {
    let Some(at) = grid.hit(cam, cursor) else {
        return Vec::new();
    };
    let (su, sv) = (at.u.round_to(step), at.v.round_to(step));
    let plane = &grid.plane;
    let screen = |u: Length, v: Length| {
        let p =
            plane.zero + LVec3::from_q(plane.u * u.quanta() as f64 + plane.v * v.quanta() as f64);
        cam.project(p)
    };
    let reference = plane.reference;
    let name = if reference.is_some() {
        "the picked face"
    } else {
        "grid zero"
    };
    let mut out = Vec::new();
    let mut push = |kind, u: Length, v: Length, label: String| {
        if let Some(px) = screen(u, v) {
            out.push(Candidate {
                kind,
                px,
                proposal: Proposal::GridOffset { reference, u, v },
                label,
            });
        }
    };
    push(
        SnapKind::GridCrossing,
        su,
        sv,
        format!(
            "Offset {}, {} from {name}",
            format.format(su),
            format.format(sv)
        ),
    );
    push(
        SnapKind::GridLine,
        su,
        at.v,
        format!("Offset {} from {name}", format.format(su)),
    );
    push(
        SnapKind::GridLine,
        at.u,
        sv,
        format!("Offset {} from {name}", format.format(sv)),
    );
    out
}

/// Dragging away from a face: an offset rounded to the current step.
pub fn offset_from(
    face: FaceRef,
    dragged: Length,
    step: Length,
    format: Format,
) -> (Proposal, String) {
    let by = dragged.round_to(step);
    (
        Proposal::Offset { from: face, by },
        format!("Offset {}", format.format(by)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Projection;
    use crate::grid::WorkPlane;
    use glam::DVec3;
    use ses_units::System;

    #[test]
    fn grid_snap_proposes_an_offset_not_a_coordinate() {
        let eye = LVec3::new(Length::ZERO, Length::ZERO, Length::feet(10));
        let p = Projection::Ortho {
            height: Length::feet(8).quanta() as f64,
        };
        let cam = Camera::looking_at(eye, LVec3::ZERO, DVec3::Y, p, (1000.0, 800.0));
        let face = FaceRef { part: 3, face: 4 };
        let grid = Grid::new(
            WorkPlane::new(LVec3::ZERO, DVec3::X, DVec3::Y, Some(face)),
            System::Imperial,
        );
        // 1 px = 0.01 ft; cursor 2 px off the 2'-0" crossing (200 px right, 200 up).
        let cursor = (500.0 + 200.0 + 2.0, 400.0 - 200.0);
        let fmt = Format::default_for(System::Imperial);
        let ranked = rank(
            cursor,
            grid_candidates(&grid, &cam, cursor, Length::feet(2), fmt),
        );
        let best = &ranked[0];
        assert_eq!(best.kind, SnapKind::GridCrossing);
        assert_eq!(
            best.proposal,
            Proposal::GridOffset {
                reference: Some(face),
                u: Length::feet(2),
                v: Length::feet(2)
            }
        );
        assert_eq!(best.label, "Offset 2'-0\", 2'-0\" from the picked face");
    }

    #[test]
    fn points_outrank_closer_faces() {
        let f = FaceRef { part: 1, face: 0 };
        let p = Proposal::Offset {
            from: f,
            by: Length::ZERO,
        };
        let c = |kind, px| Candidate {
            kind,
            px,
            proposal: p,
            label: String::new(),
        };
        let ranked = rank(
            (0.0, 0.0),
            vec![
                c(SnapKind::Face, (1.0, 0.0)),
                c(SnapKind::Point, (8.0, 0.0)),
                c(SnapKind::Point, (30.0, 0.0)),
            ],
        );
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].kind, SnapKind::Point);
    }

    #[test]
    fn drag_offsets_round_to_the_step() {
        let f = FaceRef { part: 3, face: 0 };
        let (p, label) = offset_from(
            f,
            Length::ft_in(1, 11, 7, 8),
            Length::inch_fraction(1, 4),
            Format::default_for(System::Imperial),
        );
        assert_eq!(
            p,
            Proposal::Offset {
                from: f,
                by: Length::ft_in(2, 0, 0, 1)
            }
        );
        assert_eq!(label, "Offset 2'-0\"");
    }
}
