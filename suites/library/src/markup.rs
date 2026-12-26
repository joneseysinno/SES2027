//! Marks people draw over a filed PDF (ADR 0199): what travels between the
//! screen and the server, and how marks not yet sent lie over stored ones.
//!
//! A place is in points from the top left of the page as shown (ADR 0195).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

use crate::symbol::{FLIP, Placed, Symbol, Symbols};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkKind {
    /// A line through every point.
    Pen,
    /// A wide see-through line.
    Highlight,
    /// A revision cloud: two opposite corners.
    Cloud,
    /// From the first point to the head at the second.
    Arrow,
    /// Words with their box's top left at the first point. Any more points
    /// are what the note points at.
    Text,
    /// The building's length between two points, by the scale there.
    Dimension,
    /// An engineering symbol, drawn from its values.
    Symbol,
}

impl MarkKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pen => "Pen",
            Self::Highlight => "Highlight",
            Self::Cloud => "Cloud",
            Self::Arrow => "Arrow",
            Self::Text => "Note",
            Self::Dimension => "Dimension",
            Self::Symbol => "Symbol",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub kind: MarkKind,
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub text: String,
    /// `#rrggbb`.
    pub color: String,
    /// Line width on paper, points.
    pub width: f64,
    /// Which symbol, for a mark that is one. Its first point is the anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<Placed>,
    /// How it looked in the program it came from, where that is not how SES
    /// draws one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
}

/// What a mark from another program keeps of how it was drawn there. A zero
/// is SES's own way.
#[derive(Debug, Clone, Default, PartialEq, minicbor::Encode, minicbor::Decode, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// Height of the words, points.
    #[n(0)]
    pub size: f64,
    /// Words go on to a new line at this width, points.
    #[n(1)]
    pub wide: f64,
    /// Words turned this far clockwise about their corner, degrees.
    #[n(2)]
    pub turn: f64,
    /// How far a dimension's line stands off from what it measures, points.
    /// Above it when it runs to the right.
    #[n(3)]
    pub lift: f64,
    /// How much shows, up to 1.
    #[n(4)]
    pub faint: f64,
    #[n(5)]
    pub dashed: bool,
    /// Words with no line round them.
    #[n(6)]
    pub bare: bool,
    /// What a closed line is filled with, `#rrggbb`.
    #[n(7)]
    pub fill: Option<String>,
    /// While the mark has the first color, its words have the second.
    #[n(8)]
    pub ink: Option<[String; 2]>,
    /// The line round its words is a cloud.
    #[n(9)]
    pub clouded: bool,
}

/// Where a mark stands in a review.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Nothing is asked: a beam tag, a dimension.
    #[default]
    Plain,
    /// Someone has to look at it.
    Open,
    /// Someone answered; whoever asked has not agreed yet.
    Answered,
    /// Done.
    Resolved,
}

impl Status {
    pub const ALL: [Self; 4] = [Self::Plain, Self::Open, Self::Answered, Self::Resolved];

    pub fn id(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Open => "open",
            Self::Answered => "answered",
            Self::Resolved => "resolved",
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "No status",
            Self::Open => "Open",
            Self::Answered => "Answered",
            Self::Resolved => "Resolved",
        }
    }

    /// After a reply the next move is the other side's. What is done stays
    /// done until someone opens it again.
    pub fn after_reply(self, by_asker: bool) -> Self {
        match self {
            Self::Resolved => Self::Resolved,
            _ if by_asker => Self::Open,
            _ => Self::Answered,
        }
    }
}

/// Whether a mark carried to a new issue still fits the drawing there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// It does, or a person has looked.
    #[default]
    Fits,
    /// The drawing changed where the mark is.
    Changed,
    /// SES could not tell, as on a scan.
    Unsure,
}

impl Fit {
    pub fn says(self) -> &'static str {
        match self {
            Self::Fits => "",
            Self::Changed => "The drawing changed here since the mark was made.",
            Self::Unsure => "SES could not tell whether the drawing changed here.",
        }
    }
}

/// What someone answered to a mark. Written once: a second thought is a
/// second reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub id: NodeRef,
    pub text: String,
    pub by: NodeRef,
    pub made_ms: i64,
    /// Taken off; it can be put back.
    #[serde(default)]
    pub removed: bool,
    /// Who took it off or put it back last; else who wrote it.
    pub last: NodeRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came: Option<Came>,
}

