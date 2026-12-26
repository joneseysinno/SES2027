//! What is wrong with a program, in words, beside the thing it is about.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_formula::units::{Dims, measure};
use ses_formula::{Expr, Func, Op, is_name};

use crate::program::{Formula, MAX_THINGS, Program, Role};

/// Longest text of a formula, a name or a label.
const MAX_FORMULA: usize = 1000;
const MAX_TEXT: usize = 2000;
/// Brackets inside brackets, at most.
const MAX_NESTED: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// It cannot run, so it cannot be kept as a version.
    Wrong,
    /// It runs, and looks like a mistake.
    Look,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub level: Level,
    /// The input, step or group it is about; blank for the whole program.
    pub at: String,
    pub text: String,
}

/// What a value kept in `unit` measures. `g` is a fraction of gravity.
fn dims_of(unit: &str) -> Option<Dims> {
    match unit.trim() {
        "" | "g" => Some(Dims::NONE),
        u => measure(u).map(|u| u.dims),
    }
}

/// Why a program is too large to keep, even unfinished.
pub(crate) fn too_large(p: &Program) -> Option<String> {
    if p.inputs.len() + p.steps.len() > MAX_THINGS || p.groups.len() > MAX_THINGS {
        return Some(format!("A sheet holds at most {MAX_THINGS} inputs and steps."));
    }
    let long = |s: &str| s.len() > MAX_TEXT;
    let texts = [&p.name, &p.about].into_iter();
    let texts = texts.chain(p.groups.iter().flat_map(|g| [&g.id, &g.title]));
    let texts = texts.chain(p.inputs.iter().flat_map(|i| [&i.id, &i.symbol, &i.label, &i.unit, &i.group, &i.help]));
    let mut texts = texts.chain(p.steps.iter().flat_map(|s| {
        let cites = s.cites.iter().flat_map(|c| [&c.edition, &c.loc]);
        [&s.id, &s.symbol, &s.label, &s.unit, &s.group].into_iter().chain(cites)
    }));
    if texts.any(|t| long(t)) {
        return Some(format!("A text on a sheet is at most {MAX_TEXT} characters."));
    }
    for s in &p.steps {
        if s.formula.text().len() > MAX_FORMULA {
            return Some(format!("The formula of {} is longer than {MAX_FORMULA} characters. Split it into steps.", s.id));
        }
        let mut deep = 0usize;
        for c in s.formula.text().chars() {
            deep = match c {
                '(' => deep + 1,
                ')' => deep.saturating_sub(1),
                _ => deep,
            };
            if deep > MAX_NESTED {
                return Some(format!("The formula of {} has too many brackets inside each other. Split it into steps.", s.id));
            }
        }
        let stated = match &s.formula {
            Formula::Stated { reads, makes, .. } => reads.len() > MAX_THINGS || long(makes) || reads.iter().any(|(a, b)| long(a) || long(b)),
            Formula::Units { .. } => false,
        };
        if stated || s.cites.len() > MAX_THINGS {
            return Some(format!("{} holds too much.", s.id));
        }
    }
    None
}

/// Conversions people write into a formula: 12 in a foot, 144 in² in a ft²,
/// 1000 lb in a kip. Divided by, 12 is more often part of the equation
/// (`w*L^2/12`), so only the others are named there.
fn conversion(e: &Expr, over: bool) -> Option<f64> {
    match e {
        Expr::Num(n) if [144.0, 1000.0, 1728.0, 12000.0].contains(n) || (*n == 12.0 && !over) => Some(*n),
        Expr::Bin(Op::Mul, a, b) => conversion(a, over).or_else(|| conversion(b, over)),
        Expr::Bin(Op::Div, a, b) => conversion(a, over).or_else(|| conversion(b, !over)),
        Expr::Bin(Op::Pow, ..) => None,
        Expr::Bin(_, a, b) => conversion(a, over).or_else(|| conversion(b, over)),
        Expr::Neg(a) => conversion(a, over),
        Expr::Call(_, args) => args.iter().find_map(|a| conversion(a, over)),
        _ => None,
    }
}

