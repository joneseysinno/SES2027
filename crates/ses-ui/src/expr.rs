//! Math expressions for engineer inputs, with optional US customary units.
//! The field stores a plain number in its assigned display unit.

/// Format a number the way idle engineer fields show it: up to three decimals,
/// trailing zeros and a trailing point removed.
pub fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return String::new();
    }
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Evaluate a user expression into a finite number in `field_unit`, or an error.
///
/// Bare numbers are treated as already in the field unit. Unit literals convert
/// and combine with dimensional arithmetic (`12ft*15psf` → 180 on a `plf` field).
pub fn evaluate(src: &str, field_unit: &str) -> Result<f64, String> {
    let src = src.trim();
    if src.is_empty() {
        return Err("Enter a number or expression".into());
    }
    if field_unit.trim() == SLOPE_UNIT {
        return evaluate_slope(src);
    }
    let mut p = Parser {
        bytes: src.as_bytes(),
        i: 0,
    };
    let q = p.parse_expr()?;
    p.skip_ws();
    if p.i < p.bytes.len() {
        return Err("Unexpected characters after expression".into());
    }
    if !q.si.is_finite() {
        return Err("Result is not a finite number".into());
    }
    q.in_unit(field_unit)
}

/// Field unit for a roof slope stored as rise per 12 of run. A slope is a
/// ratio: the length units cancel, so the field takes `6:12`, `3:4`, `6`
/// (rise in 12), or an angle such as `26.57deg`.
pub const SLOPE_UNIT: &str = ":12";

fn evaluate_slope(src: &str) -> Result<f64, String> {
    let mut p = Parser {
        bytes: src.as_bytes(),
        i: 0,
    };
    let rise = p.parse_expr()?;
    let q = if p.peek() == Some(b':') {
        p.bump();
        let run = p.parse_expr()?;
        if rise.dims != run.dims {
            return Err("Rise and run need the same units".into());
        }
        if run.si == 0.0 {
            return Err("Run cannot be zero".into());
        }
        12.0 * rise.si / run.si
    } else if rise.dims == ANGLE {
        if !(0.0..std::f64::consts::FRAC_PI_2).contains(&rise.si) {
            return Err("Angle must be from 0 to under 90 deg".into());
        }
        12.0 * rise.si.tan()
    } else if rise.dims.is_none() {
        rise.si
    } else {
        return Err("Enter a slope like 6:12, 6 (rise in 12), or an angle like 30deg".into());
    };
    p.skip_ws();
    if p.i < p.bytes.len() {
        return Err("Unexpected characters after expression".into());
    }
    if !q.is_finite() || q < 0.0 {
        return Err("Slope must be zero or more".into());
    }
    Ok(q)
}

// ---------- dimensions and unit catalog ----------

/// SI-based dimensions used for runtime checks. Angle is tracked separately so
/// degrees and radians stay distinct from dimensionless numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dims {
    length: i8,
    mass: i8,
    time: i8,
    angle: i8,
}

impl Dims {
    const NONE: Dims = Dims {
        length: 0,
        mass: 0,
        time: 0,
        angle: 0,
    };

    fn is_none(self) -> bool {
        self == Self::NONE
    }

    fn add(self, other: Dims) -> Result<Dims, String> {
        Ok(Dims {
            length: self
                .length
                .checked_add(other.length)
                .ok_or("Dimension overflow")?,
            mass: self
                .mass
                .checked_add(other.mass)
                .ok_or("Dimension overflow")?,
            time: self
                .time
                .checked_add(other.time)
                .ok_or("Dimension overflow")?,
            angle: self
                .angle
                .checked_add(other.angle)
                .ok_or("Dimension overflow")?,
        })
    }

    fn sub(self, other: Dims) -> Result<Dims, String> {
        Ok(Dims {
            length: self
                .length
                .checked_sub(other.length)
                .ok_or("Dimension overflow")?,
            mass: self
                .mass
                .checked_sub(other.mass)
                .ok_or("Dimension overflow")?,
            time: self
                .time
                .checked_sub(other.time)
                .ok_or("Dimension overflow")?,
            angle: self
                .angle
                .checked_sub(other.angle)
                .ok_or("Dimension overflow")?,
        })
    }