/// Height of SES's own words on paper, points.
pub const WORDS: f64 = 14.0;

impl Shape {
    pub fn new(kind: MarkKind, points: Vec<[f64; 2]>) -> Self {
        Self { kind, points, text: String::new(), color: "#d32f2f".into(), width: 1.5, symbol: None, look: None }
    }

    /// What to call it.
    pub fn title<'a>(&'a self, known: &'a Symbols) -> &'a str {
        self.symbol.as_ref().and_then(|s| s.symbol(known)).map_or(self.kind.label(), |s| &s.name)
    }

    /// Everything that can be changed, as it is here.
    pub fn as_edit(&self) -> MarkEdit {
        MarkEdit {
            points: Some(self.points.clone()),
            text: Some(self.text.clone()),
            color: Some(self.color.clone()),
            values: self.symbol.as_ref().map(|s| s.values.clone()).unwrap_or_default(),
            version: self.symbol.as_ref().map(|s| s.version),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkDto {
    pub id: NodeRef,
    pub shape: Shape,
    /// Who drew it.
    pub author: NodeRef,
    pub made_ms: i64,
    /// Who changed it last, and when.
    pub changed_by: NodeRef,
    pub changed_ms: i64,
    /// Taken off the sheet; it can be put back.
    #[serde(default)]
    pub removed: bool,
    /// It was in the PDF, drawn in another program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came: Option<Came>,
    #[serde(default)]
    pub status: Status,
    /// Who should deal with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned: Option<NodeRef>,
    /// Oldest first, removed ones too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<Reply>,
    /// The issue it was carried here from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<String>,
    #[serde(default)]
    pub fit: Fit,
}

impl MarkDto {
    pub fn new(id: NodeRef, shape: Shape, author: NodeRef, made_ms: i64) -> Self {
        Self { id, shape, author, made_ms, changed_by: author, changed_ms: made_ms, removed: false, came: None, status: Status::Plain, assigned: None, replies: vec![], carried: None, fit: Fit::Fits }
    }

    /// Whether `person` is who drew it. For one from a PDF nobody here is.
    pub fn asked_by(&self, person: NodeRef) -> bool {
        self.came.is_none() && self.author == person
    }
}

/// Where a mark that was in the PDF came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Came {
    /// Who drew it, as the PDF says. May be empty.
    pub author: String,
}

/// The marks other programs left in a PDF.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InPdf {
    /// Marks not brought in yet, on each page that has any.
    pub waiting: Vec<(u32, usize)>,
    /// What SES cannot draw, so it stays as it is in the PDF: a name for
    /// each kind, and how many.
    pub left: Vec<(String, usize)>,
}

impl InPdf {
    pub fn total(&self) -> usize {
        self.waiting.iter().map(|(_, n)| n).sum()
    }
}

/// One stored version of a mark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkVersion {
    pub shape: Shape,
    pub removed: bool,
    pub by: NodeRef,
    pub at_ms: i64,
    #[serde(default)]
    pub came: bool,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub assigned: Option<NodeRef>,
    /// The issue this version is on, for each one but those on the issue
    /// that was asked for.
    #[serde(default)]
    pub on: Option<String>,
    /// This version carried it on from the issue before.
    #[serde(default)]
    pub carried: bool,
    #[serde(default)]
    pub fit: Fit,
}

