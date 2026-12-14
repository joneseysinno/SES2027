//! What a drawing set says about heights and framing, read from its
//! elevations, sections and notes (ADR 0052): level marks ("FINISH FLOOR /
//! ELEV. 111'-0\""), roof pitch triangles ("10" over "12"), framing notes
//! ("12\" tji at 24\" o.c.") and reviewer markups typed onto the PDF.
//!
//! An architect's design set seldom has a foundation plan or framing
//! plans; the heights live on the elevations and sections instead. These
//! facts stack the plans into storeys and give the walls their heights.

use serde::Serialize;

use crate::pdf::Sheet;

/// A level mark: its label and elevation, and how often the set shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LevelMark {
    /// "FINISH FLOOR", "T.O. FOOTING", "T.O. ICF", "B.O. BEAM".
    pub name: String,
    /// Elevation, ft (the set's own datum, often 100'-0" at the main floor).
    pub elev_ft: f64,
    pub seen: u32,
    /// Sheets it is on ("Page 5").
    pub sheets: Vec<String>,
}

/// A note about framing, beams or footings, from the drawing's text or a
/// reviewer's markup.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FramingNote {
    pub text: String,
    pub sheet: String,
    /// "joist", "rafter", "truss", "beam", "footing", "wall", "note".
    pub about: String,
    /// Typed onto the PDF by a reviewer, not drawn.
    pub markup: bool,
    /// The elevation the note sits at, ft, on a sheet with level marks (a
    /// section): a note up in the roof is about the roof.
    pub elev_ft: Option<f64>,
}

/// Everything read from the set's elevations, sections and notes.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SetFacts {
    pub levels: Vec<LevelMark>,
    /// Roof pitches, rise per 12, with how often each is drawn (twice for
    /// each on a section).
    pub pitches: Vec<(f64, u32)>,
    pub notes: Vec<FramingNote>,
    /// Which way north points on the plans, degrees clockwise from up, as
    /// the elevations matched (0 when none did).
    pub north_deg: u16,
}

impl SetFacts {
    /// Elevations of a level by name (any of `names`), lowest first,
    /// with how often each is seen.
    pub fn named(&self, names: &[&str]) -> Vec<(f64, u32)> {
        let mut v: Vec<(f64, u32)> = self.levels.iter().filter(|l| names.iter().any(|n| l.name.contains(n))).map(|l| (l.elev_ft, l.seen)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    /// The pitch drawn most often.
    pub fn main_pitch(&self) -> Option<f64> {
        self.pitches.iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.total_cmp(&a.0))).map(|p| p.0)
    }

    /// The most often seen mark among `names` between `lo` and `hi`.
    pub fn usual(&self, names: &[&str], lo: f64, hi: f64) -> Option<f64> {
        self.named(names).into_iter().filter(|(e, _)| *e > lo + 0.01 && *e < hi - 0.01).max_by(|a, b| a.1.cmp(&b.1).then(b.0.total_cmp(&a.0))).map(|p| p.0)
    }
}

/// Feet and inches in a note: `98'-0"`, `100'-0"`, `116'-11"`,
/// `3'-5 1/2"`.
pub fn feet_inches(s: &str) -> Option<f64> {
    let s = s.replace(['\u{2019}', '\u{2032}'], "'").replace(['\u{201d}', '\u{2033}'], "\"");
    let i = s.find('\'')?;
    let head = &s[..i];
    let digits: String = head.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    let feet: f64 = digits.parse().ok()?;
    let rest = s[i + 1..].trim_start_matches(['-', ' ']);
    let inch_part: String = rest.chars().take_while(|c| *c != '"').collect();
    let mut inches = 0.0;
    for w in inch_part.split_whitespace() {
        if let Some((n, d)) = w.split_once('/') {
            inches += n.parse::<f64>().ok()? / d.parse::<f64>().ok()?;
        } else {
            inches += w.parse::<f64>().ok()?;
        }
    }
    Some(feet + inches / 12.0)
}

pub(crate) fn sheet_label(s: &Sheet) -> String {
    s.number().unwrap_or_else(|| format!("Page {}", s.page))
}

