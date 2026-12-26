//! Drawings read from a PDF, on the graph (ADR 0051).
//!
//! | node (space) | record | edges (this role, other role) |
//! |---|---|---|
//! | set (`scan`, 52) | name, when, pages, edits | `scan.of` (scan, project) |
//! | view (`scan_view`, 53) | sheet, title, scale, source, size, notes, lines | `scan.view` (view, scan) attr `order` |
//! | find (`scan_find`, 54) | key, confidence, why, shape, numbers, status | `scan.find` (find, view) attr `order`; `scan.is` (find, kind); `scan.proposed` (find, kind); `scan.in` (find, host); `scan.checked_by` (find, person); `scan.made` (find, thing) |
//!
//! A find's kind is never a field: it is the `scan.is` edge to the kind's
//! node in the kind library, so changing a find's kind is relinking it.
//! The set's version is the review's revision: every review save rewrites
//! the set's record, so one `?version=` guards all its finds.

use std::collections::BTreeMap;

use ses_ports::{
    Endpoint, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, spaces,
};
use ses_system::{Thing, ThingId};

use super::DraftService;
use crate::scan::{
    PictureAbout,
    BuildFind, BuildView, FindDto, FindPick, Roles, FindShape, KindChoice, LAYOUT_TITLE, LevelDto, NoteDto, ReviewDto, ScanDto,
    ScanReview, ScanSummary, ScanViewDto, SetFactsDto, Status, USUAL_KINDS, build, frame, is_layout,
};

/// Edge kinds.
pub mod kinds {
    pub const OF: &str = "scan.of";
    pub const VIEW: &str = "scan.view";
    pub const FIND: &str = "scan.find";
    pub const IS: &str = "scan.is";
    pub const PROPOSED: &str = "scan.proposed";
    pub const IN: &str = "scan.in";
    pub const CHECKED_BY: &str = "scan.checked_by";
    pub const MADE: &str = "scan.made";
    /// The takeoff thing (role `thing`) a set built (role `scan`).
    pub const BUILT: &str = "scan.built";
    /// A PDF the set (role `scan`) was read from, kept in the project's
    /// files as a library document (role `doc`), as this very edition of it
    /// (role `edition`, ADR 0203); attrs `order`, `name`.
    pub const FROM: &str = "scan.from";
    /// A note read as an assembly (role `note`) in a set (role `scan`),
    /// attr `order` (ADR 0082).
    pub const NOTE: &str = "scan.note";
    /// A label (role `note`) drawn on a plan view (role `view`).
    pub const ON: &str = "note.on";
    /// What a person shows or hides on one of a set's structural sheets
    /// (ADR 0171): roles `scan` and `piece` (a built thing), attrs `sheet`
    /// and `show`. A plan's linework is `scan` and `view`, with the box on
    /// it in `at`.
    pub const PICK: &str = "sheet.pick";
}

/// A general note or a plan label read as an assembly (ADR 0082).
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct NoteRec {
    #[n(0)]
    sheet: String,
    #[n(1)]
    heading: String,
    #[n(2)]
    number: String,
    #[n(3)]
    text: String,
    /// `ses_plan_read::notes::Scope::word`.
    #[n(4)]
    scope: String,
    #[n(5)]
    values: Vec<Prop>,
    #[n(6)]
    status: u8,
    /// A label: where it sits on its view, ft.
    #[n(7)]
    at: Option<[f64; 2]>,
}

impl NoteRec {
    fn of(sheet: &str, heading: &str, number: &str, a: &ses_plan_read::notes::Assembly, at: Option<[f64; 2]>) -> Self {
        NoteRec {
            sheet: sheet.to_string(),
            heading: heading.to_string(),
            number: number.to_string(),
            text: a.text.clone(),
            scope: a.scope.word().to_string(),
            values: a.values.iter().map(|(k, v)| Prop { key: k.clone(), value: v.clone() }).collect(),
            status: Status::Unchecked.code(),
            at,
        }
    }
}

/// The largest PDF accepted, bytes.
pub const MAX_PDF: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ScanRec {
    #[n(0)]
    name: String,
    /// Unix seconds.
    #[n(1)]
    at: i64,
    #[n(2)]
    pages: u32,
    /// Bumped by every review save and build, so the set's version is the
    /// review's revision.
    #[n(3)]
    edits: u64,
    /// Levels, pitches and framing notes read off the set (ADR 0052).
    #[n(4)]
    facts: Option<FactsRec>,
    /// The PDFs read, in order: (file name, pages) (ADR 0064).
    #[n(5)]
    files: Option<Vec<(String, u32)>>,
    /// Numbered general notes read in all (ADR 0082).
    #[n(6)]
    notes_read: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default, minicbor::Encode, minicbor::Decode)]
struct FactsRec {
    /// (name, elevation ft, times seen)
    #[n(0)]
    levels: Vec<(String, f64, u32)>,
    #[n(1)]
    pitches: Vec<(f64, u32)>,
    /// (text, sheet, about, markup, elevation ft)
    #[n(2)]
    notes: Vec<(String, String, String, bool, Option<f64>)>,
    #[n(3)]
    north_deg: Option<u16>,
    /// (face, seen on, from, to, pitch, low, high, along: (face, from, to))
    #[n(4)]
    roofs: Option<Vec<RoofRec>>,
}

type RoofRec = (String, String, f64, f64, f64, f64, f64, Option<(String, f64, f64)>);

fn face_char(s: &str) -> char {
    s.chars().next().unwrap_or('N')
}

impl FactsRec {
    fn of(f: &SetFactsDto) -> Self {
        FactsRec {
            levels: f.levels.iter().map(|l| (l.name.clone(), l.elev_ft, l.seen)).collect(),
            pitches: f.pitches.clone(),
            notes: f.notes.iter().map(|n| (n.text.clone(), n.sheet.clone(), n.about.clone(), n.markup, n.elev_ft)).collect(),
            north_deg: Some(f.north_deg),
            roofs: Some(f.roofs.iter().map(|r| (r.face.to_string(), r.seen_on.clone(), r.from, r.to, r.pitch, r.low, r.high, r.along.map(|(c, a, b)| (c.to_string(), a, b)))).collect()),
        }
    }
    fn dto(&self) -> SetFactsDto {
        SetFactsDto {
            levels: self.levels.iter().map(|(name, elev_ft, seen)| LevelDto { name: name.clone(), elev_ft: *elev_ft, seen: *seen }).collect(),
            pitches: self.pitches.clone(),
            notes: self.notes.iter().map(|(text, sheet, about, markup, elev_ft)| NoteDto { text: text.clone(), sheet: sheet.clone(), about: about.clone(), markup: *markup, elev_ft: *elev_ft }).collect(),
            north_deg: self.north_deg.unwrap_or(0),
            roofs: self
                .roofs
                .iter()
                .flatten()
                .map(|(face, seen_on, from, to, pitch, low, high, along)| crate::scan::RoofSeenDto { face: face_char(face), seen_on: seen_on.clone(), from: *from, to: *to, pitch: *pitch, low: *low, high: *high, along: along.as_ref().map(|(c, a, b)| (face_char(c), *a, *b)) })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ViewRec {
    #[n(0)]
    sheet: String,
    #[n(1)]
    page: u32,
    #[n(2)]
    title: String,
    #[n(3)]
    scale_text: String,
    #[n(4)]
    source: String,
    #[n(5)]
    size: [f64; 2],
    #[n(6)]
    notes: Vec<String>,
    /// The picture's lines, eighths of an inch, four numbers a line.
    #[n(7)]
    lines: Vec<i32>,
    /// The view's corner in the set's frame, ft.
    #[n(8)]
    offset: Option<[f64; 2]>,
    /// The PDF the view is on, when the set has several (ADR 0064).
    #[n(9)]
    file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct Prop {
    #[n(0)]
    key: String,
    #[n(1)]
    value: String,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct FindRec {
    #[n(0)]
    key: String,
    /// Thousandths.
    #[n(1)]
    confidence: u16,
    #[n(2)]
    why: String,
    /// 0 line (a, b, width), 1 rect (x0, y0, x1, y1).
    #[n(3)]
    shape: u8,
    #[n(4)]
    numbers: Vec<f64>,
    #[n(5)]
    props: Vec<Prop>,
    #[n(6)]
    status: u8,
    /// What a person said the wall does ([`Roles::code`]).
    #[n(7)]
    roles: Option<u8>,
    /// Where a person moved it: the shape kind, then its numbers.
    #[n(8)]
    moved: Option<Vec<f64>>,
    /// Values a person typed over the proposal's.
    #[n(9)]
    set: Option<Vec<Prop>>,
}

fn shape_numbers(s: &FindShape) -> (u8, Vec<f64>) {
    match s {
        FindShape::Line { a, b, width } => (0, vec![a[0], a[1], b[0], b[1], *width]),
        FindShape::Rect { x0, y0, x1, y1 } => (1, vec![*x0, *y0, *x1, *y1]),
    }
}

fn read_shape(s: &ses_plan_read::Shape) -> FindShape {
    match *s {
        ses_plan_read::Shape::Line { a, b, width } => FindShape::Line { a, b, width },
        ses_plan_read::Shape::Rect { x0, y0, x1, y1 } => FindShape::Rect { x0, y0, x1, y1 },
    }
}

fn shape_of(kind: u8, numbers: &[f64]) -> FindShape {
    let v = |i: usize| numbers.get(i).copied().unwrap_or(0.0);
    if kind == 0 {
        FindShape::Line { a: [v(0), v(1)], b: [v(2), v(3)], width: v(4) }
    } else {
        FindShape::Rect { x0: v(0), y0: v(1), x1: v(2), y1: v(3) }
    }
}

impl FindRec {
    /// Where it is: where a person moved it, else as read.
    fn shape(&self) -> FindShape {
        match self.moved.as_deref() {
            Some([k, rest @ ..]) => shape_of(*k as u8, rest),
            _ => self.read_shape(),
        }
    }
    fn moved_shape(&self) -> Option<FindShape> {
        self.moved.is_some().then(|| self.shape())
    }
    fn read_shape(&self) -> FindShape {
        shape_of(self.shape, &self.numbers)
    }
    fn set_values(&self) -> Vec<(String, String)> {
        self.set.iter().flatten().map(|p| (p.key.clone(), p.value.clone())).collect()
    }
}

/// The sheet a view is on, for a note: "S-2 SECOND FLOOR FRAMING PLAN".
fn view_words(v: &ViewRec) -> String {
    format!("{} {}", v.sheet, v.title).trim().to_string()
}

fn edge(kind: &str, a: (&str, NodeRef), b: (&str, NodeRef)) -> NewEdge {
    NewEdge::new(kind, vec![Endpoint::new(a.0, a.1), Endpoint::new(b.0, b.1)])
}

fn bad(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

/// A file name as kept: its last path part, never empty.
fn clean_file(f: &str) -> String {
    let f = f.rsplit(['/', '\\']).next().unwrap_or(f).trim();
    if f.is_empty() { "drawings.pdf".into() } else { f.to_string() }
}

/// A drawing as handed in, ready to read: a picture made into a page (ADR
/// 0178), a PDF as it is.
struct Handed<'a> {
    file: String,
    pdf: std::borrow::Cow<'a, [u8]>,
    picture: bool,
    /// Said on each plan read from it.
    notes: Vec<String>,
}

fn handed<'a>(file: &str, bytes: &'a [u8], about: PictureAbout) -> SesResult<Handed<'a>> {
    let file = clean_file(file);
    if bytes.len() > MAX_PDF {
        return Err(bad(format!("{file} is {} MB; the most SES reads is {} MB.", bytes.len() / 1_048_576, MAX_PDF / 1_048_576)));
    }
    if !ses_plan_read::is_picture(bytes) {
        return Ok(Handed { file, pdf: bytes.into(), picture: false, notes: Vec::new() });
    }
    // A picture has no words SES reads: the file's name says which floor.
    let stem = file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s).replace(['_', '-'], " ").trim().to_ascii_uppercase();
    let PictureAbout { size_ft, frame, sketch, turns, plan } = about;
    let title = match plan {
        Some(k) => Some(crate::scan::PICTURE_PLANS.get(usize::from(k)).ok_or_else(|| bad("There is no such plan."))?.to_string()),
        None => crate::scan::storey_of(&stem).map(|_| if stem.contains("PLAN") { stem.clone() } else { format!("{stem} PLAN") }),
    };
    let p = ses_plan_read::picture_pdf(bytes, ses_plan_read::About { title, sketch, turns, size_ft, frame }).map_err(bad)?;
    Ok(Handed { file: format!("{file}.pdf"), pdf: p.pdf.into(), picture: true, notes: p.notes })
}

/// A picture for a set that has plans already: with no width typed, the
/// building is as wide as the set's widest plan. Said, because a difference
/// in overall width cannot show then.
fn handed_for<'a>(file: &str, bytes: &'a [u8], mut about: PictureAbout, widths: impl Iterator<Item = f64>) -> SesResult<Handed<'a>> {
    let known = widths.fold(0.0, f64::max);
    if about.size_ft[0].is_some() || known < 4.0 || !ses_plan_read::is_picture(bytes) {
        return handed(file, bytes, about);
    }
    about.size_ft[0] = Some((known * 96.0).round() / 96.0);
    let mut out = handed(file, bytes, about)?;
    out.notes.push("No width was typed, so the picture was sized to this set's widest plan. A difference in overall width does not show.".into());
    Ok(out)
}