    fn scale(self, n: i8) -> Result<Dims, String> {
        Ok(Dims {
            length: self.length.checked_mul(n).ok_or("Dimension overflow")?,
            mass: self.mass.checked_mul(n).ok_or("Dimension overflow")?,
            time: self.time.checked_mul(n).ok_or("Dimension overflow")?,
            angle: self.angle.checked_mul(n).ok_or("Dimension overflow")?,
        })
    }

    fn label(self) -> String {
        if self.is_none() {
            return "number".into();
        }
        if let Some(name) = known_dim_name(self) {
            return name.into();
        }
        let mut out = Vec::new();
        push_dim(&mut out, "L", self.length);
        push_dim(&mut out, "M", self.mass);
        push_dim(&mut out, "T", self.time);
        push_dim(&mut out, "angle", self.angle);
        if out.is_empty() {
            "number".into()
        } else {
            out.join("·")
        }
    }
}

fn push_dim(parts: &mut Vec<String>, name: &str, exp: i8) {
    match exp {
        0 => {}
        1 => parts.push(name.into()),
        n => parts.push(format!("{name}^{n}")),
    }
}

fn known_dim_name(d: Dims) -> Option<&'static str> {
    match (d.length, d.mass, d.time, d.angle) {
        (1, 0, 0, 0) => Some("ft"),
        (1, 0, -2, 0) => Some("g"),   // acceleration
        (0, 1, -2, 0) => Some("plf"), // force / length ≈ M T^-2 when L cancelled
        (1, 1, -2, 0) => Some("lb"),
        (-1, 1, -2, 0) => Some("psf"),
        (-2, 1, -2, 0) => Some("pcf"),
        (0, 0, 0, 1) => Some("deg"),
        _ => None,
    }
}

/// One unit in the catalog: SI scale of a single unit, plus its dimensions.
#[derive(Clone, Copy, Debug)]
struct UnitDef {
    name: &'static str,
    /// SI value of 1 of this unit (meters, newtons, radians, …).
    si_per: f64,
    dims: Dims,
}

// Length
const FOOT: f64 = 0.3048;
const INCH: f64 = 0.0254;
// Force
const LBF: f64 = 4.448_221_615_260_5;

const LENGTH: Dims = Dims {
    length: 1,
    mass: 0,
    time: 0,
    angle: 0,
};
const PRESSURE: Dims = Dims {
    length: -1,
    mass: 1,
    time: -2,
    angle: 0,
};
const FORCE: Dims = Dims {
    length: 1,
    mass: 1,
    time: -2,
    angle: 0,
};
const PLF: Dims = Dims {
    length: 0,
    mass: 1,
    time: -2,
    angle: 0,
};
const PCF: Dims = Dims {
    length: -2,
    mass: 1,
    time: -2,
    angle: 0,
};
const ANGLE: Dims = Dims {
    length: 0,
    mass: 0,
    time: 0,
    angle: 1,
};
/// Acceleration (seismic coefficient × g).
const ACCEL: Dims = Dims {
    length: 1,
    mass: 0,
    time: -2,
    angle: 0,
};
/// Standard gravity, m/s² (exact conventional value).
const G_ACCEL: f64 = 9.806_65;

fn lookup_unit(token: &str) -> Option<UnitDef> {
    let t = token.to_ascii_lowercase();
    match t.as_str() {
        "ft" | "'" => Some(UnitDef {
            name: "ft",
            si_per: FOOT,
            dims: LENGTH,
        }),
        "in" | "\"" => Some(UnitDef {
            name: "in",
            si_per: INCH,
            dims: LENGTH,
        }),
        "lb" | "lbs" => Some(UnitDef {
            name: "lb",
            si_per: LBF,
            dims: FORCE,
        }),
        "kip" | "kips" => Some(UnitDef {
            name: "kip",
            si_per: 1000.0 * LBF,
            dims: FORCE,
        }),
        "psf" => Some(UnitDef {
            name: "psf",
            si_per: LBF / (FOOT * FOOT),
            dims: PRESSURE,
        }),
        "psi" => Some(UnitDef {
            name: "psi",
            si_per: LBF / (INCH * INCH),
            dims: PRESSURE,
        }),
        "plf" => Some(UnitDef {
            name: "plf",
            si_per: LBF / FOOT,
            dims: PLF,
        }),
        "pcf" => Some(UnitDef {
            name: "pcf",
            si_per: LBF / (FOOT * FOOT * FOOT),
            dims: PCF,
        }),
        "g" => Some(UnitDef {
            name: "g",
            si_per: G_ACCEL,
            dims: ACCEL,
        }),
        "deg" => Some(UnitDef {
            name: "deg",
            si_per: std::f64::consts::PI / 180.0,
            dims: ANGLE,
        }),
        "rad" => Some(UnitDef {
            name: "rad",
            si_per: 1.0,
            dims: ANGLE,
        }),
        _ => None,
    }
}

