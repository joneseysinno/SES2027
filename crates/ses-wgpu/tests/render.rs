//! Draw real frames on whatever GPU the machine has (a software one,
//! lavapipe, on CI and in containers) and look at the pixels.
//!
//! Skips, with a note, when no adapter exists. Set `SES_WGPU_SHOTS=<dir>`
//! to also write each frame as a PPM picture.

use glam::DVec3;
use ses_units::{Length, System};
use ses_view::{Camera, Grid, LVec3, Projection, WorkPlane};
use ses_wgpu::{FrameGpu, FrameInputs, Loupe, Offscreen, Theme};

const SIZE: (u32, u32) = (800, 600);

fn gpu() -> Option<Offscreen> {
    let instance = ses_wgpu::instance();
    match pollster::block_on(ses_wgpu::open(&instance, None)) {
        Ok((_, device, queue)) => Some(Offscreen::new(device, queue)),
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    }
}

fn floor(zero: LVec3, system: System) -> Grid {
    Grid::new(WorkPlane::new(zero, DVec3::X, DVec3::Y, None), system)
}

fn plan(over: LVec3, height_ft: i64) -> Camera {
    let eye = over + LVec3::new(Length::ZERO, Length::ZERO, Length::feet(10));
    Camera::looking_at(
        eye,
        over,
        DVec3::Y,
        Projection::Ortho {
            height: Length::feet(height_ft).quanta() as f64,
        },
        (SIZE.0 as f64, SIZE.1 as f64),
    )
}

struct Shot {
    rgba: Vec<u8>,
}

impl Shot {
    fn px(&self, x: f64, y: f64) -> [u8; 3] {
        let (x, y) = (x.round() as usize, y.round() as usize);
        let i = (y * SIZE.0 as usize + x) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]]
    }
    /// Brightness 0..765.
    fn lum(&self, x: f64, y: f64) -> u32 {
        self.px(x, y).iter().map(|&c| c as u32).sum()
    }
}

fn draw(gpu: &mut Offscreen, name: &str, inputs: FrameInputs<'_>) -> Shot {
    let frame = FrameGpu::new(&inputs);
    let rgba = gpu.render(SIZE, &frame, inputs.theme.background);
    if let Ok(dir) = std::env::var("SES_WGPU_SHOTS") {
        let mut ppm = format!("P6 {} {} 255\n", SIZE.0, SIZE.1).into_bytes();
        for p in rgba.chunks(4) {
            ppm.extend_from_slice(&p[..3]);
        }
        std::fs::write(format!("{dir}/{name}.ppm"), ppm).unwrap();
    }
    Shot { rgba }
}

fn inputs<'a>(camera: &'a Camera, grid: &'a Grid, pivot: LVec3) -> FrameInputs<'a> {
    FrameInputs {
        camera,
        grid,
        pivot,
        cursor: None,
        loupe: None,
        dpr: 1.0,
        theme: Theme::DARK,
    }
}

#[test]
fn plan_view_draws_lines_and_the_zero() {
    let Some(mut gpu) = gpu() else { return };
    let over = LVec3::new(Length::feet(3), Length::feet(2), Length::ZERO);
    let cam = plan(over, 8);
    let grid = floor(LVec3::ZERO, System::Imperial);
    let shot = draw(&mut gpu, "plan", inputs(&cam, &grid, over));

    let bg = shot.lum(1.0, 1.0);
    // The zero line x = 0 is drawn in the zero colour (blue leads).
    let (zx, _) = cam.project(LVec3::ZERO).unwrap();
    let z = shot.px(zx, 300.0);
    assert!(z[2] > z[0] + 60, "zero line at x={zx}: {z:?}");
    // A coarse line (1 ft at 8 ft per 600 px: levels 3", 6", 1') is brighter
    // than the middle of a 3" cell.
    let (lx, _) = cam
        .project(LVec3::new(Length::feet(4), Length::ZERO, Length::ZERO))
        .unwrap();
    let (cx, _) = cam
        .project(LVec3::new(
            Length::feet(4) + Length::inch_fraction(3, 2),
            Length::ZERO,
            Length::ZERO,
        ))
        .unwrap();
    assert!(shot.lum(lx, 160.0) > bg + 150, "1' line");
    assert!(shot.lum(cx, 160.0) < bg + 20, "mid-cell is background");
}

#[test]
fn lines_stay_put_a_million_feet_from_the_zero() {
    let Some(mut gpu) = gpu() else { return };
    let far = Length::feet(1_000_000);
    let over = LVec3::new(far + Length::inches(5), far, Length::ZERO);
    let cam = plan(over, 8);
    let grid = floor(LVec3::ZERO, System::Imperial);
    let shot = draw(&mut gpu, "far", inputs(&cam, &grid, over));
    let bg = shot.lum(1.0, 1.0);
    // The 1' line just right of centre lands on its exact pixel.
    let (lx, _) = cam
        .project(LVec3::new(far + Length::feet(1), far, Length::ZERO))
        .unwrap();
    assert!(shot.lum(lx, 160.0) > bg + 150, "line at {lx}");
    assert!(shot.lum(lx + 4.0, 160.0) < bg + 20);
}

#[test]
fn turning_the_grid_off_leaves_the_board() {
    let Some(mut gpu) = gpu() else { return };
    let over = LVec3::ZERO;
    let cam = plan(over, 8);
    let mut grid = floor(LVec3::ZERO, System::Metric);
    grid.toggle();
    let shot = draw(&mut gpu, "off", inputs(&cam, &grid, over));
    let bg = shot.px(1.0, 1.0);
    assert!(shot.rgba.chunks(4).all(|p| p[..3] == bg));
}

#[test]
fn perspective_and_loupe() {
    let Some(mut gpu) = gpu() else { return };
    let pivot = LVec3::new(Length::feet(6), Length::feet(4), Length::ZERO);
    let eye = LVec3::new(Length::feet(-6), Length::feet(-10), Length::feet(9));
    let cam = Camera::looking_at(
        eye,
        pivot,
        DVec3::Z,
        Projection::Perspective {
            fov_y: 45f64.to_radians(),
        },
        (SIZE.0 as f64, SIZE.1 as f64),
    );
    let grid = floor(LVec3::ZERO, System::Imperial);
    let mut i = inputs(&cam, &grid, pivot);
    let shot = draw(&mut gpu, "perspective", i);
    // Above the horizon is empty board.
    assert_eq!(shot.px(400.0, 2.0), shot.px(1.0, 1.0));

    let cursor = cam.project(pivot).unwrap();
    i.cursor = Some(cursor);
    i.loupe = Some(Loupe::default());
    let with_loupe = draw(&mut gpu, "loupe", i);
    // The rim is drawn in the loupe colour (red leads).
    let rim = with_loupe.px(cursor.0 + 70.0, cursor.1);
    assert!(rim[0] > rim[2] + 60, "rim {rim:?}");
    // Light version for the docs.
    i.theme = Theme::LIGHT;
    draw(&mut gpu, "loupe-light", i);
}
