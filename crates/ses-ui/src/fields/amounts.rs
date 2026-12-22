//! The small table inside a table cell: one line for each type a row
//! carries, such as the load types of a load (aj, 2026-12-22):
//!
//! ```text
//! [D v] [150] plf  x
//! [L v] [400] plf  x
//! [S v] [   ]            <- always an empty line
//! ```
//!
//! A type appears once, so a line goes by its type's id. The page hears of
//! an amount as an edit of the column with that id ([`TableEdit::Set`],
//! [`TableEdit::Expr`]), as if each type had a column of its own: how a row
//! stores its amounts, and the paths of their expressions, do not depend on
//! how the table shows them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dioxus::prelude::*;

use super::input_table::RowKeys;
use super::{CellValue, Choice, ChoiceEntry, EngineerInput, NameValue, TableCell, TableEdit};

/// A type a line may have.
#[derive(Debug, Clone, PartialEq)]
pub struct AmountType {
    pub choice: Choice,
    /// The unit its amounts are typed in. Empty: the row's
    /// ([`TableCell::unit`]).
    pub unit: String,
}

/// One line: a type and its amount.
#[derive(Debug, Clone, PartialEq)]
pub struct AmountLine {
    /// The type ([`Choice::id`]).
    pub id: String,
    /// A [`CellValue::Number`].
    pub cell: TableCell,
}

/// The types line `own` may have: its own and those no other line has. The
/// empty line has no type of its own.
fn open_types(types: &[AmountType], lines: &[AmountLine], own: Option<&str>) -> Vec<Choice> {
    types
        .iter()
        .filter(|t| own == Some(t.choice.id.as_str()) || lines.iter().all(|l| l.id != t.choice.id))
        .map(|t| t.choice.clone())
        .collect()
}

fn types_label(types: &[Choice], id: &str) -> String {
    types.iter().find(|c| c.id == id).map_or_else(|| id.to_string(), |c| c.label.clone())
}

/// The lines of one cell. `row` is `None` in the table's empty row, where
/// the first entry adds the row.
#[component]
pub(super) fn AmountLines(
    types: Vec<AmountType>,
    lines: Vec<AmountLine>,
    /// The row's unit, for types without their own.
    unit: String,
    row: Option<usize>,
    /// Read only, with the reason.
    locked: Option<String>,
    expressions: bool,
    names: Vec<NameValue>,
    disabled: bool,
    on_edit: EventHandler<TableEdit>,
) -> Element {
    let keys = use_hook(|| Rc::new(RefCell::new(RowKeys::default())));
    // Tab left the empty line: the cursor belongs in the next empty line,
    // which is not drawn yet.
    let tabbed = use_hook(|| Rc::new(Cell::new(false)));
    let count = lines.len();
    let grows = locked.is_none() && !disabled && count < types.len();
    let line_keys = keys.borrow_mut().fit(count + usize::from(grows));

    rsx! {
        div { class: "it-lines",
            if line_keys.is_empty() {
                div { class: "it-na", title: locked.clone().unwrap_or_default(), "—" }
            }
            for (ix , key) in line_keys.into_iter().enumerate() {
                AmountRow {
                    key: "{key}",
                    choices: open_types(&types, &lines, lines.get(ix).map(|l| l.id.as_str())),
                    unit: {
                        let id = lines.get(ix).map(|l| l.id.clone()).or_else(|| {
                            open_types(&types, &lines, None).first().map(|c| c.id.clone())
                        });
                        types
                            .iter()
                            .find(|t| Some(&t.choice.id) == id.as_ref())
                            .filter(|t| !t.unit.is_empty())
                            .map_or_else(|| unit.clone(), |t| t.unit.clone())
                    },
                    line: lines.get(ix).cloned(),
                    row,
                    locked: locked.clone(),
                    expressions,
                    names: names.clone(),
                    disabled,
                    tabbed: Tabbed(tabbed.clone()),
                    on_remove: {
                        let keys = keys.clone();
                        move |_| keys.borrow_mut().deleted(ix)
                    },
                    on_edit,
                }
            }
        }
    }
}

/// Shared by the lines of a cell; never a reason to draw one again.
#[derive(Clone)]
struct Tabbed(Rc<Cell<bool>>);

