//! The small table inside a table cell: one line for each type a row
//! carries, such as the load types of a load (aj, 2026-12-22):
//!
//! ```text
//! [D v] [150] plf  x
//! [L v] [400] plf  x
//! [S v] [   ]            <- always an empty line
//! ```
//!
//! While nobody is in it the cell is one line, written like a load's label in
//! the pictures: `D 150, L 400 plf` (aj, 2026-12-22). A click or Tab opens
//! the lines; leaving the cell folds them again, unless one holds an entry
//! that cannot be read, which has to stay in sight.
//!
//! A type appears once, so a line goes by its type's id. The page hears of
//! an amount as an edit of the column with that id ([`TableEdit::Set`],
//! [`TableEdit::Expr`]), as if each type had a column of its own: how a row
//! stores its amounts, and the paths of their expressions, do not depend on
//! how the table shows them.
//!
//! In a row that tapers ([`TableCell::tapers`]) a line has a second box, for
//! the amount at the row's To end: `[S v] [280] to [0] plf`. Its column is
//! the type's id and [`AMOUNT_TO`]. Blank is the same at both ends.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dioxus::prelude::*;

use super::engineer_input::next_id;
use super::input_table::RowKeys;
use crate::expr::format_number;
use super::{CellValue, Choice, ChoiceEntry, EngineerInput, NameValue, TableCell, TableEdit};

/// Ends the column id of a line's second amount.
pub const AMOUNT_TO: &str = "_to";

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
    /// The amount at the row's To end, in a row that tapers.
    pub to: Option<TableCell>,
}

impl AmountLine {
    pub fn new(id: impl Into<String>, cell: TableCell) -> Self {
        Self { id: id.into(), cell, to: None }
    }

    fn cells(&self) -> impl Iterator<Item = &TableCell> {
        std::iter::once(&self.cell).chain(&self.to)
    }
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

/// The unit the amounts of type `id` are typed in.
fn unit_of(types: &[AmountType], id: &str, row_unit: &str) -> String {
    types
        .iter()
        .find(|t| t.choice.id == id && !t.unit.is_empty())
        .map_or_else(|| row_unit.to_string(), |t| t.unit.clone())
}

/// `1200` as `1,200`, the way the pictures write it.
fn with_commas(v: f64) -> String {
    let s = format_number(v);
    let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |r| ("-", r));
    let (whole, rest) = s.find('.').map_or((s, ""), |i| s.split_at(i));
    let mut out = String::from(sign);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + rest
}

