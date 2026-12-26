//! Engineering symbols (ADR 0220): marks with values, drawn from a
//! definition. Change a value and the drawing and its words both follow.
//!
//! Every place in a definition is a formula in points of paper, along and
//! across the symbol from its anchor. `ft` is a foot of building at the
//! scale there, so `width*ft` is real size and `12` is paper size.

pub mod make;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use ses_formula::{Expr, eval_finite, is_name};
use ses_ports::NodeRef;

/// Turned over: the across direction runs the other way. Kept with the
/// values, so it is changed, undone and remembered as one of them.
pub const FLIP: &str = "flip";
const MAX_WORDS: usize = 80;
/// How far out the handle that turns a symbol sits, points.
const TURN_AT: f64 = 40.0;
const MAX_PARTS: usize = 60;
const MAX_PLACES: usize = 2000;
const MAX_VALUES: usize = 30;
/// Farther than any symbol reaches, points.
const FAR: f64 = 20_000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Symbol {
    pub id: String,
    /// A placed symbol keeps the version it was made from.
    pub version: u32,
    pub name: String,
    pub second: Second,
    #[serde(default)]
    pub flips: bool,
    pub values: Vec<Value>,
    pub parts: Vec<Part>,
}

/// What the second point of a symbol does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Second {
    /// The symbol runs toward it.
    Turns,
    /// An arrow goes to it.
    Points,
    /// The symbol runs toward it, and pulling it changes this value.
    Stretches(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Number {
    pub unit: String,
    pub min: f64,
    pub max: f64,
    /// What pulling a handle rounds to.
    pub step: f64,
}

pub type Place = [String; 2];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Line {
        points: Vec<Place>,
        #[serde(default)]
        closed: bool,
        /// With a head at its last point.
        #[serde(default)]
        arrow: bool,
    },
    Circle { at: Place, r: String },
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
    Line { points: Vec<[f64; 2]>, closed: bool, arrow: bool },
    Circle { at: [f64; 2], r: f64 },
    Words { at: [f64; 2], rows: Vec<String>, size: f64, boxed: bool },
}

/// The office's symbols. Every version ever placed stays in the file.
static SHIPPED: LazyLock<Vec<Symbol>> = LazyLock::new(|| serde_json::from_str(include_str!("../symbols.json")).expect("symbols.json"));

/// The newest version of each symbol.
pub fn all() -> impl Iterator<Item = &'static Symbol> {
    SHIPPED.iter().filter(|s| SHIPPED.iter().all(|o| o.id != s.id || o.version <= s.version))
}

/// The symbols at hand: those SES comes with, and these.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Symbols(pub Vec<Symbol>);

impl Symbols {
    /// The newest version at hand.
    pub fn newest(&self, id: &str) -> Option<&Symbol> {
        self.0.iter().chain(SHIPPED.iter()).filter(|s| s.id == id).max_by_key(|s| s.version)
    }

    pub fn find(&self, id: &str, version: u32) -> Option<&Symbol> {
        self.0.iter().chain(SHIPPED.iter()).find(|s| s.id == id && s.version == version)
    }
}

pub fn is_shipped(id: &str) -> bool {
    SHIPPED.iter().any(|s| s.id == id)
}

/// Who may place a symbol someone made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    Mine,
    Project,
    Office,
}

/// A symbol someone made, as it is now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub symbol: Symbol,
    pub keep: Keep,
    /// No longer offered. Those on sheets stay.
    #[serde(default)]
    pub retired: bool,
    pub maker: NodeRef,
    pub can_change: bool,
}

/// One version of a symbol, and who saved it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolVersion {
    pub symbol: Symbol,
    pub by: NodeRef,
    pub at_ms: i64,
}

/// What to save a symbol as.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSymbol {
    pub symbol: Symbol,
    pub keep: Keep,
    #[serde(default)]
    pub retired: bool,
}

