//! Quantities with units: what an engineer types into a number box.
//!
//! [`read`] takes the text of an EngineerInput and gives the number in the
//! field's unit. It is the same formula language as the code library and
//! the page computes ([`crate::parse`]), with numbers that may carry a
//! unit: `12ft*15psf` is 180 plf, `0.7*pg` is a pressure when `pg` is one.
//!
//! # Feet and inches
//!
//! **Minus is always minus.** Feet and inches join by sitting next to each
//! other, spaced or compact: `8' 6"`, `8'6"` and `8 ft 6 in` are all
//! 8.5 ft, and `3' 4 5/16"` is one length. `8'-6"` is 8 ft minus 6 in,
//! 7.5 ft. A whole number and a fraction side by side are one number
//! (`4 5/16`), and a fraction written straight against a unit is that many
//! of the unit (`1/2"` is half an inch). aj decided this on 2026-12-21 so
//! every expression reads the same way; [`explain`] shows how a text was
//! read, for the solver bubble under the box.
//!
//! # Bare numbers
//!
//! A result with no unit at all is taken to be in the field's unit, so
//! `2*9.25 + 1.5` in an inch field is 20 in. Mixing a bare number with a
//! unit in a sum is refused (`10ft + 6` names neither feet nor inches).

use std::fmt;

use crate::{Expr, Func, Op};

/// Powers of length, mass, time and angle. Force is mass × length / time².
/// Angle is kept apart so degrees never pass for a plain number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Dims {
    pub length: i8,
    pub mass: i8,
    pub time: i8,
    pub angle: i8,
}

impl Dims {
    pub const NONE: Dims = Dims { length: 0, mass: 0, time: 0, angle: 0 };
    pub const LENGTH: Dims = Dims { length: 1, mass: 0, time: 0, angle: 0 };
    pub const FORCE: Dims = Dims { length: 1, mass: 1, time: -2, angle: 0 };
    pub const PRESSURE: Dims = Dims { length: -1, mass: 1, time: -2, angle: 0 };
    pub const PER_LENGTH: Dims = Dims { length: 0, mass: 1, time: -2, angle: 0 };
    pub const WEIGHT_DENSITY: Dims = Dims { length: -2, mass: 1, time: -2, angle: 0 };
    pub const ACCEL: Dims = Dims { length: 1, mass: 0, time: -2, angle: 0 };
    pub const ANGLE: Dims = Dims { length: 0, mass: 0, time: 0, angle: 1 };
    pub const MOMENT: Dims = Dims { length: 2, mass: 1, time: -2, angle: 0 };

    pub fn is_none(self) -> bool {
        self == Self::NONE
    }

    fn combine(self, o: Dims, sign: i8) -> Result<Dims, String> {
        let f = |a: i8, b: i8| a.checked_add(sign * b).ok_or_else(|| "units too large".to_string());
        Ok(Dims {
            length: f(self.length, o.length)?,
            mass: f(self.mass, o.mass)?,
            time: f(self.time, o.time)?,
            angle: f(self.angle, o.angle)?,
        })
    }

    fn scale(self, n: i32) -> Result<Dims, String> {
        let f = |a: i8| {
            i8::try_from(a as i32 * n).map_err(|_| "units too large".to_string())
        };
        Ok(Dims { length: f(self.length)?, mass: f(self.mass)?, time: f(self.time)?, angle: f(self.angle)? })
    }

    /// What kind of quantity this is, in words, for messages.
    pub fn label(self) -> String {
        let named = [
            (Dims::NONE, "a plain number"),
            (Dims::LENGTH, "a length"),
            (Dims::FORCE, "a force"),
            (Dims::PRESSURE, "a pressure"),
            (Dims::PER_LENGTH, "a force per length"),
            (Dims::WEIGHT_DENSITY, "a weight density"),
            (Dims::ACCEL, "an acceleration"),
            (Dims::ANGLE, "an angle"),
            (Dims { length: 2, ..Dims::NONE }, "an area"),
            (Dims { length: 3, ..Dims::NONE }, "a volume"),
            (Dims::MOMENT, "a moment"),
            (Dims { length: 4, ..Dims::NONE }, "a moment of inertia"),
            (Dims { length: 3, mass: 1, time: -2, angle: 0 }, "a stiffness EI"),
            (Dims { length: 1, mass: 0, time: -1, angle: 0 }, "a speed"),
            (Dims { time: 1, ..Dims::NONE }, "a time"),
        ];
        if let Some((_, n)) = named.iter().find(|(d, _)| *d == self) {
            return (*n).to_string();
        }
        let mut parts = Vec::new();
        for (name, e) in [("length", self.length), ("mass", self.mass), ("time", self.time), ("angle", self.angle)] {
            match e {
                0 => {}
                1 => parts.push(name.to_string()),
                n => parts.push(format!("{name}^{n}")),
            }
        }
        parts.join("·")
    }
}

