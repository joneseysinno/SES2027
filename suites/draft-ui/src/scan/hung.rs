//! Checking a set where its sheets hang (ADR 0190). The review's plan lies
//! over the 3D window and goes with its camera, so a sheet is zoomed, moved
//! and turned like the model, and every check tool works on it there. This
//! says where a plan lies and draws the bars over it; the review itself is
//! the one in [`super`].

use dioxus::prelude::*;
use ses_ports::NodeRef;
use suite_draft::dto::SheetDto;
use suite_draft::scan::{ScanViewDto, is_layout};

use crate::docks::Icon;

/// What the 3D window tells the review that lies over it.
#[derive(Clone, PartialEq, Debug)]
pub struct Hung {
    pub project: NodeRef,
    pub canvas: &'static str,
    /// The sheets hung in the model, this set's among them.
    pub sheets: Vec<SheetDto>,
    /// The model is in the window, so its camera stays where it is put.
    pub ready: bool,
    /// Room for a panel on each side.
    pub wide: bool,
    /// The other sets that can be checked.
    pub sets: Vec<(NodeRef, String)>,
}

/// Where a plan lies: its zero, and its across and up directions, inches.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lies {
    zero: [f64; 3],
    u: [f64; 3],
    v: [f64; 3],
}

impl Lies {
    fn at(&self, x_ft: f64, y_ft: f64) -> [f64; 3] {
        [0, 1, 2].map(|k| self.zero[k] + (self.u[k] * x_ft + self.v[k] * y_ft) * 12.0)
    }

    /// Its zero, 100 ft across and 100 ft up: what the page needs to lay
    /// the plan under the camera.
    pub fn marks(&self) -> [f64; 9] {
        let [a, b, c] = [self.at(0.0, 0.0), self.at(100.0, 0.0), self.at(0.0, 100.0)];
        [a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]]
    }
}

/// Where `view` lies in the model: on its hung sheet; else over the highest
/// plan of its set that hangs, as the set lines them up; else on the ground.
pub fn lies(view: &ScanViewDto, views: &[ScanViewDto], sheets: &[SheetDto]) -> Lies {
    let hung = |v: &ScanViewDto| {
        let id = format!("plan:{}", v.id);
        sheets.iter().find(|s| s.id == id).map(|s| Lies { zero: s.zero_in, u: s.u, v: s.v })
    };
    if let Some(l) = hung(view) {
        return l;
    }
    let beside = views.iter().filter_map(|v| Some((v, hung(v)?))).max_by(|a, b| a.1.zero[2].total_cmp(&b.1.zero[2]));
    match beside {
        Some((v, l)) => Lies { zero: l.at(view.offset[0] - v.offset[0], view.offset[1] - v.offset[1]), ..l },
        None => Lies { zero: [0.0; 3], u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] },
    }
}

/// The level `view` hangs from, if it does.
pub fn level_of(view: &ScanViewDto, sheets: &[SheetDto]) -> Option<String> {
    let id = format!("plan:{}", view.id);
    sheets.iter().find(|s| s.id == id).map(|s| s.level.clone())
}

/// Turn the camera square to the plan, all of it in the part of the window
/// no panel covers.
pub fn look(canvas: &str, l: &Lies, size_ft: [f64; 2], sides: [f64; 2]) {
    let corner = l.zero;
    let (u, v) = (l.u, l.v);
    document::eval(&format!(
        r#"const c = document.getElementById("{canvas}"), w = window.sesWgpu && window.sesWgpu["{canvas}"];
if (c && w) {{
  const W = c.clientWidth, H = c.clientHeight, L = {left}, R = {right}, T = 124, B = 112;
  // The paper runs a few feet past what is drawn.
  const pw = {pw}, ph = {ph}, s = Math.min(Math.max(W - L - R, 120) / (pw + 96), Math.max(H - T - B, 120) / (ph + 96));
  const x = pw / 2 - (L + (W - L - R) / 2) / s, y = ph / 2 - (B + (H - T - B) / 2) / s;
  const u = {u:?}, v = {v:?}, o = {corner:?}, fw = W / s, fh = H / s;
  const at = o.map(function (q, k) {{ return q + u[k] * (x + fw * 0.05 / 1.1) + v[k] * (y + fh * 0.05 / 1.1); }});
  w.look_square(at[0], at[1], at[2], u[0], u[1], u[2], v[0], v[1], v[2], fw / 1.1, fh / 1.1);
}}"#,
        left = sides[0],
        right = sides[1],
        pw = size_ft[0].max(1.0) * 12.0,
        ph = size_ft[1].max(1.0) * 12.0,
    ));
}

