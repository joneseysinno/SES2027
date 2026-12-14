//! An independent look at the arithmetic a step prints.
//!
//! A step prints its equations three times: symbols, numbers substituted,
//! result. This module reads the printed substitution as a reviewer would,
//! evaluates it on its own (units included: `20.0 psf × 6.0 ft` is a force
//! per length), and compares the answer with the number printed for the same
//! quantity. It knows nothing about the method that wrote the step, so it is
//! a check on the method, not a copy of it.
//!
//! What it cannot read (a symbol, a word, a percentage) it leaves alone: a
//! line is only marked when both sides were read. A mark is a prompt for the
//! reviewer, not a verdict: printed inputs are rounded, so the tolerance is
//! the rounding of the printed result plus half a percent.

use std::collections::BTreeMap;

/// One printed equation re-evaluated.
#[derive(Debug, Clone, PartialEq)]
pub struct Recheck {
    /// The quantity ("pₛ"), or empty for a bare chain.
    pub lhs: String,
    /// The expression as printed.
    pub expr: String,
    /// What the expression evaluates to, in the printed result's unit.
    pub computed: f64,
    /// The printed result's text.
    pub printed: String,
    pub agrees: bool,
    /// A unit change the printed line leaves implicit ("lb·in → kip·ft").
    pub note: Option<String>,
}

/// Every equation of a step that could be re-evaluated.
pub fn recheck(subst: &str, result: &str) -> Vec<Recheck> {
    let sub_parts = parts(subst);
    let res_parts = parts(result);
    // Printed values by quantity: the result first, then any literal the
    // substitution itself gives (`M = 5,008 ft·lb`).
    let mut printed: BTreeMap<String, (Qty, String)> = BTreeMap::new();
    for p in res_parts.iter().chain(sub_parts.iter()) {
        let segs = segments(p);
        if segs.len() < 2 || segs[0].trim().is_empty() {
            continue;
        }
        let key = key(segs[0]);
        if printed.contains_key(&key) {
            continue;
        }
        if let Some(s) = segs[1..].iter().find(|s| literal(s).is_some()) {
            let q = literal(s).unwrap();
            printed.insert(key, (q, clean(s)));
        }
    }
    let mut out = Vec::new();
    for p in sub_parts.iter().chain(res_parts.iter()) {
        let segs = segments(p);
        let (lhs, rhs): (&str, &[&str]) = if segs.len() >= 2 && is_name(segs[0]) {
            (segs[0].trim(), &segs[1..])
        } else {
            ("", &segs[..])
        };
        for (i, s) in rhs.iter().enumerate() {
            let Some(c) = computed(s) else { continue };
            // The next printed number in the chain, else the quantity's
            // printed result.
            let target = rhs[i + 1..]
                .iter()
                .find_map(|t| literal(t).map(|q| (q, clean(t))))
                .or_else(|| (!lhs.is_empty()).then(|| printed.get(&key(lhs)).cloned()).flatten());
            let Some((want, text)) = target else { continue };
            let Some((got, agrees, note)) = compare(&c, &want) else { continue };
            if out.iter().any(|r: &Recheck| r.expr == clean(s) && r.lhs == lhs) {
                continue;
            }
            out.push(Recheck {
                lhs: lhs.to_string(),
                expr: clean(s),
                computed: got,
                printed: text,
                agrees,
                note,
            });
        }
    }
    out
}

/// Unit changes a sheet may leave unwritten between plain numbers and a
/// printed result: factor applied to the computed value, and its name.
const IMPLIED: [(f64, &str); 8] = [
    (1.0 / 1000.0, "lb → kip, psi → ksi"),
    (1.0 / 12.0, "in → ft"),
    (1.0 / 12000.0, "lb·in → kip·ft"),
    (1.0 / 144.0, "in² → ft²"),
    (12.0, "ft → in"),
    (1000.0, "kip → lb"),
    (12000.0, "kip·ft → lb·in"),
    (144.0, "ft² → in²"),
];

