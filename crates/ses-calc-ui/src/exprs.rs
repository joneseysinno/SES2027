//! Expressions typed into a sheet's number inputs, kept beside its input
//! (EngineerInput plan, 2026-12-21).
//!
//! A page that keeps expressions provides an [`ExprStore`] (the analysis
//! pages do, through their page save). [`crate::CalcForm`] then hands each
//! number input its stored expression and the sheet's other numbers as
//! names, works every expression out whenever an input moves
//! (`ses_calc::exprs::apply`), and fills [`ExprStore::problems`] when one
//! cannot be worked: the sheet shows those instead of results.

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::exprs::{Exprs, Name, Problem};
use ses_calc::schema::Schema;
use ses_ui::NameValue;

/// The page's expressions by input path, and the ones that cannot be
/// worked right now.
#[derive(Clone, Copy, PartialEq)]
pub struct ExprStore {
    pub exprs: Signal<Exprs>,
    pub problems: Signal<Vec<Problem>>,
    /// Names every sheet may use: the project's design criteria values
    /// (`ses_calc::exprs::criteria_names`).
    pub globals: Signal<Vec<(String, String, f64, String)>>,
    /// Every name an expression on this sheet may use, with its value now
    /// ([`use_exprs`] keeps it): for tables that are not drawn by the form.
    pub names: Signal<Vec<NameValue>>,
}

impl ExprStore {
    /// Keep `expr` for `path` (`None` forgets it: a plain number was typed).
    pub fn set(mut self, path: &str, expr: Option<String>) {
        let now = self.exprs.peek().get(path).cloned();
        if now == expr {
            return;
        }
        let mut all = self.exprs.peek().clone();
        match expr {
            Some(e) => all.insert(path.to_string(), e),
            None => all.remove(path),
        };
        self.exprs.set(all);
    }

    /// A table row was removed: forget its expressions and move the ones
    /// below it up (`/loads/3/w` becomes `/loads/2/w`).
    pub fn remove_row(self, table: &str, row: usize) {
        self.move_rows(table, |i| match i {
            i if i == row => vec![],
            i if i > row => vec![i - 1],
            i => vec![i],
        });
    }

    /// A table row was copied to the place under it: copy its expressions
    /// and move the ones below it down.
    pub fn duplicate_row(self, table: &str, row: usize) {
        self.move_rows(table, |i| match i {
            i if i == row => vec![i, i + 1],
            i if i > row => vec![i + 1],
            i => vec![i],
        });
    }

    fn move_rows(mut self, table: &str, to: impl Fn(usize) -> Vec<usize>) {
        let next = moved(&self.exprs.peek(), table, to);
        if *self.exprs.peek() != next {
            self.exprs.set(next);
        }
    }

    /// The criteria names for a sheet whose own names are `sheet`.
    pub fn global_names(&self, sheet: &[Name]) -> Vec<Name> {
        ses_calc::exprs::criteria_names(&self.globals.read(), sheet)
    }

    /// The problem with `path`'s expression, if it has one.
    pub fn problem(&self, path: &str) -> Option<String> {
        self.problems.read().iter().find(|p| p.path == path).map(|p| p.why.clone())
    }
}

/// `exprs` with each row of `table` moved to the rows `to` gives for it.
fn moved(exprs: &Exprs, table: &str, to: impl Fn(usize) -> Vec<usize>) -> Exprs {
    let prefix = format!("{table}/");
    let mut next = Exprs::new();
    for (path, e) in exprs {
        let row = path
            .strip_prefix(&prefix)
            .and_then(|rest| rest.split_once('/'))
            .and_then(|(ix, tail)| Some((ix.parse::<usize>().ok()?, tail)));
        match row {
            Some((ix, tail)) => {
                for i in to(ix) {
                    next.insert(format!("{prefix}{i}/{tail}"), e.clone());
                }
            }
            None => {
                next.insert(path.clone(), e.clone());
            }
        }
    }
    next
}