/// One unit: its SI size and what it measures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    /// Canonical name, as printed (`ft`, `in`, `psf`).
    pub name: &'static str,
    /// SI value of one of this unit (metres, newtons, radians).
    pub si: f64,
    pub dims: Dims,
}

const FOOT: f64 = 0.3048;
const INCH: f64 = 0.0254;
const LBF: f64 = 4.448_221_615_260_5;
const G0: f64 = 9.806_65;

/// The units a number may carry. Words are matched without case.
pub fn unit(word: &str) -> Option<Unit> {
    let u = |name, si, dims| Some(Unit { name, si, dims });
    match word.to_ascii_lowercase().as_str() {
        "ft" | "feet" | "foot" | "'" => u("ft", FOOT, Dims::LENGTH),
        "in" | "inch" | "inches" | "\"" => u("in", INCH, Dims::LENGTH),
        "mm" => u("mm", 0.001, Dims::LENGTH),
        "cm" => u("cm", 0.01, Dims::LENGTH),
        "m" => u("m", 1.0, Dims::LENGTH),
        "lb" | "lbs" => u("lb", LBF, Dims::FORCE),
        "kip" | "kips" => u("kip", 1000.0 * LBF, Dims::FORCE),
        "psf" => u("psf", LBF / (FOOT * FOOT), Dims::PRESSURE),
        "ksf" => u("ksf", 1000.0 * LBF / (FOOT * FOOT), Dims::PRESSURE),
        "psi" => u("psi", LBF / (INCH * INCH), Dims::PRESSURE),
        "ksi" => u("ksi", 1000.0 * LBF / (INCH * INCH), Dims::PRESSURE),
        "plf" => u("plf", LBF / FOOT, Dims::PER_LENGTH),
        "klf" => u("klf", 1000.0 * LBF / FOOT, Dims::PER_LENGTH),
        "pcf" => u("pcf", LBF / (FOOT * FOOT * FOOT), Dims::WEIGHT_DENSITY),
        "g" => u("g", G0, Dims::ACCEL),
        "deg" => u("deg", std::f64::consts::PI / 180.0, Dims::ANGLE),
        "rad" => u("rad", 1.0, Dims::ANGLE),
        _ => None,
    }
}

