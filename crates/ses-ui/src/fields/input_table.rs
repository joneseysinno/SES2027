//! The one input table in SES (aj, 2026-12-22): the foundation every table
//! a person types into is built on.
//!
//! * Headers are centred in their columns, each with an info button.
//! * Cells are rounded boxes, drawn by the same inputs as everywhere else
//!   ([`EngineerInput`] for numbers, [`TextEntry`], [`ChoiceEntry`]).
//! * There is **always an empty row at the bottom**. The first entry in it
//!   makes it a real row, and a new empty row appears under it, so there is
//!   no "Add" button and nothing typed is ever held back.
//! * Every row can be linked, duplicated and deleted.
//! * A cell can hold a small table of its own, one line for each type the
//!   row carries ([`CellKind::Amounts`]).
//!
//! The table knows kinds of data, not calculators. It holds none of the
//! rows: it is given them and says what the person did ([`TableEdit`]). The
//! page applies the edit and hands the new rows back. What a row may link
//! to, and what a link fills in, is the page's business too: it passes
//! `links` and marks the cells the link owns as `locked`.
//!
//! **Why the empty row keeps its focus.** Leaving the first cell with Tab
//! makes the row real while the next cell already has the cursor. The empty
//! row therefore keeps its key (and so its boxes) when it becomes real
//! ([`RowKeys`]); a table that drew it as a separate "new row" would throw
//! the focused box away.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;

use super::amounts::{AmountLine, AmountLines, AmountType};
use super::cite::{EngineerInfoBody, InfoChoices, InfoMore};
use super::{Choice, ChoiceEntry, Citation, EngineerInput, NameValue, TextEntry};
use crate::Icon;

/// What a column holds.
#[derive(Debug, Clone, PartialEq)]
pub enum CellKind {
    Number {
        /// The cell may be blank.
        optional: bool,
        integer: bool,
        /// Not an engineering quantity (a count, money): no units, no math.
        plain: bool,
    },
    Text,
    Choice(Vec<Choice>),
    Toggle,
    /// A small table in the cell: an amount for each of these types the row
    /// carries. An edit of an amount names its type as the column.
    Amounts(Vec<AmountType>),
}

impl CellKind {
    pub fn number() -> Self {
        CellKind::Number { optional: false, integer: false, plain: false }
    }

    pub fn optional() -> Self {
        CellKind::Number { optional: true, integer: false, plain: false }
    }
}

/// One column: its header, its kind, and what its info button says.
#[derive(Debug, Clone, PartialEq)]
pub struct TableColumn {
    /// Names the column in a [`TableEdit`].
    pub id: String,
    pub label: String,
    /// The unit of the column's numbers, shown once in the header. Empty
    /// when it differs by row ([`TableCell::unit`]).
    pub unit: String,
    pub kind: CellKind,
    /// Shown grey in the empty row: the value the row starts with when
    /// this cell is not the one filled in.
    pub start: String,
    /// The unit an entry in the empty row is read in, when `unit` is empty.
    pub start_unit: String,
    /// The row says the unit in another cell ("Area (psf)"), so the number
    /// cells do not repeat it.
    pub quiet_unit: bool,
    pub summary: String,
    pub restrictions: String,
    pub refs: Vec<Citation>,
    /// Example, notes and basis.
    pub more: InfoMore,
}