/// Resolve the field's display unit. Empty string is dimensionless.
fn field_unit_def(field_unit: &str) -> Result<Option<UnitDef>, String> {
    let u = field_unit.trim();
    if u.is_empty() {
        return Ok(None);
    }
    lookup_unit(u)
        .map(Some)
        .ok_or_else(|| format!("Unknown field unit '{u}'"))
}

#[derive(Clone, Copy, Debug)]
struct Qty {
    si: f64,
    dims: Dims,
}

impl Qty {
    fn dimensionless(v: f64) -> Qty {
        Qty {
            si: v,
            dims: Dims::NONE,
        }
    }

    fn from_unit(n: f64, u: UnitDef) -> Qty {
        Qty {
            si: n * u.si_per,
            dims: u.dims,
        }
    }

    fn add(self, other: Qty) -> Result<Qty, String> {
        if self.dims != other.dims {
            return Err(format!(
                "Cannot add {} and {}",
                self.dims.label(),
                other.dims.label()
            ));
        }
        Ok(Qty {
            si: self.si + other.si,
            dims: self.dims,
        })
    }

    fn sub(self, other: Qty) -> Result<Qty, String> {
        if self.dims != other.dims {
            return Err(format!(
                "Cannot subtract {} from {}",
                other.dims.label(),
                self.dims.label()
            ));
        }
        Ok(Qty {
            si: self.si - other.si,
            dims: self.dims,
        })
    }

    fn mul(self, other: Qty) -> Result<Qty, String> {
        Ok(Qty {
            si: self.si * other.si,
            dims: self.dims.add(other.dims)?,
        })
    }

    fn div(self, other: Qty) -> Result<Qty, String> {
        if other.si == 0.0 {
            return Err("Division by zero".into());
        }
        Ok(Qty {
            si: self.si / other.si,
            dims: self.dims.sub(other.dims)?,
        })
    }

    fn neg(self) -> Qty {
        Qty {
            si: -self.si,
            dims: self.dims,
        }
    }

    fn powi(self, n: i32) -> Result<Qty, String> {
        if !(0..=16).contains(&n.abs()) {
            return Err("Exponent out of range".into());
        }
        let dims = self.dims.scale(n as i8)?;
        Ok(Qty {
            si: self.si.powi(n),
            dims,
        })
    }

    fn sqrt(self) -> Result<Qty, String> {
        if self.si < 0.0 {
            return Err("Square root of a negative number".into());
        }
        for e in [
            self.dims.length,
            self.dims.mass,
            self.dims.time,
            self.dims.angle,
        ] {
            if e % 2 != 0 {
                return Err("Square root needs even dimensions".into());
            }
        }
        Ok(Qty {
            si: self.si.sqrt(),
            dims: Dims {
                length: self.dims.length / 2,
                mass: self.dims.mass / 2,
                time: self.dims.time / 2,
                angle: self.dims.angle / 2,
            },
        })
    }

    fn abs(self) -> Qty {
        Qty {
            si: self.si.abs(),
            dims: self.dims,
        }
    }

