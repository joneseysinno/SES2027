//! A calculation page as a bigraph (ADR 0100, plan "Analysis pages as
//! bigraphs", stage A).
//!
//! Two structures over one set of items:
//!
//! * **Place:** page ⊃ pods ⊃ (values, compute nodes). A pod is what the
//!   engineer reads together (Span and bearing, Bending, Shear).
//! * **Link:** a compute node is a *functional hyperedge*: it reads values
//!   and makes values. It is also a node (edges are nodes), so it carries
//!   its plain name, its formula, the provisions it cites and the library
//!   equation it implements.
//!
//! Rust lives only inside compute nodes. A node whose inside is a single
//! formula carries it as `expr` in the code library's grammar
//! (`ses_codes::expr`): then the formula printed on the page is the one
//! that is checked, and a test recomputes the node from its reads. A node
//! whose inside is more than a formula (a table lookup, the beam stations
//! over every load combination) is `sealed`, with a sentence saying what
//! it does; it is checked through its goldens and textbook topic.
//!
//! Stage A builds the page from a method's stored result, so no number
//! changes. Later stages define the page in the graph and evaluate it.
//!
//! Nothing here is stored: a page is derived from the calc's input and
//! result whenever it is asked for, like levels read off the drawing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_formula::units::{Qty, measure};

/// A citation of a code provision: edition id and canonical locator, the
/// same pair the code library keys provisions by (`NDS 2024`, `Eq. 3.3-6`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CodeRef {
    pub edition: String,
    pub loc: String,
}

impl CodeRef {
    pub fn new(edition: impl Into<String>, loc: impl Into<String>) -> Self {
        Self {
            edition: edition.into(),
            loc: loc.into(),
        }
    }

    /// `NDS 2024 Eq. 3.3-6`.
    pub fn label(&self) -> String {
        format!("{} {}", self.edition, self.loc)
    }
}

/// What a value is on its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueRole {
    /// Typed by the engineer, read from the model, or picked.
    Input,
    /// Made by a compute node on the way to a result.
    #[default]
    Worked,
    /// A ratio or answer the summary level shows.
    Result,
}

/// A group the engineer reads together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pod {
    pub id: String,
    pub title: String,
}

/// One named quantity on the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageValue {
    /// Unique on the page. Where the code library has a symbol for it, the
    /// id is that symbol's variable name (`FbE`, `Fbs`, `RB`), so library
    /// formulas read page values by name.
    pub id: String,
    /// As printed (`Fb*`, `ℓe`).
    pub symbol: String,
    /// In words (`Beam stability factor`).
    pub label: String,
    pub value: f64,
    pub unit: String,
    pub pod: String,
    #[serde(default)]
    pub role: ValueRole,
    /// Extra words (which combination, which end).
    #[serde(default)]
    pub note: String,
}

/// How a formula treats the units of what it reads.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum FormulaUnits {
    /// It reads each value as the number the page shows, and any conversion
    /// is written in it (`M*12/S`). The shipped calculators' formulas.
    #[default]
    Plain,
    /// Units go through it: `M/S` with M in lb-ft and S in in³ is a
    /// pressure, whatever unit the page shows it in. A result that is not
    /// what the made value measures is refused, a bare number included.
    Carried,
    /// An equation that is only right in certain units (`7.5*sqrt(fc)` in
    /// psi). Each value is converted to the unit named here, the equation
    /// runs on plain numbers, and its result is in `makes`.
    Stated { reads: BTreeMap<String, String>, makes: String },
}

impl FormulaUnits {
    fn is_plain(&self) -> bool {
        *self == FormulaUnits::Plain
    }
}

/// `x` of a value shown in `unit`, as a quantity. SES keeps seismic
/// accelerations as a fraction of gravity and uses them as plain numbers.
pub(crate) fn quantity(x: f64, unit: &str) -> Result<Qty, String> {
    match unit.trim() {
        "" | "g" => Ok(Qty::plain(x)),
        u => measure(u).map(|u| Qty::of(x, u)).ok_or_else(|| format!("SES does not know the unit {u}")),
    }
}

