//! What a program is.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_calc::evaluate::Kernels;
use ses_calc::page::{CodeRef, Compute, FormulaUnits, Page, ValueRole};
use ses_formula::Expr;

/// Inputs and steps together, at most.
pub const MAX_THINGS: usize = 500;

/// A sheet someone built. Field numbers are forever.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Program {
    #[n(0)]
    pub name: String,
    /// What it is for, in a sentence or two.
    #[n(1)]
    #[serde(default)]
    pub about: String,
    /// The parts of the sheet, in the order it prints.
    #[n(2)]
    pub groups: Vec<Group>,
    #[n(3)]
    pub inputs: Vec<InputDef>,
    /// In any order: a step runs once what it reads is known.
    #[n(4)]
    pub steps: Vec<Step>,
}

/// A part of the sheet the engineer reads together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Group {
    #[n(0)]
    pub id: String,
    #[n(1)]
    pub title: String,
}

/// A number the engineer types.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct InputDef {
    /// Its name in formulas. Inputs and steps share one set of names.
    #[n(0)]
    pub id: String,
    /// How the sheet prints it (`f'c`). Blank prints the name.
    #[n(1)]
    #[serde(default)]
    pub symbol: String,
    #[n(2)]
    pub label: String,
    /// The unit it is typed and kept in. Blank: a plain number.
    #[n(3)]
    #[serde(default)]
    pub unit: String,
    #[n(4)]
    pub group: String,
    /// What a new sheet starts with.
    #[n(5)]
    pub start: f64,
    #[n(6)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[n(7)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[n(8)]
    #[serde(default)]
    pub help: String,
}

/// One formula, making one value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Step {
    /// The name of the value it makes.
    #[n(0)]
    pub id: String,
    #[n(1)]
    #[serde(default)]
    pub symbol: String,
    #[n(2)]
    pub label: String,
    /// The unit the value is shown in.
    #[n(3)]
    #[serde(default)]
    pub unit: String,
    #[n(4)]
    pub group: String,
    #[n(5)]
    pub formula: Formula,
    #[n(6)]
    #[serde(default)]
    pub role: Role,
    #[n(7)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cites: Vec<Cited>,
}

/// What a step's value is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum Role {
    /// On the way to something else.
    #[default]
    #[n(0)]
    Worked,
    /// Demand over capacity: the sheet passes when it is at most 1.
    #[n(1)]
    Check,
}

/// A formula, and how it treats units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Formula {
    /// Units go through it, and its result must measure what the step does.
    #[n(0)]
    Units {
        #[n(0)]
        text: String,
    },
    /// An equation that is only right in certain units, as codes print them
    /// (`7.5*sqrt(fc)` in psi). Each value it reads that has a unit is
    /// converted to the one in `reads`, and its result is in `makes`.
    #[n(1)]
    Stated {
        #[n(0)]
        text: String,
        #[n(1)]
        reads: BTreeMap<String, String>,
        #[n(2)]
        makes: String,
    },
}

impl Formula {
    pub fn units(text: &str) -> Formula {
        Formula::Units { text: text.into() }
    }

    pub fn stated(text: &str, reads: &[(&str, &str)], makes: &str) -> Formula {
        Formula::Stated {
            text: text.into(),
            reads: reads.iter().map(|(n, u)| (n.to_string(), u.to_string())).collect(),
            makes: makes.into(),
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Formula::Units { text } | Formula::Stated { text, .. } => text,
        }
    }

    /// The formula, read the way it treats units.
    pub fn parse(&self) -> Result<Expr, String> {
        match self {
            Formula::Units { text } => ses_formula::units::parse_qty(text),
            Formula::Stated { text, .. } => ses_formula::parse(text),
        }
    }

    fn page_units(&self) -> FormulaUnits {
        match self {
            Formula::Units { .. } => FormulaUnits::Carried,
            Formula::Stated { reads, makes, .. } => FormulaUnits::Stated { reads: reads.clone(), makes: makes.clone() },
        }
    }
}

/// A code provision, as the library names it (`NDS 2024`, `Eq. 3.3-6`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Cited {
    #[n(0)]
    pub edition: String,
    #[n(1)]
    pub loc: String,
}

/// `symbol`, or the name when it is blank.
fn shown<'a>(symbol: &'a str, id: &'a str) -> &'a str {
    if symbol.trim().is_empty() { id } else { symbol }
}

impl Program {
    /// The unit of the value called `id`; `None` when there is none.
    pub fn unit_of(&self, id: &str) -> Option<&str> {
        let input = self.inputs.iter().find(|i| i.id == id).map(|i| i.unit.as_str());
        input.or_else(|| self.steps.iter().find(|s| s.id == id).map(|s| s.unit.as_str()))
    }

    /// The sheet as a page: its values, and a compute node for each step.
    /// `numbers` are the values by name; one that is not there is not a
    /// number yet.
    pub fn page(&self, method: &str, numbers: &BTreeMap<String, f64>) -> Page {
        let mut page = Page::new(method);
        for g in &self.groups {
            page.pod(&g.id, &g.title);
        }
        let number = |id: &str| numbers.get(id).copied().unwrap_or(f64::NAN);
        for i in &self.inputs {
            page.input(&i.group, &i.id, shown(&i.symbol, &i.id), &i.label, number(&i.id), &i.unit);
        }
        for s in &self.steps {
            let role = match s.role {
                Role::Worked => ValueRole::Worked,
                Role::Check => ValueRole::Result,
            };
            page.value(&s.group, &s.id, shown(&s.symbol, &s.id), &s.label, number(&s.id), &s.unit, role);
            let names = s.formula.parse().map(|e| e.names()).unwrap_or_default();
            let reads: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut c = Compute::formula(&s.id, &s.label, &s.group, &s.id, &reads, s.formula.text());
            for cited in &s.cites {
                c = c.cite(CodeRef::new(&cited.edition, &cited.loc));
            }
            page.compute(c.in_units(s.formula.page_units()));
        }
        page
    }

    /// Work every step out from `inputs`. The error says which steps could
    /// not be worked out and why.
    pub fn run(&self, method: &str, inputs: &BTreeMap<String, f64>) -> Result<Page, String> {
        let mut page = self.page(method, inputs);
        let run = page.run(&Kernels::new(), &BTreeMap::new());
        let label = |id: &str| self.steps.iter().find(|s| s.id == id).map(|s| s.label.clone()).unwrap_or_else(|| id.into());
        // A step that only waits on a failed one says nothing new.
        let of_its_own = |id: &str| {
            page.computes.iter().find(|c| c.id == id).is_none_or(|c| !c.reads.iter().any(|r| run.failed.contains_key(r)))
        };
        let mut why: Vec<String> =
            run.failed.iter().filter(|(id, _)| of_its_own(id)).map(|(id, e)| format!("{}: {e}", label(id))).collect();
        if why.is_empty() {
            // The first number that is not one, not everything after it.
            let depth = page.depths();
            let first = self
                .steps
                .iter()
                .filter(|s| run.get(&s.id).is_some_and(|x| !x.is_finite()))
                .min_by_key(|s| depth.get(&s.id).copied().unwrap_or(0));
            why.extend(first.map(|s| format!("{}: the result is not a finite number (a division by zero?)", s.label)));
        }
        if !why.is_empty() || !run.failed.is_empty() {
            return Err(if why.is_empty() { "the steps go round in a circle".into() } else { why.join("; ") });
        }
        for v in &mut page.values {
            v.value = run.get(&v.id).unwrap_or(v.value);
        }
        Ok(page)
    }
}