/// Bring what is picked into the picture, if it is not.
pub fn bring() {
    document::eval("const h = document.getElementById('ck-paper'); if (h && h.bring) h.bring();");
}

/// Tip the sheet back, to see what stands on it.
pub fn tip(canvas: &str) {
    document::eval(&format!("const w = window.sesWgpu && window.sesWgpu['{canvas}']; if (w) w.turn(-90, -170);"));
}

/// Two fingers on `el` carry and zoom what the canvas `c` of window `w`
/// shows. `before` runs once as the second finger comes down.
pub(crate) const PINCH_JS: &str = r#"
  const pinches = function (el, c, w, before) {
    const down = new Map();
    let held = null;
    const mid = function () {
      const p = [...down.values()], r = c.getBoundingClientRect();
      return { x: (p[0].x + p[1].x) / 2 - r.left, y: (p[0].y + p[1].y) / 2 - r.top, d: Math.max(Math.hypot(p[0].x - p[1].x, p[0].y - p[1].y), 1) };
    };
    const stop = function (e) { e.preventDefault(); e.stopImmediatePropagation(); };
    el.addEventListener("pointerdown", function (e) {
      if (e.pointerType !== "touch" || !e.isTrusted) return;
      if (e.isPrimary) { down.clear(); held = null; }
      down.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (down.size === 2) { before(); held = mid(); }
      if (down.size > 1) stop(e);
    }, true);
    window.addEventListener("pointermove", function (e) {
      if (!down.has(e.pointerId) || !el.isConnected) return;
      down.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (!held) return;
      stop(e);
      if (down.size !== 2) return;
      const m = mid();
      w.pinch(held.x, held.y, m.x, m.y, m.d / held.d);
      held = m;
    }, true);
    const up = function (e) {
      if (!down.delete(e.pointerId)) return;
      if (held) stop(e);
      if (!down.size) held = null;
    };
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", up, true);
  };
"#;

