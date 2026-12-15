//! The whole set's words (ADR 0082): general notes rebuilt into headed,
//! numbered items, and what a note says a wall, floor, roof, header, deck
//! or footing is built of ("2x6 STUDS @ 16" O.C.", "18" FLOOR TRUSSES",
//! "7/16" OSB"). Labels drawn on a plan ("2x12 DF #2 @ 16"OC" beside a
//! floor) are read the same way, with where they sit.
//!
//! A sheet's text comes as pieces on baselines. A note column is a heading
//! at the left, numbers a little in, and text a little further in, with the
//! lines of one item stacked close under each other.

use crate::pdf::{Sheet, Text};
use serde::Serialize;

/// What a note is about, from its words and its heading's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Scope {
    ShearWall,
    ExteriorWall,
    InteriorWall,
    Wall,
    Header,
    Floor,
    Roof,
    Deck,
    Footing,
}

impl Scope {
    pub fn word(self) -> &'static str {
        match self {
            Scope::ShearWall => "shear wall",
            Scope::ExteriorWall => "exterior wall",
            Scope::InteriorWall => "interior wall",
            Scope::Wall => "wall",
            Scope::Header => "header",
            Scope::Floor => "floor",
            Scope::Roof => "roof",
            Scope::Deck => "deck",
            Scope::Footing => "footing",
        }
    }

    pub fn from_word(w: &str) -> Option<Scope> {
        [Scope::ShearWall, Scope::ExteriorWall, Scope::InteriorWall, Scope::Wall, Scope::Header, Scope::Floor, Scope::Roof, Scope::Deck, Scope::Footing].into_iter().find(|s| s.word() == w)
    }

    /// The narrower scope wins over the wider: a shear wall note over a
    /// wall note.
    pub fn narrowness(self) -> u8 {
        match self {
            Scope::ShearWall | Scope::ExteriorWall | Scope::InteriorWall => 2,
            _ => 1,
        }
    }
}

/// One numbered general note (or a heading's only paragraph).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub page: u32,
    /// "S-1", or "Page 3".
    pub sheet: String,
    pub heading: String,
    /// "4" for item 4; empty for a paragraph with no number.
    pub number: String,
    pub text: String,
    /// Where it starts on the sheet, pt.
    pub at: [f64; 2],
}

/// Words on a plan that say what something there is built of.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Label {
    pub text: String,
    /// Where it sits on the view, ft from the view's south-west corner.
    pub at: [f64; 2],
    pub assembly: Assembly,
}

/// What a note says something is built of.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Assembly {
    pub scope: Scope,
    /// Values in the keys the review panel and Build use: `stud_depth_in`,
    /// `stud_spacing_in`, `spacing_in`, `depth_in`, `framing`,
    /// `sheathing`, `material`, `header`.
    pub values: Vec<(String, String)>,
    /// The words it was read from.
    pub text: String,
}

/// A note's text, piece by piece: rows on one baseline joined, rows in one
/// column stacked into items under their heading.
pub fn general_notes(sheet: &Sheet) -> Vec<Note> {
    let label = crate::facts::sheet_label(sheet);
    let rows = rows(&sheet.texts);
    let mut taken = vec![false; rows.len()];
    let mut out = Vec::new();
    // Top to bottom, left to right.
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|a, b| rows[*b].y.total_cmp(&rows[*a].y).then(rows[*a].x.total_cmp(&rows[*b].x)));
    for &start in &order {
        if taken[start] {
            continue;
        }
        // A column: rows under this one, close below, starting near its x.
        let (x0, size) = (rows[start].x, rows[start].size);
        let mut col = vec![start];
        taken[start] = true;
        let mut y = rows[start].y;
        loop {
            let next = order.iter().copied().filter(|j| !taken[*j] && rows[*j].y < y && y - rows[*j].y < 3.2 * size && rows[*j].x > x0 - size && rows[*j].x < x0 + 7.0 * size && (rows[*j].size - size).abs() < 2.0).max_by(|a, b| rows[*a].y.total_cmp(&rows[*b].y));
            match next {
                Some(j) => {
                    taken[j] = true;
                    y = rows[j].y;
                    col.push(j);
                }
                None => break,
            }
        }
        if col.len() < 2 {
            continue;
        }
        // Items: a row that starts with a number starts one; a first row
        // without a number is the heading.
        let mut heading = String::new();
        let mut cur: Option<Note> = None;
        for (k, &j) in col.iter().enumerate() {
            let r = &rows[j];
            let (num, rest) = numbered(&r.text);
            if k == 0 && num.is_none() && is_heading(&r.text) {
                heading = r.text.trim().trim_end_matches(':').to_string();
                continue;
            }
            match (num, cur.as_mut()) {
                (Some(n), _) => {
                    out.extend(cur.take());
                    cur = Some(Note { page: sheet.page, sheet: label.clone(), heading: heading.clone(), number: n, text: rest.to_string(), at: [r.x, r.y] });
                }
                (None, Some(c)) => {
                    join(&mut c.text, &r.text);
                }
                (None, None) => {
                    cur = Some(Note { page: sheet.page, sheet: label.clone(), heading: heading.clone(), number: String::new(), text: r.text.trim().to_string(), at: [r.x, r.y] });
                }
            }
        }
        out.extend(cur);
    }
    // General notes are numbered; loose words on a detail are labels,
    // read with the detail or plan they sit on.
    out.retain(|n| !n.number.is_empty() && n.text.split_whitespace().count() >= 2);
    out
}

