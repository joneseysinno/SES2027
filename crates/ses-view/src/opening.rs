//! The opening tool (ADR 0176): a door or window follows the cursor along
//! the wall it points at, with its distance to each end of the wall. A
//! click puts it there; a typed distance puts it that far from the end it
//! is nearer to.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use ses_units::{Format, Length};

use crate::controls::Controls;
use crate::grid::WorkPlane;
use crate::lvec::LVec3;
use crate::make::{DrawPlane, Made, Seg};
use crate::scene::Prim;

/// The middle of the wall holds the opening from this far, pixels.
const MIDDLE_PX: f64 = 8.0;
const GOOD: [f32; 4] = [1.0, 0.72, 0.25, 1.0];
const LINE: [f32; 4] = [0.45, 0.85, 1.0, 1.0];
const NO: [f32; 4] = [1.0, 0.3, 0.25, 1.0];

/// What is being placed, and the walls it can go in, by node key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    pub name: String,
    pub width_in: f64,
    pub height_in: f64,
    pub sill_in: f64,
    /// Kept clear at the wall's ends for its framing.
    pub pack_in: f64,
    pub walls: Vec<String>,
}

/// The opening where the cursor has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Aim {
    key: String,
    /// The face pointed at: zero at the wall's start and bottom, u along
    /// the wall, v up.
    plane: WorkPlane,
    long: Length,
    left: Length,
    middle: bool,
    /// It lies over an opening already there, or the wall is too short.
    blocked: bool,
}

impl Aim {
    fn right(&self, o: &Opening) -> Length {
        self.long - self.left - Length::from_in_f64(o.width_in)
    }

    fn at(&self, x: Length, z: f64) -> LVec3 {
        self.plane.zero + LVec3::from_q(self.plane.u * x.quanta() as f64 + self.plane.v * z)
    }
}

