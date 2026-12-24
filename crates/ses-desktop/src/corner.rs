//! The window the corner timer sits in (ADR 0161): small, without a frame,
//! on top of other programs. What it shows is `suite_plan_ui::Corner`.
//!
//! Whether it is shown, and where, belongs to this computer's screens, so it
//! is one line of text beside `server.url` (`settings::CornerPlace`).
//!
//! The window is as tall as what it shows. In the lower half of a screen its
//! bottom edge stays put as that changes, in the upper half its top does, so
//! it never grows off the screen.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use dioxus::desktop::tao::dpi::{PhysicalPosition, PhysicalSize};
use dioxus::desktop::{DesktopContext, LogicalSize, WindowBuilder, WindowCloseBehaviour};
use dioxus::prelude::*;
use ses_ports::Principal;
use ses_ports::client::ApiClient;
use ses_ui::WindowRequest;

use crate::settings::{self, CornerPlace, Spot};
use crate::windows::{WindowRoot, WindowRootProps};

const WIDTH: f64 = 300.0;
const HEIGHT: f64 = 170.0;
/// Room left at the bottom of the screen for the taskbar, and at the side.
const TASKBAR: f64 = 60.0;
const SIDE: f64 = 16.0;

static OPEN: AtomicBool = AtomicBool::new(false);
/// Asks the open window to close.
static HIDE: AtomicBool = AtomicBool::new(false);

/// The switch in the sidebar.
#[derive(Clone)]
pub struct CornerSwitch {
    pub shown: Signal<bool>,
    open: Rc<dyn Fn()>,
}

impl PartialEq for CornerSwitch {
    fn eq(&self, o: &Self) -> bool {
        self.shown == o.shown
    }
}

impl CornerSwitch {
    pub fn flip(&self) {
        let show = !OPEN.load(Ordering::SeqCst);
        remember(show);
        if show {
            (self.open)();
        } else {
            HIDE.store(true, Ordering::SeqCst);
        }
    }
}