impl MarkVersion {
    /// What this version did, to follow the name of who did it. `name` says
    /// what a person is called.
    pub fn did(&self, before: Option<&MarkVersion>, known: &Symbols, name: &dyn Fn(&NodeRef) -> String) -> String {
        let Some(was) = before else { return if self.came { "brought it in from the PDF" } else { "drew it" }.into() };
        if self.carried {
            return "carried it forward to a new issue".into();
        }
        let mut did = Vec::new();
        if self.removed != was.removed {
            did.push(if self.removed { "removed it" } else { "put it back" }.to_string());
        }
        if self.shape.points != was.shape.points {
            did.push("moved it".into());
        }
        if self.fit != was.fit && self.shape.points == was.shape.points {
            did.push(if self.fit == Fit::Fits { "said it still fits" } else { "asked for another look at its place" }.into());
        }
        if self.shape.text != was.shape.text {
            did.push(if self.shape.text.is_empty() { "cleared the note".into() } else { format!("wrote \u{201c}{}\u{201d}", self.shape.text) });
        }
        if self.shape.color != was.shape.color {
            did.push("changed the color".into());
        }
        if let (Some(now), Some(before)) = (&self.shape.symbol, &was.shape.symbol) {
            for (key, v) in now.values.iter().filter(|(k, v)| before.values.get(*k) != Some(*v)) {
                let value = now.symbol(known).and_then(|s| s.values.iter().find(|v| v.key == *key));
                did.push(if key == FLIP {
                    "turned it over".into()
                } else {
                    format!("changed {} from {} to {v}", value.map_or(key.clone(), |k| k.label.to_lowercase()), before.values.get(key).map_or("", String::as_str))
                });
            }
            if now.version != before.version {
                did.push(format!("changed it to version {} of the symbol", now.version));
            }
        }
        if self.assigned != was.assigned {
            did.push(self.assigned.as_ref().map_or("assigned it to nobody".into(), |p| format!("assigned it to {}", name(p))));
        }
        if self.status != was.status {
            did.push(if self.status == Status::Plain { "took its status off".into() } else { format!("made it {}", self.status.label().to_lowercase()) });
        }
        did.join(", ")
    }
}

/// The marks on one page of a filing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageMarks {
    /// Goes up with every change to any mark on the page.
    pub revision: u64,
    /// The caller may draw here.
    pub can_work: bool,
    /// Removed ones too, marked so.
    pub marks: Vec<MarkDto>,
    /// How the symbols people made are drawn, for those on this page.
    #[serde(default)]
    pub symbols: Vec<Symbol>,
}

impl PageMarks {
    /// The marks that were in the PDF are among these, so the sheet is drawn
    /// without its own copy of them.
    pub fn brought(&self) -> bool {
        self.marks.iter().any(|m| m.came.is_some() && m.carried.is_none())
    }
}

/// Every mark of a set, for the list across its sheets.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
    /// Who a mark can be assigned to: the project's team.
    pub team: Vec<NodeRef>,
    pub rows: Vec<ReviewRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewRow {
    pub page: u32,
    pub mark: MarkDto,
    pub says: String,
}

/// A mark in one line: what it is, what it measures or states, its note.
pub fn in_words(title: &str, label: &str, text: &str) -> String {
    if label.starts_with(title) {
        return label.to_string();
    }
    let said: Vec<&str> = [label, text].into_iter().filter(|s| !s.is_empty()).collect();
    if said.is_empty() { title.to_string() } else { format!("{title}: {}", said.join(" ")) }
}

/// Marks on earlier issues of a set that are not on this one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Behind {
    pub sheets: Vec<SheetBehind>,
    /// Marks left out as this PDF has them in it, not brought in yet.
    pub in_pdf: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetBehind {
    pub edition: NodeRef,
    /// What the issue is called.
    pub issue: String,
    pub page: u32,
    /// The sheet's own number, such as S-1, where it can be read.
    pub number: Option<String>,
    /// The sheet of this issue it became. None: SES found none.
    pub to: Option<u32>,
    /// Marks someone still has to deal with, and those with no status.
    pub open: usize,
    pub plain: usize,
}

impl Behind {
    /// Open marks and ones with no status, on sheets this issue has or on
    /// those it does not.
    pub fn count(&self, matched: bool) -> (usize, usize) {
        self.sheets.iter().filter(|s| s.to.is_some() == matched).fold((0, 0), |(o, p), s| (o + s.open, p + s.plain))
    }
}

/// Which marks to carry forward.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Carry {
    /// Those with no status too.
    pub plain: bool,
    /// Sheets a person matched: the edition, its page, the page here.
    #[serde(default)]
    pub to: Vec<(NodeRef, u32, u32)>,
}

/// What was carried.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CarriedMarks {
    pub marks: usize,
    /// Of them, those whose place a person should look at.
    pub look: usize,
    pub first: Option<u32>,
}

/// Who a mark goes to. Nobody is an answer too.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Assign {
    pub person: Option<NodeRef>,
}

