//! [`Controls`]: mouse and keys to camera and grid, the same in a browser
//! canvas and a native window. Blender-like, because drafters coming from
//! SketchUp, Rhino and Blender all have middle-mouse orbit in their hands.
//!
//! | input                        | does                                        |
//! |------------------------------|---------------------------------------------|
//! | middle drag, alt + left drag | orbit about the point under the cursor      |
//! | shift + middle, right drag   | pan (the grabbed point follows the cursor)  |
//! | wheel                        | toward the part under the cursor; from      |
//! |                              | [`RADIUS`] on the lens zooms                |
//! | left click on the plane      | hook the grid's zero there (unless pinned)  |
//! | G                            | grid on / off                               |
//! | Z                            | zero: follow picks / pinned                 |
//! | U                            | imperial / metric                           |
//! | O                            | orthographic / perspective                  |
//! | T                            | look straight down at the work plane        |
//! | L                            | second camera: closer, see through, angle   |
//! | F, Home                      | back to the zero                            |

use std::collections::BTreeSet;

use glam::DVec3;
use ses_units::{Format, Length, System};

use crate::camera::{Camera, Projection};
use crate::flight::Flight;
use crate::glass::Glass;
use crate::grid::{Grid, PlanePoint, WorkPlane, ZeroMode};
use crate::lvec::LVec3;
use crate::readout::Readout;
use crate::make::{Maker, Tool};
use crate::scene::{Scene, ScenePick};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Orbit {
        pivot: LVec3,
        last: (f64, f64),
    },
    Pan {
        grabbed: LVec3,
        last: (f64, f64),
        /// Where a right press started: released there, it is a right
        /// click (the node's card), not a pan.
        right_at: Option<(f64, f64)>,
    },
    /// A left press that has not moved far enough to be a drag.
    Click {
        at: (f64, f64),
    },
}

/// Radians per pixel of orbit drag.
const ORBIT_RATE: f64 = 0.006;
/// Zoom factor per wheel unit (a notch is ~100 units in browsers).
const WHEEL_RATE: f64 = 0.0015;
/// How near the camera goes by itself: closer than this the lens zooms, so
/// the eye never runs into what it looks at (ADR 0145). 3 ft.
pub const RADIUS: f64 = 36.0 * ses_units::length::Q_PER_IN as f64;
/// A press that moves less than this is a click.
pub(crate) const CLICK_SLOP_PX: f64 = 4.0;

/// The window's interactive state. Pure: no GPU, no DOM.
#[derive(Clone, Debug)]
pub struct Controls {
    pub camera: Camera,
    pub grid: Grid,
    pub format: Format,
    /// The cursor in CSS pixels, while over the window.
    pub cursor: Option<(f64, f64)>,
    /// The second camera, when it is out.
    pub glass: Option<Glass>,
    /// Another eye for [`Glass::Angle`], and what it looks at, when the host
    /// has a better one than square on.
    pub second: Option<(Camera, LVec3)>,
    /// Go to other views at once: someone asked for less motion.
    pub still: bool,
    /// On the way to another view.
    pub(crate) flight: Option<Flight>,
    /// How far off what was last zoomed at is: over empty space the zoom
    /// goes on at that depth.
    reach: f64,
    /// What is drawn, when a scene is loaded.
    pub scene: Option<Scene>,
    /// The node last clicked (an index into the scene).
    pub picked: Option<usize>,
    /// Nodes the host lights up in gold, by key: one step of a
    /// system being followed (ADR 0188).
    pub lit: BTreeSet<String>,
    /// Only these nodes, by key, and what is inside them are drawn and can
    /// be clicked. None for all of the scene.
    pub only: Option<BTreeSet<String>>,
    /// The tool a left click uses, and what it has drawn so far.
    pub maker: Maker,
    /// The nodes view: what is drawn sits inside translucent boundaries of
    /// the nodes it belongs to, with dots, names and relationship wires
    /// (`crate::nodes`). Key N.
    pub nodes_view: bool,
    /// A right click waiting for the host: the node under it (if any) and
    /// where, in CSS pixels.
    context: Option<(Option<usize>, (f64, f64))>,
    drag: Option<Drag>,
    /// Points the host says can be dragged, and the one held (ADR 0095).
    pub handles: Vec<crate::handles::Handle>,
    pub grab: Option<crate::handles::Grab>,
    /// Lines laid under the scene (ADR 0096).
    pub underlay: Vec<crate::make::Seg>,
}

impl Controls {
    /// A first look: perspective, up is +Z, the floor plane through the
    /// zero, seen from 20' out and 12' up.
    pub fn new(size: (f64, f64), system: System) -> Self {
        Controls {
            camera: home_camera(size),
            grid: Grid::new(
                WorkPlane::new(LVec3::ZERO, DVec3::X, DVec3::Y, None),
                system,
            ),
            format: Format::default_for(system),
            cursor: None,
            glass: None,
            second: None,
            still: false,
            flight: None,
            reach: home_camera(size).eye.q().length(),
            scene: None,
            picked: None,
            lit: BTreeSet::new(),
            only: None,
            maker: Maker::default(),
            nodes_view: false,
            context: None,
            drag: None,
            handles: Vec::new(),
            grab: None,
            underlay: Vec::new(),
        }
    }

