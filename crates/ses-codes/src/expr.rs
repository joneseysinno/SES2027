//! Our own encoding of a provision's mathematics (plan §3.2, D-CG5).
//!
//! A formula is stored as a short expression over the edition's symbol
//! variables (`pf = 0.7*Ce*Ct*pg`), never as code text. This module parses
//! and evaluates it so encodings are admitted only with passing golden cases
//! (D-CG16), and lists its variables so a port-signature diff between
//! editions is computed, not typed (D-CG7).
//!
//! Grammar (precedence low to high):
//!
//! ```text
//! expr    = cmp
//! cmp     = sum (("<" | "<=" | ">" | ">=") sum)?     // 1.0 or 0.0
//! sum     = product (("+" | "-") product)*
//! product = unary (("*" | "/") unary)*
//! unary   = "-" unary | power
//! power   = atom ("^" unary)?                         // right associative
//! atom    = number | name | name "(" expr ("," expr)* ")" | "(" expr ")"
//! ```
//!
//! Functions: `sqrt`, `min`, `max`, `abs`, `exp`, `ln`, `if(c, a, b)`.
//! Names: `pi` is π; every other name is an input variable.

use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    Sqrt,
    Min,
    Max,
    Abs,
    Exp,
    Ln,
    If,
}

impl Func {
    fn from_name(n: &str) -> Option<Self> {
        Some(match n {
            "sqrt" => Func::Sqrt,
            "min" => Func::Min,
            "max" => Func::Max,
            "abs" => Func::Abs,
            "exp" => Func::Exp,
            "ln" => Func::Ln,
            "if" => Func::If,
            _ => return None,
        })
    }
}

/// `output = expression`, as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Formula {
    pub output: String,
    pub expr: Expr,
}

impl Formula {
    pub fn parse(src: &str) -> Result<Self, String> {
        let (lhs, rhs) = src
            .split_once('=')
            .ok_or_else(|| format!("`{src}`: expected `name = expression`"))?;
        let output = lhs.trim();
        if !is_name(output) {
            return Err(format!("`{src}`: `{output}` is not a variable name"));
        }
        Ok(Formula {
            output: output.into(),
            expr: parse(rhs)?,
        })
    }

    /// The input variables, sorted.
    pub fn inputs(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        self.expr.vars(&mut out);
        out
    }

    /// Numeric constants, in order of appearance (for diffs).
    pub fn constants(&self) -> Vec<f64> {
        let mut out = Vec::new();
        self.expr.nums(&mut out);
        out
    }
}

pub fn is_name(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(ch) if ch.is_ascii_alphabetic() || ch == '_')
        && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

impl Expr {
    /// The variables it reads (not `pi`), sorted.
    pub fn names(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        self.vars(&mut out);
        out
    }

    fn vars(&self, out: &mut BTreeSet<String>) {
        match self {
            Expr::Num(_) => {}
            Expr::Var(v) if v == "pi" => {}
            Expr::Var(v) => {
                out.insert(v.clone());
            }
            Expr::Neg(e) => e.vars(out),
            Expr::Bin(_, a, b) => {
                a.vars(out);
                b.vars(out);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.vars(out)),
        }
    }

    fn nums(&self, out: &mut Vec<f64>) {
        match self {
            Expr::Num(n) => out.push(*n),
            Expr::Var(_) => {}
            Expr::Neg(e) => e.nums(out),
            Expr::Bin(_, a, b) => {
                a.nums(out);
                b.nums(out);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.nums(out)),
        }
    }

    /// Evaluate with `vars`. A missing variable is an error naming it.
    pub fn eval(&self, vars: &HashMap<String, f64>) -> Result<f64, String> {
        Ok(match self {
            Expr::Num(n) => *n,
            Expr::Var(v) if v == "pi" => std::f64::consts::PI,
            Expr::Var(v) => *vars.get(v).ok_or_else(|| format!("no value for `{v}`"))?,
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
                let arity = |want: usize| {
                    if n == want {
                        Ok(())
                    } else {
                        Err(format!("{f:?} takes {want} arguments, got {n}"))
                    }
                };
                match f {
                    Func::Sqrt => {
                        arity(1)?;
                        args[0].eval(vars)?.sqrt()
                    }
                    Func::Abs => {
                        arity(1)?;
                        args[0].eval(vars)?.abs()
                    }
                    Func::Exp => {
                        arity(1)?;
                        args[0].eval(vars)?.exp()
                    }
                    Func::Ln => {
                        arity(1)?;
                        args[0].eval(vars)?.ln()
                    }
                    Func::If => {
                        arity(3)?;
                        if args[0].eval(vars)? != 0.0 {
                            args[1].eval(vars)?
                        } else {
                            args[2].eval(vars)?
                        }
                    }
                    Func::Min | Func::Max => {
                        if n == 0 {
                            return Err(format!("{f:?} needs arguments"));
                        }
                        let mut acc = args[0].eval(vars)?;
                        for a in &args[1..] {
                            let v = a.eval(vars)?;
                            acc = if *f == Func::Min {
                                acc.min(v)
                            } else {
                                acc.max(v)
                            };
                        }
                        acc
                    }
                }
            }
        })
    }
}