    fn in_unit(self, field_unit: &str) -> Result<f64, String> {
        let field = field_unit_def(field_unit)?;
        match field {
            None => {
                if !self.dims.is_none() {
                    return Err(format!(
                        "Expected a plain number, got {}",
                        self.dims.label()
                    ));
                }
                Ok(self.si)
            }
            Some(u) => {
                if self.dims.is_none() {
                    // Bare number: already in the field unit.
                    return Ok(self.si);
                }
                if self.dims != u.dims {
                    return Err(format!("Expected {}, got {}", u.name, self.dims.label()));
                }
                Ok(self.si / u.si_per)
            }
        }
    }
}

// ---------- parser ----------

struct Parser<'a> {
    bytes: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.i).copied()
    }

    fn peek_raw(&self) -> Option<u8> {
        self.bytes.get(self.i).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        self.skip_ws();
        let c = self.bytes.get(self.i).copied()?;
        self.i += 1;
        Some(c)
    }

    fn parse_expr(&mut self) -> Result<Qty, String> {
        let mut left = self.parse_term()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.bump();
                    left = left.add(self.parse_term()?)?;
                }
                Some(b'-') => {
                    self.bump();
                    left = left.sub(self.parse_term()?)?;
                }
                _ => break,
            }
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Qty, String> {
        let mut left = self.parse_power()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.bump();
                    left = left.mul(self.parse_power()?)?;
                }
                Some(b'/') => {
                    self.bump();
                    left = left.div(self.parse_power()?)?;
                }
                // Implicit multiply before a unit mark or unit word after a value
                // is handled inside parse_primary via unit postfix.
                _ => break,
            }
        }
        Ok(left)
    }

    /// Right-associative exponentiation. The exponent must be a dimensionless
    /// integer so dimensions stay whole.
    fn parse_power(&mut self) -> Result<Qty, String> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.bump();
            let exp = self.parse_power()?;
            if !exp.dims.is_none() {
                return Err("Exponent must be a plain number".into());
            }
            if exp.si != exp.si.trunc() || !((-16.0..=16.0).contains(&exp.si)) {
                return Err("Exponent must be an integer".into());
            }
            base.powi(exp.si as i32)
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<Qty, String> {
        match self.peek() {
            Some(b'+') => {
                self.bump();
                self.parse_unary()
            }
            Some(b'-') => {
                self.bump();
                Ok(self.parse_unary()?.neg())
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Qty, String> {
        let mut q = match self.peek() {
            Some(b'(') => {
                self.bump();
                let v = self.parse_expr()?;
                if self.bump() != Some(b')') {
                    return Err("Missing closing parenthesis".into());
                }
                v
            }
            Some(b'0'..=b'9') | Some(b'.') => Qty::dimensionless(self.parse_number()?),
            Some(b'a'..=b'z') | Some(b'A'..=b'Z') => self.parse_ident()?,
            Some(c) => return Err(format!("Unexpected character '{}'", c as char)),
            None => return Err("Unexpected end of expression".into()),
        };
        // Optional unit postfix: 12ft, 12 ft, 12', 12 ft^2
        while let Some(u) = self.try_parse_unit_token() {
            let mut uq = Qty::from_unit(1.0, u);
            if self.peek() == Some(b'^') {
                // Apply the exponent to the unit only: 2ft^2 → 2 · ft²
                self.bump();
                let exp = self.parse_int_exponent()?;
                uq = uq.powi(exp)?;
            }
            q = q.mul(uq)?;
        }
        Ok(q)
    }

    fn parse_number(&mut self) -> Result<f64, String> {
        self.skip_ws();
        let start = self.i;
        while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_digit() {
            self.i += 1;
        }
        if self.i < self.bytes.len() && self.bytes[self.i] == b'.' {
            self.i += 1;
            while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        if self.i < self.bytes.len() && (self.bytes[self.i] == b'e' || self.bytes[self.i] == b'E') {
            // Don't steal the start of a unit word like... there is no unit starting with e.
            // But "1e3" is scientific notation. Look ahead for digit or sign.
            let next = self.bytes.get(self.i + 1).copied();
            if matches!(next, Some(b'+' | b'-') | Some(b'0'..=b'9')) {
                self.i += 1;
                if self.i < self.bytes.len()
                    && (self.bytes[self.i] == b'+' || self.bytes[self.i] == b'-')
                {
                    self.i += 1;
                }
                let exp_start = self.i;
                while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == exp_start {
                    return Err("Incomplete number exponent".into());
                }
            }
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.i]).unwrap_or("");
        slice
            .parse::<f64>()
            .map_err(|_| format!("Invalid number '{slice}'"))
    }

    fn parse_ident(&mut self) -> Result<Qty, String> {
        self.skip_ws();
        let start = self.i;
        while self.i < self.bytes.len()
            && (self.bytes[self.i].is_ascii_alphanumeric() || self.bytes[self.i] == b'_')
        {
            self.i += 1;
        }
        let name = std::str::from_utf8(&self.bytes[start..self.i])
            .unwrap_or("")
            .to_ascii_lowercase();
        // A bare unit word is not a value by itself (need a number). Functions and pi are.
        match name.as_str() {
            "pi" => Ok(Qty::dimensionless(std::f64::consts::PI)),
            "sqrt" => {
                let arg = self.parse_call_arg("sqrt")?;
                arg.sqrt()
            }
            "abs" => Ok(self.parse_call_arg("abs")?.abs()),
            other => {
                // Rewind so try_parse_unit_token / caller can report a better error
                // if this was meant as a unit without a number.
                if lookup_unit(other).is_some() {
                    self.i = start;
                    Err(format!("Unit '{other}' needs a number (e.g. 12{other})"))
                } else {
                    Err(format!("Unknown name '{other}'"))
                }
            }
        }
    }

    fn parse_call_arg(&mut self, name: &str) -> Result<Qty, String> {
        if self.bump() != Some(b'(') {
            return Err(format!("Expected '(' after {name}"));
        }
        let v = self.parse_expr()?;
        if self.bump() != Some(b')') {
            return Err(format!("Missing closing parenthesis for {name}"));
        }
        Ok(v)
    }

    /// Parse a unit word or survey mark (`'` / `"`) if present.
    fn try_parse_unit_token(&mut self) -> Option<UnitDef> {
        self.skip_ws();
        match self.peek_raw() {
            Some(b'\'') => {
                self.i += 1;
                lookup_unit("'")
            }
            Some(b'"') => {
                self.i += 1;
                lookup_unit("\"")
            }
            Some(b'a'..=b'z') | Some(b'A'..=b'Z') => {
                let start = self.i;
                while self.i < self.bytes.len()
                    && (self.bytes[self.i].is_ascii_alphanumeric() || self.bytes[self.i] == b'_')
                {
                    self.i += 1;
                }
                let name = std::str::from_utf8(&self.bytes[start..self.i])
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if let Some(u) = lookup_unit(&name) {
                    Some(u)
                } else {
                    self.i = start;
                    None
                }
            }
            _ => None,
        }
    }

    fn parse_int_exponent(&mut self) -> Result<i32, String> {
        let neg = if self.peek() == Some(b'-') {
            self.bump();
            true
        } else {
            if self.peek() == Some(b'+') {
                self.bump();
            }
            false
        };
        self.skip_ws();
        if !matches!(self.peek_raw(), Some(b'0'..=b'9')) {
            return Err("Expected an integer exponent".into());
        }
        let start = self.i;
        while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_digit() {
            self.i += 1;
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.i]).unwrap_or("");
        let mut n: i32 = slice
            .parse()
            .map_err(|_| "Invalid integer exponent".to_string())?;
        if neg {
            n = -n;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::{SLOPE_UNIT, evaluate, format_number};

    fn ev(src: &str) -> f64 {
        evaluate(src, "").unwrap()
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(ev("2*3+1"), 7.0);
        assert_eq!(ev("2+3*4"), 14.0);
        assert_eq!(ev("(2+3)*4"), 20.0);
        assert_eq!(ev("10/2/5"), 1.0);
        assert_eq!(ev("2^3^2"), 512.0);
        assert_eq!(ev("2^3"), 8.0);
    }

    #[test]
    fn unary_and_functions() {
        assert_eq!(ev("-3"), -3.0);
        assert_eq!(ev("-(2+3)"), -5.0);
        assert_eq!(ev("+4"), 4.0);
        assert_eq!(ev("sqrt(9)"), 3.0);
        assert_eq!(ev("abs(-2.5)"), 2.5);
        assert!((ev("pi") - std::f64::consts::PI).abs() < 1e-12);
        assert!((ev("2*pi") - 2.0 * std::f64::consts::PI).abs() < 1e-12);
    }

    #[test]
    fn table_cells_in_feet_and_pounds() {
        // A wall line typed the way engineers write it (wood diaphragm table).
        for src in ["25", "25'", "25 ft", "300 in", "20' + 60in"] {
            assert!((evaluate(src, "ft").unwrap() - 25.0).abs() < 1e-9, "{src}");
        }
        assert!((evaluate("2.5 kip", "lb").unwrap() - 2500.0).abs() < 1e-9);
        assert!((evaluate("1200 lbs", "lb").unwrap() - 1200.0).abs() < 1e-9);
        assert!(evaluate("25 psf", "ft").is_err());
    }

    #[test]
    fn numbers() {
        assert_eq!(ev("12.5"), 12.5);
        assert_eq!(ev(".5"), 0.5);
        assert_eq!(ev("1e3"), 1000.0);
        assert_eq!(ev("1.5e-1"), 0.15);
    }

    #[test]
    fn errors() {
        assert!(evaluate("", "").is_err());
        assert!(evaluate("2*", "").is_err());
        assert!(evaluate("ft", "ft").is_err());
        assert!(evaluate("1/0", "").is_err());
        assert!(evaluate("sqrt(-1)", "").is_err());
        assert!(evaluate("unknown(1)", "").is_err());
        assert!(evaluate("2+3)", "").is_err());
    }

    #[test]
    fn format_trims() {
        assert_eq!(format_number(7.0), "7");
        assert_eq!(format_number(12.5), "12.5");
        assert_eq!(format_number(1.2346), "1.235");
        assert_eq!(format_number(1.2), "1.2");
        assert_eq!(format_number(0.0), "0");
    }

    #[test]
    fn length_units_and_marks() {
        assert!((evaluate("10ft+6in", "ft").unwrap() - 10.5).abs() < 1e-9);
        assert!((evaluate("10'+6\"", "ft").unwrap() - 10.5).abs() < 1e-9);
        assert!((evaluate("12 in", "ft").unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(evaluate("12", "ft").unwrap(), 12.0);
    }

    #[test]
    fn pressure_and_plf() {
        assert!((evaluate("1psi", "psf").unwrap() - 144.0).abs() < 1e-6);
        assert!((evaluate("12ft*15psf", "plf").unwrap() - 180.0).abs() < 1e-6);
        assert!((evaluate("12 ft * 15 psf", "plf").unwrap() - 180.0).abs() < 1e-6);
    }

    #[test]
    fn dimension_errors() {
        assert!(evaluate("12ft", "psf").is_err());
        assert!(evaluate("12ft*15psf", "ft").is_err());
        assert!(evaluate("10ft+5psf", "ft").is_err());
    }

    #[test]
    fn slope_is_a_ratio() {
        let ok = |s: &str| evaluate(s, SLOPE_UNIT).unwrap();
        assert!((ok("6:12") - 6.0).abs() < 1e-9);
        assert!((ok("6") - 6.0).abs() < 1e-9);
        assert!((ok("3:4") - 9.0).abs() < 1e-9);
        assert!((ok("6in:1ft") - 6.0).abs() < 1e-9);
        assert!((ok("45deg") - 12.0).abs() < 1e-9);
        assert!((ok("1.5 : 12") - 1.5).abs() < 1e-9);
        assert!(evaluate("6in:12", SLOPE_UNIT).is_err());
        assert!(evaluate("6:0", SLOPE_UNIT).is_err());
        assert!(evaluate("6ft", SLOPE_UNIT).is_err());
    }

    #[test]
    fn seismic_g() {
        assert!((evaluate("0.2g", "g").unwrap() - 0.2).abs() < 1e-12);
        assert!((evaluate("0.2 g", "g").unwrap() - 0.2).abs() < 1e-12);
        assert_eq!(evaluate("0.15", "g").unwrap(), 0.15);
        assert!(evaluate("0.2g", "ft").is_err());
    }
}
