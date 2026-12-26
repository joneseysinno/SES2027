//! Writing SES's marks as annotations: lines, boxes, clouds and typed words
//! that Bluebeam or Acrobat can change. A mark of several parts is a group.

use std::fmt::Write as _;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};
use serde::{Deserialize, Serialize};

use super::*;
use crate::markup::{Look, MarkKind, Shape, Status, WORDS};
use crate::symbol::{Ink, Sketch};

/// A mark to write.
pub(crate) struct Mark {
    pub name: String,
    pub shape: Shape,
    pub author: String,
    pub made_ms: i64,
    pub changed_ms: i64,
    /// A symbol, worked out at the scale where it stands.
    pub sketch: Option<Sketch>,
    /// What a dimension reads, and its scale in feet to an inch.
    pub label: String,
    pub ft_per_in: Option<f64>,
    pub replies: Vec<Note>,
    /// Who set it, and when.
    pub status: Option<(Status, String, i64)>,
}

/// A reply to write.
pub(crate) struct Note {
    pub name: String,
    pub text: String,
    pub author: String,
    pub made_ms: i64,
}

/// SES's record of a mark, kept in the PDF beside it.
#[derive(Serialize, Deserialize)]
pub(super) struct Own {
    pub shape: Shape,
    /// Each annotation as it was written: any other change to one of them
    /// makes this record out of date.
    pub was: Vec<Was>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Was {
    pub rect: Vec<f64>,
    pub text: String,
    pub color: Vec<f64>,
}

/// The annotations of one mark. The first leads the group.
pub(crate) type Group = Vec<Dictionary>;

pub(super) type Fonts = ObjectId;

pub(super) fn fonts(doc: &mut Document) -> Fonts {
    doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" })
}

/// Put a group on a page: its appearances and annotations become objects.
pub(crate) fn add(doc: &mut Document, page: ObjectId, group: &Group, fonts: Fonts) -> Vec<Object> {
    let mut first = None;
    let mut out = Vec::new();
    for d in group {
        let mut d = d.clone();
        if let Some(Object::Stream(mut form)) = d.remove(b"AP") {
            let mut resources = dictionary! { "Font" => dictionary! { "Helv" => fonts } };
            if let Ok(a) = d.get(b"CA") {
                resources.set("ExtGState", dictionary! { "GS" => dictionary! { "CA" => a.clone(), "ca" => a.clone() } });
            }
            form.dict.set("Resources", resources);
            let form = doc.add_object(form);
            d.set("AP", dictionary! { "N" => form });
        }
        d.set("P", page);
        if let Some(first) = first {
            d.set("IRT", Object::Reference(first));
            if !d.has(b"RT") {
                d.set("RT", "Group");
            }
        }
        let id = doc.add_object(d);
        first.get_or_insert(id);
        out.push(id.into());
    }
    out
}

/// Works in the paper's own points, y up.
struct Pen<'a> {
    frame: Frame,
    mark: &'a Mark,
    look: Look,
    group: Group,
}

