//! Marks carried from an earlier issue of a set to the one now looked at
//! (ADR 0231).
//!
//! A carried mark is a new record on the new sheet, linked to the one it
//! came from. The earlier issue keeps its marks as they were.

use std::collections::{BTreeMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};

use ses_plan_read::reissue::{self, Beside, Here};
use ses_ports::migrate::content_id;
use ses_ports::{NodeRef, Op, Principal, SesError, SesResult, spaces};

use super::annots::{self, Frame};
use super::editions::Edition;
use super::in_pdf::mark_id;
use super::markup::{MarkNode, ReplyNode, ScalesNode, Sheet, ViewPart, placed};
use super::service::LibraryService;
use super::store;
use crate::kinds;
use crate::markup::*;

/// Pairs of issues kept as matched.
const KEEP: usize = 8;

/// For each sheet of an earlier file, its number and the page it became.
type Matched = Vec<(Option<String>, Option<u32>)>;

/// The files matched last, as reading two takes a while.
#[derive(Default)]
pub(super) struct Pairs(Mutex<Vec<([NodeRef; 2], Arc<Matched>)>>);

/// A PDF read for what it draws. One that cannot be read has no sheets.
#[derive(Default)]
struct Read {
    sheets: Vec<ses_plan_read::Sheet>,
    frames: Vec<Option<Frame>>,
}

impl Read {
    fn of(bytes: &[u8]) -> Self {
        // A broken PDF must not take the request with it.
        let read = catch_unwind(AssertUnwindSafe(|| {
            let doc = annots::open(bytes).ok()?;
            let frames = doc.get_pages().values().map(|id| Frame::of(&doc, *id)).collect();
            Some(Self { sheets: ses_plan_read::read_all(bytes).ok()?, frames })
        }));
        read.ok().flatten().unwrap_or_default()
    }

    fn page(&self, page: u32) -> Option<(&ses_plan_read::Sheet, Frame)> {
        let i = page.checked_sub(1)? as usize;
        Some((self.sheets.get(i)?, (*self.frames.get(i)?)?))
    }
}

/// Left, bottom, right, top of some points on paper.
fn round(points: &[[f64; 2]]) -> reissue::Rect {
    points.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| [r[0].min(p[0]), r[1].min(p[1]), r[2].max(p[0]), r[3].max(p[1])])
}

/// One sheet, and what it became.
struct Onto<'a> {
    beside: Beside<'a>,
    from: Frame,
    to: Frame,
}

impl<'a> Onto<'a> {
    fn new(old: &'a Read, page: u32, new: &'a Read, to: u32) -> Option<Self> {
        let ((a, from), (b, to)) = (old.page(page)?, new.page(to)?);
        Some(Self { beside: Beside::new(a, b), from, to })
    }

    /// Where places on the old sheet are on the new one.
    fn carry(&self, points: &[[f64; 2]]) -> (Vec<[f64; 2]>, Fit) {
        let on_paper: Vec<_> = points.iter().map(|p| self.from.on_paper(*p)).collect();
        let (by, here) = self.beside.at(round(&on_paper));
        let shown: Vec<_> = on_paper.iter().map(|p| self.to.shown([p[0] + by[0], p[1] + by[1]])).collect();
        // A smaller sheet: put it inside, for a person to place.
        let ([w, h], r) = (self.to.size(), round(&shown));
        let inside = |lo: f64, hi: f64, size: f64| if lo > size || hi < 0.0 { size / 2.0 - (lo + hi) / 2.0 } else { 0.0 };
        let (dx, dy) = (inside(r[0], r[2], w), inside(r[1], r[3], h));
        let fit = match here {
            _ if dx != 0.0 || dy != 0.0 => Fit::Unsure,
            Here::Same => Fit::Fits,
            Here::Changed => Fit::Changed,
            Here::Unsure => Fit::Unsure,
        };
        (shown.iter().map(|p| [p[0] + dx, p[1] + dy]).collect(), fit)
    }
}

/// The scales written on a sheet, feet to the inch.
fn written(sheet: &ses_plan_read::Sheet) -> Vec<f64> {
    let mut all: Vec<f64> = sheet.texts.iter().filter_map(|t| ses_plan_read::parse_scale(&t.text)).collect();
    all.sort_by(f64::total_cmp);
    all.dedup_by(|a, b| crate::scale::same(*a, *b));
    all
}

/// Marks of one page of an earlier issue that are not on this one.
struct Left {
    edition: Edition,
    page: u32,
    number: Option<String>,
    to: Option<u32>,
    marks: Vec<MarkDto>,
}

/// Which of two editions is the later one.
fn order(e: &Edition) -> (u32, bool, i64) {
    (e.node.number, e.project.is_some(), e.node.added_at)
}

