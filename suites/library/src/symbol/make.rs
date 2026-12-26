//! What the screen that makes a symbol does to it (ADR 0220): no formula
//! has to be typed to draw at real size, or to let a value set a length.

use std::collections::BTreeMap;

use ses_formula::{Expr, eval_finite};

use super::{Ink, Part, Second, Symbol, Symbols, Value};
use crate::markup::{MarkKind, Shape};

impl Part {
    /// Give its plain numbers the other basis, the same size where a foot
    /// is `ft` points. What is a formula stays as written.
    pub fn rebase(&mut self, real: bool, ft: f64) {
        for f in self.formulas_mut() {
            match Plain::read(f) {
                Some(Plain::Paper(n)) if real => *f = Plain::Real(n / ft).write(),
                Some(Plain::Real(n)) if !real => *f = Plain::Paper(n * ft).write(),
                _ => {}
            }
        }
    }

    /// Real size, paper size, or neither when formulas decide or both are used.
    pub fn is_real(&self) -> Option<bool> {
        let mut all = self.formulas().filter(|f| f.trim() != "0").map(|f| Plain::read(f).map(|p| matches!(p, Plain::Real(_))));
        let Some(first) = all.next() else { return Some(false) };
        if all.all(|b| b == first) { first } else { None }
    }

    /// The places along (0) or across (1) the symbol. A circle's size is both.
    fn way(&mut self, across: usize) -> Vec<&mut String> {
        match self {
            Self::Line { points, .. } => points.iter_mut().map(|p| &mut p[across]).collect(),
            Self::Circle { r, .. } => vec![r],
            Self::Words { at, .. } => vec![&mut at[across]],
        }
    }
}

/// The value that sets a part's length along (0) or across (1), when one does.
pub fn follows(symbol: &Symbol, part: usize, across: usize) -> Option<&Value> {
    let mut part = symbol.parts.get(part)?.clone();
    let mut all = part.way(across).into_iter().filter(|f| f.trim() != "0").map(|f| {
        let names = Expr::parse(f).ok()?.names();
        let mut known = symbol.values.iter().filter(|v| names.contains(v.key.as_str()));
        known.next().filter(|_| known.next().is_none()).map(|v| v.key.clone())
    });
    let first = all.next()??;
    all.all(|k| k.as_ref() == Some(&first)).then(|| symbol.value(&first))?
}

/// Let a value set how long a part is along (0) or across (1), from where it
/// is drawn now, or let go of it. Words keep to the edge they stand past.
pub fn follow(symbol: &mut Symbol, part: usize, across: usize, key: Option<&str>, ft: f64) -> Result<(), String> {
    let mut numbers: BTreeMap<String, f64> = [("ft".to_string(), ft)].into();
    for v in &symbol.values {
        if let Some(n) = &v.number {
            numbers.insert(v.key.clone(), n.read(&v.label, &v.start)?);
        }
    }
    let one = match key {
        Some(k) => {
            let v = symbol.value(k).filter(|v| v.number.is_some()).ok_or("Only a number can set a length")?;
            let one = symbol.reach(&v.key);
            let long = eval_finite(&one, &numbers)?;
            if long <= 0.0 {
                return Err(format!("{} starts at zero, so there is no length to go by", v.label));
            }
            Some((one, long))
        }
        None => None,
    };
    let part = symbol.parts.get_mut(part).ok_or("There is no such part")?;
    let (real, words, round) = (part.is_real() == Some(true), matches!(part, Part::Words { .. }), matches!(part, Part::Circle { .. }));
    let mut places = part.way(across);
    let at = places.iter().map(|f| eval_finite(f, &numbers)).collect::<Result<Vec<_>, _>>()?;
    let Some((one, long)) = one else {
        // Real size stays real size.
        let scaled = real || places.iter().any(|f| Expr::parse(f).is_ok_and(|e| e.names().contains("ft")));
        for (f, n) in places.iter_mut().zip(at) {
            **f = if scaled { Plain::Real(n / ft).write() } else { Plain::Paper(n).write() };
        }
        return Ok(());
    };
    let spread = at.iter().copied().fold(f64::MIN, f64::max) - at.iter().copied().fold(f64::MAX, f64::min);
    let whole = if round { 2.0 * at[0] } else if words { long } else { spread };
    if whole <= 0.0 {
        return Err("It has no length that way".into());
    }
    for (f, n) in places.iter_mut().zip(at) {
        let past = n.abs() - long / 2.0;
        **f = if words && past >= 0.0 {
            let sign = if n < 0.0 { "-" } else { "" };
            format!("{sign}0.5*{one} {} {}", if n < 0.0 { "-" } else { "+" }, tidy(past, 10.0))
        } else {
            let share = tidy(n / whole, 1000.0);
            if share == "0" { share } else { format!("{share}*{one}") }
        };
    }
    Ok(())
}