/// The number `q` is in `unit`; unlike a number box, a plain number is not
/// taken to be in it already.
pub(crate) fn shown_in(q: Qty, unit: &str) -> Result<f64, String> {
    let one = quantity(1.0, unit)?;
    if q.dims != one.dims {
        return Err(format!("needs {}, got {}", one.dims.label(), q.dims.label()));
    }
    Ok(q.si / one.si)
}

/// A functional hyperedge: reads values, makes values, holds the Rust.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compute {
    pub id: String,
    /// What it does, in plain words (`Beam stability factor CL`).
    pub name: String,
    pub pod: String,
    pub reads: Vec<String>,
    pub makes: Vec<String>,
    /// The right-hand side in the code library's grammar, over `reads`,
    /// when the node is one formula making one value.
    #[serde(default)]
    pub expr: Option<String>,
    /// The library equation this node is (its formula is then checked
    /// against the library's, not only its own).
    #[serde(default)]
    pub implements: Option<CodeRef>,
    #[serde(default)]
    pub cites: Vec<CodeRef>,
    /// Why this node is more than a formula, when it is.
    #[serde(default)]
    pub sealed: Option<String>,
    /// What a sealed node uses that is not a number on the page, in plain
    /// words (`the entered loads`, `species and grade`). Numbers it uses
    /// must be `reads`: the evaluator shows it nothing else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<String>,
    /// Code table keys it looks up by (`species` `DFL`, ADR 0106): links
    /// to the key nodes, so the node editor can open the material.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<(String, String)>,
    /// How its formula treats units.
    #[serde(default, skip_serializing_if = "FormulaUnits::is_plain")]
    pub units: FormulaUnits,
}

impl Compute {
    /// A one-formula node: `makes = expr`.
    pub fn formula(
        id: &str,
        name: &str,
        pod: &str,
        makes: &str,
        reads: &[&str],
        expr: &str,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            pod: pod.into(),
            reads: reads.iter().map(|s| s.to_string()).collect(),
            makes: vec![makes.into()],
            expr: Some(expr.into()),
            implements: None,
            cites: Vec::new(),
            sealed: None,
            uses: Vec::new(),
            keys: Vec::new(),
            units: FormulaUnits::Plain,
        }
    }

    /// A node that is more than a formula; `why` says what it does.
    pub fn sealed(
        id: &str,
        name: &str,
        pod: &str,
        makes: &[&str],
        reads: &[&str],
        why: &str,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            pod: pod.into(),
            reads: reads.iter().map(|s| s.to_string()).collect(),
            makes: makes.iter().map(|s| s.to_string()).collect(),
            expr: None,
            implements: None,
            cites: Vec::new(),
            sealed: Some(why.into()),
            uses: Vec::new(),
            keys: Vec::new(),
            units: FormulaUnits::Plain,
        }
    }

    pub fn implements(mut self, code: CodeRef) -> Self {
        self.cites.push(code.clone());
        self.implements = Some(code);
        self
    }

    /// A table key it looks up by (`species`, `DFL`).
    pub fn key(mut self, axis: &str, text: &str) -> Self {
        self.keys.push((axis.into(), text.into()));
        self
    }

    /// Something not on the page that a sealed node uses.
    pub fn uses(mut self, what: &str) -> Self {
        self.uses.push(what.into());
        self
    }

    pub fn cite(mut self, code: CodeRef) -> Self {
        if !self.cites.contains(&code) {
            self.cites.push(code);
        }
        self
    }

    /// Its formula treats units this way.
    pub fn in_units(mut self, units: FormulaUnits) -> Self {
        self.units = units;
        self
    }

    /// Its formula, read the way it treats units. `None`: it is sealed.
    pub fn parsed(&self) -> Option<Result<ses_formula::Expr, String>> {
        self.expr.as_deref().map(|src| match self.units {
            FormulaUnits::Carried => ses_formula::units::parse_qty(src),
            _ => ses_formula::parse(src),
        })
    }

    /// `CL = (1 + FbE/Fbs)/1.9 - ...` when it is a formula.
    pub fn printed(&self) -> Option<String> {
        match (&self.expr, self.makes.as_slice()) {
            (Some(e), [one]) => Some(format!("{one} = {e}")),
            _ => None,
        }
    }
}

