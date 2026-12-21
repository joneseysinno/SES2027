//! Expressions typed into a sheet's number inputs (EngineerInput plan,
//! 2026-12-21).
//!
//! The expression is the truth and the number is worked from it. A run
//! keeps its expressions beside its input, by input path
//! (`{"/opening_ft": "L/2 + 3\""}`); [`apply`] works each one out and
//! writes the number into the input, so the method reads plain numbers as
//! it always has. An expression may name another number input on the same
//! sheet (by its symbol, or the last part of its path), and then follows
//! that value.
//!
//! **Invalid stops the sheet** (aj, 2026-12-21): an expression that cannot
//! be worked (an unknown name, the wrong units, a loop) is reported, and
//! the sheet is not run on an old value in its place.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use ses_formula::units::{self, Qty};

use crate::schema::{Kind, Schema};

/// Expressions by input path.
pub type Exprs = BTreeMap<String, String>;

/// A number input that an expression may name.
#[derive(Debug, Clone, PartialEq)]
pub struct Name {
    /// What an expression writes: the input's symbol, or the last part of
    /// its path (`opening_ft`).
    pub name: String,
    pub path: String,
    pub label: String,
    /// The unit the value is stored in.
    pub unit: String,
    pub value: Option<f64>,
}

/// One expression that could not be worked.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub path: String,
    pub label: String,
    pub why: String,
}

impl Problem {
    /// "Opening: no value for `Lspan`".
    pub fn line(&self) -> String {
        format!("{}: {}", self.label, self.why)
    }
}

/// Every problem as one message: "1 invalid input: Opening (…)".
pub fn summary(problems: &[Problem]) -> String {
    let n = problems.len();
    let list: Vec<String> = problems.iter().map(|p| format!("{} ({})", p.label, p.why)).collect();
    format!(
        "{n} invalid input{}: {}. Fix {} to run the sheet.",
        if n == 1 { "" } else { "s" },
        list.join("; "),
        if n == 1 { "it" } else { "them" }
    )
}

/// The name an input goes by in expressions.
fn name_of(path: &str, symbol: Option<&str>) -> Option<String> {
    if let Some(s) = symbol
        && ses_formula::is_name(s)
    {
        return Some(s.to_string());
    }
    let last = path.rsplit('/').next()?;
    ses_formula::is_name(last).then(|| last.to_string())
}

/// The number inputs of `schema` that expressions may name, with their
/// values in `input`. Table cells are not named.
pub fn names(schema: &Schema, input: &Value) -> Vec<Name> {
    schema
        .inputs
        .iter()
        .filter_map(|s| {
            let Kind::Number { unit, .. } = &s.kind else { return None };
            Some(Name {
                name: name_of(&s.path, s.symbol.as_deref())?,
                path: s.path.clone(),
                label: s.label.clone(),
                unit: unit.clone(),
                value: input.pointer(&s.path).and_then(Value::as_f64),
            })
        })
        .collect()
}

fn qty(value: f64, unit: &str) -> Qty {
    match units::unit(unit) {
        Some(u) => Qty::of(value, u),
        // A unit the formula language does not know (kN, mph, in²): the
        // number as it is stored.
        None => Qty::plain(value),
    }
}

/// Read `src` in the field `unit`, with `vars` for names. A field unit the
/// formula language does not know takes a plain number.
pub fn read<V: units::QtyValues + ?Sized>(src: &str, unit: &str, vars: &V) -> Result<f64, String> {
    match units::read(src, unit, vars) {
        Err(e) if e.starts_with("Unknown field unit") => units::read(src, "", vars),
        other => other,
    }
}

