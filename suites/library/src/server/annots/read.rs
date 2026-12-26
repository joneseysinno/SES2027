//! Reading the annotations on a page.

use std::collections::{BTreeMap, BTreeSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::write::{Own, Was};
use super::*;
use crate::markup::{Look, MarkKind, Shape, Status};
use crate::scale::usual;
use crate::symbol::all as symbols;

/// Points kept of one line.
const MOST: usize = 2000;
/// Words in a box are a beam tag up to this long.
const TAG: usize = 12;

/// One mark found in a PDF.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    /// What tells it from the others on its page, the same at every reading.
    pub key: String,
    pub shape: Shape,
    pub author: String,
    pub made_ms: Option<i64>,
    /// The scale it was measured at, feet to an inch of paper.
    pub ft_per_in: Option<f64>,
    /// Oldest first.
    pub replies: Vec<Said>,
    /// As someone set it there; else worked out from the replies.
    pub status: Status,
}

/// A reply to a mark found in a PDF.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Said {
    pub key: String,
    pub text: String,
    pub author: String,
    pub made_ms: Option<i64>,
}

/// What a page holds.
#[derive(Debug, Clone, Default)]
pub(crate) struct OnPage {
    pub page: u32,
    pub found: Vec<Found>,
    /// Which of its annotations `found` stands for, by their place in the list.
    pub read: BTreeSet<usize>,
    /// What stays in the PDF, by name.
    pub left: BTreeMap<String, usize>,
    pub size: [f64; 2],
}

/// Every page. `fits` says whether SES can keep a mark.
pub(crate) fn read(doc: &Document, fits: &dyn Fn(&Shape) -> bool) -> Vec<OnPage> {
    doc.get_pages().into_iter().map(|(n, id)| Frame::of(doc, id).map_or(OnPage { page: n, ..Default::default() }, |f| on_page(doc, n, id, f, fits))).collect()
}

/// The page's annotations, as the page lists them.
pub(super) fn list(doc: &Document, page: ObjectId) -> Vec<Object> {
    let annots = doc.get_dictionary(page).and_then(|p| p.get(b"Annots")).map(|o| seen(doc, o));
    annots.and_then(Object::as_array).cloned().unwrap_or_default()
}

/// An annotation, with the ways to ask it things.
struct Note<'a> {
    doc: &'a Document,
    d: &'a Dictionary,
    id: Option<ObjectId>,
}