/// A calculation page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub method: String,
    pub pods: Vec<Pod>,
    pub values: Vec<PageValue>,
    pub computes: Vec<Compute>,
}

impl Page {
    pub fn new(method: &str) -> Self {
        Self {
            method: method.into(),
            ..Self::default()
        }
    }

    pub fn pod(&mut self, id: &str, title: &str) -> &mut Self {
        self.pods.push(Pod {
            id: id.into(),
            title: title.into(),
        });
        self
    }

    /// A value. Ids are unique; adding one twice keeps the first.
    pub fn value(
        &mut self,
        pod: &str,
        id: &str,
        symbol: &str,
        label: &str,
        value: f64,
        unit: &str,
        role: ValueRole,
    ) -> &mut Self {
        if !self.values.iter().any(|v| v.id == id) {
            self.values.push(PageValue {
                id: id.into(),
                symbol: symbol.into(),
                label: label.into(),
                value,
                unit: unit.into(),
                pod: pod.into(),
                role,
                note: String::new(),
            });
        }
        self
    }

    pub fn input(
        &mut self,
        pod: &str,
        id: &str,
        symbol: &str,
        label: &str,
        value: f64,
        unit: &str,
    ) -> &mut Self {
        self.value(pod, id, symbol, label, value, unit, ValueRole::Input)
    }

    pub fn worked(
        &mut self,
        pod: &str,
        id: &str,
        symbol: &str,
        label: &str,
        value: f64,
        unit: &str,
    ) -> &mut Self {
        self.value(pod, id, symbol, label, value, unit, ValueRole::Worked)
    }

    pub fn result(
        &mut self,
        pod: &str,
        id: &str,
        symbol: &str,
        label: &str,
        value: f64,
        unit: &str,
    ) -> &mut Self {
        self.value(pod, id, symbol, label, value, unit, ValueRole::Result)
    }

    /// Add words to the last value added.
    pub fn note(&mut self, note: impl Into<String>) -> &mut Self {
        if let Some(v) = self.values.last_mut() {
            v.note = note.into();
        }
        self
    }

    pub fn compute(&mut self, c: Compute) -> &mut Self {
        self.computes.push(c);
        self
    }

    pub fn get(&self, id: &str) -> Option<&PageValue> {
        self.values.iter().find(|v| v.id == id)
    }

    /// Value id -> number, what formulas read.
    pub fn numbers(&self) -> BTreeMap<String, f64> {
        self.values
            .iter()
            .map(|v| (v.id.clone(), v.value))
            .collect()
    }

    /// The compute node that makes `value`.
    pub fn maker(&self, value: &str) -> Option<&Compute> {
        self.computes
            .iter()
            .find(|c| c.makes.iter().any(|m| m == value))
    }

    /// Steps from the inputs: 0 for an input, then one more than the
    /// deepest value a node reads. Compute nodes sit at the depth of what
    /// they make. What the flow axis lays out.
    /// Compute node ids are keyed `@id` here so they never meet a value id.
    pub fn depths(&self) -> BTreeMap<String, i64> {
        fn depth(
            page: &Page,
            id: &str,
            memo: &mut BTreeMap<String, i64>,
            stack: &mut BTreeSet<String>,
        ) -> i64 {
            if let Some(d) = memo.get(id) {
                return *d;
            }
            if !stack.insert(id.to_string()) {
                return 0;
            }
            let d = match page.maker(id) {
                Some(c) => {
                    1 + c
                        .reads
                        .iter()
                        .map(|r| depth(page, r, memo, stack))
                        .max()
                        .unwrap_or(0)
                }
                None => 0,
            };
            stack.remove(id);
            memo.insert(id.to_string(), d);
            d
        }
        let mut memo = BTreeMap::new();
        for v in &self.values {
            depth(self, &v.id, &mut memo, &mut BTreeSet::new());
        }
        for c in &self.computes {
            let d = c
                .makes
                .iter()
                .filter_map(|m| memo.get(m))
                .copied()
                .max()
                .unwrap_or(1);
            memo.insert(format!("@{}", c.id), d);
        }
        memo
    }