pub fn parse(src: &str) -> Result<Expr, String> {
    let toks = lex(src)?;
    let mut p = Parser { toks, at: 0, src };
    let e = p.cmp()?;
    if p.at != p.toks.len() {
        return Err(format!("`{src}`: unexpected `{:?}`", p.toks[p.at]));
    }
    Ok(e)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Sym(&'static str),
}

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let b: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let s = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.') {
                i += 1;
            }
            // Exponent: 1e-3.
            if i < b.len()
                && (b[i] == 'e' || b[i] == 'E')
                && b.get(i + 1)
                    .is_some_and(|d| d.is_ascii_digit() || *d == '-')
            {
                i += 2;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let t: String = b[s..i].iter().collect();
            out.push(Tok::Num(
                t.parse()
                    .map_err(|_| format!("`{src}`: bad number `{t}`"))?,
            ));
        } else if c.is_ascii_alphabetic() || c == '_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == '_') {
                i += 1;
            }
            out.push(Tok::Name(b[s..i].iter().collect()));
        } else {
            let two: String = b[i..(i + 2).min(b.len())].iter().collect();
            let sym = match two.as_str() {
                "<=" => Some("<="),
                ">=" => Some(">="),
                _ => None,
            };
            if let Some(s) = sym {
                out.push(Tok::Sym(s));
                i += 2;
                continue;
            }
            let s = match c {
                '+' => "+",
                '-' => "-",
                '*' => "*",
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
            Some(Tok::Name(n)) => {
                self.at += 1;
                if self.eat("(") {
                    let Some(f) = Func::from_name(&n) else {
                        return self.err(&format!("unknown function `{n}`"));
                    };
                    let mut args = vec![self.cmp()?];
                    while self.eat(",") {
                        args.push(self.cmp()?);
                    }
                    if !self.eat(")") {
                        return self.err("missing `)`");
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
            Some(t) => self.err(&format!("unexpected `{t:?}`")),
            None => self.err("ends too soon"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(src: &str, vars: &[(&str, f64)]) -> f64 {
        let m = vars.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        parse(src).unwrap().eval(&m).unwrap()
    }

    #[test]
    fn precedence_and_power() {
        assert_eq!(ev("1 + 2*3", &[]), 7.0);
        assert_eq!(ev("2^3^2", &[]), 512.0);
        assert_eq!(ev("-2^2", &[]), -4.0);
        assert_eq!(ev("(1+2)*3", &[]), 9.0);
        assert!((ev("2*pi", &[]) - std::f64::consts::TAU).abs() < 1e-12);
    }

    #[test]
    fn functions_and_conditions() {
        assert_eq!(ev("min(3, 1, 2)", &[]), 1.0);
        assert_eq!(ev("if(x <= 2, 10, 20)", &[("x", 2.0)]), 10.0);
        assert_eq!(ev("if(x <= 2, 10, 20)", &[("x", 2.5)]), 20.0);
        assert_eq!(ev("1.5e3", &[]), 1500.0);
    }

    #[test]
    fn formula_lists_its_inputs() {
        let f = Formula::parse("pf = 0.7*Ce*Ct*Is*pg").unwrap();
        assert_eq!(f.output, "pf");
        assert_eq!(
            f.inputs().into_iter().collect::<Vec<_>>(),
            ["Ce", "Ct", "Is", "pg"]
        );
        assert_eq!(f.constants(), [0.7]);
    }

    #[test]
    fn errors_name_the_problem() {
        assert!(parse("1 +").unwrap_err().contains("ends too soon"));
        assert!(parse("foo(1)").unwrap_err().contains("unknown function"));
        let e = parse("a*b").unwrap().eval(&HashMap::new()).unwrap_err();
        assert!(e.contains("`a`"));
    }
}