impl Note<'_> {
    fn get(&self, key: &str) -> Option<&Object> {
        self.d.get(key.as_bytes()).ok().map(|o| seen(self.doc, o)).filter(|o| !matches!(o, Object::Null))
    }

    fn name(&self, key: &str) -> String {
        self.get(key).and_then(|o| o.as_name_str().ok()).unwrap_or_default().to_string()
    }

    fn text(&self, key: &str) -> String {
        let Some(Object::String(b, _)) = self.get(key) else { return String::new() };
        let s: String = match b.as_slice() {
            [0xFE, 0xFF, rest @ ..] => String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
            [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
            b => b.iter().map(|c| *c as char).collect(),
        };
        s.replace("\r\n", "\n").replace('\r', "\n").trim_end().to_string()
    }

    fn numbers(&self, key: &str) -> Vec<f64> {
        self.get(key).map(|o| numbers(self.doc, o)).unwrap_or_default()
    }

    fn points(&self, key: &str) -> Vec<[f64; 2]> {
        self.numbers(key).chunks_exact(2).map(|p| [p[0], p[1]]).collect()
    }

    fn part(&self, key: &str) -> Option<Note<'_>> {
        Some(Note { doc: self.doc, d: self.get(key)?.as_dict().ok()?, id: None })
    }

    fn rect(&self) -> Option<[f64; 4]> {
        corners(&self.numbers("Rect"))
    }

    /// Its box without the room left round it for arrows and thick lines.
    fn inner(&self) -> Option<[f64; 4]> {
        let r = self.rect()?;
        let Ok([a, b, c, d]) = <[f64; 4]>::try_from(self.numbers("RD")) else { return Some(r) };
        let i = [r[0] + a, r[1] + b, r[2] - c, r[3] - d];
        Some(if i[2] > i[0] && i[3] > i[1] { i } else { r })
    }

    fn line_width(&self) -> f64 {
        let w = self.part("BS").and_then(|b| b.get("W").and_then(|o| number(self.doc, o)));
        w.or_else(|| self.numbers("Border").get(2).copied()).unwrap_or(1.0)
    }

    fn dashed(&self) -> bool {
        self.part("BS").is_some_and(|b| b.name("S") == "D")
    }

    fn clouded(&self) -> bool {
        self.part("BE").is_some_and(|b| b.name("S") == "C")
    }

    /// How far it was turned on the paper, degrees clockwise.
    fn turned(&self) -> f64 {
        if let Some(o) = self.get("Rotation") {
            return number(self.doc, o).unwrap_or(0.0).rem_euclid(360.0);
        }
        let m = self.part("AP").and_then(|ap| {
            let form = ap.get("N")?.as_stream().ok()?;
            Some(numbers(self.doc, form.dict.get(b"Matrix").ok()?))
        });
        m.filter(|m| m.len() == 6).map_or(0.0, |m| (-m[1].atan2(m[0]).to_degrees()).rem_euclid(360.0))
    }

    /// The scale its lengths were measured at, feet to an inch.
    fn scale(&self) -> Option<f64> {
        let m = self.part("Measure")?;
        let first = |key: &str| -> Option<(f64, String)> {
            let one = seen(self.doc, m.get(key)?.as_array().ok()?.first()?).as_dict().ok()?;
            let one = Note { doc: self.doc, d: one, id: None };
            Some((number(self.doc, one.get("C")?)?, one.text("U")))
        };
        let (per_point, unit) = first("X")?;
        // Lengths are in the first unit of `D`, counted from those of `X`.
        let (times, unit) = first("D").unwrap_or((1.0, unit));
        let feet = match unit.trim() {
            "'" | "ft" | "ft'" | "ft' in\"" | "feet" => 1.0,
            "\"" | "in" => 1.0 / 12.0,
            "m" => 1.0 / 0.3048,
            "mm" => 1.0 / 304.8,
            _ => return None,
        };
        let s = per_point * times * feet * 72.0;
        (s.is_finite() && s > 0.0).then(|| usual(s))
    }
}

fn hex(c: &[f64]) -> Option<String> {
    let rgb = match *c {
        [g] => [g; 3],
        [r, g, b] => [r, g, b],
        [c, m, y, k] => [c, m, y].map(|v| (1.0 - v) * (1.0 - k)),
        _ => return None,
    };
    let [r, g, b] = rgb.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// `D:20260105034907-07'00'`, as milliseconds since 1970.
fn date(s: &str) -> Option<i64> {
    let s = s.strip_prefix("D:").unwrap_or(s);
    let n = |from: usize, len: usize| s.get(from..from + len)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(4, 2).unwrap_or(1), n(6, 2).unwrap_or(1));
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1970..=9999).contains(&y) {
        return None;
    }
    let (yy, mm) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * yy + yy.div_euclid(4) - yy.div_euclid(100) + yy.div_euclid(400) + (153 * mm + 2) / 5 + d - 1 - 719_468;
    let away = match s.as_bytes().get(14) {
        Some(b'+') => 1,
        Some(b'-') => -1,
        _ => 0,
    } * (n(15, 2).unwrap_or(0) * 60 + n(18, 2).unwrap_or(0));
    Some((((days * 24 + n(8, 2).unwrap_or(0)) * 60 + n(10, 2).unwrap_or(0) - away) * 60 + n(12, 2).unwrap_or(0)) * 1000)
}

