//! Marks on a filed PDF: who may draw, and one record a mark (ADR 0199).
//!
//! A sheet is a filing, an edition and a page. The marks and scales of one
//! edition do not show on another, whose sheets may differ (ADR 0203).

use std::collections::BTreeMap;

use ses_ports::migrate::content_id;
use ses_ports::{Edge, Graph, GraphExt, GraphResult, NodeRef, Op, Principal, Record, SesError, SesResult, now_ms, spaces};

use super::service::LibraryService;
use super::store;
use crate::kinds;
use crate::markup::*;
use crate::symbol::{Placed, Sketch, Symbols};

pub(super) const MAX_POINTS: usize = 5000;
/// The most places one note can point at.
const MAX_TIPS: usize = 40;
pub(super) const MAX_WORDS: usize = 2000;
const MAX_CHANGES: usize = 500;
const MAX_VIEWS: usize = 60;
const MAX_PAGES: u32 = 10_000;
/// Farther from the corner than any sheet reaches, points.
const FAR: f64 = 100_000.0;
const PAGE: &str = "page";

/// A mark. Taken off, it stays with `removed` set: it can be put back, and
/// the page's revision never goes down. The ledger keeps every version;
/// `mark.last` in the same commit says whose each one is.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct MarkNode {
    #[n(0)]
    kind: u8,
    /// x, y, x, y...
    #[n(1)]
    points: Vec<f64>,
    #[n(2)]
    text: String,
    #[n(3)]
    color: String,
    #[n(4)]
    width: f64,
    #[n(5)]
    made_ms: i64,
    #[n(6)]
    removed: bool,
    /// When this version was stored.
    #[n(7)]
    pub(super) changed_ms: i64,
    #[n(8)]
    symbol: Option<PlacedPart>,
    #[n(9)]
    look: Option<Look>,
    /// Who drew it in another program, for one that was in the PDF.
    #[n(10)]
    pub(super) came: Option<String>,
    /// Its place in `STATUSES`. None: the first.
    #[n(11)]
    status: Option<u8>,
    /// Its place in `FITS`. None: the first.
    #[n(12)]
    fit: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
struct PlacedPart {
    #[n(0)]
    id: String,
    #[n(1)]
    version: u32,
    #[n(2)]
    values: BTreeMap<String, String>,
}

impl Record for MarkNode {}

/// A reply to a mark. Its words never change.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ReplyNode {
    #[n(0)]
    pub(super) text: String,
    #[n(1)]
    pub(super) made_ms: i64,
    #[n(2)]
    pub(super) removed: bool,
    /// Who wrote it in another program, for one that was in the PDF.
    #[n(3)]
    pub(super) came: Option<String>,
}

impl Record for ReplyNode {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ViewPart {
    #[n(0)]
    pub(super) name: String,
    #[n(1)]
    pub(super) rect: Vec<f64>,
    #[n(2)]
    pub(super) ft_per_in: f64,
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ScalesNode {
    #[n(0)]
    pub(super) views: Vec<ViewPart>,
}

impl Record for ScalesNode {}

/// Stored numbers: add at the end, never change one.
const KINDS: [MarkKind; 7] = [MarkKind::Pen, MarkKind::Highlight, MarkKind::Cloud, MarkKind::Arrow, MarkKind::Text, MarkKind::Dimension, MarkKind::Symbol];

/// Stored numbers too.
const STATUSES: [Status; 4] = [Status::Plain, Status::Open, Status::Answered, Status::Resolved];

/// And these.
const FITS: [Fit; 3] = [Fit::Fits, Fit::Changed, Fit::Unsure];

impl MarkNode {
    fn fit(&self) -> Fit {
        self.fit.and_then(|n| FITS.get(usize::from(n)).copied()).unwrap_or_default()
    }

    fn set_fit(&mut self, f: Fit) {
        self.fit = FITS.iter().position(|t| *t == f).filter(|n| *n > 0).map(|n| n as u8);
    }