impl TableColumn {
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: CellKind) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            unit: String::new(),
            kind,
            start: String::new(),
            start_unit: String::new(),
            quiet_unit: false,
            summary: String::new(),
            restrictions: String::new(),
            refs: Vec::new(),
            more: InfoMore::default(),
        }
    }

    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }

    pub fn start(mut self, start: impl Into<String>) -> Self {
        self.start = start.into();
        self
    }

    pub fn start_unit(mut self, unit: impl Into<String>) -> Self {
        self.start_unit = unit.into();
        self
    }

    pub fn quiet_unit(mut self) -> Self {
        self.quiet_unit = true;
        self
    }

    /// What the column is, for its info button.
    pub fn about(mut self, summary: impl Into<String>) -> Self {
        self.summary = summary.into();
        self
    }

    /// The header's text and its unit. A label that already ends in the
    /// unit (`p (psf)`, `+ plf`) does not say it twice.
    fn heading(&self) -> (String, String) {
        let label = self.label.trim();
        if self.unit.is_empty() {
            return (label.to_string(), String::new());
        }
        if let Some(bare) = label.strip_suffix(&format!("({})", self.unit)) {
            return (bare.trim_end().to_string(), self.unit.clone());
        }
        if label.split_whitespace().last() == Some(self.unit.as_str()) {
            return (label.to_string(), String::new());
        }
        (label.to_string(), self.unit.clone())
    }

    /// The info part's limits line, with how a number may be typed.
    fn reads(&self) -> String {
        let how = match &self.kind {
            CellKind::Number { plain: false, .. } => {
                let unit = if self.unit.is_empty() { &self.start_unit } else { &self.unit };
                if unit.is_empty() {
                    "A number, or math such as 3*1.5.".to_string()
                } else {
                    format!("Read in {unit}. Other units and math are converted.")
                }
            }
            CellKind::Number { integer: true, .. } => "A whole number.".into(),
            CellKind::Amounts(_) => "One line for each type. Read in the unit beside the box; other units and math are converted.".into(),
            _ => String::new(),
        };
        [self.restrictions.as_str(), how.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// What a cell holds.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Number(Option<f64>),
    Text(String),
    /// The chosen option's id.
    Choice(String),
    Toggle(bool),
    Amounts(Vec<AmountLine>),
    /// This row does not use the column.
    NotUsed,
}

/// One cell of a row.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    pub value: CellValue,
    /// The number's unit when it is not the column's (shown in the cell).
    pub unit: String,
    /// The stored expression the number was worked from.
    pub expr: Option<String>,
    /// The sheet cannot work the expression, and says why.
    pub invalid: Option<String>,
    /// Read only, with the reason (the row's link fills it in).
    pub locked: Option<String>,
    /// Shown grey while a text cell is blank, such as the tag a picture
    /// gives a load nobody has named.
    pub placeholder: String,
    /// The row's amounts taper: each line of a [`CellValue::Amounts`] cell
    /// has a second box.
    pub tapers: bool,
}

impl TableCell {
    pub fn new(value: CellValue) -> Self {
        Self { value, unit: String::new(), expr: None, invalid: None, locked: None, placeholder: String::new(), tapers: false }
    }

    pub fn number(value: impl Into<Option<f64>>) -> Self {
        Self::new(CellValue::Number(value.into()))
    }

    pub fn text(value: impl Into<String>) -> Self {
        Self::new(CellValue::Text(value.into()))
    }

    pub fn choice(id: impl Into<String>) -> Self {
        Self::new(CellValue::Choice(id.into()))
    }

    pub fn not_used() -> Self {
        Self::new(CellValue::NotUsed)
    }

    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }

    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn tapers(mut self, tapers: bool) -> Self {
        self.tapers = tapers;
        self
    }

    pub fn locked(mut self, why: Option<String>) -> Self {
        self.locked = why;
        self
    }
}

/// One row: a cell for each column, in column order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
    /// What the row is linked to, in words ("Roof").
    pub link: Option<String>,
}

/// The element id of the input, table or table row at `path`, so that a
/// picture or a message can bring it into view.
pub fn input_id(path: &str) -> String {
    format!("cf{}", path.replace('/', "-"))
}