fn on_page(doc: &Document, page: u32, id: ObjectId, frame: Frame, fits: &dyn Fn(&Shape) -> bool) -> OnPage {
    let mut out = OnPage { page, size: frame.size(), ..Default::default() };
    let listed = list(doc, id);
    let notes: Vec<Option<Note>> = listed.iter().map(|o| Some(Note { doc, d: seen(doc, o).as_dict().ok()?, id: o.as_reference().ok() })).collect();
    // The rest of each group, under its first.
    let mut under: BTreeMap<ObjectId, Vec<usize>> = BTreeMap::new();
    for (i, n) in notes.iter().enumerate() {
        if let Some(n) = n
            && n.name("RT") == "Group"
            && let Some(first) = n.d.get(b"IRT").ok().and_then(|o| o.as_reference().ok())
        {
            under.entry(first).or_default().push(i);
        }
    }
    let threads = threads(&notes);
    let mut keys: BTreeMap<String, usize> = BTreeMap::new();
    for (i, n) in notes.iter().enumerate() {
        let Some(n) = n else { continue };
        if out.read.contains(&i) || is_quiet(n) || is_reply(n) {
            continue;
        }
        let rest: Vec<(usize, &Note)> = n.id.and_then(|id| under.get(&id)).into_iter().flatten().filter_map(|j| Some((*j, notes[*j].as_ref()?))).filter(|(j, _)| *j != i).collect();
        let whole = own(n, &rest, frame).filter(fits).or_else(|| tag(n, &rest, frame).filter(fits));
        let shapes = match whole {
            Some(shape) => {
                out.read.extend(rest.iter().map(|(j, _)| *j));
                Some(vec![shape])
            }
            None => shapes(n, frame).filter(|all| all.iter().all(fits)),
        };
        let Some(shapes) = shapes else {
            *out.left.entry(kind_name(n)).or_default() += 1;
            continue;
        };
        out.read.insert(i);
        // Some programs copy a mark with its name.
        let name = Some(n.text("NM")).filter(|k| !k.is_empty()).unwrap_or_else(|| format!("#{i}"));
        let again = keys.entry(name.clone()).or_default();
        *again += 1;
        let made_ms = [n.text("CreationDate"), n.text("M")].iter().find_map(|d| date(d));
        let thread = threads.get(&i).map_or(&[][..], Vec::as_slice);
        out.read.extend(thread);
        let (mut replies, mut status) = talk(&notes, thread);
        for (part, mut shape) in shapes.into_iter().enumerate() {
            // As fine as a hand on the screen places one.
            let of_look = shape.look.iter_mut().flat_map(|l| [&mut l.size, &mut l.wide, &mut l.turn, &mut l.lift, &mut l.faint]);
            shape.points.iter_mut().flatten().chain(of_look).chain([&mut shape.width]).for_each(|v| *v = (*v * 100.0).round() / 100.0);
            out.found.push(Found { key: format!("{name}/{again}/{part}"), shape, author: n.text("T"), made_ms, ft_per_in: n.scale(), replies: std::mem::take(&mut replies), status: std::mem::take(&mut status) });
        }
    }
    // Those to a mark that stays in the PDF stay with it.
    let lone = notes.iter().enumerate().filter(|(i, n)| !out.read.contains(i) && n.as_ref().is_some_and(|n| is_reply(n) && n.text("State").is_empty())).count();
    if lone > 0 {
        out.left.insert("Reply".into(), lone);
    }
    out
}

/// An answer to another annotation, or a status set on it. The parts of a
/// group point at their first the same way, and say that they do.
fn is_reply(n: &Note) -> bool {
    n.d.has(b"IRT") && n.name("RT") != "Group"
}

/// The replies under each mark, those to a reply too, by place in the list.
fn threads(notes: &[Option<Note>]) -> BTreeMap<usize, Vec<usize>> {
    let at: BTreeMap<ObjectId, usize> = notes.iter().enumerate().filter_map(|(i, n)| Some((n.as_ref()?.id?, i))).collect();
    let up = |i: usize| notes[i].as_ref()?.d.get(b"IRT").ok()?.as_reference().ok().and_then(|id| at.get(&id).copied());
    let mut out = BTreeMap::<usize, Vec<usize>>::new();
    for (i, _) in notes.iter().enumerate().filter(|(_, n)| n.as_ref().is_some_and(is_reply)) {
        // A broken file may go round in a ring.
        let top = std::iter::successors(up(i), |j| up(*j)).take(notes.len() + 1).enumerate().last();
        if let Some((steps, top)) = top
            && steps < notes.len()
        {
            out.entry(top).or_default().push(i);
        }
    }
    out
}