/// Lay the plan under the camera on every frame, and pass on what moves the
/// camera: the wheel, the middle and right buttons, two fingers. Sends how
/// many ft of the plan a pixel is, each time it changes by much.
pub fn follow_camera(canvas: &str) -> document::Eval {
    document::eval(&format!(
        r#"{PINCH_JS}
const c = document.getElementById("{canvas}"), host = document.getElementById("ck-paper");
if (c && host && !host.dataset.tied) {{
  host.dataset.tied = "1";
  const w = window.sesWgpu["{canvas}"];
  let was = "", said = 0, soon = null;
  // The buttons and handles keep their size at once; where they go waits
  // until the zoom rests.
  const near = function (ft) {{
    host.style.setProperty("--ft-px", ft);
    clearTimeout(soon);
    if (Math.abs(ft / said - 1) > 0.05) soon = setTimeout(function () {{ said = ft; dioxus.send(ft); }}, 120);
  }};
  const lay = function () {{
    if (!host.isConnected || !window.sesWgpu || window.sesWgpu["{canvas}"] !== w) return;
    const g = document.getElementById("sc-plan-in");
    if (g && g.dataset.at) {{
      const p = w.to_screen(new Float64Array(JSON.parse(g.dataset.at))), k = Number(g.dataset.flip);
      if (p.length === 6) {{
        const ux = (p[2] - p[0]) / 100, uy = (p[3] - p[1]) / 100, vx = (p[4] - p[0]) / 100, vy = (p[5] - p[1]) / 100;
        const m = "matrix(" + [ux, uy, -vx, -vy, p[0] + k * vx, p[1] + k * vy].join(" ") + ")";
        if (m !== was || g.getAttribute("transform") !== m) {{ g.setAttribute("transform", m); was = m; near(1 / Math.max(Math.hypot(ux, uy), 1e-6)); }}
        host.style.visibility = "visible";
      }}
    }}
    requestAnimationFrame(lay);
  }};
  lay();
  // What was picked by a key or a button is carried into the picture when
  // it is out of it or under a panel.
  host.bring = function () {{
    setTimeout(function () {{
      const b = host.querySelector(".sc-chip");
      if (!b) return;
      const p = b.getBoundingClientRect(), r = c.getBoundingClientRect(), x = p.x + p.width / 2 - r.left, y = p.y + p.height / 2 - r.top;
      const box = function (s) {{ const e = document.querySelector(s); return e && e.getBoundingClientRect(); }};
      const l = box(".dk-box.l"), k = box(".dk-box.r"), x0 = l ? l.right - r.left : 0, x1 = k ? k.left - r.left : r.width;
      if (x1 - x0 < 160) return;
      if (x > x0 + 40 && x < x1 - 40 && y > 120 && y < r.height - 100) return;
      w.pinch(x, y, (x0 + x1) / 2, r.height / 2, 1);
    }}, 60);
  }};
  host.addEventListener("wheel", function (e) {{
    e.preventDefault();
    c.dispatchEvent(new WheelEvent("wheel", {{ deltaY: e.deltaY, deltaMode: e.deltaMode, clientX: e.clientX, clientY: e.clientY }}));
  }}, {{ passive: false }});
  // The window's canvas takes the pointer from here, so it hears the rest
  // of the drag itself.
  host.addEventListener("pointerdown", function (e) {{
    if (e.button !== 1 && e.button !== 2) return;
    e.preventDefault(); e.stopPropagation();
    c.dispatchEvent(new PointerEvent("pointerdown", {{ button: e.button, buttons: e.buttons, clientX: e.clientX, clientY: e.clientY, shiftKey: e.shiftKey, pointerId: e.pointerId, pointerType: e.pointerType }}));
  }}, true);
  host.addEventListener("contextmenu", function (e) {{ e.preventDefault(); }});
  let at = null;
  host.addEventListener("pointerdown", function (e) {{ if (e.isPrimary) at = e; }}, true);
  pinches(host, c, w, function () {{
    // What the first finger had begun ends where it began.
    if (at) window.dispatchEvent(new PointerEvent("pointerup", {{ clientX: at.clientX, clientY: at.clientY, pointerId: 0 }}));
  }});
  await new Promise(function () {{}});
}}"#
    ))
}

/// The plan in hand, how much of it is left, and the way to the next.
#[component]
pub fn SheetBar(
    title: String,
    left: usize,
    at: usize,
    of: usize,
    standing: bool,
    /// The model is being brought up to the checks.
    busy: bool,
    on_go: EventHandler<usize>,
    on_stand: EventHandler<()>,
    on_done: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "dk-follow ck-bar", role: "toolbar", "aria-label": "The sheet being checked",
            button { "aria-label": "The sheet before", title: "The sheet before", disabled: at == 0 || busy, onclick: move |_| on_go.call(at.saturating_sub(1)), Icon { d: "M15 5l-7 7 7 7" } }
            div { class: "what",
                b { "{title}" }
                span { if busy { "Putting it in the model…" } else if left == 0 { "Sheet {at + 1} of {of}, all checked" } else { "Sheet {at + 1} of {of}, {left} left to check" } }
            }
            button { "aria-label": "The next sheet", title: "The next sheet", disabled: at + 1 >= of || busy, onclick: move |_| on_go.call(at + 1), Icon { d: "M9 5l7 7-7 7" } }
            button { class: if standing { "on" } else { "" }, "aria-label": "See it standing", "aria-pressed": if standing { "true" } else { "false" }, title: "Tip the sheet back and see what stands on it", disabled: busy, onclick: move |_| on_stand.call(()),
                Icon { d: "M4 8l8-4 8 4-8 4zM4 8v8l8 4 8-4V8M12 12v8" }
            }
            button { class: "done", disabled: busy, title: "Put what was checked in the model and go back to it", onclick: move |_| on_done.call(()), "Done" }
        }
    }
}

