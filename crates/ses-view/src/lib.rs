//! The drafting window's maths, with no GPU: everything here runs and is
//! tested natively, and the renderer (`ses-wgpu`) only draws what it says.
//!
//! The rule that shapes it all: **the camera is the origin**. Positions are
//! exact [`LVec3`]s relative to a focus part (view state, never stored).
//! Every frame the camera's position is subtracted in integers, and only the
//! small difference becomes a float. CPU work (picking, the grid plane,
//! snapping) happens in eye-relative f64; the GPU gets eye-relative f32 in
//! millimetres. Big numbers never reach the GPU.
//!
//! * [`frame`]: a part's place relative to the focus, and refocusing.
//! * [`camera`]: orbit about the cursor, zoom to the cursor, pan, rays.
//! * [`controls`]: the wheel aims at the part and keeps [`controls::RADIUS`]
//!   off it, then the lens zooms (ADR 0145).
//! * [`flight`]: going to another view.
//! * [`glass`]: the second camera, a circle at the cursor.
//! * [`angle`]: the best angle on a few parts.
//! * [`grid`]: the work plane, its zero (follow or pinned), levels and
//!   the small numbers the grid shader needs.
//! * [`readout`]: the talking grid's tape reading.
//! * [`pick`]: exact CPU ray march over part fields.
//! * [`snap`]: snapping that proposes relationships, never coordinates.
//! * [`make`]: tools that draw new parts and relationships (ADR 0027).
//! * [`opening`]: a door or window placed along a wall (ADR 0177).
//! * [`handles`]: points the host says can be dragged (ADR 0095).
//! * [`graph3d`]: the 3D graph editor's window maths (ADRs 0114–0116).
//! * [`Controls::six_dof`]: a 3D mouse (SpaceMouse) drives the camera.

pub mod angle;
pub mod camera;
pub mod controls;
pub mod flight;
pub mod frame;
pub mod glass;
pub mod graph3d;
pub mod grid;
pub mod handles;
pub mod lvec;
pub mod make;
pub mod nodes;
pub mod opening;
pub mod pick;
pub mod readout;
pub mod scene;
pub mod sixdof;
pub mod snap;
pub mod underlay;

pub use camera::{Camera, Projection, Ray};
pub use controls::{Button, Controls, Mods};
pub use glass::{Glass, GlassView};
pub use frame::Frame;
pub use handles::{Grab, Handle};
pub use angle::{Subject, best_angle};
pub use grid::{Grid, GridUniforms, PlanePoint, WorkPlane, ZeroMode};
pub use lvec::LVec3;
pub use make::{DrawPlane, Made, Outline, RelMode, Seg, Tool};
pub use pick::{BoxField, Field, Hit, PartRef};
pub use readout::Readout;
pub use scene::{About, Kept, Level, Node, Piece, Pocket, Prim, Scene, SceneLink, ScenePick, Section2, Tone};
pub use sixdof::SixDof;
pub use snap::{Candidate, FaceRef, Proposal, SnapKind};

/// Millimetres per quantum, for the f32 numbers the GPU receives.
pub const MM_PER_Q: f64 = 1.0 / ses_units::length::Q_PER_MM as f64;
