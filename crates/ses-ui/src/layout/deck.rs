//! The command wheel and the search over every page (ADR 0229), as over the
//! 3D window (ADR 0187).
//!
//! A page says its commands once, in `Page { commands }`, and they show in
//! the dock along its bottom. The wheel (right click) and the search
//! (Ctrl+K) offer those same buttons: they read them off the page when they
//! open and press the one that is chosen. So a page never lists a command
//! twice, and what they offer is always what the dock shows, dimmed ones
//! too.

use dioxus::document;
use dioxus::prelude::*;
use serde::Deserialize;

/// One thing the wheel or the search can do.
#[derive(Clone, PartialEq, Debug, Deserialize)]
struct Item {
    /// Its place in what the page's script is holding.
    at: usize,
    name: String,
    /// The path of its icon, in a 24 by 24 box.
    #[serde(default)]
    icon: String,
    #[serde(default)]
    off: bool,
    /// A command of this page, not a place to go.
    #[serde(default)]
    here: bool,
}

#[derive(Clone, PartialEq, Debug, Deserialize)]
#[serde(tag = "open", rename_all = "lowercase")]
enum Asked {
    Wheel { x: f64, y: f64, items: Vec<Item> },
    Find { items: Vec<Item> },
}

/// The wheel has eight places; the last is always the search over all.
const SPOKES: usize = 7;
const ALL_ICON: &str = "M5 5h.1M12 5h.1M19 5h.1M5 12h.1M12 12h.1M19 12h.1M5 19h.1M12 19h.1M19 19h.1";
const DOT: &str = "M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4z";

/// The 3D window and drawings on a sheet have a right click of their own, and
/// so do a box being typed in, picked words and a link.
const DECK_JS: &str = r#"
if (window.sesDeckStop) window.sesDeckStop();
const seen = function (e) { return e.offsetParent !== null && e.getClientRects().length > 0; };
const words = function (e) { return (e.getAttribute("aria-label") || e.innerText || e.textContent || "").trim().replace(/\s+/g, " "); };
const read = function (from, here) {
  const p = from.querySelector("svg path");
  return { el: from, name: words(from), icon: p ? p.getAttribute("d") : "", off: !!from.disabled, here: here };
};
const commands = function () {
  return Array.from(document.querySelectorAll(".page-dock button, .page-dock a, .page-dock label.btn")).filter(seen).map(function (b) { return read(b, true); });
};
const places = function () {
  const had = new Set(), out = [];
  // The suite's own screens before the rest of the app.
  [".rail-side .ribbon-link, .beside .dk-rail button, .ribbon .ribbon-link", ".sidebar a[href]:not(.brand)"].forEach(function (q) {
    document.querySelectorAll(q).forEach(function (b) {
      const r = read(b, false), n = r.name || b.title;
      if (!n || had.has(n)) return;
      had.add(n); r.name = n; out.push(r);
    });
  });
  return out;
};
let held = [];
const tell = function (open, list, more) {
  held = list.filter(function (r) { return r.name; });
  dioxus.send(Object.assign({ open: open, items: held.map(function (r, at) { return { at: at, name: r.name, icon: r.icon || "", off: r.off, here: r.here }; }) }, more || {}));
};
window.sesDeck = {
  run: function (at) { const r = held[at]; if (r && r.el.isConnected && !r.el.disabled) { r.el.click(); r.el.focus({ preventScroll: true }); } },
  find: function () { tell("find", commands().concat(places())); }
};
const own = "input,textarea,select,[contenteditable],a[href],canvas,.dw3,.sh-view,.sh-board,.g3-view,.sc-sheet,.sc-draw,.sk-over,.lk-back,.ctx-backdrop,.ctx-menu,.deck";
const menu = function (e) {
  if (e.defaultPrevented || document.querySelector(".dw3-full")) return;
  const t = e.target && e.target.closest ? e.target : null;
  if (!t || t.closest(own) || !t.closest(".main") || String(window.getSelection() || "")) return;
  e.preventDefault();
  // What this page can do, then the suite's other screens.
  tell("wheel", commands().concat(places()).slice(0, 7), { x: e.clientX, y: e.clientY });
};
const key = function (e) {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== "k" || document.querySelector(".dw3-full")) return;
  e.preventDefault();
  window.sesDeck.find();
};
document.addEventListener("contextmenu", menu);
document.addEventListener("keydown", key);
window.sesDeckStop = function () { document.removeEventListener("contextmenu", menu); document.removeEventListener("keydown", key); };
await new Promise(function () {});
"#;