/// Work out every expression in `exprs` and write the numbers into
/// `input`. Answers the paths whose number changed, or every problem.
/// Expressions are worked in the order their names need, so `b = L/2`
/// follows `L = 2*a`.
pub fn apply(schema: &Schema, input: &mut Value, exprs: &Exprs) -> Result<Vec<String>, Vec<Problem>> {
    let all = names(schema, input);
    let by_name: BTreeMap<&str, &Name> = all.iter().map(|n| (n.name.as_str(), n)).collect();
    let label = |path: &str| {
        schema.input(path).map(|s| s.label.clone()).unwrap_or_else(|| path.to_string())
    };
    let mut problems = Vec::new();
    // What each expression names, as input paths.
    let mut needs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (path, src) in exprs {
        if schema.input(path).is_none_or(|s| !matches!(s.kind, Kind::Number { .. })) {
            continue;
        }
        match units::parse_qty(src) {
            Ok(e) => {
                let paths = e
                    .names()
                    .into_iter()
                    .filter_map(|n| by_name.get(n.as_str()).map(|x| x.path.clone()))
                    .collect();
                needs.insert(path.as_str(), paths);
            }
            Err(why) => problems.push(Problem { path: path.clone(), label: label(path), why: tidy(&why, src) }),
        }
    }
    // Order: an expression after the expressions it names.
    let mut order: Vec<&str> = Vec::new();
    let mut done: BTreeSet<&str> = BTreeSet::new();
    let mut looped: BTreeSet<&str> = BTreeSet::new();
    fn visit<'a>(
        p: &'a str,
        needs: &'a BTreeMap<&'a str, Vec<String>>,
        stack: &mut Vec<&'a str>,
        done: &mut BTreeSet<&'a str>,
        looped: &mut BTreeSet<&'a str>,
        order: &mut Vec<&'a str>,
    ) {
        if done.contains(p) {
            return;
        }
        if let Some(i) = stack.iter().position(|s| *s == p) {
            looped.extend(stack[i..].iter().copied());
            return;
        }
        stack.push(p);
        for q in needs.get(p).into_iter().flatten() {
            if let Some((k, _)) = needs.get_key_value(q.as_str()) {
                visit(k, needs, stack, done, looped, order);
            }
        }
        stack.pop();
        done.insert(p);
        order.push(p);
    }
    for p in needs.keys() {
        visit(p, &needs, &mut Vec::new(), &mut done, &mut looped, &mut order);
    }
    for p in &looped {
        problems.push(Problem {
            path: p.to_string(),
            label: label(p),
            why: "its expression names itself, through another input".into(),
        });
    }
    let mut changed = Vec::new();
    for path in order {
        if looped.contains(path) {
            continue;
        }
        let Some(spec) = schema.input(path) else { continue };
        let Kind::Number { unit, .. } = &spec.kind else { continue };
        let src = &exprs[path];
        let current = input.clone();
        let vars = |n: &str| {
            let x = by_name.get(n)?;
            current.pointer(&x.path).and_then(Value::as_f64).map(|v| qty(v, &x.unit))
        };
        // A name that is not an input is still an error naming it.
        match read(src, unit, &vars) {
            Ok(v) => {
                let before = input.pointer(&path).and_then(Value::as_f64);
                if before != Some(v) {
                    crate::schema::set(input, path, Value::from(v));
                    changed.push(path.to_string());
                }
            }
            Err(why) => problems.push(Problem { path: path.to_string(), label: label(path), why: tidy(&why, src) }),
        }
    }
    if problems.is_empty() { Ok(changed) } else { Err(problems) }
}

/// Parser messages quote the whole text first (`` `L/2`: unexpected ``);
/// the box already shows it.
fn tidy(why: &str, src: &str) -> String {
    why.strip_prefix(&format!("`{src}`: ")).unwrap_or(why).to_string()
}

/// An expression, the same with each name's value, and the answer:
/// `L/2 + 3 in`, `8.5 ft/2 + 3 in`, `4.5 ft`. For the info part and the
/// printed input line.
#[derive(Debug, Clone, PartialEq)]
pub struct Worked {
    pub expression: String,
    pub numbers: String,
    pub answer: String,
    /// Each name used: name, label, value with unit.
    pub uses: Vec<(String, String, String)>,
}