pub(crate) fn group(mark: &Mark, frame: Frame) -> Group {
    let mut pen = Pen { frame, mark, look: mark.shape.look.clone().unwrap_or_default(), group: Vec::new() };
    pen.draw();
    let mut group = pen.group;
    let date = |ms| text(&format!("D:{}Z", stamp(ms)));
    let many = group.len() > 1;
    let mut was = Vec::new();
    for (i, d) in group.iter_mut().enumerate() {
        d.set("Type", "Annot");
        d.set("F", 4);
        d.set("NM", text(&if i == 0 { mark.name.clone() } else { format!("{}-{i}", mark.name) }));
        d.set("T", text(&mark.author));
        d.set("CreationDate", date(mark.made_ms));
        d.set("M", date(mark.changed_ms));
        let nums = |key: &[u8]| d.get(key).ok().and_then(|o| o.as_array().ok()).map(|a| a.iter().filter_map(|o| o.as_float().ok()).map(f64::from).collect()).unwrap_or_default();
        was.push(Was { rect: nums(b"Rect"), text: words_of(d), color: nums(b"C") });
    }
    if let Some(first) = group.first_mut()
        && let Ok(own) = serde_json::to_string(&Own { shape: mark.shape.clone(), was })
    {
        first.set(OWN, text(&own));
        if many {
            first.set("GroupNesting", vec![Object::string_literal("Group")]);
        }
    }
    let Some(rect) = group.first().and_then(|d| d.get(b"Rect").ok()).cloned() else { return group };
    // Shown in a program's list of comments and not on the page.
    let answer = |name: String, says: &str, author: &str, ms: i64, flags: i64| {
        dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => rect.clone(), "RT" => "R", "F" => flags, "Name" => "Comment",
            "NM" => text(&name), "Contents" => text(says), "T" => text(author), "CreationDate" => date(ms), "M" => date(ms)
        }
    };
    group.extend(mark.replies.iter().map(|r| answer(r.name.clone(), &r.text, &r.author, r.made_ms, 28)));
    if let Some((status, who, ms)) = &mark.status {
        let state = if *status == Status::Resolved { "Completed" } else { "None" };
        let mut d = answer(format!("{}-status", mark.name), &format!("{} set by {who}", status.label()), who, *ms, 30);
        d.set("State", text(state));
        d.set("StateModel", text("Review"));
        d.set(OWN_STATUS, text(status.id()));
        group.push(d);
    }
    group
}

fn words_of(d: &Dictionary) -> String {
    let Ok(Object::String(b, _)) = d.get(b"Contents") else { return String::new() };
    let s = match b.as_slice() {
        [0xFE, 0xFF, rest @ ..] => String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        b => b.iter().map(|c| *c as char).collect(),
    };
    s.trim_end().to_string()
}

fn stamp(ms: i64) -> String {
    let secs = ms.div_euclid(1000).rem_euclid(60);
    let digits: String = ses_ports::fmt::stamp(ms).chars().filter(char::is_ascii_digit).collect();
    format!("{digits}{secs:02}")
}

/// A text string: plain where it can be, else UTF-16.
pub(super) fn text(s: &str) -> Object {
    let bytes = if s.is_ascii() { s.as_bytes().to_vec() } else { [0xFE, 0xFF].into_iter().chain(s.encode_utf16().flat_map(u16::to_be_bytes)).collect() };
    Object::String(bytes, StringFormat::Hexadecimal)
}

fn real(v: f64) -> Object {
    Object::Real(v as f32)
}

fn reals(v: impl IntoIterator<Item = f64>) -> Object {
    Object::Array(v.into_iter().map(real).collect())
}

fn rgb(hex: &str) -> [f64; 3] {
    let v = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).map_or(0.0, |v| f64::from(v) / 255.0);
    [v(1), v(3), v(5)]
}

fn op(c: [f64; 3], op: &str) -> String {
    format!("{:.4} {:.4} {:.4} {op}\n", c[0], c[1], c[2])
}