/// A value's name in formulas, from its label: `Pad width` is `pad_width`.
pub fn key_for(label: &str, taken: &[Value]) -> String {
    let mut key: String = label.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    while key.contains("__") {
        key = key.replace("__", "_");
    }
    let key = key.trim_matches('_').to_string();
    let key = if key.starts_with(|c: char| c.is_ascii_alphabetic()) && !["ft", "pi", super::FLIP].contains(&key.as_str()) { key } else { format!("v_{key}") };
    let free = |k: &str| taken.iter().all(|v| v.key != k);
    if free(&key) { key } else { (2..).map(|n| format!("{key}_{n}")).find(|k| free(k)).unwrap_or_default() }
}

/// Points on a cloud's edge, close enough to read as one.
fn cloud(a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    let (l, t, r, b) = (a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1]));
    let corners = [[l, t], [r, t], [r, b], [l, b], [l, t]];
    let mut out = Vec::new();
    for w in corners.windows(2) {
        let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let long = dx.hypot(dy);
        // As sheet.js draws them, but no more than a symbol can hold.
        let n = (long / 13.0).round().clamp(1.0, 40.0);
        for i in 0..n as usize {
            for k in 0..4 {
                let s = f64::from(k) / 4.0;
                let (along, out_by) = ((i as f64 + s) / n, 1.2 * long / n * s * (1.0 - s));
                out.push([w[0][0] + dx * along + dy / long.max(1e-9) * out_by, w[0][1] + dy * along - dx / long.max(1e-9) * out_by]);
            }
        }
    }
    out
}