impl PartialEq for Tabbed {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// One line. The empty line and a real one are the same call to the same
/// inputs, so the boxes survive the line becoming real.
#[component]
fn AmountRow(
    /// What the type may be; the first is what an amount typed into the
    /// empty line becomes.
    choices: Vec<Choice>,
    unit: String,
    /// `None`: the empty line.
    line: Option<AmountLine>,
    row: Option<usize>,
    locked: Option<String>,
    expressions: bool,
    names: Vec<NameValue>,
    disabled: bool,
    tabbed: Tabbed,
    on_remove: EventHandler<()>,
    on_edit: EventHandler<TableEdit>,
) -> Element {
    let id = use_hook(|| format!("itl-{}", super::engineer_input::next_id()));
    // In the table's empty row an expression waits for its number, so both
    // arrive in one `Add`.
    let held = use_hook(|| Rc::new(RefCell::new(None::<String>)));
    let empty = line.is_none();
    let first = choices.first().cloned().unwrap_or_default();
    let col = line.as_ref().map_or_else(|| first.id.clone(), |l| l.id.clone());
    let cell = line.map_or_else(|| TableCell::number(None), |l| l.cell);
    let value = match cell.value {
        CellValue::Number(v) => v,
        _ => None,
    };
    let send = {
        let held = held.clone();
        move |col: String, value: f64| {
            let value = CellValue::Number(Some(value));
            on_edit.call(match row {
                Some(row) => TableEdit::Set { row, col, value },
                None => TableEdit::Add { col, value, expr: held.borrow_mut().take() },
            });
        }
    };
    let on_expr = expressions.then(|| {
        let col = col.clone();
        EventHandler::new(move |expr: Option<String>| match row {
            // A number typed into the empty line has no expression to forget.
            Some(_) if empty && expr.is_none() => {}
            Some(row) => on_edit.call(TableEdit::Expr { row, col: col.clone(), expr }),
            None => *held.borrow_mut() = expr,
        })
    });
    let pick = {
        let (send, col) = (send.clone(), col.clone());
        move |to: String| match (empty, row) {
            // The type first: the line is there, its amount to come.
            (true, _) => send(to, 0.0),
            (false, Some(row)) if to != col => on_edit.call(TableEdit::Retype { row, from: col.clone(), to }),
            _ => {}
        }
    };
    let (on_mount, on_tab, on_enter) = (tabbed.0.clone(), tabbed.0.clone(), tabbed.0);
    let (gone, amount_col) = (col.clone(), col.clone());
    // Also what a message calls the amount.
    let name = types_label(&choices, &col);
    let title = match row {
        Some(row) => format!("{name}, row {}", row + 1),
        None => format!("{name}, new row"),
    };
    let removable = !empty && !disabled && locked.is_none();
    let shown_unit = unit.clone();
    let shown = if empty { String::new() } else { col };
    rsx! {
        div {
            id: "{id}",
            class: if empty { "it-line blank" } else { "it-line" },
            onmounted: {
                let id = id.clone();
                move |_| {
                    if empty && on_mount.replace(false) {
                        let js = format!("document.querySelector('#{id} select')?.focus();");
                        spawn(async move {
                            let _ = document::eval(&js).await;
                        });
                    }
                }
            },
            onfocusin: move |_| on_enter.set(false),
            div { class: "it-cell it-type",
                ChoiceEntry {
                    compact: true,
                    choice: shown,
                    choices,
                    placeholder: first.label,
                    locked: locked.clone(),
                    disabled,
                    on_choice: pick,
                }
            }
            div {
                class: "it-cell",
                onkeydown: move |e: KeyboardEvent| {
                    if empty && e.key() == Key::Tab && !e.modifiers().shift() {
                        on_tab.set(true);
                    }
                },
                EngineerInput {
                    compact: true,
                    value,
                    unit,
                    optional: empty,
                    // The empty line waits until the box is left: a
                    // half-typed number is not a load.
                    live: !empty,
                    expr: cell.expr,
                    on_expr,
                    names,
                    invalid: cell.invalid,
                    locked,
                    disabled,
                    title,
                    placeholder: "0",
                    on_value: move |v: Option<f64>| {
                        if let Some(v) = v {
                            send(amount_col.clone(), v);
                        }
                    },
                }
            }
            span { class: "it-unit", "{shown_unit}" }
            // Out of the Tab order, like the row's buttons.
            if let Some(row) = row.filter(|_| removable) {
                button {
                    class: "it-btn it-x danger",
                    r#type: "button",
                    tabindex: "-1",
                    title: "Remove this type",
                    aria_label: "Remove this type",
                    onclick: move |_| {
                        on_remove.call(());
                        on_edit.call(TableEdit::Clear { row, col: gone.clone() });
                    },
                    "×"
                }
            } else {
                span { class: "it-btn-room" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_is_offered_until_a_line_has_it() {
        let types: Vec<AmountType> = ["dead", "live", "snow"]
            .map(|id| AmountType { choice: Choice::plain(id), unit: String::new() })
            .to_vec();
        let line = |id: &str| AmountLine { id: id.into(), cell: TableCell::number(1.0) };
        let ids = |own: Option<&str>, lines: &[AmountLine]| {
            open_types(&types, lines, own).into_iter().map(|c| c.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(None, &[]), ["dead", "live", "snow"]);
        let lines = [line("live"), line("dead")];
        assert_eq!(ids(None, &lines), ["snow"], "what an amount typed next becomes");
        assert_eq!(ids(Some("live"), &lines), ["live", "snow"]);
    }
}