/// Nothing to check yet, or at all.
#[component]
pub fn Waiting(message: String, on_done: EventHandler<()>) -> Element {
    rsx! {
        div { class: "dk-follow ck-bar", "data-check": "true",
            div { class: "what", "{message}" }
            button { class: "done", onclick: move |_| on_done.call(()), "Back to the model" }
        }
    }
}

/// One of the check's commands along the bottom.
#[component]
pub fn Do(name: String, icon: &'static str, tip: String, #[props(default)] on: bool, #[props(default)] off: bool, onclick: EventHandler<()>) -> Element {
    rsx! {
        button { class: if on { "dk-cmd on" } else { "dk-cmd" }, disabled: off, title: "{tip}", onclick: move |_| onclick.call(()),
            Icon { d: icon }
            span { "{name}" }
        }
    }
}

/// How a set's plans are named in its list.
pub fn short(v: &ScanViewDto) -> String {
    if is_layout(&v.title) {
        return "All proposed structure".into();
    }
    let t = v.title.split('(').next().unwrap_or("").trim();
    match (t.is_empty(), v.sheet.is_empty()) {
        (true, _) => format!("Plan on page {}", v.page),
        (_, true) => t.into(),
        _ => format!("{} {t}", v.sheet),
    }
}

pub const CSS: &str = r#"
.ck-save { position: absolute; right: 62px; top: 10px; height: 40px; z-index: 6; display: flex; align-items: center; color: #e9eef5; font-size: 13px; }
#ck-paper { position: absolute; inset: 0; z-index: 2; visibility: hidden; }
#ck-paper .sc-draw { position: absolute; inset: 0; border: 0; border-radius: 0; background: none; box-shadow: none; }
#ck-paper .sc-left-count { display: none; }
.ck-save button { min-height: 32px; border-radius: 9px; border: 1px solid rgba(255,255,255,.16); background: rgba(24,28,35,.8); color: inherit; box-shadow: none; }
.dw3:has(#ck-paper) :is(.dk-dock .dk-cmd, .dk-rail button, .dk-who):not(.on) { background: rgba(24,28,35,.86); }
.dk-box .btn:not(.primary), .dk-box .eng-info, .sc-doing .btn:not(.primary) { background: rgba(255,255,255,.08); border-color: rgba(255,255,255,.18); color: inherit; }
.dk-box .btn:not(.primary):hover { background: rgba(255,255,255,.16); }
.dw3:has(#ck-paper) :is(.dk-top button, .dk-top .name) { background: rgba(24,28,35,.86); opacity: 1; }
.dw3:has(#ck-paper) .dk-top .name { padding: 9px 12px; border-radius: 12px; }
.dw3:has([data-check]) .dw3-status, .dw3:has([data-check]) .dw3-chip, .ck-save .save-status.ok { display: none; }
.dk-sheet.ck-add { z-index: 7; }
#ck-paper svg { touch-action: none; }
.dk-follow.ck-bar { border-color: rgba(240,181,69,.55); }
.dk-follow.ck-bar .what { flex-basis: 250px; }
.dk-follow > button.done { background: var(--hot); color: #17191d; font-weight: 600; padding: 0 16px; }
.dk-follow > button.done:not(:disabled):hover { background: #ffc964; }
.dw3-full .sc-doing { position: absolute; left: 50%; top: 122px; transform: translateX(-50%); z-index: 5; margin: 0; width: max-content; max-width: min(620px, calc(100% - 24px)); padding: 8px 12px; border-radius: 12px; background: rgba(24,28,35,.93); border: 1px solid var(--edge); font-size: 13px; }
.dw3-full .sc-doing input { background: #12151a; color: #e9eef5; border: 1px solid rgba(255,255,255,.2); border-radius: 6px; }
.dw3-full .sc-shape, .dw3-full .sc-learnt.differs { color: #ffcf8a; }
.dk-box .sc-learn { border: 0; padding: 0; margin: 4px 0; } .dk-box .sc-learn .chip { background: none; color: inherit; }
.dk-box .sc-left-list, .dk-box .sc-props, .dk-box .sc-tools { font-size: 13px; padding-left: 0; padding-right: 0; }
.dk-box .sc-prop { grid-template-columns: minmax(0, 1fr); gap: 1px; } .dk-box .sc-src { justify-self: end; padding: 1px 8px; }
.dk-box .sc-only { position: static; background: none; padding-left: 0; }
.dk-box .sc-mini { grid-template-columns: 56px minmax(0, 1fr) 40px; padding: 6px 0; }
.dk-box .sc-learn-row select { max-width: 100%; }
.ck-acts { display: grid; gap: 6px; }
.ck-acts > * { width: 100%; box-sizing: border-box; min-height: 36px; display: flex; align-items: center; justify-content: flex-start; text-align: left; gap: 6px; padding: 6px 12px; border-radius: 9px; border: 1px solid rgba(255,255,255,.16); background: rgba(255,255,255,.06); color: inherit; font: inherit; cursor: pointer; }
.ck-acts > *:hover { background: rgba(255,255,255,.13); }
.ck-acts > :disabled { opacity: .4; cursor: default; }
.ck-flat { position: absolute; inset: 58px 12px 12px; z-index: 20; overflow: auto; padding: 12px; border-radius: 14px; background: #fff; color: #1d2530; --view-h: calc(100vh - 60px); }
.dk-sheet .sc-palette { display: block; padding: 0 14px 12px; }
.dk-sheet .sc-palette > b { display: none; }
.dk-sheet .sc-palette .grp { display: flex; gap: 6px; margin-top: 10px; }
.dk-sheet .sc-palette .grp > .muted { flex: 0 0 86px; font-size: 13px; color: var(--soft); }
.dk-sheet .dw-chip { font-size: 13px; padding: 7px 12px; border-radius: 9px; color: #e9eef5; background: rgba(255,255,255,.07); border-color: rgba(255,255,255,.16); }
.dk-sheet .dw-chip:hover { background: rgba(255,255,255,.16); }
.dk-sheet .dw-chip.on { background: var(--hot); border-color: var(--hot); color: #17191d; }
@media (max-width: 839px) { .dk-follow.ck-bar .what > * { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; } .dw3-full .sc-doing { width: calc(100% - 16px); max-width: none; box-sizing: border-box; } .dk-follow > button.done { padding: 0 10px; } }
@media (max-width: 599px) { .dk-sheet .sc-palette .grp > .muted { flex-basis: 100%; } .ck-flat { inset: 56px 0 0; border-radius: 14px 14px 0 0; } }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn view(n: u128, offset: [f64; 2]) -> ScanViewDto {
        ScanViewDto {
            id: NodeRef::new(1, n),
            sheet: "A2".into(),
            page: 1,
            title: "MAIN FLOOR PLAN (900 S.F.)".into(),
            scale_text: String::new(),
            source: "cad".into(),
            size: [30.0, 20.0],
            notes: vec![],
            lines: vec![],
            finds: vec![],
            offset,
            file: String::new(),
        }
    }

    #[test]
    fn a_plan_lies_on_its_sheet_or_lined_up_over_one_that_hangs() {
        let (main, roof) = (view(1, [2.0, 0.0]), view(2, [5.0, 1.0]));
        let all = [main.clone(), roof.clone()];
        let sheet = SheetDto {
            id: format!("plan:{}", main.id),
            level: "L1".into(),
            title: String::new(),
            kind: "plan".into(),
            corner_in: [0.0; 3],
            zero_in: [40.0, 8.0, 120.0],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            size_in: [360.0, 240.0],
            lines: vec![],
        };
        let hung = [sheet];
        assert_eq!(lies(&main, &all, &hung).marks()[..3], [40.0, 8.0, 120.0]);
        // Three feet over and one up from the plan that hangs.
        assert_eq!(lies(&roof, &all, &hung).marks()[..3], [76.0, 20.0, 120.0]);
        assert_eq!(level_of(&main, &hung).as_deref(), Some("L1"));
        assert_eq!(level_of(&roof, &hung), None);
        // Nothing hangs yet: on the ground, square.
        assert_eq!(lies(&roof, &all, &[]).marks(), [0.0, 0.0, 0.0, 1200.0, 0.0, 0.0, 0.0, 1200.0, 0.0]);
        assert_eq!(short(&main), "A2 MAIN FLOOR PLAN");
    }
}