/// What the person did. `row` counts from the top; `col` is
/// [`TableColumn::id`].
#[derive(Debug, Clone, PartialEq)]
pub enum TableEdit {
    /// The first entry in the empty row: append a row holding it.
    Add { col: String, value: CellValue, expr: Option<String> },
    Set { row: usize, col: String, value: CellValue },
    /// The expression behind a number changed (`None`: a plain number).
    Expr { row: usize, col: String, expr: Option<String> },
    /// The line `from` of an [`CellKind::Amounts`] cell is now of the type
    /// `to`; its amount stays.
    Retype { row: usize, from: String, to: String },
    /// Take the line `col` out of an [`CellKind::Amounts`] cell.
    Clear { row: usize, col: String },
    /// Put a copy of the row right under it.
    Duplicate { row: usize },
    Delete { row: usize },
    /// Link the row to the choice `to`. No `row`: the empty row, so append
    /// a row that is linked.
    Link { row: Option<usize>, to: String },
    /// Drop the link; the numbers stay and can be typed over.
    Unlink { row: usize },
}

/// A key for each row plus the empty one, so a row keeps its boxes (focus,
/// an unreadable entry) when rows above it come and go.
#[derive(Debug, Default)]
pub(super) struct RowKeys {
    keys: Vec<u64>,
    next: u64,
}

