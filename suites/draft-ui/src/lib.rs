//! Desktop screens for the drafting suite: a project's assemblies, each
//! shown as its fields (a point-cloud view sampled from them), the ledger of
//! relations found from them (findings, joints, parts, bores, zones), and
//! sections cut through them.
//!
//! What is built is drawn in one 3D window ([`DraftWindow`], ADR 0187).

mod alike;
mod built;
mod cad;
mod commands;
mod design_panel;
mod docks;
mod drafting;
mod drawn_panel;
mod detail_art;
mod hardware_panel;
mod learn;
mod library;
mod library_panel;
mod follow;
mod ledger;
mod nest;
mod node_card;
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

pub use drafting::{ProjectDraftingPage, ProjectDraftingViewPage};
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

/// The buttons the drafting screens share.
pub(crate) const CHIP_CSS: &str = r#"
.dw-mode { display: flex; gap: 6px; margin-bottom: 10px; }
.dw-chip { border: 1px solid var(--line, #d0d5dc); background: var(--panel, #fff); color: var(--text); border-radius: 999px; padding: 3px 10px; font-size: 12px; cursor: pointer; }
.dw-chip.on { background: var(--hot); border-color: var(--hot); color: var(--on-hot); }
.bd-tabs { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 8px; }
"#;