/// A new symbol from marks on a sheet, about their middle: real size where
/// the sheet has a scale. Words keep their height. `length` reads a dimension.
pub fn from_marks(shapes: &[Shape], known: &Symbols, ft_per_in: Option<f64>, length: impl Fn(&[[f64; 2]]) -> String) -> Result<Symbol, String> {
    let mut inks: Vec<Ink> = Vec::new();
    let line = |points: Vec<[f64; 2]>, closed, arrow| Ink::Line { points, closed, arrow };
    for s in shapes {
        let p = &s.points;
        let ends = (p.first().copied(), p.get(1).copied());
        let says = |at: [f64; 2], text: &str| Ink::Words { at, rows: text.lines().map(str::to_string).collect(), size: 12.0, boxed: false };
        match (s.kind, ends) {
            (MarkKind::Pen | MarkKind::Highlight, (_, Some(_))) => inks.push(line(thin(p), false, false)),
            (MarkKind::Cloud, (Some(a), Some(b))) => {
                inks.push(line(cloud(a, b), true, false));
                if !s.text.is_empty() {
                    inks.push(says([(a[0] + b[0]) / 2.0, a[1].max(b[1]) + 17.0], &s.text));
                }
            }
            (MarkKind::Arrow, (Some(a), Some(b))) => {
                inks.push(line(vec![a, b], false, true));
                if !s.text.is_empty() {
                    inks.push(says([a[0], a[1] + 13.0], &s.text));
                }
            }
            (MarkKind::Dimension, (Some(a), Some(b))) => {
                inks.push(line(vec![a, b], false, false));
                inks.push(says([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], format!("{} {}", length(p), s.text).trim()));
            }
            (MarkKind::Text, (Some(a), b)) => {
                // Stored by its corner, where a symbol's words have a middle.
                let wide = s.text.lines().map(|l| l.chars().count()).max().unwrap_or(1) as f64 * 7.0;
                let mid = [a[0] + wide / 2.0, a[1] + 8.0 * s.text.lines().count().max(1) as f64];
                if let Some(b) = b {
                    inks.push(line(vec![mid, b], false, true));
                }
                let mut w = says(mid, &s.text);
                if let Ink::Words { boxed, .. } = &mut w {
                    *boxed = true;
                }
                inks.push(w);
            }
            (MarkKind::Symbol, (Some(a), b)) => {
                let Some(placed) = &s.symbol else { continue };
                let sketch = placed.sketch(known, ft_per_in)?;
                let turn = b.filter(|_| sketch.tip.is_some()).map_or(0.0, |b| (b[1] - a[1]).atan2(b[0] - a[0]));
                let put = |[x, y]: [f64; 2]| [a[0] + x * turn.cos() - y * turn.sin(), a[1] + x * turn.sin() + y * turn.cos()];
                if let (None, Some(b)) = (sketch.tip, b) {
                    inks.push(line(vec![a, b], false, true));
                }
                inks.extend(sketch.parts.into_iter().map(|i| match i {
                    Ink::Line { points, closed, arrow } => line(points.into_iter().map(put).collect(), closed, arrow),
                    Ink::Circle { at, r } => Ink::Circle { at: put(at), r },
                    Ink::Words { at, rows, size, boxed } => Ink::Words { at: put(at), rows, size, boxed },
                }));
            }
            _ => {}
        }
    }
    let reach: Vec<[f64; 2]> = inks
        .iter()
        .flat_map(|i| match i {
            Ink::Line { points, .. } => points.clone(),
            Ink::Circle { at, r } => vec![[at[0] - r, at[1] - r], [at[0] + r, at[1] + r]],
            Ink::Words { at, .. } => vec![*at],
        })
        .collect();
    if reach.is_empty() {
        return Err("There are no marks in that box".into());
    }
    let mid = |i: usize| (reach.iter().map(|p| p[i]).fold(f64::MAX, f64::min) + reach.iter().map(|p| p[i]).fold(f64::MIN, f64::max)) / 2.0;
    let from = [mid(0), mid(1)];
    let size = |n: f64| ft_per_in.map_or(Plain::Paper(n), |s| Plain::Real(n * s / 72.0)).write();
    let place = |p: [f64; 2]| [size(p[0] - from[0]), size(p[1] - from[1])];
    let parts = inks
        .into_iter()
        .map(|i| match i {
            Ink::Line { points, closed, arrow } => Part::Line { points: points.into_iter().map(place).collect(), closed, arrow },
            Ink::Circle { at, r } => Part::Circle { at: place(at), r: size(r) },
            Ink::Words { at, rows, size, boxed } => Part::Words { at: place(at), rows, size, boxed },
        })
        .collect();
    Ok(Symbol { id: String::new(), version: 0, name: String::new(), second: Second::Turns, flips: false, values: vec![], parts })
}

/// A pen line has thousands of points; a symbol does with 150.
fn thin(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let every = p.len().div_ceil(150).max(1);
    let last = p.len().saturating_sub(1);
    p.iter().enumerate().filter(|(i, _)| i % every == 0 || *i == last).map(|(_, q)| *q).collect()
}

/// `n` to so many parts of one, with no `-0`.
fn tidy(n: f64, to: f64) -> String {
    ((n * to).round() / to + 0.0).to_string()
}

/// A place that is only a number: points of paper, or feet of building.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Plain {
    Paper(f64),
    Real(f64),
}

