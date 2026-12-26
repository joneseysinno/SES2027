//! The one formula language of SES (ADR 0104).
//!
//! Everything that is "a little math in a text" parses here: a code
//! library equation (`pf = 0.7*Ce*Ct*pg`), a compute node on an analysis
//! page (`fb = M*12/S`), a prototype size (`ceil((L - b) / spacing)`).
//! Before this crate there were two languages, `ses_codes::expr` and
//! `ses_system::formula`, which drifted apart. Both are now thin wrappers
//! over this one.
//!
//! Grammar (precedence low to high):
//!
//! ```text
//! expr    = cmp
//! cmp     = sum (("<" | "<=" | ">" | ">=") sum)?     // 1.0 or 0.0
//! sum     = product (("+" | "-") product)*
//! product = unary (("*" | "/") unary)*
//! unary   = ("-" | "+") unary | power
//! power   = atom ("^" unary)?                         // right associative
//! atom    = number | name | name "(" expr ("," expr)* ")" | "(" expr ")"
//! ```
//!
//! Names: letters, digits and `_`; a dot inside a name reaches into
//! another node (`level1.cover.d`). `pi` is π.
//!
//! Functions: `sqrt abs exp ln floor ceil round sin cos tan atan deg rad`
//! (one argument), `min max` (one or more), `if(c, a, b)` (only the branch
//! taken is evaluated, so `if(x > 0, 1/x, 0)` is safe).
//!
//! Arithmetic is IEEE: `1/0` is infinity. Callers that need a finite
//! number check for one ([`eval_finite`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

pub mod units;