/// "T. O. FOOTING" -> "T.O. FOOTING".
fn clean_label(t: &str) -> String {
    let t = t.trim().to_ascii_uppercase();
    let t = t.replace("T. O.", "T.O.").replace("B. O.", "B.O.").replace("T.O ", "T.O. ").replace("B.O ", "B.O. ");
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

const ABOUT: &[(&str, &[&str])] = &[
    ("truss", &["TRUSS"]),
    ("joist", &["TJI", "JOIST", "I-JOIST", "ISPAN", "I-SPAN"]),
    ("rafter", &["RAFTER"]),
    ("beam", &["GLB", "GLULAM", "LVL", "PSL", "BEAM", "HEADER", "RIDGE"]),
    ("footing", &["FOOTING", "FTG"]),
    ("wall", &["ICF", "KNEE WALL", "KNE WALL", "STEM WALL", "BEARING"]),
    ("joist", &["O.C."]),
];

fn about(t: &str) -> Option<&'static str> {
    let u = t.to_ascii_uppercase();
    ABOUT.iter().find(|(_, words)| words.iter().any(|w| u.contains(w))).map(|(a, _)| *a)
}

/// Read the set's level marks, pitches and framing notes.
pub fn set_facts(sheets: &[Sheet]) -> SetFacts {
    let mut levels: Vec<LevelMark> = Vec::new();
    let mut pitches: Vec<(f64, u32)> = Vec::new();
    let mut notes: Vec<FramingNote> = Vec::new();
    for sheet in sheets {
        let label = sheet_label(sheet);
        let mut used = vec![false; sheet.texts.len()];
        let mut marks: Vec<(f64, f64)> = Vec::new();
        // Level marks: "ELEV. 111'-0"" with its name just above it.
        for (i, t) in sheet.texts.iter().enumerate() {
            let u = t.text.to_ascii_uppercase();
            if !u.contains("ELEV") {
                continue;
            }
            let Some(e) = feet_inches(&t.text) else { continue };
            let name = sheet
                .texts
                .iter()
                .enumerate()
                .filter(|(j, n)| *j != i && (n.at[0] - t.at[0]).abs() < 3.0 * t.size && n.at[1] > t.at[1] && n.at[1] - t.at[1] < 2.2 * t.size && !n.text.to_ascii_uppercase().contains("ELEV"))
                .min_by(|a, b| (a.1.at[1] - t.at[1]).total_cmp(&(b.1.at[1] - t.at[1])));
            let Some((j, n)) = name else { continue };
            used[i] = true;
            used[j] = true;
            marks.push((t.at[1], e));
            let name = clean_label(&n.text);
            match levels.iter_mut().find(|l| l.name == name && (l.elev_ft - e).abs() < 0.01) {
                Some(l) => {
                    l.seen += 1;
                    if !l.sheets.contains(&label) {
                        l.sheets.push(label.clone());
                    }
                }
                None => levels.push(LevelMark { name, elev_ft: e, seen: 1, sheets: vec![label.clone()] }),
            }
        }
        // Pitch triangles: a "12" with a small number beside it. A section
        // cuts the main roof, so its pitches count twice.
        let weight = if sheet.texts.iter().any(|t| t.size >= 12.0 && t.text.to_ascii_uppercase().contains("SECTION")) { 2 } else { 1 };
        for (i, t) in sheet.texts.iter().enumerate() {
            if t.text.trim() != "12" || used[i] {
                continue;
            }
            let rise = sheet
                .texts
                .iter()
                .enumerate()
                .filter(|(j, r)| *j != i && !used[*j] && (r.size - t.size).abs() < 0.5 && (r.at[0] - t.at[0]).abs() < 2.5 * t.size && (r.at[1] - t.at[1]).abs() < 2.0 * t.size)
                .filter_map(|(j, r)| r.text.trim().parse::<f64>().ok().filter(|v| *v > 0.0 && *v <= 24.0).map(|v| (j, v)))
                .min_by(|a, b| {
                    let d = |j: usize| (sheet.texts[j].at[0] - t.at[0]).hypot(sheet.texts[j].at[1] - t.at[1]);
                    d(a.0).total_cmp(&d(b.0))
                });
            if let Some((j, v)) = rise {
                used[i] = true;
                used[j] = true;
                match pitches.iter_mut().find(|p| (p.0 - v).abs() < 1e-6) {
                    Some(p) => p.1 += weight,
                    None => pitches.push((v, weight)),
                }
            }
        }
        // Height on the sheet to elevation: a line through the level marks
        // (pt per ft from two marks at different elevations), where the
        // sheet has them.
        let elev_at = {
            let lo = marks.iter().cloned().min_by(|a, b| a.1.total_cmp(&b.1));
            let hi = marks.iter().cloned().max_by(|a, b| a.1.total_cmp(&b.1));
            move |y: f64| -> Option<f64> {
                let (lo, hi) = (lo?, hi?);
                (hi.1 - lo.1 > 1.0 && (hi.0 - lo.0).abs() > 1.0).then(|| lo.1 + (y - lo.0) * (hi.1 - lo.1) / (hi.0 - lo.0))
            }
        };
        // Framing notes: text lines about joists, beams, footings, with
        // the lines under them in the same size (a note runs on).
        let mut taken = used.clone();
        for (i, t) in sheet.texts.iter().enumerate() {
            if taken[i] {
                continue;
            }
            let Some(a) = about(&t.text) else { continue };
            taken[i] = true;
            let mut text = t.text.trim().to_string();
            let mut y = t.at[1];
            loop {
                let next = sheet.texts.iter().enumerate().find(|(j, n)| !taken[*j] && (n.size - t.size).abs() < 0.5 && (n.at[0] - t.at[0]).abs() < 2.0 * t.size && n.at[1] < y && y - n.at[1] < 1.8 * t.size);
                match next {
                    Some((j, n)) => {
                        taken[j] = true;
                        text.push(' ');
                        text.push_str(n.text.trim());
                        y = n.at[1];
                    }
                    None => break,
                }
            }
            if !notes.iter().any(|n| n.text == text) {
                notes.push(FramingNote { text, sheet: label.clone(), about: a.into(), markup: false, elev_ft: elev_at(t.at[1]) });
            }
        }
        for m in &sheet.markups {
            if let Some(a) = about(&m.text) {
                notes.push(FramingNote { text: m.text.clone(), sheet: label.clone(), about: a.into(), markup: true, elev_ft: elev_at(m.points_to.unwrap_or(m.at)[1]) });
            }
        }
    }
    levels.sort_by(|a, b| a.elev_ft.total_cmp(&b.elev_ft).then(a.name.cmp(&b.name)));
    pitches.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.total_cmp(&b.0)));
    SetFacts { levels, pitches, notes, north_deg: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::Text;

    fn t(x: f64, y: f64, s: &str) -> Text {
        Text { layer: "0".into(), at: [x, y], size: 10.6, text: s.into() }
    }

    #[test]
    fn feet_and_inches_read() {
        assert_eq!(feet_inches("ELEV. 100'-0\""), Some(100.0));
        assert_eq!(feet_inches("ELEV.98'-0\""), Some(98.0));
        assert!((feet_inches("ELEV. 127'-11\"").unwrap() - (127.0 + 11.0 / 12.0)).abs() < 1e-9);
        assert!((feet_inches("3'-5 1/2\"").unwrap() - (3.0 + 5.5 / 12.0)).abs() < 1e-9);
        assert_eq!(feet_inches("SCALE"), None);
    }

    #[test]
    fn levels_pitches_and_notes_are_read() {
        let s = Sheet {
            page: 5,
            texts: vec![
                t(1110.3, 558.8, "T. O. FOOTING"),
                t(1109.8, 545.6, "ELEV. 98'-0\""),
                t(1111.0, 594.8, "FINISH FLOOR"),
                t(1111.2, 581.6, "ELEV. 100'-0\""),
                t(1111.0, 792.8, "FINISH FLOOR"),
                t(1111.2, 779.6, "ELEV. 111'-0\""),
                t(999.2, 986.1, "12"),
                t(1017.0, 972.6, "10"),
                Text { layer: "0".into(), at: [895.3, 1103.0], size: 21.3, text: "12\" tji at".into() },
                Text { layer: "0".into(), at: [895.9, 1080.4], size: 21.3, text: "24\" o.c.".into() },
            ],
            ..Default::default()
        };
        let f = set_facts(&[s]);
        assert_eq!(f.named(&["FINISH FLOOR"]), vec![(100.0, 1), (111.0, 1)]);
        assert_eq!(f.named(&["T.O. FOOTING"]), vec![(98.0, 1)]);
        assert_eq!(f.main_pitch(), Some(10.0));
        assert_eq!(f.notes.len(), 1, "{:?}", f.notes);
        assert_eq!(f.notes[0].text, "12\" tji at 24\" o.c.");
        assert_eq!(f.notes[0].about, "joist");
        // 1103 pt on a sheet with 100'-0" at 581.6 and 111'-0" at 779.6.
        let e = f.notes[0].elev_ft.unwrap();
        assert!((e - (100.0 + (1103.0 - 581.6) * 11.0 / 198.0)).abs() < 0.01, "{e}");
    }
}
