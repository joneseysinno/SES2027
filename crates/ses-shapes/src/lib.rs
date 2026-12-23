//! Shapes you pick by name (ADR 0032): AISC steel shapes and dressed
//! lumber. Each has an outline (what the drafting window draws) and
//! section properties (what a check will use).
//!
//! Names are typed the way people write them: `W12x26`, `W12X26`,
//! `HSS6x6x1/4`, `HSS6.625x.280`, `L4x4x1/2`, `C10x15.3`, `Pipe4STD`,
//! `2x10`, `6x6`. All sizes are inches.
//!
//! Steel values are the AISC Shapes Database's, as packaged by steelpy
//! 1.1.1 (Apache-2.0); see `data/README.md`. Lumber is the NDS standard
//! dressed size (dry): 2x and 4x dimension lumber 1/2" under up to 6",
//! 3/4" under from 8"; timbers (5" and up both ways) 1/2" under.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Which kind of shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Family {
    W,
    HP,
    S,
    M,
    C,
    MC,
    L,
    /// Rectangular and square HSS.
    Hss,
    /// Round HSS.
    HssRound,
    Pipe,
    /// Sawn lumber, dressed.
    Lumber,
}

/// The outline across the member, in inches, with its box corner at 0, 0:
/// `x` across (the width), `y` up (the depth).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Outline {
    /// W, HP, S, M: flanges `bf` x `tf`, web `tw`, depth `d` (no fillets).
    I { d: f64, bf: f64, tw: f64, tf: f64 },
    /// C, MC: the web on the left.
    Channel { d: f64, bf: f64, tw: f64, tf: f64 },
    /// L: the long leg `d` up the left, the leg `b` along the bottom.
    Angle { d: f64, b: f64, t: f64 },
    /// Rectangular HSS: height `ht`, width `b`, design wall `t` (sharp
    /// corners).
    Tube { ht: f64, b: f64, t: f64 },
    /// Round HSS and pipe: outside diameter, design wall.
    Round { od: f64, t: f64 },
    /// Solid rectangle (lumber): width `b`, depth `d`.
    Rect { b: f64, d: f64 },
}

impl Outline {
    /// Width (across) and depth (up).
    pub fn size(&self) -> (f64, f64) {
        match *self {
            Outline::I { d, bf, .. } | Outline::Channel { d, bf, .. } => (bf, d),
            Outline::Angle { d, b, .. } => (b, d),
            Outline::Tube { ht, b, .. } => (b, ht),
            Outline::Round { od, .. } => (od, od),
            Outline::Rect { b, d } => (b, d),
        }
    }

    /// The outside as corners (counter-clockwise), and the inside of a
    /// tube; None for round ones (draw them as circles).
    pub fn corners(&self) -> Option<(Corners, Option<Corners>)> {
        let rect =
            |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        Some(match *self {
            Outline::I { d, bf, tw, tf } => {
                let (a, b) = ((bf - tw) / 2.0, (bf + tw) / 2.0);
                (
                    vec![
                        [0.0, 0.0],
                        [bf, 0.0],
                        [bf, tf],
                        [b, tf],
                        [b, d - tf],
                        [bf, d - tf],
                        [bf, d],
                        [0.0, d],
                        [0.0, d - tf],
                        [a, d - tf],
                        [a, tf],
                        [0.0, tf],
                    ],
                    None,
                )
            }
            Outline::Channel { d, bf, tw, tf } => (
                vec![
                    [0.0, 0.0],
                    [bf, 0.0],
                    [bf, tf],
                    [tw, tf],
                    [tw, d - tf],
                    [bf, d - tf],
                    [bf, d],
                    [0.0, d],
                ],
                None,
            ),
            Outline::Angle { d, b, t } => (
                vec![[0.0, 0.0], [b, 0.0], [b, t], [t, t], [t, d], [0.0, d]],
                None,
            ),
            Outline::Tube { ht, b, t } => (rect(0.0, 0.0, b, ht), Some(rect(t, t, b - t, ht - t))),
            Outline::Rect { b, d } => (rect(0.0, 0.0, b, d), None),
            Outline::Round { .. } => return None,
        })
    }
}

