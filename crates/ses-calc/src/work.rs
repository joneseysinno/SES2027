//! Worked steps in one shape, and where an input is used.
//!
//! Each method keeps its own step type (the retaining wall groups its steps,
//! the wood beam cites NDS clauses). A screen, a report and the audit sheet
//! read them through [`WorkStep`], so "show your work" looks the same on
//! every sheet and the audit sheet is written once.
//!
//! [`usage`] answers "where does this input go?": the steps whose equations
//! name its symbol, the governing checks it drives, the clauses that govern
//! it and the pictures that draw it.

use serde::{Deserialize, Serialize};

use crate::Governing;
use crate::schema::{InputSpec, Schema};
use crate::sketch::View;

/// One worked step, as every sheet shows it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WorkStep {
    /// Step number as printed ("3", "B.2"). Empty: numbered by position.
    #[serde(default)]
    pub n: String,
    /// Heading the step sits under (a group of steps), if any.
    #[serde(default)]
    pub group: String,
    pub title: String,
    /// Symbolic equations, "a = b ;  c = d".
    #[serde(default)]
    pub formula: String,
    /// The same equations with numbers in.
    #[serde(default)]
    pub subst: String,
    #[serde(default)]
    pub result: String,
    /// Code or literature references, printed ("ACI 318-19 §22.5.5.1").
    #[serde(default)]
    pub refs: Vec<String>,
    #[serde(default)]
    pub check: Option<StepCheck>,
    #[serde(default)]
    pub note: String,
}

/// The pass/fail a step ends in, when it ends in one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepCheck {
    pub ok: bool,
    pub text: String,
    #[serde(default)]
    pub ratio: Option<f64>,
}

impl WorkStep {
    pub fn new(title: &str, formula: &str, subst: &str, result: &str) -> Self {
        WorkStep {
            title: title.into(),
            formula: formula.into(),
            subst: subst.into(),
            result: result.into(),
            ..Default::default()
        }
    }

    /// The number to print: its own, or its place in the list.
    pub fn number(&self, index: usize) -> String {
        if self.n.trim().is_empty() {
            (index + 1).to_string()
        } else {
            self.n.clone()
        }
    }
}

impl From<&ses_check::sheet::Step> for WorkStep {
    fn from(s: &ses_check::sheet::Step) -> Self {
        WorkStep {
            n: s.n.clone(),
            group: String::new(),
            title: s.title.clone(),
            formula: s.formula.clone(),
            subst: s.subst.clone(),
            result: s.result.clone(),
            refs: s
                .refs
                .iter()
                .map(|r| {
                    let q = if r.confirm { " (?)" } else { "" };
                    format!("{} {} — {}{q}", r.source.short(), r.loc, r.title)
                })
                .collect(),
            check: s.check.as_ref().map(|c| StepCheck {
                ok: c.ok,
                text: c.text.clone(),
                ratio: c.ratio,
            }),
            note: s.note.clone(),
        }
    }
}

/// Where one input goes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Usage {
    pub path: String,
    pub label: String,
    pub symbol: Option<String>,
    /// The form group (pod) it sits in.
    pub group: String,
    /// Steps whose equations name the symbol: (number, step).
    pub steps: Vec<(String, WorkStep)>,
    /// Governing checks it moves, worst ratio of each.
    pub checks: Vec<Governing>,
    /// Clauses that govern its value, printed.
    pub clauses: Vec<String>,
    /// Titles of the pictures that draw it.
    pub pictures: Vec<String>,
}

impl Usage {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
            && self.checks.is_empty()
            && self.clauses.is_empty()
            && self.pictures.is_empty()
    }
}

