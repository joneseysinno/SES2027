//! Engineering symbols (ADR 0206): marks with values, drawn from a
//! definition. Change a value and the drawing and its words both follow.
//!
//! Every place in a definition is a formula in points of paper, along and
//! across the symbol from its anchor. `ft` is a foot of building at the
//! scale there, so `width*ft` is real size and `12` is paper size.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use ses_formula::eval_finite;

/// Turned over: the across direction runs the other way. Kept with the
/// values, so it is changed, undone and remembered as one of them.
pub const FLIP: &str = "flip";
const MAX_WORDS: usize = 80;
/// How far out the handle that turns a symbol sits, points.
const TURN_AT: f64 = 40.0;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Symbol {
    pub id: String,
    /// A placed symbol keeps the version it was made from.
    pub version: u32,
    pub name: String,
    pub second: Second,
    #[serde(default)]
    pub flips: bool,
    pub values: Vec<Value>,
    parts: Vec<Part>,
}

/// What the second point of a symbol does.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Second {
    /// The symbol runs toward it.
    Turns,
    /// An arrow goes to it.
    Points,
    /// The symbol runs toward it, and pulling it changes this value.
    Stretches(String),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Value {
    pub key: String,
    pub label: String,
    pub start: String,
    /// The next one placed is one more: B2-3, then B2-4.
    #[serde(default)]
    pub counts: bool,
    /// None: words.
    #[serde(default)]
    pub number: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Number {
    pub unit: String,
    pub min: f64,
    pub max: f64,
    /// What pulling a handle rounds to.
    pub step: f64,
}

type Place = [String; 2];

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Part {
    Line {
        points: Vec<Place>,
        #[serde(default)]
        closed: bool,
    },
    /// `{key}` is the value. A row with nothing to say is left out.
    Words {
        at: Place,
        rows: Vec<String>,
        size: f64,
        #[serde(default)]
        boxed: bool,
    },
}

/// A symbol on a sheet: which one, and what was typed into it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub id: String,
    pub version: u32,
    pub values: BTreeMap<String, String>,
}

/// A symbol worked out, ready to draw: points of paper along and across.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Sketch {
    pub parts: Vec<Ink>,
    /// Where along it the second handle is. None: at its own point.
    pub tip: Option<f64>,
    /// Pulling that handle stretches it.
    pub pulls: bool,
}

impl Sketch {
    /// Its words, on one line.
    pub fn says(&self) -> String {
        let rows = self.parts.iter().flat_map(|i| if let Ink::Words { rows, .. } = i { rows.as_slice() } else { &[] });
        rows.map(String::as_str).collect::<Vec<_>>().join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ink {
    Line { points: Vec<[f64; 2]>, closed: bool },
    Words { at: [f64; 2], rows: Vec<String>, size: f64, boxed: bool },
}

/// The office's symbols. Every version ever placed stays in the file.
static SHIPPED: LazyLock<Vec<Symbol>> = LazyLock::new(|| serde_json::from_str(include_str!("../symbols.json")).expect("symbols.json"));

/// The newest version of each symbol.
pub fn all() -> impl Iterator<Item = &'static Symbol> {
    SHIPPED.iter().filter(|s| SHIPPED.iter().all(|o| o.id != s.id || o.version <= s.version))
}

pub fn find(id: &str, version: u32) -> Option<&'static Symbol> {
    SHIPPED.iter().find(|s| s.id == id && s.version == version)
}

impl Symbol {
    /// One to place, with what each value starts as.
    pub fn fresh(&self) -> Placed {
        Placed { id: self.id.clone(), version: self.version, values: self.values.iter().map(|v| (v.key.clone(), v.start.clone())).collect() }
    }

    fn value(&self, key: &str) -> Option<&Value> {
        self.values.iter().find(|v| v.key == key)
    }