/// The calculator a form is for. Two are the same when they have one id.
#[derive(Clone, Copy)]
pub struct MethodRef(pub &'static dyn ses_calc::Method);

impl PartialEq for MethodRef {
    fn eq(&self, other: &Self) -> bool {
        self.0.id() == other.0.id()
    }
}

/// The sheet's own names: its inputs, and what `method` works out.
fn sheet_names(schema: &Schema, input: &Value, method: Option<MethodRef>) -> Vec<Name> {
    match method {
        Some(m) => ses_calc::exprs::names_of(m.0, schema, input),
        None => ses_calc::exprs::names(schema, input),
    }
}

/// Make an [`ExprStore`] for this page and give it to the components
/// below (`CalcForm`, the results page).
pub fn use_expr_store() -> ExprStore {
    let exprs = use_signal(Exprs::new);
    let problems = use_signal(Vec::<Problem>::new);
    let globals = use_signal(Vec::new);
    let names = use_signal(Vec::new);
    use_context_provider(|| ExprStore { exprs, problems, globals, names })
}

/// Work every expression of the page out whenever an input or an expression
/// moves, hand the changed numbers to the page (`on_edit`: a path in the
/// input and what it holds now), and say which cannot be worked: the sheet
/// then stops. Nothing happens on a page that keeps no expressions.
/// [`crate::CalcForm`] does this; a page with a form of its own calls it.
pub fn use_exprs(schema: &Schema, value: Value, on_edit: EventHandler<(String, Value)>, method: Option<MethodRef>) {
    let store = try_use_context::<ExprStore>();
    let schema = schema.clone();
    use_effect(use_reactive!(|value| {
        let Some(mut store) = store else { return };
        let names = name_values(&schema, &value, Some(&store), method);
        if *store.names.peek() != names {
            store.names.set(names);
        }
        let exprs = (store.exprs)();
        let mut worked = value.clone();
        let done = match method {
            Some(m) => ses_calc::exprs::settle(m.0, &schema, &mut worked, &exprs, |sheet| store.global_names(sheet)),
            None => {
                let globals = store.global_names(&ses_calc::exprs::names(&schema, &value));
                ses_calc::exprs::apply_with(&schema, &mut worked, &exprs, &globals)
            }
        };
        match done {
            Ok(changed) => {
                if !store.problems.peek().is_empty() {
                    store.problems.set(Vec::new());
                }
                for path in changed {
                    if let Some(v) = worked.pointer(&path) {
                        on_edit.call((path, v.clone()));
                    }
                }
            }
            Err(problems) => {
                if *store.problems.peek() != problems {
                    store.problems.set(problems);
                }
            }
        }
    }));
}

/// The sheet's numbers as names an expression may use, then the
/// project's criteria values (`store`).
pub fn name_values(schema: &Schema, input: &Value, store: Option<&ExprStore>, method: Option<MethodRef>) -> Vec<NameValue> {
    let mut all = sheet_names(schema, input, method);
    if let Some(s) = store {
        let g = s.global_names(&all);
        all.extend(g);
    }
    all.into_iter()
        .filter_map(|n| {
            let global = n.path.starts_with(ses_calc::exprs::CRITERIA);
            Some(NameValue {
                name: n.name,
                label: if global { format!("{} (criteria)", n.label) } else { n.label },
                value: n.value?,
                unit: n.unit,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_follow_their_rows() {
        let e: Exprs = [("/loads/0/x", "a"), ("/loads/1/x", "b"), ("/loads/2/x", "c"), ("/span", "d")]
            .into_iter()
            .map(|(p, e)| (p.to_string(), e.to_string()))
            .collect();
        let list = |e: Exprs| e.into_iter().map(|(p, e)| format!("{p}={e}")).collect::<Vec<_>>();
        let copied = moved(&e, "/loads", |i| if i == 1 { vec![1, 2] } else if i > 1 { vec![i + 1] } else { vec![i] });
        assert_eq!(list(copied), ["/loads/0/x=a", "/loads/1/x=b", "/loads/2/x=b", "/loads/3/x=c", "/span=d"]);
        let gone = moved(&e, "/loads", |i| if i == 0 { vec![] } else { vec![i - 1] });
        assert_eq!(list(gone), ["/loads/0/x=b", "/loads/1/x=c", "/span=d"]);
    }
}
