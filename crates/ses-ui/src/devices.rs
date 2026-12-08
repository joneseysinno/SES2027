//! Input devices the platform reads outside the webview, such as a 3D
//! mouse (3Dconnexion SpaceMouse). The desktop shell reads the device on
//! its own thread and [`publish`]es each reading here; screens that care
//! (the drafting window) look at the latest one. On the web nothing
//! publishes, so nothing happens.
//!
//! Plain `std`, no Dioxus, so a reader thread can call it.

use std::sync::Mutex;

/// A 3D mouse's state: each axis -1..1 in the screen's terms (x right,
/// y up, z toward you; rotations about those), and its buttons as bits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SixDofReading {
    /// "SpaceMouse Compact", for the status line.
    pub device: String,
    pub t: [f64; 3],
    pub r: [f64; 3],
    pub buttons: u32,
}

static LATEST: Mutex<Option<SixDofReading>> = Mutex::new(None);

/// The device's state now (called by the reader thread). `None` when the
/// device went away.
pub fn publish(reading: Option<SixDofReading>) {
    if let Ok(mut l) = LATEST.lock() {
        *l = reading;
    }
}

/// The latest state, if a 3D mouse is connected.
pub fn six_dof() -> Option<SixDofReading> {
    LATEST.lock().ok().and_then(|l| l.clone())
}