impl LibraryService {
    /// Which sheet of the first file became which of the second.
    fn matched(&self, old: NodeRef, new: NodeRef) -> SesResult<Arc<Matched>> {
        let find = |kept: &mut Vec<([NodeRef; 2], Arc<Matched>)>| {
            let i = kept.iter().position(|(k, _)| *k == [old, new])?;
            let one = kept.remove(i);
            kept.insert(0, one.clone());
            Some(one.1)
        };
        if let Some(have) = find(&mut self.pairs.0.lock().unwrap_or_else(PoisonError::into_inner)) {
            return Ok(have);
        }
        let (a, b) = (Read::of(&self.blob_bytes(old)?), Read::of(&self.blob_bytes(new)?));
        let to = reissue::pair(&a.sheets, &b.sheets);
        let made: Arc<Matched> = Arc::new(reissue::numbers(&a.sheets).into_iter().zip(to).map(|(n, j)| (n, j.map(|j| j as u32 + 1))).collect());
        let mut kept = self.pairs.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.insert(0, ([old, new], made.clone()));
        kept.truncate(KEEP);
        Ok(made)
    }

    /// The marks earlier issues have that this one does not, sheet by sheet,
    /// and how many this PDF has in it. `to` says what a person matched.
    fn left(&self, p: &Principal, filing: NodeRef, at: Sheet, to: &[(NodeRef, u32, u32)]) -> SesResult<(Vec<Left>, usize)> {
        let g = self.graph.as_ref();
        let now = self.edition_on(filing, at.edition)?;
        let (project, doc) = self.filing_ends(filing)?;
        let mut before = self.all_editions(doc)?;
        before.retain(|e| e.project.is_none_or(|own| own == project) && order(e) < order(&now));
        let (mut out, mut in_pdf) = (Vec::new(), 0);
        for edition in before {
            for page in self.marked_pages(filing, edition.id)? {
                let mut marks = Vec::new();
                for m in self.marks(p, filing, Some(edition.id), page)?.marks {
                    if m.removed || m.status == Status::Resolved || self.went_on(&m.id, &now)? {
                        continue;
                    }
                    marks.push(m);
                }
                if marks.is_empty() {
                    continue;
                }
                let blobs = [self.blob_for(p, edition.id)?, self.blob_for(p, now.id)?];
                let matched = self.matched(blobs[0], blobs[1])?;
                let (number, found) = matched.get(page as usize - 1).cloned().unwrap_or_default();
                let to = to.iter().find(|t| t.0 == edition.id && t.1 == page).map(|t| t.2).or(found);
                // Someone may have marked up the new PDF from the old one:
                // it then has the same marks in it.
                if let Some(to) = to
                    && let Some(Ok(pdf)) = self.read_pdf(blobs[1])?.get()
                    && let Some(on) = pdf.pages.iter().find(|o| o.page == to)
                {
                    let was = Sheet { filing, edition: edition.id, page };
                    // By name: one without is only known by its place in
                    // the file. SES names its own by their id.
                    let named = on.found.iter().filter(|f| !f.key.starts_with('#'));
                    let there: BTreeMap<String, NodeRef> = named
                        .flat_map(|f| {
                            let here = mark_id(Sheet { page: to, ..at }, &f.key);
                            let own = f.key.split('/').next().unwrap_or_default().to_string();
                            [(own, here), (mark_id(was, &f.key).to_string(), here)]
                        })
                        .collect();
                    let mut keep = Vec::new();
                    for m in marks {
                        match there.get(&m.id.to_string()) {
                            Some(id) => in_pdf += usize::from(g.version(id)? == 0),
                            None => keep.push(m),
                        }
                    }
                    marks = keep;
                }
                if !marks.is_empty() {
                    out.push(Left { edition: edition.clone(), page, number, to, marks });
                }
            }
        }
        Ok((out, in_pdf))
    }