/// Corners of an outline (inches).
pub type Corners = Vec<[f64; 2]>;

/// Section properties, inches (and plf). About x is the strong axis (the
/// depth up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Props {
    /// Pounds per foot; None for lumber (it depends on the species).
    pub weight: Option<f64>,
    pub area: f64,
    pub ix: f64,
    pub sx: f64,
    pub zx: f64,
    pub rx: f64,
    pub iy: f64,
    pub sy: f64,
    pub zy: f64,
    pub ry: f64,
    pub j: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// As people write it: `W12x26`, `HSS6x6x1/4`, `2x10`.
    pub name: String,
    pub family: Family,
    pub outline: Outline,
    pub props: Props,
}

impl Section {
    /// The sizes it is listed with: `W10`, `L4x4`, `HSS6x6`, `2x`.
    pub fn series(&self) -> &str {
        let n = self.name.as_str();
        let cut = match self.family {
            Family::L | Family::Hss | Family::HssRound => n.rfind(['x', 'X']),
            Family::Pipe => Some(4),
            Family::Lumber => return n.split_inclusive('x').next().unwrap_or(n),
            _ => n.find(['x', 'X']),
        };
        cut.and_then(|i| n.get(..i)).unwrap_or(n)
    }
}

const FILES: [(Family, &str); 10] = [
    (Family::W, include_str!("../data/w.csv")),
    (Family::HP, include_str!("../data/hp.csv")),
    (Family::S, include_str!("../data/s.csv")),
    (Family::M, include_str!("../data/m.csv")),
    (Family::C, include_str!("../data/c.csv")),
    (Family::MC, include_str!("../data/mc.csv")),
    (Family::L, include_str!("../data/l.csv")),
    (Family::Hss, include_str!("../data/hss.csv")),
    (Family::HssRound, include_str!("../data/hss_r.csv")),
    (Family::Pipe, include_str!("../data/pipe.csv")),
];

/// Every steel shape, in the database's order (heaviest first per family).
pub fn steel() -> &'static [Section] {
    static ALL: OnceLock<Vec<Section>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out = Vec::new();
        for (family, text) in FILES {
            let mut lines = text.lines();
            let head: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
            for line in lines.filter(|l| !l.trim().is_empty()) {
                let cells: Vec<&str> = line.split(',').collect();
                let get = |c: &str| -> f64 {
                    head.iter()
                        .position(|h| *h == c)
                        .and_then(|i| cells.get(i))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0.0)
                };
                let outline = match family {
                    Family::W | Family::HP | Family::S | Family::M => Outline::I {
                        d: get("d"),
                        bf: get("bf"),
                        tw: get("tw"),
                        tf: get("tf"),
                    },
                    Family::C | Family::MC => Outline::Channel {
                        d: get("d"),
                        bf: get("bf"),
                        tw: get("tw"),
                        tf: get("tf"),
                    },
                    // The table's `b` is the long leg (its Ix is about the
                    // axis square to it); ours stands up.
                    Family::L => Outline::Angle {
                        d: get("b"),
                        b: get("d"),
                        t: get("t"),
                    },
                    Family::Hss => Outline::Tube {
                        ht: get("Ht"),
                        b: get("B"),
                        t: get("tdes"),
                    },
                    Family::HssRound | Family::Pipe => Outline::Round {
                        od: get("OD"),
                        t: get("tdes"),
                    },
                    Family::Lumber => continue,
                };
                let props = Props {
                    weight: Some(get("weight")),
                    area: get("area"),
                    ix: get("Ix"),
                    sx: get("Sx"),
                    zx: get("Zx"),
                    rx: get("rx"),
                    iy: get("Iy"),
                    sy: get("Sy"),
                    zy: get("Zy"),
                    ry: get("ry"),
                    j: get("J"),
                };
                out.push(Section {
                    name: pretty(cells[0], family),
                    family,
                    outline,
                    props,
                });
            }
        }
        out
    })
}