impl Program {
    /// Everything wrong with it, the ones that stop it first.
    pub fn problems(&self) -> Vec<Problem> {
        if let Some(text) = too_large(self) {
            return vec![Problem { level: Level::Wrong, at: String::new(), text }];
        }
        let mut out: Vec<Problem> = Vec::new();
        let mut wrong = |at: &str, text: String| out.push(Problem { level: Level::Wrong, at: at.into(), text });
        if self.name.trim().is_empty() {
            wrong("", "The sheet needs a name.".into());
        }
        if self.steps.is_empty() {
            wrong("", "The sheet works nothing out yet. Add a step.".into());
        }

        let mut groups = BTreeSet::new();
        for g in &self.groups {
            if !groups.insert(g.id.as_str()) {
                wrong(&g.id, format!("Two parts of the sheet are both called {}.", g.id));
            }
            if g.title.trim().is_empty() {
                wrong(&g.id, "This part of the sheet needs a title.".into());
            }
        }

        // Names, labels, units and groups, the same for inputs and steps.
        let things = self.inputs.iter().map(|i| (&i.id, &i.label, &i.unit, &i.group));
        let things = things.chain(self.steps.iter().map(|s| (&s.id, &s.label, &s.unit, &s.group)));
        let mut names = BTreeSet::new();
        for (id, label, unit, group) in things {
            if !is_name(id) {
                wrong(id, format!("`{id}` cannot be a name. Use letters, digits and _, and start with a letter."));
            } else if id == "pi" || Func::from_name(id).is_some() {
                wrong(id, format!("`{id}` already means something in formulas. Pick another name."));
            } else if id.len() > 1 && measure(id).is_some() {
                wrong(id, format!("`{id}` is a unit. Pick another name."));
            }
            if !names.insert(id.as_str()) {
                wrong(id, format!("Two values are both called `{id}`."));
            }
            if label.trim().is_empty() {
                wrong(id, format!("`{id}` needs a label that says what it is."));
            }
            if dims_of(unit).is_none() {
                wrong(id, format!("SES does not know the unit `{unit}`."));
            }
            if !groups.contains(group.as_str()) {
                wrong(id, format!("`{id}` is not in any part of the sheet."));
            }
        }

        for i in &self.inputs {
            let ends = [Some(i.start), i.min, i.max];
            if ends.iter().flatten().any(|x| !x.is_finite()) {
                wrong(&i.id, "The starting value and the limits must be numbers.".into());
            } else if i.min.zip(i.max).is_some_and(|(a, b)| a > b) {
                wrong(&i.id, "The lowest value allowed is above the highest.".into());
            } else if i.min.is_some_and(|m| i.start < m) || i.max.is_some_and(|m| i.start > m) {
                wrong(&i.id, "The starting value is outside its own limits.".into());
            }
        }

        let mut looks: Vec<Problem> = Vec::new();
        let mut reads: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for s in &self.steps {
            if s.role == Role::Check && dims_of(&s.unit) != Some(Dims::NONE) {
                wrong(&s.id, "A check is demand over capacity, so it has no unit.".into());
            }
            let e = match s.formula.parse() {
                Ok(e) => e,
                Err(why) => {
                    wrong(&s.id, format!("The formula does not read. {why}"));
                    continue;
                }
            };
            let used = e.names();
            let missing: Vec<&String> = used.iter().filter(|n| self.unit_of(n).is_none()).collect();
            for n in &missing {
                wrong(&s.id, format!("The formula uses `{n}`, and nothing on the sheet is called that."));
            }
            if missing.is_empty() {
                match self.units_problem(s, &e, &used) {
                    Some(why) => wrong(&s.id, why),
                    None => {
                        let with_units = used.iter().any(|n| self.unit_of(n).and_then(dims_of).is_some_and(|d| !d.is_none()));
                        let carried = matches!(s.formula, Formula::Units { .. });
                        if let Some(n) = conversion(&e, false).filter(|_| carried && with_units) {
                            looks.push(Problem {
                                level: Level::Look,
                                at: s.id.clone(),
                                text: format!(
                                    "Is the {n} here a unit conversion? This formula converts units by itself, so it would be counted twice. \
                                     Leave it if it is part of the equation."
                                ),
                            });
                        }
                    }
                }
            }
            reads.insert(&s.id, used);
        }

        // What waits on itself: take away every step that can run.
        loop {
            let ready: Vec<&str> =
                reads.iter().filter(|(_, r)| !r.iter().any(|n| reads.contains_key(n.as_str()))).map(|(id, _)| *id).collect();
            if ready.is_empty() {
                break;
            }
            for id in ready {
                reads.remove(id);
            }
        }
        // And every step that only waits on those.
        loop {
            let ends: Vec<&str> =
                reads.keys().filter(|id| !reads.values().any(|r| r.contains(**id))).copied().collect();
            if ends.is_empty() {
                break;
            }
            for id in ends {
                reads.remove(id);
            }
        }
        let circle: Vec<&str> = reads.keys().copied().collect();
        for id in &circle {
            wrong(id, format!("These steps wait on each other: {}.", circle.join(", ")));
        }

        out.extend(looks);
        out
    }

    /// Whether anything stops it from running.
    pub fn runs(&self) -> bool {
        self.problems().iter().all(|p| p.level != Level::Wrong)
    }

    fn units_problem(&self, s: &crate::Step, e: &Expr, used: &BTreeSet<String>) -> Option<String> {
        // An unknown unit is told where it is.
        let made = dims_of(&s.unit)?;
        for n in used {
            self.unit_of(n).and_then(dims_of)?;
        }
        let of = |n: &str| self.unit_of(n).and_then(dims_of);
        match &s.formula {
            Formula::Units { .. } => match e.dims(&of) {
                Err(why) => Some(format!("The units do not work: {why}.")),
                Ok(d) if d == made => None,
                Ok(d) if d.is_none() => Some(format!(
                    "The formula gives a plain number, and `{}` is {}. Give a number its unit (`0 {}`), or use numbers in stated units.",
                    s.id,
                    made.label(),
                    s.unit
                )),
                Ok(d) => Some(format!("The formula gives {}, and `{}` is {}.", d.label(), s.id, made.label())),
            },
            Formula::Stated { reads, makes, .. } => {
                for (n, unit) in reads {
                    if !used.contains(n) {
                        return Some(format!("It states a unit for `{n}`, which the formula does not use."));
                    }
                    match dims_of(unit) {
                        None => return Some(format!("SES does not know the unit `{unit}`, stated for `{n}`.")),
                        Some(d) if Some(d) != of(n) => {
                            let is = of(n).map(Dims::label).unwrap_or_default();
                            return Some(format!("`{n}` is {is}, and the formula takes it in `{unit}`, {}.", d.label()));
                        }
                        Some(_) => {}
                    }
                }
                // Said, not guessed: were `n` later shown in another unit,
                // the equation would quietly be fed that one.
                if let Some(n) = used.iter().find(|n| !reads.contains_key(*n) && of(n) != Some(Dims::NONE)) {
                    return Some(format!("Say which unit the formula takes `{n}` in."));
                }
                match dims_of(makes) {
                    None => Some(format!("SES does not know the unit `{makes}`, stated for the result.")),
                    Some(d) if d != made => {
                        Some(format!("The formula is said to give {}, and `{}` is {}.", d.label(), s.id, made.label()))
                    }
                    Some(_) => None,
                }
            }
        }
    }
}