/// What a thread says, and the status it leaves the mark at.
fn talk(notes: &[Option<Note>], thread: &[usize]) -> (Vec<Said>, Status) {
    let when = |n: &Note| [n.text("CreationDate"), n.text("M")].iter().find_map(|d| date(d));
    let mut all: Vec<(usize, &Note, Option<i64>)> = thread.iter().filter_map(|i| notes[*i].as_ref().map(|n| (*i, n, when(n)))).collect();
    // Those without a date keep the place the PDF gave them.
    if all.iter().all(|(_, _, at)| at.is_some()) {
        all.sort_by_key(|(_, _, at)| *at);
    }
    let (mut said, mut set) = (Vec::new(), None);
    for (i, n, made_ms) in all {
        let state = n.text("State").to_lowercase();
        if state.is_empty() {
            let (text, name) = (n.text("Contents"), n.text("NM"));
            if !text.trim().is_empty() {
                let key = if name.is_empty() { format!("#{i}") } else { name };
                said.push(Said { key, text: text.trim().to_string(), author: n.text("T"), made_ms });
            }
        } else if n.text("StateModel") != "Marked" {
            set = Some(match state.as_str() {
                "accepted" | "rejected" | "cancelled" | "canceled" | "completed" => Status::Resolved,
                "none" => Status::of(&n.text(OWN_STATUS)).unwrap_or_default(),
                // An office can name its own in Bluebeam.
                _ => Status::Open,
            });
        }
    }
    let status = set.unwrap_or(if said.is_empty() { Status::Plain } else { Status::Answered });
    (said, status)
}

/// Not something a person drew, or not to be seen.
fn is_quiet(n: &Note) -> bool {
    let flags = n.get("F").and_then(|o| number(n.doc, o)).unwrap_or(0.0) as u32;
    // Hidden, or not to show on a screen.
    flags & (2 | 32) != 0 || matches!(n.name("Subtype").as_str(), "Link" | "Popup" | "Widget" | "") || n.text("T") == "AutoCAD SHX Text"
}

fn kind_name(n: &Note) -> String {
    let (subject, kind) = (n.text("Subj"), n.name("Subtype"));
    if subject.is_empty() || subject.chars().count() > 40 { kind } else { subject }
}

/// The words of a `/DS` or `/DA`: height, and color.
fn style(n: &Note) -> (f64, String, String) {
    let da = n.text("DA");
    let words: Vec<&str> = da.split_whitespace().collect();
    let before = |op: &str, count: usize| -> Option<Vec<f64>> {
        let i = words.iter().rposition(|w| *w == op)?;
        words.get(i.checked_sub(count)?..i)?.iter().map(|w| w.parse().ok()).collect()
    };
    let color = before("rg", 3).or_else(|| before("g", 1)).or_else(|| before("k", 4)).and_then(|c| hex(&c)).unwrap_or("#000000".into());
    let ds = n.text("DS").to_lowercase();
    let says = |key: &str| ds.split(';').filter_map(|p| p.split_once(':')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string());
    let height = says("font").or_else(|| says("font-size")).and_then(|f| f.split_whitespace().find_map(|w| w.strip_suffix("pt")?.parse::<f64>().ok()));
    let height = height.or_else(|| before("Tf", 1).map(|v| v[0])).filter(|h| *h > 0.0).unwrap_or(12.0);
    let ink = says("color").filter(|c| super::super::markup::is_color(c)).unwrap_or(color.clone());
    (height.clamp(2.0, 400.0), color, ink)
}