impl RowKeys {
    fn fresh(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Match `count` rows (the empty one included). Rows added at the end
    /// keep every key, so the empty row's boxes become the new row's.
    pub(super) fn fit(&mut self, count: usize) -> Vec<u64> {
        self.keys.truncate(count);
        while self.keys.len() < count {
            let k = self.fresh();
            self.keys.push(k);
        }
        self.keys.clone()
    }

    pub(super) fn deleted(&mut self, row: usize) {
        if row < self.keys.len() {
            self.keys.remove(row);
        }
    }

    fn duplicated(&mut self, row: usize) {
        if row < self.keys.len() {
            let k = self.fresh();
            self.keys.insert(row + 1, k);
        }
    }
}

/// A table a person types into. See the module docs.
#[component]
pub fn InputTable(
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    on_edit: EventHandler<TableEdit>,
    /// Where the rows are in the sheet's input (`/loads`), when a picture or
    /// a message may point at one: each row then has the id
    /// [`input_id`] gives `/loads/2`.
    #[props(default)]
    path: Option<String>,
    /// Shown over the table.
    #[props(default)]
    title: String,
    /// What a row may be linked to.
    #[props(default)]
    links: Vec<Choice>,
    /// Said on the link button when there is nothing to link to.
    #[props(default = "Nothing to link this row to yet.".to_string())]
    no_links: String,
    /// The page keeps expressions: number cells answer [`TableEdit::Expr`].
    #[props(default)]
    expressions: bool,
    /// The sheet's names an expression may use.
    #[props(default)]
    names: Vec<NameValue>,
    /// The rows belong to another table: no empty row, no row buttons.
    #[props(default)]
    fixed: bool,
    #[props(default)] disabled: bool,
) -> Element {
    let keys = use_hook(|| Rc::new(RefCell::new(RowKeys::default())));
    // The column whose info is open, and the row whose link part is open.
    let mut info = use_signal(|| None::<String>);
    let mut linking = use_signal(|| None::<u64>);

    let grows = !fixed && !disabled;
    let count = rows.len();
    let nested = columns.iter().any(|c| matches!(c.kind, CellKind::Amounts(_)));
    let row_keys = keys.borrow_mut().fit(count + usize::from(grows));
    let span = columns.len() + usize::from(grows);
    let shown = info().and_then(|id| columns.iter().find(|c| c.id == id).cloned());

    rsx! {
        div { class: "it",
            if !title.is_empty() {
                h4 { class: "it-title", "{title}" }
            }
            table { class: if nested { "it-table nested" } else { "it-table" },
                thead {
                    tr {
                        for c in columns.iter() {
                            ColumnHead {
                                key: "{c.id}",
                                column: c.clone(),
                                open: info().as_deref() == Some(c.id.as_str()),
                                on_info: move |id: String| {
                                    let same = info.peek().as_deref() == Some(id.as_str());
                                    info.set((!same).then_some(id));
                                },
                            }
                        }
                        if grows {
                            th { class: "it-tools", aria_label: "Row actions" }
                        }
                    }
                    if let Some(c) = shown {
                        tr { class: "it-info",
                            td { colspan: "{span}",
                                div { class: "it-panel",
                                    strong { "{c.label}" }
                                    EngineerInfoBody { summary: c.summary.clone(), restrictions: c.reads(), refs: c.refs.clone(), more: c.more.clone() }
                                    if let CellKind::Choice(list) = &c.kind {
                                        InfoChoices { choices: list.clone() }
                                    }
                                    if let CellKind::Amounts(types) = &c.kind {
                                        InfoChoices { choices: types.iter().map(|t| t.choice.clone()).collect::<Vec<_>>() }
                                    }
                                }
                            }
                        }
                    }
                }
                for (ix , key) in row_keys.into_iter().enumerate() {
                    {
                        let row = rows.get(ix).cloned();
                        let real = row.is_some();
                        let row = row.unwrap_or_default();
                        let link = row.link.clone();
                        let class = match (real, link.is_some()) {
                            (false, _) => "it-row empty",
                            (true, true) => "it-row linked",
                            (true, false) => "it-row",
                        };
                        let open = linking() == Some(key);
                        let on_delete = keys.clone();
                        let on_copy = keys.clone();
                        let link_title = match &link {
                            Some(l) => format!("Linked to {l}"),
                            None if links.is_empty() => no_links.clone(),
                            None => "Link this row".to_string(),
                        };
                        rsx! {
                            tbody {
                                key: "{key}",
                                class,
                                id: path.as_ref().filter(|_| ix < count).map(|p| input_id(&format!("{p}/{ix}"))),
                                tr {
                                    for (n , c) in columns.iter().enumerate() {
                                        td { key: "{c.id}",
                                            CellInput {
                                                column: c.clone(),
                                                cell: row.cells.get(n).cloned(),
                                                row: real.then_some(ix),
                                                hint: if n == 0 && !real { "New row".to_string() } else { String::new() },
                                                expressions,
                                                names: names.clone(),
                                                disabled,
                                                on_edit,
                                            }
                                        }
                                    }
                                    if grows {
                                        td { class: "it-tools",
                                            div { class: "it-buttons",
                                                // Out of the Tab order: Tab goes from the last
                                                // cell to the next row's first.
                                                button {
                                                    class: if link.is_some() || open { "it-btn on" } else { "it-btn" },
                                                    r#type: "button",
                                                    tabindex: "-1",
                                                    title: "{link_title}",
                                                    aria_label: "{link_title}",
                                                    disabled: links.is_empty() && link.is_none(),
                                                    onclick: move |_| linking.set((!open).then_some(key)),
                                                    Icon { name: "link" }
                                                }
                                                if real {
                                                    button {
                                                        class: "it-btn",
                                                        r#type: "button",
                                                        tabindex: "-1",
                                                        title: "Duplicate this row",
                                                        aria_label: "Duplicate this row",
                                                        onclick: move |_| {
                                                            on_copy.borrow_mut().duplicated(ix);
                                                            on_edit.call(TableEdit::Duplicate { row: ix });
                                                        },
                                                        Icon { name: "copy" }
                                                    }
                                                    button {
                                                        class: "it-btn danger",
                                                        r#type: "button",
                                                        tabindex: "-1",
                                                        title: "Delete this row",
                                                        aria_label: "Delete this row",
                                                        onclick: move |_| {
                                                            on_delete.borrow_mut().deleted(ix);
                                                            on_edit.call(TableEdit::Delete { row: ix });
                                                        },
                                                        Icon { name: "trash" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                if open && grows {
                                    tr { class: "it-info",
                                        td { colspan: "{span}",
                                            div { class: "it-panel it-link",
                                                if let Some(l) = link.clone() {
                                                    span { "Linked to " strong { "{l}" } }
                                                    button {
                                                        class: "btn small",
                                                        r#type: "button",
                                                        onclick: move |_| {
                                                            linking.set(None);
                                                            on_edit.call(TableEdit::Unlink { row: ix });
                                                        },
                                                        "Unlink"
                                                    }
                                                }
                                                if !links.is_empty() {
                                                    ChoiceEntry {
                                                        label: if link.is_some() { "Link to something else" } else { "Link to" },
                                                        choice: "",
                                                        choices: links.clone(),
                                                        on_choice: move |to: String| {
                                                            linking.set(None);
                                                            on_edit.call(TableEdit::Link { row: real.then_some(ix), to });
                                                        },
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
        }
    }
}

#[component]
fn ColumnHead(column: TableColumn, open: bool, on_info: EventHandler<String>) -> Element {
    let (label, unit) = column.heading();
    let id = column.id.clone();
    rsx! {
        th { scope: "col",
            "{label} "
            // A header may wrap; its unit and button stay together.
            span { class: "it-keep",
                if !unit.is_empty() {
                    span { class: "it-unit", "({unit})" }
                }
                button {
                    class: if open { "eng-info on" } else { "eng-info" },
                    r#type: "button",
                    title: "About {label}",
                    aria_label: "About {label}",
                    aria_expanded: "{open}",
                    onclick: move |_| on_info.call(id.clone()),
                    "i"
                }
            }
        }
    }
}

/// One cell. The empty row's cell and a real one are the same call to the
/// same input, so its box survives the row becoming real.
#[component]
fn CellInput(
    column: TableColumn,
    /// `None` in the empty row.
    cell: Option<TableCell>,
    row: Option<usize>,
    hint: String,
    expressions: bool,
    names: Vec<NameValue>,
    disabled: bool,
    on_edit: EventHandler<TableEdit>,
) -> Element {
    // The empty row's expression comes just before its number: held here
    // so both arrive in one `Add`.
    let held = use_hook(|| Rc::new(RefCell::new(None::<String>)));
    let col = column.id.clone();
    let send = {
        let held = held.clone();
        move |value: CellValue| {
            on_edit.call(match row {
                Some(row) => TableEdit::Set { row, col: col.clone(), value },
                None => TableEdit::Add { col: col.clone(), value, expr: held.borrow_mut().take() },
            });
        }
    };
    let empty = cell.is_none();
    let cell = cell.unwrap_or_else(|| {
        TableCell::new(match &column.kind {
            CellKind::Number { .. } => CellValue::Number(None),
            CellKind::Text => CellValue::Text(String::new()),
            CellKind::Choice(_) => CellValue::Choice(String::new()),
            CellKind::Toggle => CellValue::Toggle(false),
            CellKind::Amounts(_) => CellValue::Amounts(Vec::new()),
        })
        .unit(column.start_unit.clone())
    });
    let start = match (empty, column.start.is_empty()) {
        (true, true) => hint,
        // Also in a real row: a cell that got its starting value while it
        // had the cursor shows it grey until it is left or typed in.
        (_, _) => column.start.clone(),
    };
    // Also what a message calls the cell.
    let title = match row {
        Some(row) => format!("{}, row {}", column.label, row + 1),
        None => format!("{}, new row", column.label),
    };
    match (&column.kind, cell.value) {
        (_, CellValue::NotUsed) => rsx! {
            div { class: "it-na", title: "Not used by this row", "—" }
        },
        (CellKind::Number { optional, integer, plain }, CellValue::Number(value)) => {
            let own_unit = column.unit.is_empty();
            let unit = if own_unit { cell.unit.clone() } else { column.unit.clone() };
            let col = column.id.clone();
            let on_expr = expressions.then(|| {
                EventHandler::new(move |expr: Option<String>| match row {
                    Some(row) => on_edit.call(TableEdit::Expr { row, col: col.clone(), expr }),
                    None => *held.borrow_mut() = expr,
                })
            });
            rsx! {
                div { class: if own_unit && !column.quiet_unit { "it-cell own-unit" } else { "it-cell" },
                    EngineerInput {
                        compact: true,
                        value,
                        unit,
                        optional: *optional || empty,
                        integer: *integer,
                        plain: *plain,
                        // The empty row waits until the cell is left: a
                        // half-typed number is not a row.
                        live: !empty,
                        expr: cell.expr.clone(),
                        on_expr,
                        names,
                        invalid: cell.invalid.clone(),
                        locked: cell.locked.clone(),
                        disabled,
                        title,
                        placeholder: if !empty && *optional { "—".to_string() } else { start },
                        on_value: move |v: Option<f64>| {
                            if !empty || v.is_some() {
                                send(CellValue::Number(v));
                            }
                        },
                    }
                }
            }
        }
        (CellKind::Choice(choices), CellValue::Choice(choice)) => rsx! {
            div { class: "it-cell",
                ChoiceEntry {
                    compact: true,
                    choice,
                    choices: choices.clone(),
                    placeholder: start,
                    locked: cell.locked.clone(),
                    disabled,
                    on_choice: move |id: String| send(CellValue::Choice(id)),
                }
            }
        },
        (CellKind::Amounts(types), CellValue::Amounts(lines)) => rsx! {
            AmountLines {
                types: types.clone(),
                lines,
                unit: cell.unit.clone(),
                row,
                locked: cell.locked.clone(),
                tapers: cell.tapers,
                expressions,
                names,
                disabled,
                on_edit,
            }
        },
        (CellKind::Toggle, CellValue::Toggle(on)) => rsx! {
            div { class: "it-cell it-check",
                input {
                    r#type: "checkbox",
                    checked: on,
                    title,
                    disabled: disabled || cell.locked.is_some(),
                    onchange: move |e| send(CellValue::Toggle(e.checked())),
                }
            }
        },
        (_, value) => {
            let text = match value {
                CellValue::Text(t) | CellValue::Choice(t) => t,
                _ => String::new(),
            };
            rsx! {
                div { class: "it-cell",
                    TextEntry {
                        compact: true,
                        text,
                        live: false,
                        placeholder: if empty { start } else { cell.placeholder.clone() },
                        locked: cell.locked.clone(),
                        disabled,
                        on_text: move |t: String| {
                            if !empty || !t.trim().is_empty() {
                                send(CellValue::Text(t));
                            }
                        },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_empty_row_keeps_its_key_when_it_becomes_real() {
        let mut k = RowKeys::default();
        let before = k.fit(3);
        let after = k.fit(4);
        assert_eq!(after[..3], before[..]);
        assert!(!before.contains(&after[3]));
    }

    #[test]
    fn rows_keep_their_keys_when_one_above_is_deleted_or_copied() {
        let mut k = RowKeys::default();
        let before = k.fit(4);
        k.deleted(1);
        assert_eq!(k.fit(3), vec![before[0], before[2], before[3]]);
        k.duplicated(0);
        let now = k.fit(4);
        assert_eq!((now[0], now[2], now[3]), (before[0], before[2], before[3]));
        assert!(!before.contains(&now[1]), "the copy is a new row");
    }

    #[test]
    fn a_delete_the_page_has_not_applied_yet_leaves_the_others_alone() {
        let mut k = RowKeys::default();
        let before = k.fit(3);
        k.deleted(0);
        k.fit(3);
        assert_eq!(k.fit(2), vec![before[1], before[2]]);
    }

    #[test]
    fn a_header_says_its_unit_once() {
        let h = |label: &str, unit: &str| TableColumn::new("c", label, CellKind::number()).unit(unit).heading();
        assert_eq!(h("From left", "ft"), ("From left".into(), "ft".into()));
        assert_eq!(h("p (psf)", "psf"), ("p".into(), "psf".into()));
        assert_eq!(h("+ plf", "plf"), ("+ plf".into(), String::new()));
        assert_eq!(h("Cp", ""), ("Cp".into(), String::new()));
    }
}
