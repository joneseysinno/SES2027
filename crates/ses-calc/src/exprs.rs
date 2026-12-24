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

use crate::loads::{LoadList, TypedLoad};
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
    stop_line(&problems.iter().map(|p| format!("{} ({})", p.label, p.why)).collect::<Vec<_>>())
}

/// The message of a sheet stopped by the inputs `list` names.
pub fn stop_line(list: &[String]) -> String {
    let n = list.len();
    format!(
        "{n} invalid input{}: {}. Fix {} to run the sheet.",
        if n == 1 { "" } else { "s" },
        list.join("; "),
        if n == 1 { "it" } else { "them" }
    )
}

/// Unit endings a stored path carries (`opening_ft`) that its name drops
/// (`opening`).
const UNIT_ENDINGS: &[&str] = &[
    "_ft", "_in", "_mm", "_m", "_psf", "_plf", "_klf", "_pcf", "_psi", "_ksi", "_ksf", "_lb", "_lbs", "_kip", "_kips",
    "_deg", "_pct", "_mph", "_g",
];

/// The name an input goes by in expressions (aj, 2026-12-22: every input
/// has one): its symbol, else the last part of its path without a unit
/// ending (`/opening_ft` is `opening`).
pub fn name_of(path: &str, symbol: Option<&str>) -> Option<String> {
    if let Some(s) = symbol
        && ses_formula::is_name(s)
    {
        return Some(s.to_string());
    }
    let last = path.rsplit('/').next()?;
    let short = UNIT_ENDINGS
        .iter()
        .find_map(|e| last.strip_suffix(e))
        .filter(|s| ses_formula::is_name(s))
        .unwrap_or(last);
    ses_formula::is_name(short).then(|| short.to_string())
}

/// The number inputs of `schema` that expressions may name, with their
/// values in `input`. Every number input has a name; when two would share
/// one, the later takes its full path (`roof_dead`). Of table cells, only
/// the schema's `named_cells` have names, when their rows are there.
pub fn names(schema: &Schema, input: &Value) -> Vec<Name> {
    let mut out: Vec<Name> = Vec::new();
    for s in &schema.inputs {
        let Kind::Number { unit, .. } = &s.kind else { continue };
        let Some(mut name) = name_of(&s.path, s.symbol.as_deref()) else { continue };
        if out.iter().any(|n| n.name == name) {
            let full = s.path.trim_start_matches('/').replace('/', "_");
            if !ses_formula::is_name(&full) || out.iter().any(|n| n.name == full) {
                continue;
            }
            name = full;
        }
        out.push(Name {
            name,
            path: s.path.clone(),
            label: s.label.clone(),
            unit: unit.clone(),
            value: input.pointer(&s.path).and_then(Value::as_f64),
        });
    }
    for c in &schema.named_cells {
        let Some(value) = input.pointer(&c.path).and_then(Value::as_f64) else { continue };
        if out.iter().any(|n| n.name == c.name) {
            continue;
        }
        out.push(Name { name: c.name.clone(), path: c.path.clone(), label: c.label.clone(), unit: c.unit.clone(), value: Some(value) });
    }
    out
}

/// Where a project value's name points: not an input path.
pub const CRITERIA: &str = "criteria:";

/// One value every sheet of the project may use: a design criteria value
/// (`seismic/sds`), or a result another sheet gives
/// (`roof_trusses/left/dead`).
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectValue {
    pub key: String,
    pub label: String,
    pub value: f64,
    pub unit: String,
    /// It denotes a quantity of the code library. Of two values that would
    /// share a short name, one that does wins over one that does not.
    pub typed: bool,
}

/// The name of a project value that never changes with what else the
/// project holds: its whole key (`seismic/sds` is `seismic_sds`).
pub fn full_name(key: &str) -> Option<String> {
    let full: String = key.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    ses_formula::is_name(&full).then_some(full)
}

