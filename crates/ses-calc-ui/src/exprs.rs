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
    pub fn remove_row(mut self, table: &str, row: usize) {
        let prefix = format!("{table}/");
        let mut changed = false;
        let mut next = Exprs::new();
        for (path, e) in self.exprs.peek().iter() {
            let Some(rest) = path.strip_prefix(&prefix) else {
                next.insert(path.clone(), e.clone());
                continue;
            };
            let (ix, tail) = rest.split_once('/').unwrap_or((rest, ""));
            match ix.parse::<usize>() {
                Ok(i) if i == row => changed = true,
                Ok(i) if i > row => {
                    changed = true;
                    next.insert(format!("{prefix}{}/{tail}", i - 1), e.clone());
                }
                _ => {
                    next.insert(path.clone(), e.clone());
                }
            }
        }
        if changed {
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

/// Make an [`ExprStore`] for this page and give it to the components
/// below (`CalcForm`, the results page).
pub fn use_expr_store() -> ExprStore {
    let exprs = use_signal(Exprs::new);
    let problems = use_signal(Vec::<Problem>::new);
    let globals = use_signal(Vec::new);
    use_context_provider(|| ExprStore { exprs, problems, globals })
}

/// The sheet's numbers as names an expression may use, then the
/// project's criteria values (`store`).
pub fn name_values(schema: &Schema, input: &Value, store: Option<&ExprStore>) -> Vec<NameValue> {
    let mut all = ses_calc::exprs::names(schema, input);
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