/// What the notes of a set say things are built of, each with the note.
pub fn assemblies(notes: &[Note]) -> Vec<(usize, Assembly)> {
    notes.iter().enumerate().filter_map(|(i, n)| read(&n.heading, &n.text, true).map(|a| (i, a))).collect()
}

/// A label on a plan read as an assembly: "2x12 DF #2 @ 16"OC" is floor
/// joists; "ICF WALL" a wall; "ROOF TRUSSES" the roof.
pub fn label(text: &str) -> Option<Assembly> {
    read("", text, false)
}

/// Read a note: its scope from its words and its heading's, the values
/// from its own words. A general note (`strict`) must name what it is
/// about ("FLOOR", "ROOF", "WALL"); a label on a plan may be only a member
/// and a spacing, about the framing it sits on. None when it names no
/// scope or gives no value.
pub fn read(heading: &str, text: &str, strict: bool) -> Option<Assembly> {
    let up = |s: &str| s.to_ascii_uppercase().replace(['\u{2019}', '\u{201d}'], "\"");
    let (hu, u) = (up(heading), up(text));
    let has = |w: &str| u.contains(w) || hu.contains(w);
    let joist = u.contains("JOIST") || u.contains("TJI");
    let toks: Vec<&str> = u.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).collect();
    let member = toks.iter().enumerate().find_map(|(i, t)| lumber(t).map(|(n, d)| (i, n, d)));
    let spacing = spacing(&u);
    let scope = if has("SHEAR WALL") || has("SHEARWALL") {
        Scope::ShearWall
    } else if has("EXTERIOR WALL") || has("EXT. WALL") {
        Scope::ExteriorWall
    } else if has("INTERIOR WALL") || has("PARTITION") {
        Scope::InteriorWall
    } else if has("HEADER") || has("LINTEL") {
        Scope::Header
    } else if has("DECK") && !has("ROOF DECK") {
        Scope::Deck
    } else if has("ROOF") || has("RAFTER") {
        Scope::Roof
    } else if has("FLOOR") || joist && !strict {
        Scope::Floor
    } else if has("FOOTING") || has("FTG") {
        Scope::Footing
    } else if has("WALL") || has("STUD") {
        Scope::Wall
    } else if member.is_some() && spacing.is_some() && !strict {
        // "2x12 DF #2 @ 16" OC" on a plan: the framing over it.
        Scope::Floor
    } else {
        return None;
    };
    let mut values: Vec<(String, String)> = Vec::new();
    let mut put = |k: &str, v: String| {
        if !values.iter().any(|(x, _)| x == k) {
            values.push((k.to_string(), v));
        }
    };
    let walls = matches!(scope, Scope::Wall | Scope::ExteriorWall | Scope::InteriorWall | Scope::ShearWall);
    // Values come from the note's own words, not its heading's.
    let own = |w: &str| u.contains(w);
    if walls {
        // What a wall is made of is said where it is drawn (a label, a
        // wall type); a general note naming ICF is a specification.
        if !strict && (own("ICF") || own("CMU")) {
            put("material", if own("ICF") { "ICF".into() } else { "CMU".into() });
        }
        if let Some((_, 1, d)) = member.filter(|m| own("STUD") || m.2 >= 3.5) {
            put("stud_depth_in", fmt(d));
        }
        if let Some(s) = spacing.filter(|_| own("STUD") || member.is_some()) {
            put("stud_spacing_in", fmt(s));
        }
    }
    match scope {
        Scope::Floor | Scope::Roof | Scope::Deck => {
            if own("TRUSS") {
                put("framing", "trusses".into());
            } else if joist || member.is_some() {
                put("framing", if scope == Scope::Roof && own("RAFTER") { "rafters".into() } else { "joists".into() });
            }
            // "18" FLOOR TRUSSES", "11-7/8 TJI", "2x12": the first one named
            // ("2x12 OR 11-7/8 TJI" is a 2x12 unless someone says otherwise).
            let sawn = member.map(|(i, _, d)| (toks[..i].iter().map(|t| t.len() + 1).sum::<usize>(), d));
            let made = depth_before(&u, &["TRUSS", "TJI", "I-JOIST", "JOIST"]);
            match (sawn, made) {
                (Some((at, d)), Some((at2, _))) if at < at2 => put("depth_in", fmt(d)),
                (_, Some((_, d))) => put("depth_in", fmt(d)),
                (Some((_, d)), None) => put("depth_in", fmt(d)),
                _ => {}
            }
            if let Some(s) = spacing {
                put("spacing_in", fmt(s));
            }
        }
        Scope::Header => {
            if let Some((_, n, d)) = member {
                put("header", format!("{n}-2x{}", nominal(d)));
                put("depth_in", fmt(d));
            }
        }
        _ => {}
    }
    if let Some(t) = sheathing(&u) {
        put("sheathing", t);
    }
    (!values.is_empty()).then(|| Assembly { scope, values, text: text.trim().to_string() })
}