/// The project's values as names every sheet may use (aj, 2026-12-22:
/// "global symbols for the design criteria values"). Each goes by its whole
/// key (`seismic_sds`), which is what a link writes, and by the last part of
/// it (`sds`) while that names one value only. The sheet's own names win.
pub fn project_names(values: &[ProjectValue], sheet: &[Name]) -> Vec<Name> {
    fn last(key: &str) -> &str {
        key.rsplit('/').next().unwrap_or(key)
    }
    let mut count: BTreeMap<(&str, bool), usize> = BTreeMap::new();
    for v in values {
        *count.entry((last(&v.key), v.typed)).or_default() += 1;
    }
    let alone = |v: &ProjectValue| {
        let of = |typed| count.get(&(last(&v.key), typed)).copied().unwrap_or(0);
        if v.typed { of(true) == 1 } else { of(true) == 0 && of(false) == 1 }
    };
    // Two values whose whole keys read the same name neither: an expression
    // using it stops and says so, instead of taking one of them.
    let mut fulls: BTreeMap<String, usize> = BTreeMap::new();
    for full in values.iter().filter_map(|v| full_name(&v.key)) {
        *fulls.entry(full).or_default() += 1;
    }
    let mut taken: BTreeSet<String> = sheet.iter().map(|n| n.name.clone()).collect();
    let mut out: Vec<Name> = Vec::new();
    let mut add = |name: String, v: &ProjectValue| {
        if taken.insert(name.clone()) {
            out.push(Name {
                name,
                path: format!("{CRITERIA}{}", v.key),
                label: v.label.clone(),
                unit: v.unit.clone(),
                value: Some(v.value),
            });
        }
    };
    for v in values {
        if let Some(full) = full_name(&v.key).filter(|f| fulls.get(f) == Some(&1)) {
            add(full, v);
        }
    }
    for v in values {
        if alone(v) && ses_formula::is_name(last(&v.key)) && !fulls.contains_key(last(&v.key)) {
            add(last(&v.key).to_string(), v);
        }
    }
    out
}

/// Every name the expressions in `exprs` use.
pub fn used_names(exprs: &Exprs) -> BTreeSet<String> {
    exprs.values().filter_map(|src| units::parse_qty(src).ok()).flat_map(|e| e.names()).collect()
}

/// The keys of the project values `exprs` name at places `input` has, by the
/// name each was written with. `globals` is [`project_names`].
pub fn project_values_used(schema: &Schema, input: &Value, exprs: &Exprs, sheet: &[Name], globals: &[Name]) -> BTreeMap<String, String> {
    let here: Exprs = exprs.iter().filter(|(p, _)| target(schema, input, p).is_some()).map(|(p, e)| (p.clone(), e.clone())).collect();
    used_names(&here)
        .into_iter()
        .filter(|n| !sheet.iter().any(|s| s.name == *n))
        .filter_map(|n| {
            let g = globals.iter().find(|g| g.name == n)?;
            Some((n, g.path.strip_prefix(CRITERIA)?.to_string()))
        })
        .collect()
}

/// Where a worked-out number's name points: not an input path.
pub const DERIVED: &str = "derived:";

/// A number the method works out that expressions may name
/// ([`crate::Method::derived`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Derived {
    pub name: String,
    pub label: String,
    pub unit: String,
    pub value: f64,
    /// Input paths it is worked from. An expression at one of them (or
    /// under it) cannot name it: that would go round in a circle.
    pub from: Vec<String>,
}

impl Derived {
    pub fn new(name: &str, label: &str, unit: &str, value: f64, from: &[&str]) -> Self {
        Derived { name: name.into(), label: label.into(), unit: unit.into(), value, from: from.iter().map(|s| s.to_string()).collect() }
    }

