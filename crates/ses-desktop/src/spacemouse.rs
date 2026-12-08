//! A 3Dconnexion SpaceMouse, read straight from USB (ADR 0027).
//!
//! The desktop app opens the first 3D mouse it finds (3Dconnexion's and
//! Logitech's vendor ids, HID usage "multi-axis controller") on its own
//! thread and publishes each reading through `ses_ui::devices`, where the
//! drafting window picks it up. No 3Dconnexion SDK or driver is needed,
//! and their driver's settings (speed, button maps) do not apply: SES has
//! its own speed slider.
//!
//! Reports (the same for wired, wireless and the Enterprise): id 1 holds
//! the translation as three little-endian i16s (newer devices put the
//! rotation in the same report, 12 bytes), id 2 the rotation, id 3 the
//! buttons as bits. Raw axes are x right, y toward you, z down; they are
//! turned here into the window's x right, y up, z toward you.
//!
//! Linux: the user needs read access to the device's `/dev/hidraw*`
//! (a udev rule; see docs/architecture/drafting-window.md). macOS: the
//! 3Dconnexion driver keeps the device to itself, so quit 3DxWare first.

use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use ses_ui::devices::{SixDofReading, publish};

const VENDORS: [u16; 2] = [0x256f, 0x046d];
/// HID generic desktop page, multi-axis controller.
const USAGE_PAGE: u16 = 0x01;
const USAGE: u16 = 0x08;
/// Full deflection, in device counts.
const FULL: f64 = 350.0;

/// Start reading in the background (does nothing without a device; looks
/// again every few seconds, so plugging one in later works).
pub fn start() {
    if std::env::var_os("SES_NO_SPACEMOUSE").is_some() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("spacemouse".into())
        .spawn(run);
}

fn find(api: &mut HidApi) -> Option<(HidDevice, String)> {
    let _ = api.refresh_devices();
    let info = api.device_list().find(|d| {
        VENDORS.contains(&d.vendor_id()) && d.usage_page() == USAGE_PAGE && d.usage() == USAGE
    })?;
    let name = info
        .product_string()
        .map(str::to_string)
        .unwrap_or_else(|| "3D mouse".into());
    match info.open_device(api) {
        Ok(dev) => Some((dev, name)),
        Err(e) => {
            eprintln!("SES: found {name} but could not open it: {e}");
            None
        }
    }
}

fn run() {
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("SES: no USB HID access, so no 3D mouse ({e})");
            return;
        }
    };
    loop {
        let Some((dev, name)) = find(&mut api) else {
            std::thread::sleep(Duration::from_secs(3));
            continue;
        };
        let mut state = SixDofReading {
            device: name,
            ..Default::default()
        };
        publish(Some(state.clone()));
        let mut buf = [0u8; 64];
        loop {
            match dev.read_timeout(&mut buf, 250) {
                Ok(0) => continue,
                Ok(n) => {
                    if read_report(&buf[..n], &mut state) {
                        publish(Some(state.clone()));
                    }
                }
                Err(_) => break,
            }
        }
        // Unplugged: say so, then look again.
        publish(None);
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn axis(b: &[u8], i: usize) -> f64 {
    let v = i16::from_le_bytes([b[1 + 2 * i], b[2 + 2 * i]]) as f64;
    (v / FULL).clamp(-1.0, 1.0)
}

/// Raw (x right, y toward you, z down) to the window's (x right, y up,
/// z toward you). The same turn applies to rotations.
fn to_screen(raw: [f64; 3]) -> [f64; 3] {
    [raw[0], -raw[2], raw[1]]
}

/// Apply one report. True when the state changed.
fn read_report(b: &[u8], s: &mut SixDofReading) -> bool {
    let before = s.clone();
    match b.first() {
        Some(1) if b.len() >= 13 => {
            s.t = to_screen([axis(b, 0), axis(b, 1), axis(b, 2)]);
            s.r = to_screen([axis(b, 3), axis(b, 4), axis(b, 5)]);
        }
        Some(1) if b.len() >= 7 => s.t = to_screen([axis(b, 0), axis(b, 1), axis(b, 2)]),
        Some(2) if b.len() >= 7 => s.r = to_screen([axis(b, 0), axis(b, 1), axis(b, 2)]),
        Some(3) if b.len() >= 2 => {
            let mut bits = 0u32;
            for (k, byte) in b[1..b.len().min(5)].iter().enumerate() {
                bits |= (*byte as u32) << (8 * k);
            }
            s.buttons = bits;
        }
        _ => {}
    }
    *s != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(id: u8, v: [i16; 3]) -> Vec<u8> {
        let mut b = vec![id];
        for x in v {
            b.extend_from_slice(&x.to_le_bytes());
        }
        b
    }

    #[test]
    fn reports_turn_into_screen_axes() {
        let mut s = SixDofReading::default();
        // Push right, pull toward you, press down.
        assert!(read_report(&report(1, [350, 175, 350]), &mut s));
        assert_eq!(s.t, [1.0, -1.0, 0.5]);
        // Twist (about raw z, down): about the screen's up, other way.
        read_report(&report(2, [0, 0, 175]), &mut s);
        assert_eq!(s.r, [0.0, -0.5, 0.0]);
        // Buttons.
        read_report(&[3, 0b10, 0], &mut s);
        assert_eq!(s.buttons, 2);
        // A combined report (newer devices).
        let mut b = report(1, [0, 0, -350]);
        b.extend(report(0, [350, 0, 0])[1..].iter());
        read_report(&b, &mut s);
        assert_eq!(s.t, [0.0, 1.0, 0.0]);
        assert_eq!(s.r, [1.0, 0.0, 0.0]);
        // Out of range clamps.
        read_report(&report(1, [2000, 0, 0]), &mut s);
        assert_eq!(s.t[0], 1.0);
    }
}