fn fmt(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    format!("{r}")
}

/// "2x6" -> (1, 5.5); "2-2X8" -> (2, 7.25); "(2) 2x10" reads as one ply
/// here (the count is in another token). Actual depth, in.
fn lumber(t: &str) -> Option<(u32, f64)> {
    let t = t.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
    let (plies, rest) = match t.split_once('-') {
        Some((n, r)) if n.parse::<u32>().is_ok() && r.starts_with("2X") => (n.parse().ok()?, r),
        _ => (1, t),
    };
    let d: u32 = rest.strip_prefix("2X")?.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok()?;
    let actual = match d {
        4 => 3.5,
        6 => 5.5,
        8 => 7.25,
        10 => 9.25,
        12 => 11.25,
        14 => 13.25,
        _ => return None,
    };
    Some((plies, actual))
}

fn nominal(actual: f64) -> u32 {
    (actual + 0.75).round() as u32
}

/// "@ 16" O.C.", "AT 24" OC", "16"OC": the spacing, in.
fn spacing(u: &str) -> Option<f64> {
    let b = u.as_bytes();
    let mut i = 0;
    while let Some(p) = u[i..].find("OC").or_else(|| u[i..].find("O.C")) {
        let at = i + p;
        // The number just before, past a quote and spaces.
        let mut j = at;
        while j > 0 && matches!(b[j - 1], b' ' | b'"' | b'\'') {
            j -= 1;
        }
        let end = j;
        while j > 0 && (b[j - 1].is_ascii_digit() || b[j - 1] == b'.') {
            j -= 1;
        }
        if let Ok(v) = u[j..end].parse::<f64>()
            && (8.0..=48.0).contains(&v)
        {
            // Framing at a spacing, not nails, bolts or straps: the words
            // just before name a member.
            let near: Vec<&str> = u[..j].split_whitespace().rev().take(6).collect();
            let fastener = near.iter().any(|t| {
                let t = t.trim_matches(|c: char| !c.is_ascii_alphanumeric());
                t.ends_with('D') && t.len() <= 3 && t[..t.len() - 1].chars().all(|c| c.is_ascii_digit()) || ["NAIL", "NAILS", "BOLT", "BOLTS", "A.B", "SCREW", "SCREWS", "STRAP", "H2.5", "LTS12"].iter().any(|w| t == *w || t.starts_with("SIMPSON"))
            });
            let framing = near.iter().any(|t| ["STUD", "STUDS", "JOIST", "JOISTS", "TRUSS", "TRUSSES", "RAFTER", "RAFTERS", "TJI", "OC", "#2", "DF"].iter().any(|w| t.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '#') == *w) || lumber(t).is_some() || t.parse::<u32>().is_ok());
            if !fastener && framing {
                return Some(v);
            }
        }
        i = at + 2;
    }
    None
}