/// Called once under the signed-in shell. Opens the window if it was shown
/// when the app was last used here.
pub fn provide(principal: Principal) {
    let api = use_context::<ApiClient>();
    let mut shown = use_signal(|| false);
    let switch = use_context_provider(|| CornerSwitch {
        shown,
        open: Rc::new(move || open(&api, &principal)),
    });
    use_hook(|| {
        if settings::corner().is_some_and(|c| c.shown) {
            (switch.open)();
        }
    });
    use_future(move || async move {
        loop {
            let now = OPEN.load(Ordering::SeqCst);
            if *shown.peek() != now {
                shown.set(now);
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    });
}

fn remember(shown: bool) {
    let was = settings::corner().unwrap_or_default();
    settings::save_corner(CornerPlace { shown, ..was });
}

fn open(api: &ApiClient, principal: &Principal) {
    if OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    HIDE.store(false, Ordering::SeqCst);
    let main = dioxus::desktop::window();
    let mut window = WindowBuilder::new()
        .with_title("SES timer")
        .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
        .with_decorations(false)
        // GTK sizes a window that cannot be resized by its own rules.
        .with_resizable(cfg!(target_os = "linux"))
        .with_always_on_top(true)
        .with_visible_on_all_workspaces(true)
        .with_focused(false);
    #[cfg(windows)]
    {
        use dioxus::desktop::tao::platform::windows::WindowBuilderExtWindows;
        window = window.with_skip_taskbar(true);
    }
    #[cfg(target_os = "linux")]
    {
        use dioxus::desktop::tao::platform::unix::WindowBuilderExtUnix;
        window = window.with_skip_taskbar(true);
    }
    if let Some(at) = place(&main) {
        window = window.with_position(at);
    }
    let req = WindowRequest {
        title: "SES timer".into(),
        width: WIDTH,
        height: HEIGHT,
        body: Rc::new(move || rsx! { CornerWindow { main: Main(main.clone()) } }),
    };
    let props = WindowRootProps { api: api.clone(), principal: principal.clone(), req };
    let dom = VirtualDom::new_with_props(WindowRoot, props);
    let _ = dioxus::desktop::window().new_window(dom, crate::base_config().with_window(window));
}

/// Where it was left, if that is still on a screen; else the lower right.
fn place(main: &DesktopContext) -> Option<PhysicalPosition<i32>> {
    let screens: Vec<_> = main.window.available_monitors().map(|m| (m.position(), m.size(), m.scale_factor())).collect();
    if let Some(spot) = settings::corner().and_then(|c| c.at) {
        let on = screens.iter().find(|(p, s, k)| on_screen((p.x, p.y), (s.width, s.height), spot, *k));
        if let Some((_, _, k)) = on {
            return Some(PhysicalPosition::new(spot.left, spot.top((HEIGHT * k) as i32)));
        }
    }
    let m = main.window.current_monitor().or_else(|| main.window.primary_monitor())?;
    let (p, s, k) = (m.position(), m.size(), m.scale_factor());
    Some(PhysicalPosition::new(
        p.x + s.width as i32 - ((WIDTH + SIDE) * k) as i32,
        p.y + s.height as i32 - ((HEIGHT + TASKBAR) * k) as i32,
    ))
}

/// Where the window is, by the edge that stays put.
fn spot(window: &DesktopContext) -> Option<Spot> {
    let at = window.outer_position().ok()?;
    let tall = window.outer_size().height as i32;
    let upper = window.current_monitor().is_some_and(|m| in_upper_half(at.y, tall, m.position().y, m.size().height));
    Some(Spot { left: at.x, edge: if upper { at.y } else { at.y + tall }, upper })
}

fn in_upper_half(top: i32, tall: i32, screen_top: i32, screen_tall: u32) -> bool {
    top + tall / 2 < screen_top + screen_tall as i32 / 2
}

/// Whether enough of the edge that stays put is on this screen to grab it.
fn on_screen(origin: (i32, i32), size: (u32, u32), spot: Spot, scale: f64) -> bool {
    let left = spot.left;
    let bottom = if spot.upper { spot.edge + (HEIGHT * scale) as i32 } else { spot.edge };
    let grab = (80.0 * scale) as i32;
    let wide = (WIDTH * scale) as i32;
    left + wide - grab >= origin.0
        && left + grab <= origin.0 + size.0 as i32
        && bottom - grab >= origin.1
        && bottom <= origin.1 + size.1 as i32
}

/// The main window's handle, for bringing it forward.
#[derive(Clone)]
struct Main(DesktopContext);

impl PartialEq for Main {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

#[component]
fn CornerWindow(main: Main) -> Element {
    suite_plan_ui::provide_timer();
    let window = dioxus::desktop::use_window();
    use_drop(|| OPEN.store(false, Ordering::SeqCst));
    // The spot the person chose, which a change of height must not move.
    let chosen = use_hook(|| Rc::new(Cell::new(None::<Spot>)));

    // Remember where it is put, and hear the sidebar's switch.
    use_future({
        let (window, chosen) = (window.clone(), chosen.clone());
        move || {
            let (window, chosen) = (window.clone(), chosen.clone());
            async move {
                let mut before = None;
                loop {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    if HIDE.swap(false, Ordering::SeqCst) {
                        window.set_close_behavior(WindowCloseBehaviour::WindowCloses);
                        window.close();
                    }
                    // Only once it is at rest: not halfway through a drag or
                    // a change of height.
                    let Some(at) = spot(&window) else { continue };
                    let tall = window.outer_size().height as i32;
                    let now = Some((at, tall));
                    // Growing past the middle of the screen is not a move.
                    let top = at.top(tall);
                    let moved = chosen.get().is_none_or(|c| c.left != at.left || c.top(tall) != top);
                    if now == before && moved {
                        chosen.set(Some(at));
                        settings::save_corner(CornerPlace { shown: true, at: Some(at) });
                    }
                    before = now;
                }
            }
        }
    });

    let fit = {
        let window = window.clone();
        move |height: f64| {
            let k = window.scale_factor();
            let new = PhysicalSize::new((WIDTH * k).round() as u32, (height * k).ceil() as u32);
            if new.height == 0 || new == window.inner_size() {
                return;
            }
            let at = chosen.get().or_else(|| spot(&window));
            window.set_inner_size(new);
            if let Some(at) = at {
                window.set_outer_position(PhysicalPosition::new(at.left, at.top(new.height as i32)));
            }
        }
    };
    rsx! {
        suite_plan_ui::Corner {
            on_height: fit,
            on_drag: { let w = window.clone(); move |_| w.drag() },
            on_main: move |_| {
                main.0.window.set_minimized(false);
                main.0.window.set_focus();
            },
            on_close: move |_| {
                remember(false);
                window.set_close_behavior(WindowCloseBehaviour::WindowCloses);
                window.close();
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Spot, in_upper_half, on_screen};

    #[test]
    fn a_place_on_a_screen_that_is_gone_is_not_used() {
        let low = |left, edge| Spot { left, edge, upper: false };
        let screen = |l, b| on_screen((0, 0), (1920, 1080), low(l, b), 1.0);
        assert!(screen(1604, 1020));
        assert!(screen(0, 200));
        assert!(!screen(2500, 1020), "it was on a second monitor");
        assert!(!screen(1604, 1500));
        assert!(!screen(-290, 1020), "too little left to grab");
        assert!(on_screen((1920, 0), (1920, 1080), low(2500, 1020), 1.0));
        assert!(on_screen((0, 0), (1920, 1080), Spot { left: 10, edge: 0, upper: true }, 1.0));
    }

    #[test]
    fn the_edge_nearest_the_screens_stays_put() {
        assert!(in_upper_half(0, 170, 0, 1080));
        assert!(!in_upper_half(850, 170, 0, 1080));
        assert_eq!(Spot { left: 0, edge: 1020, upper: false }.top(400), 620);
        assert_eq!(Spot { left: 0, edge: 10, upper: true }.top(400), 10);
    }
}