/// A parsed formula.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    /// A number with a unit (`12 ft`), only from [`units::parse_qty`]:
    /// the number in that unit and the unit's canonical name.
    Qty(f64, &'static str),
    Var(String),
    Neg(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Call(Func, Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    pub fn symbol(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "-",
            Op::Mul => "*",
            Op::Div => "/",
            Op::Pow => "^",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
        }
    }

    /// Binding strength, higher binds tighter.
    fn rank(self) -> u8 {
        match self {
            Op::Lt | Op::Le | Op::Gt | Op::Ge => 1,
            Op::Add | Op::Sub => 2,
            Op::Mul | Op::Div => 3,
            Op::Pow => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    Sqrt,
    Abs,
    Exp,
    Ln,
    Floor,
    Ceil,
    Round,
    Sin,
    Cos,
    Tan,
    Atan,
    Deg,
    Rad,
    Min,
    Max,
    If,
}

impl Func {
    pub const ALL: [Func; 16] = [
        Func::Sqrt,
        Func::Abs,
        Func::Exp,
        Func::Ln,
        Func::Floor,
        Func::Ceil,
        Func::Round,
        Func::Sin,
        Func::Cos,
        Func::Tan,
        Func::Atan,
        Func::Deg,
        Func::Rad,
        Func::Min,
        Func::Max,
        Func::If,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Func::Sqrt => "sqrt",
            Func::Abs => "abs",
            Func::Exp => "exp",
            Func::Ln => "ln",
            Func::Floor => "floor",
            Func::Ceil => "ceil",
            Func::Round => "round",
            Func::Sin => "sin",
            Func::Cos => "cos",
            Func::Tan => "tan",
            Func::Atan => "atan",
            Func::Deg => "deg",
            Func::Rad => "rad",
            Func::Min => "min",
            Func::Max => "max",
            Func::If => "if",
        }
    }

    pub fn from_name(n: &str) -> Option<Self> {
        Func::ALL.into_iter().find(|f| f.name() == n)
    }

    fn one(self, x: f64) -> f64 {
        match self {
            Func::Sqrt => x.sqrt(),
            Func::Abs => x.abs(),
            Func::Exp => x.exp(),
            Func::Ln => x.ln(),
            Func::Floor => x.floor(),
            Func::Ceil => x.ceil(),
            Func::Round => x.round(),
            Func::Sin => x.sin(),
            Func::Cos => x.cos(),
            Func::Tan => x.tan(),
            Func::Atan => x.atan(),
            Func::Deg => x.to_degrees(),
            Func::Rad => x.to_radians(),
            Func::Min | Func::Max | Func::If => unreachable!(),
        }
    }
}

/// Where a formula reads its names from.
pub trait Values {
    fn value(&self, name: &str) -> Option<f64>;
}

impl Values for HashMap<String, f64> {
    fn value(&self, name: &str) -> Option<f64> {
        self.get(name).copied()
    }
}

impl Values for BTreeMap<String, f64> {
    fn value(&self, name: &str) -> Option<f64> {
        self.get(name).copied()
    }
}

impl<F: Fn(&str) -> Option<f64>> Values for F {
    fn value(&self, name: &str) -> Option<f64> {
        self(name)
    }
}

/// A plain name: no dots. A library symbol or a page value's symbol.
pub fn is_name(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(ch) if ch.is_ascii_alphabetic() || ch == '_')
        && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

impl Expr {
    /// Parse a formula.
    pub fn parse(src: &str) -> Result<Expr, String> {
        parse(src)
    }

    /// The names it reads (not `pi`), sorted.
    pub fn names(&self) -> BTreeSet<String> {
        let mut out = Vec::new();
        self.names_into(&mut out);
        out.into_iter().collect()
    }

    /// The names it reads (not `pi`), in order of first appearance,
    /// added to `out` when not already there.
    pub fn names_into(&self, out: &mut Vec<String>) {
        match self {
            Expr::Num(_) | Expr::Qty(..) => {}
            Expr::Var(v) if v == "pi" => {}
            Expr::Var(v) => {
                if !out.contains(v) {
                    out.push(v.clone())
                }
            }
            Expr::Neg(e) => e.names_into(out),
            Expr::Bin(_, a, b) => {
                a.names_into(out);
                b.names_into(out);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.names_into(out)),
        }
    }

    /// The formula with each name `f` answers replaced (a value placed in
    /// for a printed substitution); other names stay.
    pub fn map_names(&self, f: &dyn Fn(&str) -> Option<Expr>) -> Expr {
        match self {
            Expr::Var(v) if v != "pi" => f(v).unwrap_or_else(|| self.clone()),
            Expr::Num(_) | Expr::Qty(..) | Expr::Var(_) => self.clone(),
            Expr::Neg(e) => Expr::Neg(Box::new(e.map_names(f))),
            Expr::Bin(op, a, b) => Expr::Bin(*op, Box::new(a.map_names(f)), Box::new(b.map_names(f))),
            Expr::Call(c, args) => Expr::Call(*c, args.iter().map(|a| a.map_names(f)).collect()),
        }
    }

    /// Numeric constants, in order of appearance (for diffs between
    /// editions).
    pub fn constants(&self) -> Vec<f64> {
        let mut out = Vec::new();
        self.nums(&mut out);
        out
    }

    fn nums(&self, out: &mut Vec<f64>) {
        match self {
            Expr::Num(n) | Expr::Qty(n, _) => out.push(*n),
            Expr::Var(_) => {}
            Expr::Neg(e) => e.nums(out),
            Expr::Bin(_, a, b) => {
                a.nums(out);
                b.nums(out);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.nums(out)),
        }
    }

    /// Evaluate. A missing name is an error naming it.
    pub fn eval<V: Values + ?Sized>(&self, vars: &V) -> Result<f64, String> {
        Ok(match self {
            Expr::Num(n) => *n,
            Expr::Qty(_, u) => return Err(format!("`{u}`: a number with a unit needs eval_qty")),
            Expr::Var(v) => match vars.value(v) {
                Some(x) => x,
                None if v == "pi" => std::f64::consts::PI,
                None => return Err(format!("no value for `{v}`")),
            },
            Expr::Neg(e) => -e.eval(vars)?,
            Expr::Bin(op, a, b) => {
                let (a, b) = (a.eval(vars)?, b.eval(vars)?);
                let t = |c: bool| if c { 1.0 } else { 0.0 };
                match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    Op::Div => a / b,
                    Op::Pow => a.powf(b),
                    Op::Lt => t(a < b),
                    Op::Le => t(a <= b),
                    Op::Gt => t(a > b),
                    Op::Ge => t(a >= b),
                }
            }
            Expr::Call(f, args) => {
                let n = args.len();
                match f {
                    Func::If => {
                        if n != 3 {
                            return Err(format!("if takes 3 values, got {n}"));
                        }
                        if args[0].eval(vars)? != 0.0 {
                            args[1].eval(vars)?
                        } else {
                            args[2].eval(vars)?
                        }
                    }
                    Func::Min | Func::Max => {
                        let mut acc = args[0].eval(vars)?;
                        for a in &args[1..] {
                            let v = a.eval(vars)?;
                            acc = if *f == Func::Min { acc.min(v) } else { acc.max(v) };
                        }
                        acc
                    }
                    one => {
                        if n != 1 {
                            return Err(format!("{} takes one value, got {n}", one.name()));
                        }
                        one.one(args[0].eval(vars)?)
                    }
                }
            }
        })
    }

    fn rank(&self) -> u8 {
        match self {
            Expr::Bin(op, ..) => op.rank(),
            Expr::Neg(_) => 4,
            _ => 9,
        }
    }
}

/// Prints the formula back with only the brackets it needs, so a page
/// shows what the node holds and `parse(e.to_string()) == e`.
impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Qty(n, u) => write!(f, "{n} {u}"),
            Expr::Var(v) => f.write_str(v),
            Expr::Neg(e) => {
                // `-2^2` is `-(2^2)`: a power needs no bracket under a minus.
                if e.rank() < 4 {
                    write!(f, "-({e})")
                } else {
                    write!(f, "-{e}")
                }
            }
            Expr::Bin(op, a, b) => {
                let r = op.rank();
                // Left: brackets if looser; for `^` (right associative)
                // also if equal, and around a minus (`(-2)^2`).
                let left_br = if *op == Op::Pow {
                    // `(12 in)^2` is not twelve square inches.
                    a.rank() <= r || matches!(**a, Expr::Neg(_) | Expr::Qty(..))
                } else {
                    a.rank() < r
                };
                // Right: brackets if looser; for left associative ops also
                // if equal (`a - (b - c)`); a power's exponent may be bare.
                let right_br = if *op == Op::Pow {
                    b.rank() < 4
                } else {
                    b.rank() <= r
                };
                let side = |f: &mut fmt::Formatter<'_>, e: &Expr, br: bool| {
                    if br { write!(f, "({e})") } else { write!(f, "{e}") }
                };
                side(f, a, left_br)?;
                let pad = matches!(op, Op::Add | Op::Sub | Op::Lt | Op::Le | Op::Gt | Op::Ge);
                if pad {
                    write!(f, " {} ", op.symbol())?;
                } else {
                    f.write_str(op.symbol())?;
                }
                side(f, b, right_br)
            }
            Expr::Call(func, args) => {
                write!(f, "{}(", func.name())?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{a}")?;
                }
                f.write_str(")")
            }
        }
    }
}