/// The database's name as people write it.
fn pretty(raw: &str, family: Family) -> String {
    let fractions = matches!(family, Family::L | Family::Hss | Family::Pipe);
    let parts: Vec<String> = raw
        .split('X')
        .map(|p| {
            if !fractions {
                return match p.strip_prefix("0_") {
                    Some(rest) => format!(".{rest}"),
                    None => p.replace('_', "."),
                };
            }
            // 1_3_8 = 1-3/8, 1_4 = 1/4, 5_8 = 5/8
            let bits: Vec<&str> = p.split('_').collect();
            match bits.as_slice() {
                [w, n, d] => format!("{w}-{n}/{d}"),
                [n, d] => format!("{n}/{d}"),
                _ => p.to_string(),
            }
        })
        .collect();
    let s = parts.join("x");
    match family {
        Family::Pipe => s.replacen("PIPE", "Pipe", 1),
        _ => s,
    }
}

/// A name, folded so that the ways people type it match.
fn fold(name: &str) -> String {
    name.trim()
        .to_ascii_uppercase()
        .replace(['×', '*'], "X")
        .replace(' ', "")
        .replace(['/', '.', '_', '-'], "_")
        .replace("X0_", "X_")
}

/// The shape with this name, steel or lumber.
pub fn find(name: &str) -> Option<Section> {
    let key = fold(name);
    if key.is_empty() {
        return None;
    }
    static INDEX: OnceLock<std::collections::HashMap<String, usize>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        steel()
            .iter()
            .enumerate()
            .map(|(i, s)| (fold(&s.name), i))
            .collect()
    });
    if let Some(&i) = index.get(&key) {
        return Some(steel()[i].clone());
    }
    lumber(name)
}

/// The sawn sizes a yard stocks, as [`find`] knows them.
pub fn lumber_names() -> Vec<String> {
    let mut out = Vec::new();
    for t in [1, 2, 3, 4, 6, 8] {
        for w in [2, 3, 4, 6, 8, 10, 12, 14, 16] {
            if w >= t {
                out.push(format!("{t}x{w}"));
            }
        }
    }
    out
}

/// Names starting with what was typed, for suggestions (steel then
/// lumber, at most `limit`).
pub fn suggest(typed: &str, limit: usize) -> Vec<String> {
    let key = fold(typed);
    let mut out: Vec<String> = steel()
        .iter()
        .filter(|s| fold(&s.name).starts_with(&key))
        .map(|s| s.name.clone())
        .take(limit)
        .collect();
    if out.len() < limit {
        let more = lumber_names().into_iter().filter(|n| fold(n).starts_with(&key));
        out.extend(more.take(limit - out.len()));
    }
    out
}

/// Dressed size of a nominal dimension (inches), NDS standard sizes.
pub fn dressed(nominal: u32, timber: bool) -> f64 {
    let n = nominal as f64;
    if timber {
        return n - 0.5;
    }
    match nominal {
        1 => 0.75,
        2..=7 => n - 0.5,
        _ => n - 0.75,
    }
}