    fn sketch(&self, placed: &Placed, ft_per_in: Option<f64>) -> Result<Sketch, String> {
        let typed = |v: &Value| placed.values.get(&v.key).unwrap_or(&v.start).clone();
        let mut numbers = BTreeMap::new();
        for v in &self.values {
            if let Some(n) = &v.number {
                numbers.insert(v.key.clone(), n.read(&v.label, &typed(v))?);
            }
        }
        if let Some(s) = ft_per_in {
            numbers.insert("ft".into(), 72.0 / s);
        }
        let real = self.is_real_size();
        if real && ft_per_in.is_none() {
            return Err("Needs a scale here".into());
        }
        let over = if self.flips && placed.values.get(FLIP).is_some_and(|f| f == "1") { -1.0 } else { 1.0 };
        let place = |[x, y]: &Place| Ok::<_, String>([eval_finite(x, &numbers)?, over * eval_finite(y, &numbers)?]);
        let mut parts = Vec::new();
        for p in &self.parts {
            parts.push(match p {
                Part::Line { points, closed } => Ink::Line { points: points.iter().map(place).collect::<Result<_, _>>()?, closed: *closed },
                Part::Words { at, rows, size, boxed } => {
                    let say = |row: &String| self.values.iter().fold(row.clone(), |row, v| row.replace(&format!("{{{}}}", v.key), &typed(v)));
                    let rows: Vec<String> = rows.iter().map(say).filter(|r| !r.trim().is_empty()).collect();
                    Ink::Words { at: place(at)?, rows, size: *size, boxed: *boxed }
                }
            });
        }
        let tip = match &self.second {
            Second::Turns => Some(TURN_AT),
            Second::Points => None,
            Second::Stretches(key) => Some(eval_finite(&format!("{key}*ft"), &numbers)?),
        };
        Ok(Sketch { parts, tip, pulls: matches!(self.second, Second::Stretches(_)) })
    }

    /// Whether any part follows the scale.
    pub fn is_real_size(&self) -> bool {
        let uses = |f: &String| ses_formula::Expr::parse(f).is_ok_and(|e| e.names().contains("ft"));
        self.parts.iter().any(|p| match p {
            Part::Line { points, .. } => points.iter().flatten().any(uses),
            Part::Words { at, .. } => at.iter().any(uses),
        })
    }
}

impl Number {
    fn read(&self, label: &str, typed: &str) -> Result<f64, String> {
        let n: f64 = typed.trim().parse().map_err(|_| format!("{label} needs a number"))?;
        if (self.min..=self.max).contains(&n) { Ok(n) } else { Err(format!("{label} must be from {} to {} {}", self.min, self.max, self.unit)) }
    }
}

impl Placed {
    pub fn symbol(&self) -> Option<&'static Symbol> {
        find(&self.id, self.version)
    }

    /// The symbol drawn with its values, where a foot is `72 / ft_per_in`
    /// points; or why it cannot be.
    pub fn sketch(&self, ft_per_in: Option<f64>) -> Result<Sketch, String> {
        self.symbol().ok_or("This version of SES does not have that symbol")?.sketch(self, ft_per_in)
    }

    /// Whether it may be stored.
    pub fn check(&self) -> Result<(), String> {
        let symbol = self.symbol().ok_or("There is no such symbol")?;
        for (key, typed) in &self.values {
            let known = symbol.value(key).is_some() || (symbol.flips && key == FLIP);
            if !known {
                return Err(format!("{} has no \u{201c}{key}\u{201d}", symbol.name));
            }
            if typed.chars().count() > MAX_WORDS {
                return Err(format!("A value can be at most {MAX_WORDS} characters"));
            }
        }
        // At any scale: a symbol may be placed where there is none yet.
        symbol.sketch(self, Some(4.0)).map(|_| ())
    }

    /// Its handle was pulled to `ratio` times as far: the value that changes.
    pub fn stretched(&self, ratio: f64) -> Option<(String, String)> {
        let symbol = self.symbol()?;
        let Second::Stretches(key) = &symbol.second else { return None };
        let v = symbol.value(key)?;
        let n = v.number.as_ref()?;
        let was = n.read(&v.label, self.values.get(key).unwrap_or(&v.start)).ok()?;
        let now = ((was * ratio / n.step).round() * n.step).clamp(n.min, n.max);
        (now != was).then(|| (key.clone(), now.to_string()))
    }

    /// The same again, with what counts one higher.
    pub fn next(&self) -> Self {
        let mut next = self.clone();
        for v in self.symbol().iter().flat_map(|s| &s.values).filter(|v| v.counts) {
            if let Some(t) = next.values.get_mut(&v.key) {
                *t = one_more(t);
            }
        }
        next
    }
}