/// A depth written before a member word: "18" FLOOR TRUSSES", "11-7/8 TJI".
fn depth_before(u: &str, words: &[&str]) -> Option<(usize, f64)> {
    let w = words.iter().filter_map(|w| u.find(w)).min()?;
    let toks: Vec<&str> = u[..w].split_whitespace().collect();
    toks.iter().rev().take(3).find_map(|t| {
        let at = u[..w].rfind(t).unwrap_or(0);
        let t = t.trim_end_matches('"');
        let v = match t.split_once('-') {
            Some((a, f)) => a.parse::<f64>().ok()? + frac(f)?,
            None => t.parse::<f64>().ok()?,
        };
        (6.0..=36.0).contains(&v).then_some((at, v))
    })
}

fn frac(f: &str) -> Option<f64> {
    let (a, b) = f.split_once('/')?;
    Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)
}

/// "7/16" OSB", "1/2" PLYWOOD", "3/4" T&G".
fn sheathing(u: &str) -> Option<String> {
    let toks: Vec<&str> = u.split_whitespace().collect();
    for (i, t) in toks.iter().enumerate() {
        let n = t.trim_end_matches('"');
        if frac(n).is_some_and(|v| v > 0.2 && v < 1.25) {
            let what = toks.get(i + 1..(i + 4).min(toks.len())).unwrap_or(&[]).join(" ");
            for m in ["OSB", "PLYWOOD", "T&G", "SHEATHING"] {
                if what.contains(m) {
                    return Some(format!("{n}\" {}", if m == "T&G" { "T&G plywood" } else if m == "SHEATHING" { "sheathing" } else { m }).replace("PLYWOOD", "plywood"));
                }
            }
        }
    }
    None
}

/// "4." / "13.1." / "10" at the start: (number, rest).
fn numbered(s: &str) -> (Option<String>, &str) {
    let t = s.trim_start();
    let end = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
    let head = &t[..end];
    if head.is_empty() || !head.chars().next().is_some_and(|c| c.is_ascii_digit()) || !head.ends_with('.') && end != t.len() && !t[end..].starts_with(' ') {
        return (None, s);
    }
    // "18" FLOOR TRUSSES" is not item 18.
    if !head.ends_with('.') && end < t.len() {
        return (None, s);
    }
    (Some(head.trim_end_matches('.').to_string()), t[end..].trim_start())
}

fn is_heading(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() < 60 && t.chars().filter(|c| c.is_ascii_alphabetic()).all(|c| c.is_ascii_uppercase())
}

fn join(text: &mut String, more: &str) {
    let m = more.trim();
    if text.ends_with('-') {
        text.push_str(m);
    } else {
        text.push(' ');
        text.push_str(m);
    }
}

/// Text pieces on one baseline, close enough to be one line.
#[derive(Debug, Clone)]
struct Row {
    x: f64,
    y: f64,
    size: f64,
    text: String,
}