/// Sawn lumber by nominal size: `2x10`, `4x4`, `6x8`. The first number is
/// the thickness (across), the second the width (up, as a joist stands).
pub fn lumber(name: &str) -> Option<Section> {
    let t = name.trim().to_ascii_lowercase().replace(['×', ' '], "x");
    let (a, b) = t.split_once('x')?;
    let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
    if !(1..=16).contains(&a) || !(2..=16).contains(&b) {
        return None;
    }
    let timber = a >= 5 && b >= 5;
    let (w, d) = (dressed(a, timber), dressed(b, timber));
    let area = w * d;
    let (ix, iy) = (w * d.powi(3) / 12.0, d * w.powi(3) / 12.0);
    let (long, short) = (w.max(d), w.min(d));
    Some(Section {
        name: format!("{a}x{b}"),
        family: Family::Lumber,
        outline: Outline::Rect { b: w, d },
        props: Props {
            weight: None,
            area,
            ix,
            sx: w * d * d / 6.0,
            zx: w * d * d / 4.0,
            rx: d / 12f64.sqrt(),
            iy,
            sy: d * w * w / 6.0,
            zy: d * w * w / 4.0,
            ry: w / 12f64.sqrt(),
            // Saint-Venant, thin rectangle approximation.
            j: long
                * short.powi(3)
                * (1.0 / 3.0 - 0.21 * short / long * (1.0 - short.powi(4) / (12.0 * long.powi(4)))),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_listed_by_series() {
        for (name, series) in [
            ("W10x22", "W10"),
            ("L4x4x1/2", "L4x4"),
            ("HSS6x6x1/4", "HSS6x6"),
            ("C10x15.3", "C10"),
            ("Pipe4STD", "Pipe"),
            ("2x10", "2x"),
        ] {
            assert_eq!(find(name).unwrap().series(), series);
        }
        assert!(lumber_names().iter().all(|n| lumber(n).is_some()));
    }

    #[test]
    fn steel_matches_the_aisc_database() {
        let w = find("W12x26").unwrap();
        assert_eq!(w.name, "W12x26");
        assert_eq!(
            w.outline,
            Outline::I {
                d: 12.2,
                bf: 6.49,
                tw: 0.23,
                tf: 0.38
            }
        );
        assert_eq!(w.props.ix, 204.0);
        assert_eq!(w.props.weight, Some(26.0));
        assert_eq!(find("w12 X 26").unwrap().name, "W12x26");
        assert_eq!(find("HSS6x6x1/4").unwrap().name, "HSS6x6x1/4");
        assert_eq!(
            find("HSS6X6X1/4").unwrap().outline,
            Outline::Tube {
                ht: 6.0,
                b: 6.0,
                t: 0.233
            }
        );
        assert_eq!(find("HSS6.625x.280").unwrap().name, "HSS6.625x.280");
        assert_eq!(find("L4x4x1/2").unwrap().outline.size(), (4.0, 4.0));
        // The long leg stands, as its published Ix says.
        assert_eq!(find("L8x6x1").unwrap().outline.size(), (6.0, 8.0));
        assert_eq!(find("L12x12x1-3/8").unwrap().name, "L12x12x1-3/8");
        assert_eq!(find("C10x15.3").unwrap().family, Family::C);
        assert_eq!(find("Pipe4STD").unwrap().family, Family::Pipe);
        assert!(find("W12x27").is_none());
        // Every family loaded.
        let n = steel().len();
        assert!(n > 1300, "{n}");
        for s in steel() {
            let (w, d) = s.outline.size();
            assert!(w > 0.0 && d > 0.0, "{} has no size", s.name);
            assert_eq!(
                find(&s.name).as_ref().map(|x| &x.name),
                Some(&s.name),
                "{}",
                s.name
            );
        }
    }

    #[test]
    fn lumber_is_dressed() {
        let j = find("2x10").unwrap();
        assert_eq!(j.outline, Outline::Rect { b: 1.5, d: 9.25 });
        assert_eq!(j.props.area, 13.875);
        assert!((j.props.sx - 21.390625).abs() < 1e-9);
        assert_eq!(
            lumber("4x4").unwrap().outline,
            Outline::Rect { b: 3.5, d: 3.5 }
        );
        assert_eq!(
            lumber("6x8").unwrap().outline,
            Outline::Rect { b: 5.5, d: 7.5 }
        );
        assert_eq!(lumber("2x6").unwrap().outline.size(), (1.5, 5.5));
        assert_eq!(lumber("1x4").unwrap().outline.size(), (0.75, 3.5));
        assert!(lumber("2x40").is_none());
    }

    #[test]
    fn outlines_close_and_suggest() {
        let (outer, inner) = find("HSS8x4x1/2").unwrap().outline.corners().unwrap();
        assert_eq!(outer.len(), 4);
        assert_eq!(inner.unwrap()[0], [0.465, 0.465]);
        assert_eq!(
            find("W8x10").unwrap().outline.corners().unwrap().0.len(),
            12
        );
        let s = suggest("W12x", 5);
        assert_eq!(s.len(), 5);
        assert!(s.iter().all(|n| n.starts_with("W12x")));
        assert!(suggest("2x1", 9).contains(&"2x10".to_string()));
    }
}