    /// Load a scene and look at all of it.
    pub fn set_scene(&mut self, scene: Scene) {
        let up = scene.up();
        self.scene = Some(scene);
        self.picked = None;
        self.camera.up = up;
        self.home();
    }

    /// The same piece of work changed (a part was added or moved): draw
    /// the new scene without moving the camera. The pick and the grid's
    /// face follow their nodes by key.
    pub fn update_scene(&mut self, scene: Scene) {
        let key = |s: &Option<Scene>, i: usize| -> Option<String> {
            Some(s.as_ref()?.nodes.get(i)?.key.clone())
        };
        let index = |s: &Scene, k: &str| s.nodes.iter().position(|n| n.key == k);
        let picked = self.picked.and_then(|i| key(&self.scene, i));
        let face = self
            .grid
            .plane
            .reference
            .and_then(|r| Some((key(&self.scene, r.part as usize)?, r.face)));
        self.picked = picked.and_then(|k| index(&scene, &k));
        self.grid.plane.reference = face.and_then(|(k, f)| {
            Some(crate::snap::FaceRef {
                part: index(&scene, &k)? as u64,
                face: f,
            })
        });
        self.camera.up = scene.up();
        self.scene = Some(scene);
        self.maker.reset();
    }

    /// The scene's nodes to draw now (semantic zoom).
    pub fn drawn(&self) -> Vec<usize> {
        self.scene
            .as_ref()
            .map(|s| match &self.only {
                Some(keys) => s.visible_of(&self.camera, Some(&s.kept(keys))),
                None => s.visible(&self.camera),
            })
            .unwrap_or_default()
    }

    /// The scene node under a pixel.
    /// What the nodes view draws as glass is not picked here (a click goes
    /// through it); see [`Controls::node_at`].
    pub fn pick(&self, px: (f64, f64)) -> Option<ScenePick> {
        let s = self.scene.as_ref()?;
        s.pick(&self.camera, px, &self.drawn_solid())
    }

    /// The node a click at `px` means: the drawn part under it, or, in the
    /// nodes view, the innermost boundary it falls in.
    pub fn node_at(&self, px: (f64, f64)) -> Option<usize> {
        if let Some(hit) = self.pick(px) {
            return Some(hit.node);
        }
        if !self.nodes_view {
            return None;
        }
        let s = self.scene.as_ref()?;
        s.pick_boundary(&self.camera, px, &self.boundaries())
    }

    /// The last right click, once: the node under it and where.
    pub fn take_context(&mut self) -> Option<(Option<usize>, (f64, f64))> {
        self.context.take()
    }

    /// The boundaries the nodes view shows now (empty when it is off):
    /// what holds the drawn parts, and any drawn system or assembly (a
    /// wall with nothing drawn inside it is still a boundary, as glass).
    pub fn boundaries(&self) -> Vec<usize> {
        match (&self.scene, self.nodes_view) {
            (Some(s), true) => {
                let drawn = self.drawn();
                let mut out = s.boundaries(&drawn);
                out.extend(drawn.into_iter().filter(|&i| s.is_container(i)));
                out
            }
            _ => Vec::new(),
        }
    }

    /// What is drawn solid now: everything drawn, less what the nodes view
    /// draws as glass.
    pub fn drawn_solid(&self) -> Vec<usize> {
        let drawn = self.drawn();
        match (&self.scene, self.nodes_view) {
            (Some(s), true) => drawn.into_iter().filter(|&i| !s.is_container(i)).collect(),
            _ => drawn,
        }
    }

    /// Pick a node by key (or by the graph node it stands for) and bring
    /// all of it into view. False when the scene has no such node.
    pub fn focus(&mut self, key: &str) -> bool {
        let Some(s) = &self.scene else { return false };
        let Some(i) = s.find(key) else { return false };
        let extent = s.subtree_extent(i);
        self.picked = Some(i);
        if let Some(e) = extent {
            self.look_at(Some(e));
        }
        true
    }

    /// Pick a node by key, leaving the camera where it is. "" lets go.
    pub fn pick_key(&mut self, key: &str) -> bool {
        let found = self.scene.as_ref().and_then(|s| s.find(key));
        if found.is_none() && !key.is_empty() {
            return false;
        }
        self.picked = found;
        true
    }