fn shapes(n: &Note, frame: Frame) -> Option<Vec<Shape>> {
    let shown = |p: Vec<[f64; 2]>| p.into_iter().map(|p| frame.shown(p)).collect::<Vec<_>>();
    let faint = n.get("CA").and_then(|o| number(n.doc, o)).filter(|a| *a < 0.995).unwrap_or(0.0).max(0.0);
    let look = Look { faint, dashed: n.dashed(), ..Default::default() };
    let done = |kind, points: Vec<[f64; 2]>, look: Look| {
        let look = (look != Look::default()).then_some(look);
        let color = hex(&n.numbers("C")).unwrap_or("#000000".into());
        Some(Shape { color, width: n.line_width().clamp(0.1, 100.0), look, ..Shape::new(kind, points) })
    };
    let one = |s: Option<Shape>| s.map(|s| vec![s]);
    let closed = |mut p: Vec<[f64; 2]>| {
        p.extend(p.first().copied());
        one(done(MarkKind::Pen, shown(thin(p)), Look { fill: hex(&n.numbers("IC")), ..look.clone() }))
    };
    let intent = n.name("IT");
    match n.name("Subtype").as_str() {
        "Line" => {
            let p = n.points("L");
            if p.len() != 2 {
                return None;
            }
            let ends: Vec<bool> = n.get("LE").and_then(|o| o.as_array().ok()).map(|a| a.iter().map(|o| o.as_name_str().is_ok_and(|e| e.ends_with("Arrow"))).collect()).unwrap_or_default();
            let p = shown(p);
            if intent == "LineDimension" {
                let lift = n.get("LL").and_then(|o| number(n.doc, o)).unwrap_or(0.0);
                let mut s = done(MarkKind::Dimension, p, Look { lift, ..look })?;
                s.text = n.text("Contents");
                return Some(vec![s]);
            }
            let mut s = match ends.as_slice() {
                [_, true] => done(MarkKind::Arrow, p, look)?,
                [true, _] => done(MarkKind::Arrow, vec![p[1], p[0]], look)?,
                _ => done(MarkKind::Pen, p, look)?,
            };
            if s.kind == MarkKind::Arrow && matches!(n.get("Cap"), Some(Object::Boolean(true))) {
                s.text = n.text("Contents");
            }
            Some(vec![s])
        }
        // What was measured with these has nowhere to go in SES yet.
        "Polygon" | "PolyLine" if intent.ends_with("Dimension") => None,
        "Polygon" => {
            let p = turned(n, n.points("Vertices"));
            if n.clouded() || intent == "PolygonCloud" {
                let r = bounds(&p)?;
                let square = p.len() <= 5 && p.iter().all(|q| ((q[0] - r[0]).abs() < 1.0 || (q[0] - r[2]).abs() < 1.0) && ((q[1] - r[1]).abs() < 1.0 || (q[1] - r[3]).abs() < 1.0));
                if square {
                    return one(done(MarkKind::Cloud, shown(vec![[r[0], r[1]], [r[2], r[3]]]), look));
                }
            }
            if p.len() < 2 { None } else { closed(p) }
        }
        "PolyLine" => {
            let p = turned(n, n.points("Vertices"));
            let ends = n.get("LE").and_then(|o| o.as_array().ok()).is_some_and(|a| a.iter().any(|o| o.as_name_str().is_ok_and(|e| e != "None")));
            if p.len() < 2 || ends { None } else { one(done(MarkKind::Pen, shown(thin(p)), look)) }
        }
        "Square" => {
            let r = n.inner()?;
            if n.clouded() {
                return one(done(MarkKind::Cloud, shown(vec![[r[0], r[1]], [r[2], r[3]]]), look));
            }
            closed(vec![[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]])
        }
        "Circle" => {
            let r = n.inner()?;
            let (mid, half) = ([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0], [(r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0]);
            closed((0..48).map(|i| f64::from(i) / 48.0 * std::f64::consts::TAU).map(|a| [mid[0] + half[0] * a.cos(), mid[1] + half[1] * a.sin()]).collect())
        }
        "Ink" => {
            let strokes = n.get("InkList")?.as_array().ok()?;
            let lines = strokes.iter().map(|s| numbers(n.doc, s).chunks_exact(2).map(|p| [p[0], p[1]]).collect::<Vec<_>>());
            let shapes: Vec<Shape> = lines.filter(|p| p.len() > 1).filter_map(|p| done(MarkKind::Pen, shown(thin(p)), look.clone())).collect();
            (!shapes.is_empty()).then_some(shapes)
        }
        "Highlight" => {
            let shapes: Vec<Shape> = n
                .points("QuadPoints")
                .chunks_exact(4)
                .filter_map(|q| {
                    // Corners come top two then bottom two.
                    let mid = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                    let mut s = done(MarkKind::Highlight, shown(vec![mid(q[0], q[2]), mid(q[1], q[3])]), Look::default())?;
                    s.width = (q[0][0] - q[2][0]).hypot(q[0][1] - q[2][1]).clamp(0.5, 100.0);
                    Some(s)
                })
                .collect();
            (!shapes.is_empty()).then_some(shapes)
        }
        "FreeText" => one(words(n, frame, look)),
        "Text" => {
            let r = n.rect()?;
            let mut s = done(MarkKind::Text, shown(vec![[r[0], r[3]]]), look)?;
            s.text = n.text("Contents");
            (!s.text.is_empty()).then(|| vec![s])
        }
        _ => None,
    }
}

/// Typed words, with what they point at.
fn words(n: &Note, frame: Frame, look: Look) -> Option<Shape> {
    let text = n.text("Contents");
    let r = n.inner()?;
    if text.trim().is_empty() {
        return None;
    }
    let (size, color, ink) = style(n);
    let on_paper = n.turned();
    let turn = (on_paper + frame.turn as f64).rem_euclid(360.0);
    // The box holds the words as turned: find it as it was before.
    let (sin, cos) = (on_paper.to_radians().sin().abs(), on_paper.to_radians().cos().abs());
    let ([w, h], even) = ([r[2] - r[0], r[3] - r[1]], cos * cos - sin * sin);
    let [w, h] = if even.abs() < 0.1 { [w.min(h); 2] } else { [(w * cos - h * sin) / even, (h * cos - w * sin) / even] };
    let longest = text.lines().map(|l| width(l, size)).fold(0.0, f64::max);
    let wide = if longest > w * 1.15 { w } else { 0.0 };
    let rows = rows(&text, size, wide);
    let long = rows.iter().map(|r| width(r, size)).fold(0.0, f64::max);
    let ds = n.text("DS").replace(' ', "").to_lowercase();
    let across = if ds.contains("text-align:center") { -long / 2.0 } else if ds.contains("text-align:right") { w / 2.0 - long } else { -w / 2.0 };
    let down = if n.name("IT") == "FreeTextCallout" || ds.contains("text-valign:middle") { -tall(rows.len(), size) / 2.0 } else { -h / 2.0 };
    let mid = frame.shown([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]);
    let (s, c) = turn.to_radians().sin_cos();
    let mut points = vec![[mid[0] + across * c - down * s, mid[1] + across * s + down * c]];
    // Bluebeam keeps the arrows after the first in an entry of its own.
    let tips = n.points("CL").into_iter().take(1).chain(n.points("CLEx"));
    points.extend(tips.map(|tip| frame.shown(tip)));
    let w = n.line_width();
    let ink = (ink != color).then(|| [color.clone(), ink]);
    let look = Look { size, wide, turn, ink, bare: w <= 0.0 && !n.clouded(), clouded: n.clouded(), ..look };
    Some(Shape { text, color, width: w.clamp(0.25, 100.0), look: Some(look), ..Shape::new(MarkKind::Text, points) })
}

/// A box with one short word grouped in it, as beams are tagged.
fn tag(n: &Note, rest: &[(usize, &Note)], frame: Frame) -> Option<Shape> {
    let [(_, word)] = rest else { return None };
    if word.name("Subtype") != "FreeText" || word.d.has(b"CL") || n.dashed() || n.clouded() {
        return None;
    }
    let corners = match n.name("Subtype").as_str() {
        "Polygon" => n.points("Vertices"),
        "Square" => n.inner().map(|r| vec![[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]])?,
        _ => return None,
    };
    let r = bounds(&corners)?;
    let text = word.text("Contents");
    let text = text.trim();
    let (size, _, ink) = style(word);
    // A big box with a word in it is a room, not a tag.
    let snug = r[3] - r[1] < size * 2.5 && r[2] - r[0] < width(text, size) + size * 4.0;
    let numbered = text.starts_with(|c: char| c.is_ascii_alphabetic()) && text.ends_with(|c: char| c.is_ascii_alphanumeric()) && text.contains(|c: char| c.is_ascii_digit());
    if corners.len() != 4 || !snug || !numbered || text.chars().count() > TAG || text.contains(char::is_whitespace) {
        return None;
    }
    let at = frame.shown([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]);
    let turn = (n.turned() + frame.turn as f64).to_radians();
    let mut placed = symbols().find(|s| s.id == "beam-tag")?.fresh();
    placed.values.insert("mark".into(), text.into());
    let toward = [at[0] + 40.0 * turn.cos(), at[1] + 40.0 * turn.sin()];
    let color = hex(&n.numbers("C")).unwrap_or("#000000".into());
    let look = (ink != color).then(|| Look { ink: Some([color.clone(), ink]), ..Default::default() });
    Some(Shape { color, width: n.line_width().clamp(0.25, 100.0), symbol: Some(placed), look, ..Shape::new(MarkKind::Symbol, vec![at, toward]) })
}

/// A mark SES wrote, if nobody changed it since or only moved it.
fn own(n: &Note, rest: &[(usize, &Note)], frame: Frame) -> Option<Shape> {
    let mut kept: Own = serde_json::from_str(&n.text(OWN)).ok()?;
    let now: Vec<Was> = std::iter::once(n).chain(rest.iter().map(|(_, n)| *n)).map(|n| Was { rect: n.numbers("Rect"), text: n.text("Contents"), color: n.numbers("C") }).collect();
    let (from, to) = (kept.was.first()?, now.first()?);
    let by = [to.rect.first()? - from.rect.first()?, to.rect.get(1)? - from.rect.get(1)?];
    let same = |a: &[f64], b: &[f64], by: [f64; 2]| a.len() == b.len() && a.iter().zip(b).enumerate().all(|(i, (a, b))| (a + by[i % 2] - b).abs() < 0.6);
    if kept.was.len() != now.len() || !kept.was.iter().zip(&now).all(|(a, b)| a.text == b.text && same(&a.rect, &b.rect, by) && a.color.len() == b.color.len() && a.color.iter().zip(&b.color).all(|(a, b)| (a - b).abs() < 0.01)) {
        return None;
    }
    if by.iter().any(|v| v.abs() > 0.05) {
        let zero = frame.shown([0.0, 0.0]);
        let to = frame.shown(by);
        for p in &mut kept.shape.points {
            *p = [p[0] + to[0] - zero[0], p[1] + to[1] - zero[1]];
        }
    }
    Some(kept.shape)
}

fn bounds(p: &[[f64; 2]]) -> Option<[f64; 4]> {
    let first = p.first()?;
    Some(p.iter().fold([first[0], first[1], first[0], first[1]], |r, q| [r[0].min(q[0]), r[1].min(q[1]), r[2].max(q[0]), r[3].max(q[1])]))
}

/// Bluebeam keeps the corners as they were before the mark was turned.
fn turned(n: &Note, p: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let Some(turn) = n.get("Rotation").and_then(|o| number(n.doc, o)).filter(|t| t.rem_euclid(360.0) != 0.0) else { return p };
    let Some(r) = bounds(&p) else { return p };
    let (mid, (s, c)) = ([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0], (-turn).to_radians().sin_cos());
    p.into_iter().map(|q| [q[0] - mid[0], q[1] - mid[1]]).map(|[x, y]| [mid[0] + x * c - y * s, mid[1] + x * s + y * c]).collect()
}

/// No more points than a mark can hold, its ends kept.
fn thin(p: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    if p.len() <= MOST {
        return p;
    }
    let step = (p.len() - 1) as f64 / (MOST - 1) as f64;
    (0..MOST).map(|i| p[((i as f64 * step).round() as usize).min(p.len() - 1)]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_carry_their_time_zone() {
        assert_eq!(date("D:19700101000000Z"), Some(0));
        assert_eq!(date("D:20260105034907-07'00'"), Some(1_767_610_147_000));
        assert_eq!(date("D:20260105"), Some(1_767_571_200_000));
        assert_eq!(date("last week"), None);
    }
}