/// Every unit SES prints on a page: [`unit`], and the ones made of other
/// units (`in²`, `kip-ft`, `lb/in`), in any of the ways pages spell them
/// (`in2`, `kip·ft`, `ft-lb`).
///
/// It is apart from [`unit`] because a number box whose unit [`unit`] does
/// not know reads plain numbers ([`read`]), and expressions people have
/// already saved in those boxes lean on that. A formula that must have its
/// units right (a program's) asks here.
pub fn measure(word: &str) -> Option<Unit> {
    if let Some(u) = unit(word) {
        return Some(u);
    }
    let plain: String = word
        .trim()
        .chars()
        .map(|c| match c {
            '\u{b7}' | '\u{22c5}' => '-',
            '²' => '2',
            '³' => '3',
            '⁴' => '4',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    let u = |name, si, dims| Some(Unit { name, si, dims });
    let len = |n: i8| Dims { length: n, ..Dims::NONE };
    let speed = Dims { length: 1, time: -1, ..Dims::NONE };
    let time = Dims { time: 1, ..Dims::NONE };
    let ei = Dims { length: 3, mass: 1, time: -2, angle: 0 };
    let kip = 1000.0 * LBF;
    match plain.as_str() {
        "in2" => u("in²", INCH.powi(2), len(2)),
        "ft2" => u("ft²", FOOT.powi(2), len(2)),
        "mm2" => u("mm²", 1e-6, len(2)),
        "m2" => u("m²", 1.0, len(2)),
        "in3" => u("in³", INCH.powi(3), len(3)),
        "ft3" => u("ft³", FOOT.powi(3), len(3)),
        "mm3" => u("mm³", 1e-9, len(3)),
        "m3" => u("m³", 1.0, len(3)),
        "in4" => u("in⁴", INCH.powi(4), len(4)),
        "mm4" => u("mm⁴", 1e-12, len(4)),
        "m4" => u("m⁴", 1.0, len(4)),
        // An area per length, such as steel in a foot of wall, is a length;
        // the pair of units still has a size of its own.
        "in2/in" => u("in²/in", INCH, len(1)),
        "in2/ft" => u("in²/ft", INCH.powi(2) / FOOT, len(1)),
        "lb-in" | "in-lb" => u("lb-in", LBF * INCH, Dims::MOMENT),
        "lb-ft" | "ft-lb" => u("lb-ft", LBF * FOOT, Dims::MOMENT),
        "kip-in" | "in-kip" | "k-in" => u("kip-in", kip * INCH, Dims::MOMENT),
        "kip-ft" | "ft-kip" | "k-ft" => u("kip-ft", kip * FOOT, Dims::MOMENT),
        "lb-in2" => u("lb-in²", LBF * INCH.powi(2), ei),
        "kip-in2" | "k-in2" => u("kip-in²", kip * INCH.powi(2), ei),
        "lb/in" => u("lb/in", LBF / INCH, Dims::PER_LENGTH),
        "lb/ft" => u("plf", LBF / FOOT, Dims::PER_LENGTH),
        "kips/in" | "kip/in" | "k/in" => u("kips/in", kip / INCH, Dims::PER_LENGTH),
        "kips/ft" | "kip/ft" | "k/ft" => u("klf", kip / FOOT, Dims::PER_LENGTH),
        "kn" => u("kN", 1e3, Dims::FORCE),
        "kn/m" => u("kN/m", 1e3, Dims::PER_LENGTH),
        "kpa" => u("kPa", 1e3, Dims::PRESSURE),
        "mpa" => u("MPa", 1e6, Dims::PRESSURE),
        "kn/m3" => u("kN/m³", 1e3, Dims::WEIGHT_DENSITY),
        "kn-m" => u("kN·m", 1e3, Dims::MOMENT),
        "kn-m2" => u("kN·m²", 1e3, ei),
        "mph" => u("mph", 0.447_04, speed),
        "m/s" => u("m/s", 1.0, speed),
        "in/h" => u("in/h", INCH / 3600.0, speed),
        "mm/h" => u("mm/h", 0.001 / 3600.0, speed),
        "s" => u("s", 1.0, time),
        "h" => u("h", 3600.0, time),
        _ => None,
    }
}

/// A number with units, held in SI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Qty {
    pub si: f64,
    pub dims: Dims,
}

impl Qty {
    pub fn plain(v: f64) -> Qty {
        Qty { si: v, dims: Dims::NONE }
    }

    pub fn of(n: f64, u: Unit) -> Qty {
        Qty { si: n * u.si, dims: u.dims }
    }

    /// The number in `unit` (empty = a plain number). A plain result is
    /// taken to be in the field unit already.
    pub fn in_unit(self, field: &str) -> Result<f64, String> {
        let field = field.trim();
        if field.is_empty() {
            if !self.dims.is_none() {
                return Err(format!("needs a plain number, got {}", self.dims.label()));
            }
            return Ok(self.si);
        }
        let u = unit(field).ok_or_else(|| format!("Unknown field unit '{field}'"))?;
        if self.dims.is_none() {
            return Ok(self.si);
        }
        if self.dims != u.dims {
            return Err(format!("needs {}, got {}", u.dims.label(), self.dims.label()));
        }
        Ok(self.si / u.si)
    }

    fn same(self, o: Qty, what: &str) -> Result<Dims, String> {
        if self.dims != o.dims {
            return Err(format!("cannot {what} {} and {}", self.dims.label(), o.dims.label()));
        }
        Ok(self.dims)
    }

    fn need_plain(self, what: &str) -> Result<f64, String> {
        if !self.dims.is_none() {
            return Err(format!("{what} needs a plain number, got {}", self.dims.label()));
        }
        Ok(self.si)
    }
}

/// Where a quantity formula reads its names from.
pub trait QtyValues {
    fn qty(&self, name: &str) -> Option<Qty>;
}

impl<F: Fn(&str) -> Option<Qty>> QtyValues for F {
    fn qty(&self, name: &str) -> Option<Qty> {
        self(name)
    }
}

/// No names at all: a plain calculator.
pub struct NoNames;

impl QtyValues for NoNames {
    fn qty(&self, _: &str) -> Option<Qty> {
        None
    }
}

impl Expr {
    /// Evaluate with units. A missing name is an error naming it.
    pub fn eval_qty<V: QtyValues + ?Sized>(&self, vars: &V) -> Result<Qty, String> {
        Ok(match self {
            Expr::Num(n) => Qty::plain(*n),
            Expr::Qty(n, u) => Qty::of(*n, measure(u).ok_or_else(|| format!("unknown unit `{u}`"))?),
            Expr::Var(v) => match vars.qty(v) {
                Some(q) => q,
                None if v == "pi" => Qty::plain(std::f64::consts::PI),
                None => return Err(format!("no value for `{v}`")),
            },
            Expr::Neg(e) => {
                let q = e.eval_qty(vars)?;
                Qty { si: -q.si, dims: q.dims }
            }
            Expr::Bin(op, a, b) => {
                let (a, b) = (a.eval_qty(vars)?, b.eval_qty(vars)?);
                let t = |c: bool| Qty::plain(if c { 1.0 } else { 0.0 });
                match op {
                    Op::Add => Qty { si: a.si + b.si, dims: a.same(b, "add")? },
                    Op::Sub => Qty { si: a.si - b.si, dims: a.same(b, "subtract")? },
                    Op::Mul => Qty { si: a.si * b.si, dims: a.dims.combine(b.dims, 1)? },
                    Op::Div => {
                        if b.si == 0.0 {
                            return Err("division by zero".into());
                        }
                        Qty { si: a.si / b.si, dims: a.dims.combine(b.dims, -1)? }
                    }
                    Op::Pow => {
                        let n = b.need_plain("a power")?;
                        if a.dims.is_none() {
                            Qty::plain(a.si.powf(n))
                        } else {
                            if n.fract() != 0.0 || n.abs() > 16.0 {
                                return Err("a quantity with units takes only a whole power".into());
                            }
                            Qty { si: a.si.powi(n as i32), dims: a.dims.scale(n as i32)? }
                        }
                    }
                    Op::Lt => { a.same(b, "compare")?; t(a.si < b.si) }
                    Op::Le => { a.same(b, "compare")?; t(a.si <= b.si) }
                    Op::Gt => { a.same(b, "compare")?; t(a.si > b.si) }
                    Op::Ge => { a.same(b, "compare")?; t(a.si >= b.si) }
                }
            }
            Expr::Call(f, args) => {
                let n = args.len();
                match f {
                    Func::If => {
                        if n != 3 {
                            return Err(format!("if takes 3 values, got {n}"));
                        }
                        let c = args[0].eval_qty(vars)?.need_plain("if's condition")?;
                        if c != 0.0 { args[1].eval_qty(vars)? } else { args[2].eval_qty(vars)? }
                    }
                    Func::Min | Func::Max => {
                        let mut acc = args[0].eval_qty(vars)?;
                        for a in &args[1..] {
                            let v = a.eval_qty(vars)?;
                            acc.same(v, f.name())?;
                            let take = if *f == Func::Min { v.si < acc.si } else { v.si > acc.si };
                            if take {
                                acc = v;
                            }
                        }
                        acc
                    }
                    one => {
                        if n != 1 {
                            return Err(format!("{} takes one value, got {n}", one.name()));
                        }
                        let x = args[0].eval_qty(vars)?;
                        match one {
                            Func::Abs => Qty { si: x.si.abs(), dims: x.dims },
                            Func::Sqrt => {
                                if x.si < 0.0 {
                                    return Err("square root of a negative number".into());
                                }
                                let d = x.dims;
                                if [d.length, d.mass, d.time, d.angle].iter().any(|e| e % 2 != 0) {
                                    return Err(format!("cannot take the square root of {}", d.label()));
                                }
                                let h = |e: i8| e / 2;
                                Qty { si: x.si.sqrt(), dims: Dims { length: h(d.length), mass: h(d.mass), time: h(d.time), angle: h(d.angle) } }
                            }
                            Func::Sin | Func::Cos | Func::Tan => {
                                if !(x.dims.is_none() || x.dims == Dims::ANGLE) {
                                    return Err(format!("{} needs an angle, got {}", one.name(), x.dims.label()));
                                }
                                Qty::plain(one.one(x.si))
                            }
                            // Rounding, logs and the rest act on plain numbers:
                            // `round(8.5ft)` would round metres.
                            _ => Qty::plain(one.one(x.need_plain(one.name())?)),
                        }
                    }
                }
            }
        })
    }
}

impl Expr {
    /// What this formula gives, from what its names measure, without any
    /// numbers. Every branch is looked at, so a wrong unit in the side of an
    /// `if` that today's numbers never take is still found. A name `of` does
    /// not know is an error naming it.
    pub fn dims(&self, of: &dyn Fn(&str) -> Option<Dims>) -> Result<Dims, String> {
        let same = |a: Dims, b: Dims, what: &str| {
            if a == b { Ok(a) } else { Err(format!("cannot {what} {} and {}", a.label(), b.label())) }
        };
        let plain = |d: Dims, what: &str| {
            if d.is_none() { Ok(d) } else { Err(format!("{what} needs a plain number, got {}", d.label())) }
        };
        match self {
            Expr::Num(_) => Ok(Dims::NONE),
            Expr::Qty(_, u) => Ok(measure(u).ok_or_else(|| format!("unknown unit `{u}`"))?.dims),
            Expr::Var(v) => match of(v) {
                Some(d) => Ok(d),
                None if v == "pi" => Ok(Dims::NONE),
                None => Err(format!("no value for `{v}`")),
            },
            Expr::Neg(e) => e.dims(of),
            Expr::Bin(op, a, b) => {
                let (da, db) = (a.dims(of)?, b.dims(of)?);
                match op {
                    Op::Add => same(da, db, "add"),
                    Op::Sub => same(da, db, "subtract"),
                    Op::Mul => da.combine(db, 1),
                    Op::Div => da.combine(db, -1),
                    Op::Pow => {
                        plain(db, "a power")?;
                        if da.is_none() {
                            return Ok(da);
                        }
                        // The unit of `d^n` depends on n, so n must be written out.
                        match b.eval_qty(&NoNames) {
                            Ok(n) if n.si.fract() == 0.0 && n.si.abs() <= 16.0 => da.scale(n.si as i32),
                            _ => Err("a quantity with units takes only a whole power, written as a number".into()),
                        }
                    }
                    Op::Lt | Op::Le | Op::Gt | Op::Ge => same(da, db, "compare").map(|_| Dims::NONE),
                }
            }
            Expr::Call(f, args) => {
                let ds = args.iter().map(|a| a.dims(of)).collect::<Result<Vec<_>, _>>()?;
                let one = || match ds.as_slice() {
                    [d] => Ok(*d),
                    _ => Err(format!("{} takes one value, got {}", f.name(), ds.len())),
                };
                match f {
                    Func::If => match ds.as_slice() {
                        [c, a, b] => {
                            plain(*c, "if's condition")?;
                            if a == b {
                                Ok(*a)
                            } else {
                                Err(format!("the two sides of an if must match: {} and {}", a.label(), b.label()))
                            }
                        }
                        _ => Err(format!("if takes 3 values, got {}", ds.len())),
                    },
                    Func::Min | Func::Max => {
                        let first = *ds.first().ok_or_else(|| format!("{} needs a value", f.name()))?;
                        ds[1..].iter().try_fold(first, |a, b| same(a, *b, f.name()))
                    }
                    Func::Abs => one(),
                    Func::Sqrt => {
                        let d = one()?;
                        if [d.length, d.mass, d.time, d.angle].iter().any(|e| e % 2 != 0) {
                            return Err(format!("cannot take the square root of {}", d.label()));
                        }
                        Ok(Dims { length: d.length / 2, mass: d.mass / 2, time: d.time / 2, angle: d.angle / 2 })
                    }
                    Func::Sin | Func::Cos | Func::Tan => {
                        let d = one()?;
                        if d.is_none() || d == Dims::ANGLE {
                            Ok(Dims::NONE)
                        } else {
                            Err(format!("{} needs an angle, got {}", f.name(), d.label()))
                        }
                    }
                    _ => plain(one()?, f.name()),
                }
            }
        }
    }
}

/// Parse a formula whose numbers may carry units (`12ft*15psf`, `8' 6"`).
/// Plain [`crate::parse`] never reads units, so code library formulas are
/// unchanged.
pub fn parse_qty(src: &str) -> Result<Expr, String> {
    crate::parse_with(src, true)
}

/// Field unit for a roof slope stored as rise per 12 of run. A slope is a
/// ratio: the field takes `6:12`, `3:4`, `6` (rise in 12), or an angle.
pub const SLOPE_UNIT: &str = ":12";

/// Read `src` as a number in `field_unit`, with `vars` for any names.
/// The result must be finite.
pub fn read<V: QtyValues + ?Sized>(src: &str, field_unit: &str, vars: &V) -> Result<f64, String> {
    let src = src.trim();
    if src.is_empty() {
        return Err("Enter a number or expression".into());
    }
    if field_unit.trim() == SLOPE_UNIT {
        return read_slope(src, vars);
    }
    let q = parse_qty(src)?.eval_qty(vars)?;
    if !q.si.is_finite() {
        return Err("not a finite number".into());
    }
    q.in_unit(field_unit)
}

fn read_slope<V: QtyValues + ?Sized>(src: &str, vars: &V) -> Result<f64, String> {
    let (rise, run) = match src.split_once(':') {
        Some((a, b)) => (a, Some(b)),
        None => (src, None),
    };
    let rise = parse_qty(rise)?.eval_qty(vars)?;
    let v = match run {
        Some(run) => {
            let run = parse_qty(run)?.eval_qty(vars)?;
            if rise.dims != run.dims {
                return Err("rise and run need the same units".into());
            }
            if run.si == 0.0 {
                return Err("run cannot be zero".into());
            }
            12.0 * rise.si / run.si
        }
        None if rise.dims == Dims::ANGLE => {
            if !(0.0..std::f64::consts::FRAC_PI_2).contains(&rise.si) {
                return Err("angle must be from 0 to under 90 deg".into());
            }
            12.0 * rise.si.tan()
        }
        None if rise.dims.is_none() => rise.si,
        None => return Err("enter a slope like 6:12, 6 (rise in 12), or an angle like 30deg".into()),
    };
    if !v.is_finite() || v < 0.0 {
        return Err("slope must be zero or more".into());
    }
    Ok(v)
}

/// How a text was read, in words, for the solver bubble: `8 ft − 6 in`.
/// `None` when it does not parse.
pub fn explain(src: &str) -> Option<String> {
    parse_qty(src).ok().map(|e| Spoken(&e).to_string())
}

/// Prints a quantity formula the way it is read aloud: units as words,
/// a real minus sign.
struct Spoken<'a>(&'a Expr);