/// A row as the font writes it, in hex.
pub(super) fn glyphs(row: &str) -> String {
    row.chars().fold(String::new(), |mut out, c| {
        let b = match c {
            ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32 as u8,
            '\u{2018}' => 0x91,
            '\u{2019}' | '\u{2032}' => 0x92,
            '\u{201c}' => 0x93,
            '\u{201d}' | '\u{2033}' => 0x94,
            '\u{2022}' => 0x95,
            '\u{2013}' | '\u{2212}' => 0x96,
            '\u{2014}' => 0x97,
            '\u{2026}' => 0x85,
            '\u{20ac}' => 0x80,
            _ => b'?',
        };
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn path(p: &[[f64; 2]]) -> String {
    p.iter().enumerate().fold(String::new(), |mut out, (i, q)| {
        let _ = writeln!(out, "{:.3} {:.3} {}", q[0], q[1], if i == 0 { "m" } else { "l" });
        out
    })
}

fn around(points: &[[f64; 2]], room: f64) -> [f64; 4] {
    let r = points.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, q| [r[0].min(q[0]), r[1].min(q[1]), r[2].max(q[0]), r[3].max(q[1])]);
    [r[0] - room, r[1] - room, r[2] + room, r[3] + room]
}

/// An arrow's head at `b`, as `sheet.js` draws it.
fn head(a: [f64; 2], b: [f64; 2], size: f64) -> [[f64; 2]; 3] {
    let u = (b[1] - a[1]).atan2(b[0] - a[0]);
    let at = |o: f64| [b[0] - size * (u + o).cos(), b[1] - size * (u + o).sin()];
    [b, at(0.4), at(-0.4)]
}

/// What stands in a box of words.
struct Words<'a> {
    /// Its rows run this way, degrees clockwise as shown.
    turn: f64,
    /// Top left of the first row, or the middle of all of them.
    at: [f64; 2],
    middle: bool,
    rows: Vec<String>,
    size: f64,
    ink: &'a str,
    /// The line round it. None: there is none.
    line: Option<f64>,
    solid: bool,
    tip: Option<[f64; 2]>,
}

impl Pen<'_> {
    fn color(&self) -> &str {
        &self.mark.shape.color
    }

    fn ink(&self) -> &str {
        match &self.look.ink {
            Some([while_it_is, ink]) if while_it_is == self.color() => ink,
            _ => self.color(),
        }
    }

    fn put(&mut self, kind: &str, subject: &str, rect: [f64; 4], drawn: String, more: Dictionary) {
        let mut d = dictionary! { "Subtype" => kind, "Subj" => text(subject), "Rect" => reals(rect), "C" => reals(rgb(self.color())) };
        let mut content = String::from("q\n");
        let faint = if self.mark.shape.kind == MarkKind::Highlight && self.look.faint <= 0.0 { 0.38 } else { self.look.faint };
        if faint > 0.0 {
            d.set("CA", real(faint));
            content.push_str("/GS gs\n");
        }
        for (k, v) in more.iter() {
            d.set(k.clone(), v.clone());
        }
        content.push_str(&drawn);
        content.push_str("Q\n");
        let form = dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "FormType" => 1,
            "BBox" => d.get(b"SESBox").ok().cloned().unwrap_or_else(|| reals(rect)),
            "Matrix" => d.get(b"SESTurn").ok().cloned().unwrap_or_else(|| reals([1.0, 0.0, 0.0, 1.0, -rect[0], -rect[1]])),
        };
        d.remove(b"SESBox");
        d.remove(b"SESTurn");
        d.set("AP", Stream::new(form, content.into_bytes()));
        self.group.push(d);
    }

    fn border(&self, w: f64) -> Dictionary {
        if self.look.dashed { dictionary! { "W" => real(w), "S" => "D", "D" => vec![4.into(), 3.into()] } } else { dictionary! { "W" => real(w), "S" => "S" } }
    }

    fn stroke(&self, w: f64) -> String {
        format!("{}{w:.3} w 1 J 1 j\n{}", op(rgb(self.color()), "RG"), if self.look.dashed { "[4 3] 0 d\n" } else { "" })
    }

    /// A line through points as shown, closed or not, filled or not.
    fn line(&mut self, subject: &str, p: &[[f64; 2]], closed: bool, fill: Option<(&str, f64)>) {
        let w = self.mark.shape.width;
        let p: Vec<[f64; 2]> = p.iter().map(|q| self.frame.on_paper(*q)).collect();
        let mut more = dictionary! { "BS" => self.border(w) };
        let flat = |p: &[[f64; 2]]| reals(p.iter().flatten().copied());
        let mut drawn = self.stroke(w);
        if let Some((c, share)) = fill {
            // See-through on the screen: the same shade of it on white.
            let shade = rgb(c).map(|v| 1.0 - (1.0 - v) * share);
            if share >= 1.0 {
                more.set("IC", reals(shade));
                drawn.push_str(&op(shade, "rg"));
            }
        }
        drawn.push_str(&path(&p));
        let filled = fill.is_some_and(|(_, s)| s >= 1.0);
        drawn.push_str(match (closed, filled) {
            (true, true) => "b\n",
            (true, false) => "s\n",
            _ => "S\n",
        });
        let kind = match p.as_slice() {
            _ if self.mark.shape.kind == MarkKind::Highlight || (!closed && p.len() > 2 && self.mark.shape.kind == MarkKind::Pen) => {
                more.set("InkList", vec![flat(&p)]);
                "Ink"
            }
            [_, _] if !closed => {
                more.set("L", flat(&p));
                "Line"
            }
            _ => {
                more.set("Vertices", flat(&p));
                if closed { "Polygon" } else { "PolyLine" }
            }
        };
        self.put(kind, subject, around(&p, w + 1.0), drawn, more);
    }

    fn arrow(&mut self, subject: &str, a: [f64; 2], b: [f64; 2]) {
        let w = self.mark.shape.width;
        let (a, b) = (self.frame.on_paper(a), self.frame.on_paper(b));
        let size = 6.0 + w * 2.5;
        let drawn = format!("{}{}S\n[] 0 d\n{}{}f\n", self.stroke(w), path(&[a, b]), op(rgb(self.color()), "rg"), path(&head(a, b, size)));
        let more = dictionary! {
            "BS" => self.border(w), "IT" => "LineArrow", "L" => reals([a[0], a[1], b[0], b[1]]), "IC" => reals(rgb(self.color())),
            "LE" => vec!["None".into(), "ClosedArrow".into()]
        };
        self.put("Line", subject, around(&[a, b], size + w), drawn, more);
    }

    /// Answers where on the box's edge an arrow to a place leaves it.
    fn words(&mut self, subject: &str, w: &Words) -> impl Fn([f64; 2]) -> [f64; 2] + use<> {
        let long = w.rows.iter().map(|r| width(r, w.size)).fold(w.size * 0.5, f64::max);
        let high = tall(w.rows.len(), w.size);
        let half = [long / 2.0 + 3.0, high / 2.0 + 2.0];
        let (s, c) = w.turn.to_radians().sin_cos();
        let mid = if w.middle { w.at } else { [w.at[0] + long / 2.0 * c - high / 2.0 * s, w.at[1] + long / 2.0 * s + high / 2.0 * c] };
        let border = w.line.unwrap_or(0.0);
        let edge = move |to: [f64; 2]| {
            let d = [to[0] - mid[0], to[1] - mid[1]];
            let (x, y) = ((d[0] * c + d[1] * s).clamp(-half[0], half[0]), (d[1] * c - d[0] * s).clamp(-half[1], half[1]));
            [mid[0] + x * c - y * s, mid[1] + x * s + y * c]
        };
        if w.rows.iter().all(String::is_empty) {
            return edge;
        }
        let clouded = self.look.clouded && border > 0.0;
        let room = if clouded { 5.0 } else { border / 2.0 };
        let o = self.frame.on_paper(mid);
        // On the paper the words may run another way than as shown.
        let turn = (w.turn - self.frame.turn as f64).rem_euclid(360.0);
        let (ps, pc) = (-turn).to_radians().sin_cos();
        let corner = |x: f64, y: f64| [o[0] + x * pc - y * ps, o[1] + x * ps + y * pc];
        let corners = [corner(-half[0], -half[1]), corner(half[0], -half[1]), corner(half[0], half[1]), corner(-half[0], half[1])];
        let mut more = dictionary! {
            "Contents" => text(&w.rows.join("\n")),
            "DA" => text(&format!("{}/Helv {:.2} Tf", op(rgb(self.color()), "rg").replace('\n', " "), w.size)),
            "DS" => text(&format!("font: Helvetica {:.2}pt; text-align:{}; text-valign:middle; margin:2pt; line-height:{:.2}pt; color:{}", w.size, if w.middle { "center" } else { "left" }, w.size * 1.25, w.ink)),
            "BS" => self.border(border)
        };
        more.set("C", reals(if w.solid { vec![1.0, 1.0, 1.0] } else { vec![] }));
        // Drawn unturned about its middle; the form's matrix turns it, which
        // is how Bluebeam keeps turned words.
        let tip = w.tip.map(|t| self.frame.on_paper(t));
        let straight = |x: f64, y: f64| if tip.is_some() { corner(x, y) } else { [o[0] + x, o[1] + y] };
        let square = [straight(-half[0], -half[1]), straight(half[0], -half[1]), straight(half[0], half[1]), straight(-half[0], half[1])];
        // A cloud's bumps go round it as they do on the screen, y down.
        let round: Vec<[f64; 2]> = if clouded { crate::symbol::make::cloud([-half[0], -half[1]], half).into_iter().map(|[x, y]| straight(x, -y)).collect() } else { square.to_vec() };
        if clouded {
            more.set("BE", dictionary! { "S" => "C", "I" => 1 });
        }
        let mut drawn = String::new();
        if border > 0.0 {
            drawn.push_str(&self.stroke(border));
        }
        if w.solid || border > 0.0 {
            let _ = write!(drawn, "1 1 1 rg\n{}{}\n", path(&round), match (w.solid, border > 0.0) {
                (true, true) => "b",
                (true, false) => "h f",
                _ => "s",
            });
        }
        let (tc, ts) = if tip.is_some() { (pc, ps) } else { (1.0, 0.0) };
        drawn.push_str("BT\n");
        drawn.push_str(&op(rgb(w.ink), "rg"));
        let _ = writeln!(drawn, "/Helv {:.3} Tf", w.size);
        for (i, r) in w.rows.iter().enumerate() {
            let x = if w.middle { -width(r, w.size) / 2.0 } else { -long / 2.0 };
            let at = straight(x, high / 2.0 - w.size * (1.0 + 1.25 * i as f64));
            let _ = writeln!(drawn, "{tc:.5} {ts:.5} {:.5} {tc:.5} {:.3} {:.3} Tm <{}> Tj", -ts, at[0], at[1], glyphs(r));
        }
        drawn.push_str("ET\n");
        let mut rect = around(&corners, room);
        if let Some(t) = tip {
            let from = self.frame.on_paper(edge(w.tip.unwrap_or(mid)));
            let size = 6.0 + self.mark.shape.width * 2.0;
            let _ = write!(drawn, "{}{}S\n[] 0 d\n{}{}f\n", self.stroke(self.mark.shape.width), path(&[from, t]), op(rgb(self.color()), "rg"), path(&head(from, t, size)));
            let inner = rect;
            rect = [rect[0].min(t[0] - size), rect[1].min(t[1] - size), rect[2].max(t[0] + size), rect[3].max(t[1] + size)];
            more.set("IT", "FreeTextCallout");
            more.set("CL", reals([t[0], t[1], from[0], from[1]]));
            more.set("LE", "ClosedArrow");
            let inner = if clouded { [inner[0] + room, inner[1] + room, inner[2] - room, inner[3] - room] } else { inner };
            more.set("RD", reals([inner[0] - rect[0], inner[1] - rect[1], rect[2] - inner[2], rect[3] - inner[3]]));
        } else if turn != 0.0 {
            more.set("Rotation", real(turn));
            more.set("SESBox", reals(around(&square, room)));
            more.set("SESTurn", reals([pc, ps, -ps, pc, 0.0, 0.0]));
        }
        if clouded && tip.is_none() {
            more.set("RD", reals([room; 4]));
        }
        self.put("FreeText", subject, rect, drawn, more);
        edge
    }

    /// Words beside a mark, in its own group.
    fn beside(&mut self, says: &str, at: [f64; 2], middle: bool) {
        let ink = self.ink().to_string();
        let size = if self.look.size > 0.0 { self.look.size } else { WORDS };
        let _ = self.words("Note", &Words { turn: 0.0, at, middle, rows: rows(says, size, self.look.wide), size, ink: &ink, line: None, solid: true, tip: None });
    }

    fn draw(&mut self) {
        let s = &self.mark.shape;
        let p = s.points.clone();
        match (s.kind, p.as_slice()) {
            (MarkKind::Pen, [a, .., z]) => {
                let closed = p.len() > 3 && a == z;
                let fill = self.look.fill.clone();
                let p = if closed { &p[..p.len() - 1] } else { &p[..] };
                self.line("Pen", p, closed, fill.as_deref().map(|f| (f, 1.0)));
            }
            (MarkKind::Highlight, _) => self.line("Highlight", &p, false, None),
            (MarkKind::Cloud, [a, b]) => {
                let w = s.width;
                let edge: Vec<_> = crate::symbol::make::cloud(*a, *b).into_iter().map(|q| self.frame.on_paper(q)).collect();
                let corners = [*a, [b[0], a[1]], *b, [a[0], b[1]]].map(|q| self.frame.on_paper(q));
                let more = dictionary! {
                    "BS" => self.border(w), "BE" => dictionary! { "S" => "C", "I" => 1 }, "IT" => "PolygonCloud",
                    "Vertices" => reals(corners.into_iter().flatten())
                };
                let drawn = format!("{}{}s\n", self.stroke(w), path(&edge));
                self.put("Polygon", "Cloud", around(&edge, w + 1.0), drawn, more);
                let text = s.text.clone();
                self.beside(&text, [a[0].min(b[0]), a[1].max(b[1]) + 9.0], false);
            }
            (MarkKind::Arrow, [a, b]) => {
                let text = s.text.clone();
                self.arrow("Arrow", *a, *b);
                self.beside(&text, [a[0] + 5.0, a[1] + 5.0], false);
            }
            (MarkKind::Dimension, [a, b]) => self.dimension(*a, *b),
            (MarkKind::Text, [at, rest @ ..]) => {
                let size = if self.look.size > 0.0 { self.look.size } else { WORDS };
                let ink = self.ink().to_string();
                let line = (!self.look.bare).then_some(s.width * 0.6);
                let words = Words { turn: self.look.turn, at: *at, middle: false, rows: rows(&s.text, size, self.look.wide), size, ink: &ink, line, solid: true, tip: rest.first().copied() };
                let from = self.words(if rest.is_empty() { "Text Box" } else { "Callout" }, &words);
                for tip in rest.iter().skip(1) {
                    let from = from(*tip);
                    self.arrow("Arrow", from, *tip);
                }
            }
            (MarkKind::Symbol, [at, rest @ ..]) => self.symbol(*at, rest.first().copied()),
            _ => {}
        }
    }

    fn dimension(&mut self, a: [f64; 2], b: [f64; 2]) {
        let w = self.mark.shape.width;
        let (a, b) = (self.frame.on_paper(a), self.frame.on_paper(b));
        let u = (b[1] - a[1]).atan2(b[0] - a[0]);
        let lift = self.look.lift;
        let off = |q: [f64; 2], by: f64| [q[0] - by * u.sin(), q[1] + by * u.cos()];
        let (from, to) = (off(a, lift), off(b, lift));
        let tick = |q: [f64; 2]| [[q[0] - 5.0 * (u + 0.8).cos(), q[1] - 5.0 * (u + 0.8).sin()], [q[0] + 5.0 * (u + 0.8).cos(), q[1] + 5.0 * (u + 0.8).sin()]];
        let mut drawn = self.stroke(w);
        for line in [[from, to], tick(from), tick(to)] {
            drawn.push_str(&path(&line));
        }
        if lift != 0.0 {
            for q in [a, b] {
                drawn.push_str(&path(&[q, off(q, lift + 4.0 * lift.signum())]));
            }
        }
        drawn.push_str("S\n");
        let says = [self.mark.label.as_str(), self.mark.shape.text.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ");
        let size = if self.look.size > 0.0 { self.look.size } else { WORDS };
        let long = width(&says, size);
        // Level as shown, over the middle of the line.
        let mid = self.frame.shown([(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0]);
        let corner = |x: f64, y: f64| self.frame.on_paper([mid[0] + x, mid[1] + y]);
        let back = [corner(-long / 2.0 - 3.0, -size * 0.6), corner(long / 2.0 + 3.0, -size * 0.6), corner(long / 2.0 + 3.0, size * 0.6), corner(-long / 2.0 - 3.0, size * 0.6)];
        let at = corner(-long / 2.0, size * 0.36);
        let (ts, tc) = (self.frame.turn as f64).to_radians().sin_cos();
        let _ = write!(drawn, "1 1 1 rg\n{}f\nBT\n{}/Helv {size:.2} Tf\n{tc:.5} {ts:.5} {:.5} {tc:.5} {:.3} {:.3} Tm <{}> Tj\nET\n", path(&back), op(rgb(self.ink()), "rg"), -ts, at[0], at[1], glyphs(&says));
        let mut more = dictionary! {
            "BS" => self.border(w), "IT" => "LineDimension", "L" => reals([a[0], a[1], b[0], b[1]]), "LE" => vec!["OpenArrow".into(), "OpenArrow".into()],
            "Cap" => true, "LL" => real(lift), "Contents" => text(&says),
            "DS" => text(&format!("font: Helvetica {size:.1}pt; text-align:center; color:{}", self.ink()))
        };
        if let Some(s) = self.mark.ft_per_in {
            more.set("Measure", measure(s));
        }
        let all: Vec<_> = [a, b, from, to].into_iter().chain(back).collect();
        self.put("Line", "Length Measurement", around(&all, 8.0 + w), drawn, more);
    }

    fn symbol(&mut self, a: [f64; 2], b: Option<[f64; 2]>) {
        let Some(sketch) = &self.mark.sketch else {
            return self.beside("A symbol that needs a scale here", a, true);
        };
        let u = if sketch.tip.is_some() { b.map_or(0.0, |b| (b[1] - a[1]).atan2(b[0] - a[0])) } else { 0.0 };
        let put = |[x, y]: [f64; 2]| [a[0] + x * u.cos() - y * u.sin(), a[1] + x * u.sin() + y * u.cos()];
        // Words never stand on their head.
        let deg = u.to_degrees();
        let deg = if deg >= 89.5 { deg - 180.0 } else if deg < -90.5 { deg + 180.0 } else { deg };
        let points = b.filter(|_| sketch.tip.is_none());
        let color = self.ink().to_string();
        for part in &sketch.parts {
            match part {
                Ink::Line { points, closed, arrow } => {
                    let p: Vec<_> = points.iter().map(|q| put(*q)).collect();
                    match p.as_slice() {
                        [a, b] if *arrow => self.arrow("Symbol", *a, *b),
                        [.., a, b] if *arrow => {
                            let (a, b) = (*a, *b);
                            self.line("Symbol", &p[..p.len() - 1], false, None);
                            self.arrow("Symbol", a, b);
                        }
                        _ => self.line("Symbol", &p, *closed, None),
                    }
                }
                Ink::Circle { at, r } => {
                    let (w, o) = (self.mark.shape.width, self.frame.on_paper(put(*at)));
                    let ring: Vec<_> = (0..72).map(|i| f64::from(i) / 72.0 * std::f64::consts::TAU).map(|t| [o[0] + r * t.cos(), o[1] + r * t.sin()]).collect();
                    let drawn = format!("{}{}s\n", self.stroke(w), path(&ring));
                    let room = w / 2.0;
                    let more = dictionary! { "BS" => self.border(w), "RD" => reals([room; 4]) };
                    self.put("Circle", "Symbol", [o[0] - r - room, o[1] - r - room, o[0] + r + room, o[1] + r + room], drawn, more);
                }
                Ink::Words { at, rows, size, boxed } => {
                    let line = boxed.then_some(self.mark.shape.width);
                    let _ = self.words("Symbol", &Words { turn: deg, at: put(*at), middle: true, rows: rows.clone(), size: *size, ink: &color, line, solid: true, tip: points });
                }
            }
        }
    }
}

/// How lengths are read, as Bluebeam writes it.
fn measure(ft_per_in: f64) -> Dictionary {
    let count = |c: f64, unit: &str, parts: i64| {
        dictionary! { "Type" => "NumberFormat", "C" => real(c), "U" => text(unit), "D" => parts, "F" => "F", "FD" => true, "SS" => text(if unit == "'" { "-" } else { "" }) }
    };
    dictionary! {
        "Type" => "Measure", "Subtype" => "RL", "R" => text(&format!("1 in = {ft_per_in} ft' in\"")),
        "X" => vec![count(ft_per_in / 72.0, "'", 32).into()],
        "D" => vec![count(1.0, "'", 32).into(), count(12.0, "\"", 32).into()],
        "A" => vec![count(1.0, "sf", 100).into()]
    }
}