/// The computed value in the printed unit, whether it agrees, and the
/// unit change it took when the line left one unwritten.
fn compare(c: &Qty, want: &Qty) -> Option<(f64, bool, Option<String>)> {
    let plain = c.dims == Dims::NONE && !c.has_units;
    let (got, printed) = if plain {
        // Plain numbers substituted: compare with the printed number as it
        // reads, whatever its unit.
        (c.v, want.shown)
    } else if c.dims == want.dims && want.scale != 0.0 {
        (c.v / want.scale, want.shown)
    } else {
        return None;
    };
    if !got.is_finite() || !printed.is_finite() {
        return None;
    }
    let near = |g: f64| (g - printed).abs() <= want.half_ulp * 1.01 + 0.005 * printed.abs().max(g.abs());
    if near(got) {
        return Some((got, true, None));
    }
    if plain && want.has_units {
        for (f, name) in IMPLIED {
            if near(got * f) {
                return Some((got * f, true, Some(name.to_string())));
            }
        }
    }
    Some((got, false, None))
}

/// Quantity key: spaces dropped, subscripts in one spelling.
fn key(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '_').collect()
}

fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A left-hand side: a short name, not a number or a sentence.
fn is_name(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.chars().count() <= 16
        && t.split_whitespace().count() <= 2
        && t.chars().next().is_some_and(|c| !c.is_ascii_digit())
}

/// Parts of a printed line: split on ";" and on ", " where a new quantity
/// starts ("b = 3.000 in, d = 11.250 in"). "1,805" is a number.
fn parts(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for chunk in s.split(';') {
        let mut rest = chunk;
        loop {
            // ", " or a sentence end ". " where a new quantity starts.
            let cut = rest
                .match_indices(", ")
                .chain(rest.match_indices(". "))
                .map(|(i, _)| i)
                .filter(|&i| {
                    let after = &rest[i + 2..];
                    let segs: Vec<&str> = after.splitn(2, '=').collect();
                    segs.len() == 2 && is_name(segs[0])
                })
                .min();
            match cut {
                Some(i) => {
                    out.push(rest[..i].trim().to_string());
                    rest = &rest[i + 2..];
                }
                None => {
                    out.push(rest.trim().to_string());
                    break;
                }
            }
        }
    }
    out.retain(|p| !p.is_empty());
    out
}

/// "a = b = c" → ["a", "b", "c"]; a part may also start with "W: …".
fn segments(p: &str) -> Vec<&str> {
    let p = match p.split_once(": ") {
        Some((head, tail)) if is_name(head) && tail.contains('=') => tail,
        _ => p,
    };
    p.split('=').map(str::trim).collect()
}

/// Text before a comparison or a remark: "950 psi ≤ Fb′" → "950 psi".
fn head(s: &str) -> &str {
    let mut end = s.len();
    for pat in ["≤", "≥", "→", "<", ">", " at ", " for ", " per ", " (", " —", " acting", " by ", " from ", " on ", " each", " with "] {
        if let Some(i) = s.find(pat) {
            end = end.min(i);
        }
    }
    s[..end].trim()
}

/// A printed number with its unit (no arithmetic).
fn literal(s: &str) -> Option<Qty> {
    let t = head(s);
    let q = eval(t)?;
    (!q.computed).then_some(q)
}

/// An expression with at least one operation.
fn computed(s: &str) -> Option<Qty> {
    let q = eval(s).or_else(|| eval(head(s)))?;
    q.computed.then_some(q)
}

// ------------------------------------------------------------------ evaluator

#[derive(Debug, Clone, Copy, PartialEq)]
struct Dims {
    f: i8,
    l: i8,
}

