//! Desktop screens for the drafting suite: a project's assemblies, each
//! shown as its fields (a point-cloud view sampled from them), the ledger of
//! relations found from them (findings, joints, parts, bores, zones), and
//! sections cut through them.
//!
//! The building side (ADR 0018) is one relational node tree: the sheets
//! ([`BuildingSheets`]) are drawn from it, and it is edited in the node
//! editor ([`NodeEditorWindow`]), which opens in its own window.

mod alike;
mod building;
mod built;
mod cad;
mod canvas_view;
mod commands;
mod design_panel;
mod docks;
mod drafting;
mod drawn_panel;
mod detail_art;
mod hardware_panel;
mod draw_view;
mod learn;
mod library;
mod library_panel;
mod follow;
mod ledger;
mod nest;
mod node_card;
mod node_editor;
mod graph_panel;
mod scan;
mod sections;
mod several;
mod systems_panel;
mod verify_panel;
mod thing_panel;
mod tree;
mod view;
mod window;

pub use building::BuildingSheets;
pub use drafting::{ProjectDraftingPage, ProjectDraftingViewPage};
pub use node_editor::{NodeEditor, NodeEditorWindow};
pub use scan::ScanDrawings;
pub use tree::DraftTree;
pub use view::{DraftView, view_path};
pub use window::DraftWindow;

/// The WebGL field view and the section painter, loaded once per window.
pub(crate) const FIELD_JS: &str = include_str!("field_view.js");

/// Canvas ids the JS draws into.
pub(crate) const FIELD_CANVAS: &str = "ses-draft-field";
pub(crate) const SLICE_CANVAS: &str = "ses-draft-slice";