/// Parse and evaluate, refusing a result that is not a finite number.
pub fn eval_finite<V: Values + ?Sized>(src: &str, vars: &V) -> Result<f64, String> {
    let v = parse(src)?.eval(vars)?;
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("`{src}` is not a finite number"))
    }
}

/// Parse a formula.
pub fn parse(src: &str) -> Result<Expr, String> {
    parse_with(src, false)
}

fn parse_with(src: &str, units: bool) -> Result<Expr, String> {
    let toks = lex(src, units)?;
    if toks.is_empty() {
        return Err("Empty formula".into());
    }
    let mut p = Parser { toks, at: 0, src };
    let e = p.cmp()?;
    if p.at != p.toks.len() {
        return Err(format!("`{src}`: unexpected `{}` after the formula", p.toks[p.at]));
    }
    Ok(e)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Qty(f64, &'static str),
    Name(String),
    Sym(&'static str),
}

impl fmt::Display for Tok {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Tok::Num(n) => write!(f, "{n}"),
            Tok::Qty(n, u) => write!(f, "{n} {u}"),
            Tok::Name(n) => f.write_str(n),
            Tok::Sym(s) => f.write_str(s),
        }
    }
}

/// Digits with an optional point and exponent at `i`: the number and the
/// index after it.
fn number_at(b: &[char], mut i: usize, src: &str) -> Result<Option<(f64, usize)>, String> {
    let s = i;
    if !(b.get(i).is_some_and(|c| c.is_ascii_digit())
        || (b.get(i) == Some(&'.') && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())))
    {
        return Ok(None);
    }
    while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.') {
        i += 1;
    }
    // Exponent: 1e-3, 2E6.
    if i < b.len()
        && (b[i] == 'e' || b[i] == 'E')
        && b.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+')
    {
        i += 2;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    let t: String = b[s..i].iter().collect();
    let v = t.parse().map_err(|_| format!("`{src}`: `{t}` is not a number"))?;
    Ok(Some((v, i)))
}