/// Where the input at `path` is used.
pub fn usage(
    schema: &Schema,
    path: &str,
    steps: &[WorkStep],
    governing: &[Governing],
    views: &[View],
) -> Option<Usage> {
    let spec = find_spec(schema, path)?;
    let group = schema
        .groups
        .iter()
        .find(|g| g.id == spec.group)
        .map(|g| g.label.clone())
        .unwrap_or_default();
    let mut out = Usage {
        path: path.into(),
        label: spec.label.clone(),
        symbol: spec.symbol.clone(),
        group,
        ..Default::default()
    };
    if let Some(sym) = &spec.symbol {
        for (k, s) in steps.iter().enumerate() {
            if names_symbol(&s.formula, sym) || names_symbol(&s.subst, sym) {
                out.steps.push((s.number(k), s.clone()));
            }
        }
    }
    for label in &spec.drives {
        if let Some(g) = governing
            .iter()
            .filter(|g| &g.label == label)
            .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
        {
            out.checks.push(g.clone());
        } else {
            out.checks.push(Governing::new(label.clone(), f64::NAN, true));
        }
    }
    out.clauses = spec.code.iter().map(|c| format!("{} — {}", c.short(), c.title)).collect();
    for v in views {
        let shows = spec
            .sketch
            .as_deref()
            .is_some_and(|id| v.sketch.items.iter().any(|i| i.id() == Some(id)))
            || v.sketch.item_for_input(path).is_some()
            || v.sketch.item_for_input(&spec.path).is_some();
        if shows {
            out.pictures.push(v.title.clone());
        }
    }
    Some(out)
}

/// The spec for `path`; a table cell (`/loads/2/kips`) finds its column.
fn find_spec<'a>(schema: &'a Schema, path: &str) -> Option<&'a InputSpec> {
    if let Some(s) = schema.input(path) {
        return Some(s);
    }
    for spec in &schema.inputs {
        if let crate::schema::Kind::Table { columns, .. } = &spec.kind
            && let Some(rest) = path.strip_prefix(&spec.path)
        {
            let mut parts = rest.splitn(3, '/').skip(1);
            let _row = parts.next()?;
            let col = format!("/{}", parts.next().unwrap_or_default());
            return columns.iter().find(|c| c.path == col);
        }
    }
    None
}

/// Normal form of a symbol for matching: primes and subscripts written one
/// way ("f'c", "f′c", "f_c'" all match "f′c"), spaces and braces dropped.
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '_' | ' ' | '{' | '}'))
        .map(|c| match c {
            '\'' | '’' => '′',
            'ₐ' => 'a',
            'ₑ' => 'e',
            'ₕ' => 'h',
            'ᵢ' => 'i',
            'ₖ' => 'k',
            'ₗ' => 'l',
            'ₘ' => 'm',
            'ₙ' => 'n',
            'ₒ' => 'o',
            'ₚ' => 'p',
            'ᵣ' => 'r',
            'ₛ' => 's',
            'ₜ' => 't',
            'ᵤ' => 'u',
            'ᵥ' => 'v',
            'ₓ' => 'x',
            '₀' => '0',
            '₁' => '1',
            '₂' => '2',
            c => c,
        })
        .collect()
}

/// Whether `text` names `symbol` as a whole token (so "d" does not match
/// "dₚ" or "load").
pub fn names_symbol(text: &str, symbol: &str) -> bool {
    let sym = norm(symbol);
    if sym.is_empty() {
        return false;
    }
    // Tokens: runs of letters, digits, primes and subscripts.
    let is_tok = |c: char| {
        (c.is_alphanumeric() && !matches!(c, '²' | '³' | '⁴' | '½' | '⅓' | '⅔' | '¼' | '¾'))
            || matches!(c, '′' | '\'' | '’' | '_')
    };
    let mut tok = String::new();
    let check = |t: &mut String| {
        let hit = !t.is_empty() && norm(t) == sym;
        t.clear();
        hit
    };
    for c in text.chars() {
        if is_tok(c) {
            tok.push(c);
        } else if check(&mut tok) {
            return true;
        }
    }
    check(&mut tok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_match_whole_tokens_in_any_spelling() {
        assert!(names_symbol("φV_c = 0.75 × 2λ√f'c b_w d", "f′c"));
        assert!(names_symbol("Acv λ√f′c", "f'c"));
        assert!(names_symbol("A = b·d", "d"));
        assert!(!names_symbol("Dₚ = soil", "d"));
        assert!(!names_symbol("load at the base", "d"));
        assert!(names_symbol("Pₛ = ½ K γ Hₛ²", "Hs"));
        assert!(names_symbol("hw/ℓw = 0.83", "ℓw"));
    }
}

/// A picture that belongs to worked steps: the free body a step sums, the
/// strain diagram its strength comes from, the strut-and-tie model it
/// checks. The detailed results print it beside each step it names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepFigure {
    /// Step numbers as printed ("7.1", "8.3").
    pub steps: Vec<String>,
    pub view: View,
    /// The free body the view was drawn from, when it is one: kept as data
    /// so a test can prove it closes and a screen can redraw it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<crate::fbd::FreeBody>,
}