/// `B2-9` becomes `B2-10`. Words with no number at the end stay.
fn one_more(s: &str) -> String {
    let words = s.trim_end_matches(|c: char| c.is_ascii_digit());
    match s[words.len()..].parse::<u64>() {
        Ok(n) if n < u64::MAX => format!("{words}{}", n + 1),
        _ => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(id: &str, values: &[(&str, &str)]) -> Placed {
        let mut p = all().find(|s| s.id == id).unwrap().fresh();
        p.values.extend(values.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        p
    }

    fn line(s: &Sketch) -> &[[f64; 2]] {
        s.parts.iter().find_map(|i| if let Ink::Line { points, .. } = i { Some(points.as_slice()) } else { None }).unwrap()
    }

    fn words(s: &Sketch) -> (&[String], f64) {
        s.parts.iter().find_map(|i| if let Ink::Words { rows, size, .. } = i { Some((rows.as_slice(), *size)) } else { None }).unwrap()
    }

    #[test]
    fn every_shipped_symbol_draws_as_it_starts() {
        for s in SHIPPED.iter() {
            s.fresh().check().unwrap_or_else(|e| panic!("{}: {e}", s.id));
            assert_eq!(SHIPPED.iter().filter(|o| (&o.id, o.version) == (&s.id, s.version)).count(), 1);
        }
    }

    #[test]
    fn a_footing_is_the_same_size_on_a_plan_and_in_a_detail() {
        let four_ft = with("footing", &[("size", "48")]);
        // 1/4" = 1'-0" and 3/4" = 1'-0".
        for ft_per_in in [4.0, 4.0 / 3.0] {
            let s = four_ft.sketch(Some(ft_per_in)).unwrap();
            let p = line(&s);
            assert!(((p[1][0] - p[0][0]) / 72.0 * ft_per_in - 4.0).abs() < 1e-9);
            assert_eq!(words(&s), (&["F48".to_string()][..], 12.0));
        }
        assert_eq!(four_ft.sketch(None), Err("Needs a scale here".into()));
        assert!(with("beam-tag", &[]).sketch(None).is_ok(), "a tag is paper size");
    }

    #[test]
    fn a_drift_follows_its_values_and_its_handle() {
        // The Brown set's drift: 48 to 0 psf over 10 ft, at 1/4" = 1'-0".
        let drift = with("snow-drift", &[]);
        let s = drift.sketch(Some(4.0)).unwrap();
        assert_eq!((s.tip, line(&s)[3]), (Some(180.0), [0.0, 57.599999999999994]));
        assert_eq!(words(&s).0, ["Snow drift 48 to 0 psf", "10 ft"]);
        assert_eq!(drift.stretched(1.27), Some(("width".into(), "12.5".into())));
        assert_eq!(drift.stretched(1.001), None);
        let over = with("snow-drift", &[(FLIP, "1")]).sketch(Some(4.0)).unwrap();
        assert!(line(&over)[3][1] < 0.0);
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        assert!(with("snow-drift", &[("width", "wide")]).check().is_err());
        assert!(with("snow-drift", &[("width", "-4")]).check().is_err());
        assert!(with("beam-tag", &[("color", "red")]).check().is_err());
        assert!(Placed { version: 99, ..with("beam-tag", &[]) }.check().is_err());
    }

    #[test]
    fn the_next_tag_counts_on() {
        assert_eq!(with("beam-tag", &[("mark", "B2-9")]).next().values["mark"], "B2-10");
        assert_eq!(with("size-callout", &[("size", "F30")]).next().values["size"], "F30");
        assert_eq!(one_more("RIDGE"), "RIDGE");
    }
}