impl fmt::Display for Spoken<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.0.to_string();
        f.write_str(&s.replace(" - ", " \u{2212} "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(src: &str, unit: &str) -> f64 {
        read(src, unit, &NoNames).unwrap_or_else(|e| panic!("{src}: {e}"))
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn minus_is_always_minus() {
        assert!(close(r("8' 6\"", "ft"), 8.5));
        assert!(close(r("8'6\"", "ft"), 8.5));
        assert!(close(r("8'6", "ft"), 8.5));
        assert!(close(r("8 ft 6 in", "ft"), 8.5));
        assert!(close(r("8'-6\"", "ft"), 7.5));
        assert!(close(r("8' - 6\"", "ft"), 7.5));
        assert!(close(r("10' - 2\"", "ft"), 9.0 + 10.0 / 12.0));
        // Joined feet-inch is one length inside a product.
        assert!(close(r("2*8'6\"", "ft"), 17.0));
    }

    #[test]
    fn fractions_of_an_inch() {
        assert!(close(r("3' 4 5/16\"", "in"), 40.3125));
        assert!(close(r("40 5/16", "in"), 40.3125));
        assert!(close(r("1/2\"", "in"), 0.5));
        assert!(close(r("4 1/2 in", "in"), 4.5));
        // A plain fraction with no unit is still division.
        assert!(close(r("5/16", "in"), 0.3125));
    }

    #[test]
    fn the_old_input_box_still_reads_the_same() {
        for src in ["25", "25'", "25 ft", "300 in", "20' + 60in"] {
            assert!(close(r(src, "ft"), 25.0), "{src}");
        }
        assert!(close(r("2.5 kip", "lb"), 2500.0));
        assert!(close(r("1200 lbs", "lb"), 1200.0));
        assert!(close(r("10ft+6in", "ft"), 10.5));
        assert!(close(r("10'+6\"", "ft"), 10.5));
        assert!(close(r("12 in", "ft"), 1.0));
        assert!((r("1psi", "psf") - 144.0).abs() < 1e-6);
        assert!((r("12ft*15psf", "plf") - 180.0).abs() < 1e-6);
        assert!((r("12 ft * 15 psf", "plf") - 180.0).abs() < 1e-6);
        assert!(close(r("2*9.25 + 1.5", "in"), 20.0));
        assert!(close(r("0.2g", "g"), 0.2));
        assert!(close(r("0.15", "g"), 0.15));
        assert!(close(r("2^3^2", ""), 512.0));
        assert!(close(r("sqrt(9)", ""), 3.0));
        assert!(close(r("1e3", ""), 1000.0));
        assert!(close(r(".5", ""), 0.5));
    }

    #[test]
    fn wrong_units_are_refused_with_both_named() {
        let e = read("12ft", "psf", &NoNames).unwrap_err();
        assert!(e.contains("a pressure") && e.contains("a length"), "{e}");
        assert!(read("12ft*15psf", "ft", &NoNames).is_err());
        assert!(read("10ft+5psf", "ft", &NoNames).is_err());
        assert!(read("10ft + 6", "ft", &NoNames).is_err());
        assert!(read("0.2g", "ft", &NoNames).is_err());
        for bad in ["", "2*", "ft", "1/0", "sqrt(-1)", "unknown(1)", "2+3)", "round(8.5ft)"] {
            assert!(read(bad, "ft", &NoNames).is_err(), "{bad}");
        }
    }

    #[test]
    fn slopes() {
        assert!(close(r("6:12", SLOPE_UNIT), 6.0));
        assert!(close(r("6", SLOPE_UNIT), 6.0));
        assert!(close(r("3:4", SLOPE_UNIT), 9.0));
        assert!(close(r("6in:1ft", SLOPE_UNIT), 6.0));
        assert!(close(r("45deg", SLOPE_UNIT), 12.0));
        assert!(close(r("1.5 : 12", SLOPE_UNIT), 1.5));
        assert!(read("6in:12", SLOPE_UNIT, &NoNames).is_err());
        assert!(read("6:0", SLOPE_UNIT, &NoNames).is_err());
        assert!(read("6ft", SLOPE_UNIT, &NoNames).is_err());
    }

    #[test]
    fn names_bring_their_units() {
        let vars = |n: &str| match n {
            "L" => Some(Qty::of(8.5, unit("ft").unwrap())),
            "pg" => Some(Qty::of(25.0, unit("psf").unwrap())),
            "plies" => Some(Qty::plain(3.0)),
            _ => None,
        };
        assert!(close(read("L/2 + 3\"", "ft", &vars).unwrap(), 4.5));
        assert!(close(read("0.7*pg", "psf", &vars).unwrap(), 17.5));
        assert!(close(read("max(1.5\", L/360)", "in", &vars).unwrap(), 1.5));
        assert!(close(read("if(plies >= 3, 1.15, 1.0)", "", &vars).unwrap(), 1.15));
        assert!(read("L + pg", "ft", &vars).is_err());
        assert!(read("Lspan/2", "ft", &vars).unwrap_err().contains("Lspan"));
    }

    #[test]
    fn units_made_of_units() {
        for (word, name, dims) in [
            ("in2", "in²", "an area"),
            ("in³", "in³", "a volume"),
            ("in⁴", "in⁴", "a moment of inertia"),
            ("kip·ft", "kip-ft", "a moment"),
            ("ft-lb", "lb-ft", "a moment"),
            ("lb/in", "lb/in", "a force per length"),
            ("mph", "mph", "a speed"),
            ("psi", "psi", "a pressure"),
        ] {
            let u = measure(word).unwrap_or_else(|| panic!("{word}"));
            assert_eq!((u.name, u.dims.label().as_str()), (name, dims), "{word}");
            assert_eq!(measure(u.name), Some(u), "{word}: its own name reads back");
        }
        assert!(measure("furlong").is_none());
        // Typed in a formula, and printed back.
        for s in ["12 in²", "3 kip-ft + 2 lb-in", "4 ft2/2", "5 kip·ft"] {
            let e = parse_qty(s).unwrap_or_else(|e| panic!("{s}: {e}"));
            assert_eq!(parse_qty(&e.to_string()).unwrap(), e, "{s} -> {e}");
        }
        let q = parse_qty("12 kip-ft / 2 ft").unwrap().eval_qty(&NoNames).unwrap();
        assert!(close(q.in_unit("kip").unwrap(), 6.0));
        // Feet less inches is still feet less inches.
        assert!(close(r("8ft-6in", "ft"), 7.5));
        // A box in a unit of units reads as it always has.
        assert!(read("3", "in²", &NoNames).unwrap_err().starts_with("Unknown field unit"));
    }

    #[test]
    fn what_a_formula_measures_is_known_without_numbers() {
        let of = |n: &str| {
            Some(match n {
                "M" => Dims::MOMENT,
                "S" => measure("in³").unwrap().dims,
                "L" => Dims::LENGTH,
                "fc" => Dims::PRESSURE,
                "n" => Dims::NONE,
                _ => return None,
            })
        };
        let d = |s: &str| parse_qty(s).unwrap().dims(&of);
        assert_eq!(d("M/S").unwrap(), Dims::PRESSURE);
        assert_eq!(d("sqrt(L^2 + (3 ft)^2)").unwrap(), Dims::LENGTH);
        assert_eq!(d("if(n > 2, M/S, 0 psi)").unwrap(), Dims::PRESSURE);
        assert_eq!(d("sin(30 deg)*n").unwrap(), Dims::NONE);
        for (src, why) in [
            ("M + S", "cannot add a moment and a volume"),
            ("if(n > 2, M/S, L)", "two sides of an if"),
            ("7.5*sqrt(fc)", "square root of a pressure"),
            ("L^n", "written as a number"),
            ("max(0, L)", "cannot max"),
            ("Q*2", "no value for `Q`"),
        ] {
            let e = d(src).unwrap_err();
            assert!(e.contains(why), "{src}: {e}");
        }
    }

    #[test]
    fn explain_shows_the_reading() {
        assert_eq!(explain("8'-6\"").unwrap(), "8 ft \u{2212} 6 in");
        assert_eq!(explain("8'6\"").unwrap(), "8 ft + 6 in");
        assert_eq!(explain("12ft*15psf").unwrap(), "12 ft*15 psf");
        assert!(explain("2*").is_none());
    }

    #[test]
    fn plain_parse_never_reads_units() {
        // Code library formulas keep names that look like units.
        assert!(crate::parse("2 in").is_err());
        assert_eq!(crate::parse("m*g").unwrap().names().len(), 2);
        // A quantity formula prints and parses back to itself.
        for s in ["8'6\"", "2*(8' + 6\")", "12ft*15psf", "L/2 + 3\"", "1/2\"", "3' 4 5/16\""] {
            let e = parse_qty(s).unwrap();
            assert_eq!(parse_qty(&e.to_string()).unwrap(), e, "{s} -> {e}");
        }
    }
}