impl Dims {
    const NONE: Dims = Dims { f: 0, l: 0 };
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Qty {
    /// Value in base units (lb, in).
    v: f64,
    dims: Dims,
    /// Base units per printed unit (for a literal).
    scale: f64,
    /// The number as printed (literal).
    shown: f64,
    /// Half a unit in the last printed digit (literal).
    half_ulp: f64,
    has_units: bool,
    computed: bool,
}

impl Qty {
    fn num(v: f64, half_ulp: f64) -> Qty {
        Qty {
            v,
            dims: Dims::NONE,
            scale: 1.0,
            shown: v,
            half_ulp,
            has_units: false,
            computed: false,
        }
    }
}

fn unit(name: &str) -> Option<(f64, Dims)> {
    let d = |f, l| Dims { f, l };
    Some(match name {
        "in" | "in." => (1.0, d(0, 1)),
        "ft" | "'" => (12.0, d(0, 1)),
        "lb" | "lbs" => (1.0, d(1, 0)),
        "kip" | "kips" | "k" => (1000.0, d(1, 0)),
        "psf" => (1.0 / 144.0, d(1, -2)),
        "psi" => (1.0, d(1, -2)),
        "ksi" => (1000.0, d(1, -2)),
        "ksf" => (1000.0 / 144.0, d(1, -2)),
        "pcf" => (1.0 / 1728.0, d(1, -3)),
        "plf" => (1.0 / 12.0, d(1, -1)),
        "klf" => (1000.0 / 12.0, d(1, -1)),
        "ft·lb" | "ft-lb" | "lb-ft" | "lb·ft" => (12.0, d(1, 1)),
        "kip-ft" | "ft-kip" | "k-ft" | "kip·ft" | "ft·kip" => (12000.0, d(1, 1)),
        "in-lb" | "lb-in" | "in·lb" | "lb·in" => (1.0, d(1, 1)),
        "kip-in" | "in-kip" | "kip·in" => (1000.0, d(1, 1)),
        "sf" => (144.0, d(0, 2)),
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64, f64),
    Word(String),
    Pow(i32),
    Op(char),
    Open,
    Close,
    Comma,
    Deg,
}

fn lex(s: &str) -> Option<Vec<Tok>> {
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < cs.len() {
        let c = cs[i];
        match c {
            c if c.is_whitespace() => i += 1,
            '0'..='9' | '.' if c != '.' || cs.get(i + 1).is_some_and(|d| d.is_ascii_digit()) => {
                let mut t = String::new();
                while i < cs.len() {
                    let d = cs[i];
                    if d.is_ascii_digit() || d == '.' {
                        t.push(d);
                        i += 1;
                    } else if d == ','
                        && cs.len() >= i + 4
                        && cs[i + 1..i + 4].iter().all(|x| x.is_ascii_digit())
                        && !cs.get(i + 4).is_some_and(|x| x.is_ascii_digit())
                        && !t.contains('.')
                    {
                        i += 1;
                    } else {
                        break;
                    }
                }
                let v: f64 = t.parse().ok()?;
                let decimals = t.split_once('.').map(|(_, f)| f.len()).unwrap_or(0) as i32;
                out.push(Tok::Num(v, 0.5 * 10f64.powi(-decimals)));
                // An exponent written as e: "1.2e3" is not printed by sheets.
            }
            '½' => {
                out.push(Tok::Num(0.5, 0.0));
                i += 1;
            }
            '⅓' => {
                out.push(Tok::Num(1.0 / 3.0, 0.0));
                i += 1;
            }
            '⅔' => {
                out.push(Tok::Num(2.0 / 3.0, 0.0));
                i += 1;
            }
            '¼' => {
                out.push(Tok::Num(0.25, 0.0));
                i += 1;
            }
            '¾' => {
                out.push(Tok::Num(0.75, 0.0));
                i += 1;
            }
            '²' => {
                out.push(Tok::Pow(2));
                i += 1;
            }
            '³' => {
                out.push(Tok::Pow(3));
                i += 1;
            }
            '⁴' => {
                out.push(Tok::Pow(4));
                i += 1;
            }
            '°' => {
                out.push(Tok::Deg);
                i += 1;
            }
            '+' | '×' | '*' | '/' | '^' | '√' => {
                out.push(Tok::Op(if c == '*' { '×' } else { c }));
                i += 1;
            }
            '·' => {
                out.push(Tok::Op('×'));
                i += 1;
            }
            '-' | '−' => {
                out.push(Tok::Op('-'));
                i += 1;
            }
            '(' | '[' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' | ']' => {
                out.push(Tok::Close);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '\'' => {
                out.push(Tok::Word("'".into()));
                i += 1;
            }
            c if c.is_alphabetic() => {
                let mut t = String::new();
                while i < cs.len() {
                    let d = cs[i];
                    let joins = matches!(d, '·' | '-')
                        && cs.get(i + 1).is_some_and(|x| x.is_alphabetic())
                        && !t.is_empty();
                    if d.is_alphabetic() || joins || (d == '.' && t == "in") {
                        // "ft·lb" and "lb-ft" are one unit; "in." too.
                        if joins {
                            let mut probe = t.clone();
                            probe.push(d);
                            let rest: String = cs[i + 1..].iter().take_while(|x| x.is_alphabetic()).collect();
                            probe.push_str(&rest);
                            if unit(&probe).is_none() {
                                break;
                            }
                        }
                        t.push(d);
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push(Tok::Word(t));
            }
            _ => return None,
        }
    }
    Some(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
    computed: bool,
    has_units: bool,
}

fn eval(s: &str) -> Option<Qty> {
    let t = lex(s)?;
    if t.is_empty() {
        return None;
    }
    let mut p = P {
        t,
        i: 0,
        computed: false,
        has_units: false,
    };
    let mut q = p.expr()?;
    if p.i != p.t.len() {
        return None;
    }
    q.computed = p.computed;
    q.has_units = p.has_units;
    Some(q)
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }

    fn expr(&mut self) -> Option<Qty> {
        let mut a = self.term()?;
        while let Some(Tok::Op(c @ ('+' | '-'))) = self.peek().cloned() {
            self.i += 1;
            let b = self.term()?;
            self.computed = true;
            // Adding a bare zero to a quantity keeps its unit.
            let dims = if a.dims == b.dims {
                a.dims
            } else if b.v == 0.0 && b.dims == Dims::NONE {
                a.dims
            } else if a.v == 0.0 && a.dims == Dims::NONE {
                b.dims
            } else {
                return None;
            };
            a = Qty {
                v: if c == '+' { a.v + b.v } else { a.v - b.v },
                dims,
                ..a
            };
        }
        Some(a)
    }

    fn term(&mut self) -> Option<Qty> {
        let mut a = self.jux()?;
        while let Some(Tok::Op(c @ ('×' | '/'))) = self.peek().cloned() {
            self.i += 1;
            let b = self.jux()?;
            a = if c == '×' { mul(a, b) } else { div(a, b)? };
            // A unit after "/" ("lb/ft") is not arithmetic.
            if !(c == '/' && b.has_units && b.v == b.scale) {
                self.computed = true;
            }
        }
        Some(a)
    }

    /// Juxtaposition: "6.0 ft", "0.5 (x)". Binds tighter than × and /.
    fn jux(&mut self) -> Option<Qty> {
        let mut a = self.power()?;
        loop {
            match self.peek() {
                Some(Tok::Num(..) | Tok::Open | Tok::Word(_)) | Some(Tok::Op('√')) => {
                    let unit_next = matches!(self.peek(), Some(Tok::Word(w)) if unit(w).is_some());
                    let b = self.power()?;
                    if !unit_next {
                        self.computed = true;
                    }
                    a = mul(a, b);
                }
                _ => return Some(a),
            }
        }
    }

    fn power(&mut self) -> Option<Qty> {
        let mut a = self.unary()?;
        loop {
            match self.peek().cloned() {
                Some(Tok::Pow(n)) => {
                    self.i += 1;
                    a = powi(a, n);
                    if !(a.has_units && a.v == a.scale) {
                        self.computed = true;
                    }
                }
                Some(Tok::Op('^')) => {
                    self.i += 1;
                    let e = self.unary()?;
                    if e.dims != Dims::NONE || a.dims != Dims::NONE {
                        return None;
                    }
                    a = Qty::num(a.v.powf(e.v), 0.0);
                    self.computed = true;
                }
                _ => return Some(a),
            }
        }
    }

    fn unary(&mut self) -> Option<Qty> {
        if let Some(Tok::Op('-')) = self.peek() {
            self.i += 1;
            let mut a = self.unary()?;
            a.v = -a.v;
            a.shown = -a.shown;
            return Some(a);
        }
        self.atom()
    }

    fn atom(&mut self) -> Option<Qty> {
        let tok = self.peek().cloned()?;
        self.i += 1;
        match tok {
            Tok::Num(v, h) => {
                if let Some(Tok::Deg) = self.peek() {
                    self.i += 1;
                    let mut q = Qty::num(v.to_radians(), 0.0);
                    q.shown = v;
                    return Some(q);
                }
                Some(Qty::num(v, h))
            }
            Tok::Open => {
                let q = self.expr()?;
                match self.peek() {
                    Some(Tok::Close) => {
                        self.i += 1;
                        Some(q)
                    }
                    _ => None,
                }
            }
            Tok::Op('√') => {
                let a = self.power_atom()?;
                self.computed = true;
                if a.dims.f % 2 != 0 || a.dims.l % 2 != 0 || a.v < 0.0 {
                    return None;
                }
                Some(Qty {
                    v: a.v.sqrt(),
                    dims: Dims { f: a.dims.f / 2, l: a.dims.l / 2 },
                    ..Qty::num(0.0, 0.0)
                })
            }
            Tok::Word(w) => {
                if let Some((scale, dims)) = unit(&w) {
                    self.has_units = true;
                    return Some(Qty {
                        v: scale,
                        dims,
                        scale,
                        shown: 1.0,
                        half_ulp: 0.0,
                        has_units: true,
                        computed: false,
                    });
                }
                let f = w.as_str();
                if !matches!(f, "sin" | "cos" | "tan" | "sqrt" | "max" | "min") {
                    return None;
                }
                // "tan²(x)": the power applies to the function's value.
                let mut pw = 1;
                if let Some(Tok::Pow(n)) = self.peek().cloned() {
                    self.i += 1;
                    pw = n;
                }
                self.computed = true;
                if matches!(f, "max" | "min") {
                    if self.peek() != Some(&Tok::Open) {
                        return None;
                    }
                    self.i += 1;
                    let mut vals = vec![self.expr()?];
                    while self.peek() == Some(&Tok::Comma) {
                        self.i += 1;
                        vals.push(self.expr()?);
                    }
                    if self.peek() != Some(&Tok::Close) {
                        return None;
                    }
                    self.i += 1;
                    let d = vals[0].dims;
                    if vals.iter().any(|q| q.dims != d) {
                        return None;
                    }
                    let pick = vals.into_iter().reduce(|a, b| {
                        if (f == "max") == (b.v > a.v) { b } else { a }
                    })?;
                    return Some(powi(pick, pw));
                }
                let a = self.power_atom()?;
                if a.dims != Dims::NONE {
                    return None;
                }
                let v = match f {
                    "sin" => a.v.sin(),
                    "cos" => a.v.cos(),
                    "tan" => a.v.tan(),
                    _ => {
                        if a.v < 0.0 {
                            return None;
                        }
                        a.v.sqrt()
                    }
                };
                Some(Qty::num(v.powi(pw), 0.0))
            }
            _ => None,
        }
    }

    /// The argument of √ or a function: one atom with its powers.
    fn power_atom(&mut self) -> Option<Qty> {
        let mut a = self.unary()?;
        while let Some(Tok::Pow(n)) = self.peek().cloned() {
            self.i += 1;
            a = powi(a, n);
        }
        Some(a)
    }
}

fn mul(a: Qty, b: Qty) -> Qty {
    Qty {
        v: a.v * b.v,
        dims: Dims { f: a.dims.f + b.dims.f, l: a.dims.l + b.dims.l },
        scale: a.scale * b.scale,
        shown: a.shown,
        half_ulp: a.half_ulp,
        has_units: a.has_units || b.has_units,
        computed: false,
    }
}

fn div(a: Qty, b: Qty) -> Option<Qty> {
    if b.v == 0.0 {
        return None;
    }
    Some(Qty {
        v: a.v / b.v,
        dims: Dims { f: a.dims.f - b.dims.f, l: a.dims.l - b.dims.l },
        scale: a.scale / b.scale,
        shown: a.shown,
        half_ulp: a.half_ulp,
        has_units: a.has_units || b.has_units,
        computed: false,
    })
}

fn powi(a: Qty, n: i32) -> Qty {
    Qty {
        v: a.v.powi(n),
        dims: Dims { f: a.dims.f * n as i8, l: a.dims.l * n as i8 },
        scale: a.scale.powi(n),
        ..a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(subst: &str, result: &str) -> Recheck {
        let r = recheck(subst, result);
        assert_eq!(r.len(), 1, "{subst} | {result}: {r:?}");
        r[0].clone()
    }

    #[test]
    fn substitution_is_checked_against_the_printed_result() {
        let r = only("pₛ = 0.364 × 110 × 9.50", "pₛ = 380 psf");
        assert!(r.agrees, "{r:?}");
        let r = only("Pₛ = ½ × 0.364 × 110 × 9.50²", "Pₛ = 1,805 lb/ft");
        assert!(r.agrees, "{r:?}");
        let r = only("pₛ = 0.364 × 110 × 9.50", "pₛ = 420 psf");
        assert!(!r.agrees);
        assert!((r.computed - 380.38).abs() < 0.01);
    }

    #[test]
    fn units_are_carried() {
        // Force per length from psf × ft, printed in plf.
        let r = only("W: 20.0 psf × 6.0 ft + 0 = 120.0 plf", "");
        assert!(r.agrees, "{r:?}");
        // ft × in gives in², printed in in².
        let r = recheck("Acv = 12.0 ft × 6.00 in", "Acv = 864 in²");
        assert!(r.iter().all(|x| x.agrees), "{r:?}");
        // A wrong unit conversion is caught.
        let r = recheck("Acv = 12.0 ft × 6.00 in", "Acv = 72 in²");
        assert!(r.iter().any(|x| !x.agrees), "{r:?}");
    }

    #[test]
    fn trig_roots_and_fractions() {
        assert!(only("Kₐ = tan²(45° − 30.0°/2)", "Kₐ = 0.333").agrees);
        assert!(only("K₀ = 1 − sin(30.0°)", "K₀ = 0.500").agrees);
        assert!(only("H′ = 12.00 + 8.50 × tan 0.0° + 0.92", "H′ = 12.917 ft").agrees);
        assert!(only("K = 40.0 pcf / 110 pcf", "K = 0.364").agrees);
        assert!(only("x = √(4000) × 2", "x = 126.5").agrees);
    }

    #[test]
    fn words_and_symbols_are_left_alone() {
        assert!(recheck("D = 7×15 + 14×15 + 100 wall + 8.2 self", "D 423 plf").is_empty());
        assert!(recheck("φV_c = 0.75 × 2λ√f'c b_w d", "19911 lb").is_empty());
        assert!(recheck("b = 3.000 in, d = 11.250 in", "A = 33.75 in²").is_empty());
    }

    #[test]
    fn implied_unit_changes_are_named() {
        let r = only("M_cr = 375.0 × 512 / 4.00", "M_cr = 4.00 kip-ft/ft");
        assert!(r.agrees && r.note.as_deref() == Some("lb·in → kip·ft"), "{r:?}");
        let r = only("λ_s = √(2/(1 + 6.25/10))", "λ_s = 1.000");
        assert!(!r.agrees);
        assert!(only("λ_s = min(√(2/(1 + 6.25/10)), 1)", "λ_s = 1.000").agrees);
    }

    #[test]
    fn sentences_split_where_a_quantity_starts() {
        let r = recheck(
            "hw/ℓw = 2.00 ≥ 2. δu/hw = 0.0100. c limit = 240.0 / (600 × 1.5 × 0.0100) = 26.67 in. c = 24.62 in (deeper)",
            "c = 24.62 in < 26.67 in",
        );
        assert!(r.len() == 1 && r[0].agrees, "{r:?}");
    }

    #[test]
    fn lists_split_on_new_quantities_only() {
        assert_eq!(parts("b = 3.000 in, d = 11.250 in"), vec!["b = 3.000 in", "d = 11.250 in"]);
        assert_eq!(parts("P = 1,805 lb; q = 3"), vec!["P = 1,805 lb", "q = 3"]);
    }
}
