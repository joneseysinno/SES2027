//! Pieces shared by the desktop shell and every suite's UI, so a new suite
//! looks and behaves like the others without copying code.
//!
//! - Layout: [`Suite`], [`Ribbon`], [`Stage`], [`Page`], [`Pod`], [`Wide`],
//!   [`Inputs`], [`Row`], [`Fields`], [`Commands`], [`Button`], [`Table`].
//! - Data: [`use_get`], [`use_get_when`], [`use_projects`], [`use_directory`].
//! - Saving: [`use_doc`] opens a shared, auto-saving document from the
//!   [`DocStore`]; [`SaveStatus`] shows where the save stands. The only save
//!   path for editing screens (see `docs/architecture/saving.md`).
//! - Actions: [`use_action`] for button work with a busy flag and one error slot.
//! - Components: [`Banner`], [`Badge`], [`Stat`], form fields, [`ProjectSelect`],
//!   two-step buttons, and the project tree pieces.
//! - Scope: [`use_project_scope`] tells a screen whether it is inside a project.
//! - Formatting: re-exported from `ses_ports::fmt` so the server can share it.

mod action;
mod components;
mod data;
pub mod devices;
mod doc;
mod expr;
mod fields;
pub mod files;
mod gallery;
mod icons;
pub mod kept;
mod layout;
mod pick;
mod scope;
pub mod time;
mod tree;
mod windows;

pub use action::{Action, use_action};
pub use components::{
    Badge, Banner, ClickableRow, ConfirmButton, EmptyState, InputButton, KeyValue, ProjectLabel,
    RequireRole, Stat, Stats, Status, Tone, TotalLine, status_badge,
};
pub use data::{
    Directory, PersonName, person_name, provide_directory, use_directory, use_get, use_get_when,
    use_projects,
};
use dioxus::prelude::*;
pub use doc::{
    Doc, DocForm, DocSpec, DocStore, QUIET, Resume, SaveState, SaveStatus, Stored,
    provide_doc_store, rebase, resume_here, use_doc, use_doc_form, use_doc_store,
};
pub use expr::SLOPE_UNIT;
pub use expr::{evaluate as evaluate_expression, format_number};
pub use fields::{
    CheckEntry, InfoMore, QuickEntry,
    AMOUNT_TO, AmountLine, AmountType, Unread, UnreadInputs, unread_lines, use_unread_above, use_unread_inputs, CellKind, CellValue, Checkbox, InputTable, input_id, TableCell, TableColumn, TableEdit, TableRow, Choice, ChoiceEntry, Citation, EngineerInput, NameValue, ProjectName, ProjectNames, NumberEntry, TextEntry, read_plain, read_with, InfoTable, EngineerOutput, Field, InputUse, NumberField,
    ProjectSelect, TextArea, TextInput, UsageButton, UsagePanel, UseCheck, UseNode, UseStep,
    UsedByPanel, read_number,
};
pub use gallery::UiGallery;
pub use icons::Icon;
pub use layout::{
    Button, Commands, Deck, Fields, Inputs, MenuBar, Page, Pod, Ribbon, RibbonButton, RibbonGroup, RibbonLink,
    RibbonMenu, RibbonMenuItem, Row, Stage, Suite, Table, Wide, bump_generation, button_class,
    use_page_generation, use_sheet,
};
pub use pick::{Pick, provide_pick, use_pick, use_picked};
pub use scope::{
    is_active_path, project_path, provide_project_scope, scoped_path, use_project_scope,
    use_route_path,
};
use ses_ports::Principal;
pub use ses_ports::client::{ApiClient, ApiError};
pub use ses_ports::fmt::{fmt_money, hours_minutes, parse_duration, parse_money, stamp, today};
pub use time::sleep;
pub use tree::{TreeEmpty, TreeGroup, TreeLeaf};
pub use windows::{
    WindowRequest, Windows, provide_windows, share_pick, shared_pick, use_shared_pick, use_windows,
};

/// The application stylesheet. The shell injects it once.
pub const CSS: &str = include_str!("../assets/ses.css");

/// The signed-in API client (provided by the shell).
pub fn use_api() -> ApiClient {
    use_context::<ApiClient>()
}

/// The signed-in person (provided by the shell for everything it renders after sign-in).
pub fn use_principal() -> Principal {
    use_context::<Principal>()
}

/// Fetch again. Takes the resource by value so async blocks can call it.
pub fn reload<T: 'static>(mut resource: Resource<T>) {
    resource.restart();
}

/// Show an error message if there is one.
pub fn show_error(error: Signal<Option<String>>) -> Element {
    match error() {
        Some(message) => rsx! { Banner { tone: Tone::Bad, message } },
        None => rsx! {},
    }
}

/// Show a loading note, an error, or the loaded value.
pub fn show<T: 'static>(
    res: Resource<Result<T, ApiError>>,
    render: impl FnOnce(&T) -> Element,
) -> Element {
    match &*res.read() {
        None => rsx! { div { class: "loading", "Loading…" } },
        Some(Err(e)) => rsx! { Banner { tone: Tone::Bad, message: e.to_string() } },
        Some(Ok(value)) => render(value),
    }
}

/// Like [`show`] for lists: an [`EmptyState`] with `empty` when there is
/// nothing to show.
pub fn show_list<T: 'static>(
    res: Resource<Result<Vec<T>, ApiError>>,
    empty: &str,
    render: impl FnOnce(&[T]) -> Element,
) -> Element {
    show(res, |list| {
        if list.is_empty() {
            rsx! { EmptyState { message: empty.to_string() } }
        } else {
            render(list)
        }
    })
}