/// [`Worked`] for one input, or `None` when it has no expression that can
/// be worked.
pub fn worked(schema: &Schema, input: &Value, path: &str, src: &str) -> Option<Worked> {
    let spec = schema.input(path)?;
    let Kind::Number { unit, .. } = &spec.kind else { return None };
    let e = units::parse_qty(src).ok()?;
    let all = names(schema, input);
    let fmt = |v: f64| {
        let s = format!("{v:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let mut uses = Vec::new();
    for n in e.names() {
        if let Some(x) = all.iter().find(|x| x.name == n) {
            let v = x.value?;
            uses.push((n.clone(), x.label.clone(), format!("{} {}", fmt(v), x.unit).trim().to_string()));
        }
    }
    let numbers = e.map_names(&|n: &str| {
        let x = all.iter().find(|x| x.name == n)?;
        let v = x.value?;
        Some(match units::unit(&x.unit) {
            Some(u) => ses_formula::Expr::Qty(v, u.name),
            None => ses_formula::Expr::Num(v),
        })
    });
    let vars = |n: &str| {
        let x = all.iter().find(|x| x.name == n)?;
        x.value.map(|v| qty(v, &x.unit))
    };
    let v = read(src, unit, &vars).ok()?;
    Some(Worked {
        expression: e.to_string(),
        numbers: numbers.to_string(),
        answer: format!("{} {unit}", fmt(v)).trim().to_string(),
        uses,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Group, InputSpec};
    use crate::units::Dim;

    fn schema() -> Schema {
        let n = |path: &str, label: &str, unit: &str, dim: Dim| InputSpec::new(path, label, "g", Kind::number(dim, unit));
        let mut l = n("/opening_ft", "Opening", "ft", Dim::Length);
        l.symbol = Some("L".into());
        Schema {
            groups: vec![Group::new("g", "Group")],
            inputs: vec![
                l,
                n("/bearing_in", "Bearing", "in", Dim::Length),
                n("/snow_psf", "Roof snow", "psf", Dim::Pressure),
                n("/pg", "Ground snow", "psf", Dim::Pressure),
            ],
            ..Schema::default()
        }
    }

    fn exprs(list: &[(&str, &str)]) -> Exprs {
        list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn expressions_follow_the_names_they_use() {
        let s = schema();
        let mut input = serde_json::json!({"opening_ft": 0, "bearing_in": 0, "snow_psf": 0, "pg": 30});
        let e = exprs(&[("/opening_ft", "8' 6\""), ("/bearing_in", "L/20"), ("/snow_psf", "0.7*pg")]);
        let changed = apply(&s, &mut input, &e).unwrap();
        assert_eq!(input["opening_ft"], 8.5);
        assert!((input["bearing_in"].as_f64().unwrap() - 5.1).abs() < 1e-9);
        assert!((input["snow_psf"].as_f64().unwrap() - 21.0).abs() < 1e-9);
        assert_eq!(changed.len(), 3);
        // The source moves: the expression follows.
        input["pg"] = 40.into();
        apply(&s, &mut input, &e).unwrap();
        assert!((input["snow_psf"].as_f64().unwrap() - 28.0).abs() < 1e-9);
    }

    #[test]
    fn invalid_names_units_and_loops_are_problems() {
        let s = schema();
        let mut input = serde_json::json!({"opening_ft": 8, "bearing_in": 3, "snow_psf": 20, "pg": 30});
        let e = exprs(&[("/opening_ft", "Lspan/2")]);
        let p = apply(&s, &mut input, &e).unwrap_err();
        assert_eq!(p[0].label, "Opening");
        assert!(p[0].why.contains("Lspan"), "{}", p[0].why);
        assert_eq!(input["opening_ft"], 8, "never written over");
        let p = apply(&s, &mut input, &exprs(&[("/snow_psf", "pg*L")])).unwrap_err();
        assert!(p[0].why.contains("pressure"), "{}", p[0].why);
        let p = apply(&s, &mut input, &exprs(&[("/opening_ft", "bearing_in*2"), ("/bearing_in", "L/2")])).unwrap_err();
        assert_eq!(p.len(), 2);
        assert!(summary(&p).starts_with("2 invalid inputs: "));
    }

    #[test]
    fn worked_shows_expression_numbers_and_answer() {
        let s = schema();
        let input = serde_json::json!({"opening_ft": 8.5, "bearing_in": 0, "snow_psf": 0, "pg": 30});
        let w = worked(&s, &input, "/bearing_in", "L/20").unwrap();
        assert_eq!(w.expression, "L/20");
        assert_eq!(w.numbers, "8.5 ft/20");
        assert_eq!(w.answer, "5.1 in");
        assert_eq!(w.uses, vec![("L".to_string(), "Opening".to_string(), "8.5 ft".to_string())]);
    }
}
