//! [`FrameGpu`]: everything the shaders read for one frame, built on the
//! CPU from the exact camera and grid (ses-view). No GPU needed to test.

use bytemuck::{Pod, Zeroable};
use ses_units::{Length, System};
use ses_view::{Camera, Grid, LVec3, MM_PER_Q, Projection};

/// Colours, straight (not premultiplied) RGBA 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub background: [f32; 4],
    pub line: [f32; 4],
    /// The zero lines: where the grid is hooked to a face or node.
    pub zero: [f32; 4],
    pub loupe: [f32; 4],
}

impl Theme {
    /// Dark drafting board, the default.
    pub const DARK: Theme = Theme {
        background: [0.090, 0.098, 0.114, 1.0],
        line: [0.78, 0.82, 0.90, 1.0],
        zero: [0.36, 0.67, 1.0, 0.95],
        loupe: [1.0, 0.80, 0.35, 0.9],
    };
    /// Paper.
    pub const LIGHT: Theme = Theme {
        background: [0.976, 0.973, 0.961, 1.0],
        line: [0.20, 0.24, 0.32, 1.0],
        zero: [0.05, 0.40, 0.85, 0.95],
        loupe: [0.85, 0.45, 0.0, 0.9],
    };
}

/// The magnifier that follows the cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loupe {
    /// Radius in CSS pixels.
    pub radius_px: f32,
    /// How much nearer it looks. 4 shows the next finer level for every
    /// step of either ladder (the widest gap between steps is ×5).
    pub magnify: f32,
}

impl Default for Loupe {
    fn default() -> Self {
        Loupe {
            radius_px: 70.0,
            magnify: 4.0,
        }
    }
}

/// What a frame is drawn from.
#[derive(Clone, Copy, Debug)]
pub struct FrameInputs<'a> {
    pub camera: &'a Camera,
    pub grid: &'a Grid,
    /// The point the zoom is judged at (what the user is looking at).
    pub pivot: LVec3,
    /// Cursor in CSS pixels, when over the window.
    pub cursor: Option<(f64, f64)>,
    pub loupe: Option<Loupe>,
    /// Framebuffer pixels per CSS pixel. The camera's size is in CSS px.
    pub dpr: f64,
    /// How far the grid reaches from its zero (when hooked to a face);
    /// `None` reaches to the horizon.
    pub reach: Option<Length>,
    pub theme: Theme,
}

/// The uniform block, laid out as `struct Frame` in `grid.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct FrameGpu {
    pub view_proj: [[f32; 4]; 4],
    pub right: [f32; 4],
    pub up: [f32; 4],
    pub fwd: [f32; 4],
    pub viewport: [f32; 4],
    pub cursor: [f32; 4],
    pub anchor: [f32; 4],
    pub u: [f32; 4],
    pub v: [f32; 4],
    pub steps: [f32; 4],
    pub flags: [f32; 4],
    pub line_color: [f32; 4],
    pub zero_color: [f32; 4],
    pub loupe_color: [f32; 4],
}

/// The ladder step just finer than `step` (the loupe's extra level); the
/// finest step stays itself.
pub fn finer_step(system: System, step: Length) -> Length {
    let ladder = system.ladder();
    match ladder.iter().position(|s| *s == step) {
        Some(i) if i > 0 => ladder[i - 1],
        _ => step,
    }
}

