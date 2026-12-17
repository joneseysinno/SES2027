//! Handles on drawn things (ADR 0095): points in the window that can be
//! dragged on the thing's level. A thing drawn by a path (a box run along
//! its own x) has `start` and `end` (stretch along the run, the other end
//! stays) and `move` in its middle; a thing drawn by an outline has `move`
//! at its corner. Everything here is in quanta, in the model's frame for
//! the window and in the level's own frame for the place.

use ses_system::{Body, Pose, Thing};
use ses_units::Length;

/// One handle: its name and where it is, and the line it moves along
/// (`None`: anywhere on the level).
#[derive(Clone, Debug, PartialEq)]
pub struct Handle {
    pub name: &'static str,
    pub at: [f64; 3],
    pub along: Option<[f64; 3]>,
}

/// Where a dragged handle leaves the thing on its level: its corner, and
/// its new length when it was stretched.
#[derive(Clone, Debug, PartialEq)]
pub struct Dragged {
    pub at: [Length; 2],
    pub length: Option<Length>,
}

fn col(pose: &Pose, k: usize) -> [f64; 3] {
    pose.rot[k].map(|v| v as f64)
}

fn world(pose: &Pose, p: [f64; 3]) -> [f64; 3] {
    let (c0, c1, c2) = (col(pose, 0), col(pose, 1), col(pose, 2));
    [0, 1, 2].map(|i| pose.pos[i] as f64 + c0[i] * p[0] + c1[i] * p[1] + c2[i] * p[2])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A thing's handles, `body` and `pose` as solved.
pub fn handles(body: &Body, pose: &Pose) -> Vec<Handle> {
    match body {
        Body::Box { x, y, .. } => {
            let (l, half) = (x.quanta() as f64, y.quanta() as f64 / 2.0);
            let along = Some(col(pose, 0));
            vec![
                Handle {
                    name: "start",
                    at: world(pose, [0.0, half, 0.0]),
                    along,
                },
                Handle {
                    name: "move",
                    at: world(pose, [l / 2.0, half, 0.0]),
                    along: None,
                },
                Handle {
                    name: "end",
                    at: world(pose, [l, half, 0.0]),
                    along,
                },
            ]
        }
        Body::Prism { .. } => vec![Handle {
            name: "move",
            at: world(pose, [0.0, 0.0, 0.0]),
            along: None,
        }],
        Body::Section { .. } => Vec::new(),
    }
}

/// Drag handle `name` of thing `t` (its `body` and `pose` as solved, on
/// the level posed at `level`) to `to`, a point in the model's frame. The
/// point is taken on the level's plane (its height does not matter).
pub fn drag(
    t: &Thing,
    body: &Body,
    pose: &Pose,
    level: &Pose,
    name: &str,
    to: [f64; 3],
) -> Result<Dragged, String> {
    let place = t
        .place
        .as_ref()
        .ok_or_else(|| format!("{} is not placed on a level", t.name))?;
    if !to.iter().all(|v| v.is_finite()) {
        return Err("A handle goes to a point".into());
    }
    // Model frame to the level's own u, v.
    let (lu, lv) = (col(level, 0), col(level, 1));
    let uv = |w: [f64; 3]| {
        let d = [0, 1, 2].map(|i| w[i] - level.pos[i] as f64);
        [dot(d, lu), dot(d, lv)]
    };
    let dir = |d: [f64; 3]| [dot(d, lu), dot(d, lv)];
    let origin = uv(world(pose, [0.0; 3]));
    let target = uv(to);
    let new_origin;
    let mut length = None;
    match (body, name) {
        (Body::Box { x, y, .. }, "start" | "end" | "move") => {
            let ax = dir(col(pose, 0));
            let ay = dir(col(pose, 1));
            let (l, half) = (x.quanta() as f64, y.quanta() as f64 / 2.0);
            let start = [origin[0] + ay[0] * half, origin[1] + ay[1] * half];
            let end = [start[0] + ax[0] * l, start[1] + ax[1] * l];
            let along = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * ax[0] + (b[1] - a[1]) * ax[1];
            match name {
                "end" => {
                    length = Some(along(start, target));
                    new_origin = origin;
                }
                "start" => {
                    let l2 = along(target, end);
                    length = Some(l2);
                    new_origin = [
                        end[0] - ax[0] * l2 - ay[0] * half,
                        end[1] - ax[1] * l2 - ay[1] * half,
                    ];
                }
                _ => {
                    let mid = [start[0] + ax[0] * l / 2.0, start[1] + ax[1] * l / 2.0];
                    new_origin = [
                        origin[0] + target[0] - mid[0],
                        origin[1] + target[1] - mid[1],
                    ];
                }
            }
        }
        (Body::Prism { .. }, "move") => new_origin = target,
        _ => return Err(format!("{} has no handle \"{name}\"", t.name)),
    }
    let length = match length {
        Some(l) if l < ses_units::length::Q_PER_IN as f64 => {
            return Err(
                "That would leave less than an inch: drag the end the other way, or turn it".into(),
            );
        }
        Some(l) => Some(Length::from_quanta(l.round() as i64)),
        None => None,
    };
    let at = [0, 1].map(|k| {
        Length::from_quanta(place.at[k].quanta() + (new_origin[k] - origin[k]).round() as i64)
    });
    Ok(Dragged { at, length })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_system::{Level, ThingId};

    const IN: f64 = ses_units::length::Q_PER_IN as f64;

    fn run(turn: u8) -> (Thing, Body, Pose, Pose) {
        let mut t = Thing::new("t", "Run", Level::System);
        let body = Body::new_box(
            Length::from_in_f64(120.0),
            Length::from_in_f64(6.0),
            Length::from_in_f64(96.0),
        );
        t.body = body.clone();
        t.place = Some(ses_system::Place {
            on: ThingId::new("l"),
            face: "top".into(),
            at: [Length::from_in_f64(24.0), Length::from_in_f64(12.0)],
            gap: Length::ZERO,
            turn,
            flip: false,
            locked: false,
        });
        let level = Pose {
            rot: Pose::START.rot,
            pos: [0, 0, (100.0 * IN) as i64],
        };
        // A quarter turn about z: x goes to y.
        let rot = if turn == 1 {
            [[0, 1, 0], [-1, 0, 0], [0, 0, 1]]
        } else {
            Pose::START.rot
        };
        let pose = Pose {
            rot,
            pos: [(24.0 * IN) as i64, (12.0 * IN) as i64, (100.0 * IN) as i64],
        };
        (t, body, pose, level)
    }

    fn inches(p: [f64; 3]) -> [f64; 3] {
        p.map(|v| (v / IN * 100.0).round() / 100.0)
    }

    #[test]
    fn a_run_has_start_middle_and_end_on_its_centre_line() {
        let (_, body, pose, _) = run(0);
        let h = handles(&body, &pose);
        let at: Vec<_> = h.iter().map(|h| (h.name, inches(h.at))).collect();
        assert_eq!(
            at,
            vec![
                ("start", [24.0, 15.0, 100.0]),
                ("move", [84.0, 15.0, 100.0]),
                ("end", [144.0, 15.0, 100.0])
            ]
        );
    }

    #[test]
    fn dragging_the_end_stretches_and_the_start_keeps_the_end_still() {
        let (t, body, pose, level) = run(0);
        let to = |x: f64, y: f64| [x * IN, y * IN, 0.0];
        let d = drag(&t, &body, &pose, &level, "end", to(204.0, 40.0)).unwrap();
        assert_eq!(
            d.length.unwrap().to_in_f64(),
            180.0,
            "only the run's own direction counts"
        );
        assert_eq!(d.at.map(|l| l.to_in_f64()), [24.0, 12.0]);
        let d = drag(&t, &body, &pose, &level, "start", to(0.0, 15.0)).unwrap();
        assert_eq!(d.length.unwrap().to_in_f64(), 144.0);
        assert_eq!(d.at.map(|l| l.to_in_f64()), [0.0, 12.0]);
        let d = drag(&t, &body, &pose, &level, "move", to(100.0, 30.0)).unwrap();
        assert_eq!(d.length, None);
        assert_eq!(d.at.map(|l| l.to_in_f64()), [40.0, 27.0]);
        assert!(
            drag(&t, &body, &pose, &level, "end", to(0.0, 15.0)).is_err(),
            "past the start"
        );
        assert!(drag(&t, &body, &pose, &level, "corner", to(0.0, 15.0)).is_err());
    }

    #[test]
    fn a_turned_run_stretches_along_its_own_direction() {
        let (t, body, pose, level) = run(1);
        let h = handles(&body, &pose);
        assert_eq!(inches(h[2].at), [21.0, 132.0, 100.0]);
        let d = drag(
            &t,
            &body,
            &pose,
            &level,
            "end",
            [21.0 * IN, 192.0 * IN, 0.0],
        )
        .unwrap();
        assert_eq!(d.length.unwrap().to_in_f64(), 180.0);
        let d = drag(&t, &body, &pose, &level, "start", [21.0 * IN, 0.0, 0.0]).unwrap();
        assert_eq!(d.length.unwrap().to_in_f64(), 132.0);
        assert_eq!(d.at.map(|l| l.to_in_f64()), [24.0, 0.0]);
    }
}