/// Whole digits only at `i` (a fraction's numerator or denominator).
fn digits_at(b: &[char], i: usize) -> Option<(f64, usize)> {
    let mut j = i;
    while b.get(j).is_some_and(|c| c.is_ascii_digit()) {
        j += 1;
    }
    (j > i).then(|| (b[i..j].iter().collect::<String>().parse().unwrap_or(0.0), j))
}

fn skip_ws(b: &[char], mut i: usize) -> usize {
    while b.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

/// A unit right at `i` (after any spaces): `'`, `"` or a whole unit word.
fn unit_at(b: &[char], i: usize) -> Option<(units::Unit, usize)> {
    let i = skip_ws(b, i);
    match b.get(i) {
        Some('\'') | Some('\u{2019}') | Some('\u{2032}') => return units::unit("'").map(|u| (u, i + 1)),
        Some('"') | Some('\u{201d}') | Some('\u{2033}') => return units::unit("\"").map(|u| (u, i + 1)),
        _ => {}
    }
    // A unit made of units first, the longest that reads: `in²`, `kip-ft`.
    let run = b[i..].iter().take_while(|c| c.is_ascii_alphabetic() || "234²³⁴-\u{b7}\u{22c5}".contains(**c)).count();
    for end in (i + 1..=i + run).rev() {
        let w: String = b[i..end].iter().collect();
        let ends = !b.get(end).is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == '(' || *c == '.');
        if ends && w.starts_with(|c: char| c.is_ascii_alphabetic()) && !w.chars().all(|c| c.is_ascii_alphabetic()) {
            if let Some(u) = units::measure(&w) {
                return Some((u, end));
            }
        }
    }
    let mut j = i;
    while b.get(j).is_some_and(|c| c.is_ascii_alphabetic()) {
        j += 1;
    }
    if j == i || b.get(j).is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == '(' || *c == '.') {
        return None;
    }
    let w: String = b[i..j].iter().collect();
    units::unit(&w).map(|u| (u, j))
}

/// An amount at `i` in a unit formula: `4`, `4.5`, `4 5/16`, or `5/16`
/// straight against a unit. The fraction forms only when they are
/// unambiguous: a whole number then a fraction (`4 5/16`), or a fraction
/// with a unit after it (`5/16"`). Otherwise `5/16` stays a division.
fn amount_at(b: &[char], i: usize, src: &str) -> Result<Option<(f64, usize)>, String> {
    let Some((first, mut j)) = number_at(b, i, src)? else { return Ok(None) };
    let whole = !b[i..j].iter().any(|c| *c == '.' || *c == 'e' || *c == 'E');
    // `5/16` against a unit.
    if whole && b.get(j) == Some(&'/') {
        if let Some((den, k)) = digits_at(b, j + 1) {
            if den != 0.0 && unit_at(b, k).is_some() {
                return Ok(Some((first / den, k)));
            }
        }
        return Ok(Some((first, j)));
    }
    // `4 5/16`: whole number, spaces, fraction.
    if whole {
        let k = skip_ws(b, j);
        if k > j {
            if let Some((num, k2)) = digits_at(b, k) {
                if b.get(k2) == Some(&'/') {
                    if let Some((den, k3)) = digits_at(b, k2 + 1) {
                        if den != 0.0 {
                            j = k3;
                            return Ok(Some((first + num / den, j)));
                        }
                    }
                }
            }
        }
    }
    Ok(Some((first, j)))
}

