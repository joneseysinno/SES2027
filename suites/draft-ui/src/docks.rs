//! What lies over the 3D window (ADR 0187): the see-through icons down both
//! edges, the lists they open, the commands along the bottom, the wheel at
//! the cursor, the search and the full list. These only show and ask; the
//! window does.

use dioxus::prelude::*;
use suite_draft::dto::{DrawnDto, DrawnSystemDto, DrawnThingDto, LevelWordsDto};

use crate::commands::{CMDS, Cmd, Side, Tab, Tree, cmd, find};
use crate::nest::{Group, Nest, Row};
use crate::verify_panel::says;

pub(crate) const DOCKS_CSS: &str = r#"
.main:has(.dw3-full) { padding: 0; gap: 0; }
.app:has(.dw3-full) { position: relative; }
.app:has(.dw3-full) > .sidebar { position: absolute; left: 0; top: 0; bottom: 0; z-index: 60; transform: translateX(-102%); visibility: hidden; transition: transform .18s ease-out, visibility .18s; }
.app:has(.dw3-full.menu) > .sidebar { transform: none; visibility: visible; box-shadow: 0 0 60px rgba(0,0,0,.55); }
.dw3-full.dw3-wrap { display: block; }
.dw3-full .dw3 { height: var(--view-h, 100vh); min-height: 0; border-radius: 0; color: #e9eef5; font-size: 13px; --hot: #f0b545; --soft: #a3aebd; --edge: rgba(255,255,255,.13); }
.dw3-full .dw3 canvas { touch-action: none; }
.dw3-full .dw3 svg.ic { fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; display: block; }
.dw3-full .dw3-status { left: 50%; transform: translateX(-50%); bottom: 84px; max-width: calc(100% - 150px); text-align: center; color: #cfd6df; background: rgba(15,18,22,.55); border-radius: 8px; padding: 1px 9px; }
.dw3-full .dw3-said { left: 50%; transform: translateX(-50%); bottom: 106px; background: rgba(15,18,22,.86); border-radius: 10px; padding: 7px 13px; font-size: 13px; max-width: calc(100% - 150px); width: max-content; z-index: 4; text-align: center; }
.dk-err { position: absolute; left: 50%; transform: translateX(-50%); top: 60px; z-index: 6; max-width: 420px; }
.dk-veil { position: absolute; inset: 0; z-index: 55; border: 0; padding: 0; background: rgba(0,0,0,.35); cursor: default; }
.dk-top { position: absolute; top: 10px; left: 10px; right: 10px; z-index: 5; display: flex; gap: 6px; align-items: center; pointer-events: none; }
.dk-top > * { pointer-events: auto; }
.dk-top .gap { flex: 1; pointer-events: none; }
.dk-top button { height: 40px; min-width: 40px; display: grid; place-items: center; border: 1px solid transparent; border-radius: 12px; background: rgba(24,28,35,.42); color: inherit; opacity: .82; cursor: pointer; padding: 0 8px; font: inherit; }
.dk-top button svg { width: 22px; height: 22px; }
.dk-top button:hover, .dk-top button:focus-visible { opacity: 1; background: rgba(70,80,98,.85); }
.dk-top .name { font-weight: 600; font-size: 14px; text-shadow: 0 1px 3px #000; padding: 0 6px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; pointer-events: none; }
.dk-top .crumb { background: rgba(240,181,69,.16); border: 1px solid rgba(240,181,69,.55); border-radius: 12px; padding: 0 4px 0 12px; height: 40px; display: flex; align-items: center; gap: 4px; color: #ffd98d; white-space: nowrap; min-width: 0; }
.dk-top .crumb span { overflow: hidden; text-overflow: ellipsis; }
.dk-top .crumb { min-width: 0; }
.dk-top .crumb button { height: 32px; background: none; flex: none; }
.dk-rail { position: absolute; top: 50%; transform: translateY(-50%); display: grid; gap: 8px; z-index: 5; }
.dk-rail.l { left: 10px; } .dk-rail.r { right: 10px; }
.dk-rail button { position: relative; width: 48px; height: 48px; padding: 0; border-radius: 14px; border: 1px solid transparent; background: rgba(24,28,35,.42); color: #e9eef5; display: grid; place-items: center; opacity: .82; cursor: pointer; transition: opacity .15s, background .15s; }
.dk-rail svg { width: 28px; height: 28px; filter: drop-shadow(0 1px 2px rgba(0,0,0,.8)); }
.dk-rail button:hover, .dk-rail button:focus-visible { opacity: 1; background: rgba(70,80,98,.85); }
.dk-rail button.live { opacity: .95; color: var(--hot); border-color: rgba(240,181,69,.55); }
.dk-rail button.on { opacity: 1; color: #17191d; background: var(--hot); }
.dk-rail button.on svg { filter: none; }
.dk-rail .tip { position: absolute; left: 56px; top: 50%; transform: translateY(-50%); background: #0f1216; border-radius: 8px; padding: 6px 11px; white-space: nowrap; font-size: 13px; opacity: 0; pointer-events: none; transition: opacity .12s; }
.dk-rail.r .tip { left: auto; right: 56px; }
.dk-rail .tip kbd { font: inherit; color: var(--soft); margin-left: 9px; }
.dk-rail button:hover .tip, .dk-rail button:focus-visible .tip { opacity: 1; }
.dk-rail button.on .tip { display: none; }
.dk-box { position: absolute; top: 60px; bottom: 100px; width: 310px; z-index: 5; display: flex; flex-direction: column; background: rgba(24,28,35,.93); border: 1px solid var(--edge); border-radius: 16px; overflow: hidden; --panel: #20252d; --card: #20252d; --line: rgba(255,255,255,.14); --muted: #a3aebd; --text: #e9eef5; --btn-hover: #2b323d; --info-tint: #26303f; color: #e9eef5; }
.dk-box.l { left: 68px; } .dk-box.r { right: 68px; width: 340px; }
.dk-box > h3 { margin: 0; padding: 12px 8px 8px 16px; font-size: 16px; display: flex; align-items: center; justify-content: space-between; flex: none; color: inherit; }
.dk-box > h3 button { border: 0; background: none; color: var(--soft); width: 36px; height: 32px; cursor: pointer; font-size: 14px; border-radius: 8px; }
.dk-box > h3 button:hover { background: rgba(255,255,255,.1); color: inherit; }
.dk-box .in { overflow: auto; padding: 0 12px 14px; flex: 1; min-height: 0; scrollbar-color: #4a5361 transparent; }
.dk-box .dw3-side { width: auto; max-height: none; overflow: visible; }
.dk-box .lib-tabs { background: #1b2027; top: 0; }
.dk-box input, .dk-box select, .dk-box textarea { background: #12151a; color: #e9eef5; border: 1px solid rgba(255,255,255,.2); border-radius: 6px; }
.dk-box input::placeholder { color: #8792a2; }
.dk-box .dw-chip { color: inherit; }
.dk-box .dw-chip:not(:disabled):hover { background: #333c49; }
.dk-box .dw-chip.on { background: var(--hot); border-color: var(--hot); color: #17191d; }
.dk-box .dw3-flag, .dk-box .lib-wrong { color: #ff9d85; }
.dk-box .dw3-changed { color: #8ec1ff; }
.dk-box .lib-card .line, .dk-box .lib-card .side, .dk-box .lib-card .top { stroke: #0f1216; }
.dk-box a { color: #9fc4ff; }
.dk-box h4 { margin: 12px 0 4px; font-size: 12px; font-weight: 500; text-transform: none; letter-spacing: 0; color: var(--soft); }
.dk-box p { margin: 6px 4px; color: var(--soft); line-height: 1.45; }
.dk-grp { display: flex; align-items: center; margin-top: 8px; }
.dk-grp > button { flex: 1; min-width: 0; display: flex; gap: 6px; align-items: center; border: 0; background: none; color: inherit; font: inherit; font-weight: 600; text-align: left; padding: 6px 4px; cursor: pointer; border-radius: 8px; }
.dk-grp > button i, .dk-row i { font-style: normal; font-weight: 400; color: var(--soft); }
.dk-grp > button.eye { flex: none; width: 36px; justify-content: center; color: var(--soft); }
.dk-grp > button.eye svg { width: 18px; height: 18px; }
.dk-grp > button:hover, .dk-row:hover { background: rgba(255,255,255,.09); }
.dk-grp > button.eye.on { color: var(--hot); }
.dk-row { width: 100%; display: flex; gap: 8px; justify-content: space-between; border: 0; background: none; color: inherit; font: inherit; text-align: left; padding: 6px 8px 6px 20px; border-radius: 8px; cursor: pointer; }
.dk-row span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.dk-row i { flex: none; max-width: 55%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.dk-row.flag i { color: #ffb59f; }
.dk-row.on { background: rgba(240,181,69,.2); box-shadow: inset 0 0 0 1px rgba(240,181,69,.7); }
.dk-row.tall { padding-left: 8px; flex-direction: column; gap: 1px; } .dk-row.tall i { max-width: none; white-space: normal; }
.dk-dock { position: absolute; left: 50%; bottom: 14px; transform: translateX(-50%); display: flex; gap: 6px; z-index: 4; max-width: calc(100% - 20px); }
.dk-cmd { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4px; min-width: 70px; height: 64px; padding: 0 5px; border: 1px solid transparent; border-radius: 14px; background: rgba(24,28,35,.34); color: #e9eef5; opacity: .82; cursor: pointer; font: inherit; font-size: 13px; line-height: 1.1; text-align: center; text-shadow: 0 1px 3px #000, 0 0 6px rgba(0,0,0,.7); transition: opacity .15s, background .15s; }
.dk-cmd svg { width: 27px; height: 27px; filter: drop-shadow(0 1px 2px rgba(0,0,0,.8)); }
.dk-cmd:hover, .dk-cmd:focus-visible { opacity: 1; background: rgba(70,80,98,.85); }
.dk-cmd.on { background: var(--hot); color: #17191d; opacity: 1; text-shadow: none; } .dk-cmd.on svg { filter: none; }
.dk-cmd:disabled { opacity: .34; cursor: default; background: rgba(24,28,35,.34); }
.dk-cmd.all { color: var(--hot); border-color: rgba(240,181,69,.55); }
.dk-who { display: flex; align-items: center; gap: 4px; max-width: 250px; padding: 0 4px 0 12px; height: 64px; border-radius: 14px; background: rgba(24,28,35,.34); color: #ffd98d; font-weight: 600; text-shadow: 0 1px 3px #000; }
.dk-who b { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.dk-who button { border: 0; background: none; color: var(--soft); width: 32px; height: 40px; border-radius: 8px; cursor: pointer; flex: none; }
.dk-who button:hover { background: rgba(255,255,255,.12); color: #fff; }
.dk-wheel { position: absolute; width: 300px; height: 300px; margin: -150px 0 0 -150px; border-radius: 50%; background: radial-gradient(circle, transparent 47px, rgba(24,28,35,.9) 48px); box-shadow: 0 8px 30px rgba(0,0,0,.45); z-index: 8; }
.dk-wheel button { position: absolute; width: 76px; height: 64px; margin: -32px 0 0 -38px; background: none; opacity: 1; min-width: 0; text-shadow: none; }
.dk-wheel button svg { width: 25px; height: 25px; filter: none; }
.dk-wheel button:disabled { opacity: .34; }
.dk-wheel button.hub { left: 50%; top: 50%; width: 86px; height: 86px; margin: -43px 0 0 -43px; border-radius: 50%; border: 1px solid var(--hot); background: #17191d; color: #ffd98d; font: inherit; font-size: 12px; font-weight: 600; line-height: 1.15; padding: 6px; overflow: hidden; cursor: pointer; }
.dk-follow { position: absolute; left: 50%; top: 62px; transform: translateX(-50%); z-index: 5; display: flex; gap: 4px; align-items: center; max-width: calc(100% - 150px); padding: 5px; border-radius: 16px; background: rgba(24,28,35,.86); border: 1px solid rgba(240,181,69,.55); }
.dw3:has(.dk-box.l):has(.dk-box.r) .dk-follow { max-width: calc(100% - 806px); margin-left: -15px; }
.dw3:has(.dk-follow) .dk-err { top: 130px; }
.dw3:has(.dk-follow.gather) .dk-err { top: 220px; }
.dk-follow > button, .dk-follow .line > button { flex: none; min-width: 40px; height: 40px; display: flex; align-items: center; justify-content: center; gap: 4px; padding: 0 8px; border: 0; border-radius: 11px; background: none; color: inherit; font: inherit; cursor: pointer; }
.dk-follow > button:not(:disabled):hover, .dk-follow .line > button:not(:disabled):hover { background: rgba(255,255,255,.12); }
.dk-follow button:disabled { opacity: .35; cursor: default; }
.dk-follow > button svg { width: 22px; height: 22px; }
.dk-follow > button.on { background: var(--hot); color: #17191d; }
.dk-follow .what { flex: 0 1 300px; min-width: 0; text-align: center; display: grid; gap: 1px; }
.dk-follow .what b { color: #ffd98d; font-weight: 600; }
.dk-follow .what span { overflow: hidden; text-overflow: ellipsis; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; }
.dk-follow.gather { display: grid; gap: 8px; width: 460px; padding: 10px; }
.dk-follow .line { display: flex; gap: 6px; align-items: center; }
.dk-follow .line > :first-child { flex: 1; min-width: 0; }
.dk-follow .line > button.make { background: var(--hot); color: #17191d; font-weight: 600; padding: 0 16px; }
.dk-follow input { width: 100%; height: 38px; background: #12151a; color: #e9eef5; border: 1px solid rgba(255,255,255,.2); border-radius: 8px; }
.dk-follow .chips { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; color: var(--soft); max-height: 110px; overflow: auto; }
.dk-follow .dw-chip { color: #e9eef5; background: rgba(255,255,255,.08); border-color: rgba(255,255,255,.18); }
.dk-follow .dw-chip.on { background: var(--hot); border-color: var(--hot); color: #17191d; }
.dk-follow.sv { top: 58px; padding: 3px 3px 3px 12px; }
.dk-follow.sv > button { height: 34px; min-width: 34px; }
.dk-follow.sv > button.kind { background: rgba(255,255,255,.08); white-space: nowrap; }
.dk-follow.sv > button.make { background: var(--hot); color: #17191d; font-weight: 600; padding: 0 14px; }
.dk-follow.sv .what { flex: 0 1 auto; white-space: nowrap; }
.dk-band { position: absolute; z-index: 3; pointer-events: none; border: 1px solid var(--hot); background: rgba(240,181,69,.12); }
.dk-band.left { border-style: dashed; }
.dw3-side .sv-row:has(> button) { grid-template-columns: 64px minmax(0, 1fr) auto; }
.dk-line { display: flex; align-items: center; }
.dk-line > .dk-row { flex: 1; min-width: 0; }
.dk-line > button.fold { flex: none; width: 24px; height: 28px; border: 0; background: none; color: var(--soft); cursor: pointer; padding: 0; }
.dk-line > button.fold + .dk-row { padding-left: 4px; font-weight: 600; }
.dk-line > button.bin { flex: none; width: 36px; height: 32px; border: 0; border-radius: 8px; background: none; color: var(--soft); cursor: pointer; display: grid; place-items: center; }
.dk-line > button.bin svg, .dk-who button svg { width: 18px; height: 18px; }
.dk-line > button.bin:hover, .dk-who button.bin:hover { background: rgba(255,120,90,.22); color: #ffb59f; }
.dk-sheet { position: absolute; left: 50%; bottom: 92px; transform: translateX(-50%); width: min(780px, calc(100% - 150px)); max-height: calc(100% - 160px); display: flex; flex-direction: column; background: rgba(24,28,35,.97); border: 1px solid var(--edge); border-radius: 16px; z-index: 9; overflow: hidden; }
.dk-sheet .grid { overflow: auto; padding: 4px 12px 14px; display: grid; grid-template-columns: repeat(auto-fill, minmax(92px, 1fr)); gap: 2px; }
.dk-sheet h4 { grid-column: 1 / -1; margin: 10px 4px 2px; font-size: 13px; font-weight: 500; color: var(--soft); }
.dk-sheet .dk-cmd { background: none; opacity: 1; text-shadow: none; position: relative; min-width: 0; } .dk-sheet .dk-cmd:hover { background: rgba(70,80,98,.85); }
.dk-sheet .dk-cmd:disabled { opacity: .4; background: none; }
.dk-sheet .dk-cmd kbd { position: absolute; right: 6px; top: 3px; font: 11px/1 inherit; color: var(--soft); }
.dk-find { position: absolute; left: 50%; top: 58px; transform: translateX(-50%); width: min(460px, calc(100% - 24px)); background: rgba(24,28,35,.97); border: 1px solid var(--edge); border-radius: 14px; z-index: 10; overflow: hidden; }
.dk-find input { width: 100%; box-sizing: border-box; border: 0; border-bottom: 1px solid var(--edge); background: none; color: inherit; font: inherit; font-size: 16px; padding: 13px 16px; outline: none; }
.dk-find ul { list-style: none; margin: 0; padding: 6px; max-height: 340px; overflow: auto; }
.dk-find li button { width: 100%; min-height: 40px; display: grid; grid-template-columns: 26px auto minmax(0, 1fr) auto; gap: 10px; align-items: center; border: 0; background: none; color: inherit; font: inherit; text-align: left; padding: 4px 10px; border-radius: 8px; cursor: pointer; }
.dk-find li button svg { width: 22px; height: 22px; }
.dk-find li button i { font-style: normal; color: var(--soft); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.dk-find li button kbd { font: inherit; color: var(--soft); }
.dk-find li button.on, .dk-find li button:hover { background: rgba(240,181,69,.2); }
.dk-find li button:disabled { opacity: .45; }
.dk-bring { padding: 4px 14px 14px; max-height: calc(100% - 150px); overflow: auto; }
.dk-bring h3 { margin: 10px 0 2px; font-size: 16px; } .dk-bring p { margin: 2px 0 6px; color: var(--soft); line-height: 1.45; } .dk-bring h4 { margin: 12px 0 2px; font-size: 12px; font-weight: 500; color: var(--soft); }
.dk-bring .bring { display: flex; gap: 6px; align-items: center; padding: 4px 0; }
.dk-bring .bring span { flex: 1; min-width: 0; display: grid; } .dk-bring .bring b { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .dk-bring .bring i { font-style: normal; color: var(--soft); }
.dk-bring .dw-chip { min-height: 34px; color: inherit; background: rgba(255,255,255,.08); border-color: rgba(255,255,255,.18); } .dk-bring .dw-chip.on { background: var(--hot); border-color: var(--hot); color: #17191d; }
@media (max-width: 839px) {
  .dk-dock { gap: 4px; width: calc(100% - 16px); max-width: none; }
  .dk-cmd { min-width: 0; flex: 1; font-size: 12px; padding: 0 1px; }
  .dk-who { position: absolute; left: 0; bottom: 70px; height: 40px; max-width: 60%; }
  .dw3-full .dw3-status { display: none; }
  .dw3-full .dw3-said { bottom: 128px; }
  .dk-box { bottom: 126px; }
  .dk-follow, .dk-follow.gather, .dw3:has(.dk-box.l):has(.dk-box.r) .dk-follow { margin-left: 0; width: calc(100% - 16px); max-width: none; }
  .dk-follow .what { flex: 1; }
  .dk-follow.sv { overflow-x: auto; }
  .app:has(.dk-follow) .dk-box { top: 128px; }
  .app:has(.dk-follow.gather) .dk-box { top: 180px; }
}
@media (max-width: 599px) {
  .dk-dock .dk-cmd.far { display: none; }
  .dk-box.l { width: auto; right: 8px; } .dk-box.r { width: auto; left: 8px; }
  .dk-sheet { left: 0; right: 0; bottom: 0; width: 100%; transform: none; border-radius: 18px 18px 0 0; max-height: 80%; }
  .dk-top .name { max-width: 110px; }
  .dk-top .save-status.ok { display: none; }
}
@media (pointer: coarse) { .dk-rail .tip { display: none; } .dk-row { align-items: center; } .dk-row, .dk-grp > button { min-height: 42px; } .dk-box .dw-chip { min-height: 38px; } }
"#;

#[component]
pub fn Icon(d: &'static str) -> Element {
    rsx! { svg { class: "ic", view_box: "0 0 24 24", "aria-hidden": "true", path { d } } }
}

/// The icons down both edges. `live` is the tree whose commands are out,
/// open or not.
#[component]
pub fn Rails(tree: Option<Tree>, live: Option<Tree>, side: Option<Side>, words: LevelWordsDto, on_tree: EventHandler<Tree>, on_side: EventHandler<Side>) -> Element {
    let class = |on: bool, live: bool| match (on, live) {
        (true, _) => "on",
        (_, true) => "live",
        _ => "",
    };
    rsx! {
        nav { class: "dk-rail l", "aria-label": "What is in the model",
            for (i, t) in Tree::ALL.into_iter().enumerate() {
                button { key: "{i}", class: class(tree == Some(t), live == Some(t)),
                    "aria-label": t.called(&words), "aria-expanded": if tree == Some(t) { "true" } else { "false" },
                    onclick: move |_| on_tree.call(t),
                    Icon { d: t.icon() }
                    span { class: "tip", "{t.called(&words)}" kbd { "Alt+{i + 1}" } }
                }
            }
        }
        nav { class: "dk-rail r", "aria-label": "What goes with it",
            for (i, s) in Side::ALL.into_iter().enumerate() {
                button { key: "{i}", class: class(side == Some(s), false),
                    "aria-label": s.name(live), "aria-expanded": if side == Some(s) { "true" } else { "false" },
                    onclick: move |_| on_side.call(s),
                    Icon { d: s.icon(live) }
                    span { class: "tip", "{s.name(live)}" kbd { "Alt+{i + 5}" } }
                }
            }
        }
    }
}

/// A list or panel one of the icons opened.
#[component]
pub fn Dock(left: bool, title: String, on_close: EventHandler<()>, children: Element) -> Element {
    rsx! {
        section { class: if left { "dk-box l" } else { "dk-box r" }, "aria-label": "{title}",
            h3 { "{title}" button { "aria-label": "Close", title: "Close", onclick: move |_| on_close.call(()), "✕" } }
            div { class: "in", {children} }
        }
    }
}

/// Things under their systems, or by what they are.
#[component]
pub fn TreeList(
    groups: Vec<Group>,
    /// The model, to say which of them are alike.
    drawn: DrawnDto,
    picked: String,
    /// Several picked at once (ADR 0205), or none.
    several: Vec<String>,
    /// Each click adds one.
    adding: bool,
    on_several: EventHandler<Vec<String>>,
    /// What is shown while the rest is hidden.
    only: Vec<String>,
    on_pick: EventHandler<String>,
    /// Go to it: a click on the one that is picked.
    on_go: EventHandler<String>,
    on_enter: EventHandler<String>,
    on_only: EventHandler<Vec<String>>,
    /// Delete what is picked.
    on_delete: EventHandler<()>,
    /// Delete a system someone named, or empty a shipped one.
    on_drop: EventHandler<ses_ports::SystemFunction>,
) -> Element {
    let mut typed = use_signal(String::new);
    let mut shut = use_signal(Vec::<String>::new);
    // Which rows are turned from how they start: an assembly open, and one
    // over things that are alike shut.
    let mut turned = use_signal(Vec::<String>::new);
    let many = groups.iter().map(|g| g.rows.len()).sum::<usize>() > 12;
    let looking = !typed.read().trim().is_empty();
    let shown = crate::alike::gathered(crate::nest::matching(groups, &typed()), &drawn);
    // The one that is picked is never hidden among its like.
    let alone = if several.is_empty() { picked.clone() } else { String::new() };
    let open = move |r: &Row| looking || if r.of.is_empty() { !turned.read().contains(&r.key) } else { turned.read().contains(&r.key) || r.of.contains(&alone) };
    // What Shift runs along: the rows as they are listed.
    let listed: Vec<Row> = shown.iter().flat_map(|g| g.rows.clone()).collect();
    let rows: Vec<String> = shown
        .iter()
        .filter(|g| looking || !shut.read().contains(&g.name))
        .flat_map(|g| unfolded(&g.rows, &open))
        .map(|r| r.key)
        .collect();
    let now = if several.is_empty() { Vec::from_iter((!picked.is_empty()).then(|| picked.clone())) } else { several.clone() };
    let from = picked.clone();
    let many_of = now.clone();
    let clicked = move |(key, how): (String, Click)| match how {
        Click::Range => {
            let to = crate::alike::meant(&listed, crate::several::between(&rows, &from, &key));
            on_several.call(crate::several::joined(many_of.iter().filter(|k| !to.contains(k)).cloned().collect(), to));
        }
        how => match (listed.iter().find(|r| r.key == key && !r.of.is_empty()), how) {
            (Some(r), Click::Plain) if !adding => on_several.call(r.of.clone()),
            (Some(r), _) if r.of.iter().all(|k| many_of.contains(k)) => on_several.call(many_of.iter().filter(|k| !r.of.contains(k)).cloned().collect()),
            (Some(r), _) => on_several.call(crate::several::joined(many_of.clone(), r.of.clone())),
            (None, Click::Plain) if !adding => on_pick.call(key),
            (None, _) => on_several.call(crate::several::toggled(many_of.clone(), &key)),
        },
    };
    rsx! {
        if many || looking {
            ses_ui::EngineerInput { compact: true, placeholder: "Find in this list", text: typed(), on_text: move |t: String| typed.set(t) }
        }
        if shown.is_empty() {
            p { if looking { "Nothing here is called that." } else { "Nothing here yet. The commands below put it in." } }
        }
        for g in shown {
            {
                let keys = g.keys();
                let alone = !keys.is_empty() && only == keys;
                let shows = looking || !shut.read().contains(&g.name);
                let name = g.name.clone();
                rsx! {
                    div { key: "{g.name}", class: "dk-grp",
                        button { "aria-expanded": if shows { "true" } else { "false" },
                            title: "{g.about}",
                            onclick: move |_| {
                                let mut l = shut.write();
                                match l.iter().position(|n| *n == name) {
                                    Some(i) => { l.remove(i); }
                                    None => l.push(name.clone()),
                                }
                            },
                            span { if shows { "▾" } else { "▸" } }
                            span { "{g.name}" }
                            i { "{keys.len()}" }
                        }
                        if keys.len() > 1 {
                            {
                                let (all, was) = (keys.iter().all(|k| several.contains(k)), several.clone());
                                let these = keys.clone();
                                rsx! {
                                    button { class: if all { "eye on" } else { "eye" }, "aria-pressed": if all { "true" } else { "false" },
                                        title: if all { "Let go of these" } else { "Pick all of these, to change them together" }, "aria-label": "Pick all {g.name}",
                                        onclick: move |_| on_several.call(if all { was.iter().filter(|k| !these.contains(k)).cloned().collect() } else { crate::several::joined(was.clone(), these.iter().cloned()) }),
                                        Icon { d: "M3 7l2 2 3-4M3 17l2 2 3-4M12 7h9M12 17h9" }
                                    }
                                }
                            }
                        }
                        if !g.rows.is_empty() {
                            button { class: if alone { "eye on" } else { "eye" }, "aria-pressed": if alone { "true" } else { "false" },
                                title: if alone { "Show everything again" } else { "Show only these" }, "aria-label": "Show only {g.name}",
                                onclick: move |_| on_only.call(if alone { Vec::new() } else { keys.clone() }),
                                Icon { d: "M2 12c5-7 15-7 20 0-5 7-15 7-20 0M12 9a3 3 0 1 0 .1 0" }
                            }
                        }
                        if let Some(s) = g.system.clone() {
                            {
                                let named = s.id().parse::<ses_ports::NodeRef>().is_ok();
                                let does = if named { "Delete this system" } else { "Take everything out of this system" };
                                rsx! {
                                    button { class: "eye", title: "{does}. What is in it stays in the model", "aria-label": "{does}: {g.name}", onclick: move |_| on_drop.call(s.clone()), Icon { d: BIN } }
                                }
                            }
                        }
                    }
                    if shows {
                        for r in unfolded(&g.rows, &open) {
                            {
                                let (key, open) = (r.key.clone(), open(&r));
                                let on = if r.of.is_empty() { r.key == picked || several.contains(&r.key) } else { r.of.iter().all(|k| several.contains(k)) };
                                let step = r.depth * 14;
                                rsx! {
                                    div { key: "{g.name}{r.key}", class: "dk-line", style: "padding-left: {step}px",
                                        if r.holds {
                                            button { class: "fold", "aria-expanded": if open { "true" } else { "false" }, "aria-label": "What is in {r.name}", onclick: move |_| {
                                                let mut l = turned.write();
                                                match l.iter().position(|n| *n == key) {
                                                    Some(i) => { l.remove(i); }
                                                    None => l.push(key.clone()),
                                                }
                                            }, if open { "▾" } else { "▸" } }
                                        }
                                        TreeRow { on, row: r.clone(), on_click: clicked.clone(), many: !several.is_empty() || adding, on_go, on_enter }
                                        if r.key == picked && several.is_empty() {
                                            button { class: "bin", title: "Delete {r.name} (Delete key)", "aria-label": "Delete {r.name}", onclick: move |_| on_delete.call(()), Icon { d: BIN } }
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
}

/// The rows not inside one that is not `open`.
fn unfolded(rows: &[Row], open: &impl Fn(&Row) -> bool) -> Vec<Row> {
    let mut under = None;
    rows.iter()
        .filter(|r| {
            if under.is_some_and(|d| r.depth > d) {
                return false;
            }
            under = (r.holds && !open(r)).then_some(r.depth);
            true
        })
        .cloned()
        .collect()
}

/// How a row was clicked: alone, with Ctrl (or Cmd), or with Shift.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Click {
    Plain,
    Add,
    Range,
}

#[component]
fn TreeRow(row: Row, on: bool, on_click: EventHandler<(String, Click)>, #[props(default)] many: bool, on_go: EventHandler<String>, on_enter: EventHandler<String>) -> Element {
    let (key, inner) = (row.key.clone(), row.key.clone());
    let class = match (on, row.flag) {
        (true, true) => "dk-row on flag",
        (true, false) => "dk-row on",
        (false, true) => "dk-row flag",
        _ => "dk-row",
    };
    let of = row.of.len();
    rsx! {
        button { class, title: if of > 0 { "Pick all {of} of these: {row.name}" } else if on { "Click again to go to it, double-click to go inside" } else { "{row.name}" },
            onclick: move |e: MouseEvent| {
                let m = e.modifiers();
                let how = if m.shift() { Click::Range } else if m.ctrl() || m.meta() { Click::Add } else { Click::Plain };
                if on && !many && how == Click::Plain { on_go.call(key.clone()) } else { on_click.call((key.clone(), how)) }
            },
            ondoubleclick: move |e: MouseEvent| if !many && of == 0 && e.modifiers().is_empty() { on_enter.call(inner.clone()) },
            span { "{row.name}" }
            i { "{row.note}" }
        }
    }
}

/// Gone inside one thing: what it is made of.
#[component]
pub fn InsideList(nest: Nest, of: String, picked: String, on_pick: EventHandler<String>, on_go: EventHandler<String>) -> Element {
    let rows: Vec<Row> = nest
        .inside(&of)
        .into_iter()
        .map(|(k, l)| Row::plain(k, l, nest.facts(k).iter().find(|f| f.0.eq_ignore_ascii_case("size")).map(|f| f.1.clone()).unwrap_or_default()))
        .collect();
    rsx! {
        p { if rows.is_empty() { "Its type lays out its members, so they are not listed one by one. Change type (CT) to change them." } else { "{rows.len()} members" } }
        for r in rows {
            TreeRow { key: "{r.key}", on: r.key == picked, row: r, on_click: move |(k, _): (String, Click)| on_pick.call(k), on_go, on_enter: on_go }
        }
    }
}

/// What the picked thing carries, and what it rests on: one step of the
/// load's way down, each a click away. These are the links of the model.
#[component]
pub fn LoadPath(thing: DrawnThingDto, on_pick: EventHandler<String>) -> Element {
    let bears = |own: bool| -> Vec<(String, String)> {
        thing.links.iter().filter(|l| l.meaning == "rel.bears_on" && l.own == own).map(|l| (l.to.clone(), l.to_name.clone())).collect()
    };
    rsx! {
        for (title, none, list) in [("It carries", "Nothing drawn bears on it.", bears(false)), ("It rests on", "Nothing drawn is under it yet.", bears(true))] {
            h4 { key: "{title}", "{title}" }
            if list.is_empty() {
                p { "{none}" }
            }
            for (id, name) in list {
                button { key: "{title}{id}", class: "dk-row", onclick: move |_| on_pick.call(id.clone()), span { "{name}" } i { "go to it" } }
            }
        }
    }
}

/// What waits for a person, and every sheet that sizes something.
#[component]
pub fn Checks(things: Vec<DrawnThingDto>, systems: Vec<DrawnSystemDto>, tree: Option<Tree>, notes: Vec<String>, on_pick: EventHandler<String>, on_open: EventHandler<String>) -> Element {
    let list = |f: &dyn Fn(&DrawnThingDto) -> bool| things.iter().filter(|t| f(t)).map(|t| (t.id.clone(), t.name.clone())).collect::<Vec<_>>();
    let to_check = list(&|t| t.proposed.as_deref() == Some("unchecked"));
    let again = list(&|t| t.verified.as_ref().is_some_and(|v| v.again.is_some()));
    let loose = if tree == Some(Tree::Systems) { list(&|t| crate::systems_panel::looks_bearing(t, &systems).is_some()) } else { Vec::new() };
    // One sheet can size many things.
    let mut sheets: Vec<(String, String, String, usize)> = Vec::new();
    for s in things.iter().filter_map(|t| t.verified.as_ref()).flat_map(|v| &v.sheets) {
        let id = s.sheet.to_string();
        match sheets.iter_mut().find(|r| r.0 == id) {
            Some(r) => r.3 += 1,
            None => sheets.push((id, s.title.clone(), says(s), 1)),
        }
    }
    let waiting = [
        ("Proposed from the PDF: right, or not there?", to_check),
        ("Verified, but something changed", again),
        ("Carries something, but is in no bearing system", loose),
    ];
    let quiet = waiting.iter().all(|w| w.1.is_empty()) && sheets.is_empty();
    rsx! {
        if quiet {
            p { "Nothing to check. Verify a member or an assembly and the sheet that sizes it is listed here." }
        }
        for (title, l) in waiting.into_iter().filter(|w| !w.1.is_empty()) {
            h4 { key: "{title}", "{title} ({l.len()})" }
            for (id, name) in l {
                button { key: "{title}{id}", class: "dk-row", onclick: move |_| on_pick.call(id.clone()), span { "{name}" } i { "show" } }
            }
        }
        if !sheets.is_empty() {
            h4 { "Calc sheets ({sheets.len()})" }
        }
        for (id, title, said, n) in sheets {
            button { key: "{id}", class: "dk-row tall", title: "Open this sheet", onclick: move |_| on_open.call(id.clone()),
                span { "{title}" }
                i { if n > 1 { "{said}, for {n}" } else { "{said}" } }
            }
        }
        if !notes.is_empty() {
            details {
                summary { "Notes on the model ({notes.len()})" }
                for (i, n) in notes.iter().enumerate() {
                    p { key: "{i}", "{n}" }
                }
            }
        }
    }
}

#[component]
fn CmdButton(c: &'static Cmd, on: bool, off: bool, class: String, #[props(default)] letters: bool, on_run: EventHandler<&'static str>) -> Element {
    rsx! {
        button { class: if on { "dk-cmd on {class}" } else { "dk-cmd {class}" }, disabled: off, title: "{c.name} ({c.code}): {c.tip}", "data-cmd": c.code,
            onclick: move |_| on_run.call(c.code),
            Icon { d: c.icon }
            span { "{c.name}" }
            if letters { kbd { "{c.code}" } }
        }
    }
}

const BIN: &str = "M5 7h14M9 7V4h6v3M7 7l1 14h8l1-14";

/// The commands at hand, and All.
#[component]
pub fn CommandDock(
    /// What they are for: a tree, or what is picked.
    who: Option<String>,
    codes: Vec<&'static str>,
    lit: Vec<&'static str>,
    off: Vec<&'static str>,
    all: bool,
    /// What is picked can be deleted, whatever commands are at hand.
    can_delete: bool,
    /// Clicks add to what is picked now; None where only one is picked.
    #[props(default)]
    adding: Option<bool>,
    on_run: EventHandler<&'static str>,
    on_all: EventHandler<()>,
    /// Let go of it.
    on_drop: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "dk-dock", role: "toolbar", "aria-label": "Commands",
            if let Some(w) = who {
                div { class: "dk-who", title: "{w}", b { "{w}" }
                    if let Some(on) = adding {
                        button { style: if on { "color: var(--hot)" } else { "" }, "aria-label": "Pick several", "aria-pressed": if on { "true" } else { "false" }, title: "Pick several (SE): each click adds one", onclick: move |_| on_run.call("SE"), Icon { d: "M3 7l2 2 3-4M3 17l2 2 3-4M12 7h9M12 17h9" } }
                    }
                    if can_delete {
                        button { class: "bin", "aria-label": "Delete {w}", title: "Delete {w} (Delete key)", onclick: move |_| on_run.call("DE"), Icon { d: BIN } }
                    }
                    button { "aria-label": "Let go of {w}", title: "Back to the everyday commands", onclick: move |_| on_drop.call(()), "✕" } }
            }
            for (i, c) in codes.iter().filter_map(|c| cmd(c)).enumerate() {
                // A phone has room for five and All.
                CmdButton { key: "{c.code}", c, on: lit.contains(&c.code), off: off.contains(&c.code), class: if i >= 5 { "far" } else { "" }, on_run }
            }
            button { class: if all { "dk-cmd on" } else { "dk-cmd all" }, title: "Every command", "aria-expanded": if all { "true" } else { "false" }, onclick: move |_| on_all.call(()),
                Icon { d: "M5 5h.1M12 5h.1M19 5h.1M5 12h.1M12 12h.1M19 12h.1M5 19h.1M12 19h.1M19 19h.1" }
                span { "All" }
            }
        }
    }
}

/// The same commands round the cursor, a flick away.
#[component]
pub fn Wheel(
    x: f64,
    y: f64,
    /// What was under the click, whose relationships the hub shows.
    name: Option<String>,
    codes: Vec<&'static str>,
    lit: Vec<&'static str>,
    off: Vec<&'static str>,
    on_run: EventHandler<&'static str>,
    on_about: EventHandler<()>,
    on_all: EventHandler<()>,
    on_close: EventHandler<()>,
) -> Element {
    // Clockwise from the top.
    let at = |i: usize| {
        let a = i as f64 * std::f64::consts::FRAC_PI_4;
        format!("left: {:.1}px; top: {:.1}px", 150.0 + 105.0 * a.sin(), 150.0 - 105.0 * a.cos())
    };
    let known = name.is_some();
    rsx! {
        button { class: "dk-veil", style: "background: none; z-index: 7", tabindex: "-1", "aria-label": "Close the wheel", onpointerdown: move |_| on_close.call(()) }
        div { class: "dk-wheel", "data-pop": "wheel", role: "menu",
            style: "left: clamp(152px, {x}px, calc(100% - 152px)); top: clamp(152px, {y}px, calc(100% - 152px))",
            for (i, c) in codes.iter().filter_map(|c| cmd(c)).enumerate() {
                button { key: "{c.code}", class: if lit.contains(&c.code) { "dk-cmd on" } else { "dk-cmd" }, role: "menuitem", style: at(i), "data-spoke": "{i}", disabled: off.contains(&c.code),
                    title: "{c.name} ({c.code}): {c.tip}", onclick: move |_| on_run.call(c.code),
                    Icon { d: c.icon }
                    span { "{c.name}" }
                }
            }
            button { class: "dk-cmd all", style: at(7), role: "menuitem", "data-spoke": "7", onclick: move |_| on_all.call(()),
                Icon { d: "M5 5h.1M12 5h.1M19 5h.1M5 12h.1M12 12h.1M19 12h.1M5 19h.1M12 19h.1M19 19h.1" }
                span { "All" }
            }
            button { class: "hub", title: if known { "What it is related to" } else { "Close" },
                onclick: move |_| if known { on_about.call(()) } else { on_close.call(()) },
                {name.unwrap_or_else(|| "Close".into())}
            }
        }
    }
}

/// Every command, by what it is for.
#[component]
pub fn AllCommands(lit: Vec<&'static str>, off: Vec<&'static str>, on_run: EventHandler<&'static str>, on_close: EventHandler<()>) -> Element {
    rsx! {
        button { class: "dk-veil", style: "background: none; z-index: 7", tabindex: "-1", "aria-label": "Close the list", onpointerdown: move |_| on_close.call(()) }
        div { class: "dk-sheet", "data-pop": "all", role: "dialog", "aria-label": "Every command",
            div { class: "grid",
                for t in Tab::ALL {
                    h4 { key: "{t.name()}", "{t.name()}" }
                    for c in CMDS.iter().filter(|c| c.tab == t) {
                        CmdButton { key: "{c.code}", c, on: lit.contains(&c.code), off: off.contains(&c.code), class: "", letters: true, on_run }
                    }
                }
            }
        }
    }
}

/// Type what you want to do.
#[component]
pub fn Finder(off: Vec<&'static str>, on_run: EventHandler<&'static str>, on_close: EventHandler<()>) -> Element {
    let mut typed = use_signal(String::new);
    let mut at = use_signal(|| 0usize);
    let hits: Vec<&'static Cmd> = find(&typed()).into_iter().take(12).collect();
    let last = hits.len().saturating_sub(1);
    let enter = hits.get(at()).map(|c| c.code).filter(|c| !off.contains(c));
    rsx! {
        button { class: "dk-veil", style: "background: none; z-index: 7", tabindex: "-1", "aria-label": "Close the search", onpointerdown: move |_| on_close.call(()) }
        div { class: "dk-find", "data-pop": "find", role: "dialog", "aria-label": "Find a command",
            input { "aria-label": "Find a command", placeholder: "What do you want to do?", autocomplete: "off",
                onmounted: move |e| async move { let _ = e.set_focus(true).await; },
                oninput: move |e| { typed.set(e.value()); at.set(0); },
                onkeydown: move |e: KeyboardEvent| match e.key() {
                    Key::ArrowDown => { e.prevent_default(); at.set((at() + 1).min(last)); }
                    Key::ArrowUp => { e.prevent_default(); at.set(at().saturating_sub(1)); }
                    Key::Enter => if let Some(c) = enter { on_run.call(c) },
                    _ => {}
                },
            }
            ul {
                for (i, c) in hits.into_iter().enumerate() {
                    li { key: "{c.code}",
                        button { class: if i == at() { "on" } else { "" }, disabled: off.contains(&c.code), onclick: move |_| on_run.call(c.code),
                            Icon { d: c.icon }
                            span { "{c.name}" }
                            i { "{c.tip}" }
                            kbd { "{c.code}" }
                        }
                    }
                }
            }
        }
    }
}