/// What to change about a mark. What is `None` stays as it is, so a new
/// place and a new color sent apart both land.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MarkEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// A symbol's values, each on its own: two people changing different
    /// ones both get theirs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
    /// Draw the symbol as this version of it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assign: Option<Assign>,
    /// Whether it fits where it is, as a person sees it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<Fit>,
}

impl MarkEdit {
    /// Whoever moves a mark has looked at its place.
    pub fn fit_after(&self, was: Fit) -> Fit {
        self.fit.unwrap_or(if self.points.is_some() { Fit::Fits } else { was })
    }

    /// The status after it. A mark given to someone asks something of them.
    pub fn status_after(&self, was: Status) -> Status {
        self.status.unwrap_or(match self.assign {
            Some(Assign { person: Some(_) }) if was == Status::Plain => Status::Open,
            _ => was,
        })
    }

    pub fn change(&self, shape: &mut Shape) {
        if let Some(p) = &self.points {
            shape.points.clone_from(p);
        }
        if let Some(t) = &self.text {
            shape.text.clone_from(t);
        }
        if let Some(c) = &self.color {
            shape.color.clone_from(c);
        }
        if let Some(s) = &mut shape.symbol {
            s.values.extend(self.values.clone());
            s.version = self.version.unwrap_or(s.version);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Add(Shape),
    Edit(MarkEdit),
    Remove,
    Restore,
    /// Answer it. The screen picks the reply's id, as it does a mark's.
    Reply { id: NodeRef, text: String },
    /// Take a reply off, or put it back.
    ReplyOff { id: NodeRef, off: bool },
}

/// One change to one mark. The screen picks a new mark's id, so the same
/// change sent twice makes one mark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub mark: NodeRef,
    pub what: What,
}

/// The server's answer to a list of changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Changed {
    pub revision: u64,
    /// For each change in order: why it was refused, or nothing.
    pub refused: Vec<Option<String>>,
}

/// An area of a sheet and the scale it is drawn at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleView {
    pub name: String,
    /// Left, top, right, bottom.
    pub rect: [f64; 4],
    /// Feet of building to an inch of paper: 4 for 1/4" = 1'-0".
    pub ft_per_in: f64,
}

/// The scales of one page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SheetScales {
    pub views: Vec<ScaleView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScalesDto {
    pub version: u64,
    pub scales: SheetScales,
}

/// The scale at a place: of the smallest view round it, so a detail set
/// inside a plan has its own.
pub fn scale_at(views: &[ScaleView], at: [f64; 2]) -> Option<f64> {
    let area = |r: &[f64; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    views
        .iter()
        .filter(|v| at[0] >= v.rect[0] && at[0] <= v.rect[2] && at[1] >= v.rect[1] && at[1] <= v.rect[3])
        .min_by(|a, b| area(&a.rect).total_cmp(&area(&b.rect)))
        .map(|v| v.ft_per_in)
}

/// Stored marks with the changes still on their way laid over them, as
/// `me` should see the page now. Removed ones stay in the list, marked so.
pub fn lay_over<'a>(stored: &[MarkDto], waiting: impl IntoIterator<Item = &'a Change>, me: NodeRef, now_ms: i64) -> Vec<MarkDto> {
    let mut out = stored.to_vec();
    for c in waiting {
        let have = out.iter_mut().find(|m| m.id == c.mark);
        match (&c.what, have) {
            (What::Add(shape), None) => out.push(MarkDto::new(c.mark, shape.clone(), me, now_ms)),
            (What::Add(_), Some(_)) | (_, None) => {}
            (What::Reply { id, text }, Some(m)) => {
                if m.replies.iter().all(|r| r.id != *id) {
                    m.status = m.status.after_reply(m.asked_by(me));
                    m.replies.push(Reply { id: *id, text: text.clone(), by: me, made_ms: now_ms, removed: false, last: me, came: None });
                }
            }
            (What::ReplyOff { id, off }, Some(m)) => {
                if let Some(r) = m.replies.iter_mut().find(|r| r.id == *id) {
                    (r.removed, r.last) = (*off, me);
                }
            }
            (what, Some(m)) => {
                match what {
                    What::Edit(e) => {
                        e.change(&mut m.shape);
                        m.status = e.status_after(m.status);
                        m.fit = e.fit_after(m.fit);
                        m.assigned = e.assign.map_or(m.assigned, |a| a.person);
                    }
                    What::Remove => m.removed = true,
                    _ => m.removed = false,
                }
                (m.changed_by, m.changed_ms) = (me, now_ms);
            }
        }
    }
    out
}