impl Plain {
    fn read(f: &str) -> Option<Self> {
        let f = f.trim();
        match f.strip_suffix("*ft") {
            Some(n) => n.trim().parse().ok().map(Self::Real),
            None => f.parse().ok().map(Self::Paper),
        }
    }

    fn write(self) -> String {
        match self {
            Self::Paper(n) => tidy(n, 10.0),
            Self::Real(n) if (n * 1000.0).round() == 0.0 => "0".into(),
            Self::Real(n) => format!("{}*ft", tidy(n, 1000.0)),
        }
    }
}

/// Move a place by so many points of paper. None: a formula decides it.
pub fn nudge(place: &str, by: f64, ft: f64, real: bool) -> Option<String> {
    Some(match Plain::read(place)? {
        Plain::Real(n) => Plain::Real(n + by / ft).write(),
        Plain::Paper(n) if real => Plain::Real((n + by) / ft).write(),
        Plain::Paper(n) => Plain::Paper(n + by).write(),
    })
}

/// Give a value another name wherever the symbol uses it.
pub fn rename(symbol: &mut Symbol, old: &str, new: &str) {
    let swap = |f: &str| {
        let (mut out, mut word) = (String::new(), String::new());
        for c in f.chars().chain(['\0']) {
            if c.is_ascii_alphanumeric() || c == '_' {
                word.push(c);
                continue;
            }
            out.push_str(if word == old { new } else { &word });
            word.clear();
            if c != '\0' {
                out.push(c);
            }
        }
        out
    };
    for v in symbol.values.iter_mut().filter(|v| v.key == old) {
        v.key = new.to_string();
    }
    if matches!(&symbol.second, Second::Stretches(k) if k == old) {
        symbol.second = Second::Stretches(new.to_string());
    }
    for p in &mut symbol.parts {
        for f in p.formulas_mut() {
            *f = swap(f);
        }
        if let Part::Words { rows, .. } = p {
            for r in rows {
                *r = r.replace(&format!("{{{old}}}"), &format!("{{{new}}}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Number, all};
    use super::*;

    #[test]
    fn a_part_changes_from_paper_to_real_size_without_growing() {
        let mut s = all().find(|s| s.id == "footing").unwrap().clone();
        s.parts.push(Part::Circle { at: ["9".into(), "0".into()], r: "18".into() });
        let last = |s: &Symbol, ft_per_in| s.sketch(&s.fresh(), Some(ft_per_in)).unwrap().parts.pop().unwrap();
        let before = last(&s, 4.0);
        assert_eq!(s.parts.last().unwrap().is_real(), Some(false));
        s.parts.last_mut().unwrap().rebase(true, 18.0);
        assert_eq!(s.parts.last(), Some(&Part::Circle { at: ["0.5*ft".into(), "0".into()], r: "1*ft".into() }));
        assert_eq!((last(&s, 4.0), s.parts.last().unwrap().is_real()), (before, Some(true)));
        assert_eq!(last(&s, 2.0), Ink::Circle { at: [18.0, 0.0], r: 36.0 });
        assert_eq!(nudge("0.5*ft", 9.0, 18.0, true).as_deref(), Some("1*ft"));
        assert_eq!(nudge("10", -2.5, 18.0, false).as_deref(), Some("7.5"));
        assert_eq!(nudge("width*ft", 9.0, 18.0, true), None);
    }

    #[test]
    fn a_renamed_value_is_renamed_everywhere() {
        let mut s = all().find(|s| s.id == "snow-drift").unwrap().clone();
        let was = s.sketch(&s.fresh(), Some(4.0)).unwrap();
        rename(&mut s, "width", "w");
        s.check().unwrap();
        assert_eq!((s.second.clone(), s.sketch(&s.fresh(), Some(4.0)).unwrap()), (Second::Stretches("w".into()), was));
    }

    fn pad() -> Symbol {
        let side = Value { key: "side".into(), label: "Side".into(), start: "4".into(), counts: false, number: Some(Number { unit: "ft".into(), min: 1.0, max: 40.0, step: 0.5 }) };
        let corner = |x: &str, y: &str| [x.to_string(), y.to_string()];
        Symbol {
            id: "pad".into(), version: 1, name: "Pad".into(), second: Second::Turns, flips: false, values: vec![side],
            // Drawn by hand a little under 4 ft, with its tag above.
            parts: vec![
                Part::Line { points: vec![corner("-1.9*ft", "-1.9*ft"), corner("1.9*ft", "-1.9*ft"), corner("1.9*ft", "1.9*ft"), corner("-1.9*ft", "1.9*ft")], closed: true, arrow: false },
                Part::Words { at: corner("0", "-2.5*ft"), rows: vec!["P{side}".into()], size: 12.0, boxed: true },
            ],
        }
    }

    #[test]
    fn a_length_follows_a_value_with_no_formula_typed() {
        let mut s = pad();
        assert!(follows(&s, 0, 0).is_none());
        for (part, across) in [(0, 0), (0, 1), (1, 1)] {
            follow(&mut s, part, across, Some("side"), 18.0).unwrap();
            assert_eq!(follows(&s, part, across).map(|v| v.key.as_str()), Some("side"));
        }
        s.check().unwrap();
        // 4 ft on a plan and in a detail, 6 ft when it says 6, and the tag
        // stays 9 points of paper past the edge.
        let drawn = |side: &str, ft_per_in: f64| {
            let mut p = s.fresh();
            p.values.insert("side".into(), side.into());
            let k = s.sketch(&p, Some(ft_per_in)).unwrap().parts;
            let (Ink::Line { points, .. }, Ink::Words { at, .. }) = (&k[0], &k[1]) else { panic!() };
            ((points[1][0] - points[0][0]) * ft_per_in / 72.0, points[0][1] - at[1])
        };
        assert_eq!([drawn("4", 4.0), drawn("4", 4.0 / 3.0), drawn("6", 4.0)].map(|(a, b)| (a.round(), b.round())), [(4.0, 9.0), (4.0, 9.0), (6.0, 9.0)]);

        follow(&mut s, 0, 0, None, 18.0).unwrap();
        let Part::Line { points, .. } = &s.parts[0] else { panic!() };
        assert_eq!((points[1][0].as_str(), follows(&s, 0, 0)), ("2*ft", None));
    }

    #[test]
    fn marks_on_a_sheet_become_a_symbol_of_the_same_size() {
        let mark = |kind, points: Vec<[f64; 2]>, text: &str| Shape { kind, points, text: text.into(), color: "#d32f2f".into(), width: 1.5, symbol: None };
        let shapes = [mark(MarkKind::Cloud, vec![[100.0, 100.0], [172.0, 136.0]], ""), mark(MarkKind::Arrow, vec![[118.0, 118.0], [154.0, 118.0]], "")];
        for ft_per_in in [Some(4.0), None] {
            let mut s = from_marks(&shapes, &Symbols::default(), ft_per_in, |_| String::new()).unwrap();
            s.name = "Cloud".into();
            s.check().unwrap();
            assert_eq!(s.is_real_size(), ft_per_in.is_some());
            let k = s.sketch(&s.fresh(), ft_per_in).unwrap().parts;
            assert_eq!(k[1], Ink::Line { points: vec![[-18.0, 0.0], [18.0, 0.0]], closed: false, arrow: true });
        }
        assert!(from_marks(&[], &Symbols::default(), None, |_| String::new()).is_err());
    }

    #[test]
    fn a_label_gives_a_name_for_formulas() {
        let taken = pad().values;
        assert_eq!(["Pad width (ft)", "Side", "4 bars", "FT"].map(|l| key_for(l, &taken)), ["pad_width_ft", "side_2", "v_4_bars", "v_ft"]);
    }
}