impl StepFigure {
    pub fn new(steps: &[&str], view: View) -> Self {
        Self {
            steps: steps.iter().map(|s| s.to_string()).collect(),
            view,
            body: None,
        }
    }

    /// A free body drawn for `steps`.
    pub fn body(steps: &[&str], body: crate::fbd::FreeBody) -> Self {
        Self {
            steps: steps.iter().map(|s| s.to_string()).collect(),
            view: body.view(),
            body: Some(body),
        }
    }
}

/// A table that is part of a step's working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepTable {
    pub steps: Vec<String>,
    pub title: String,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// A figure of the code drawn for this sheet, with the table that goes with
/// it. They follow the summary on pages of their own, and stand with their
/// pod on the screen.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WorkSection {
    /// The sheet pod it belongs to.
    pub pod: String,
    pub title: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub views: Vec<crate::sketch::View>,
    #[serde(default)]
    pub tables: Vec<StepTable>,
}

/// One check as the calc package prints it: what is there, what is allowed,
/// the combination that governs and the clause it comes from (ADR 0148).
/// Numbers, not text, so the electronic audit can divide them again.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CheckRow {
    pub label: String,
    /// Symbols, printed with the numbers: "fb" against "Fb′".
    pub demand_sym: String,
    pub demand: f64,
    pub capacity_sym: String,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    /// The load combination or place that governs.
    pub at: String,
    /// Where the check comes from ("NDS 2024 3.3").
    pub code: String,
}

/// One number of the sheet worked out a second time by another method.
/// The electronic audit compares the two (ADR 0148).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SecondLook {
    pub what: String,
    /// How the second number was found, in a few words.
    pub by: String,
    pub sheet: f64,
    pub again: f64,
    pub unit: String,
    /// The difference allowed, as a part of the larger of the two.
    pub within: f64,
}

impl SecondLook {
    pub fn agrees(&self) -> bool {
        let size = self.sheet.abs().max(self.again.abs());
        self.sheet.is_finite() && self.again.is_finite() && (self.sheet - self.again).abs() <= self.within * size + 1e-9
    }
}

/// What the three result levels print beyond the outcome itself
/// (aj, 2026-12-15; ADR 0078, AGENTS.md rule 18):
///
/// 1. **Summary**, one page: verdict, governing ratios, `key` results and
///    the first figure.
/// 2. **Intermediate**: the sheet's own report (result tables, steps).
/// 3. **Detailed**: every step in `steps`, each with its figures, so no
///    result needs asking how it was reached.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Work {
    pub steps: Vec<WorkStep>,
    #[serde(default)]
    pub figures: Vec<StepFigure>,
    /// Numbers a step works out many at a time (each bar's strain, stress
    /// and force), printed with the step's equations. Never a second copy of
    /// what a picture shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<StepTable>,
    /// The few numbers an engineer copies onto the drawings (bar callouts,
    /// the governing force), for the one-page summary.
    #[serde(default)]
    pub key: Vec<(String, String)>,
    /// The codes the sheet is worked to ("IBC 2024", "ASCE 7-22 2.4.1, ASD").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub basis: Vec<String>,
    /// Each check with its demand and capacity. Empty: the views print the
    /// outcome's ratios alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckRow>,
    /// What this member hands to the one below, unfactored and by case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passes_on: Option<StepTable>,
    /// The result picture that goes beside the sheet's own on the one page
    /// (shear, moment and deflection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<View>,
    /// The code's figures and tables for this sheet. The summary is one page
    /// and these follow it: only a criteria sheet has them (aj, 2026-12-25).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<WorkSection>,
    /// Numbers worked out again another way, for the electronic audit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub second: Vec<SecondLook>,
}

/// A one-page summary keeps at most this many key results.
pub const SUMMARY_KEY_ROWS: usize = 14;