fn rows(texts: &[Text]) -> Vec<Row> {
    let mut ts: Vec<&Text> = texts.iter().filter(|t| !t.text.trim().is_empty() && t.size > 3.0 && t.size < 16.0).collect();
    ts.sort_by(|a, b| b.at[1].total_cmp(&a.at[1]).then(a.at[0].total_cmp(&b.at[0])));
    let mut out: Vec<Row> = Vec::new();
    let mut end: Vec<f64> = Vec::new();
    for t in ts {
        let w = 0.62 * t.size * t.text.chars().count() as f64;
        let hit = out.iter().zip(end.iter()).position(|(r, e)| (r.y - t.at[1]).abs() < 0.3 * t.size && t.at[0] >= r.x && t.at[0] - e < 9.0 * t.size && t.at[0] > e - 2.0 * t.size);
        match hit {
            Some(i) => {
                let r = &mut out[i];
                // "1." then its text: one space.
                r.text = format!("{} {}", r.text.trim_end(), t.text.trim());
                end[i] = t.at[0] + w;
            }
            None => {
                out.push(Row { x: t.at[0], y: t.at[1], size: t.size, text: t.text.trim().to_string() });
                end.push(t.at[0] + w);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(x: f64, y: f64, s: &str) -> Text {
        Text { layer: "0".into(), at: [x, y], size: 10.6, text: s.into() }
    }

    #[test]
    fn a_note_column_becomes_headed_numbered_items() {
        let s = Sheet {
            page: 1,
            texts: vec![
                t(140.0, 1594.5, "WOOD FRAMING"),
                t(167.5, 1571.7, "1."),
                t(194.5, 1571.7, "EXTERIOR WALLS SHALL BE 2x6 STUDS @ 16\" O.C."),
                t(194.5, 1559.8, "WITH 7/16\" OSB SHEATHING."),
                t(167.8, 1547.9, "2."),
                t(194.5, 1547.9, "PROVIDE HEADERS FOR ALL OPENINGS AS SCHEDULED. WHERE NOT INDICATED, INSTALL 2-2X8"),
                t(167.9, 1536.0, "3."),
                t(195.3, 1536.0, "ROOF: PREFABRICATED WOOD TRUSSES @ 24\" O.C."),
                // Another column far off.
                t(1818.2, 1594.5, "MISCELLANEOUS"),
                t(1844.3, 1571.7, "1."),
                t(1864.9, 1571.7, "COORDINATE OPENINGS WITH ALL TRADES."),
            ],
            ..Default::default()
        };
        let notes = general_notes(&s);
        assert_eq!(notes.len(), 4, "{notes:#?}");
        assert_eq!(notes[0].heading, "WOOD FRAMING");
        assert_eq!(notes[0].number, "1");
        assert_eq!(notes[0].text, "EXTERIOR WALLS SHALL BE 2x6 STUDS @ 16\" O.C. WITH 7/16\" OSB SHEATHING.");
        let a = assemblies(&notes);
        assert_eq!(a.len(), 3, "{a:#?}");
        let (_, wall) = &a[0];
        assert_eq!(wall.scope, Scope::ExteriorWall);
        assert_eq!(wall.values, vec![("stud_depth_in".into(), "5.5".into()), ("stud_spacing_in".into(), "16".into()), ("sheathing".into(), "7/16\" OSB".into())]);
        let (_, header) = &a[1];
        assert_eq!(header.scope, Scope::Header);
        assert!(header.values.contains(&("header".into(), "2-2x8".into())), "{header:?}");
        let (_, roof) = &a[2];
        assert_eq!(roof.scope, Scope::Roof);
        assert_eq!(roof.values, vec![("framing".into(), "trusses".into()), ("spacing_in".into(), "24".into())]);
    }

    #[test]
    fn plan_labels_read_as_assemblies() {
        let a = label("2x12 DF #2 AR 16\"OC").unwrap();
        assert_eq!(a.scope, Scope::Floor);
        assert_eq!(a.values, vec![("framing".into(), "joists".into()), ("depth_in".into(), "11.25".into()), ("spacing_in".into(), "16".into())]);
        let a = label("18\" FLOOR TRUSSES - 1.5 GYPCRETE").unwrap();
        assert_eq!(a.values, vec![("framing".into(), "trusses".into()), ("depth_in".into(), "18".into())]);
        let a = label("ICF WALL").unwrap();
        assert_eq!(a.scope, Scope::Wall);
        assert_eq!(a.values, vec![("material".into(), "ICF".into())]);
        let a = label("2x12 DF #2 OR 11-7/8 TJI 210 AT 16\"OC").unwrap();
        assert_eq!(a.scope, Scope::Floor);
        assert!(a.values.contains(&("spacing_in".into(), "16".into())));
        assert!(a.values.contains(&("depth_in".into(), "11.25".into())), "{a:?}");
        // Nail spacings are not framing spacings; words with no value are
        // not assemblies.
        assert!(label("FIELD NAIL SHEATHING TO INTERMEDIATE STUDS WITH 8d @ 12\" O.C.").is_none_or(|a| !a.values.iter().any(|(k, _)| k == "stud_spacing_in")));
        assert_eq!(spacing("16D NAILS @ 12\" O.C. STAGGERED"), None);
        assert_eq!(spacing("SIMPSON H2.5 TO RAFTER @ 48\" O.C."), None);
        // A general note must say what it is about.
        assert!(read("", "ENGINEERED WOOD PRODUCTS (WOOD I-JOISTS) SHALL BE INSTALLED", true).is_none());
        assert!(label("BEARING WALL").is_none());
        assert!(label("COORDINATE OPENINGS WITH ALL TRADES").is_none());
    }

    #[test]
    fn spacings_and_numbers() {
        assert_eq!(spacing("2X6 @ 16\" O.C."), Some(16.0));
        assert_eq!(spacing("TJI AT 24\"OC"), Some(24.0));
        assert_eq!(spacing("8D @ 6\" O.C. AT PANEL EDGES"), None);
        assert_eq!(numbered("4. TEXT").0.as_deref(), Some("4"));
        assert_eq!(numbered("13.1. SLABS").0.as_deref(), Some("13.1"));
        assert_eq!(numbered("18\" FLOOR").0, None);
        assert_eq!(lumber("2-2X8"), Some((2, 7.25)));
        assert_eq!(lumber("2X10"), Some((1, 9.25)));
    }
}