    /// What is wrong with the page's shape, if anything: an unknown pod or
    /// value, a value made twice or never, an input that is made, a cycle.
    /// Empty means the bigraph is well formed.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let pods: BTreeSet<&str> = self.pods.iter().map(|p| p.id.as_str()).collect();
        let values: BTreeSet<&str> = self.values.iter().map(|v| v.id.as_str()).collect();
        let mut ids = BTreeSet::new();
        for v in &self.values {
            if !pods.contains(v.pod.as_str()) {
                out.push(format!("value {} is in unknown pod {}", v.id, v.pod));
            }
            if !ids.insert(v.id.as_str()) {
                out.push(format!("value {} appears twice", v.id));
            }
        }
        let mut made: BTreeMap<&str, &str> = BTreeMap::new();
        // Compute nodes have their own ids: `fb` may name both the bending
        // stress and the node that works it out.
        let mut nodes = BTreeSet::new();
        for c in &self.computes {
            if !nodes.insert(c.id.as_str()) {
                out.push(format!("id {} is used twice", c.id));
            }
            if !pods.contains(c.pod.as_str()) {
                out.push(format!("{} is in unknown pod {}", c.id, c.pod));
            }
            if c.makes.is_empty() {
                out.push(format!("{} makes nothing", c.id));
            }
            for r in &c.reads {
                if !values.contains(r.as_str()) {
                    out.push(format!("{} reads unknown value {r}", c.id));
                }
            }
            for m in &c.makes {
                if !values.contains(m.as_str()) {
                    out.push(format!("{} makes unknown value {m}", c.id));
                }
                if let Some(other) = made.insert(m.as_str(), c.id.as_str()) {
                    out.push(format!("{m} is made by both {other} and {}", c.id));
                }
            }
            if c.expr.is_some() && c.makes.len() != 1 {
                out.push(format!(
                    "{} has a formula but makes {} values",
                    c.id,
                    c.makes.len()
                ));
            }
            // A formula is the node's Rust: its feed edges are exactly the
            // names it reads, so the drawn graph cannot say one thing and
            // the formula do another.
            if let Some(parsed) = c.parsed() {
                match parsed {
                    Err(e) => out.push(format!("{}: {e}", c.id)),
                    Ok(e) => {
                        let names = e.names();
                        for n in &names {
                            if !c.reads.iter().any(|r| r == n) {
                                out.push(format!("{}'s formula reads {n} but no edge feeds it", c.id));
                            }
                        }
                        for r in &c.reads {
                            if !names.contains(r) {
                                out.push(format!("{} is fed {r} but its formula never reads it", c.id));
                            }
                        }
                    }
                }
            }
            if c.expr.is_none() && c.sealed.is_none() {
                out.push(format!(
                    "{} has neither a formula nor a sealed description",
                    c.id
                ));
            }
        }
        for v in &self.values {
            match (v.role, made.contains_key(v.id.as_str())) {
                (ValueRole::Input, true) => {
                    out.push(format!("input {} is made by {}", v.id, made[v.id.as_str()]))
                }
                (ValueRole::Worked | ValueRole::Result, false) => {
                    out.push(format!("{} is worked but nothing makes it", v.id))
                }
                _ => {}
            }
        }
        // A cycle: some value depends on itself.
        let reads_of = |id: &str| -> Vec<String> {
            self.maker(id).map(|c| c.reads.clone()).unwrap_or_default()
        };
        for v in &self.values {
            let mut stack = vec![v.id.clone()];
            let mut seen = BTreeSet::new();
            while let Some(at) = stack.pop() {
                for r in reads_of(&at) {
                    if r == v.id {
                        out.push(format!("{} depends on itself", v.id));
                        stack.clear();
                        break;
                    }
                    if seen.insert(r.clone()) {
                        stack.push(r);
                    }
                }
            }
        }
        out
    }

    /// What the formula of `c` gives in the made value's unit, from the
    /// numbers its reads show on the page. Reading anything else is an error.
    pub fn work_out(&self, c: &Compute, number: &dyn Fn(&str) -> Option<f64>) -> Result<f64, String> {
        let e = c.parsed().ok_or_else(|| format!("{} has no formula", c.id))??;
        let read = |n: &str| c.reads.iter().any(|r| r == n).then(|| number(n)).flatten();
        if c.units == FormulaUnits::Plain {
            return e.eval(&read);
        }
        let unit_of = |id: &str| self.get(id).map(|v| v.unit.as_str()).unwrap_or_default();
        let made = c.makes.first().map(|m| unit_of(m)).unwrap_or_default();
        // Units that do not convert are found here, before the formula asks.
        let mut read_as: BTreeMap<&str, Qty> = BTreeMap::new();
        for r in &c.reads {
            if let Some(x) = read(r) {
                let q = quantity(x, unit_of(r)).map_err(|e| format!("{r}: {e}"))?;
                read_as.insert(r, q);
            }
        }
        match &c.units {
            FormulaUnits::Stated { reads, makes } => {
                let mut plain: BTreeMap<&str, f64> = BTreeMap::new();
                for (r, q) in &read_as {
                    let unit = reads.get(*r).map(String::as_str).unwrap_or_else(|| unit_of(r));
                    plain.insert(r, shown_in(*q, unit).map_err(|e| format!("{r} {e}"))?);
                }
                let x = e.eval(&|n: &str| plain.get(n).copied())?;
                shown_in(quantity(x, makes)?, made)
            }
            _ => shown_in(e.eval_qty(&|n: &str| read_as.get(n).copied())?, made),
        }
    }

    /// Everything upstream of `value`: the values and compute nodes (as
    /// `@id`) a reviewer must check for that one number (the trace-back
    /// cone).
    pub fn upstream(&self, value: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut stack = vec![value.to_string()];
        while let Some(at) = stack.pop() {
            if !out.insert(at.clone()) {
                continue;
            }
            if let Some(c) = self.maker(&at) {
                out.insert(format!("@{}", c.id));
                stack.extend(c.reads.iter().cloned());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Page {
        let mut p = Page::new("test");
        p.pod("a", "A");
        p.input("a", "x", "x", "x", 2.0, "ft")
            .input("a", "y", "y", "y", 3.0, "ft");
        p.worked("a", "s", "s", "sum", 5.0, "ft");
        p.result("a", "r", "r", "ratio", 0.5, "");
        p.compute(Compute::formula(
            "add",
            "Add",
            "a",
            "s",
            &["x", "y"],
            "x + y",
        ));
        p.compute(Compute::formula(
            "ratio",
            "Ratio",
            "a",
            "r",
            &["s"],
            "s / 10",
        ));
        p
    }

    #[test]
    fn a_well_formed_page_has_no_problems() {
        let p = small();
        assert!(p.problems().is_empty(), "{:?}", p.problems());
        assert_eq!(p.depths()["r"], 2);
        assert_eq!(p.depths()["@add"], 1);
        assert_eq!(p.computes[0].printed().as_deref(), Some("s = x + y"));
    }

    #[test]
    fn the_cone_of_a_result_is_everything_it_came_from() {
        let p = small();
        let cone = p.upstream("r");
        for id in ["r", "@ratio", "s", "@add", "x", "y"] {
            assert!(cone.contains(id), "{id}");
        }
    }

    #[test]
    fn a_broken_page_says_what_is_wrong() {
        let mut p = small();
        p.compute(Compute::formula(
            "again",
            "Again",
            "a",
            "s",
            &["x", "nope"],
            "x",
        ));
        p.worked("a", "orphan", "o", "o", 1.0, "");
        p.compute(Compute::formula("loop", "Loop", "a", "x", &["s"], "s"));
        let probs = p.problems().join("\n");
        assert!(probs.contains("reads unknown value nope"), "{probs}");
        assert!(probs.contains("s is made by both add and again"), "{probs}");
        assert!(
            probs.contains("orphan is worked but nothing makes it"),
            "{probs}"
        );
        assert!(probs.contains("input x is made by loop"), "{probs}");
        assert!(probs.contains("depends on itself"), "{probs}");
    }
}