    /// Hook the grid onto the top face of node `key`, whether or not the
    /// zero follows picks (ADR 0088: drawing on a level). A tool then
    /// draws on that plane, named after that node, even where the node has
    /// no surface under the cursor. Nothing is picked.
    pub fn hook(&mut self, key: &str) -> bool {
        let Some(s) = &self.scene else { return false };
        let Some(i) = s.find(key) else { return false };
        let n = &s.nodes[i];
        let Some((lo, hi)) = n.bounds() else {
            return false;
        };
        let top = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, hi.z);
        let pick = crate::ScenePick {
            node: i,
            face: 0,
            at: n.frame.pos + LVec3::from_q(n.frame.rot * top),
            normal: n.frame.rot * DVec3::Z,
        };
        let plane = s.face_plane(&pick);
        self.grid.set_zero(plane);
        true
    }

    /// Look square at a flat rectangle, such as a sheet hung in the model
    /// (ADR 0103): the work plane becomes the rectangle's plane, pinned,
    /// and the camera looks straight at it, orthographic, the whole
    /// rectangle in view. Inches in the scene's frame; `u` and `v` are its
    /// across and up directions.
    pub fn look_square(&mut self, corner_in: [f64; 3], u: [f64; 3], v: [f64; 3], size_in: [f64; 2]) -> bool {
        let (u, v) = (DVec3::from_array(u), DVec3::from_array(v));
        if u.length() < 1e-9 || v.length() < 1e-9 || u.cross(v).length() < 1e-9 {
            return false;
        }
        let q = ses_units::length::Q_PER_IN as f64;
        let (u, v) = (u.normalize(), v.normalize());
        let corner = DVec3::from_array(corner_in);
        let centre = corner + u * (size_in[0] / 2.0) + v * (size_in[1] / 2.0);
        let plane = crate::grid::WorkPlane::new(LVec3::from_q(corner * q), u, v, None);
        self.grid.set_zero(plane);
        self.grid.mode = crate::grid::ZeroMode::Pinned;
        let size = self.camera.size;
        let aspect = size.0 / size.1.max(1.0);
        let height = (size_in[1].max(size_in[0] / aspect.max(0.1)) * 1.1).max(12.0) * q;
        let normal = self.grid.plane.normal();
        let at = LVec3::from_q(centre * q);
        let depth = height.max(640.0 * 100.0);
        self.camera = Camera::looking_at(at + LVec3::from_q(normal * depth), at, self.grid.plane.v, Projection::Ortho { height }, size);
        true
    }

    /// Where a point of the scene is on the canvas, px.
    pub fn to_screen(&self, at_in: [f64; 3]) -> Option<(f64, f64)> {
        self.camera.project(LVec3::from_q(DVec3::from_array(at_in) * ses_units::length::Q_PER_IN as f64))
    }

    /// Two fingers: what was between them at `from` is now at `to`, and
    /// `apart` times as big.
    pub fn pinch(&mut self, from: (f64, f64), to: (f64, f64), apart: f64) {
        self.pointer_down(from, Button::Middle, Mods { shift: true, ..Mods::default() });
        self.pointer_move(to);
        self.drag = None;
        if apart.is_finite() && apart > 0.0 {
            self.zoom(to, apart);
        }
    }

    /// Turn about the middle of the view, px of a drag.
    pub fn turn(&mut self, dx: f64, dy: f64) {
        let (w, h) = self.camera.size;
        let pivot = self.under((w / 2.0, h / 2.0));
        self.camera.orbit(pivot, -dx * ORBIT_RATE, -dy * ORBIT_RATE);
    }

    /// Back to the start: all that is shown in view, or the zero.
    fn home(&mut self) {
        let extent = self.scene.as_ref().and_then(|s| match &self.only {
            Some(keys) => keys
                .iter()
                .filter_map(|k| s.subtree_extent(s.find(k)?))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))),
            None => s.extent(),
        });
        self.look_at(extent);
    }

    /// All of `extent` in view, from the south-east and a little above.
    fn look_at(&mut self, extent: Option<(DVec3, DVec3)>) {
        self.flight = None;
        let size = self.camera.size;
        let ortho = matches!(self.camera.projection, Projection::Ortho { .. });
        self.camera = match extent {
            Some((lo, hi)) => {
                let up = self.camera.up;
                let centre = LVec3::from_q((lo + hi) / 2.0);
                let r = ((hi - lo).length() / 2.0).max(640.0 * 100.0);
                // From the south-east, a little above, far enough for the
                // whole bounding sphere.
                let side = if up.dot(DVec3::Z).abs() > 0.9 {
                    DVec3::new(0.55, -0.75, 0.0)
                } else {
                    up.any_orthonormal_vector()
                };
                let dir = (side.normalize() + up * 0.55).normalize();
                // The bounding sphere is loose for long, flat things; frame a
                // little inside it.
                let aspect = (size.0 / size.1.max(1.0)).min(1.0);
                let dist = r / ((FOV_Y / 2.0).sin() * aspect.max(0.5)) * 0.8;
                self.reach = dist;
                Camera::looking_at(
                    centre + LVec3::from_q(dir * dist),
                    centre,
                    up,
                    Projection::Perspective { fov_y: FOV_Y },
                    size,
                )
            }
            None => {
                let mut c = home_camera(size);
                c.eye = c.eye + self.grid.plane.zero;
                c
            }
        };
        if ortho {
            self.look_down();
        }
    }

    pub fn resize(&mut self, size: (f64, f64)) {
        self.camera.size = (size.0.max(1.0), size.1.max(1.0));
    }

    /// The exact point on the work plane under a pixel.
    pub fn plane_point(&self, px: (f64, f64)) -> Option<(PlanePoint, LVec3)> {
        let p = self.grid.hit(&self.camera, px)?;
        let at = self.grid.plane.zero
            + LVec3::from_q(
                self.grid.plane.u * p.u.quanta() as f64 + self.grid.plane.v * p.v.quanta() as f64,
            );
        Some((p, at))
    }

    /// What the zoom is judged at: the plane under the middle of the
    /// window, or a point 3 m ahead when the plane is out of sight.
    pub fn pivot(&self) -> LVec3 {
        let (w, h) = self.camera.size;
        match self.plane_point((w / 2.0, h / 2.0)) {
            Some((_, at)) if self.in_front(at) => at,
            _ => self.camera.eye + LVec3::from_q(self.camera.middle() * 3000.0 * 640.0),
        }
    }

    fn in_front(&self, at: LVec3) -> bool {
        // Ignore plane points so far off that they swamp the zoom.
        let d = at.rel(self.camera.eye).length();
        d < 1.0e6 * 640.0
    }

    fn under(&self, px: (f64, f64)) -> LVec3 {
        if let Some(hit) = self.pick(px) {
            return hit.at;
        }
        match self.plane_point(px) {
            Some((_, at)) if self.in_front(at) => at,
            _ => self.pivot(),
        }
    }

    /// Returns true when the frame must be redrawn.
    /// Whether a press here would take hold of a handle.
    pub fn over_handle(&self, px: (f64, f64)) -> bool {
        self.maker.tool == Tool::Look && self.handle_at(px).is_some()
    }

    pub fn pointer_down(&mut self, px: (f64, f64), button: Button, mods: Mods) -> bool {
        self.cursor = Some(px);
        self.flight = None;
        if button == Button::Left
            && !mods.alt
            && self.maker.tool == Tool::Look
            && let Some(i) = self.handle_at(px)
        {
            self.drag = Some(Drag::Click { at: px });
            self.grab_handle(i, px);
            return true;
        }
        self.drag = Some(match (button, mods.shift, mods.alt) {
            (Button::Middle, false, _) | (Button::Left, _, true) => Drag::Orbit {
                pivot: self.under(px),
                last: px,
            },
            (Button::Middle, true, _) => Drag::Pan {
                grabbed: self.under(px),
                last: px,
                right_at: None,
            },
            (Button::Right, _, _) => Drag::Pan {
                grabbed: self.under(px),
                last: px,
                right_at: Some(px),
            },
            (Button::Left, _, false) => Drag::Click { at: px },
        });
        false
    }

    pub fn pointer_move(&mut self, px: (f64, f64)) -> bool {
        self.cursor = Some(px);
        if self.drag_handle(px) {
            return true;
        }
        match self.drag {
            Some(Drag::Orbit { pivot, last }) => {
                let (dx, dy) = (px.0 - last.0, px.1 - last.1);
                self.camera.orbit(pivot, -dx * ORBIT_RATE, -dy * ORBIT_RATE);
                self.drag = Some(Drag::Orbit { pivot, last: px });
            }
            Some(Drag::Pan {
                grabbed,
                last,
                right_at,
            }) => {
                // A right press pans only once it has moved past the slop.
                let still = right_at
                    .is_some_and(|at| (px.0 - at.0).hypot(px.1 - at.1) <= CLICK_SLOP_PX);
                if !still {
                    self.camera.pan(grabbed, last, px);
                }
                self.drag = Some(Drag::Pan {
                    grabbed,
                    last: if still { last } else { px },
                    right_at: right_at.filter(|_| still),
                });
            }
            Some(Drag::Click { at }) if (px.0 - at.0).hypot(px.1 - at.1) > CLICK_SLOP_PX => {
                // Left drag is kept for selection boxes (step 5).
                self.drag = None;
            }
            Some(Drag::Click { .. }) => {}
            None => {}
        }
        if self.maker.tool != Tool::Look {
            self.tool_move(px);
        }
        true
    }

    pub fn pointer_up(&mut self, px: (f64, f64)) -> bool {
        if self.drop_handle() {
            self.drag = None;
            return true;
        }
        let click = matches!(self.drag, Some(Drag::Click { .. }));
        let right_click = matches!(
            self.drag,
            Some(Drag::Pan {
                right_at: Some(_),
                ..
            })
        );
        self.drag = None;
        if right_click {
            let node = self.node_at(px);
            if node.is_some() {
                self.picked = node;
            }
            self.context = Some((node, px));
            return true;
        }
        if click && self.maker.tool != Tool::Look {
            return self.tool_click(px);
        }
        if click && let Some(hit) = self.pick(px) {
            // A part: the grid hooks onto the face that was clicked.
            let plane = self.scene.as_ref().map(|s| s.face_plane(&hit));
            if let Some(plane) = plane {
                self.grid.picked(plane);
            }
            self.picked = Some(hit.node);
            return true;
        }
        if click {
            self.picked = None;
        }
        if click && let Some((_, at)) = self.plane_point(px) {
            // Nothing to pick yet: a click on the plane stands in for a
            // picked node. Parts take over in step 4.
            let p = self.grid.plane;
            self.grid.picked(WorkPlane::new(at, p.u, p.v, None));
            return true;
        }
        false
    }

    pub fn pointer_leave(&mut self) -> bool {
        self.cursor = None;
        true
    }

    /// `delta` as the browser reports it: positive scrolls down (zoom out).
    pub fn wheel(&mut self, px: (f64, f64), delta: f64) -> bool {
        let factor = (-delta * WHEEL_RATE).exp();
        self.zoom(px, factor);
        true
    }

    /// Zoom by `factor` (> 1 is in) at what is under `px`. The camera goes
    /// toward the part there and stops [`RADIUS`] short of it; from then on
    /// the lens narrows. The way back is the same.
    pub fn zoom(&mut self, px: (f64, f64), factor: f64) {
        self.flight = None;
        if matches!(self.camera.projection, Projection::Ortho { .. }) {
            self.camera.zoom_at(px, factor, None);
            return;
        }
        let depth = self.depth_under(px);
        let (was, dir) = (self.camera.eye, self.camera.ray(px).dir);
        self.camera.approach(px, factor, depth, RADIUS, FOV_Y);
        self.reach = (depth - self.camera.eye.rel(was).dot(dir)).max(RADIUS);
        if factor < 1.0 {
            self.back_out(dir);
        }
    }

    /// How far along the pixel's ray to what is there, quanta: the part,
    /// else the work plane, else as far as last time.
    pub fn depth_under(&self, px: (f64, f64)) -> f64 {
        let along = |at: LVec3| at.rel(self.camera.eye).dot(self.camera.ray(px).dir);
        let inside = 640.0;
        if let Some(d) = self.pick(px).map(|h| along(h.at)).filter(|d| *d > inside) {
            return d;
        }
        // The plane near the horizon is a mile off: that is no place to
        // jump to.
        match self.plane_point(px).map(|(_, at)| along(at)) {
            Some(d) if d > inside => d.min(self.reach * 3.0),
            _ => self.reach,
        }
    }

    /// Backing away may go through a wall, but does not stop inside one.
    fn back_out(&mut self, dir: DVec3) {
        let Some(s) = &self.scene else { return };
        let drawn = self.drawn_solid();
        for _ in 0..64 {
            let Some(deep) = s.depth_inside(&drawn, self.camera.eye) else { return };
            self.camera.eye = self.camera.eye - LVec3::from_q(dir * (deep + 640.0 * 25.0));
        }
    }

    /// A key by its `KeyboardEvent.key`; true when it was used.
    pub fn key(&mut self, key: &str) -> bool {
        if self.tool_key(key) {
            return true;
        }
        self.flight = None;
        match key {
            "g" | "G" => self.grid.toggle(),
            "z" | "Z" => self.grid.toggle_mode(),
            "u" | "U" => self.set_system(match self.grid.system {
                System::Imperial => System::Metric,
                System::Metric => System::Imperial,
            }),
            "o" | "O" => {
                let to = match self.camera.projection {
                    // Close up, the lens makes up for keeping its distance.
                    Projection::Ortho { height } => Projection::Perspective {
                        fov_y: FOV_Y.min(2.0 * (height / 2.0 / RADIUS).atan()),
                    },
                    Projection::Perspective { .. } => Projection::Ortho { height: 0.0 },
                };
                let pivot = self.pivot();
                self.camera.set_projection(to, pivot);
            }
            "t" | "T" => self.look_down(),
            "l" | "L" => self.glass = Glass::next(self.glass),
            "f" | "F" | "Home" => self.home(),
            "n" | "N" => self.nodes_view = !self.nodes_view,
            "PageUp" => {
                let step = self.snap_step();
                self.grid.raise(step);
            }
            "PageDown" => {
                let step = self.snap_step();
                self.grid.raise(-step);
            }
            _ => return false,
        }
        true
    }

    pub fn set_system(&mut self, system: System) {
        self.grid.system = system;
        self.format = Format::default_for(system);
    }

    /// Straight down the work plane's normal at the pivot, orthographic,
    /// keeping the plane's size on screen.
    fn look_down(&mut self) {
        let pivot = self.pivot();
        let depth = pivot.rel(self.camera.eye).length().max(640.0);
        let p = self.grid.plane;
        let n = p.normal();
        let height = match self.camera.projection {
            Projection::Ortho { height } => height,
            Projection::Perspective { fov_y } => 2.0 * depth * (fov_y / 2.0).tan(),
        };
        let eye = pivot + LVec3::from_q(n * depth);
        self.camera = Camera::looking_at(
            eye,
            pivot,
            p.v,
            Projection::Ortho { height },
            self.camera.size,
        );
    }

    /// The cursor chip: where the cursor is on the plane, read like a tape.
    pub fn readout(&self) -> Option<Readout> {
        let px = self.cursor?;
        let (p, at) = self.plane_point(px)?;
        if !self.grid.on || !self.in_front(at) {
            return None;
        }
        let per_px = self.camera.per_px_at(at);
        // Read against the lines the shader draws (judged at the pivot).
        let levels = self.grid.levels(&self.camera, self.pivot());
        Some(Readout::at(p, levels, per_px, self.format))
    }

    /// One line about the view: units, grid steps, zero mode, projection.
    pub fn status(&self) -> String {
        let levels = self.grid.levels(&self.camera, self.pivot());
        let f = Format::default_for(self.grid.system);
        let steps: Vec<String> = levels.iter().map(|s| f.format(*s)).collect();
        format!(
            "{} · grid {} · zero {} · {}{}",
            match self.grid.system {
                System::Imperial => "imperial",
                System::Metric => "metric",
            },
            if self.grid.on {
                steps.join(" / ")
            } else {
                "off".into()
            },
            match self.grid.mode {
                ZeroMode::FollowPick => "follows picks",
                ZeroMode::Pinned => "pinned",
            },
            match self.camera.projection {
                Projection::Ortho { .. } => "orthographic",
                Projection::Perspective { .. } => "perspective",
            },
            self.glass.map(|g| format!(" · second camera: {}", g.label())).unwrap_or_default(),
        ) + (if self.nodes_view { " · nodes" } else { "" })
            + &self
            .picked_label()
            .map(|l| format!(" · on {l}"))
            .unwrap_or_default()
    }

    /// How far the grid reaches when it is hooked to a part's face: the
    /// whole part and a little past it (the zero is at a corner).
    pub fn grid_reach(&self) -> Option<Length> {
        let face = self.grid.plane.reference?;
        let s = self.scene.as_ref()?;
        let n = s.nodes.get(face.part as usize)?;
        let (lo, hi) = n.bounds().or_else(|| s.subtree_extent(face.part as usize))?;
        let coarse = self.grid.levels(&self.camera, self.pivot())[2];
        let size = (hi - lo).length() * 1.15 + coarse.quanta() as f64;
        Some(Length::from_quanta(size.round() as i64))
    }

    /// The nodes drawn in another colour, with what is inside them: 1 for
    /// the picked one, 2 for the lit.
    pub fn marked(&self) -> Vec<(usize, u32)> {
        let mut out: Vec<(usize, u32)> = self.picked.map(|i| (i, 1)).into_iter().collect();
        if let (Some(s), false) = (&self.scene, self.lit.is_empty()) {
            out.extend(s.nodes.iter().enumerate().filter(|(_, n)| self.lit.contains(&n.key)).map(|(i, _)| (i, 2)));
        }
        out
    }

    /// The clicked node's name.
    pub fn picked_label(&self) -> Option<String> {
        let s = self.scene.as_ref()?;
        let n = s.nodes.get(self.picked?)?;
        Some(n.label.clone())
    }
}

