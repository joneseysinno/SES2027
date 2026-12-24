//! The drafting window's GPU side (ADR 0025).
//!
//! ses-view owns the exact maths (camera, grid levels, readouts, picking);
//! this crate turns one frame of it into small eye-relative f32 numbers
//! ([`FrameGpu`]) and draws them with wgpu: WebGPU in a browser or webview,
//! Vulkan / Metal / DX12 natively. There is no WebGL path.
//!
//! What is drawn: parts, ray-marched through their own fields (no meshes;
//! ADR 0026), and the work-plane grid (three nested levels that fade with
//! zoom, the zero lines where the grid is hooked), the lines a tool is
//! drawing (ADR 0027), and a second camera's picture in a circle ([`glass`],
//! ADR 0145).
//!
//! The node editor (ADR 0038) draws here too: [`graph`] takes the shapes
//! `ses_graphview::draw` makes from a scene. The 3D graph editor (ADR 0112)
//! draws with [`graph3d`]: nodes and links in two instanced draws.

pub mod frame;
pub mod glass;
pub mod graph;
pub mod graph3d;
pub mod lines;
pub mod parts;
pub mod render;

pub use glass::GlassGpu;
pub use frame::{FrameGpu, FrameInputs, Theme};
pub use lines::{LineGpu, LinesPass};
pub use parts::{InstGpu, PieceGpu, ScenePack, tone_color};
pub use graph::{GraphRenderer, GraphWindow};
pub use graph3d::{GraphPass, LinkGpu, NodeGpu, Shape};
pub use render::{
    DEPTH_FORMAT, Error, FrameBlock, GridPass, OFFSCREEN_FORMAT, Offscreen, Renderer, Window,
    instance, open, read_back, surface_config,
};