impl Controls {
    /// The wall under a pixel and where the opening would sit in it. The
    /// wall counts as solid: a click between two studs is on it.
    pub(crate) fn aim(&self, px: (f64, f64)) -> Option<Aim> {
        let (scene, o) = (self.scene.as_ref()?, &self.maker.opening);
        let ray = self.camera.ray(px);
        let mut best: Option<(f64, Aim)> = None;
        for node in scene.nodes.iter().filter(|n| o.walls.contains(&n.key)) {
            let Some((lo, hi)) = node.bounds() else { continue };
            let back = node.frame.rot.inverse();
            let from = back * (ray.origin - node.frame.pos.rel(self.camera.eye));
            let dir = back * ray.dir;
            let (mut near, mut far) = (f64::NEG_INFINITY, f64::INFINITY);
            for k in 0..3 {
                if dir[k].abs() < 1e-12 {
                    if from[k] < lo[k] || from[k] > hi[k] {
                        (near, far) = (1.0, 0.0);
                    }
                    continue;
                }
                let (a, b) = ((lo[k] - from[k]) / dir[k], (hi[k] - from[k]) / dir[k]);
                (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
            }
            if near > far || far < 0.0 || best.as_ref().is_some_and(|(t, _)| near >= *t) {
                continue;
            }
            let hit = from + dir * near.max(0.0);
            let y = if dir.y > 0.0 { lo.y } else { hi.y };
            let zero = node.frame.pos + LVec3::from_q(node.frame.rot * DVec3::new(lo.x, y, lo.z));
            let plane = WorkPlane::new(zero, node.frame.rot * DVec3::X, node.frame.rot * DVec3::Z, None);
            let holes: Vec<[f64; 2]> = node
                .pieces
                .iter()
                .filter(|p| p.cut && matches!(p.prim, Prim::Box { .. }))
                .map(|p| p.bounds())
                .map(|(a, b)| [a.x - lo.x, b.x - lo.x])
                .collect();
            best = Some((near, self.aimed(node.key.clone(), plane, hi.x - lo.x, hit.x - lo.x, &holes)));
        }
        best.map(|(_, a)| a)
    }

    fn aimed(&self, key: String, plane: WorkPlane, long: f64, x: f64, holes: &[[f64; 2]]) -> Aim {
        let o = &self.maker.opening;
        let long = Length::from_quanta(long.round() as i64);
        let (width, pack) = (Length::from_in_f64(o.width_in), Length::from_in_f64(o.pack_in));
        let room = long - width;
        let pack = if room >= pack + pack { pack } else { Length::ZERO };
        let half = Length::from_quanta(room.quanta() / 2);
        let left = Length::from_quanta(x.round() as i64 - width.quanta() / 2);
        let per_px = self.camera.per_px_at(plane.zero + LVec3::from_q(plane.u * x)).quanta() as f64;
        let middle = room > Length::ZERO && (left - half).abs().quanta() as f64 <= per_px * MIDDLE_PX;
        let left = if middle { half } else { left.round_to(self.snap_step().max(Length::inches(1))).min(room - pack).max(pack) };
        let mut aim = Aim { key, plane, long, left, middle, blocked: false };
        aim.blocked = self.blocked(&aim, holes);
        aim
    }

    fn blocked(&self, a: &Aim, holes: &[[f64; 2]]) -> bool {
        let (from, width) = (a.left.quanta() as f64, Length::from_in_f64(self.maker.opening.width_in).quanta() as f64);
        // A quantum of rounding is not an overlap.
        from < 0.0 || from + width > a.long.quanta() as f64 || holes.iter().any(|h| from + 1.0 < h[1] && h[0] + 1.0 < from + width)
    }

    /// Put the opening where the cursor has it, or `typed` from the end of
    /// the wall it is nearer to.
    pub(crate) fn place_opening(&mut self, typed: Option<Length>) {
        let Some(mut a) = self.maker.aim.clone() else {
            self.maker.message = Some("Point at a wall".into());
            return;
        };
        let o = &self.maker.opening;
        let width = Length::from_in_f64(o.width_in);
        if let Some(d) = typed {
            let d = d.abs();
            if d + width > a.long {
                self.maker.message = Some("That is past the other end of the wall".into());
                return;
            }
            a.left = if a.left <= a.right(o) { d } else { a.long - width - d };
        } else if a.blocked {
            self.maker.message = Some("It does not fit there".into());
            return;
        }
        let up = Length::from_in_f64(o.sill_in + o.height_in / 2.0);
        self.maker.out.push(Made::Path {
            on: Some(a.key.clone()),
            plane: DrawPlane::of(&a.plane),
            pts: vec![[a.left + Length::from_quanta(width.quanta() / 2), up]],
        });
    }

    /// The opening's outline on the wall, and a line to each end of it.
    pub(crate) fn opening_lines(&self) -> Vec<Seg> {
        let Some(a) = &self.maker.aim else { return Vec::new() };
        let o = &self.maker.opening;
        let q = |v: f64| Length::from_in_f64(v).quanta() as f64;
        let (x0, x1) = (a.left, a.left + Length::from_in_f64(o.width_in));
        let (z0, z1) = (q(o.sill_in), q(o.sill_in + o.height_in));
        let color = if a.blocked { NO } else { GOOD };
        let seg = |p: LVec3, r: LVec3, color| Seg { a: p, b: r, color };
        let c = [a.at(x0, z0), a.at(x1, z0), a.at(x1, z1), a.at(x0, z1)];
        let mut out: Vec<Seg> = (0..4).map(|i| seg(c[i], c[(i + 1) % 4], color)).collect();
        // Measured half way up, with a tick at each end.
        let mid = (z0 + z1) / 2.0;
        let tick = q(4.0);
        for (from, to) in [(Length::ZERO, x0), (x1, a.long)] {
            if to > from {
                out.push(seg(a.at(from, mid), a.at(to, mid), LINE));
                out.extend([from, to].map(|x| seg(a.at(x, mid - tick), a.at(x, mid + tick), LINE)));
            }
        }
        out
    }

    /// Its size and how far it is from each end, as they lie on screen.
    pub(crate) fn opening_chip(&self) -> String {
        let o = &self.maker.opening;
        let f = Format::default_for(self.grid.system);
        let Some(a) = &self.maker.aim else { return format!("{} · point at a wall", o.name) };
        let ends = [Length::ZERO, a.long].map(|x| self.camera.project(a.at(x, 0.0)).map(|p| p.0));
        let (mut l, mut r) = (a.left, a.right(o));
        if matches!(ends, [Some(s), Some(e)] if s > e) {
            std::mem::swap(&mut l, &mut r);
        }
        let how = match (a.blocked, a.middle) {
            (true, _) => "does not fit there",
            (_, true) => "in the middle",
            _ => "click, or type a distance",
        };
        format!("{} · ◄ {}   {} ► · {how}", o.name, f.format(l), f.format(r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Button, Mods};
    use crate::scene::{Level, Node, Piece, Scene, Tone, at};
    use ses_units::System;

    /// A 20 ft wall of two studs, one at each end, and a hole 4 ft to 7 ft.
    fn controls() -> Controls {
        let mut c = Controls::new((1000.0, 800.0), System::Imperial);
        let half = |x: f64, y: f64, z: f64| [x, y, z].map(|v| Length::from_in_f64(v / 2.0));
        let piece = |x: f64, w: f64, z: f64, h: f64, cut: bool| {
            let mut p = Piece::add(Prim::Box { half: half(w, 5.5, h) }, at(LVec3::new(Length::from_in_f64(x + w / 2.0), Length::from_in_f64(2.75), Length::from_in_f64(z + h / 2.0))));
            p.cut = cut;
            p
        };
        c.set_scene(Scene {
            nodes: vec![Node {
                key: "w".into(),
                label: "Wall".into(),
                level: Level::Assembly,
                tone: Tone::Wood,
                parent: None,
                frame: at(LVec3::ZERO),
                pieces: vec![piece(0.0, 1.5, 0.0, 108.0, false), piece(238.5, 1.5, 0.0, 108.0, false), piece(48.0, 36.0, 0.0, 82.5, true)],
            }],
            ..Default::default()
        });
        c.maker.opening = Opening { name: "Door".into(), width_in: 38.0, height_in: 82.5, sill_in: 0.0, pack_in: 3.0, walls: vec!["w".into()] };
        assert!(c.set_tool_named("opening"));
        c
    }

    /// The pixel of a point on the wall's front face.
    fn px(c: &Controls, x: f64, z: f64) -> (f64, f64) {
        c.camera.project(LVec3::new(Length::from_in_f64(x), Length::ZERO, Length::from_in_f64(z))).unwrap()
    }

    fn left(m: &[Made]) -> f64 {
        let [Made::Path { on, plane, pts }] = m else { panic!("{m:?}") };
        assert_eq!((on.as_deref(), plane.v), (Some("w"), [0.0, 0.0, 1.0]));
        pts[0][0].to_in_f64() - 19.0
    }

    #[test]
    fn it_follows_the_cursor_between_the_studs_and_a_click_puts_it_there() {
        let mut c = controls();
        let p = px(&c, 190.0, 50.0);
        c.pointer_move(p);
        assert!(!c.overlay().is_empty());
        assert!(c.tool_chip().unwrap().contains("◄"), "{:?}", c.tool_chip());
        c.pointer_down(p, Button::Left, Mods::default());
        c.pointer_up(p);
        let at = left(&c.take_made());
        assert!((at - 171.0).abs() <= 6.0, "{at}");
        // The tool stays out for the next one.
        assert!(c.tool_chip().is_some());
    }

    #[test]
    fn a_typed_distance_is_from_the_nearer_end() {
        let mut c = controls();
        for (x, want) in [(30.0, 18.0), (200.0, 240.0 - 38.0 - 18.0)] {
            c.pointer_move(px(&c, x, 50.0));
            for k in ["1", "'", "-", "6"] {
                assert!(c.key(k));
            }
            c.key("Enter");
            assert!((left(&c.take_made()) - want).abs() < 1e-3);
        }
    }

    #[test]
    fn it_does_not_go_over_another_or_off_a_wall() {
        let mut c = controls();
        let p = px(&c, 70.0, 50.0);
        c.pointer_move(p);
        assert!(c.tool_chip().unwrap().contains("does not fit"));
        c.pointer_down(p, Button::Left, Mods::default());
        c.pointer_up(p);
        assert!(c.take_made().is_empty());
        let away = (2.0, 2.0);
        c.pointer_move(away);
        c.pointer_down(away, Button::Left, Mods::default());
        c.pointer_up(away);
        assert!(c.take_made().is_empty() && c.tool_chip().unwrap().contains("Point at a wall"));
    }
}