    /// The same mark on a new issue, at the places it has there.
    pub(super) fn carried(m: &MarkDto, points: Vec<[f64; 2]>, fit: Fit) -> Self {
        let mut node = Self::of(&Shape { points, ..m.shape.clone() }, m.made_ms);
        node.changed_ms = now_ms();
        node.came = m.came.as_ref().map(|c| c.author.clone());
        node.set_status(m.status);
        node.set_fit(fit);
        node
    }

    fn status(&self) -> Status {
        self.status.and_then(|n| STATUSES.get(usize::from(n)).copied()).unwrap_or_default()
    }

    pub(super) fn set_status(&mut self, s: Status) {
        self.status = STATUSES.iter().position(|t| *t == s).filter(|n| *n > 0).map(|n| n as u8);
    }

    pub(super) fn of(shape: &Shape, made_ms: i64) -> Self {
        let mut node = Self { kind: 0, points: vec![], text: String::new(), color: String::new(), width: 0.0, made_ms, removed: false, changed_ms: made_ms, symbol: None, look: None, came: None, status: None, fit: None };
        node.set(shape);
        node
    }

    fn set(&mut self, s: &Shape) {
        self.kind = KINDS.iter().position(|k| *k == s.kind).unwrap_or(0) as u8;
        self.points = s.points.iter().flatten().copied().collect();
        self.text.clone_from(&s.text);
        self.color.clone_from(&s.color);
        self.width = s.width;
        self.symbol = s.symbol.as_ref().map(|p| PlacedPart { id: p.id.clone(), version: p.version, values: p.values.clone() });
        self.look.clone_from(&s.look);
    }

    fn shape(&self) -> Shape {
        Shape {
            kind: KINDS.get(usize::from(self.kind)).copied().unwrap_or(MarkKind::Pen),
            points: self.points.chunks_exact(2).map(|p| [p[0], p[1]]).collect(),
            text: self.text.clone(),
            color: self.color.clone(),
            width: self.width,
            symbol: self.symbol.as_ref().map(|p| Placed { id: p.id.clone(), version: p.version, values: p.values.clone() }),
            look: self.look.clone(),
        }
    }
}

/// One page of one edition of a filing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sheet {
    pub(super) filing: NodeRef,
    pub(super) edition: NodeRef,
    pub(super) page: u32,
}

impl Sheet {
    fn of(edge: &Edge) -> Option<Self> {
        Some(Self { filing: edge.role("filing")?, edition: edge.role("edition")?, page: edge.attr(PAGE)?.parse().ok()? })
    }

    /// What says that `node` belongs to this sheet.
    pub(super) fn edge(&self, kind: &str, role: &str, node: NodeRef) -> Edge {
        store::edge_attr(kind, &[(role, node), ("filing", self.filing), ("edition", self.edition)], PAGE, &self.page.to_string())
    }

    /// The nodes that belong to it. Of marks, the removed ones too.
    fn nodes(&self, g: &dyn Graph, kind: &str, role: &str) -> GraphResult<Vec<NodeRef>> {
        Ok(g.edges_at(&self.filing, Some(kind))?.iter().filter(|e| Self::of(e) == Some(*self)).filter_map(|e| e.role(role)).collect())
    }

    fn marks(&self, g: &dyn Graph) -> GraphResult<Vec<NodeRef>> {
        self.nodes(g, kinds::MARK_ON, "mark")
    }

    fn replies(&self, g: &dyn Graph) -> GraphResult<Vec<(NodeRef, NodeRef)>> {
        let on = g.edges_at(&self.filing, Some(kinds::REPLY_ON))?;
        Ok(on.iter().filter(|e| Self::of(e) == Some(*self)).filter_map(|e| Some((e.role("mark")?, e.role("reply")?))).collect())
    }

    /// Every store of a mark or a reply adds one to its version and none is
    /// ever deleted, so the sum only goes up.
    fn revision(&self, g: &dyn Graph) -> GraphResult<u64> {
        let replies = self.replies(g)?.into_iter().map(|(_, r)| r);
        self.marks(g)?.into_iter().chain(replies).map(|n| g.version(&n)).sum()
    }