impl Handed<'_> {
    /// Say on a picture's plan what was done to it.
    fn mark(&self, v: &mut ses_plan_read::ViewTakeoff) {
        v.notes.splice(0..0, self.notes.iter().cloned());
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// What the copy under `root` has of one find: `first`, then the other
/// pieces of a split bay.
pub(super) fn split_pieces<'a>(model: &'a ses_system::Model, root: &ThingId, first: &'a Thing) -> Vec<&'a Thing> {
    let same = |x: &&Thing| x.id != first.id && x.kind == first.kind && ["scan.key", "scan.sheet"].iter().all(|k| x.props.get(*k) == first.props.get(*k)) && model.within(&x.id, root);
    std::iter::once(first).chain(model.things.iter().filter(same)).collect()
}

impl DraftService {
    fn declare_scan(&self) -> SesResult<()> {
        self.graph.declare(&[spaces::SCAN, spaces::SCAN_VIEW, spaces::SCAN_FIND, spaces::SCAN_NOTE, spaces::KIND_LIBRARY])?;
        Ok(())
    }

    /// The other end of this node's `kind` edges where it plays `me`.
    fn others(&self, node: NodeRef, kind: &str, me: &str, other: &str) -> SesResult<Vec<(NodeRef, ses_ports::Edge)>> {
        Ok(self
            .graph
            .edges_at(&node, Some(kind))?
            .into_iter()
            .filter(|e| e.role(me) == Some(node))
            .filter_map(|e| e.role(other).map(|o| (o, e)))
            .collect())
    }

    /// A value of a find: what a person set, else what was read.
    pub(super) fn find_value(&self, find: NodeRef, key: &str) -> SesResult<Option<String>> {
        let Some(r) = self.graph.get_cbor::<FindRec>(&find)? else { return Ok(None) };
        let set = r.set_values().into_iter().find(|(k, _)| k == key).map(|(_, v)| v);
        Ok(set.or_else(|| r.props.iter().find(|p| p.key == key).map(|p| p.value.clone())).filter(|v| !v.is_empty()))
    }

    /// The drawing set a find is in.
    pub(super) fn scan_of_find(&self, find: NodeRef) -> SesResult<NodeRef> {
        let view = self.others(find, kinds::FIND, "find", "view")?.first().map(|(v, _)| *v).ok_or_else(|| SesError::NotFound("That find is in no view".into()))?;
        self.others(view, kinds::VIEW, "view", "scan")?.first().map(|(s, _)| *s).ok_or_else(|| SesError::NotFound("That view is in no drawing set".into()))
    }

    pub(super) fn scan_project(&self, id: NodeRef) -> SesResult<NodeRef> {
        if id.space != spaces::SCAN.id {
            return Err(bad("That is not a scanned set"));
        }
        self.others(id, kinds::OF, "scan", "project")?.first().map(|(p, _)| *p).ok_or_else(|| SesError::NotFound("Scanned set not found".into()))
    }

    /// The kind paths of the library, by node.
    fn kind_paths(&self) -> BTreeMap<NodeRef, (String, String)> {
        let lib = ses_system::load(self.graph.as_ref()).ok().filter(|l| !l.kinds.is_empty()).or_else(|| ses_system::builtin().ok()).unwrap_or_else(|| ses_system::Library::new(Vec::new()));
        lib.kinds.into_iter().map(|k| (ses_system::kind_node(k.id.as_str()), (k.id.as_str().to_string(), k.name))).collect()
    }

    pub fn scan_kinds(&self) -> Vec<KindChoice> {
        let paths = self.kind_paths();
        let mut all: Vec<KindChoice> = paths.into_values().map(|(path, name)| KindChoice { name: if name.is_empty() { path.clone() } else { name }, path }).collect();
        all.sort_by_key(|k| (USUAL_KINDS.iter().position(|u| *u == k.path).unwrap_or(usize::MAX), k.name.clone()));
        all
    }

    /// Read a PDF and keep what it shows as a new set of finds.
    pub fn create_scan(&self, p: &Principal, project: NodeRef, name: &str, bytes: &[u8]) -> SesResult<ScanDto> {
        let stem = if name.trim().is_empty() { "Drawing set" } else { name.trim() };
        self.create_scan_from(p, project, name, &format!("{stem}.pdf"), bytes, PictureAbout::default())
    }

    /// Read the PDF `file` and keep what it shows as a new set of finds. The
    /// PDF is kept in the project's files too, tagged "drawing set" and the
    /// project's code (ADR 0064).
    ///
    /// A JPEG or PNG is made a page first, by what `about` says of it (ADR
    /// 0178).
    pub fn create_scan_from(&self, p: &Principal, project: NodeRef, name: &str, file: &str, bytes: &[u8], about: PictureAbout) -> SesResult<ScanDto> {
        self.edit_access(p, project)?;
        let given = handed(file, bytes, about)?;
        let (file, bytes) = (given.file.clone(), given.pdf.as_ref());
        let pages = Self::check_pdf(bytes)?;
        let mut set = ses_plan_read::read_sets(&[(file.as_str(), bytes)]).map_err(|e| bad(e.trim_start_matches(&format!("{file}: ")).to_string()))?;
        set.views.iter_mut().for_each(|v| given.mark(v));
        let views = &set.views;
        if views.is_empty() {
            return Err(bad("No plan views were found in this PDF. SES reads floor, foundation, framing and roof plans, from CAD exports or scans at 150 dpi or more."));
        }
        self.declare_scan()?;
        let scan = self.graph.alloc_node(spaces::SCAN)?;
        let name = if name.trim().is_empty() { "Drawing set" } else { name.trim() };
        let rec = ScanRec {
            name: name.to_string(),
            at: now(),
            pages,
            edits: 0,
            facts: Some(FactsRec::of(&SetFactsDto::from(&set.facts))),
            files: Some(vec![(file.clone(), pages)]),
            notes_read: Some(set.notes.len() as u32),
        };
        let mut ops = vec![Op::put_cbor(scan, &rec)?, Op::Link(edge(kinds::OF, ("scan", scan), ("project", project)))];
        self.view_ops(views, 0, scan, &mut ops)?;
        self.note_ops(&set.notes, scan, &[], &mut ops)?;
        self.graph.apply(ops)?;
        // What the set looks like, and which office it most likely came
        // from (ADR 0059). A failure here does not lose the read.
        self.after_read(scan, bytes);
        self.keep_pdf(p, project, scan, 0, &file, bytes);
        // Plans of one storey on several sheets: one drawing (ADR 0068).
        self.combine_views(p, scan, None)?;
        self.note(project, p, &format!("Read drawing set \"{name}\": {} plan views", views.len()));
        self.get_scan(p, scan)
    }

    /// Read one more PDF into a set (ADR 0064): its pages are read with the
    /// set's earlier PDFs as one set, so its plans line up with the others
    /// and its elevations, sections and notes add levels, pitches, roofs
    /// and opening heads. Its plan views join the set; the earlier views
    /// and every check on them stay, and their finds take any heads and
    /// sills the new elevations give. A PDF with no plans (elevations
    /// only) is fine: it adds what it says.
    pub fn add_pdf(&self, p: &Principal, id: NodeRef, version: Option<u64>, file: &str, bytes: &[u8], about: PictureAbout) -> SesResult<ScanDto> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let widths: Vec<f64> = self.scan_tree(id)?.iter().filter(|v| !is_layout(&v.1.title)).map(|v| v.1.size[0]).collect();
        let given = handed_for(file, bytes, about, widths.into_iter())?;
        let (file, bytes) = (given.file.clone(), given.pdf.as_ref());
        let pages = Self::check_pdf(bytes)?;
        let rec = self.scan_rec(id)?;
        let mut files = rec.files.clone().unwrap_or_default();
        if files.iter().any(|(f, _)| *f == file) {
            return Err(bad(format!("This set already has a PDF named {file}. Rename the file to add it as well.")));
        }
        // The earlier PDFs, as far as the project's files still have them.
        let docs = self.pdf_files(id)?;
        let mut earlier: Vec<(String, Vec<u8>)> = Vec::new();
        let mut before = 0u32;
        for (name, n) in &files {
            if let Some(doc) = docs.get(name)
                && let Ok(b) = self.files.bytes(p, project, *doc)
            {
                earlier.push((name.clone(), b));
                before += n;
            }
        }
        let mut all: Vec<(&str, &[u8])> = earlier.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        all.push((file.as_str(), bytes));
        let mut set = ses_plan_read::read_sets(&all).or_else(|e| if e.starts_with("No plan views") { Ok(ses_plan_read::SetTakeoff { views: Vec::new(), facts: Default::default(), notes: Vec::new(), schedules: Vec::new() }) } else { Err(e) }).map_err(bad)?;
        set.views.iter_mut().filter(|v| v.file == file).for_each(|v| given.mark(v));
        // A PDF with no plans still has elevations and notes: read its
        // facts alone when the whole read found no plans at all.
        let facts_new = if set.views.is_empty() {
            let pages_of = ses_plan_read::read_all_any(bytes).map_err(bad)?;
            let sheets: Vec<ses_plan_read::Sheet> = pages_of.into_iter().map(|(s, _)| s).collect();
            SetFactsDto::from(&ses_plan_read::set_facts(&sheets))
        } else {
            SetFactsDto::from(&set.facts)
        };
        let new_views: Vec<ses_plan_read::ViewTakeoff> = set.views.iter().filter(|v| v.file == file && v.page > before).cloned().collect();

        let _lock = self.graph.command();
        let now_v = self.graph.version(&id)?;
        if let Some(v) = version
            && v != now_v
        {
            return Err(SesError::Conflict("The set changed since you opened it; reload it and add the PDF again.".into()));
        }
        let tree = self.scan_tree(id)?;
        let mut ops = vec![Op::Expect { node: id, version: now_v }];
        // Heads and sills the new elevations give to the earlier views'
        // openings: props a find did not have yet.
        for (_, vrec, finds) in &tree {
            let Some(again) = set.views.iter().find(|v| v.title == vrec.title && v.sheet == vrec.sheet && v.file != file) else { continue };
            for (fnode, frec) in finds {
                let Some(f) = again.finds.iter().find(|f| f.key == frec.key) else { continue };
                let add: Vec<Prop> = f.props.iter().filter(|(k, _)| !frec.props.iter().any(|p| p.key == *k)).map(|(k, v)| Prop { key: k.clone(), value: v.clone() }).collect();
                if add.is_empty() {
                    continue;
                }
                let mut r = frec.clone();
                r.props.extend(add);
                if f.why.len() > r.why.len() && f.why.starts_with(&r.why) {
                    r.why = f.why.clone();
                }
                ops.push(Op::put_cbor(*fnode, &r)?);
            }
        }
        self.view_ops(&new_views, tree.len(), id, &mut ops)?;
        // The new PDF's general notes (the earlier ones are read again too;
        // a note the set has already is not added twice).
        let had: Vec<NoteRec> = self.scan_notes(id)?.into_iter().map(|(_, r, _)| r).collect();
        self.note_ops(&set.notes, id, &had, &mut ops)?;
        files.push((file.clone(), pages));
        let old_facts = rec.facts.as_ref().map(|f| f.dto()).unwrap_or_default();
        let facts = old_facts.merged(&facts_new);
        let added = new_views.len();
        ops.push(Op::put_cbor(id, &ScanRec { pages: rec.pages + pages, edits: rec.edits + 1, facts: Some(FactsRec::of(&facts)), files: Some(files.clone()), notes_read: Some(set.notes.len() as u32), ..rec })?);
        self.graph.apply(ops)?;
        drop(_lock);
        self.keep_pdf(p, project, id, files.len() - 1, &file, bytes);
        // Its plans join the set's plans of the same storeys (ADR 0068).
        self.combine_views(p, id, None)?;
        self.note(project, p, &format!("Added {file} to a drawing set: {added} more plan views"));
        self.get_scan(p, id)
    }

    /// One drawing from several sheets (ADR 0068): plans of the same
    /// storey of the same building, whichever PDF they came from, become
    /// one view. The floor plan stays and the others join it: a find both
    /// show is one find (the surer reading of its kind wins while it is
    /// unchecked; a check on either counts), a find only one shows joins
    /// the plan, moved into its frame, under a new mark. Headers and the
    /// like that pointed at a find that went now point at the one it is.
    /// Answers what it did, in words; nothing when there was nothing to do.
    pub fn combine_views(&self, p: &Principal, id: NodeRef, version: Option<u64>) -> SesResult<Vec<String>> {
        use crate::scan::combine::{self, Fate, Piece, ViewKey};
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let _lock = self.graph.command();
        let now_v = self.graph.version(&id)?;
        if let Some(v) = version
            && v != now_v
        {
            return Err(SesError::Conflict(format!("Someone changed this set since you opened it (revision {now_v}, yours {v}).")));
        }
        let tree = self.scan_tree(id)?;
        let paths = self.kind_paths();
        let plans: Vec<usize> = (0..tree.len()).filter(|&i| !is_layout(&tree[i].1.title)).collect();
        let mut kinds_of: BTreeMap<NodeRef, String> = BTreeMap::new();
        for &i in &plans {
            for (f, _) in &tree[i].2 {
                kinds_of.insert(*f, self.kind_of(*f, kinds::IS, &paths)?);
            }
        }
        let keys: Vec<ViewKey> = plans
            .iter()
            .map(|&i| {
                let (_, v, finds) = &tree[i];
                let off = v.offset.unwrap_or_default();
                let b = finds.iter().find(|(f, _)| combine::family(kinds_of.get(f).map(String::as_str).unwrap_or("")) == "outline").map(|(_, r)| r.shape().bounds()).unwrap_or([0.0, 0.0, v.size[0], v.size[1]]);
                let walls = finds.iter().filter(|(f, _)| combine::family(kinds_of.get(f).map(String::as_str).unwrap_or("")) == "wall").map(|(_, r)| combine::shifted(&r.shape(), off)).collect();
                ViewKey { storey: crate::scan::storey_of(&v.title), outline: [b[0] + off[0], b[1] + off[1], b[2] + off[0], b[3] + off[1]], framing: v.title.to_ascii_uppercase().contains("FRAMING"), walls }
            })
            .collect();
        let groups = combine::groups(&keys);
        if groups.is_empty() {
            return Ok(Vec::new());
        }
        let mut ops = vec![Op::Expect { node: id, version: now_v }];
        let mut gone_edges = std::collections::BTreeSet::new();
        let mut words = Vec::new();
        for g in groups {
            let (bvn, brec, bfinds) = &tree[plans[g[0]]];
            let boff = brec.offset.unwrap_or_default();
            let mut bview = brec.clone();
            // The base plan's finds as they stand, with what changes.
            let mut base: Vec<(NodeRef, FindRec)> = bfinds.clone();
            let host_of = |f: NodeRef| -> SesResult<Option<NodeRef>> { Ok(self.others(f, kinds::IN, "find", "host")?.first().map(|(h, _)| *h)) };
            let mut base_host: Vec<Option<NodeRef>> = Vec::new();
            for (f, _) in &base {
                base_host.push(host_of(*f)?);
            }
            let mut dirty: std::collections::BTreeSet<NodeRef> = std::collections::BTreeSet::new();
            let mut order = base.len();
            let mut joined = Vec::new();
            let (mut same_n, mut new_n) = (0, 0);
            for &oi in &g[1..] {
                let (ovn, ov, ofinds) = &tree[plans[oi]];
                let ooff = ov.offset.unwrap_or_default();
                let d = [ooff[0] - boff[0], ooff[1] - boff[1]];
                let pieces = |list: &[(NodeRef, FindRec)], hosts: &[Option<NodeRef>], d: [f64; 2]| -> Vec<Piece> {
                    list.iter()
                        .zip(hosts)
                        .map(|((f, r), h)| Piece { kind: kinds_of.get(f).cloned().unwrap_or_default(), shape: combine::shifted(&r.shape(), d), host: h.and_then(|h| list.iter().position(|(x, _)| *x == h)) })
                        .collect()
                };
                let mut ohost = Vec::new();
                for (f, _) in ofinds {
                    ohost.push(host_of(*f)?);
                }
                let fates = combine::match_finds(&pieces(&base, &base_host, [0.0, 0.0]), &pieces(ofinds, &ohost, d));
                let going: std::collections::BTreeSet<NodeRef> = ofinds.iter().zip(&fates).filter(|(_, f)| matches!(f, Fate::Same(_))).map(|((n, _), _)| *n).collect();
                // Hosts first, so an opening's new mark follows its wall's.
                let mut idx: Vec<usize> = (0..ofinds.len()).collect();
                idx.sort_by_key(|&i| ohost[i].is_some());
                let mut new_key: BTreeMap<NodeRef, String> = BTreeMap::new();
                for i in idx {
                    let (onode, orec) = &ofinds[i];
                    match fates[i] {
                        Fate::Same(j) => {
                            same_n += 1;
                            let (snode, srec) = &mut base[j];
                            let snode = *snode;
                            // What the other sheet knows that this one did not.
                            // Where they disagree on a value the graph needs,
                            // the base sheet (the architect's plan, which
                            // sorts first) keeps its value and the other is
                            // kept beside it (aj, 2026-12-15; ADR 0081).
                            let also = view_words(ov);
                            for pr in &orec.props {
                                match srec.props.iter().find(|x| x.key == pr.key) {
                                    None => srec.props.push(pr.clone()),
                                    Some(x) if x.value != pr.value && combine::differs(&x.value, &pr.value) && crate::scan::fields::worth_a_conflict(&pr.key) => {
                                        let key = format!("{}.other", pr.key);
                                        if !srec.props.iter().any(|x| x.key == key) {
                                            srec.props.push(Prop { key, value: format!("{} ({also})", pr.value) });
                                        }
                                    }
                                    Some(_) => {}
                                }
                            }
                            match srec.props.iter_mut().find(|x| x.key == "also_on") {
                                Some(x) if !x.value.split("; ").any(|v| v == also) => x.value = format!("{}; {also}", x.value),
                                Some(_) => {}
                                None => srec.props.push(Prop { key: "also_on".into(), value: also.clone() }),
                            }
                            let unchecked = Status::from_code(srec.status) == Status::Unchecked;
                            if unchecked && orec.confidence > srec.confidence {
                                // The surer reading: its kind and why.
                                if let (Some((ok, _)), true) = (self.others(*onode, kinds::IS, "find", "kind")?.first().cloned(), kinds_of.get(onode) != kinds_of.get(&snode)) {
                                    for e in self.graph.edges_at(&snode, Some(kinds::IS))?.into_iter().chain(self.graph.edges_at(&snode, Some(kinds::PROPOSED))?) {
                                        if gone_edges.insert(e.id) {
                                            ops.push(Op::Unlink(e.id));
                                        }
                                    }
                                    ops.push(Op::Link(edge(kinds::IS, ("find", snode), ("kind", ok))));
                                    ops.push(Op::Link(edge(kinds::PROPOSED, ("find", snode), ("kind", ok))));
                                    kinds_of.insert(snode, kinds_of.get(onode).cloned().unwrap_or_default());
                                }
                                srec.confidence = orec.confidence;
                                srec.why = format!("{} (On {also}.)", orec.why);
                            } else if !srec.why.contains(&format!("On {also}")) {
                                srec.why = format!("{} (Also on {also}.)", srec.why);
                            }
                            if Status::from_code(orec.status) == Status::Confirmed && unchecked {
                                srec.status = orec.status;
                            }
                            srec.roles = srec.roles.or(orec.roles);
                            if srec.set.is_none() {
                                srec.set = orec.set.clone();
                            }
                            dirty.insert(snode);
                            // The other find goes; what pointed at it as a
                            // host points at this one.
                            for e in self.graph.edges_at(onode, None)? {
                                if !gone_edges.insert(e.id) {
                                    continue;
                                }
                                ops.push(Op::Unlink(e.id));
                                if e.kind == kinds::IN
                                    && e.role("host") == Some(*onode)
                                    && let Some(child) = e.role("find")
                                    && !going.contains(&child)
                                {
                                    ops.push(Op::Link(edge(kinds::IN, ("find", child), ("host", snode))));
                                }
                            }
                            ops.push(Op::Delete { node: *onode });
                        }
                        Fate::New => {
                            new_n += 1;
                            let mut r = orec.clone();
                            let kind = kinds_of.get(onode).cloned().unwrap_or_default();
                            // Its host in the base plan: the one it went to.
                            let host = ohost[i].map(|h| match fates.get(ofinds.iter().position(|(x, _)| *x == h).unwrap_or(usize::MAX)) {
                                Some(Fate::Same(j)) => base[*j].0,
                                _ => h,
                            });
                            r.key = if let Some(h) = host {
                                let hk = new_key.get(&h).cloned().or_else(|| base.iter().find(|(n, _)| *n == h).map(|(_, x)| x.key.clone())).unwrap_or_else(|| "W".into());
                                let pre = format!("{hk}.O");
                                let n = base.iter().filter_map(|(_, x)| x.key.strip_prefix(&pre).and_then(|k| k.parse::<u32>().ok())).max().unwrap_or(0) + 1;
                                format!("{pre}{n}")
                            } else {
                                let pre: String = if combine::family(&kind) == "wall" { "W".into() } else { orec.key.chars().take_while(|c| c.is_ascii_alphabetic()).collect() };
                                let n = base.iter().filter_map(|(_, x)| x.key.strip_prefix(&pre).and_then(|k| k.parse::<u32>().ok())).max().unwrap_or(0) + 1;
                                format!("{pre}{n}")
                            };
                            new_key.insert(*onode, r.key.clone());
                            let (sh, nums) = shape_numbers(&combine::shifted(&r.read_shape(), d));
                            r.shape = sh;
                            r.numbers = nums;
                            if let Some(m) = r.moved.as_mut()
                                && m.len() >= 5
                            {
                                for k in 1..5 {
                                    m[k] += d[(k - 1) % 2];
                                }
                            }
                            let also = view_words(ov);
                            r.props.push(Prop { key: "from_sheet".into(), value: also.clone() });
                            r.why = format!("{} (Only on {also}.)", r.why);
                            for e in self.graph.edges_at(onode, Some(kinds::FIND))? {
                                if gone_edges.insert(e.id) {
                                    ops.push(Op::Unlink(e.id));
                                }
                            }
                            ops.push(Op::Link(edge(kinds::FIND, ("find", *onode), ("view", *bvn)).attr("order", format!("{order:04}"))));
                            order += 1;
                            if let (Some(h), Some(old)) = (host, ohost[i])
                                && h != old
                            {
                                for e in self.graph.edges_at(onode, Some(kinds::IN))? {
                                    if gone_edges.insert(e.id) {
                                        ops.push(Op::Unlink(e.id));
                                    }
                                }
                                ops.push(Op::Link(edge(kinds::IN, ("find", *onode), ("host", h))));
                            }
                            base.push((*onode, r));
                            base_host.push(host);
                            dirty.insert(*onode);
                        }
                    }
                }
                // Its picture joins this one's, and its words.
                let e8 = |v: f64| (v * 96.0).round() as i32;
                for c in ov.lines.chunks(4) {
                    if let [ax, ay, bx, by] = c {
                        bview.lines.extend([ax + e8(d[0]), ay + e8(d[1]), bx + e8(d[0]), by + e8(d[1])]);
                    }
                }
                bview.notes.extend(ov.notes.iter().map(|n| format!("{}: {n}", ov.sheet)));
                joined.push(format!("{} {}", ov.sheet, ov.title).trim().to_string());
                bview.sheet = format!("{} + {}", bview.sheet, ov.sheet);
                bview.file = match (&bview.file, &ov.file) {
                    (Some(a), Some(b)) if !a.split(" + ").any(|x| x == b) => Some(format!("{a} + {b}")),
                    (None, b) => b.clone(),
                    (a, _) => a.clone(),
                };
                // Its labels go with it, moved into this view's frame.
                for (ln, _) in self.others(*ovn, kinds::ON, "view", "note")? {
                    if let Some(mut lr) = self.graph.get_cbor::<NoteRec>(&ln)? {
                        lr.at = lr.at.map(|a| [a[0] + d[0], a[1] + d[1]]);
                        ops.push(Op::put_cbor(ln, &lr)?);
                        ops.push(Op::Link(edge(kinds::ON, ("note", ln), ("view", *bvn))));
                    }
                }
                for e in self.graph.edges_at(ovn, None)? {
                    if gone_edges.insert(e.id) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
                ops.push(Op::Delete { node: *ovn });
            }
            for (n, r) in &base {
                if dirty.contains(n) {
                    ops.push(Op::put_cbor(*n, r)?);
                }
            }
            let line = format!("{} now holds {}: {same_n} finds both show are one, {new_n} only on the other sheets joined it.", if brec.title.is_empty() { &brec.sheet } else { &brec.title }, joined.join(" and "));
            bview.notes.insert(0, format!("One drawing from several sheets (ADR 0068): {line}"));
            ops.push(Op::put_cbor(*bvn, &bview)?);
            words.push(line);
        }
        let mut rec = self.scan_rec(id)?;
        rec.edits += 1;
        ops.push(Op::put_cbor(id, &rec)?);
        self.graph.apply(ops)?;
        drop(_lock);
        self.note(project, p, &format!("Combined plans in drawing set \"{}\"", rec.name));
        Ok(words)
    }

    /// A picture squared up, for a person to draw the box round the building
    /// on, as a data address. Nothing is kept.
    pub fn squared_picture(&self, bytes: &[u8], turns: u8) -> SesResult<String> {
        use base64::Engine;
        if bytes.len() > MAX_PDF || !ses_plan_read::is_picture(bytes) {
            return Err(bad("That is not a JPG or PNG picture SES can read."));
        }
        let jpeg = ses_plan_read::squared(bytes, turns).map_err(bad)?;
        Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)))
    }

    /// Lay the plans in `bytes` (a PDF or a picture) over this set's, and
    /// say where the two disagree (ADR 0178). Changes nothing.
    pub fn overlay_scan(&self, p: &Principal, id: NodeRef, file: &str, bytes: &[u8], about: PictureAbout) -> SesResult<crate::scan::overlay::OverlayDto> {
        use crate::scan::overlay::{Item, Plan, overlay};
        let scan = self.get_scan(p, id)?;
        let review = self.get_review(p, id)?.review;
        let given = handed_for(file, bytes, about, scan.views.iter().filter(|v| !is_layout(&v.title)).map(|v| v.size[0]))?;
        Self::check_pdf(&given.pdf)?;
        let mut set = ses_plan_read::read_sets(&[(given.file.as_str(), given.pdf.as_ref())]).map_err(|e| bad(e.trim_start_matches(&format!("{}: ", given.file)).to_string()))?;
        set.views.iter_mut().for_each(|v| given.mark(v));
        // This set as it stands: what a person discarded is not on it, and
        // what they moved is where they put it.
        let picks: BTreeMap<NodeRef, &FindPick> = review.finds.iter().map(|f| (f.id, f)).collect();
        let ours: Vec<Plan> = scan
            .views
            .iter()
            .filter(|v| !is_layout(&v.title))
            .map(|v| Plan {
                title: v.title.clone(),
                sheet: v.sheet.clone(),
                items: v
                    .finds
                    .iter()
                    .filter_map(|f| {
                        let pick = picks.get(&f.id);
                        if pick.is_some_and(|p| p.status == Status::Rejected) {
                            return None;
                        }
                        Some(Item {
                            name: f.key.clone(),
                            kind: pick.map_or_else(|| f.proposed.clone(), |p| p.kind.clone()),
                            shape: pick.and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone()),
                            outside: f.prop("exterior") == Some("true"),
                        })
                    })
                    .collect(),
            })
            .collect();
        let theirs: Vec<Plan> = set
            .views
            .iter()
            .map(|v| Plan { title: v.title.clone(), sheet: v.sheet.clone(), items: v.finds.iter().map(|f| Item { name: f.key.clone(), kind: f.kind.clone(), shape: read_shape(&f.shape), outside: f.prop("exterior") == Some("true") }).collect() })
            .collect();
        if given.picture && theirs.iter().all(|p| p.items.is_empty()) {
            return Err(bad("No walls could be read from this picture, so there is nothing to compare. A closer picture in even light may read; if it is drawn by hand, say so."));
        }
        let mut out = overlay(&ours, &theirs, given.picture);
        out.notes.splice(0..0, given.notes);
        Ok(out)
    }

    fn check_pdf(bytes: &[u8]) -> SesResult<u32> {
        if bytes.len() > MAX_PDF {
            return Err(bad(format!("That PDF is {} MB; the most SES reads is {} MB.", bytes.len() / 1_048_576, MAX_PDF / 1_048_576)));
        }
        ses_plan_read::page_count(bytes).map_err(bad)
    }

    /// Keep the PDF in the project's files, tagged "drawing set" and the
    /// project's code, and link the set to it. A file store that is missing
    /// or refuses does not lose the read: the set shows the PDF as not kept,
    /// and the project's activity says why.
    fn keep_pdf(&self, p: &Principal, project: NodeRef, scan: NodeRef, order: usize, file: &str, bytes: &[u8]) {
        let mut tags = vec!["drawing set".to_string()];
        if let Ok(s) = self.work.summary(project)
            && !s.code.trim().is_empty()
        {
            tags.push(s.code.trim().to_string());
        }
        let run = || -> SesResult<()> {
            let kept = self.files.keep(p, project, file, "application/pdf", &tags, bytes.to_vec())?;
            let mut from = edge(kinds::FROM, ("scan", scan), ("doc", kept.doc)).attr("order", format!("{order:02}")).attr("name", file.to_string());
            from.endpoints.push(Endpoint::new("edition", kept.edition));
            self.graph.apply(vec![Op::Link(from)])?;
            Ok(())
        };
        if let Err(e) = run() {
            tracing::warn!("drawing set PDF not kept in the project's files: {e}");
            self.note(project, p, &format!("{file} was read, but the project's files did not keep it: {}", e.message()));
        }
    }

    /// The very files a set was read from, by file name. A set linked before
    /// documents had editions names the document, which was that one file.
    fn pdf_files(&self, scan: NodeRef) -> SesResult<BTreeMap<String, NodeRef>> {
        Ok(self.others(scan, kinds::FROM, "scan", "doc")?.into_iter().map(|(d, e)| (e.attr("name").unwrap_or("").to_string(), e.role("edition").unwrap_or(d))).collect())
    }

    /// The library documents a set's PDFs are kept as, by file name.
    fn pdf_docs(&self, scan: NodeRef) -> SesResult<BTreeMap<String, NodeRef>> {
        Ok(self.others(scan, kinds::FROM, "scan", "doc")?.into_iter().map(|(d, e)| (e.attr("name").unwrap_or("").to_string(), d)).collect())
    }

    /// Write `views` into the set as views `first..`, with their finds.
    fn view_ops(&self, views: &[ses_plan_read::ViewTakeoff], first: usize, scan: NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
        for (i, v) in views.iter().enumerate() {
            let vi = first + i;
            let vn = self.graph.alloc_node(spaces::SCAN_VIEW)?;
            let eighth = |x: f32| (x * 96.0).round() as i32;
            let rec = ViewRec {
                sheet: v.sheet.clone(),
                page: v.page,
                title: v.title.clone(),
                scale_text: v.scale_text.clone(),
                source: v.source.id().to_string(),
                size: v.size,
                notes: v.notes.clone(),
                lines: v.lines.iter().flat_map(|l| l.iter().map(|x| eighth(*x))).collect(),
                offset: Some(v.offset),
                file: Some(v.file.clone()).filter(|f| !f.is_empty()),
            };
            ops.push(Op::put_cbor(vn, &rec)?);
            ops.push(Op::Link(edge(kinds::VIEW, ("view", vn), ("scan", scan)).attr("order", format!("{vi:04}"))));
            let mut by_key: BTreeMap<&str, NodeRef> = BTreeMap::new();
            let mut nodes = Vec::new();
            for f in &v.finds {
                let fnode = self.graph.alloc_node(spaces::SCAN_FIND)?;
                by_key.insert(f.key.as_str(), fnode);
                nodes.push(fnode);
            }
            for (fi, (f, fnode)) in v.finds.iter().zip(&nodes).enumerate() {
                let (shape, numbers) = match &f.shape {
                    ses_plan_read::Shape::Line { a, b, width } => (0, vec![a[0], a[1], b[0], b[1], *width]),
                    ses_plan_read::Shape::Rect { x0, y0, x1, y1 } => (1, vec![*x0, *y0, *x1, *y1]),
                };
                let rec = FindRec {
                    key: f.key.clone(),
                    confidence: (f.confidence.clamp(0.0, 1.0) * 1000.0).round() as u16,
                    why: f.why.clone(),
                    shape,
                    numbers,
                    props: f.props.iter().map(|(k, v)| Prop { key: k.clone(), value: v.clone() }).collect(),
                    status: Status::Unchecked.code(),
                    roles: None,
                    moved: None,
                    set: None,
                };
                ops.push(Op::put_cbor(*fnode, &rec)?);
                ops.push(Op::Link(edge(kinds::FIND, ("find", *fnode), ("view", vn)).attr("order", format!("{fi:04}"))));
                let kind = ses_system::kind_node(&f.kind);
                ops.push(Op::Link(edge(kinds::IS, ("find", *fnode), ("kind", kind))));
                ops.push(Op::Link(edge(kinds::PROPOSED, ("find", *fnode), ("kind", kind))));
                if let Some(h) = f.host.as_deref().and_then(|h| by_key.get(h)) {
                    ops.push(Op::Link(edge(kinds::IN, ("find", *fnode), ("host", *h))));
                }
            }
            // Labels on the plan that say what something is built of.
            for (li, l) in v.labels.iter().enumerate() {
                let n = self.graph.alloc_node(spaces::SCAN_NOTE)?;
                // Framing on a roof framing plan is the roof's.
                let mut asm = l.assembly.clone();
                if asm.scope == ses_plan_read::notes::Scope::Floor && v.title.to_ascii_uppercase().contains("ROOF") {
                    asm.scope = ses_plan_read::notes::Scope::Roof;
                }
                ops.push(Op::put_cbor(n, &NoteRec::of(&v.sheet, "", "", &asm, Some(l.at)))?);
                ops.push(Op::Link(edge(kinds::NOTE, ("note", n), ("scan", scan)).attr("order", format!("L{vi:04}{li:04}"))));
                ops.push(Op::Link(edge(kinds::ON, ("note", n), ("view", vn))));
            }
        }
        Ok(())
    }

    /// The set's general notes that say what something is built of, as
    /// note nodes (ADR 0082); one the set has already is skipped.
    fn note_ops(&self, notes: &[ses_plan_read::notes::Note], scan: NodeRef, had: &[NoteRec], ops: &mut Vec<Op>) -> SesResult<()> {
        for (i, a) in ses_plan_read::notes::assemblies(notes) {
            let n = &notes[i];
            if had.iter().any(|h| h.at.is_none() && h.sheet == n.sheet && h.text == a.text) {
                continue;
            }
            let node = self.graph.alloc_node(spaces::SCAN_NOTE)?;
            ops.push(Op::put_cbor(node, &NoteRec::of(&n.sheet, &n.heading, &n.number, &a, None))?);
            ops.push(Op::Link(edge(kinds::NOTE, ("note", node), ("scan", scan)).attr("order", format!("G{:06}{:04}", n.page, i))));
        }
        Ok(())
    }

    /// The set's notes in order: (node, record, the view a label is on).
    fn scan_notes(&self, id: NodeRef) -> SesResult<Vec<(NodeRef, NoteRec, Option<NodeRef>)>> {
        let mut list: Vec<(String, NodeRef)> = self.others(id, kinds::NOTE, "scan", "note")?.into_iter().map(|(n, e)| (e.attr("order").unwrap_or("").to_string(), n)).collect();
        list.sort();
        let mut out = Vec::new();
        for (_, n) in list {
            let Some(r) = self.graph.get_cbor::<NoteRec>(&n)? else { continue };
            let on = self.others(n, kinds::ON, "note", "view")?.first().map(|(v, _)| *v);
            out.push((n, r, on));
        }
        Ok(out)
    }

    fn note_dtos(&self, id: NodeRef) -> SesResult<Vec<crate::scan::notes::NoteDto>> {
        Ok(self
            .scan_notes(id)?
            .into_iter()
            .map(|(n, r, on)| crate::scan::notes::NoteDto {
                id: n,
                sheet: r.sheet,
                heading: r.heading,
                number: r.number,
                text: r.text,
                scope: r.scope,
                values: r.values.into_iter().map(|p| (p.key, p.value)).collect(),
                status: Status::from_code(r.status),
                on: on.zip(r.at),
            })
            .collect())
    }

    pub fn list_scans(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<ScanSummary>> {
        self.access(p, project)?;
        self.declare_scan()?;
        let mut out = Vec::new();
        for (scan, _) in self.others(project, kinds::OF, "project", "scan")? {
            out.push(self.summary(scan)?);
        }
        out.sort_by(|a, b| b.at.cmp(&a.at));
        Ok(out)
    }

    fn scan_rec(&self, id: NodeRef) -> SesResult<ScanRec> {
        self.graph.get_cbor::<ScanRec>(&id)?.ok_or_else(|| SesError::NotFound("Scanned set not found".into()))
    }

    /// The set's views in order, each with its finds in order.
    fn scan_tree(&self, id: NodeRef) -> SesResult<Vec<(NodeRef, ViewRec, Vec<(NodeRef, FindRec)>)>> {
        let mut views: Vec<(String, NodeRef)> = self.others(id, kinds::VIEW, "scan", "view")?.into_iter().map(|(v, e)| (e.attr("order").unwrap_or("").to_string(), v)).collect();
        views.sort();
        let mut out = Vec::new();
        for (_, v) in views {
            let Some(rec) = self.graph.get_cbor::<ViewRec>(&v)? else { continue };
            let mut finds: Vec<(String, NodeRef)> = self.others(v, kinds::FIND, "view", "find")?.into_iter().map(|(f, e)| (e.attr("order").unwrap_or("").to_string(), f)).collect();
            finds.sort();
            let mut fs = Vec::new();
            for (_, f) in finds {
                if let Some(r) = self.graph.get_cbor::<FindRec>(&f)? {
                    fs.push((f, r));
                }
            }
            out.push((v, rec, fs));
        }
        Ok(out)
    }

    fn summary(&self, id: NodeRef) -> SesResult<ScanSummary> {
        let rec = self.scan_rec(id)?;
        let tree = self.scan_tree(id)?;
        let finds: Vec<&FindRec> = tree.iter().flat_map(|(_, _, f)| f.iter().map(|(_, r)| r)).collect();
        Ok(ScanSummary {
            id,
            name: rec.name,
            at: rec.at,
            views: tree.len(),
            finds: finds.len(),
            confirmed: finds.iter().filter(|f| Status::from_code(f.status) == Status::Confirmed).count(),
            unchecked: finds.iter().filter(|f| Status::from_code(f.status) == Status::Unchecked).count(),
            built: !self.others(id, kinds::BUILT, "scan", "thing")?.is_empty(),
        })
    }

    fn kind_of(&self, find: NodeRef, edge_kind: &str, paths: &BTreeMap<NodeRef, (String, String)>) -> SesResult<String> {
        Ok(self.others(find, edge_kind, "find", "kind")?.first().map(|(k, _)| paths.get(k).map(|(p, _)| p.clone()).unwrap_or_else(|| "unknown".into())).unwrap_or_default())
    }

    pub fn get_scan(&self, p: &Principal, id: NodeRef) -> SesResult<ScanDto> {
        let project = self.scan_project(id)?;
        let a = self.access(p, project)?;
        self.scan_dto(id, Self::can_edit(p, a))
    }

    /// The set as the screen sees it, with no access check (the learner
    /// reads every set's answers; ADR 0059).
    pub(super) fn scan_dto(&self, id: NodeRef, can_edit: bool) -> SesResult<ScanDto> {
        let paths = self.kind_paths();
        let mut views = Vec::new();
        for (v, rec, finds) in self.scan_tree(id)? {
            let mut fs = Vec::new();
            for (f, r) in finds {
                fs.push(FindDto {
                    id: f,
                    key: r.key.clone(),
                    proposed: self.kind_of(f, kinds::PROPOSED, &paths)?,
                    confidence: r.confidence as f64 / 1000.0,
                    why: r.why.clone(),
                    shape: r.read_shape(),
                    host: self.others(f, kinds::IN, "find", "host")?.first().map(|(h, _)| *h),
                    props: r.props.iter().map(|p| (p.key.clone(), p.value.clone())).collect(),
                    made: self.others(f, kinds::MADE, "find", "thing")?.first().map(|(t, _)| t.to_string()),
                });
            }
            views.push(ScanViewDto {
                id: v,
                sheet: rec.sheet,
                page: rec.page,
                title: rec.title,
                scale_text: rec.scale_text,
                source: rec.source,
                size: rec.size,
                notes: rec.notes,
                lines: rec.lines.chunks_exact(4).map(|c| [c[0] as f32 / 96.0, c[1] as f32 / 96.0, c[2] as f32 / 96.0, c[3] as f32 / 96.0]).collect(),
                finds: fs,
                offset: rec.offset.unwrap_or_default(),
                file: rec.file.unwrap_or_default(),
            });
        }
        let built = self.others(id, kinds::BUILT, "scan", "thing")?.first().map(|(t, _)| t.to_string());
        let facts = self.scan_rec(id)?.facts.map(|f| f.dto()).unwrap_or_default();
        let docs = self.pdf_docs(id)?;
        let files = self.scan_rec(id)?.files.unwrap_or_default().into_iter().map(|(name, pages)| crate::scan::ScanFileDto { doc: docs.get(&name).copied(), name, pages }).collect();
        // What the notes say each find is built of (ADR 0082): worked out
        // now, so a find added, moved or combined is covered the same way.
        let notes = self.note_dtos(id)?;
        let notes_read = self.scan_rec(id)?.notes_read.unwrap_or(0) as usize;
        let review = self.review_of(id)?.review;
        let kinds_now: BTreeMap<NodeRef, String> = review.finds.iter().map(|p| (p.id, p.kind.clone())).collect();
        let shear: BTreeMap<NodeRef, bool> = frame::wall_roles(&views, &review, &facts).into_iter().map(|(k, (r, _))| (k, r.shear)).collect();
        let storeys = frame::storeys(&views, &review, &facts);
        let cover = crate::scan::notes::applies(&views, &notes, &kinds_now, &shear, &storeys);
        let vals = crate::scan::notes::values(&views, &notes, &cover);
        for f in views.iter_mut().flat_map(|v| v.finds.iter_mut()) {
            if let Some(v) = vals.get(&f.id) {
                f.props.extend(v.iter().cloned());
            }
        }
        Ok(ScanDto { summary: self.summary(id)?, views, facts, built, can_edit, files, notes, notes_read })
    }

    pub fn get_review(&self, p: &Principal, id: NodeRef) -> SesResult<ReviewDto> {
        let project = self.scan_project(id)?;
        self.access(p, project)?;
        self.review_of(id)
    }

    pub(super) fn review_of(&self, id: NodeRef) -> SesResult<ReviewDto> {
        let paths = self.kind_paths();
        let mut finds = Vec::new();
        for (_, _, fs) in self.scan_tree(id)? {
            for (f, r) in fs {
                let mut pick = FindPick::new(f, Status::from_code(r.status), self.kind_of(f, kinds::IS, &paths)?);
                pick.roles = r.roles.map(Roles::from_code);
                pick.moved = r.moved_shape();
                pick.set = r.set_values();
                finds.push(pick);
            }
        }
        let notes = self.scan_notes(id)?.into_iter().map(|(n, r, _)| crate::scan::notes::NotePick { id: n, status: Status::from_code(r.status) }).collect();
        Ok(ReviewDto { revision: self.graph.version(&id)?, review: ScanReview { finds, notes } })
    }

    /// Store what a person decided. Only finds that changed are written.
    pub fn save_review(&self, p: &Principal, id: NodeRef, version: Option<u64>, body: ScanReview) -> SesResult<ReviewDto> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let _lock = self.graph.command();
        let now = self.graph.version(&id)?;
        if let Some(v) = version
            && v != now
        {
            return Err(SesError::Conflict(format!("Someone changed this review since you opened it (revision {now}, yours {v}).")));
        }
        let paths = self.kind_paths();
        let known: BTreeMap<&str, NodeRef> = paths.iter().map(|(n, (p, _))| (p.as_str(), *n)).collect();
        let current = self.review_of(id)?.review;
        let was: BTreeMap<NodeRef, &FindPick> = current.finds.iter().map(|f| (f.id, f)).collect();
        let mut ops = vec![Op::Expect { node: id, version: now }];
        let mut changed = 0;
        for pick in &body.finds {
            let Some(old) = was.get(&pick.id) else {
                return Err(bad("That find is not in this set."));
            };
            if *old == pick {
                continue;
            }
            changed += 1;
            if old.status != pick.status || old.roles != pick.roles || old.moved != pick.moved || old.set != pick.set {
                let mut rec = self.graph.get_cbor::<FindRec>(&pick.id)?.ok_or_else(|| SesError::NotFound("Find not found".into()))?;
                rec.status = pick.status.code();
                rec.roles = pick.roles.map(Roles::code);
                rec.moved = match &pick.moved {
                    Some(m) => {
                        let (k, n) = shape_numbers(m);
                        if n.iter().any(|v| !v.is_finite() || v.abs() > 10_000.0) {
                            return Err(bad("A moved find has to stay on the drawing."));
                        }
                        // Moving it back to where it was read clears the move.
                        (*m != rec.read_shape()).then(|| std::iter::once(f64::from(k)).chain(n).collect())
                    }
                    None => None,
                };
                if pick.set.len() > 20 || pick.set.iter().any(|(k, v)| k.len() > 40 || v.len() > 200) {
                    return Err(bad("Too many typed values on one find."));
                }
                rec.set = (!pick.set.is_empty()).then(|| pick.set.iter().map(|(k, v)| Prop { key: k.clone(), value: v.clone() }).collect());
                ops.push(Op::put_cbor(pick.id, &rec)?);
            }
            if old.kind != pick.kind {
                let Some(kind) = known.get(pick.kind.as_str()) else {
                    return Err(bad(format!("\"{}\" is not a kind in the library.", pick.kind)));
                };
                for (_, e) in self.others(pick.id, kinds::IS, "find", "kind")? {
                    ops.push(Op::Unlink(e.id));
                }
                ops.push(Op::Link(edge(kinds::IS, ("find", pick.id), ("kind", *kind))));
            }
            for (_, e) in self.others(pick.id, kinds::CHECKED_BY, "find", "person")? {
                ops.push(Op::Unlink(e.id));
            }
            if pick.status != Status::Unchecked {
                ops.push(Op::Link(edge(kinds::CHECKED_BY, ("find", pick.id), ("person", p.person))));
            }
        }
        // Notes accepted or discarded (ADR 0082).
        let notes_was: BTreeMap<NodeRef, Status> = current.notes.iter().map(|n| (n.id, n.status)).collect();
        for np in &body.notes {
            let Some(old) = notes_was.get(&np.id) else {
                return Err(bad("That note is not in this set."));
            };
            if *old == np.status {
                continue;
            }
            let mut r = self.graph.get_cbor::<NoteRec>(&np.id)?.ok_or_else(|| SesError::NotFound("Note not found".into()))?;
            r.status = np.status.code();
            ops.push(Op::put_cbor(np.id, &r)?);
            changed += 1;
        }
        if changed == 0 {
            return self.review_of(id);
        }
        let mut rec = self.scan_rec(id)?;
        rec.edits += 1;
        ops.push(Op::put_cbor(id, &rec)?);
        self.graph.apply(ops)?;
        drop(_lock);
        let out = self.review_of(id)?;
        Ok(out)
    }

    /// Make (or remake) the takeoff from the checked finds, as earlier
    /// versions did. Nothing in SES asks for it any more: it makes the copies
    /// the tests bring in ([`Self::bring_in`]).
    #[doc(hidden)]
    pub fn build_scan(&self, p: &Principal, id: NodeRef, version: Option<u64>) -> SesResult<(ReviewDto, Vec<String>)> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        if let Some(v) = version {
            let now = self.graph.version(&id)?;
            if v != now {
                return Err(SesError::Conflict(format!("Someone changed this review since you opened it (revision {now}, yours {v}).")));
            }
        }
        let rec = self.scan_rec(id)?;
        let paths = self.kind_paths();
        // Each wall's roles as the proposal sees them (a person's ticks,
        // else the reader's guess).
        let dto = self.get_scan(p, id)?;
        let roles = frame::wall_roles(&dto.views, &self.review_of(id)?.review, &dto.facts);
        // What the notes give each find (ADR 0082), under what was read on
        // it and what a person typed.
        let from_notes: BTreeMap<NodeRef, Vec<(String, String)>> = dto
            .views
            .iter()
            .flat_map(|v| &v.finds)
            .map(|f| (f.id, f.props.iter().filter(|(k, _)| k.ends_with(".from") || f.props.iter().any(|(x, _)| *x == format!("{k}.from"))).cloned().collect::<Vec<_>>()))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        // Accepted notes become shared types; what they cover plays their
        // roles (ADR 0082, step 4).
        let (built_as, types) = {
            let review_now = self.review_of(id)?.review;
            let kinds_now: BTreeMap<NodeRef, String> = review_now.finds.iter().map(|p| (p.id, p.kind.clone())).collect();
            let shear: BTreeMap<NodeRef, bool> = roles.iter().map(|(k, (r, _))| (*k, r.shear)).collect();
            let storeys = frame::storeys(&dto.views, &review_now, &dto.facts);
            let cover = crate::scan::notes::applies(&dto.views, &dto.notes, &kinds_now, &shear, &storeys);
            let as_ = crate::scan::notes::built_as(&dto.notes, &cover);
            let mut types: BTreeMap<NodeRef, (String, String, u64)> = BTreeMap::new();
            for n in dto.notes.iter().filter(|n| as_.values().any(|x| *x == n.id)) {
                let t = crate::scan::notes::assembly_type(n);
                // A type an engineer has checked or changed is left as it is.
                let version = match ses_system_store::types::load_type(self.graph.as_ref(), &t.id)? {
                    Some((_, v)) => v,
                    None => ses_system_store::types::save_type(self.graph.as_ref(), &t)?,
                };
                types.insert(n.id, (t.id, n.scope.clone(), version));
            }
            (as_, types)
        };
        // What each mark's schedule gives it, for a mark put right by hand.
        let rows = crate::scan::scheduled(dto.views.iter().flat_map(|v| &v.finds).filter_map(|f| Some((f.prop("mark")?, f.props.as_slice()))));
        let mut tries = 0;
        loop {
            tries += 1;
            let saved = self.system().load(p, project)?;
            let mut model = saved.model.clone();
            let mut root = saved.root.clone();
            if root.is_none() {
                let mut top = Thing::new("new:project", super::design::PROJECT_ROOT, ses_system::Level::System);
                top.body = ses_system::Body::new_box(ses_units::Length::ZERO, ses_units::Length::ZERO, ses_units::Length::ZERO);
                model.things.push(top);
                root = Some(ThingId::new("new:project"));
            }
            let root = root.expect("made above");
            let exists = |t: &str| model.things.iter().any(|x| x.id.as_str() == t);
            let takeoff = self.others(id, kinds::BUILT, "scan", "thing")?.first().map(|(t, _)| ThingId::new(t.to_string())).filter(|t| exists(t.as_str())).unwrap_or_else(|| ThingId::new(format!("new:takeoff:{id}")));
            let mut views = Vec::new();
            for (_, v, finds) in self.scan_tree(id)? {
                let mut bf = Vec::new();
                for (f, r) in finds {
                    if Status::from_code(r.status) != Status::Confirmed {
                        continue;
                    }
                    bf.push(BuildFind {
                        id: f,
                        key: r.key.clone(),
                        kind: self.kind_of(f, kinds::IS, &paths)?,
                        shape: r.shape(),
                        host: self.others(f, kinds::IN, "find", "host")?.first().map(|(h, _)| *h),
                        // What a person set (pieces, pitches, overhangs)
                        // after what was read, so it wins.
                        props: {
                            let set = r.set_values();
                            let mut v: Vec<(String, String)> = from_notes.get(&f).cloned().unwrap_or_default();
                            v.extend(r.props.iter().map(|p| (p.key.clone(), p.value.clone())));
                            crate::scan::settle_props(&mut v, &set, &rows);
                            v
                        },
                        made: self.others(f, kinds::MADE, "find", "thing")?.first().map(|(t, _)| ThingId::new(t.to_string())).filter(|t| exists(t.as_str())),
                        roles: roles.get(&f).map(|r| r.0).or(r.roles.map(Roles::from_code)),
                    });
                }
                views.push(BuildView { title: v.title.clone(), sheet: v.sheet.clone(), size: v.size, finds: bf, offset: v.offset.unwrap_or_default() });
            }
            if views.iter().all(|v| v.finds.is_empty()) {
                return Err(bad("Check at least one find first: only checked finds are built."));
            }
            let heights = frame::heights(&rec.facts.as_ref().map(|f| f.dto()).unwrap_or_default(), views.iter().filter(|v| !is_layout(&v.title) && !v.finds.is_empty() && crate::scan::storey_of(&v.title).is_none_or(|s| s != 0 && s != 3)).count());
            let built = build(&rec.name, takeoff.clone(), &root, &views, &heights);
            // The last takeoff of this set goes; the new one takes its place
            // (things keep their ids where their finds made them before).
            if exists(takeoff.as_str()) {
                let old = takeoff.clone();
                let snapshot = model.clone();
                model.things.retain(|t| !snapshot.within(&t.id, &old));
            }
            // Each thing built as an accepted assembly plays its role.
            let mut plays: Vec<(ThingId, String, String)> = Vec::new();
            let mut things = built.things.clone();
            saved.model.keep_ranks(&mut things);
            for (find, thing) in &built.made {
                let Some((tid, scope, _)) = built_as.get(find).and_then(|n| types.get(n)) else { continue };
                if let Some(t) = things.iter_mut().find(|t| &t.id == thing)
                    && let Some(role) = crate::scan::notes::role_for(scope, t.kind.as_str())
                {
                    t.plays = Some(role.to_string());
                    plays.push((thing.clone(), tid.clone(), role.to_string()));
                }
            }
            model.things.extend(things);
            let made = built.made.clone();
            let applied: Vec<(String, u64)> = {
                let mut v: Vec<(String, u64)> = types.values().filter(|(t, _, _)| plays.iter().any(|p| p.1 == *t)).map(|(t, _, ver)| (t.clone(), *ver)).collect();
                v.sort();
                v.dedup();
                v
            };
            let takeoff_id = takeoff.clone();
            let graph = self.graph.clone();
            // What the last build passed on goes with it; flows between things
            // that are still here stay.
            let stays = |t: &ThingId| model.get(t).is_some();
            let mut flows: Vec<ses_system::Flow> = saved.flows.iter().filter(|f| stays(&f.from.thing) && f.to.iter().all(|t| stays(&t.thing))).cloned().collect();
            flows.retain(|f| !built.things.iter().any(|t| t.id == f.from.thing));
            flows.extend(built.flows.iter().cloned());
            let (n_plays, n_types) = (plays.len(), applied.len());
            let result = self.system().save_then(p, project, saved.revision, Some(&root), &model, &flows, move |ids| {
                let mut ops = Vec::new();
                for (find, _) in &made {
                    for e in graph.edges_at(find, Some(kinds::MADE))? {
                        ops.push(Op::Unlink(e.id));
                    }
                }
                for e in graph.edges_at(&id, Some(kinds::BUILT))? {
                    ops.push(Op::Unlink(e.id));
                }
                for (find, thing) in &made {
                    if let Some(node) = ids.get(thing) {
                        ops.push(Op::Link(edge(kinds::MADE, ("find", *find), ("thing", *node))));
                    }
                }
                if let Some(node) = ids.get(&takeoff_id) {
                    ops.push(Op::Link(edge(kinds::BUILT, ("scan", id), ("thing", *node))));
                    // The assemblies it was built as (ADR 0082).
                    use ses_system_store::types::{kinds as tk, role_node, type_node};
                    for e in graph.edges_at(node, Some(tk::APPLIED))? {
                        if e.role("thing") == Some(*node) {
                            ops.push(Op::Unlink(e.id));
                        }
                    }
                    for (t, ver) in &applied {
                        ops.push(Op::Link(edge(tk::APPLIED, ("thing", *node), ("type", type_node(t))).attr("version", ver.to_string())));
                    }
                    for (_, thing) in &made {
                        let Some(n) = ids.get(thing) else { continue };
                        for e in graph.edges_at(n, Some(tk::PLAYS))? {
                            if e.role("thing") == Some(*n) {
                                ops.push(Op::Unlink(e.id));
                            }
                        }
                    }
                    for (thing, t, role) in &plays {
                        if let Some(n) = ids.get(thing) {
                            ops.push(Op::Link(edge(tk::PLAYS, ("thing", *n), ("role", role_node(t, role)))));
                        }
                    }
                }
                Ok(ops)
            });
            match result {
                Ok(_) => {
                    let mut rec = self.scan_rec(id)?;
                    rec.edits += 1;
                    self.graph.apply(vec![Op::put_cbor(id, &rec)?])?;
                    let out = self.review_of(id)?;
                    let n = built.things.len().saturating_sub(1);
                    self.note(project, p, &format!("Built {n} things from drawing set \"{}\"", rec.name));
                    let mut notes = built.notes;
                    notes.insert(0, format!("Built {n} things in the takeoff \"{}\".", rec.name));
                    if n_plays > 0 {
                        notes.push(format!("{n_plays} things are built as {n_types} accepted assemblies from the notes; each is a type, unchecked until an engineer checks it."));
                    }
                    return Ok((out, notes));
                }
                Err(SesError::Conflict(_)) if tries < 4 => continue,
                Err(e) => return Err(e),
            }
        }
    }

    /// Propose the structure (ADR 0052) from the plans as checked so far and
    /// keep it as a view of finds like any other, titled
    /// [`LAYOUT_TITLE`]. Proposing again updates it: a find whose key is
    /// proposed again keeps its node, its status and, once checked, the
    /// kind a person chose.
    pub fn frame_scan(&self, p: &Principal, id: NodeRef, version: Option<u64>) -> SesResult<(ReviewDto, Vec<String>)> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let now_v = self.graph.version(&id)?;
        if let Some(v) = version
            && v != now_v
        {
            return Err(SesError::Conflict(format!("Someone changed this review since you opened it (revision {now_v}, yours {v}).")));
        }
        let dto = self.get_scan(p, id)?;
        let review = self.review_of(id)?.review;
        let fr = frame::propose(&dto.views, &review, &dto.facts);
        let paths = self.kind_paths();
        // The layout view: reuse it, or make it last in the set.
        let tree = self.scan_tree(id)?;
        let old = tree.iter().find(|(_, v, _)| is_layout(&v.title));
        let mut ops = Vec::new();
        let vn = match old {
            Some((vn, _, _)) => *vn,
            None => {
                let vn = self.graph.alloc_node(spaces::SCAN_VIEW)?;
                ops.push(Op::Link(edge(kinds::VIEW, ("view", vn), ("scan", id)).attr("order", format!("{:04}", 9000 + tree.len()))));
                vn
            }
        };
        // The picture: every storey's walls, as two faces each.
        let mut lines: Vec<i32> = Vec::new();
        let eighth = |x: f64| (x * 96.0).round() as i32;
        let mut bb = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for st in &fr.storeys {
            bb = [bb[0].min(st.outline[0]), bb[1].min(st.outline[1]), bb[2].max(st.outline[2]), bb[3].max(st.outline[3])];
            for w in &st.walls {
                let h = w.thk_in / 24.0;
                for side in [-h, h] {
                    let (a, b) = w.line();
                    let (a, b) = if w.runs_x { ([a[0], a[1] + side], [b[0], b[1] + side]) } else { ([a[0] + side, a[1]], [b[0] + side, b[1]]) };
                    lines.extend([eighth(a[0]), eighth(a[1]), eighth(b[0]), eighth(b[1])]);
                }
            }
        }
        if bb[0] > bb[2] {
            bb = [0.0, 0.0, 10.0, 10.0];
        }
        let mut notes = fr.notes.clone();
        notes.insert(0, format!("Proposed from the plans as checked, with the set's levels{}. Floors at {}.", fr.heights.pitch.map(|p| format!(" and a {p}:12 roof")).unwrap_or_default(), if fr.heights.floors.is_empty() { "typical heights (no level marks read)".to_string() } else { fr.heights.floors.iter().map(|f| crate::expr::ft_in(f * 12.0)).collect::<Vec<_>>().join(", ") }));
        let vrec = ViewRec { sheet: "Proposed".into(), page: 0, title: LAYOUT_TITLE.into(), scale_text: String::new(), source: "proposed".into(), size: [bb[2] - bb[0], bb[3] - bb[1]], notes: notes.clone(), lines, offset: Some([0.0, 0.0]), file: None };
        ops.push(Op::put_cbor(vn, &vrec)?);
        // Finds by key: keep, update, add, drop.
        let had: BTreeMap<String, (NodeRef, FindRec)> = old.map(|(_, _, f)| f.iter().map(|(n, r)| (r.key.clone(), (*n, r.clone()))).collect()).unwrap_or_default();
        let mut keep = std::collections::BTreeSet::new();
        for (fi, pr) in fr.proposals.iter().enumerate() {
            let (shape, numbers) = shape_numbers(&pr.shape);
            let kind = ses_system::kind_node(&pr.kind);
            if !paths.contains_key(&kind) {
                return Err(bad(format!("The kind library has no kind {}.", pr.kind)));
            }
            let mut props: Vec<Prop> = pr.props.iter().map(|(k, v)| Prop { key: k.clone(), value: v.clone() }).collect();
            props.push(Prop { key: "plan".into(), value: pr.plan.clone() });
            let (fnode, status, kept) = match had.get(&pr.key) {
                Some((n, r)) => {
                    keep.insert(*n);
                    for e in self.graph.edges_at(n, Some(kinds::PROPOSED))?.into_iter().chain(self.graph.edges_at(n, Some(kinds::IN))?).chain(self.graph.edges_at(n, Some(kinds::FIND))?) {
                        ops.push(Op::Unlink(e.id));
                    }
                    if Status::from_code(r.status) == Status::Unchecked {
                        for e in self.graph.edges_at(n, Some(kinds::IS))? {
                            ops.push(Op::Unlink(e.id));
                        }
                        ops.push(Op::Link(edge(kinds::IS, ("find", *n), ("kind", kind))));
                    }
                    (*n, r.status, Some(r))
                }
                None => {
                    let n = self.graph.alloc_node(spaces::SCAN_FIND)?;
                    ops.push(Op::Link(edge(kinds::IS, ("find", n), ("kind", kind))));
                    (n, Status::Unchecked.code(), None)
                }
            };
            let rec = FindRec {
                key: pr.key.clone(),
                confidence: (pr.confidence.clamp(0.0, 1.0) * 1000.0).round() as u16,
                why: pr.why.clone(),
                shape,
                numbers,
                props,
                status,
                roles: kept.and_then(|r| r.roles),
                moved: kept.and_then(|r| r.moved.clone()),
                set: kept.and_then(|r| r.set.clone()),
            };
            ops.push(Op::put_cbor(fnode, &rec)?);
            ops.push(Op::Link(edge(kinds::FIND, ("find", fnode), ("view", vn)).attr("order", format!("{fi:04}"))));
            ops.push(Op::Link(edge(kinds::PROPOSED, ("find", fnode), ("kind", kind))));
            if let Some(h) = pr.host {
                ops.push(Op::Link(edge(kinds::IN, ("find", fnode), ("host", h))));
            }
        }
        let mut gone_edges = std::collections::BTreeSet::new();
        // Framing a person drew stays (ADR 0066).
        let by_hand = |r: &FindRec| r.props.iter().any(|p| p.key == "added" && p.value == "true");
        for (n, _) in had.values().filter(|(n, r)| !keep.contains(n) && !by_hand(r)) {
            for e in self.graph.edges_at(n, None)? {
                if gone_edges.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
            ops.push(Op::Delete { node: *n });
        }
        let mut rec = self.scan_rec(id)?;
        rec.edits += 1;
        ops.push(Op::put_cbor(id, &rec)?);
        ops.insert(0, Op::Expect { node: id, version: now_v });
        self.graph.apply(ops)?;
        let out = self.review_of(id)?;
        self.note(project, p, &format!("Proposed {} structural pieces for drawing set \"{}\"", fr.proposals.len(), rec.name));
        notes.insert(0, format!("Proposed {} pieces of structure; check them under \"{LAYOUT_TITLE}\".", fr.proposals.len()));
        Ok((out, notes))
    }

    /// Add a find a person drew (ADR 0060): an opening in a wall or a floor.
    /// Its key follows its host's openings (W3.O4), or OP1... in a floor.
    /// It counts as checked.
    pub fn add_find(&self, p: &Principal, id: NodeRef, version: Option<u64>, add: crate::scan::AddFind) -> SesResult<ReviewDto> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let now_v = self.graph.version(&id)?;
        if let Some(v) = version
            && v != now_v
        {
            return Err(SesError::Conflict(format!("Someone changed this review since you opened it (revision {now_v}, yours {v}).")));
        }
        let paths = self.kind_paths();
        let kind = ses_system::kind_node(&add.kind);
        if !paths.contains_key(&kind) {
            return Err(bad(format!("The kind library has no kind {}.", add.kind)));
        }
        let tree = self.scan_tree(id)?;
        let Some((from_vn, from_v, _)) = tree.iter().find(|(v, _, _)| *v == add.view) else {
            return Err(SesError::NotFound("That view is not in this drawing set.".into()));
        };
        // Framing drawn on a plan goes in the structural layout, in its frame.
        let mut add = add;
        // With no layout yet it goes on the plan itself, as the framing an
        // engineer's sheet shows does (ADR 0173).
        let layout = tree.iter().any(|(_, v, _)| is_layout(&v.title));
        let framed = add.plan.clone().filter(|_| add.host.is_none());
        let framing = framed.clone().filter(|_| layout);
        let (vn, finds) = if framing.is_some() && !is_layout(&from_v.title) {
            let (lv, _, lf) = tree.iter().find(|(_, v, _)| is_layout(&v.title)).expect("checked above");
            let off = from_v.offset.unwrap_or_default();
            add.shape = match add.shape {
                FindShape::Rect { x0, y0, x1, y1 } => FindShape::Rect { x0: x0 + off[0], y0: y0 + off[1], x1: x1 + off[0], y1: y1 + off[1] },
                FindShape::Line { a, b, width } => FindShape::Line { a: [a[0] + off[0], a[1] + off[1]], b: [b[0] + off[0], b[1] + off[1]], width },
            };
            (lv, lf)
        } else {
            let (_, _, f) = tree.iter().find(|(v, _, _)| v == from_vn).expect("found above");
            (from_vn, f)
        };
        if add.props.len() > 10 || add.props.iter().any(|(k, v)| k.len() > 40 || v.len() > 200) {
            return Err(bad("Too many typed values on one find."));
        }
        let opening = ["filler", "void"].iter().any(|k| add.kind.starts_with(k));
        let key = match add.host.filter(|_| opening) {
            Some(h) => {
                let Some((_, host)) = finds.iter().find(|(n, _)| *n == h) else {
                    return Err(bad("An opening goes in a wall of the same view."));
                };
                let pre = format!("{}.O", host.key);
                let n = finds.iter().filter_map(|(_, f)| f.key.strip_prefix(&pre).and_then(|k| k.parse::<u32>().ok())).max().unwrap_or(0) + 1;
                format!("{pre}{n}")
            }
            None => {
                // A wall added by hand is WN1, WN2 (new walls); anything
                // else OP1, OP2.
                let pre = match add.kind.as_str() {
                    "wall" | "support/stem-wall" => "WN",
                    "support/footing" => "FN",
                    "hardware/hold-down" => "HN",
                    "floor/deck" => "KN",
                    "floor" | "foundation" => "DN",
                    "roof" => "RDN",
                    k if k.starts_with("member/column") => "PN",
                    k if k.contains("header") || k.contains("lintel") => "LN",
                    k if k.contains("truss") => "TN",
                    k if k.contains("rafter") => "RN",
                    k if k.contains("joist") => "JN",
                    k if k.starts_with("member/") => "BN",
                    _ => "OP",
                };
                let n = finds.iter().filter_map(|(_, f)| f.key.strip_prefix(pre).and_then(|k| k.parse::<u32>().ok())).max().unwrap_or(0) + 1;
                format!("{pre}{n}")
            }
        };
        let mut props = vec![Prop { key: "added".into(), value: "true".into() }];
        if let Some(plan) = &framed {
            let pitch = self.scan_rec(id)?.facts.map(|f| f.dto()).and_then(|f| frame::heights(&f, 1).pitch).unwrap_or(6.0);
            props.extend(crate::scan::frame::drawn_framing(&add.kind, plan, &add.shape, pitch).into_iter().filter(|(k, _)| framing.is_some() || k != "plan").map(|(key, value)| Prop { key, value }));
        } else if let FindShape::Line { a, b, width } = &add.shape
            && !opening
        {
            let thk = (width * 12.0 * 100.0).round() / 100.0;
            props.push(Prop { key: "thickness_in".into(), value: format!("{thk}") });
            props.push(Prop { key: "length_ft".into(), value: format!("{:.2}", ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()) });
            props.push(Prop { key: "exterior".into(), value: "false".into() });
        }
        for (key, value) in add.props.iter().filter(|(_, v)| !v.trim().is_empty()) {
            props.retain(|p| p.key != *key);
            props.push(Prop { key: key.clone(), value: value.trim().to_string() });
        }
        let (shape, numbers) = shape_numbers(&add.shape);
        let fnode = self.graph.alloc_node(spaces::SCAN_FIND)?;
        let rec = FindRec {
            key,
            confidence: 1000,
            why: "Added by hand.".into(),
            shape,
            numbers,
            props,
            status: Status::Confirmed.code(),
            roles: None,
            moved: None,
            set: None,
        };
        let mut ops = vec![Op::Expect { node: id, version: now_v }, Op::put_cbor(fnode, &rec)?];
        ops.push(Op::Link(edge(kinds::FIND, ("find", fnode), ("view", *vn)).attr("order", format!("{:04}", finds.len()))));
        ops.push(Op::Link(edge(kinds::IS, ("find", fnode), ("kind", kind))));
        ops.push(Op::Link(edge(kinds::PROPOSED, ("find", fnode), ("kind", kind))));
        if let Some(h) = add.host {
            ops.push(Op::Link(edge(kinds::IN, ("find", fnode), ("host", h))));
        }
        let mut srec = self.scan_rec(id)?;
        srec.edits += 1;
        ops.push(Op::put_cbor(id, &srec)?);
        self.graph.apply(ops)?;
        let out = self.review_of(id)?;
        Ok(out)
    }

    /// Split a find in two (ADR 0173). The first piece keeps its id, so what
    /// is linked to it stays; the second takes the same kind, roles and
    /// values, and the doors, windows and hardware on its side.
    pub fn split_find(&self, p: &Principal, id: NodeRef, version: Option<u64>, s: crate::scan::SplitFind) -> SesResult<ReviewDto> {
        use crate::scan::split::{self, SPLIT};
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let _lock = self.graph.command();
        let now_v = self.at_version(id, version)?;
        let tree = self.scan_tree(id)?;
        let (vn, finds, rec) = tree.iter().find_map(|(vn, _, fs)| fs.iter().find(|(f, _)| *f == s.find).map(|(_, r)| (*vn, fs, r))).ok_or_else(|| SesError::NotFound("That is not in this drawing set.".into()))?;
        let paths = self.kind_paths();
        let shape = rec.shape();
        let set: Vec<(String, String)> = rec.set_values();
        let [one, two] = split::split(&shape, &set, s.at, s.across_x).map_err(bad)?;
        // What is in or on it, by the side its middle is on.
        let mut ops = vec![Op::Expect { node: id, version: now_v }];
        let mut go = Vec::new();
        for (f, r) in finds {
            for (h, e) in self.others(*f, kinds::IN, "find", "host")? {
                if h != s.find {
                    continue;
                }
                let b = r.shape().bounds();
                let kind = self.kind_of(*f, kinds::IS, &paths)?;
                // A footing runs under both pieces and stays with the first.
                if kind == "support/footing" {
                    continue;
                }
                let past = |q: [f64; 2]| split::past(&shape, s.at, s.across_x, q);
                let live = Status::from_code(r.status) != Status::Rejected;
                if live && (kind.starts_with("filler") || kind.starts_with("void")) && shape.runs_x().is_some() && past([b[0] + 0.05, b[1] + 0.05]) != past([b[2] - 0.05, b[3] - 0.05]) {
                    return Err(bad(format!("{} is there. Split {} beside it.", r.key, rec.key)));
                }
                if past([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]) {
                    go.push((*f, e.id));
                }
            }
        }
        let keep = |set: Vec<(String, String)>| (!set.is_empty()).then(|| set.into_iter().map(|(key, value)| Prop { key, value }).collect::<Vec<_>>());
        let numbers = |sh: &FindShape| -> Vec<f64> {
            let (k, n) = shape_numbers(sh);
            std::iter::once(f64::from(k)).chain(n).collect()
        };
        let first = rec.props.iter().find(|p| p.key == SPLIT).map(|p| p.value.clone()).unwrap_or_else(|| s.find.to_string());
        let mut a = rec.clone();
        a.moved = Some(numbers(&one.shape));
        a.set = keep({
            let mut v = one.set;
            if !v.iter().any(|(k, _)| k == SPLIT) && !rec.props.iter().any(|p| p.key == SPLIT) {
                v.push((SPLIT.into(), "true".into()));
            }
            v
        });
        let (code, nums) = shape_numbers(&two.shape);
        // W3 becomes W3 and W3b, then W3c.
        let stem = rec.key.trim_end_matches(|c: char| c.is_ascii_lowercase()).to_string();
        let key = ('b'..='z').map(|c| format!("{stem}{c}")).find(|k| !finds.iter().any(|(_, r)| r.key == *k)).ok_or_else(|| bad("That has been split as often as it can be."))?;
        let mut props: Vec<Prop> = rec.props.iter().filter(|p| p.key != SPLIT && p.key != "length_ft").cloned().collect();
        props.push(Prop { key: SPLIT.into(), value: first });
        if let FindShape::Line { a, b, .. } = &two.shape {
            props.push(Prop { key: "length_ft".into(), value: format!("{:.2}", (b[0] - a[0]).hypot(b[1] - a[1])) });
        }
        let b = FindRec {
            key,
            confidence: 1000,
            why: format!("Split off {} by hand.", rec.key),
            shape: code,
            numbers: nums,
            props,
            status: Status::Confirmed.code(),
            roles: rec.roles,
            moved: None,
            set: keep(two.set.into_iter().filter(|(k, _)| k != SPLIT).collect()),
        };
        a.status = Status::Confirmed.code();
        let new = self.graph.alloc_node(spaces::SCAN_FIND)?;
        ops.push(Op::put_cbor(s.find, &a)?);
        ops.push(Op::put_cbor(new, &b)?);
        ops.push(Op::Link(edge(kinds::FIND, ("find", new), ("view", vn)).attr("order", format!("{:04}", finds.len()))));
        for k in [kinds::IS, kinds::PROPOSED] {
            ops.push(Op::Link(edge(k, ("find", new), ("kind", ses_system::kind_node(&self.kind_of(s.find, k, &paths)?)))));
        }
        for (h, _) in self.others(s.find, kinds::IN, "find", "host")? {
            ops.push(Op::Link(edge(kinds::IN, ("find", new), ("host", h))));
        }
        for (f, e) in go {
            ops.push(Op::Unlink(e));
            ops.push(Op::Link(edge(kinds::IN, ("find", f), ("host", new))));
        }
        self.put_edit(id, &mut ops)?;
        self.graph.apply(ops)?;
        self.review_of(id)
    }

    /// Put a split piece back into the one beside it (ADR 0173): the piece
    /// it joins keeps its values, and what was on this one goes with it.
    pub fn join_find(&self, p: &Principal, id: NodeRef, version: Option<u64>, find: NodeRef) -> SesResult<ReviewDto> {
        use crate::scan::split::{self, SPLIT};
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let _lock = self.graph.command();
        let now_v = self.at_version(id, version)?;
        let tree = self.scan_tree(id)?;
        let family = |f: NodeRef, r: &FindRec| -> Option<String> {
            r.props.iter().find(|p| p.key == SPLIT).map(|p| p.value.clone()).or_else(|| r.set_values().iter().any(|(k, _)| k == SPLIT).then(|| f.to_string()))
        };
        let (finds, rec) = tree.iter().find_map(|(_, _, fs)| fs.iter().find(|(f, _)| *f == find).map(|(_, r)| (fs, r))).ok_or_else(|| SesError::NotFound("That is not in this drawing set.".into()))?;
        let fam = family(find, rec).ok_or_else(|| bad(format!("{} was not split.", rec.key)))?;
        let mine = (rec.shape(), rec.set_values());
        let others = finds.iter().filter(|(f, r)| *f != find && Status::from_code(r.status) != Status::Rejected && family(*f, r).as_ref() == Some(&fam));
        let (gone, stays, whole) = others
            .filter_map(|(f, r)| {
                // The first piece stays: other suites may hold a link to it.
                let theirs = (r.shape(), r.set_values());
                let me_first = find.to_string() == fam;
                let (a, b) = if me_first { (&mine, &theirs) } else { (&theirs, &mine) };
                let whole = split::join((&a.0, &a.1), (&b.0, &b.1))?;
                Some(if me_first { (*f, (find, rec), whole) } else { (find, (*f, r), whole) })
            })
            .next()
            .ok_or_else(|| bad(format!("No other piece of the split meets {} any more.", rec.key)))?;
        let mut a = stays.1.clone();
        let left = finds.iter().filter(|(f, r)| *f != gone && Status::from_code(r.status) != Status::Rejected && family(*f, r).as_ref() == Some(&fam)).count();
        let set: Vec<(String, String)> = whole.set.into_iter().filter(|(k, _)| k != SPLIT || left > 1).collect();
        a.set = (!set.is_empty()).then(|| set.into_iter().map(|(key, value)| Prop { key, value }).collect());
        a.moved = (whole.shape != a.read_shape()).then(|| {
            let (k, n) = shape_numbers(&whole.shape);
            std::iter::once(f64::from(k)).chain(n).collect()
        });
        let mut ops = vec![Op::Expect { node: id, version: now_v }, Op::put_cbor(stays.0, &a)?];
        for (f, e) in self.others(gone, kinds::IN, "host", "find")? {
            ops.push(Op::Unlink(e.id));
            ops.push(Op::Link(edge(kinds::IN, ("find", f), ("host", stays.0))));
        }
        for e in self.graph.edges_at(&gone, None)? {
            if !ops.iter().any(|o| matches!(o, Op::Unlink(x) if *x == e.id)) {
                ops.push(Op::Unlink(e.id));
            }
        }
        ops.push(Op::Delete { node: gone });
        self.put_edit(id, &mut ops)?;
        self.graph.apply(ops)?;
        self.review_of(id)
    }

    /// The set's revision, refused when it is not the one the person saw.
    fn at_version(&self, id: NodeRef, version: Option<u64>) -> SesResult<u64> {
        let now = self.graph.version(&id)?;
        match version {
            Some(v) if v != now => Err(SesError::Conflict(format!("Someone changed this review since you opened it (revision {now}, yours {v})."))),
            _ => Ok(now),
        }
    }

    fn put_edit(&self, id: NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
        let mut rec = self.scan_rec(id)?;
        rec.edits += 1;
        ops.push(Op::put_cbor(id, &rec)?);
        Ok(())
    }

    /// The original sheets behind a view, drawn from the PDFs kept with the
    /// project (ADR 0173): its own, and those of the same storey that were
    /// combined into it, each where the set lines it up.
    pub fn view_sheets(&self, p: &Principal, id: NodeRef, view: NodeRef) -> SesResult<Vec<crate::scan::SheetPicture>> {
        use base64::Engine;
        let project = self.scan_project(id)?;
        self.access(p, project)?;
        let tree = self.scan_tree(id)?;
        let Some((_, v, _)) = tree.iter().find(|(n, _, _)| *n == view) else {
            return Err(SesError::NotFound("That view is not in this drawing set.".into()));
        };
        if is_layout(&v.title) {
            return Ok(Vec::new());
        }
        let docs = self.pdf_files(id)?;
        let known = format!("{view} {:?} {:?}", v.size, docs.values().collect::<Vec<_>>());
        if let Some((_, had)) = self.sheets.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| *k == known) {
            return Ok(had.clone());
        }
        // Each kept PDF, its first page's place among the kept ones, and
        // among all that were read (pages are numbered on from PDF to PDF).
        let mut files: Vec<(String, Vec<u8>, u32, u32)> = Vec::new();
        let (mut kept_pages, mut all_pages) = (0, 0);
        for (name, pages) in self.scan_rec(id)?.files.unwrap_or_default() {
            if let Some(d) = docs.get(&name) {
                let bytes = self.files.bytes(p, project, *d)?;
                files.push((name, bytes, kept_pages, all_pages));
                kept_pages += pages;
            }
            all_pages += pages;
        }
        if files.is_empty() {
            return Err(SesError::NotFound("The PDF was not kept with the project, so there is no sheet to show.".into()));
        }
        let read: Vec<(&str, &[u8])> = files.iter().map(|(n, b, ..)| (n.as_str(), b.as_slice())).collect();
        let set = ses_plan_read::read_sets(&read).map_err(bad)?;
        let file_of = |x: &ses_plan_read::ViewTakeoff| files.iter().find(|f| f.0 == x.file).unwrap_or(&files[0]);
        let Some(base) = set.views.iter().find(|x| {
            let f = file_of(x);
            x.title == v.title && x.page - f.2 + f.3 == v.page && v.file.as_deref().is_none_or(|n| n.is_empty() || n.split(" + ").any(|n| n == f.0))
        }) else {
            return Err(SesError::NotFound("This view is not on the kept PDF.".into()));
        };
        // The other sheets of the storey: those joined into this view, and
        // those that still stand beside it.
        let storey = crate::scan::storey_of(&v.title);
        let others = || set.views.iter().filter(|x| !std::ptr::eq(*x, base) && x.ft_per_pt > 0.0);
        let mut same: Vec<&ses_plan_read::ViewTakeoff> = others().filter(|x| storey.is_some() && crate::scan::storey_of(&x.title) == storey).collect();
        for sheet in v.sheet.split(" + ").skip(1) {
            // Its largest plan, where the sheet has several.
            if !same.iter().any(|x| x.sheet == sheet)
                && let Some(x) = others().filter(|x| x.sheet == sheet).max_by(|a, b| (a.size[0] * a.size[1]).total_cmp(&(b.size[0] * b.size[1])))
            {
                same.push(x);
            }
        }
        let pad = 6.0;
        let mut out = Vec::new();
        for x in std::iter::once(base).chain(same) {
            if x.ft_per_pt <= 0.0 {
                continue;
            }
            // This view's box in that one's frame.
            let d = [base.offset[0] - x.offset[0], base.offset[1] - x.offset[1]];
            let want = [-pad, -pad, v.size[0] + pad, v.size[1] + pad];
            let pt = |k: usize| x.at_pt[k % 2] + (want[k] + d[k % 2]) / x.ft_per_pt;
            let part = [pt(0), pt(1), pt(2), pt(3)];
            let f = file_of(x);
            let png = ses_plan_read::picture::page_png(&f.1, x.page - f.2, part, 150.0).map_err(bad)?;
            out.push(crate::scan::SheetPicture { name: format!("{} {}", x.sheet, x.title).trim().to_string(), at: want, src: format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)) });
        }
        let mut kept = self.sheets.lock().unwrap_or_else(|e| e.into_inner());
        kept.insert(0, (known, out.clone()));
        kept.truncate(6);
        Ok(out)
    }

    /// The structural sheets: foundation, floor and roof framing, schedules
    /// (ADR 0052, 0171), drawn from what the takeoff built. `more` also
    /// draws, faintly, what a person could still show on each.
    pub fn scan_sheets(&self, p: &Principal, id: NodeRef, more: bool) -> SesResult<Vec<crate::scan::SheetSvg>> {
        use crate::scan::{OnSheet, SheetPiece, holds, plan};
        let mut dto = self.get_scan(p, id)?;
        let review = self.review_of(id)?.review;
        crate::scan::settle(&mut dto.views, &review);
        let name = self.scan_rec(id)?.name;
        // Drawn in the style a profile learnt, when there is one (ADR 0059).
        let style = self.sheet_style(id)?;
        let pens = style.as_ref().map(crate::learn::pen_css).unwrap_or_default();
        let drawn = self.drawn(p, id)?;
        let checks: BTreeMap<&ThingId, &Vec<ses_ports::MemberCheck>> = drawn.checks.iter().filter_map(|(f, c)| Some((drawn.things.get(f)?, c))).collect();
        let piece = |s: &holds::Shown, on: OnSheet| {
            let t = drawn.model.get(&s.id);
            let check = checks.get(&s.id).map(|c| crate::scan::sheets::check_words(c)).unwrap_or_default();
            SheetPiece { id: s.id.to_string(), name: t.map(|t| t.name.clone()).unwrap_or_default(), why: holds::because(&drawn.model, s), check, on }
        };
        Ok(crate::scan::sheets::structural_sheets(&name, &dto.views, &review, &dto.facts, &drawn, more)
            .into_iter()
            .map(|crate::scan::sheets::Drawing { page: mut pg, about }| {
                if let Some(s) = &style {
                    crate::learn::restyle(&mut pg, s);
                }
                let mut svg = crate::page::svg::page_svg(&pg, None);
                if !pens.is_empty() {
                    svg = svg.replacen("</style>", &format!("{pens}</style>"), 1);
                }
                let mut out = crate::scan::SheetSvg { number: pg.number.clone(), title: pg.title.clone(), svg, key: String::new(), pieces: Vec::new(), missing: drawn.missing.len() };
                if let Some(sheet) = about {
                    out.key = sheet.about.key();
                    out.pieces = sheet.shown.iter().map(|s| piece(s, if s.why == holds::Why::Asked { OnSheet::Shown } else { OnSheet::Rule })).collect();
                    let traces = drawn.picks.get(&out.key).map(|k| k.trace.as_slice()).unwrap_or_default();
                    out.pieces.extend(traces.iter().map(|t| SheetPiece { id: plan::trace_name(t), name: "Architect's linework".into(), why: "You asked for it.".into(), check: String::new(), on: OnSheet::Shown }));
                    out.pieces.extend(sheet.hidden.iter().map(|s| piece(s, OnSheet::Hidden)));
                }
                out
            })
            .collect())
    }

    /// Show or hide one thing on one sheet, or put it back to what the rule
    /// says (ADR 0171). Each pick is its own edge, so two people picking at
    /// once both keep theirs.
    pub fn pick_on_sheet(&self, p: &Principal, id: NodeRef, pick: &crate::scan::SheetPick) -> SesResult<()> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let known = match pick.sheet.split_once(':') {
            None => matches!(pick.sheet.as_str(), "foundation" | "roof"),
            Some((k, f)) => k == "floor" && f.parse::<NodeRef>().is_ok(),
        };
        if !known {
            return Err(bad("There is no sheet by that name."));
        }
        let trace = crate::scan::plan::trace_of(&pick.piece);
        let (role, node) = match trace {
            Some(t) => {
                if !self.scan_tree(id)?.iter().any(|(v, _, _)| *v == t.view) {
                    return Err(bad("That plan is not in this drawing set."));
                }
                ("view", t.view)
            }
            None => ("piece", self.built_piece(p, id, &pick.piece)?),
        };
        let part = crate::scan::model::drawn_id(&pick.piece).1.then_some("header");
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&id, Some(kinds::PICK))?
            .into_iter()
            .filter(|e| e.role(role) == Some(node) && e.attr("sheet") == Some(pick.sheet.as_str()) && e.attr("part") == part && (trace.is_none() || e.attr("piece") == Some(pick.piece.as_str())))
            .map(|e| Op::Unlink(e.id))
            .collect();
        // Linework is only ever shown: hiding it puts it back.
        if let Some(show) = pick.show.filter(|s| *s || trace.is_none()) {
            let mut e = edge(kinds::PICK, ("scan", id), (role, node)).attr("sheet", pick.sheet.clone()).attr("show", show.to_string());
            if trace.is_some() {
                e = e.attr("piece", pick.piece.clone());
            }
            if let Some(part) = part {
                e = e.attr("part", part);
            }
            ops.push(Op::Link(e));
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(())
    }

    /// The drawn thing a piece named on a sheet is; a header's is its
    /// opening.
    fn built_piece(&self, p: &Principal, id: NodeRef, piece: &str) -> SesResult<NodeRef> {
        let no = || bad("That is not a piece of what these sheets are drawn from.");
        let saved = self.system().load(p, self.scan_project(id)?)?;
        let root = self.old_copy(id, &saved.model)?.or_else(|| Self::model_id(&saved)).ok_or_else(no)?;
        let (node, _) = Self::piece_in(&saved.model, piece).ok_or_else(no)?;
        if !saved.model.within(&ThingId::new(node.to_string()), &root) {
            return Err(no());
        }
        Ok(node)
    }

    /// The analysis sheet that sizes a piece, and the sizes it offers.
    fn sizing(&self, p: &Principal, id: NodeRef, piece: &str) -> SesResult<(ses_ports::MemberCheck, ses_ports::Sizes)> {
        let thing = self.built_piece(p, id, piece)?;
        let drawn = self.drawn(p, id)?;
        let find = drawn.things.iter().find(|(_, t)| t.as_str() == piece).map(|(f, _)| *f);
        let checks = match find.and_then(|f| drawn.checks.get(&f)) {
            Some(c) => c.clone(),
            None => self.members.checks(thing)?,
        };
        if checks.is_empty() {
            return Err(bad("No analysis sheet sizes this piece yet. Press Run member checks first."));
        }
        for c in checks {
            if let Some(s) = self.members.sizes(p, c.sheet)? {
                return Ok((c, s));
            }
        }
        Err(bad("The analysis sheet of this piece has no one size to change. Change it on that sheet."))
    }

    /// The sizes a piece on a sheet can be (ADR 0175).
    pub fn piece_sizes(&self, p: &Principal, id: NodeRef, piece: &str) -> SesResult<crate::scan::PieceSizes> {
        self.access(p, self.scan_project(id)?)?;
        let (check, s) = self.sizing(p, id, piece)?;
        let drawn = self.drawn(p, id)?;
        let pieces = drawn.checks.values().filter(|c| c.iter().any(|c| c.sheet == check.sheet)).count();
        let sizes = s.choices.into_iter().map(|c| crate::scan::PieceSize { size: c.size, ratio: c.ratio, governs: c.governs, works: c.passes }).collect();
        Ok(crate::scan::PieceSizes { sheet: s.title, pieces, now: s.now, follows: s.follows, stale: check.stale, sizes })
    }

    /// Change a piece's size on the sheet: it is changed on its analysis
    /// sheet, which every drawing of it reads (ADR 0175).
    pub fn resize_piece(&self, p: &Principal, id: NodeRef, body: &crate::scan::PieceResize) -> SesResult<()> {
        self.edit_access(p, self.scan_project(id)?)?;
        let (check, _) = self.sizing(p, id, &body.piece)?;
        let stale = |s: &Self| -> SesResult<std::collections::BTreeSet<NodeRef>> { Ok(s.drawn(p, id)?.checks.values().flatten().filter(|c| c.stale).map(|c| c.sheet).collect()) };
        let before = stale(self)?;
        self.members.resize(p, check.sheet, body.size.as_deref())?;
        // What it passes its load to runs again: the pad under a post.
        for sheet in stale(self)?.difference(&before) {
            self.members.refresh(p, *sheet)?;
        }
        Ok(())
    }

    /// What people picked on this set's sheets, by the sheet's key.
    fn picks(&self, id: NodeRef, model: &ses_system::Model) -> SesResult<BTreeMap<String, crate::scan::holds::Pick>> {
        let mut out: BTreeMap<String, crate::scan::holds::Pick> = BTreeMap::new();
        for e in self.graph.edges_at(&id, Some(kinds::PICK))? {
            let Some(sheet) = e.attr("sheet") else { continue };
            let p = out.entry(sheet.to_string()).or_default();
            if let Some(t) = e.attr("piece").and_then(crate::scan::plan::trace_of) {
                p.trace.push(t);
            } else if let Some(n) = e.role("piece") {
                let t = ThingId::new(n.to_string());
                // One of a piece that is only in the other copy.
                if model.get(&t).is_none() {
                    continue;
                }
                let t = if e.attr("part") == Some("header") { crate::scan::model::header_id(&t) } else { t };
                if e.attr("show") == Some("true") { p.show.insert(t) } else { p.hide.insert(t) };
            }
        }
        Ok(out)
    }

    /// Start an analysis sheet for each beam mark, post size and footing
    /// mark that has none, on what the drawing puts on them (ADR 0158,
    /// 0164), and run again the ones the drawing has moved past.
    pub fn start_member_checks(&self, p: &Principal, id: NodeRef) -> SesResult<Vec<String>> {
        use ses_ports::Marked;
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let mut views = self.get_scan(p, id)?.views;
        crate::scan::settle(&mut views, &self.review_of(id)?.review);
        let drawn = self.drawn(p, id)?;
        let copy = self.old_copy(id, &self.system().load(p, project)?.model)?.is_some();
        let sub = &drawn.model;
        let t = crate::scan::takedown::Takedown::new(sub, &drawn.solved);

        #[derive(Default)]
        struct Group {
            finds: Vec<NodeRef>,
            things: Vec<NodeRef>,
            /// The same, as the sheets name them.
            ids: Vec<ThingId>,
            pad: bool,
            props: BTreeMap<String, String>,
        }
        // Beams first, then the posts under them, then the footings: each
        // reads what the ones before it settled on.
        let mut groups: BTreeMap<(u8, String), Group> = BTreeMap::new();
        let mut seen = std::collections::BTreeSet::new();
        for f in views.iter().flat_map(|v| &v.finds) {
            let header = !copy && crate::scan::place::over_opening(&f.proposed);
            let mut things: Vec<(NodeRef, ThingId)> = Vec::new();
            for n in if copy { f.made.iter().filter_map(|t| t.parse().ok()).collect() } else { self.drawn_from(f.id)? } {
                let t = ThingId::new(n.to_string());
                let t = if header { crate::scan::model::header_id(&t) } else { t };
                if sub.get(&t).is_some() {
                    things.push((n, t));
                }
            }
            let key = if f.proposed.starts_with("member/beam") {
                f.prop("mark").map(|m| (0, m.to_string()))
            } else if f.proposed.starts_with("member/column") {
                f.prop("size").map(|m| (1, m.to_string()))
            } else if f.proposed == "support/footing" {
                f.prop("mark").map(|m| (2, m.to_string()))
            } else {
                None
            };
            things.retain(|t| key.is_some() && seen.insert(t.1.clone()));
            let Some(key) = key.filter(|_| !things.is_empty()) else { continue };
            let g = groups.entry(key).or_default();
            g.finds.push(f.id);
            for (n, t) in things {
                g.things.push(n);
                g.ids.push(t);
            }
            g.pad |= matches!(f.shape, crate::scan::FindShape::Rect { .. });
            if g.props.is_empty() {
                g.props = f.props.iter().cloned().collect();
            }
        }
        if groups.is_empty() {
            return Err(bad("Nothing drawn from this set has a mark yet: check the beams, posts and footings on its plans and press Done."));
        }

        let mut out = Vec::new();
        let (mut started, mut again) = (Vec::new(), Vec::new());
        for ((order, mark), g) in &groups {
            // One that had no loads may have them now (the criteria say what a
            // roof weighs since).
            let sheets: BTreeMap<NodeRef, bool> = g.finds.iter().filter_map(|f| drawn.checks.get(f)).flatten().map(|c| (c.sheet, c.stale || c.not_ready.is_some())).collect();
            if !sheets.is_empty() {
                for (sheet, _) in sheets.iter().filter(|s| *s.1 || *order > 0) {
                    self.members.refresh(p, *sheet)?;
                }
                if sheets.values().any(|s| *s) {
                    again.push(mark.clone());
                }
                continue;
            }
            let ids = &g.ids;
            let num = |k: &str| g.props.get(k).and_then(|v| v.parse::<f64>().ok());
            let members = match order {
                0 => {
                    let header = |i: &&ThingId| sub.get(i).is_some_and(|t| t.kind.as_str().contains("header"));
                    let on_posts = ids.iter().all(|i| t.on_posts(i));
                    // A header fits its wall, a porch beam its post.
                    let wall = ids.iter().filter(header).filter_map(|i| Some(sub.get(i)?.body.sizes()[2].to_in_f64())).reduce(f64::min);
                    Marked::Beams { mark: mark.clone(), things: g.things.clone(), clear: ids.iter().any(|i| header(&i)), on_posts, fits_in: wall.or(on_posts.then_some(5.5)) }
                }
                1 => Marked::Posts { name: mark.clone(), size: Some(mark.clone()), things: g.things.clone() },
                _ => Marked::Footings { mark: mark.clone(), things: g.things.clone(), pad: g.pad, flows: true, width_in: num("width_in"), depth_in: num("depth_in"), bars: g.props.get("reinforcement").cloned().unwrap_or_default() },
            };
            match self.members.start(p, project, &members) {
                Ok(_) => started.push(mark.clone()),
                Err(SesError::Invalid(why)) => out.push(format!("{mark} has no sheet: {why}")),
                Err(e) => return Err(e),
            }
        }
        let mut said = Vec::new();
        if !started.is_empty() {
            said.push(format!("Started a sheet for each of {}, with the dead, live and snow areas the drawing puts on them. The schedules take their sizes from there.", started.join(", ")));
        }
        if !again.is_empty() {
            said.push(format!("Ran again on the drawing as it is now: {}.", again.join(", ")));
        }
        if said.is_empty() && out.is_empty() {
            said.push("Every mark has its sheet, and each is up to date.".into());
        }
        said.append(&mut out);
        // What the drawing cannot settle, said each time.
        said.push("Add by hand where they apply: drifting, sliding and unbalanced snow, and wind uplift.".into());
        for (bay, holds) in t.passes_over() {
            said.push(format!("{bay} crosses {} supports ({}) and is taken as bearing on each. If those trusses clear-span between the outer two, the outer two carry more.", holds.len(), holds.join(", ")));
        }
        for ((_, mark), g) in groups.iter().filter(|((o, _), _)| *o == 0) {
            let on: std::collections::BTreeSet<String> = g.ids.iter().flat_map(|i| t.trusses_on(i)).collect();
            if !on.is_empty() {
                said.push(format!("On {mark}: {}. Add the reaction from the truss maker.", on.into_iter().collect::<Vec<_>>().join(", ")));
            }
            let bare = g.ids.iter().filter(|i| t.beam(i).is_some_and(|c| c.strips.iter().all(|s| s.surface == crate::scan::takedown::WALL))).count();
            if bare > 0 {
                said.push(format!("{bare} of the {} members marked {mark} have no trusses or joists drawn on them.", g.things.len()));
            }
        }
        Ok(said)
    }

    /// Every find of a set.
    pub(super) fn finds_of(&self, id: NodeRef) -> SesResult<Vec<NodeRef>> {
        Ok(self.scan_tree(id)?.into_iter().flat_map(|(_, _, finds)| finds).map(|(f, _)| f).collect())
    }

    /// The copy an earlier version built of this set, beside the drawn model.
    pub(super) fn old_copy(&self, id: NodeRef, model: &ses_system::Model) -> SesResult<Option<ThingId>> {
        Ok(self.others(id, kinds::BUILT, "scan", "thing")?.into_iter().map(|(t, _)| ThingId::new(t.to_string())).find(|t| model.get(t).is_some()))
    }

    /// What the structural sheets of this set are drawn from: the 3D model
    /// (ADR 0192). A set whose earlier built copy has not been brought into
    /// the model is drawn from that, until it is.
    fn drawn(&self, p: &Principal, id: NodeRef) -> SesResult<crate::scan::sheets::Drawn> {
        let project = self.scan_project(id)?;
        let saved = self.system().load(p, project)?;
        match self.old_copy(id, &saved.model)? {
            Some(root) => self.drawn_from_copy(project, id, &saved, &root),
            None => self.drawn_from_model(p, project, id, &saved),
        }
    }

    pub(super) fn drawn_from_model(&self, p: &Principal, project: NodeRef, id: NodeRef, saved: &ses_system_store::Saved) -> SesResult<crate::scan::sheets::Drawn> {
        use crate::scan::model::{HEADER, SAID, header_id};
        use crate::scan::place::over_opening;
        let none = || SesError::NotFound(format!("\"{}\" is not drawn in the 3D model yet, and the structural sheets are drawn from that. Check its finds and press Done.", self.scan_rec(id).map(|r| r.name).unwrap_or_default()));
        let root = Self::model_id(saved).ok_or_else(none)?;
        let sub = crate::drawn::sub_model(&saved.model, &root);
        let at = ses_system::solve(&sub, &self.kind_library());
        let verified = self.verified_in(project, &sub)?;
        let (model, solved) = super::takedown::for_sheets(self.graph.as_ref(), project, &sub, &at)?;
        let mut out = crate::scan::sheets::Drawn { picks: self.picks(id, &saved.model)?, ..crate::scan::sheets::Drawn::of(model, solved) };
        out.unchecked = sub.things.iter().filter(|t| t.props.get(super::propose::PROPOSED).is_some_and(|s| s == "unchecked") && !verified.contains_key(&t.id)).flat_map(|t| [t.id.clone(), header_id(&t.id)]).collect();
        let review = self.review_of(id)?.review;
        let gone: std::collections::BTreeSet<NodeRef> = review.finds.iter().filter(|f| f.status == Status::Rejected).map(|f| f.id).collect();
        let put = |out: &mut crate::scan::sheets::Drawn, key: NodeRef, tid: ThingId, node: NodeRef| -> SesResult<bool> {
            let Some(props) = out.model.get(&tid).map(|t| t.props.clone()) else { return Ok(false) };
            out.made.entry(key).or_default().push(props);
            out.things.entry(key).or_insert(tid);
            if let std::collections::btree_map::Entry::Vacant(e) = out.checks.entry(key) {
                let checks = self.checks_drawn(&verified, node)?;
                if !checks.is_empty() {
                    e.insert(checks);
                }
            }
            Ok(true)
        };
        let mut any = false;
        let mut views = self.get_scan(p, id)?.views;
        crate::scan::settle(&mut views, &review);
        for f in views.iter().flat_map(|v| &v.finds).filter(|f| !gone.contains(&f.id)) {
            let mut there = false;
            for node in self.drawn_from(f.id)? {
                let t = ThingId::new(node.to_string());
                there |= put(&mut out, f.id, if over_opening(&f.proposed) { header_id(&t) } else { t }, node)?;
            }
            any |= there;
            // A floor's outline may stand for its level, and a stair is drawn
            // on its own sheet from what was read.
            if !there && !crate::scan::is_diaphragm(&f.proposed) && !f.proposed.contains("stringer") {
                out.missing.push(f.key.clone());
            }
        }
        if !any {
            return Err(none());
        }
        // What was drawn by hand.
        let told: std::collections::BTreeSet<ThingId> = sub.things.iter().flat_map(|t| [(SAID, t.id.clone()), (HEADER, header_id(&t.id))].into_iter().filter(|(k, _)| t.props.contains_key(*k)).map(|x| x.1).collect::<Vec<_>>()).collect();
        let by_hand: Vec<ThingId> = out.model.things.iter().filter(|t| crate::scan::holds::is_single(t) && !told.contains(&t.id)).map(|t| t.id.clone()).collect();
        for tid in by_hand {
            let (drawn, header) = crate::scan::model::drawn_id(tid.as_str());
            let Ok(node) = drawn.parse::<NodeRef>() else { continue };
            // An opening and its header are one node: a header's is told
            // apart by a number no node has.
            let key = if header { NodeRef { id: !node.id, ..node } } else { node };
            if put(&mut out, key, tid, node)? {
                out.own.push(key);
            }
        }
        // Where each plan of the set lies.
        for t in sub.things.iter().filter(|t| t.kind.as_str() == crate::drawn::LEVEL) {
            let Some((scan, rest)) = t.props.get(super::propose::UNDERLAY).and_then(|u| u.split_once('|')) else { continue };
            let Some((under, shift)) = rest.split_once('|').filter(|_| scan == id.to_string()) else { continue };
            let shift: Vec<f64> = shift.split(',').filter_map(|v| v.parse().ok()).collect();
            if let [x, y] = shift[..] {
                out.frame = Some([x / 12.0, y / 12.0]);
            }
            let slab = out.model.things.iter().find(|f| crate::scan::takedown::is_floor(f) && !f.props.contains_key(crate::scan::PIECE_OF) && (f.id == t.id || sub.get(&f.id).and_then(|s| s.place.as_ref()).is_some_and(|p| p.on == t.id))).map(|f| f.id.clone());
            for v in under.split(',').filter_map(|v| v.parse::<NodeRef>().ok()) {
                let Some(floor) = &slab else { continue };
                out.lies_on.insert(v, floor.clone());
                for f in views.iter().filter(|x| x.id == v).flat_map(|x| &x.finds).filter(|f| crate::scan::is_diaphragm(&f.proposed)) {
                    out.things.entry(f.id).or_insert_with(|| floor.clone());
                }
            }
        }
        Ok(out)
    }

    /// The sheets of the older copy. A split bay's other pieces are the
    /// things with the same mark from the same sheet.
    fn drawn_from_copy(&self, project: NodeRef, id: NodeRef, saved: &ses_system_store::Saved, root: &ThingId) -> SesResult<crate::scan::sheets::Drawn> {
        let lib = ses_system::load(self.graph.as_ref()).ok().filter(|l| !l.kinds.is_empty()).or_else(|| ses_system::builtin().ok()).unwrap_or_else(|| ses_system::Library::new(Vec::new()));
        let model = crate::drawn::sub_model(&saved.model, root);
        let solved = ses_system::solve(&model, &lib);
        let mut drawn = crate::scan::sheets::Drawn { picks: self.picks(id, &saved.model)?, ..crate::scan::sheets::Drawn::of(model, solved) };
        let verified = match Self::model_id(saved) {
            Some(m) => self.verified_in(project, &crate::drawn::sub_model(&saved.model, &m))?,
            None => BTreeMap::new(),
        };
        for (_, _, finds) in self.scan_tree(id)? {
            for (f, _) in finds {
                let Some((t, _)) = self.others(f, kinds::MADE, "find", "thing")?.into_iter().next() else { continue };
                let tid = ThingId::new(t.to_string());
                let Some(first) = saved.model.get(&tid).filter(|x| saved.model.within(&x.id, root)) else { continue };
                let all = split_pieces(&saved.model, root, first).into_iter().map(|x| x.props.clone()).collect();
                let checks = self.checks_of_find(f, &verified, t)?;
                if !checks.is_empty() {
                    drawn.checks.insert(f, checks);
                }
                drawn.made.insert(f, all);
                drawn.things.insert(f, tid);
            }
        }
        Ok(drawn)
    }

    /// The takeoff this set built, as nested nodes for the drafting window.
    pub fn scan_scene(&self, p: &Principal, id: NodeRef) -> SesResult<ses_view::Scene> {
        let project = self.scan_project(id)?;
        self.access(p, project)?;
        let rec = self.scan_rec(id)?;
        let Some((built, _)) = self.others(id, kinds::BUILT, "scan", "thing")?.into_iter().next() else {
            return Err(SesError::NotFound(format!("\"{}\" has not been built yet: check its finds and press Build on the review screen.", rec.name)));
        };
        let saved = self.system().load(p, project)?;
        let root = ThingId::new(built.to_string());
        if saved.model.index(&root).is_none() {
            return Err(SesError::NotFound("The takeoff this set built is no longer in the project.".into()));
        }
        let lib = ses_system::load(self.graph.as_ref()).ok().filter(|l| !l.kinds.is_empty()).or_else(|| ses_system::builtin().ok()).unwrap_or_else(|| ses_system::Library::new(Vec::new()));
        Ok(crate::scene::from_things(&rec.name, &saved.model, &root, &lib))
    }

    pub fn delete_scan(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let mut nodes = Vec::new();
        for (v, _, finds) in self.scan_tree(id)? {
            nodes.extend(finds.into_iter().map(|(f, _)| f));
            nodes.push(v);
        }
        nodes.extend(self.learn_nodes(id)?);
        nodes.extend(self.scan_notes(id)?.into_iter().map(|(n, _, _)| n));
        nodes.push(id);
        // The things it built stay: they are the project's now.
        let mut ops = Vec::new();
        let mut gone = std::collections::BTreeSet::new();
        for n in &nodes {
            for e in self.graph.edges_at(n, None)? {
                if gone.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
        }
        ops.extend(nodes.into_iter().map(|node| Op::Delete { node }));
        self.graph.apply(ops)?;
        Ok(())
    }
}
