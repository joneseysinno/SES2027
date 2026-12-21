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
use ses_calc::exprs::{Exprs, Problem};
use ses_calc::schema::Schema;
use ses_ui::NameValue;

/// The page's expressions by input path, and the ones that cannot be
/// worked right now.
#[derive(Clone, Copy, PartialEq)]
pub struct ExprStore {
    pub exprs: Signal<Exprs>,
    pub problems: Signal<Vec<Problem>>,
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
    use_context_provider(|| ExprStore { exprs, problems })
}

/// The sheet's numbers as names an expression may use.
pub fn name_values(schema: &Schema, input: &Value) -> Vec<NameValue> {
    ses_calc::exprs::names(schema, input)
        .into_iter()
        .filter_map(|n| {
            Some(NameValue {
                name: n.name,
                label: n.label,
                value: n.value?,
                unit: n.unit,
            })
        })
        .collect()
}