/// Over the pages of a window; the shell draws one.
#[component]
pub fn Deck() -> Element {
    let mut asked = use_signal(|| None::<Asked>);
    let mut typed = use_signal(String::new);
    let mut at = use_signal(|| 0usize);
    use_future(move || async move {
        let mut page = document::eval(DECK_JS);
        while let Ok(now) = page.recv::<Asked>().await {
            typed.set(String::new());
            at.set(0);
            asked.set(Some(now));
        }
    });
    let mut run = move |place: usize| {
        asked.set(None);
        document::eval(&format!("window.sesDeck && window.sesDeck.run({place});"));
    };
    let look_up = move |_| {
        asked.set(None);
        document::eval("window.sesDeck && window.sesDeck.find();");
    };
    let shut = move |_| asked.set(None);
    let now = asked.read().clone();
    match now {
        None => rsx! {},
        Some(Asked::Wheel { x, y, items }) => rsx! {
            div { class: "deck",
                onkeydown: move |e| if e.key() == Key::Escape { asked.set(None) },
                button { class: "dk-veil clear", tabindex: "-1", "aria-label": "Close the wheel",
                    onclick: shut, oncontextmenu: move |e| { e.prevent_default(); asked.set(None); } }
                div { class: "dk-wheel", role: "menu", "aria-label": "Commands",
                    style: "left: clamp(152px, {x}px, calc(100% - 152px)); top: clamp(152px, {y}px, calc(100% - 152px))",
                    for (i, c) in items.into_iter().take(SPOKES).enumerate() {
                        button { key: "{i}", class: "dk-cmd", role: "menuitem", style: spoke(i), disabled: c.off,
                            onclick: move |_| run(c.at),
                            Mark { d: c.icon.clone() }
                            span { "{c.name}" }
                        }
                    }
                    button { class: "dk-cmd all", role: "menuitem", style: spoke(SPOKES), onclick: look_up,
                        Mark { d: ALL_ICON }
                        span { "All" }
                    }
                    button { class: "hub", onclick: shut, onmounted: move |e| async move { let _ = e.set_focus(true).await; }, "Close" }
                }
            }
        },
        Some(Asked::Find { items }) => {
            let hits = matching(&items, &typed());
            let here = at().min(hits.len().saturating_sub(1));
            let chosen = hits.get(here).filter(|h| !h.off).map(|h| h.at);
            let last = hits.len().saturating_sub(1);
            rsx! {
                div { class: "deck",
                    button { class: "dk-veil", tabindex: "-1", "aria-label": "Close the search", onclick: shut }
                    div { class: "dk-find", role: "dialog", "aria-label": "Find a command or a page",
                        onkeydown: move |e| match e.key() {
                            Key::Escape => asked.set(None),
                            Key::ArrowDown => { e.prevent_default(); at.set((here + 1).min(last)); }
                            Key::ArrowUp => { e.prevent_default(); at.set(here.saturating_sub(1)); }
                            Key::Enter => { e.prevent_default(); if let Some(c) = chosen { run(c); } }
                            _ => {}
                        },
                        // Nothing is saved from here, and it must take the
                        // keys at once, so it is a bare box.
                        input { r#type: "text", placeholder: "Find a command or a page", autocomplete: "off",
                            onmounted: move |e| async move { let _ = e.set_focus(true).await; },
                            oninput: move |e| { typed.set(e.value()); at.set(0); } }
                        ul {
                            if hits.is_empty() {
                                li { class: "none", "Nothing here is called that." }
                            }
                            for (i, h) in hits.into_iter().enumerate() {
                                li { key: "{h.at}",
                                    button { class: if i == here { "on" } else { "" }, disabled: h.off, tabindex: "-1", onclick: move |_| run(h.at),
                                        Mark { d: h.icon.clone() }
                                        span { "{h.name}" }
                                        i {}
                                        kbd { if h.here { "this page" } else { "go to" } }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Mark(d: String) -> Element {
    let d = if d.is_empty() { DOT.to_string() } else { d };
    rsx! { svg { class: "ic", view_box: "0 0 24 24", "aria-hidden": "true", path { d } } }
}

/// Clockwise from the top, as round the cursor in the 3D window.
fn spoke(i: usize) -> String {
    let a = i as f64 * std::f64::consts::FRAC_PI_4;
    format!("left: {:.1}px; top: {:.1}px", 150.0 + 105.0 * a.sin(), 150.0 - 105.0 * a.cos())
}

/// What was typed, best first: names that start so, then a word that does,
/// then any that hold it. The page's own commands come before places.
fn matching(items: &[Item], typed: &str) -> Vec<Item> {
    let t = typed.trim().to_lowercase();
    let mut hits: Vec<(u8, &Item)> = items
        .iter()
        .filter_map(|i| {
            let name = i.name.to_lowercase();
            let rank = if t.is_empty() || name.starts_with(&t) {
                0
            } else if name.split(' ').any(|w| w.starts_with(&t)) {
                1
            } else if name.contains(&t) {
                2
            } else {
                return None;
            };
            Some((rank, i))
        })
        .collect();
    hits.sort_by_key(|(rank, i)| (*rank, !i.here));
    hits.into_iter().map(|(_, i)| i.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(at: usize, name: &str, here: bool) -> Item {
        Item { at, name: name.into(), icon: String::new(), off: false, here }
    }

    #[test]
    fn a_command_is_found_by_its_start_then_a_word_then_any_part() {
        let all = [item(0, "Contacts", false), item(1, "New contact", true), item(2, "Add task", true)];
        let names = |t: &str| matching(&all, t).into_iter().map(|i| i.name).collect::<Vec<_>>();
        assert_eq!(names("con"), ["Contacts", "New contact"]);
        assert_eq!(names("ask"), ["Add task"]);
        assert_eq!(names(""), ["New contact", "Add task", "Contacts"], "this page's own first");
        assert!(names("beam").is_empty());
    }

    #[test]
    fn what_the_page_sends_is_read() {
        let wheel = r#"{"open":"wheel","x":10,"y":20.5,"items":[{"at":0,"name":"Save","icon":"M0 0","off":true,"here":true}]}"#;
        let Ok(Asked::Wheel { items, .. }) = serde_json::from_str::<Asked>(wheel) else { panic!("not a wheel") };
        assert!(items[0].off && items[0].here);
        assert!(matches!(serde_json::from_str(r#"{"open":"find","items":[]}"#), Ok(Asked::Find { .. })));
    }

    #[test]
    fn the_first_command_is_up_and_all_is_upper_left() {
        assert_eq!(spoke(0), "left: 150.0px; top: 45.0px");
        assert_eq!(spoke(SPOKES), "left: 75.8px; top: 75.8px");
    }
}