/// The widest the lens opens.
pub const FOV_Y: f64 = 45.0 * std::f64::consts::PI / 180.0;

fn home_camera(size: (f64, f64)) -> Camera {
    let eye = LVec3::new(Length::feet(14), Length::feet(-16), Length::feet(12));
    Camera::looking_at(
        eye,
        LVec3::ZERO,
        DVec3::Z,
        Projection::Perspective { fov_y: FOV_Y },
        (size.0.max(1.0), size.1.max(1.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls() -> Controls {
        Controls::new((1000.0, 800.0), System::Imperial)
    }

    #[test]
    fn looking_square_at_an_upright_sheet_puts_the_plane_on_it() {
        let mut c = controls();
        // An elevation standing on the x axis, facing -y.
        assert!(c.look_square([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [480.0, 240.0]));
        let n = c.grid.plane.normal();
        assert!(n.y.abs() > 0.999, "{n:?}");
        assert!(matches!(c.camera.projection, Projection::Ortho { .. }));
        assert_eq!(c.grid.mode, crate::grid::ZeroMode::Pinned);
        // The camera looks along the normal at the sheet's middle.
        let to = (c.pivot().rel(c.camera.eye)).normalize();
        assert!(to.dot(n).abs() > 0.999, "{to:?}");
        assert!(!c.look_square([0.0; 3], [1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0]), "a line is not a sheet");
    }

    #[test]
    fn home_looks_at_the_zero() {
        let c = controls();
        let (x, y) = c.camera.project(LVec3::ZERO).unwrap();
        assert!((x - 500.0).abs() < 1.0 && (y - 400.0).abs() < 1.0);
        let pivot = c.pivot();
        assert!(pivot.rel(LVec3::ZERO).length() < 640.0, "{pivot:?}");
    }

    #[test]
    fn two_fingers_carry_what_is_between_them() {
        let mut c = controls();
        assert!(c.look_square([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [480.0, 240.0]));
        let at = [120.0, 60.0, 0.0];
        let from = c.to_screen(at).unwrap();
        let other = c.to_screen([240.0, 60.0, 0.0]).unwrap();
        let to = (from.0 + 50.0, from.1 - 30.0);
        c.pinch(from, to, 2.0);
        let now = c.to_screen(at).unwrap();
        assert!((now.0 - to.0).abs() < 0.5 && (now.1 - to.1).abs() < 0.5, "{now:?} {to:?}");
        let far = c.to_screen([240.0, 60.0, 0.0]).unwrap();
        assert!(((far.0 - now.0) / (other.0 - from.0) - 2.0).abs() < 0.01);
    }

    #[test]
    fn wheel_zoom_keeps_the_point_under_the_cursor() {
        let mut c = controls();
        let px = (700.0, 600.0);
        let (_, before) = c.plane_point(px).unwrap();
        c.wheel(px, -300.0);
        let (_, after) = c.plane_point(px).unwrap();
        assert!(
            before.rel(after).length() < 2.0 * 640.0,
            "moved {:?}",
            before.rel(after)
        );
    }

    /// A 10 ft column, 10 inches square, on the ground.
    fn column() -> Scene {
        use crate::scene::{Level, Node, Piece, Prim, Tone, at};
        let half = [5.0, 5.0, 60.0].map(Length::from_in_f64);
        Scene {
            up: [0.0, 0.0, 1.0],
            nodes: vec![Node {
                key: "column".into(),
                label: "Column".into(),
                level: Level::Part,
                tone: Tone::Steel,
                parent: None,
                frame: at(LVec3::new(Length::ZERO, Length::ZERO, half[2])),
                pieces: vec![Piece::add(Prim::Box { half }, crate::Frame::IDENTITY)],
            }],
            ..Default::default()
        }
    }

    fn seen_from(eye: [i64; 3], at_ft: i64) -> Controls {
        let mut c = controls();
        c.set_scene(column());
        let eye = LVec3::new(Length::feet(eye[0]), Length::feet(eye[1]), Length::feet(eye[2]));
        let at = LVec3::new(Length::ZERO, Length::ZERO, Length::feet(at_ft));
        c.camera = Camera::looking_at(eye, at, DVec3::Z, Projection::Perspective { fov_y: FOV_Y }, c.camera.size);
        c
    }

    #[test]
    fn the_wheel_never_goes_through_a_part() {
        // Looking down at it (the floor is behind), and up (nothing is).
        for eye in [[12, -16, 11], [0, -20, 5]] {
            let mut c = seen_from(eye, 8);
            let start = c.camera;
            let px = (500.0, 400.0);
            let hit = c.pick(px).unwrap().at;
            for _ in 0..40 {
                c.wheel(px, -100.0);
                let off = hit.rel(c.camera.eye).length();
                assert!(off > RADIUS - 10.0, "{off}");
                assert!(c.pick(px).unwrap().at.rel(hit).length() < 20.0);
            }
            let Projection::Perspective { fov_y } = c.camera.projection else { panic!() };
            assert!(fov_y < FOV_Y / 10.0, "the lens did the rest");
            for _ in 0..100 {
                c.wheel(px, 100.0);
            }
            assert_eq!(c.camera.projection, start.projection);
            assert!(c.camera.eye.rel(start.eye).dot(start.forward()) < 0.0, "backed away past the start");
        }
    }

    #[test]
    fn over_nothing_the_zoom_keeps_its_depth() {
        let mut c = seen_from([0, -20, 5], 5);
        c.wheel((500.0, 400.0), -100.0);
        let was = c.camera.eye;
        // The sky beside it.
        c.wheel((900.0, 50.0), -100.0);
        let went = c.camera.eye.rel(was).length() / Length::feet(1).quanta() as f64;
        assert!(went < 3.0, "went {went} ft");
        // The ground a mile off.
        c.wheel((900.0, 401.0), -100.0);
        assert!(c.camera.eye.rel(was).length() / (Length::feet(1).quanta() as f64) < 15.0);
    }

    #[test]
    fn backing_away_does_not_stop_inside_a_part() {
        let mut c = seen_from([0, 2, 5], 5);
        // Off the far side of the column, looking away from it.
        let away = LVec3::new(Length::ZERO, Length::feet(40), Length::feet(5));
        c.camera = Camera::looking_at(c.camera.eye, away, DVec3::Z, c.camera.projection, c.camera.size);
        for _ in 0..12 {
            c.wheel((500.0, 400.0), 20.0);
            let s = c.scene.as_ref().unwrap();
            assert!(s.depth_inside(&[0], c.camera.eye).is_none());
        }
        assert!(c.camera.eye.y < Length::ZERO, "it did pass through");
    }

    #[test]
    fn a_click_hooks_the_zero_unless_pinned() {
        let mut c = controls();
        let px = (300.0, 650.0);
        let (_, at) = c.plane_point(px).unwrap();
        c.pointer_down(px, Button::Left, Mods::default());
        assert!(c.pointer_up(px));
        assert_eq!(c.grid.plane.zero, at);
        // Now the cursor there reads zero.
        c.pointer_move(px);
        let r = c.readout().unwrap();
        assert!(r.u.value.quanta().abs() <= 1 && r.v.value.quanta().abs() <= 1);

        c.key("z");
        let other = (600.0, 500.0);
        c.pointer_down(other, Button::Left, Mods::default());
        c.pointer_up(other);
        assert_eq!(c.grid.plane.zero, at, "pinned");
    }

    #[test]
    fn a_drag_is_not_a_click() {
        let mut c = controls();
        let zero = c.grid.plane.zero;
        c.pointer_down((300.0, 650.0), Button::Left, Mods::default());
        c.pointer_move((340.0, 650.0));
        assert!(!c.pointer_up((340.0, 650.0)));
        assert_eq!(c.grid.plane.zero, zero);
    }

    #[test]
    fn orbit_keeps_the_pivot_on_screen() {
        let mut c = controls();
        let px = (600.0, 500.0);
        let (_, pivot) = c.plane_point(px).unwrap();
        c.pointer_down(px, Button::Middle, Mods::default());
        c.pointer_move((660.0, 470.0));
        c.pointer_up((660.0, 470.0));
        let (x, y) = c.camera.project(pivot).unwrap();
        assert!(
            (x - 600.0).abs() < 0.5 && (y - 500.0).abs() < 0.5,
            "{x},{y}"
        );
    }

    #[test]
    fn keys_switch_units_grid_projection() {
        let mut c = controls();
        assert!(c.status().starts_with("imperial · grid"));
        c.key("u");
        assert_eq!(c.grid.system, System::Metric);
        assert!(c.status().starts_with("metric"));
        c.key("g");
        assert!(c.status().contains("grid off"));
        c.key("o");
        assert!(c.status().contains("orthographic"));
        c.key("t");
        // Straight down: the plane's normal points at the eye.
        assert!(c.camera.forward().dot(DVec3::NEG_Z) > 0.999);
        assert!(!c.key("q"));
    }

    #[test]
    fn page_keys_raise_and_lower_a_free_work_plane() {
        let mut c = controls();
        let before = c.grid.plane;
        let step = c.snap_step();
        assert!(c.key("PageUp"));
        let n = before.normal();
        let moved = (c.grid.plane.zero.q() - before.zero.q()).dot(n);
        assert!((moved - step.quanta() as f64).abs() < 1.0, "moved {moved} q, step {step:?}");
        assert_eq!(c.grid.plane.reference, None);
        assert_eq!(c.grid.mode, crate::grid::ZeroMode::Pinned);
        c.key("PageDown");
        assert!((c.grid.plane.zero.q() - before.zero.q()).length() < 1.0);
    }

    #[test]
    fn a_scene_is_framed_and_a_click_on_a_part_hooks_the_grid_to_it() {
        use crate::scene::{Level, Node, Piece, Prim, Scene, Tone, at};
        let block = Node {
            key: "b".into(),
            label: "Block".into(),
            level: Level::Part,
            tone: Tone::Concrete,
            parent: None,
            frame: at(LVec3::new(
                Length::feet(40),
                Length::feet(30),
                Length::feet(1),
            )),
            pieces: vec![Piece::add(
                Prim::Box {
                    half: [Length::feet(2), Length::feet(2), Length::feet(1)],
                },
                crate::Frame::IDENTITY,
            )],
        };
        let mut c = controls();
        c.set_scene(Scene {
            open_px: Vec::new(),
            name: "s".into(),
            up: [0.0, 0.0, 1.0],
            nodes: vec![block.clone()],
            notes: vec![],
            ..Default::default()
        });
        // Framed: the block is in the middle of the window.
        let (x, y) = c.camera.project(block.frame.pos).unwrap();
        assert!(
            (x - 500.0).abs() < 5.0 && (y - 400.0).abs() < 5.0,
            "{x},{y}"
        );
        // Click its top: the grid lies on it, zero at a top corner.
        let top = block.frame.pos + LVec3::new(Length::ZERO, Length::ZERO, Length::feet(1));
        let px = c.camera.project(top).unwrap();
        c.pointer_down(px, Button::Left, Mods::default());
        assert!(c.pointer_up(px));
        assert_eq!(c.picked, Some(0));
        assert_eq!(c.grid.plane.zero.z, Length::feet(2));
        assert!(c.grid_reach().is_some());
        assert!(c.status().ends_with("on Block"));
    }
}