impl FrameGpu {
    pub fn new(i: &FrameInputs<'_>) -> FrameGpu {
        let cam = i.camera;
        let g = i.grid.uniforms(cam, i.pivot);
        let levels = i.grid.levels(cam, i.pivot);
        let finer = finer_step(i.grid.system, levels[0]);
        let (ortho, scale) = match cam.projection {
            Projection::Ortho { height } => (1.0, (height * MM_PER_Q / 2.0) as f32),
            Projection::Perspective { fov_y } => (0.0, (fov_y / 2.0).tan() as f32),
        };
        let aspect = (cam.size.0 / cam.size.1.max(1.0)) as f32;
        let dpr = i.dpr as f32;
        let v3 = |v: glam::DVec3, w: f32| {
            let v = v.as_vec3();
            [v.x, v.y, v.z, w]
        };
        let (cx, cy, over) = match i.cursor {
            Some((x, y)) => (x as f32 * dpr, y as f32 * dpr, 1.0),
            None => (0.0, 0.0, 0.0),
        };
        let (loupe_r, magnify) = match i.loupe {
            Some(l) => (l.radius_px * dpr, l.magnify.max(1.0)),
            None => (0.0, 1.0),
        };
        let (zu, zv, zero_near) = match g.zero_mm {
            Some([u, v]) => (u, v, 1.0),
            None => (0.0, 0.0, 0.0),
        };
        let mm = |s: Length| (s.quanta() as f64 * MM_PER_Q) as f32;
        FrameGpu {
            view_proj: cam.view_proj().to_cols_array_2d(),
            right: v3(cam.right(), scale),
            up: v3(cam.cam_up(), aspect),
            fwd: v3(cam.forward(), ortho),
            viewport: [
                (cam.size.0 * i.dpr) as f32,
                (cam.size.1 * i.dpr) as f32,
                loupe_r,
                magnify,
            ],
            cursor: [cx, cy, over, dpr],
            anchor: [
                g.anchor_mm.x,
                g.anchor_mm.y,
                g.anchor_mm.z,
                if g.on { 1.0 } else { 0.0 },
            ],
            u: [g.u.x, g.u.y, g.u.z, zu],
            v: [g.v.x, g.v.y, g.v.z, zv],
            steps: [mm(finer), g.steps_mm[0], g.steps_mm[1], g.steps_mm[2]],
            flags: [zero_near, i.reach.map(mm).unwrap_or(0.0), 0.0, 0.0],
            line_color: i.theme.line,
            zero_color: i.theme.zero,
            loupe_color: i.theme.loupe,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use ses_view::WorkPlane;

    fn setup(eye: LVec3) -> (Camera, Grid) {
        let target = eye - LVec3::new(Length::ZERO, Length::ZERO, Length::feet(10));
        let cam = Camera::looking_at(
            eye,
            target,
            DVec3::Y,
            Projection::Ortho {
                height: Length::feet(8).quanta() as f64,
            },
            (1000.0, 800.0),
        );
        let grid = Grid::new(
            WorkPlane::new(LVec3::ZERO, DVec3::X, DVec3::Y, None),
            System::Imperial,
        );
        (cam, grid)
    }

    #[test]
    fn block_matches_the_shader_layout() {
        // 4x4 matrix + 13 vec4s, 16-byte aligned throughout.
        assert_eq!(std::mem::size_of::<FrameGpu>(), 64 + 13 * 16);
    }

    #[test]
    fn frame_numbers_are_small_and_in_framebuffer_pixels() {
        let far = Length::feet(1_000_000);
        let eye = LVec3::new(far, far, Length::feet(10));
        let (cam, grid) = setup(eye);
        let f = FrameGpu::new(&FrameInputs {
            camera: &cam,
            grid: &grid,
            pivot: eye - LVec3::new(Length::ZERO, Length::ZERO, Length::feet(10)),
            cursor: Some((10.0, 20.0)),
            loupe: Some(Loupe::default()),
            dpr: 2.0,
            reach: None,
            theme: Theme::DARK,
        });
        assert_eq!(f.viewport[..2], [2000.0, 1600.0]);
        assert_eq!(f.cursor, [20.0, 40.0, 1.0, 2.0]);
        assert_eq!(f.viewport[2], 140.0);
        assert!(f.anchor[0].abs() <= f.steps[3] && f.anchor[1].abs() <= f.steps[3]);
        assert_eq!(f.flags[0], 0.0, "zero is a million feet away");
        assert_eq!(f.fwd[3], 1.0, "orthographic");
        // Steps nest: loupe step divides fine, fine divides middle, ...
        for w in f.steps.windows(2) {
            assert_eq!((w[1] / w[0]).fract(), 0.0, "{:?}", f.steps);
        }
    }

    #[test]
    fn loupe_reaches_one_step_finer() {
        assert_eq!(
            finer_step(System::Imperial, Length::inches(1)),
            Length::inch_fraction(1, 2)
        );
        assert_eq!(finer_step(System::Metric, Length::mm(10)), Length::mm(5));
        let finest = System::Metric.ladder()[0];
        assert_eq!(finer_step(System::Metric, finest), finest);
    }
}