    fn is_from(&self, path: &str) -> bool {
        self.from.iter().any(|f| path.strip_prefix(f.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
    }
}

/// [`names`], with what `method` works out ([`crate::Method::derived`]) and
/// the value in use for an input left blank ([`crate::Method::in_use`]).
/// The sheet's inputs win over derived names.
pub fn names_of(method: &dyn crate::Method, schema: &Schema, input: &Value) -> Vec<Name> {
    let blank = method.in_use(input);
    names_from(schema, input, &blank, &method.derived(input))
}

fn names_from(schema: &Schema, input: &Value, blank: &[crate::schema::InUse], derived: &[Derived]) -> Vec<Name> {
    let mut out = names(schema, input);
    for n in out.iter_mut().filter(|n| n.value.is_none()) {
        n.value = blank.iter().find(|u| u.path == n.path).map(|u| u.value);
    }
    for d in derived {
        if ses_formula::is_name(&d.name) && !out.iter().any(|n| n.name == d.name) {
            out.push(Name { name: d.name.clone(), path: format!("{DERIVED}{}", d.name), label: d.label.clone(), unit: d.unit.clone(), value: Some(d.value) });
        }
    }
    out
}

/// How many times [`settle`] works the sheet before it gives up.
const ROUNDS: usize = 8;

/// [`apply_with`], where expressions may also name what the method works out
/// from the inputs (`L`). Those numbers move when the inputs do, so the
/// expressions are worked again until nothing changes. `globals` answers the
/// project's names given the sheet's own.
pub fn settle(
    method: &dyn crate::Method,
    schema: &Schema,
    input: &mut Value,
    exprs: &Exprs,
    globals: impl Fn(&[Name]) -> Vec<Name>,
) -> Result<Vec<String>, Vec<Problem>> {
    let mut changed: Vec<String> = Vec::new();
    for _ in 0..ROUNDS {
        let derived = method.derived(input);
        let sheet = names_from(schema, input, &method.in_use(input), &derived);
        let global = globals(&sheet);
        let now = work(schema, input, exprs, sheet, &global, &derived)?;
        if now.is_empty() {
            return Ok(changed);
        }
        for p in now {
            if !changed.contains(&p) {
                changed.push(p);
            }
        }
        if derived.is_empty() {
            return Ok(changed);
        }
    }
    let derived = method.derived(input);
    let names_one = |src: &str| {
        units::parse_qty(src).ok().and_then(|e| e.names().into_iter().find(|n| derived.iter().any(|d| d.name == *n)))
    };
    let mut problems: Vec<Problem> = Vec::new();
    for (path, src) in exprs {
        if let (Some(n), Some(t)) = (names_one(src), target(schema, input, path)) {
            problems.push(Problem {
                path: path.clone(),
                label: t.label,
                why: format!("it does not settle: `{n}` moves each time this does. Type a number here, or fix what `{n}` is worked from"),
            });
        }
    }
    Err(problems)
}

/// The number an expression's path points at.
struct Target<'a> {
    label: String,
    unit: String,
    value: Option<f64>,
    /// A cell of a load list: the list, its row and the column.
    load: Option<(&'a LoadList, usize, String)>,
}

/// The number at `path`: a number input, a number cell of a table
/// (`/openings/2/width_ft`), or a cell of a load list (`/loads/2/dead`).
/// `None` when the sheet has no such number now, such as in a row that is
/// gone.
fn target<'a>(schema: &'a Schema, input: &Value, path: &str) -> Option<Target<'a>> {
    if let Some(s) = schema.input(path) {
        let Kind::Number { unit, optional, .. } = &s.kind else { return None };
        // A blank optional number may not be stored at all.
        let value = match input.pointer(path) {
            Some(v) => v.as_f64(),
            None if *optional => None,
            None => return None,
        };
        return Some(Target { label: s.label.clone(), unit: unit.clone(), value, load: None });
    }
    let cell = |table: &str| {
        let (row, col) = path.strip_prefix(table)?.strip_prefix('/')?.split_once('/')?;
        Some((row.parse::<usize>().ok()?, col.to_string()))
    };
    for t in &schema.inputs {
        let Kind::Table { columns, .. } = &t.kind else { continue };
        let Some((row, col)) = cell(&t.path) else { continue };
        let col = format!("/{col}");
        // Two tables may show the same rows, each with its own columns.
        let Some(c) = columns.iter().find(|c| c.path == col) else { continue };
        let Kind::Number { unit, .. } = &c.kind else { return None };
        let value = input.pointer(path)?.as_f64();
        let label = format!("{} row {}, {}", t.label, row + 1, c.label);
        return Some(Target { label, unit: unit.clone(), value, load: None });
    }
    for list in &schema.loads {
        let Some((row, col)) = cell(&list.path) else { continue };
        let c = list.cell(&load_at(input, list, row)?, &col)?;
        let label = format!("{} row {}, {}", list.label, row + 1, list.column_label(&col));
        return Some(Target { label, unit: c.unit, value: c.value, load: Some((list, row, col)) });
    }
    None
}

/// Row `row` of a load list. Methods keep a little more or less in a row;
/// the parts of a load are the same in all of them.
fn load_at(input: &Value, list: &LoadList, row: usize) -> Option<TypedLoad> {
    serde_json::from_value(input.pointer(&list.path)?.get(row)?.clone()).ok()
}