/// The change that takes `change` back, given the marks before it. A reply
/// is not undone, as others may have read it: it can be taken off.
pub fn undo_of(change: &Change, before: &[MarkDto]) -> Option<Change> {
    let what = match &change.what {
        What::Add(_) | What::Restore => What::Remove,
        What::Remove => What::Restore,
        What::Edit(e) => {
            let mark = before.iter().find(|m| m.id == change.mark)?;
            let was = &mark.shape;
            What::Edit(MarkEdit {
                points: e.points.as_ref().map(|_| was.points.clone()),
                text: e.text.as_ref().map(|_| was.text.clone()),
                color: e.color.as_ref().map(|_| was.color.clone()),
                // One never set before, such as a flip, goes back to nothing.
                values: e.values.keys().map(|k| (k.clone(), was.symbol.as_ref().and_then(|s| s.values.get(k)).cloned().unwrap_or_default())).collect(),
                version: e.version.and(was.symbol.as_ref()).map(|s| s.version),
                // Assigning may have opened it.
                status: (e.status.is_some() || e.assign.is_some()).then_some(mark.status),
                assign: e.assign.map(|_| Assign { person: mark.assigned }),
                fit: (e.fit.is_some() || e.points.is_some()).then_some(mark.fit),
            })
        }
        What::Reply { .. } | What::ReplyOff { .. } => return None,
    };
    Some(Change { mark: change.mark, what })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow(x: f64) -> Shape {
        Shape { kind: MarkKind::Arrow, points: vec![[x, 0.0], [x, 9.0]], text: String::new(), color: "#d32f2f".into(), width: 1.5, symbol: None, look: None }
    }

    #[test]
    fn changes_on_their_way_show_at_once_and_undo_takes_them_back() {
        let me = NodeRef::new(1, 1);
        let id = NodeRef::new(90, 5);
        let stored = vec![MarkDto { changed_ms: 1, ..MarkDto::new(id, arrow(1.0), me, 0) }];
        let moved = Change { mark: id, what: What::Edit(MarkEdit { points: Some(arrow(7.0).points), ..Default::default() }) };
        let red = Change { mark: id, what: What::Edit(MarkEdit { color: Some("#000000".into()), ..Default::default() }) };
        let added = Change { mark: NodeRef::new(90, 6), what: What::Add(arrow(3.0)) };
        let seen = lay_over(&stored, [&moved, &red, &added], me, 1);
        assert_eq!(seen.len(), 2);
        assert_eq!((seen[0].shape.points[0][0], seen[0].shape.color.as_str()), (7.0, "#000000"));

        let back = undo_of(&moved, &stored).unwrap();
        assert_eq!(lay_over(&stored, [&moved, &back], me, 1), stored);
        let gone = Change { mark: id, what: What::Remove };
        assert!(lay_over(&stored, [&gone], me, 1)[0].removed);
        assert_eq!(lay_over(&stored, [&gone, &undo_of(&gone, &stored).unwrap()], me, 1), stored);
        // Already stored and still waiting for the answer: one mark.
        let again = Change { mark: id, what: What::Add(arrow(1.0)) };
        assert_eq!(lay_over(&stored, [&again], me, 1), stored);
    }

    #[test]
    fn a_version_says_what_it_did() {
        let v = |shape: Shape, removed| MarkVersion { shape, removed, by: NodeRef::new(1, 1), at_ms: 0, came: false, status: Status::Plain, assigned: None, on: None, carried: false, fit: Fit::Fits };
        let (one, two) = (v(arrow(1.0), false), v(Shape { text: "B2-3".into(), ..arrow(5.0) }, false));
        assert_eq!(one.did(None, &Symbols::default(), &|_| "Bea".into()), "drew it");
        assert_eq!(two.did(Some(&one), &Symbols::default(), &|_| "Bea".into()), "moved it, wrote \u{201c}B2-3\u{201d}");
        assert_eq!(v(arrow(1.0), true).did(Some(&one), &Symbols::default(), &|_| "Bea".into()), "removed it");
    }

    #[test]
    fn a_reply_passes_the_mark_to_the_other_side() {
        let (ada, bea, id) = (NodeRef::new(1, 1), NodeRef::new(1, 2), NodeRef::new(90, 5));
        let say = |n: u128| Change { mark: id, what: What::Reply { id: NodeRef::new(96, n), text: "yes".into() } };
        let drawn = vec![MarkDto::new(id, arrow(1.0), ada, 0)];
        let answered = lay_over(&drawn, [&say(1), &say(1)], bea, 1);
        assert_eq!((answered[0].status, answered[0].replies.len()), (Status::Answered, 1), "sent twice, said once");
        let asked = lay_over(&answered, [&say(2)], ada, 2);
        assert_eq!(asked[0].status, Status::Open);
        let done = Change { mark: id, what: What::Edit(MarkEdit { status: Some(Status::Resolved), ..Default::default() }) };
        assert_eq!(lay_over(&asked, [&done, &say(3)], bea, 3)[0].status, Status::Resolved);
        assert_eq!(undo_of(&say(4), &asked), None);
    }

    #[test]
    fn a_mark_given_to_someone_is_open_and_undo_takes_both_back() {
        let (ada, bea, id) = (NodeRef::new(1, 1), NodeRef::new(1, 2), NodeRef::new(90, 5));
        let stored = vec![MarkDto::new(id, arrow(1.0), ada, 1)];
        let give = Change { mark: id, what: What::Edit(MarkEdit { assign: Some(Assign { person: Some(bea) }), ..Default::default() }) };
        let now = lay_over(&stored, [&give], ada, 1);
        assert_eq!((now[0].status, now[0].assigned), (Status::Open, Some(bea)));
        assert_eq!(lay_over(&now, [&undo_of(&give, &stored).unwrap()], ada, 1), stored);
        let v = |m: &MarkDto| MarkVersion { shape: m.shape.clone(), removed: false, by: ada, at_ms: 0, came: false, status: m.status, assigned: m.assigned, on: None, carried: false, fit: Fit::Fits };
        assert_eq!(v(&now[0]).did(Some(&v(&stored[0])), &Symbols::default(), &|_| "Bea".into()), "assigned it to Bea, made it open");
    }

    #[test]
    fn two_people_change_different_values_of_one_symbol() {
        let me = NodeRef::new(1, 1);
        let id = NodeRef::new(90, 5);
        let symbol = crate::symbol::all().find(|s| s.id == "snow-drift").map(crate::symbol::Symbol::fresh);
        let stored = vec![MarkDto { changed_ms: 1, ..MarkDto::new(id, Shape { kind: MarkKind::Symbol, symbol, ..arrow(1.0) }, me, 0) }];
        let set = |k: &str, v: &str| Change { mark: id, what: What::Edit(MarkEdit { values: [(k.to_string(), v.to_string())].into(), ..Default::default() }) };
        let (high, width) = (set("high", "60"), set("width", "12"));
        let now = lay_over(&stored, [&high, &width], me, 1);
        let version = |m: &MarkDto| MarkVersion { shape: m.shape.clone(), removed: false, by: me, at_ms: 0, came: false, status: Status::Plain, assigned: None, on: None, carried: false, fit: Fit::Fits };
        assert_eq!(version(&now[0]).did(Some(&version(&stored[0])), &Symbols::default(), &|_| "Bea".into()), "changed high end from 48 to 60, changed drift width from 10 to 12");
        let back = undo_of(&high, &stored).unwrap();
        assert_eq!(lay_over(&stored, [&high, &back], me, 1), stored);
    }

    #[test]
    fn a_detail_inside_a_plan_has_its_own_scale() {
        let views = [
            ScaleView { name: "Plan".into(), rect: [0.0, 0.0, 1000.0, 1000.0], ft_per_in: 4.0 },
            ScaleView { name: "Detail".into(), rect: [100.0, 100.0, 300.0, 300.0], ft_per_in: 1.0 },
        ];
        assert_eq!(scale_at(&views, [50.0, 50.0]), Some(4.0));
        assert_eq!(scale_at(&views, [200.0, 200.0]), Some(1.0));
        assert_eq!(scale_at(&views, [2000.0, 0.0]), None);
    }
}