impl Symbol {
    /// One to place, with what each value starts as.
    pub fn fresh(&self) -> Placed {
        Placed { id: self.id.clone(), version: self.version, values: self.values.iter().map(|v| (v.key.clone(), v.start.clone())).collect() }
    }

    fn value(&self, key: &str) -> Option<&Value> {
        self.values.iter().find(|v| v.key == key)
    }

    pub fn sketch(&self, placed: &Placed, ft_per_in: Option<f64>) -> Result<Sketch, String> {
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
                Part::Line { points, closed, arrow } => Ink::Line { points: points.iter().map(place).collect::<Result<_, _>>()?, closed: *closed, arrow: *arrow },
                Part::Circle { at, r } => Ink::Circle { at: place(at)?, r: eval_finite(r, &numbers)?.abs() },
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
            Second::Stretches(key) => Some(eval_finite(&self.reach(key), &numbers)?.max(1.0)),
        };
        Ok(Sketch { parts, tip, pulls: matches!(self.second, Second::Stretches(_)) })
    }

    /// Whether any part follows the scale.
    pub fn is_real_size(&self) -> bool {
        let uses = |f: &String| Expr::parse(f).is_ok_and(|e| e.names().contains("ft"));
        self.parts.iter().flat_map(Part::formulas).any(uses)
    }

    /// How far out the handle for a value is.
    fn reach(&self, key: &str) -> String {
        match self.value(key).and_then(|v| v.number.as_ref()).map(|n| n.unit.trim()) {
            Some("ft") => format!("{key}*ft"),
            Some("in") => format!("{key}/12*ft"),
            _ => key.to_string(),
        }
    }

    /// Whether it may be kept: it must draw as it starts, at any scale.
    pub fn check(&self) -> Result<(), String> {
        let short = |what: &str, s: &str| if s.trim().is_empty() || s.chars().count() > MAX_WORDS { Err(format!("{what} needs 1 to {MAX_WORDS} characters")) } else { Ok(()) };
        if self.name.trim().is_empty() {
            return Err("Give it a name".into());
        }
        short("The name", &self.name)?;
        if self.parts.is_empty() {
            return Err("Add something to draw".into());
        }
        if self.parts.len() > MAX_PARTS || self.parts.iter().map(|p| p.formulas().count()).sum::<usize>() > 2 * MAX_PLACES {
            return Err("That is too much for one symbol".into());
        }
        let mut keys = BTreeSet::new();
        for v in &self.values {
            short("A value's label", &v.label)?;
            if !is_name(&v.key) || v.key.contains('.') || ["ft", "pi", FLIP].contains(&v.key.as_str()) {
                return Err(format!("\u{201c}{}\u{201d} cannot be a value's name: use letters, such as width", v.key));
            }
            if !keys.insert(&v.key) {
                return Err(format!("Two values are named {}", v.key));
            }
            if let Some(n) = &v.number
                && !(n.min.is_finite() && n.max.is_finite() && n.min <= n.max && n.step.is_finite() && n.step > 0.0)
            {
                return Err(format!("{}: the least must be below the most, and the step above zero", v.label));
            }
        }
        if self.values.len() > MAX_VALUES {
            return Err(format!("A symbol can have at most {MAX_VALUES} values"));
        }
        if let Second::Stretches(key) = &self.second
            && self.value(key).is_none_or(|v| v.number.is_none())
        {
            return Err("The handle needs a number to change".into());
        }
        for p in &self.parts {
            match p {
                Part::Line { points, .. } if points.len() < 2 => return Err("A line needs two points".into()),
                Part::Words { size, rows, .. } if !(4.0..=144.0).contains(size) || rows.iter().map(String::len).sum::<usize>() > 1000 => return Err("Words can be 4 to 144 points high, and 1,000 letters".into()),
                _ => {}
            }
        }
        let s = self.sketch(&self.fresh(), Some(4.0))?;
        let near = |p: &[f64; 2]| p.iter().all(|v| v.abs() < FAR);
        let fits = s.parts.iter().all(|i| match i {
            Ink::Line { points, .. } => points.iter().all(near),
            Ink::Circle { at, r } => near(at) && *r < FAR,
            Ink::Words { at, .. } => near(at),
        });
        if fits { Ok(()) } else { Err("Part of it is off the sheet".into()) }
    }
}

