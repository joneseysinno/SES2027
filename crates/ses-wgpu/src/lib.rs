//! The drafting window's GPU side (ADR 0025).
//!
//! ses-view owns the exact maths (camera, grid levels, readouts, picking);
//! this crate turns one frame of it into small eye-relative f32 numbers
//! ([`FrameGpu`]) and draws them with wgpu: WebGPU in a browser or webview,
//! Vulkan / Metal / DX12 natively. There is no WebGL path.
//!
//! What is drawn so far: the work-plane grid (three nested levels that fade
//! with zoom, the zero lines where the grid is hooked, and a loupe that
//! magnifies around the cursor to show the next finer level). Parts join in
//! step 4.

pub mod frame;
pub mod render;

pub use frame::{FrameGpu, FrameInputs, Loupe, Theme, finer_step};
pub use render::{DEPTH_FORMAT, Error, GridPass, Offscreen, Renderer, Window, instance, open};