fn lex(src: &str, units: bool) -> Result<Vec<Tok>, String> {
    let b: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
        } else if units && let Some((v, j)) = amount_at(&b, i, src)? {
            i = j;
            let Some((u, k)) = unit_at(&b, i) else {
                out.push(Tok::Num(v));
                continue;
            };
            i = k;
            if u.name != "ft" {
                out.push(Tok::Qty(v, u.name));
                continue;
            }
            // Feet then inches side by side are one length: `8' 6"`,
            // `8'6`, `3' 4 5/16"`. Minus is never a separator.
            let k = skip_ws(&b, i);
            match amount_at(&b, k, src)? {
                Some((inches, k2)) => {
                    let mut end = k2;
                    if let Some((u2, k3)) = unit_at(&b, k2) {
                        if u2.name != "in" {
                            return Err(format!("`{src}`: feet are followed by inches, not {}", u2.name));
                        }
                        end = k3;
                    }
                    i = end;
                    out.extend([Tok::Sym("("), Tok::Qty(v, "ft"), Tok::Sym("+"), Tok::Qty(inches, "in"), Tok::Sym(")")]);
                }
                None => out.push(Tok::Qty(v, "ft")),
            }
        } else if c.is_ascii_digit()
            || (c == '.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let (v, j) = number_at(&b, i, src)?.expect("starts with a digit");
            i = j;
            out.push(Tok::Num(v));
        } else if c.is_alphabetic() || c == '_' {
            let s = i;
            // A dot inside a name reaches into another node: `level1.cover.d`.
            while i < b.len()
                && (b[i].is_alphanumeric()
                    || b[i] == '_'
                    || (b[i] == '.'
                        && b.get(i + 1).is_some_and(|d| d.is_alphanumeric() || *d == '_')))
            {
                i += 1;
            }
            out.push(Tok::Name(b[s..i].iter().collect()));
        } else {
            if i + 1 < b.len() && b[i + 1] == '=' && (c == '<' || c == '>') {
                out.push(Tok::Sym(if c == '<' { "<=" } else { ">=" }));
                i += 2;
                continue;
            }
            let s = match c {
                '+' => "+",
                '-' | '\u{2212}' => "-",
                '*' | '\u{00d7}' => "*",
                '/' => "/",
                '^' => "^",
                '(' => "(",
                ')' => ")",
                ',' => ",",
                '<' => "<",
                '>' => ">",
                _ => return Err(format!("`{src}`: unexpected `{c}`")),
            };
            out.push(Tok::Sym(s));
            i += 1;
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: Vec<Tok>,
    at: usize,
    src: &'a str,
}

impl Parser<'_> {
    fn peek_sym(&self) -> Option<&'static str> {
        match self.toks.get(self.at) {
            Some(Tok::Sym(s)) => Some(s),
            _ => None,
        }
    }

    fn eat(&mut self, s: &str) -> bool {
        if self.peek_sym() == Some(s) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("`{}`: {what}", self.src))
    }

    fn cmp(&mut self) -> Result<Expr, String> {
        let a = self.sum()?;
        let op = match self.peek_sym() {
            Some("<") => Op::Lt,
            Some("<=") => Op::Le,
            Some(">") => Op::Gt,
            Some(">=") => Op::Ge,
            _ => return Ok(a),
        };
        self.at += 1;
        let b = self.sum()?;
        Ok(Expr::Bin(op, Box::new(a), Box::new(b)))
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut a = self.product()?;
        loop {
            let op = if self.eat("+") {
                Op::Add
            } else if self.eat("-") {
                Op::Sub
            } else {
                return Ok(a);
            };
            let b = self.product()?;
            a = Expr::Bin(op, Box::new(a), Box::new(b));
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut a = self.unary()?;
        loop {
            let op = if self.eat("*") {
                Op::Mul
            } else if self.eat("/") {
                Op::Div
            } else {
                return Ok(a);
            };
            let b = self.unary()?;
            a = Expr::Bin(op, Box::new(a), Box::new(b));
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("-") {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Result<Expr, String> {
        let a = self.atom()?;
        if self.eat("^") {
            let b = self.unary()?;
            return Ok(Expr::Bin(Op::Pow, Box::new(a), Box::new(b)));
        }
        Ok(a)
    }

    fn atom(&mut self) -> Result<Expr, String> {
        match self.toks.get(self.at).cloned() {
            Some(Tok::Num(n)) => {
                self.at += 1;
                Ok(Expr::Num(n))
            }
            Some(Tok::Qty(n, u)) => {
                self.at += 1;
                Ok(Expr::Qty(n, u))
            }
            Some(Tok::Name(n)) => {
                self.at += 1;
                if self.eat("(") {
                    let Some(f) = Func::from_name(&n) else {
                        return self.err(&format!("unknown function `{n}`"));
                    };
                    if self.eat(")") {
                        return self.err(&format!("{n}() needs a value"));
                    }
                    let mut args = vec![self.cmp()?];
                    while self.eat(",") {
                        args.push(self.cmp()?);
                    }
                    if !self.eat(")") {
                        return self.err(&format!("expected `,` or `)` in {n}(…)"));
                    }
                    return Ok(Expr::Call(f, args));
                }
                Ok(Expr::Var(n))
            }
            Some(Tok::Sym("(")) => {
                self.at += 1;
                let e = self.cmp()?;
                if !self.eat(")") {
                    return self.err("missing `)`");
                }
                Ok(e)
            }
            Some(t) => self.err(&format!("unexpected `{t}`")),
            None => self.err("ends too soon"),
        }
    }
}

#[cfg(test)]
mod tests;