/// The folded cell: `D 150, L 400 plf`, or `S 280 to 0 plf` in a row that
/// tapers. The unit is said once for the
/// amounts that share it: `W 900, E 700 lb, D 40 plf`.
fn one_line(types: &[AmountType], lines: &[AmountLine], row_unit: &str) -> String {
    let units: Vec<String> = lines.iter().map(|l| unit_of(types, &l.id, row_unit)).collect();
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        let label = types.iter().find(|t| t.choice.id == l.id).map_or(l.id.as_str(), |t| t.choice.label.as_str());
        let value = match l.cell.value {
            CellValue::Number(Some(v)) => with_commas(v),
            _ => "—".into(),
        };
        let value = match l.to.as_ref().map(|t| &t.value) {
            Some(CellValue::Number(Some(to))) => format!("{value} to {}", with_commas(*to)),
            _ => value,
        };
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("{label} {value}"));
        if units.get(i + 1) != Some(&units[i]) && !units[i].is_empty() {
            out.push(' ');
            out.push_str(&units[i]);
        }
    }
    out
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
    /// Each line has a second box, for the row's To end.
    tapers: bool,
    expressions: bool,
    names: Vec<NameValue>,
    disabled: bool,
    on_edit: EventHandler<TableEdit>,
) -> Element {
    let keys = use_hook(|| Rc::new(RefCell::new(RowKeys::default())));
    // Tab left the empty line: the cursor belongs in the next empty line,
    // which is not drawn yet.
    let tabbed = use_hook(|| Rc::new(Cell::new(false)));
    let id = use_hook(|| format!("itc-{}", next_id()));
    // Somebody is in the cell.
    let mut open = use_signal(|| false);
    let count = lines.len();

    // Focus moves between the boxes of the cell too, and a line just added
    // takes it a moment later: look where it ended up. An entry that cannot
    // be read keeps the cell open.
    let on_leave = {
        let id = id.clone();
        move |_| {
            let js = format!(
                "await new Promise((r) => setTimeout(r, 150)); const c = document.getElementById('{id}'); \
                 return !!c && !c.contains(document.activeElement) && !c.querySelector('.eng-box.bad');"
            );
            spawn(async move {
                if let Ok(left) = document::eval(&js).await
                    && left.as_bool() == Some(true)
                {
                    open.set(false);
                }
            });
        }
    };
    let broken = lines.iter().any(|l| l.cells().any(|c| c.invalid.is_some()));
    if count > 0 && !open() && !broken {
        let text = one_line(&types, &lines, &unit);
        let worked: Vec<String> = lines
            .iter()
            .filter_map(|l| {
                let exprs: Vec<&str> = l.cells().filter_map(|c| c.expr.as_deref()).collect();
                (!exprs.is_empty()).then(|| format!("{} = {}", one_line(&types, std::slice::from_ref(l), &unit), exprs.join(" to ")))
            })
            .collect();
        let read_only = locked.is_some() || disabled;
        let title = locked.clone().unwrap_or_else(|| worked.join("; "));
        let class = [
            "it-fold",
            if locked.is_some() { "locked" } else { "" },
            if worked.is_empty() { "" } else { "worked" },
            if text.chars().count() > 34 { "long" } else { "" },
        ]
        .join(" ");
        // Into the first amount, once the lines are drawn.
        let go = format!(
            "for (let i = 0; i < 40; i++) {{ const b = document.querySelector('#{id} .it-line input'); \
             if (b) {{ b.focus(); b.select(); break; }} await new Promise((r) => setTimeout(r, 15)); }}"
        );
        let enter = EventHandler::new(move |()| {
            if read_only || *open.peek() {
                return;
            }
            open.set(true);
            let go = go.clone();
            spawn(async move {
                let _ = document::eval(&go).await;
            });
        });
        return rsx! {
            button {
                id: "{id}",
                class: "{class}",
                r#type: "button",
                title: "{title}",
                aria_label: if read_only { "{text}" } else { "{text}. Edit the load types" },
                aria_expanded: "false",
                disabled,
                tabindex: if read_only { "-1" } else { "0" },
                onfocus: move |_| enter(()),
                // A click does not give a button the cursor on every system.
                onclick: move |_| enter(()),
                "{text}"
                if !worked.is_empty() {
                    em { class: "eng-fx", "ƒ" }
                }
            }
        };
    }
    let grows = locked.is_none() && !disabled && count < types.len();
    let line_keys = keys.borrow_mut().fit(count + usize::from(grows));

    rsx! {
        div {
            id: "{id}",
            class: "it-lines",
            // Holds the cursor when a line that had it is removed.
            tabindex: "-1",
            onfocusin: move |_| {
                if !*open.peek() {
                    open.set(true);
                }
            },
            onfocusout: on_leave,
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
                        unit_of(&types, id.as_deref().unwrap_or_default(), &unit)
                    },
                    line: lines.get(ix).cloned(),
                    row,
                    locked: locked.clone(),
                    tapers,
                    expressions,
                    names: names.clone(),
                    disabled,
                    tabbed: Tabbed(tabbed.clone()),
                    on_remove: {
                        let keys = keys.clone();
                        let js = format!("document.getElementById('{id}')?.focus();");
                        move |_| {
                            keys.borrow_mut().deleted(ix);
                            let js = js.clone();
                            spawn(async move {
                                let _ = document::eval(&js).await;
                            });
                        }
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
    tapers: bool,
    expressions: bool,
    names: Vec<NameValue>,
    disabled: bool,
    tabbed: Tabbed,
    on_remove: EventHandler<()>,
    on_edit: EventHandler<TableEdit>,
) -> Element {
    let id = use_hook(|| format!("itl-{}", next_id()));
    // In the table's empty row an expression waits for its number, so both
    // arrive in one `Add`.
    let held = use_hook(|| Rc::new(RefCell::new(None::<String>)));
    let empty = line.is_none();
    let first = choices.first().cloned().unwrap_or_default();
    let col = line.as_ref().map_or_else(|| first.id.clone(), |l| l.id.clone());
    let (cell, to) = line.map_or_else(|| (TableCell::number(None), None), |l| (l.cell, l.to));
    let to = to.unwrap_or_else(|| TableCell::number(None));
    let to_value = match to.value {
        CellValue::Number(v) => v,
        _ => None,
    };
    let value = match cell.value {
        CellValue::Number(v) => v,
        _ => None,
    };
    let send = {
        let held = held.clone();
        move |col: String, value: Option<f64>| {
            let value = CellValue::Number(value);
            on_edit.call(match row {
                Some(row) => TableEdit::Set { row, col, value },
                None => TableEdit::Add { col, value, expr: held.borrow_mut().take() },
            });
        }
    };
    let on_expr = |col: String| expressions.then(|| {
        let held = held.clone();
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
            (true, _) => send(to, Some(0.0)),
            (false, Some(row)) if to != col => on_edit.call(TableEdit::Retype { row, from: col.clone(), to }),
            _ => {}
        }
    };
    let (on_mount, on_tab, on_enter) = (tabbed.0.clone(), tabbed.0.clone(), tabbed.0);
    let on_tab_to = on_tab.clone();
    let (gone, amount_col, to_col) = (col.clone(), col.clone(), format!("{col}{AMOUNT_TO}"));
    let (on_expr, on_expr_to) = (on_expr(col.clone()), on_expr(to_col.clone()));
    let send_to = send.clone();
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
            class: match (empty, tapers) {
                (true, true) => "it-line tapers blank",
                (true, false) => "it-line blank",
                (false, true) => "it-line tapers",
                (false, false) => "it-line",
            },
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
                    // With a second box, Tab goes there first.
                    if empty && !tapers && e.key() == Key::Tab && !e.modifiers().shift() {
                        on_tab.set(true);
                    }
                },
                EngineerInput {
                    compact: true,
                    value,
                    unit: unit.clone(),
                    optional: empty,
                    // The empty line waits until the box is left: a
                    // half-typed number is not a load.
                    live: !empty,
                    expr: cell.expr,
                    on_expr,
                    names: names.clone(),
                    invalid: cell.invalid,
                    locked: locked.clone(),
                    disabled,
                    title: if tapers { format!("{title}, at From") } else { title.clone() },
                    placeholder: "0",
                    on_value: move |v: Option<f64>| {
                        if v.is_some() {
                            send(amount_col.clone(), v);
                        }
                    },
                }
            }
            if tapers {
                span { class: "it-unit", "to" }
                div {
                    class: "it-cell",
                    onkeydown: move |e: KeyboardEvent| {
                        if empty && e.key() == Key::Tab && !e.modifiers().shift() {
                            on_tab_to.set(true);
                        }
                    },
                    EngineerInput {
                        compact: true,
                        value: to_value,
                        unit,
                        optional: true,
                        live: !empty,
                        expr: to.expr,
                        on_expr: on_expr_to,
                        names,
                        invalid: to.invalid,
                        locked,
                        disabled,
                        title: format!("{title}, at To"),
                        placeholder: "same",
                        on_value: move |v: Option<f64>| {
                            if !empty || v.is_some() {
                                send_to(to_col.clone(), v);
                            }
                        },
                    }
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
                    // Leave the cursor where it is: the cell must not fold
                    // under the click.
                    onmousedown: move |e: MouseEvent| e.prevent_default(),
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
    fn a_folded_cell_reads_like_the_pictures_label() {
        let of = |id: &str, label: &str, unit: &str| AmountType { choice: Choice::new(id, label), unit: unit.into() };
        let line = |id: &str, v: f64| AmountLine::new(id, TableCell::number(v));
        let types = [of("dead", "D", ""), of("live", "L", ""), of("snow", "S", "")];
        assert_eq!(one_line(&types, &[line("dead", 15.0), line("live", 40.5)], "psf"), "D 15, L 40.5 psf");
        assert_eq!(one_line(&types, &[line("snow", 1200.0)], "lb"), "S 1,200 lb");
        // A row that tapers says both ends; a blank second box is the same.
        let to = |l: AmountLine, v: Option<f64>| AmountLine { to: Some(TableCell::number(v)), ..l };
        let lines = [to(line("dead", 120.0), None), to(line("snow", 1280.0), Some(0.0))];
        assert_eq!(one_line(&types, &lines, "plf"), "D 120, S 1,280 to 0 plf");
        let mixed = [of("wind", "W", "lb"), of("seismic", "E", "lb"), of("dead", "D", "plf")];
        let lines = [line("wind", -900.0), line("seismic", 1234567.0), line("dead", 40.0)];
        assert_eq!(one_line(&mixed, &lines, ""), "W -900, E 1,234,567 lb, D 40 plf");
    }

    #[test]
    fn a_type_is_offered_until_a_line_has_it() {
        let types: Vec<AmountType> = ["dead", "live", "snow"]
            .map(|id| AmountType { choice: Choice::plain(id), unit: String::new() })
            .to_vec();
        let line = |id: &str| AmountLine::new(id, TableCell::number(1.0));
        let ids = |own: Option<&str>, lines: &[AmountLine]| {
            open_types(&types, lines, own).into_iter().map(|c| c.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(None, &[]), ["dead", "live", "snow"]);
        let lines = [line("live"), line("dead")];
        assert_eq!(ids(None, &lines), ["snow"], "what an amount typed next becomes");
        assert_eq!(ids(Some("live"), &lines), ["live", "snow"]);
    }
}