impl Part {
    /// Every place and size in it.
    pub fn formulas(&self) -> impl Iterator<Item = &String> {
        let (points, r) = match self {
            Self::Line { points, .. } => (points.as_slice(), None),
            Self::Circle { at, r } => (std::slice::from_ref(at), Some(r)),
            Self::Words { at, .. } => (std::slice::from_ref(at), None),
        };
        points.iter().flatten().chain(r)
    }

    pub fn formulas_mut(&mut self) -> impl Iterator<Item = &mut String> {
        let (points, r) = match self {
            Self::Line { points, .. } => (points.as_mut_slice(), None),
            Self::Circle { at, r } => (std::slice::from_mut(at), Some(r)),
            Self::Words { at, .. } => (std::slice::from_mut(at), None),
        };
        points.iter_mut().flatten().chain(r)
    }
}

impl Number {
    fn read(&self, label: &str, typed: &str) -> Result<f64, String> {
        let n: f64 = typed.trim().parse().map_err(|_| format!("{label} needs a number"))?;
        if (self.min..=self.max).contains(&n) { Ok(n) } else { Err(format!("{label} must be from {} to {} {}", self.min, self.max, self.unit)) }
    }
}

impl Placed {
    pub fn symbol<'a>(&self, known: &'a Symbols) -> Option<&'a Symbol> {
        known.find(&self.id, self.version)
    }

    /// The symbol drawn with its values, where a foot is `72 / ft_per_in`
    /// points; or why it cannot be.
    pub fn sketch(&self, known: &Symbols, ft_per_in: Option<f64>) -> Result<Sketch, String> {
        self.symbol(known).ok_or("This symbol is not at hand")?.sketch(self, ft_per_in)
    }

    /// Whether it may be stored.
    pub fn check(&self, known: &Symbols) -> Result<(), String> {
        let symbol = self.symbol(known).ok_or("There is no such symbol")?;
        // Values the symbol does not have may be from another version of it.
        if self.values.len() > 2 * MAX_VALUES || self.values.keys().any(|k| k.len() > MAX_WORDS) {
            return Err("Those are too many values".into());
        }
        for typed in self.values.values() {
            if typed.chars().count() > MAX_WORDS {
                return Err(format!("A value can be at most {MAX_WORDS} characters"));
            }
        }
        // At any scale: a symbol may be placed where there is none yet.
        symbol.sketch(self, Some(4.0)).map(|_| ())
    }

    /// Its handle was pulled to `ratio` times as far: the value that changes.
    pub fn stretched(&self, known: &Symbols, ratio: f64) -> Option<(String, String)> {
        let symbol = self.symbol(known)?;
        let Second::Stretches(key) = &symbol.second else { return None };
        let v = symbol.value(key)?;
        let n = v.number.as_ref()?;
        let was = n.read(&v.label, self.values.get(key).unwrap_or(&v.start)).ok()?;
        let now = ((was * ratio / n.step).round() * n.step).clamp(n.min, n.max);
        (now != was).then(|| (key.clone(), now.to_string()))
    }

    /// The same again, with what counts one higher.
    pub fn next(&self, symbol: &Symbol) -> Self {
        let mut next = symbol.fresh();
        for v in &symbol.values {
            if let Some(t) = self.values.get(&v.key) {
                next.values.insert(v.key.clone(), if v.counts { one_more(t) } else { t.clone() });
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

    /// `check`, `sketch` and `next` with what SES comes with.
    fn none() -> Symbols {
        Symbols::default()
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
            s.check().unwrap_or_else(|e| panic!("{}: {e}", s.id));
            s.fresh().check(&none()).unwrap_or_else(|e| panic!("{}: {e}", s.id));
            assert_eq!(SHIPPED.iter().filter(|o| (&o.id, o.version) == (&s.id, s.version)).count(), 1);
        }
    }

    #[test]
    fn a_footing_is_the_same_size_on_a_plan_and_in_a_detail() {
        let four_ft = with("footing", &[("size", "48")]);
        // 1/4" = 1'-0" and 3/4" = 1'-0".
        for ft_per_in in [4.0, 4.0 / 3.0] {
            let s = four_ft.sketch(&none(), Some(ft_per_in)).unwrap();
            let p = line(&s);
            assert!(((p[1][0] - p[0][0]) / 72.0 * ft_per_in - 4.0).abs() < 1e-9);
            assert_eq!(words(&s), (&["F48".to_string()][..], 12.0));
        }
        assert_eq!(four_ft.sketch(&none(), None), Err("Needs a scale here".into()));
        assert!(with("beam-tag", &[]).sketch(&none(), None).is_ok(), "a tag is paper size");
    }

    #[test]
    fn a_drift_follows_its_values_and_its_handle() {
        // The Brown set's drift: 48 to 0 psf over 10 ft, at 1/4" = 1'-0".
        let drift = with("snow-drift", &[]);
        let s = drift.sketch(&none(), Some(4.0)).unwrap();
        assert_eq!((s.tip, line(&s)[3]), (Some(180.0), [0.0, 57.599999999999994]));
        assert_eq!(words(&s).0, ["Snow drift 48 to 0 psf", "10 ft"]);
        assert_eq!(drift.stretched(&none(), 1.27), Some(("width".into(), "12.5".into())));
        assert_eq!(drift.stretched(&none(), 1.001), None);
        let over = with("snow-drift", &[(FLIP, "1")]).sketch(&none(), Some(4.0)).unwrap();
        assert!(line(&over)[3][1] < 0.0);
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        assert!(with("snow-drift", &[("width", "wide")]).check(&none()).is_err());
        assert!(with("snow-drift", &[("width", "-4")]).check(&none()).is_err());
        assert!(Placed { version: 99, ..with("beam-tag", &[]) }.check(&none()).is_err());
    }

    #[test]
    fn the_next_tag_counts_on() {
        assert_eq!(with("beam-tag", &[("mark", "B2-9")]).next(all().find(|s| s.id == "beam-tag").unwrap()).values["mark"], "B2-10");
        assert_eq!(with("size-callout", &[("size", "F30")]).next(all().find(|s| s.id == "size-callout").unwrap()).values["size"], "F30");
        assert_eq!(one_more("RIDGE"), "RIDGE");
    }

    #[test]
    fn a_symbol_that_would_not_draw_is_not_kept() {
        let good = all().find(|s| s.id == "snow-drift").unwrap();
        let bad = |change: &dyn Fn(&mut Symbol)| {
            let mut s = good.clone();
            change(&mut s);
            s.check().unwrap_err()
        };
        assert!(bad(&|s| s.name = " ".into()).contains("name"));
        assert!(bad(&|s| s.parts.clear()).contains("draw"));
        assert!(bad(&|s| s.values[0].key = "ft".into()).contains("cannot be"));
        assert!(bad(&|s| s.values[1].key = "high".into()).contains("Two values"));
        assert!(bad(&|s| s.second = Second::Stretches("nothing".into())).contains("handle"));
        bad(&|s| s.parts.push(Part::Circle { at: ["0".into(), "0".into()], r: "heigth*2".into() }));
        assert!(bad(&|s| s.parts.push(Part::Circle { at: ["0".into(), "0".into()], r: "1e9".into() })).contains("off the sheet"));
    }
}
