//! Boundary functions: the small formula language a library item uses for
//! sizes and positions ("joist_d + sheathing_t", "ceil((L - b) / spacing)").
//!
//! Lengths are inches. Names are the item's parameters plus `i` (the index
//! inside a repeat) and `pi`; a dotted name (`floor1.sheathing.d`) reads a
//! value of another node, which is how values are linked by edges. Functions: min, max, floor, ceil, round, abs,
//! sqrt, sin, cos, tan, atan (radians), deg (radians to degrees), rad.

use std::collections::BTreeMap;

pub type Env = BTreeMap<String, f64>;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Op(char),
}

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || ch == '.' {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            // 1e-3
            if i < c.len()
                && (c[i] == 'e' || c[i] == 'E')
                && i + 1 < c.len()
                && (c[i + 1].is_ascii_digit() || c[i + 1] == '-')
            {
                i += 2;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let t: String = c[st..i].iter().collect();
            out.push(Tok::Num(
                t.parse().map_err(|_| format!("{t} is not a number"))?,
            ));
        } else if ch.is_alphabetic() || ch == '_' {
            let st = i;
            // A dot inside a name reaches into another node: `floor1.sheathing.d`.
            while i < c.len()
                && (c[i].is_alphanumeric()
                    || c[i] == '_'
                    || (c[i] == '.'
                        && i + 1 < c.len()
                        && (c[i + 1].is_alphanumeric() || c[i + 1] == '_')))
            {
                i += 1;
            }
            out.push(Tok::Name(c[st..i].iter().collect()));
        } else if "+-*/^(),".contains(ch) {
            out.push(Tok::Op(ch));
            i += 1;
        } else {
            return Err(format!("Unexpected '{ch}'"));
        }
    }
    Ok(out)
}

/// A parsed formula.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    Name(String),
    Neg(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(&Tok::Op(op)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn sum(&mut self) -> Result<Expr, String> {
        let mut a = self.term()?;
        loop {
            if self.eat('+') {
                a = Expr::Bin('+', Box::new(a), Box::new(self.term()?));
            } else if self.eat('-') {
                a = Expr::Bin('-', Box::new(a), Box::new(self.term()?));
            } else {
                return Ok(a);
            }
        }
    }
    fn term(&mut self) -> Result<Expr, String> {
        let mut a = self.unary()?;
        loop {
            if self.eat('*') {
                a = Expr::Bin('*', Box::new(a), Box::new(self.unary()?));
            } else if self.eat('/') {
                a = Expr::Bin('/', Box::new(a), Box::new(self.unary()?));
            } else {
                return Ok(a);
            }
        }
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat('-') {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat('+') {
            return self.unary();
        }
        let b = self.atom()?;
        if self.eat('^') {
            return Ok(Expr::Bin('^', Box::new(b), Box::new(self.unary()?)));
        }
        Ok(b)
    }
    fn atom(&mut self) -> Result<Expr, String> {
        match self.t.get(self.i).cloned() {
            Some(Tok::Num(n)) => {
                self.i += 1;
                Ok(Expr::Num(n))
            }
            Some(Tok::Name(n)) => {
                self.i += 1;
                if self.eat('(') {
                    let mut args = Vec::new();
                    if !self.eat(')') {
                        loop {
                            args.push(self.sum()?);
                            if self.eat(')') {
                                break;
                            }
                            if !self.eat(',') {
                                return Err(format!("Expected , or ) in {n}(…)"));
                            }
                        }
                    }
                    Ok(Expr::Call(n, args))
                } else {
                    Ok(Expr::Name(n))
                }
            }
            Some(Tok::Op('(')) => {
                self.i += 1;
                let e = self.sum()?;
                if !self.eat(')') {
                    return Err("Missing )".into());
                }
                Ok(e)
            }
            Some(Tok::Op(c)) => Err(format!("Unexpected '{c}'")),
            None => Err("The formula ends too soon".into()),
        }
    }
}

impl Expr {
    pub fn parse(s: &str) -> Result<Expr, String> {
        let t = lex(s)?;
        if t.is_empty() {
            return Err("Empty formula".into());
        }
        let mut p = P { t, i: 0 };
        let e = p.sum()?;
        if p.i != p.t.len() {
            return Err(format!("Unexpected text after the formula in \"{s}\""));
        }
        Ok(e)
    }

    pub fn eval(&self, env: &Env) -> Result<f64, String> {
        Ok(match self {
            Expr::Num(n) => *n,
            Expr::Name(n) => match n.as_str() {
                "pi" => std::f64::consts::PI,
                _ => *env.get(n).ok_or_else(|| format!("Unknown name {n}"))?,
            },
            Expr::Neg(a) => -a.eval(env)?,
            Expr::Bin(op, a, b) => {
                let (a, b) = (a.eval(env)?, b.eval(env)?);
                match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' => {
                        if b == 0.0 {
                            return Err("Division by zero".into());
                        }
                        a / b
                    }
                    _ => a.powf(b),
                }
            }
            Expr::Call(f, args) => {
                let v: Vec<f64> = args.iter().map(|a| a.eval(env)).collect::<Result<_, _>>()?;
                let one = |name: &str| -> Result<f64, String> {
                    if v.len() == 1 {
                        Ok(v[0])
                    } else {
                        Err(format!("{name} takes one value"))
                    }
                };
                match f.as_str() {
                    "min" if !v.is_empty() => v.iter().cloned().fold(f64::INFINITY, f64::min),
                    "max" if !v.is_empty() => v.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                    "floor" => one(f)?.floor(),
                    "ceil" => one(f)?.ceil(),
                    "round" => one(f)?.round(),
                    "abs" => one(f)?.abs(),
                    "sqrt" => one(f)?.sqrt(),
                    "sin" => one(f)?.sin(),
                    "cos" => one(f)?.cos(),
                    "tan" => one(f)?.tan(),
                    "atan" => one(f)?.atan(),
                    "deg" => one(f)?.to_degrees(),
                    "rad" => one(f)?.to_radians(),
                    _ => return Err(format!("Unknown function {f}")),
                }
            }
        })
    }

    /// The parameter names this formula reads.
    pub fn names(&self, out: &mut Vec<String>) {
        match self {
            Expr::Name(n) => {
                if n != "pi" && !out.contains(n) {
                    out.push(n.clone())
                }
            }
            Expr::Neg(a) => a.names(out),
            Expr::Bin(_, a, b) => {
                a.names(out);
                b.names(out);
            }
            Expr::Call(_, a) => a.iter().for_each(|e| e.names(out)),
            Expr::Num(_) => {}
        }
    }
}

