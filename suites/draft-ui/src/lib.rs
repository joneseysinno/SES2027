//! Desktop screens for the drafting suite: a project's assemblies, each
//! shown as its fields (a point-cloud view sampled from them), the ledger of
//! relations found from them (findings, joints, parts, bores, zones), and
//! sections cut through them.
//!
//! This is not a drawing window. Nothing here draws lines; every picture is
//! a query over the fields, so it is always in step with the model.

mod drafting;
mod drawings;
mod ledger;
mod library;
mod sections;
mod tree;

pub use drafting::ProjectDraftingPage;
pub use drawings::DrawingsHome;
pub use library::LibraryEditor;
pub use tree::DraftTree;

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