/// Write `value` at `path` and answer the path in `input` that changed.
fn write(input: &mut Value, path: &str, at: &Target<'_>, value: f64) -> Option<String> {
    let (path, value) = match &at.load {
        None => (path.to_string(), Value::from(value)),
        Some((list, row, col)) => {
            let mut load = load_at(input, list, *row)?;
            let (field, value) = list.write(&mut load, col, value)?;
            (format!("{}/{row}/{field}", list.path), value)
        }
    };
    crate::schema::set(input, &path, value).then_some(path)
}

/// A stored number as a quantity. Seismic accelerations are kept as a
/// fraction of gravity and used as plain numbers (SDS in Cs = SDS/(R/Ie)),
/// so `g` is no unit here: SDS from the criteria fits an SDS box.
pub fn qty(value: f64, unit: &str) -> Qty {
    match units::unit(unit).filter(|u| u.name != "g") {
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
/// `input`. Answers the paths in `input` that changed (a load's magnitude
/// changes the row's `cases`), or every problem.
/// Expressions are worked in the order their names need, so `b = L/2`
/// follows `L = 2*a`.
pub fn apply(schema: &Schema, input: &mut Value, exprs: &Exprs) -> Result<Vec<String>, Vec<Problem>> {
    apply_with(schema, input, exprs, &[])
}

/// [`apply`], with `globals` (the project's criteria values,
/// [`project_names`]) as names too.
pub fn apply_with(
    schema: &Schema,
    input: &mut Value,
    exprs: &Exprs,
    globals: &[Name],
) -> Result<Vec<String>, Vec<Problem>> {
    work(schema, input, exprs, names(schema, input), globals, &[])
}

/// One round: every expression in order, with `all` as the sheet's names.
fn work(
    schema: &Schema,
    input: &mut Value,
    exprs: &Exprs,
    mut all: Vec<Name>,
    globals: &[Name],
    derived: &[Derived],
) -> Result<Vec<String>, Vec<Problem>> {
    all.extend(globals.iter().filter(|g| !all.iter().any(|n| n.name == g.name)).cloned().collect::<Vec<_>>());
    let by_name: BTreeMap<&str, &Name> = all.iter().map(|n| (n.name.as_str(), n)).collect();
    // Rows and columns do not move while expressions are worked.
    let targets: BTreeMap<&str, Target<'_>> =
        exprs.keys().filter_map(|p| Some((p.as_str(), target(schema, input, p)?))).collect();
    let label = |path: &str| targets.get(path).map(|t| t.label.clone()).unwrap_or_else(|| path.to_string());
    let mut problems = Vec::new();
    // What each expression names, as input paths.
    let mut needs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (path, src) in exprs {
        if !targets.contains_key(path.as_str()) {
            continue;
        }
        match units::parse_qty(src) {
            Ok(e) => {
                let mut paths = Vec::new();
                for n in e.names() {
                    let Some(x) = by_name.get(n.as_str()) else { continue };
                    match x.path.strip_prefix(DERIVED).and_then(|n| derived.iter().find(|d| d.name == n)) {
                        // A worked-out number needs every expression it is worked from.
                        Some(d) => paths.extend(exprs.keys().filter(|p| d.is_from(p)).cloned()),
                        None => paths.push(x.path.clone()),
                    }
                }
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
    let mut changed: Vec<String> = Vec::new();
    for path in order {
        if looped.contains(path) {
            continue;
        }
        let Some(at) = targets.get(path) else { continue };
        let src = &exprs[path];
        let current = input.clone();
        let vars = |n: &str| {
            let x = by_name.get(n)?;
            let v = if x.path.starts_with(CRITERIA) || x.path.starts_with(DERIVED) {
                x.value
            } else {
                // A blank input goes by the value in use for it.
                current.pointer(&x.path).and_then(Value::as_f64).or(x.value)
            };
            v.map(|v| qty(v, &x.unit))
        };
        // A name that is not an input is still an error naming it.
        match read(src, &at.unit, &vars) {
            Ok(v) => {
                let v = clean(v);
                if !at.value.is_some_and(|now| same(now, v))
                    && let Some(p) = write(input, path, at, v)
                    && !changed.contains(&p)
                {
                    changed.push(p);
                }
            }
            Err(why) => problems.push(Problem { path: path.to_string(), label: label(path), why: tidy(&why, src) }),
        }
    }
    if problems.is_empty() { Ok(changed) } else { Err(problems) }
}

/// `v` without the dust of unit conversion: 1920 lb, not 1919.9999999999998.
fn clean(v: f64) -> f64 {
    format!("{v:.12e}").parse().unwrap_or(v)
}

/// Whether two numbers are one but for that dust. A number read back from
/// JSON may be off in its last bit; taken for a change, it would be saved,
/// read back and saved again without end.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-11 * a.abs().max(b.abs())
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
    worked_with(schema, &names(schema, input), path, src)
}

/// [`worked`] with the names to use ([`names_of`]).
pub fn worked_with(schema: &Schema, all: &[Name], path: &str, src: &str) -> Option<Worked> {
    let spec = schema.input(path)?;
    let Kind::Number { unit, .. } = &spec.kind else { return None };
    let e = units::parse_qty(src).ok()?;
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
        Some(match units::unit(&x.unit).filter(|u| u.name != "g") {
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
        let p = apply(&s, &mut input, &exprs(&[("/opening_ft", "bearing*2"), ("/bearing_in", "L/2")])).unwrap_err();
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

    #[test]
    fn every_number_input_has_a_name_without_its_unit_ending() {
        let s = schema();
        let input = serde_json::json!({"opening_ft": 8, "bearing_in": 3, "snow_psf": 20, "pg": 30});
        let n: Vec<String> = names(&s, &input).into_iter().map(|n| n.name).collect();
        assert_eq!(n, vec!["L", "bearing", "snow", "pg"]);
        assert_eq!(name_of("/a/b_ft", None).as_deref(), Some("b"));
        assert_eq!(name_of("/x_2", None).as_deref(), Some("x_2"));
    }

    #[test]
    fn table_cells_keep_expressions_too() {
        let mut s = schema();
        let w = InputSpec::new("/w_plf", "Load", "g", Kind::number(Dim::LineLoad, "plf"));
        s.inputs.push(InputSpec::new("/loads", "Loads", "g", Kind::Table { columns: vec![w], blank: serde_json::json!({"w_plf": 0}) }));
        let mut input = serde_json::json!({"opening_ft": 8, "bearing_in": 3, "snow_psf": 20, "pg": 30, "loads": [{"w_plf": 0}, {"w_plf": 0}]});
        let changed = apply(&s, &mut input, &exprs(&[("/loads/1/w_plf", "snow*12ft")])).unwrap();
        assert_eq!(changed, vec!["/loads/1/w_plf".to_string()]);
        assert!((input["loads"][1]["w_plf"].as_f64().unwrap() - 240.0).abs() < 1e-9);
        let p = apply(&s, &mut input, &exprs(&[("/loads/0/w_plf", "nope")])).unwrap_err();
        assert_eq!(p[0].label, "Loads row 1, Load");
        // A row that is gone is not an error.
        assert!(apply(&s, &mut input, &exprs(&[("/loads/5/w_plf", "nope")])).is_ok());
    }

    #[test]
    fn load_rows_keep_expressions_in_the_rows_own_unit() {
        use crate::loads::RowRule;
        let mut s = schema();
        s.loads = vec![LoadList::new("/loads", "Loads", "", &[("dead", "D"), ("live", "L")]).rows(RowRule::Kind)];
        let mut input = serde_json::json!({"opening_ft": 8, "bearing_in": 3, "snow_psf": 20, "pg": 30, "loads": [
            {"label": "Roof", "place": "area"},
            {"label": "Post", "x_ft": 0.0, "cases": [{"load": "dead", "value": 100.0, "unit": "lb"}]},
            {"label": "Linked", "source": "building", "surface_id": "roof", "place": "area"},
        ]});
        let e = exprs(&[
            ("/loads/0/width", "L/2 + 2'"),
            ("/loads/0/dead", "pg/2"),
            ("/loads/0/live", "0"),
            ("/loads/1/x", "L/2"),
            ("/loads/1/live", "snow*L*2ft"),
        ]);
        let changed = apply(&s, &mut input, &e).unwrap();
        // The paths are places in the input, so a page can set them.
        assert_eq!(changed, ["/loads/0/cases", "/loads/0/width_ft", "/loads/1/cases", "/loads/1/x_ft"]);
        assert_eq!(input["loads"][0]["width_ft"], 6.0);
        assert_eq!(input["loads"][0]["cases"], serde_json::json!([{"load": "dead", "value": 15.0, "unit": "psf"}]));
        assert_eq!(input["loads"][1]["x_ft"], 4.0);
        assert_eq!(input["loads"][1]["cases"][0]["value"], 100.0, "the typed number stays");
        assert!((input["loads"][1]["cases"][1]["value"].as_f64().unwrap() - 320.0).abs() < 1e-9);
        assert_eq!(input["loads"][1]["cases"][1]["unit"], "lb");
        // Settled: nothing changes the second time.
        assert_eq!(apply(&s, &mut input, &e).unwrap(), Vec::<String>::new());
        // An area load has no x (it would become a point load), a linked
        // row's magnitudes are its source's, and row 9 is gone.
        let before = input.clone();
        let e = exprs(&[("/loads/0/x", "3"), ("/loads/2/dead", "pg"), ("/loads/9/dead", "pg")]);
        assert!(apply(&s, &mut input, &e).unwrap().is_empty());
        assert_eq!(input, before);
        // The wrong unit for the row stops the sheet, and says where.
        let p = apply(&s, &mut input, &exprs(&[("/loads/1/dead", "15 psf")])).unwrap_err();
        assert_eq!(p[0].label, "Loads row 2, D");
        assert_eq!(p[0].path, "/loads/1/dead");
    }

    /// A sheet whose span is the opening plus its bearing, and which braces
    /// at the opening when nothing is typed.
    struct Spans;

    impl crate::Method for Spans {
        fn id(&self) -> &'static str {
            "spans"
        }
        fn version(&self) -> crate::MethodVersion {
            crate::MethodVersion::new(1, 0, 0)
        }
        fn name(&self) -> &'static str {
            "Spans"
        }
        fn description(&self) -> &'static str {
            ""
        }
        fn blank(&self) -> Value {
            serde_json::json!({"clear_ft": 8, "bearing_in": 6, "lu_ft": null, "w": 1})
        }
        fn evaluate(&self, _: crate::Inputs<'_>) -> Result<crate::Outcome, ses_check::CalcError> {
            Err(ses_check::CalcError::Invalid(String::new()))
        }
        fn in_use(&self, input: &Value) -> Vec<crate::schema::InUse> {
            vec![crate::schema::InUse::new("/lu_ft", input["clear_ft"].as_f64().unwrap_or(0.0), "the opening")]
        }
        fn derived(&self, input: &Value) -> Vec<Derived> {
            let n = |k: &str| input[k].as_f64().unwrap_or(0.0);
            // A heavy load needs more bearing, which `from` does not say.
            let l = n("clear_ft") + n("bearing_in") / 12.0 + if n("w") > 100.0 { 1.0 } else { 0.0 };
            vec![Derived::new("L", "Span", "ft", l, &["/clear_ft", "/bearing_in"])]
        }
    }

    fn spans() -> Schema {
        let n = |path: &str, unit: &str, dim: Dim| InputSpec::new(path, path, "g", Kind::number(dim, unit));
        Schema {
            inputs: vec![
                n("/clear_ft", "ft", Dim::Length),
                n("/bearing_in", "in", Dim::Length),
                InputSpec::new("/lu_ft", "Unbraced", "g", Kind::optional(Dim::Length, "ft")),
                n("/w", "", Dim::Ratio),
            ],
            ..Schema::default()
        }
    }

    #[test]
    fn an_expression_may_name_what_the_sheet_works_out() {
        use crate::Method;
        let s = spans();
        let run = |input: &mut Value, e: &[(&str, &str)]| settle(&Spans, &s, input, &exprs(e), |_| Vec::new());
        let mut input = Spans.blank();
        // L follows an opening that is itself an expression.
        run(&mut input, &[("/lu_ft", "L/2"), ("/clear_ft", "9'6\"")]).unwrap();
        assert_eq!(input["lu_ft"], 5.0);
        // Settled: nothing moves again.
        assert!(run(&mut input, &[("/lu_ft", "L/2"), ("/clear_ft", "9'6\"")]).unwrap().is_empty());
        // The opening cannot follow the span it makes.
        let p = run(&mut Spans.blank(), &[("/clear_ft", "L/2")]).unwrap_err();
        assert!(p[0].why.contains("names itself"), "{p:?}");
        // A blank input goes by the value in use.
        let mut input = Spans.blank();
        run(&mut input, &[("/w", "lu/1ft")]).unwrap();
        assert_eq!(input["w"], 8.0);
        // One that never settles says so and stops.
        let p = run(&mut Spans.blank(), &[("/w", "if(L > 9 ft, 1, 200)")]);
        let p = p.unwrap_err();
        assert!(p[0].why.contains("does not settle"), "{p:?}");
    }

    fn value(key: &str, value: f64, unit: &str, typed: bool) -> ProjectValue {
        ProjectValue { key: key.into(), label: key.into(), value, unit: unit.into(), typed }
    }

    #[test]
    fn project_values_are_names_on_every_sheet() {
        let s = schema();
        let values = vec![
            value("snow/pg", 43.0, "psf", true),
            value("material/fc", 2500.0, "psi", true),
            value("surface/roof/dead", 15.0, "psf", true),
            value("surface/floor/dead", 10.0, "psf", true),
        ];
        let mut input = serde_json::json!({"opening_ft": 8, "bearing_in": 3, "snow_psf": 0, "pg": 30});
        let g = project_names(&values, &names(&s, &input));
        let n: Vec<&str> = g.iter().map(|n| n.name.as_str()).collect();
        // The sheet's own pg wins over the short name; two "dead" have none.
        assert_eq!(n, vec!["snow_pg", "material_fc", "surface_roof_dead", "surface_floor_dead", "fc"]);
        let e = exprs(&[("/snow_psf", "surface_roof_dead + 5 psf"), ("/loads/7/w", "fc")]);
        apply_with(&s, &mut input, &e, &g).unwrap();
        assert!((input["snow_psf"].as_f64().unwrap() - 20.0).abs() < 1e-9);
        // What it read, for the graph; the row that is gone reads nothing.
        let used = project_values_used(&s, &input, &e, &names(&s, &input), &g);
        assert_eq!(used, BTreeMap::from([("surface_roof_dead".to_string(), "surface/roof/dead".to_string())]));
        // The project's pg is still in reach by its whole key.
        apply_with(&s, &mut input, &exprs(&[("/snow_psf", "0.7*snow_pg")]), &g).unwrap();
        assert!((input["snow_psf"].as_f64().unwrap() - 30.1).abs() < 1e-9);
    }

    #[test]
    fn a_short_name_stays_with_the_value_that_had_it() {
        // Another sheet line, or a result of another sheet, that ends the
        // same way does not take `sds` away from the expressions using it.
        let values = vec![value("seismic/sds", 0.52, "g", true), value("seismic_building/sds", 0.52, "g", false), value("b1/r", 9.0, "lb", false)];
        let g = project_names(&values, &[]);
        assert_eq!(g.iter().find(|n| n.name == "sds").map(|n| n.path.as_str()), Some("criteria:seismic/sds"));
        assert!(g.iter().any(|n| n.name == "seismic_building_sds"));
        assert!(g.iter().any(|n| n.name == "r"));
    }

    #[test]
    fn sds_fits_an_sds_box() {
        // S_DS is a fraction of gravity: a plain number, not an acceleration.
        let mut s = schema();
        s.inputs.push(InputSpec::new("/sds_in", "SDS", "g", Kind::number(Dim::Ratio, "")));
        s.inputs.push(InputSpec::new("/sds_g", "SDS", "g", Kind::number(Dim::Ratio, "g")));
        let mut input = serde_json::json!({"opening_ft": 8, "bearing_in": 3, "snow_psf": 0, "pg": 30, "sds_in": 0, "sds_g": 0});
        let g = project_names(&[value("seismic/sds", 0.52, "g", true)], &names(&s, &input));
        apply_with(&s, &mut input, &exprs(&[("/sds_in", "seismic_sds"), ("/sds_g", "seismic_sds")]), &g).unwrap();
        assert_eq!((input["sds_in"].as_f64(), input["sds_g"].as_f64()), (Some(0.52), Some(0.52)));
    }

    #[test]
    fn a_number_read_back_is_not_a_change() {
        assert_eq!(clean(1919.9999999999998), 1920.0);
        assert_eq!(clean(-0.0), 0.0);
        assert!(same(1919.9999999999998, 1920.0) && same(0.0, 0.0));
        assert!(!same(1920.0, 1920.0001) && !same(0.0, 1e-9));
    }
}