impl Work {
    /// Steps read from a result that stores them under `steps`, in either
    /// the `ses_check::Step` or the [`WorkStep`] shape. No figures.
    pub fn from_result(result: &serde_json::Value) -> Work {
        let steps = match result.get("steps") {
            Some(v) => serde_json::from_value::<Vec<ses_check::sheet::Step>>(v.clone())
                .map(|s| s.iter().map(WorkStep::from).collect())
                .or_else(|_| serde_json::from_value::<Vec<WorkStep>>(v.clone()))
                .unwrap_or_default(),
            None => Vec::new(),
        };
        Work {
            steps,
            ..Default::default()
        }
    }

    /// Steps in the `ses_check` shape, no figures yet.
    pub fn of_steps(steps: &[ses_check::sheet::Step]) -> Work {
        Work { steps: steps.iter().map(WorkStep::from).collect(), ..Default::default() }
    }

    /// Puts `view` beside step `n`; a view already there (same id and
    /// title) is shared, not repeated.
    pub fn add_view(&mut self, n: &str, view: View) {
        if let Some(f) = self.figures.iter_mut().find(|f| f.view.id == view.id && f.view.title == view.title) {
            if !f.steps.iter().any(|s| s == n) {
                f.steps.push(n.to_string());
            }
        } else {
            self.figures.push(StepFigure { steps: vec![n.to_string()], view, body: None });
        }
    }

    /// Puts a free body beside step `n` (shared like [`Work::add_view`]).
    pub fn add_body(&mut self, n: &str, body: crate::fbd::FreeBody) {
        if let Some(f) = self.figures.iter_mut().find(|f| f.view.id == body.id && f.view.title == body.title) {
            if !f.steps.iter().any(|s| s == n) {
                f.steps.push(n.to_string());
            }
        } else {
            self.figures.push(StepFigure::body(&[n], body));
        }
    }

    /// (number, title) of each step, for matching figures to steps.
    pub fn titles(&self) -> Vec<(String, String)> {
        self.steps.iter().enumerate().map(|(k, s)| (s.number(k), s.title.clone())).collect()
    }

    /// The step number of each step, as printed.
    pub fn numbers(&self) -> Vec<String> {
        self.steps.iter().enumerate().map(|(k, s)| s.number(k)).collect()
    }

    /// The figures that belong to step `n`.
    pub fn figures_for<'a>(&'a self, n: &'a str) -> impl Iterator<Item = &'a View> + 'a {
        self.figures
            .iter()
            .filter(move |f| f.steps.iter().any(|s| s == n))
            .map(|f| &f.view)
    }

    /// Steps no figure belongs to.
    pub fn bare_steps(&self) -> Vec<String> {
        self.numbers()
            .into_iter()
            .filter(|n| self.figures_for(n).next().is_none())
            .collect()
    }

    /// Steps that do not show the equation, the numbers in it, and the
    /// answer.
    pub fn incomplete_steps(&self) -> Vec<String> {
        self.steps
            .iter()
            .enumerate()
            .filter(|(_, s)| s.formula.trim().is_empty() || s.subst.trim().is_empty() || s.result.trim().is_empty())
            .map(|(k, s)| s.number(k))
            .collect()
    }

    /// Free bodies marked balanced whose forces or moments do not close.
    pub fn open_bodies(&self) -> Vec<String> {
        self.figures
            .iter()
            .filter_map(|f| f.body.as_ref())
            .filter(|b| b.balanced && !b.closes(1e-6))
            .map(|b| format!("{} (ΣFx, ΣFy, ΣM = {:?})", b.title, b.residual().0))
            .collect()
    }

    /// Steps with no free body among their figures.
    pub fn steps_without_body(&self) -> Vec<String> {
        self.numbers()
            .into_iter()
            .filter(|n| !self.figures.iter().any(|f| f.body.is_some() && f.steps.iter().any(|s| s == n)))
            .collect()
    }

    /// Figures that name a step that is not there.
    pub fn orphan_figures(&self) -> Vec<String> {
        let ns = self.numbers();
        self.figures
            .iter()
            .filter(|f| f.steps.is_empty() || f.steps.iter().any(|s| !ns.contains(s)))
            .map(|f| f.view.title.clone())
            .collect()
    }
}