    /// What stores a new reply to a mark on this sheet.
    pub(super) fn answer(&self, mark: NodeRef, id: NodeRef, reply: &ReplyNode, person: NodeRef) -> GraphResult<Vec<Op>> {
        let on = [("reply", id), ("mark", mark), ("filing", self.filing), ("edition", self.edition)];
        Ok(vec![
            Op::put_record(id, reply)?,
            Op::LinkAs(store::edge_attr(kinds::REPLY_ON, &on, PAGE, &self.page.to_string())),
            Op::LinkAs(store::edge(kinds::REPLY_BY, &[("reply", id), ("person", person)])),
            Op::LinkAs(store::edge(kinds::REPLY_LAST, &[("reply", id), ("person", person)])),
        ])
    }

    /// Scales from before editions keep the id they had.
    pub(super) fn scales(&self, g: &dyn Graph) -> GraphResult<NodeRef> {
        let Self { filing, edition, page } = self;
        let have = self.nodes(g, kinds::SCALES_ON, "scales")?.first().copied();
        Ok(have.unwrap_or_else(|| NodeRef::new(spaces::SHEET_SCALES.id, content_id(&format!("library.scales/v2/{filing}/{edition}/{page}")))))
    }
}

/// Put the marks and scales a filing has from before editions on its first.
pub(super) fn adopt(g: &dyn Graph, filing: NodeRef, edition: NodeRef) -> GraphResult<Vec<Op>> {
    let mut ops = Vec::new();
    for (kind, role) in [(kinds::MARK_ON, "mark"), (kinds::SCALES_ON, "scales")] {
        for old in g.edges_at(&filing, Some(kind))? {
            let (Some(node), Some(page)) = (old.role(role), old.attr(PAGE).and_then(|p| p.parse().ok())) else { continue };
            ops.extend([Op::Unlink(old.id), Op::LinkAs(Sheet { filing, edition, page }.edge(kind, role, node))]);
        }
    }
    Ok(ops)
}

pub(super) fn placed(g: &dyn Graph, node: &NodeRef, kind: &str) -> GraphResult<Option<Sheet>> {
    Ok(g.edges_at(node, Some(kind))?.iter().find_map(Sheet::of))
}

pub(super) fn register_documents(docs: &ses_ports::Documents) {
    for (space, kind) in [(spaces::SHEET_MARK, kinds::MARK_ON), (spaces::SHEET_REPLY, kinds::REPLY_ON)] {
        docs.register(space, move |g, node, _| {
            let Some(sheet) = placed(g, node, kind)? else { return Ok(vec![]) };
            let Some(project) = g.follow(&sheet.filing, kinds::FILED, "project")? else { return Ok(vec![]) };
            Ok(vec![ses_ports::Doc::project(project, crate::keys::marks(sheet.filing, sheet.edition, sheet.page), sheet.revision(g)?)])
        });
    }
    docs.register(spaces::SHEET_SCALES, |g, node, _| {
        let Some(sheet) = placed(g, node, kinds::SCALES_ON)? else { return Ok(vec![]) };
        let Some(project) = g.follow(&sheet.filing, kinds::FILED, "project")? else { return Ok(vec![]) };
        Ok(vec![ses_ports::Doc::project(project, crate::keys::scales(sheet.filing, sheet.edition, sheet.page), g.version(node)?)])
    });
}

pub(super) fn on_sheet(points: &[[f64; 2]]) -> bool {
    points.iter().flatten().all(|v| v.is_finite() && v.abs() <= FAR)
}

pub(super) fn is_color(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub(super) fn check(s: &Shape, known: &Symbols) -> Result<(), String> {
    let n = s.points.len();
    let fits = match s.kind {
        MarkKind::Pen | MarkKind::Highlight => (2..=MAX_POINTS).contains(&n),
        MarkKind::Cloud | MarkKind::Arrow | MarkKind::Dimension => n == 2,
        MarkKind::Text => (1..=MAX_TIPS + 1).contains(&n),
        MarkKind::Symbol => n == 1 || n == 2,
    };
    match &s.symbol {
        Some(p) if s.kind == MarkKind::Symbol => p.check(known)?,
        None if s.kind != MarkKind::Symbol => {}
        _ => return Err("A symbol says which one it is".into()),
    }
    if !fits {
        return Err(format!("A {} cannot have {n} points", s.kind.label().to_lowercase()));
    }
    if !on_sheet(&s.points) {
        return Err("The mark is off the sheet".into());
    }
    if s.text.chars().count() > MAX_WORDS {
        return Err(format!("A note can be at most {MAX_WORDS} characters"));
    }
    if !is_color(&s.color) {
        return Err("That is not a color".into());
    }
    if let Some(l) = &s.look
        && !([l.size, l.wide, l.faint].iter().all(|v| (0.0..=FAR).contains(v)) && l.turn.abs() <= 360.0 && l.lift.abs() <= FAR && l.fill.iter().chain(l.ink.iter().flatten()).all(|c| is_color(c)))
    {
        return Err("That is not how a mark can look".into());
    }
    if !(0.1..=100.0).contains(&s.width) {
        return Err("That line width does not fit a sheet".into());
    }
    Ok(())
}

/// A symbol worked out at the scale where it stands, and what it or a
/// dimension says.
pub(super) fn worked(shape: &Shape, views: &[ScaleView], known: &Symbols) -> (Option<Sketch>, String) {
    let at = shape.points.first().copied().unwrap_or_default();
    let sketch = shape.symbol.as_ref().and_then(|s| s.sketch(known, scale_at(views, at)).ok());
    let label = match &sketch {
        Some(s) => s.says(),
        None if shape.kind == MarkKind::Dimension => crate::scale::length(views, &shape.points),
        None => String::new(),
    };
    (sketch, label)
}

impl LibraryService {
    /// Whether the caller may draw on this filing; an error when they may
    /// not even see it.
    pub(super) fn may_draw(&self, p: &Principal, filing: NodeRef, page: u32) -> SesResult<bool> {
        if !(1..=MAX_PAGES).contains(&page) {
            return Err(SesError::NotFound("No such page".into()));
        }
        let project = self.filing_project(filing)?;
        Ok(self.read_project(p, project)?.work)
    }

    /// The sheet that was asked for, of the edition the project is at when
    /// none is named, and whether the caller may draw on it.
    pub(super) fn sheet(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>, page: u32) -> SesResult<(Sheet, bool)> {
        let work = self.may_draw(p, filing, page)?;
        let edition = match edition {
            Some(id) => self.edition_on(filing, id)?.id,
            None => self.filed_edition(filing)?.id,
        };
        Ok((Sheet { filing, edition, page }, work))
    }

    pub(super) fn must_draw(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>, page: u32) -> SesResult<Sheet> {
        let (sheet, work) = self.sheet(p, filing, edition, page)?;
        if work {
            Ok(sheet)
        } else {
            Err(SesError::Forbidden("Only members of this project can mark its sheets".into()))
        }
    }

    pub fn marks(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>, page: u32) -> SesResult<PageMarks> {
        let (sheet, can_work) = self.sheet(p, filing, edition, page)?;
        let g = self.graph.pinned()?;
        let ids = sheet.marks(g.as_ref())?;
        let mut replies = BTreeMap::<NodeRef, Vec<Reply>>::new();
        for (mark, id) in sheet.replies(g.as_ref())? {
            let Some(node) = g.get_record::<ReplyNode>(&id)? else { continue };
            let by = g.follow(&id, kinds::REPLY_BY, "person")?.unwrap_or(p.person);
            let last = g.follow(&id, kinds::REPLY_LAST, "person")?.unwrap_or(by);
            let came = node.came.map(|author| Came { author });
            replies.entry(mark).or_default().push(Reply { id, text: node.text, by, made_ms: node.made_ms, removed: node.removed, last, came });
        }
        replies.values_mut().for_each(|all| all.sort_by_key(|r| (r.made_ms, r.id)));
        let mut marks = Vec::new();
        for (id, bytes) in ids.iter().zip(g.get_many(&ids)?) {
            let Some(bytes) = bytes else { continue };
            let node: MarkNode = ses_ports::cbor::decode(&bytes)?;
            let author = g.follow(id, kinds::MARK_BY, "person")?.unwrap_or(p.person);
            let changed_by = g.follow(id, kinds::MARK_LAST, "person")?.unwrap_or(author);
            marks.push(MarkDto {
                changed_by,
                changed_ms: node.changed_ms,
                removed: node.removed,
                status: node.status(),
                assigned: g.follow(id, kinds::MARK_FOR, "person")?,
                replies: replies.remove(id).unwrap_or_default(),
                carried: self.carried_from(g.as_ref(), id)?,
                fit: node.fit(),
                came: node.came.clone().map(|author| Came { author }),
                ..MarkDto::new(*id, node.shape(), author, node.made_ms)
            });
        }
        marks.sort_by_key(|m| (m.made_ms, m.id));
        let symbols = self.symbols_of(marks.iter().map(|m: &MarkDto| &m.shape))?.0;
        Ok(PageMarks { revision: sheet.revision(g.as_ref())?, can_work, marks, symbols })
    }

    /// Take a list of changes, in order. One that is refused does not hold
    /// up the others, and a change sent again after a lost answer changes
    /// nothing more.
    pub fn change_marks(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>, page: u32, changes: &[Change]) -> SesResult<Changed> {
        let sheet = self.must_draw(p, filing, edition, page)?;
        if changes.len() > MAX_CHANGES {
            return Err(SesError::Invalid(format!("At most {MAX_CHANGES} changes at a time")));
        }
        let _lock = self.graph.command();
        let mut refused = Vec::with_capacity(changes.len());
        for c in changes {
            refused.push(match self.change_mark(p, sheet, c) {
                Ok(()) => None,
                // The ledger could not write: nothing wrong with the change,
                // so the sender keeps it and tries again.
                Err(e @ SesError::Internal(_)) => return Err(e),
                Err(e) => Some(e.to_string()),
            });
        }
        Ok(Changed { revision: sheet.revision(self.graph.as_ref())?, refused })
    }

    fn change_mark(&self, p: &Principal, sheet: Sheet, c: &Change) -> SesResult<()> {
        if c.mark.space != spaces::SHEET_MARK.id {
            return Err(SesError::Invalid("That is not a mark".into()));
        }
        let stored: Option<MarkNode> = self.graph.get_record(&c.mark)?;
        let here = stored.is_some() && placed(self.graph.as_ref(), &c.mark, kinds::MARK_ON)? == Some(sheet);
        if let What::Add(shape) = &c.what {
            let author = self.graph.follow(&c.mark, kinds::MARK_BY, "person")?;
            return match stored {
                Some(_) if here && author == Some(p.person) => Ok(()),
                Some(_) => Err(SesError::Conflict("Another mark has that id".into())),
                None => {
                    check(shape, &self.symbols_of([shape])?).map_err(SesError::Invalid)?;
                    let on = sheet.edge(kinds::MARK_ON, "mark", c.mark);
                    let by = store::edge(kinds::MARK_BY, &[("mark", c.mark), ("person", p.person)]);
                    let last = store::edge(kinds::MARK_LAST, &[("mark", c.mark), ("person", p.person)]);
                    self.graph.apply(vec![Op::put_record(c.mark, &MarkNode::of(shape, now_ms()))?, Op::LinkAs(on), Op::LinkAs(by), Op::LinkAs(last)])?;
                    Ok(())
                }
            };
        }
        let Some(mut node) = stored.filter(|_| here) else {
            return Err(SesError::NotFound("That mark is not on this sheet".into()));
        };
        let before = node.clone();
        let assigned = self.graph.follow(&c.mark, kinds::MARK_FOR, "person")?;
        let mut goes_to = assigned;
        // A reply's own records, stored with what it does to the mark.
        let mut ops = Vec::new();
        match &c.what {
            What::Edit(e) => {
                let mut shape = node.shape();
                e.change(&mut shape);
                check(&shape, &self.symbols_of([&shape])?).map_err(SesError::Invalid)?;
                node.set(&shape);
                node.set_status(e.status_after(node.status()));
                node.set_fit(e.fit_after(node.fit()));
                if let Some(a) = e.assign {
                    let team = self.team(self.filing_project(sheet.filing)?)?;
                    if a.person.is_some_and(|who| assigned != a.person && !team.contains(&who)) {
                        return Err(SesError::Invalid("A mark can go to someone on the project's team".into()));
                    }
                    goes_to = a.person;
                }
            }
            What::Reply { id, text } => {
                if let Some(on) = self.reply_on(*id)? {
                    let by = self.graph.follow(id, kinds::REPLY_BY, "person")?;
                    // Sent again after a lost answer.
                    return if on == c.mark && by == Some(p.person) { Ok(()) } else { Err(SesError::Conflict("Another reply has that id".into())) };
                }
                let text = text.trim();
                if text.is_empty() || text.chars().count() > MAX_WORDS {
                    return Err(SesError::Invalid(format!("A reply has 1 to {MAX_WORDS} characters")));
                }
                let asker = node.came.is_none() && self.graph.follow(&c.mark, kinds::MARK_BY, "person")? == Some(p.person);
                node.set_status(node.status().after_reply(asker));
                ops = sheet.answer(c.mark, *id, &ReplyNode { text: text.into(), made_ms: now_ms(), removed: false, came: None }, p.person)?;
            }
            What::ReplyOff { id, off } => {
                let reply = self.graph.get_record::<ReplyNode>(id)?;
                let Some(mut reply) = reply.filter(|_| self.reply_on(*id).is_ok_and(|on| on == Some(c.mark))) else {
                    return Err(SesError::NotFound("That reply is not on this mark".into()));
                };
                if reply.removed != *off {
                    reply.removed = *off;
                    let last = store::edge(kinds::REPLY_LAST, &[("reply", *id), ("person", p.person)]);
                    ops.push(Op::put_record(*id, &reply)?);
                    ops.extend(store::relink(&self.graph.edges_at(id, Some(kinds::REPLY_LAST))?, last));
                }
            }
            What::Remove => node.removed = true,
            What::Restore => node.removed = false,
            What::Add(_) => {}
        }
        if node != before || goes_to != assigned {
            node.changed_ms = now_ms();
            ops.push(Op::put_record(c.mark, &node)?);
            if goes_to != assigned {
                ops.extend(store::unlink_all(&self.graph.edges_at(&c.mark, Some(kinds::MARK_FOR))?));
                ops.extend(goes_to.map(|who| Op::LinkAs(store::edge(kinds::MARK_FOR, &[("mark", c.mark), ("person", who)]))));
            }
            let last = store::edge(kinds::MARK_LAST, &[("mark", c.mark), ("person", p.person)]);
            ops.extend(store::relink(&self.graph.edges_at(&c.mark, Some(kinds::MARK_LAST))?, last));
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(())
    }

    /// What the issue is called that a mark was carried from.
    fn carried_from(&self, g: &dyn Graph, mark: &NodeRef) -> SesResult<Option<String>> {
        let Some(before) = g.follow(mark, kinds::MARK_FROM, "before")? else { return Ok(None) };
        let Some(sheet) = placed(g, &before, kinds::MARK_ON)? else { return Ok(None) };
        Ok(Some(self.edition_shown(&super::editions::load(g, sheet.edition)?, false)?.label()))
    }

    /// The mark a stored reply answers.
    fn reply_on(&self, id: NodeRef) -> SesResult<Option<NodeRef>> {
        if id.space != spaces::SHEET_REPLY.id {
            return Err(SesError::Invalid("That is not a reply".into()));
        }
        Ok(self.graph.follow(&id, kinds::REPLY_ON, "mark")?)
    }

    fn team(&self, project: NodeRef) -> SesResult<Vec<NodeRef>> {
        let on = self.graph.edges_at(&project, Some(ses_ports::shared::kinds::MEMBER))?;
        Ok(on.iter().filter_map(|e| e.role("person")).collect())
    }

    /// Every mark of an edition that is on its sheets, page by page.
    pub fn review(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>) -> SesResult<Review> {
        let (sheet, _) = self.sheet(p, filing, edition, 1)?;
        let mut rows = Vec::new();
        for page in self.marked_pages(filing, sheet.edition)? {
            let on = self.marks(p, filing, Some(sheet.edition), page)?;
            let views = self.scales(p, filing, Some(sheet.edition), page)?.scales.views;
            let known = Symbols(on.symbols);
            for mark in on.marks.into_iter().filter(|m| !m.removed) {
                let (_, label) = worked(&mark.shape, &views, &known);
                let says = in_words(mark.shape.title(&known), &label, &mark.shape.text);
                rows.push(ReviewRow { page, says, mark });
            }
        }
        Ok(Review { team: self.team(self.filing_project(filing)?)?, rows })
    }

    /// Every version of a mark, oldest first, those on earlier issues too.
    pub fn mark_history(&self, p: &Principal, filing: NodeRef, page: u32, mark: NodeRef) -> SesResult<Vec<MarkVersion>> {
        self.may_draw(p, filing, page)?;
        let on = placed(self.graph.as_ref(), &mark, kinds::MARK_ON)?;
        if mark.space != spaces::SHEET_MARK.id || on.map(|s| (s.filing, s.page)) != Some((filing, page)) {
            return Err(SesError::NotFound("That mark is not on this sheet".into()));
        }
        let mut out = Vec::new();
        let before = self.graph.follow(&mark, kinds::MARK_FROM, "before")?;
        if let Some(before) = before
            && let Some(was) = placed(self.graph.as_ref(), &before, kinds::MARK_ON)?
        {
            let issue = self.carried_from(self.graph.as_ref(), &mark)?;
            out = self.mark_history(p, filing, was.page, before)?;
            out.iter_mut().filter(|v| v.on.is_none()).for_each(|v| v.on.clone_from(&issue));
        }
        let first = out.len();
        for copy in self.graph.history_claims(&mark)? {
            let node: MarkNode = ses_ports::cbor::decode(&copy.payload)?;
            let then = self.graph.as_of(&copy)?;
            let by = then.follow(&mark, kinds::MARK_LAST, "person")?;
            let by = by.ok_or_else(|| SesError::Internal(format!("{mark}: a version with no author")))?;
            out.push(MarkVersion { shape: node.shape(), removed: node.removed, by, at_ms: node.changed_ms, came: node.came.is_some(), status: node.status(), assigned: then.follow(&mark, kinds::MARK_FOR, "person")?, on: None, carried: before.is_some() && out.len() == first, fit: node.fit() });
        }
        Ok(out)
    }

    /// Pages of an edition with marks, and how many each has.
    pub fn mark_counts(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>) -> SesResult<Vec<(u32, usize)>> {
        let (sheet, _) = self.sheet(p, filing, edition, 1)?;
        self.counts(filing, Some(sheet.edition))
    }

    /// Pages of an edition anyone ever marked, also where all was removed.
    pub(super) fn marked_pages(&self, filing: NodeRef, edition: NodeRef) -> SesResult<std::collections::BTreeSet<u32>> {
        Ok(self.graph.edges_at(&filing, Some(kinds::MARK_ON))?.iter().filter_map(Sheet::of).filter(|s| s.edition == edition).map(|s| s.page).collect())
    }

    /// Of every edition when none is named.
    fn counts(&self, filing: NodeRef, edition: Option<NodeRef>) -> SesResult<Vec<(u32, usize)>> {
        let on: Vec<(NodeRef, u32)> = self
            .graph
            .edges_at(&filing, Some(kinds::MARK_ON))?
            .iter()
            .filter_map(|e| Some((e.role("mark")?, Sheet::of(e)?)))
            .filter(|(_, on)| edition.is_none_or(|id| id == on.edition))
            .map(|(mark, on)| (mark, on.page))
            .collect();
        let ids: Vec<NodeRef> = on.iter().map(|(m, _)| *m).collect();
        let mut counts = BTreeMap::new();
        for ((_, page), bytes) in on.iter().zip(self.graph.get_many(&ids)?) {
            if let Some(b) = bytes
                && !ses_ports::cbor::decode::<MarkNode>(&b)?.removed
            {
                *counts.entry(*page).or_insert(0) += 1;
            }
        }
        Ok(counts.into_iter().collect())
    }

    /// Whether anyone's marks would lose their sheet with this filing.
    pub(super) fn has_marks(&self, filing: NodeRef) -> SesResult<bool> {
        Ok(!self.counts(filing, None)?.is_empty())
    }

    pub fn scales(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>, page: u32) -> SesResult<ScalesDto> {
        let (sheet, _) = self.sheet(p, filing, edition, page)?;
        let stored = self.graph.get_record_versioned::<ScalesNode>(&sheet.scales(self.graph.as_ref())?)?;
        let (views, version) = stored.map_or((vec![], 0), |(n, v)| (n.views, v));
        let views = views
            .into_iter()
            .filter_map(|v| Some(ScaleView { rect: v.rect.try_into().ok()?, name: v.name, ft_per_in: v.ft_per_in }))
            .collect();
        Ok(ScalesDto { version, scales: SheetScales { views } })
    }

    pub fn save_scales(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>, page: u32, version: u64, new: &SheetScales) -> SesResult<ScalesDto> {
        let sheet = self.must_draw(p, filing, edition, page)?;
        if new.views.len() > MAX_VIEWS {
            return Err(SesError::Invalid(format!("A sheet can have at most {MAX_VIEWS} views")));
        }
        let mut views = Vec::new();
        for v in &new.views {
            let r = v.rect;
            if r.iter().any(|x| !x.is_finite() || x.abs() > FAR) || r[2] <= r[0] || r[3] <= r[1] {
                return Err(SesError::Invalid("A view needs an area on the sheet".into()));
            }
            if !(v.ft_per_in.is_finite() && v.ft_per_in > 0.0) {
                return Err(SesError::Invalid("A scale must be more than zero".into()));
            }
            views.push(ViewPart { name: v.name.trim().chars().take(80).collect(), rect: r.to_vec(), ft_per_in: v.ft_per_in });
        }
        let node = sheet.scales(self.graph.as_ref())?;
        self.graph.apply(vec![
            Op::Expect { node, version },
            Op::put_record(node, &ScalesNode { views })?,
            Op::LinkAs(sheet.edge(kinds::SCALES_ON, "scales", node)),
        ])?;
        self.scales(p, filing, Some(sheet.edition), page)
    }

    /// The scales written on a page, feet to the inch, each once.
    pub fn written_scales(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>, page: u32) -> SesResult<Vec<f64>> {
        let (sheet, _) = self.sheet(p, filing, edition, page)?;
        let blob = self.blob_for(p, sheet.edition)?;
        let sheet = ses_plan_read::read_page(&self.blob_bytes(blob)?, page).map_err(SesError::Invalid)?;
        let mut out: Vec<f64> = sheet.texts.iter().filter_map(|t| ses_plan_read::parse_scale(&t.text)).map(|ft_per_pt| ft_per_pt * 72.0).collect();
        out.retain(|s| s.is_finite() && *s > 0.0);
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        Ok(out)
    }
}