pub(crate) const CSS: &str = r#"
.draft-grid { display: grid; grid-template-columns: minmax(0, 3fr) minmax(320px, 2fr); gap: 12px; align-items: start; }
@media (max-width: 1100px) { .draft-grid { grid-template-columns: 1fr; } }
.draft-field { width: 100%; height: 460px; display: block; border-radius: 6px; background: #f7f9fc; cursor: grab; }
.draft-field:active { cursor: grabbing; }
.draft-slice { width: 100%; height: 280px; display: block; border-radius: 6px; background: #fafbfd; }
.draft-hint { color: var(--muted); font-size: 12px; margin-top: 6px; }
.draft-ledger { max-height: 520px; overflow: auto; }
.draft-ledger table { width: 100%; font-size: 13px; }
.draft-ledger tr { cursor: pointer; }
.draft-ledger tr.picked td { background: var(--info-tint); }
.draft-mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; }
.draft-nudge { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
"#;

/// The building sheets and the node editor.
pub(crate) const BUILDING_CSS: &str = r#"
.dw-mode { display: flex; gap: 6px; margin-bottom: 10px; }
.dw-chip { border: 1px solid var(--line, #d0d5dc); background: var(--panel, #fff); border-radius: 999px; padding: 3px 10px; font-size: 12px; cursor: pointer; }
.dw-chip.on { background: #2b6cb0; border-color: #2b6cb0; color: #fff; }
.bd-head { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 8px; }
.bd-grow { flex: 1; }
.bd-tabs { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 8px; }
.bd-sheet { border: 1px solid var(--line, #d0d5dc); border-radius: 6px; background: #fff; padding: 6px; }
.bd-sheet svg { width: 100%; height: auto; display: block; }
.bd-sheet [data-node] { cursor: pointer; }
.bd-sheet [data-node]:hover path { stroke: #2b6cb0; }
.bd-picked { margin-top: 8px; padding: 8px 10px; border-radius: 6px; background: var(--info-tint, #eaf2fb); font-size: 13px; }
.bd-flag { color: #9c4221; font-size: 12px; margin-top: 4px; }
.bd-empty { padding: 24px; border: 1px dashed var(--line, #d0d5dc); border-radius: 8px; }
.ne-window { padding: 12px; height: 100vh; box-sizing: border-box; display: flex; flex-direction: column; }
.ne-head { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 8px; }
.ne-grid { display: grid; grid-template-columns: 300px minmax(360px, 1fr) minmax(320px, 1fr); gap: 12px; align-items: start; flex: 1; min-height: 0; }
@media (max-width: 1100px) { .ne-grid { grid-template-columns: 260px 1fr; } .ne-preview { grid-column: 1 / -1; } }
.ne-tree { border: 1px solid var(--line, #d0d5dc); border-radius: 8px; background: var(--panel, #fff); max-height: 82vh; overflow: auto; padding: 6px; }
.ne-outline { font-size: 13px; }
.ne-row { display: flex; gap: 6px; align-items: center; padding: 2px 4px; border-radius: 4px; cursor: pointer; white-space: nowrap; }
.ne-row:hover { background: #f1f5fa; }
.ne-row.on { background: #dbe8f7; }
.ne-asm { font-weight: 600; margin-top: 6px; }
.ne-kind { font-size: 11px; color: var(--muted, #6b7480); }
.ne-flagcount { font-size: 11px; color: #9c4221; margin-left: auto; }
.ne-card { border: 1px solid var(--line, #d0d5dc); border-radius: 8px; background: var(--panel, #fff); padding: 10px; max-height: 82vh; overflow: auto; }
.ne-card h3 { margin: 0 0 8px; font-size: 15px; }
.ne-fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 6px 10px; margin-bottom: 8px; }
.ne-fields input, .ne-fields select { width: 100%; }
.ne-inline { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin: 6px 0; }
.ne-tpl { border: 1px solid var(--line, #eceff3); border-radius: 6px; padding: 6px 8px; margin-bottom: 6px; font-size: 13px; }
.ne-rel { border: 1px solid var(--line, #eceff3); border-left: 3px solid #2b6cb0; border-radius: 6px; margin-bottom: 8px; }
.ne-rel-head { display: flex; gap: 8px; align-items: center; padding: 4px 8px; background: #f7f9fc; font-size: 13px; }
.ne-rel-body { padding: 6px 8px; display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
.ne-num { width: 90px; }
.ne-face { display: inline-flex; gap: 4px; align-items: center; }
.ne-face select { max-width: 200px; }
.ne-mini { font-size: 11px; padding: 1px 6px; }
.ne-used { font-size: 12px; color: var(--muted, #6b7480); margin-top: 8px; }
.ne-actions { margin-top: 10px; }
.ne-solved { font-size: 12px; color: var(--muted, #6b7480); margin: 6px 0; }
.ne-preview { border: 1px solid var(--line, #d0d5dc); border-radius: 8px; background: #fff; padding: 6px; }
.ne-svg svg { width: 100%; height: 60vh; display: block; }
.ne-svg [data-node] { cursor: pointer; }
.ne-bar { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-bottom: 8px; }
.ne-crumb { border: none; background: none; padding: 2px 6px; border-radius: 4px; cursor: pointer; font-size: 13px; color: #2b6cb0; }
.ne-crumb.on { background: #dbe8f7; color: inherit; font-weight: 600; }
.ne-crumb-sep { color: var(--muted, #6b7480); font-size: 11px; }
.ne-grid2 { display: grid; grid-template-columns: 240px minmax(0, 1fr) 380px; gap: 10px; align-items: stretch; flex: 1; min-height: 0; }
@media (max-width: 1200px) { .ne-grid2 { grid-template-columns: minmax(0, 1fr) 340px; } .ne-grid2 .ne-tree { display: none; } }
#ne-host { position: relative; height: 80vh; overflow: hidden; background: #1d1d1d; border-radius: 8px; outline: none; user-select: none; touch-action: none; }
#ne-host:focus { box-shadow: 0 0 0 2px #2b6cb0; }
#ne-host svg { width: 100%; height: 100%; display: block; }
#ne-host .ne-node { cursor: grab; }
#ne-host .sock { cursor: crosshair; }
#ne-host .ne-region text { cursor: pointer; }
.hide-val .ne-val, .hide-rel .ne-rel, .hide-region .ne-region { display: none; }
.ne-previewbox { margin-top: 10px; }
.ne-previewbox summary { cursor: pointer; font-size: 13px; }
.ne-addbar { border-bottom: 1px solid var(--line, #eceff3); padding-bottom: 6px; margin-bottom: 8px; }
.dv { display: grid; grid-template-columns: 44px minmax(0, 1fr) 320px; gap: 10px; align-items: start; }
.dv-tabs { display: flex; flex-direction: column; gap: 8px; padding-top: 44px; }
.dv-tab { writing-mode: vertical-rl; transform: rotate(180deg); min-height: 120px; padding: 10px 6px; border-radius: 10px; border: 1px solid rgba(122,135,148,0.6); background: rgba(122,135,148,0.22); color: #33404d; font-weight: 700; font-size: 13px; cursor: pointer; backdrop-filter: blur(2px); }
.dv-tab:hover { background: rgba(43,108,176,0.25); }
.dv-tab.on { background: rgba(43,108,176,0.85); border-color: #2b6cb0; color: #fff; }
.dv-main { min-width: 0; }
.dv-tools { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-bottom: 8px; }
.dv-hint { font-size: 12px; margin-left: 6px; }
.dv-plan { border: 1px solid var(--line, #d0d5dc); border-radius: 8px; background: #fff; height: 74vh; overflow: hidden; }
.dv-plan.placing { cursor: crosshair; }
.dv-plan svg { width: 100%; height: 100%; display: block; }
.dv-side { border: 1px solid var(--line, #d0d5dc); border-radius: 8px; background: var(--panel, #f7f8fa); padding: 10px; max-height: 80vh; overflow: auto; font-size: 13px; }
.dv-side h4 { margin: 4px 0 8px; font-size: 12px; letter-spacing: 0.04em; text-transform: uppercase; color: var(--muted, #5a6672); }
.dv-group { font-weight: 700; margin: 10px 0 4px; }
.dv-item { display: flex; gap: 8px; align-items: center; padding: 4px 6px; border: 1px solid var(--line, #dde2e7); border-radius: 6px; background: #fff; margin-bottom: 4px; }
.dv-sw { width: 14px; height: 14px; border-radius: 3px; flex: none; }
.dv-sw.asm { background: #1f5f5c; } .dv-sw.el { background: #3a5578; } .dv-sw.det { background: #6e2f45; }
.dv-prop { display: grid; grid-template-columns: 110px 80px 1fr; gap: 6px; align-items: center; margin: 4px 0; }
.dv-prop input { width: 100%; }
.dv-note { grid-column: 2 / -1; font-size: 11px; color: var(--muted, #8a96a3); }
.ne-wire { border: 1px solid #ffd23f; border-radius: 6px; padding: 8px; margin-bottom: 10px; background: #fffbea; }
"#;