    /// Whether a mark was carried to this edition or one before it.
    fn went_on(&self, mark: &NodeRef, now: &Edition) -> SesResult<bool> {
        let g = self.graph.as_ref();
        for edge in g.edges_at(mark, Some(kinds::MARK_FROM))? {
            let Some(next) = edge.role("mark").filter(|n| n != mark) else { continue };
            let Some(sheet) = placed(g, &next, kinds::MARK_ON)? else { continue };
            if order(&super::editions::load(g, sheet.edition)?) <= order(now) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The marks earlier issues have that this one does not.
    pub fn behind(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>) -> SesResult<Behind> {
        let (at, _) = self.sheet(p, filing, edition, 1)?;
        let (left, in_pdf) = self.left(p, filing, at, &[])?;
        let mut sheets = Vec::new();
        for l in left {
            let plain = l.marks.iter().filter(|m| m.status == Status::Plain).count();
            let issue = self.edition_shown(&l.edition, false)?.label();
            sheets.push(SheetBehind { edition: l.edition.id, issue, page: l.page, number: l.number, to: l.to, open: l.marks.len() - plain, plain });
        }
        Ok(Behind { sheets, in_pdf })
    }

    /// Put open marks of earlier issues on this one, where their part of
    /// the drawing is now, all in one step. Twice carries each once.
    pub fn carry(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>, what: &Carry) -> SesResult<CarriedMarks> {
        let at = self.must_draw(p, filing, edition, 1)?;
        let (left, _) = self.left(p, filing, at, &what.to)?;
        let new = Read::of(&self.blob_bytes(self.blob_for(p, at.edition)?)?);
        let mut read = BTreeMap::<NodeRef, Read>::new();
        let mut plan = Vec::new();
        for l in &left {
            let Some(to) = l.to else { continue };
            if to == 0 || (!new.sheets.is_empty() && to as usize > new.sheets.len()) {
                return Err(SesError::Invalid(format!("This issue has no sheet {to}")));
            }
            let marks: Vec<&MarkDto> = l.marks.iter().filter(|m| what.plain || m.status != Status::Plain).collect();
            if marks.is_empty() {
                continue;
            }
            if !read.contains_key(&l.edition.id) {
                read.insert(l.edition.id, Read::of(&self.blob_bytes(self.blob_for(p, l.edition.id)?)?));
            }
            plan.push((l, to, marks));
        }
        let _lock = self.graph.command();
        let (mut ops, mut done, mut scaled) = (Vec::new(), CarriedMarks::default(), HashSet::new());
        for (l, to, marks) in plan {
            let sheet = Sheet { page: to, ..at };
            let old = &read[&l.edition.id];
            let onto = Onto::new(old, l.page, &new, to);
            let place = |points: &[[f64; 2]]| onto.as_ref().map_or_else(|| (points.to_vec(), Fit::Unsure), |o| o.carry(points));
            for m in marks {
                let id = NodeRef::new(spaces::SHEET_MARK.id, content_id(&format!("library.mark/forward/v1/{}/{}", at.edition, m.id)));
                if self.graph.version(&id)? > 0 {
                    continue;
                }
                let (points, fit) = place(&m.shape.points);
                ops.extend([
                    Op::put_record(id, &MarkNode::carried(m, points, fit))?,
                    Op::LinkAs(sheet.edge(kinds::MARK_ON, "mark", id)),
                    Op::LinkAs(store::edge(kinds::MARK_FROM, &[("mark", id), ("before", m.id)])),
                    Op::LinkAs(store::edge(kinds::MARK_BY, &[("mark", id), ("person", m.author)])),
                    Op::LinkAs(store::edge(kinds::MARK_LAST, &[("mark", id), ("person", p.person)])),
                ]);
                ops.extend(m.assigned.map(|who| Op::LinkAs(store::edge(kinds::MARK_FOR, &[("mark", id), ("person", who)]))));
                for r in m.replies.iter().filter(|r| !r.removed) {
                    let reply = NodeRef::new(spaces::SHEET_REPLY.id, content_id(&format!("library.reply/forward/v1/{id}/{}", r.id)));
                    let node = ReplyNode { text: r.text.clone(), made_ms: r.made_ms, removed: false, came: r.came.as_ref().map(|c| c.author.clone()) };
                    ops.extend(sheet.answer(id, reply, &node, r.by)?);
                }
                done.marks += 1;
                done.look += usize::from(fit != Fit::Fits);
                done.first = Some(done.first.map_or(to, |f| f.min(to)));
            }
            ops.extend(self.scales_on(p, (l, old), (sheet, &new), &place, &mut scaled)?);
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(done)
    }

    /// The scales of a sheet whose marks are carried, for one with none yet
    /// that states the same ones.
    fn scales_on(&self, p: &Principal, (l, old): (&Left, &Read), (sheet, new): (Sheet, &Read), place: &dyn Fn(&[[f64; 2]]) -> (Vec<[f64; 2]>, Fit), scaled: &mut HashSet<u32>) -> SesResult<Vec<Op>> {
        let had = self.scales(p, sheet.filing, Some(l.edition.id), l.page)?.scales.views;
        let (Some((a, _)), Some((b, _))) = (old.page(l.page), new.page(sheet.page)) else { return Ok(vec![]) };
        if had.is_empty() || written(a) != written(b) || self.scales(p, sheet.filing, Some(sheet.edition), sheet.page)?.version > 0 || !scaled.insert(sheet.page) {
            return Ok(vec![]);
        }
        let views = had.into_iter().map(|v| {
            let r = v.rect;
            let (c, _) = place(&[[r[0], r[1]], [r[2], r[3]]]);
            let rect = vec![c[0][0].min(c[1][0]), c[0][1].min(c[1][1]), c[0][0].max(c[1][0]), c[0][1].max(c[1][1])];
            ViewPart { name: v.name, rect, ft_per_in: v.ft_per_in }
        });
        let node = sheet.scales(self.graph.as_ref())?;
        Ok(vec![Op::Expect { node, version: 0 }, Op::put_record(node, &ScalesNode { views: views.collect() })?, Op::LinkAs(sheet.edge(kinds::SCALES_ON, "scales", node))])
    }
}