/// Parse and evaluate in one step.
pub fn eval(s: &str, env: &Env) -> Result<f64, String> {
    let v = Expr::parse(s)?.eval(env)?;
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("\"{s}\" is not a finite number"))
    }
}

/// Feet and inches to the nearest 1/16": 9'-1 1/4".
pub fn ft_in(inches: f64) -> String {
    let neg = inches < 0.0;
    let sixteenths = (inches.abs() * 16.0).round() as i64;
    let ft = sixteenths / (12 * 16);
    let rem = sixteenths - ft * 12 * 16;
    let whole = rem / 16;
    let frac = rem % 16;
    let frac_s = if frac == 0 {
        String::new()
    } else {
        let mut n = frac;
        let mut d = 16;
        while n % 2 == 0 {
            n /= 2;
            d /= 2;
        }
        format!(" {n}/{d}")
    };
    format!("{}{ft}'-{whole}{frac_s}\"", if neg { "-" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_read_like_arithmetic() {
        let mut env = Env::new();
        env.insert("joist_d".into(), 11.875);
        env.insert("sheathing_t".into(), 0.75);
        assert_eq!(eval("joist_d + sheathing_t", &env).unwrap(), 12.625);
        assert_eq!(eval("-2 * (1 + 2)", &env).unwrap(), -6.0);
        assert_eq!(eval("2^3^2", &env).unwrap(), 512.0);
        assert_eq!(eval("max(1, 4, 2) - min(3, 2)", &env).unwrap(), 2.0);
        assert!((eval("deg(atan(12 / 12))", &env).unwrap() - 45.0).abs() < 1e-9);
        assert!(eval("joist_d +", &env).is_err());
        assert!(eval("nope * 2", &env).unwrap_err().contains("nope"));
        assert!(eval("1 / 0", &env).is_err());
    }

    #[test]
    fn feet_and_inches() {
        assert_eq!(ft_in(109.25), "9'-1 1/4\"");
        assert_eq!(ft_in(12.625), "1'-0 5/8\"");
        assert_eq!(ft_in(-6.0), "-0'-6\"");
        assert_eq!(ft_in(334.0), "27'-10\"");
    }
}
