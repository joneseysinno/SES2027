//! A takeoff: everything structural read off a drawing set, each item a
//! **find** with the kind the reader thinks it is, how sure it is and why
//! (ADR 0051). Nothing here is the building. A person checks each find (or
//! changes its kind) and only then are things made from them.
//!
//! What is found, per plan view:
//!
//! | find | kind proposed | from |
//! |---|---|---|
//! | the view's outline | `floor`, `roof` or `foundation` (by title) | the outer faces of the exterior walls |
//! | a wall | `wall`, or `support/stem-wall` on a foundation plan or with a footing under it | paired wall lines |
//! | an opening in a wall | `filler/door`, `filler/window`, `void/opening` | a door or window drawn in a gap, glazing lines, or a bare gap on a scan |
//! | a continuous footing | `support/footing` (form continuous) | footing lines (FOOTING layer, or dashed lines on a scan) on both sides of a wall |
//! | a pad | `support/footing` (form spread) | a small closed square off the walls |
//! | a stair | `void/opening` in the floor | runs of treads |
//!
//! The span of the floor (the way the joists run) is read from joist lines
//! or, on a scan, from the dashed lines inside the outline.
//!
//! Kinds are library paths (`crates/ses-system/kinds/building.kind`), so a
//! person may change a find to any kind the library offers.

use serde::Serialize;

use crate::pdf::Sheet;
use crate::plan::{Layers, OpeningKind, PlanView, PlanWall, Rect};
use crate::raster::{DASHED, MARK, SOLID, ScanInfo};

/// Where a view's lines came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A CAD export: exact lines with layers.
    Cad,
    /// A picture, turned back into lines.
    Scan,
}

impl Source {
    pub fn id(self) -> &'static str {
        match self {
            Source::Cad => "cad",
            Source::Scan => "scan",
        }
    }
}

/// The shape of a find, in ft from the view's south-west corner, north up.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Shape {
    /// A centerline and a width across it (a wall, a footing, an opening).
    Line { a: [f64; 2], b: [f64; 2], width: f64 },
    /// An area (an outline, a pad, a stair).
    Rect { x0: f64, y0: f64, x1: f64, y1: f64 },
}

/// One thing the reader thinks it saw.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Find {
    /// Unique in its view: `D`, `W3`, `W3.O1`, `F2`, `P1`, `S1`.
    pub key: String,
    /// A library kind path.
    pub kind: String,
    /// 0 to 1.
    pub confidence: f64,
    /// In words, for the person checking it.
    pub why: String,
    pub shape: Shape,
    /// The find it sits in or on (an opening's wall, a footing's wall, a
    /// stair's floor).
    pub host: Option<String>,
    /// Numbers read with it (`thickness_in`, `width_in`, `form`, `span`).
    pub props: Vec<(String, String)>,
}

impl Find {
    pub fn prop(&self, key: &str) -> Option<&str> {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// One plan view's takeoff.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ViewTakeoff {
    /// "S-1", or "Page 6".
    pub sheet: String,
    pub page: u32,
    pub title: String,
    pub scale_text: String,
    pub source: Source,
    /// The view's size, ft (its outline's width and height).
    pub size: [f64; 2],
    pub finds: Vec<Find>,
    /// The drawing's lines near the view, ft, for the picture a person
    /// checks the finds against: `[ax, ay, bx, by]`.
    pub lines: Vec<[f32; 4]>,
    pub notes: Vec<String>,
    /// Where this view's south-west corner sits in the set's frame (the
    /// lowest plan's), ft: plans of one building are drawn apart on the
    /// sheets, and their walls line up once shifted by this.
    pub offset: [f64; 2],
    /// The PDF it came from, when a set is read from several
    /// ([`read_sets`]); empty for one.
    pub file: String,
    /// Words on the plan that say what something is built of ("2x12 DF #2
    /// @ 16"OC", "ICF WALL"), where they sit, ft (ADR 0082).
    pub labels: Vec<crate::notes::Label>,
    /// The view's south-west corner on its page, points from the page's own
    /// bottom left corner, and how many feet a point is: where the original
    /// sheet goes behind the finds (ADR 0173).
    pub at_pt: [f64; 2],
    pub ft_per_pt: f64,
}

/// A whole set: its plan views, lined up, and what the elevations,
/// sections and notes say.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SetTakeoff {
    pub views: Vec<ViewTakeoff>,
    pub facts: crate::facts::SetFacts,
    /// Every numbered general note of every sheet (ADR 0082).
    pub notes: Vec<crate::notes::Note>,
    /// Every schedule of every sheet (ADR 0158).
    pub schedules: Vec<crate::structural::Schedule>,
}

impl ViewTakeoff {
    /// Which storey the view shows, from its title: 0 foundation or
    /// basement, 1 main or first, 2 second or upper, 3 roof; `None` when
    /// the title does not say.
    pub fn storey(&self) -> Option<u8> {
        storey_of(&self.title)
    }
}

pub fn storey_of(title: &str) -> Option<u8> {
    let t = title.to_ascii_uppercase();
    // A structural framing plan draws the framing of a floor (or the roof)
    // over the walls it bears on, so its walls are the storey below: the
    // second floor framing plan shows the main floor's walls, the roof (or
    // loft) framing plan the top storey's (taken as the second).
    if t.contains("FRAMING") && !t.contains("FOUNDATION") {
        return if t.contains("ROOF") || t.contains("LOFT") || t.contains("CEILING") {
            Some(2)
        } else if t.contains("SECOND") || t.contains("UPPER") || t.contains("2ND") {
            Some(1)
        } else if t.contains("MAIN") || t.contains("FIRST") || t.contains("1ST") || t.contains("GROUND") || t.contains("FLOOR") {
            Some(0)
        } else {
            None
        };
    }
    if t.contains("ROOF") {
        Some(3)
    } else if t.contains("FOUNDATION") || t.contains("BASEMENT") || t.contains("LOWER") {
        Some(0)
    } else if t.contains("SECOND") || t.contains("UPPER") || t.contains("2ND") || t.contains("LOFT") {
        Some(2)
    } else if t.contains("MAIN") || t.contains("FIRST") || t.contains("1ST") || t.contains("GROUND") {
        Some(1)
    } else {
        None
    }
}

/// Views that are drawn for trades, not structure.
fn skipped(title: &str) -> bool {
    let t = title.to_ascii_uppercase();
    // Details and sections drawn in plan ("TYPICAL CORNER REINFORCING (PLAN
    // VIEW)") are not plans of the building either.
    ["ELECTRICAL", "PLUMBING", "MECHANICAL", "LIGHTING", "FURNITURE", "SITE", "DETAIL", "TYPICAL", "PLAN VIEW", "SECTION"].iter().any(|w| t.contains(w))
}

const FOOTING_LAYERS: &[&str] = &["FOOTING", "FOOTINGS", "FTG", "S-FTNG", "S-FOOT", "S-FNDN-FTG"];
const FOUNDATION_LAYERS: &[&str] = &["FOUNDATION", "FOUNDATIONS", "FNDN", "S-FNDN", "A-WALL-CONC"];
/// Appliances and cabinets are square too; they are not posts or pads.
const FIXTURE_WORDS: &[&str] = &["FIXT", "FURN", "APPL", "EQPM", "CASE", "CABI"];
const JOIST_LAYERS: &[&str] = &["JOIST", "JOISTS", "S-JOIS", "S-FRAM-JOIS", "TRUSS", "TRUSSES", "RAFTER", "RAFTERS"];

/// The takeoff of a whole PDF (every page, CAD or scanned).
pub fn read_takeoff(bytes: &[u8]) -> Result<Vec<ViewTakeoff>, String> {
    let pages = crate::raster::read_all_any(bytes)?;
    let mut out = Vec::new();
    let mut problems = Vec::new();
    for (sheet, scan) in &pages {
        out.extend(sheet_takeoff(sheet, scan.as_ref()));
        if let Some(s) = scan
            && s.notes.iter().any(|n| n.contains("cannot read"))
        {
            problems.extend(s.notes.clone());
        }
    }
    if out.is_empty() && !problems.is_empty() {
        return Err(problems.join(" "));
    }
    Ok(out)
}

/// The takeoff of a whole set: plan views lined up over each other, and
/// the set's levels, pitches and framing notes.
pub fn read_set(bytes: &[u8]) -> Result<SetTakeoff, String> {
    let pages = crate::raster::read_all_any(bytes)?;
    let files = vec![String::new(); pages.len()];
    set_of(pages, &files)
}

/// The takeoff of several PDFs read as one set: an architect's plans, the
/// elevations in another file, a structural set. Every page of every file
/// is read together, so plans in one file line up with plans in another,
/// and the levels, pitches and elevations in one give heads and sills to
/// the openings on the plans of another. Pages are numbered on through the
/// files in the order given; each view names its file.
pub fn read_sets(files: &[(&str, &[u8])]) -> Result<SetTakeoff, String> {
    let mut pages = Vec::new();
    let mut names = Vec::new();
    for (name, bytes) in files {
        let at = pages.len() as u32;
        let read = crate::raster::read_all_any(bytes).map_err(|e| format!("{name}: {e}"))?;
        for (mut sheet, scan) in read {
            sheet.page += at;
            pages.push((sheet, scan));
            names.push(name.to_string());
        }
    }
    set_of(pages, &names)
}

fn set_of(pages: Vec<(Sheet, Option<ScanInfo>)>, files: &[String]) -> Result<SetTakeoff, String> {
    let mut views = Vec::new();
    let mut problems = Vec::new();
    for ((sheet, scan), file) in pages.iter().zip(files) {
        let mut read = sheet_takeoff(sheet, scan.as_ref());
        if read.is_empty() {
            read.extend(framed_view(sheet));
        }
        views.extend(read.into_iter().map(|mut v| {
            v.file = file.clone();
            v
        }));
        if let Some(s) = scan
            && s.notes.iter().any(|n| n.contains("cannot read"))
        {
            problems.extend(s.notes.clone());
        }
    }
    if views.is_empty() && !problems.is_empty() {
        return Err(problems.join(" "));
    }
    // No titled plan anywhere: the titles may be drawn as lines (text
    // exported as geometry). Keep every cluster of walls, untitled.
    if views.is_empty() {
        for ((sheet, scan), file) in pages.iter().zip(files) {
            views.extend(sheet_views(sheet, scan.as_ref(), true).into_iter().map(|mut v| {
                v.file = file.clone();
                if v.title.is_empty() || v.title == "Plan" {
                    v.title = format!("Plan on {}", v.sheet);
                }
                v.notes.push("No plan title was found on this sheet (its text may be drawn as lines), so this group of walls is kept as a plan. Reject it if it is an elevation or a detail.".into());
                v
            }));
        }
    }
    if views.is_empty() {
        return Err(no_plans_why(&pages));
    }
    let sheets: Vec<Sheet> = pages.into_iter().map(|(s, _)| s).collect();
    let mut facts = crate::facts::set_facts(&sheets);
    line_up(&mut views);
    let elevs: Vec<crate::elevation::Elevation> = sheets.iter().flat_map(crate::elevation::elevations).collect();
    let mut floors: Vec<f64> = facts.levels.iter().filter(|l| l.name.contains("FINISH FLOOR") || l.name == "F.F.").map(|l| l.elev_ft).collect();
    floors.dedup_by(|a, b| (*a - *b).abs() < 0.1);
    facts.north_deg = heads_from_elevations(&mut views, &elevs, &floors).unwrap_or(0);
    facts.roofs = crate::facts::roofs_seen(&elevs);
    let schedules: Vec<_> = sheets.iter().flat_map(crate::structural::schedules).collect();
    crate::structural::apply_schedules(&mut views, &schedules);
    let notes = sheets.iter().flat_map(crate::notes::general_notes).collect();
    Ok(SetTakeoff { views, facts, notes, schedules })
}

/// A picture whose building was boxed but whose walls could not be read: the
/// box as a plan with nothing found, to draw over (ADR 0178).
fn framed_view(sheet: &Sheet) -> Option<ViewTakeoff> {
    let pts: Vec<[f64; 2]> = sheet.strokes.iter().filter(|s| s.layer == crate::raster::FRAME).flat_map(|s| s.pieces.iter().flatten().copied()).collect();
    let low = |k: usize| pts.iter().map(|p| p[k]).reduce(f64::min);
    let high = |k: usize| pts.iter().map(|p| p[k]).reduce(f64::max);
    let (x0, y0, x1, y1) = (low(0)?, low(1)?, high(0)?, high(1)?);
    let k = 1.0 / 18.0;
    let title = sheet.texts.iter().map(|t| t.text.trim()).find(|t| t.contains("PLAN")).unwrap_or("Plan").to_string();
    Some(ViewTakeoff {
        sheet: format!("Page {}", sheet.page),
        page: sheet.page,
        title,
        scale_text: String::new(),
        source: Source::Scan,
        size: [(x1 - x0) * k, (y1 - y0) * k],
        finds: Vec::new(),
        lines: Vec::new(),
        notes: vec!["No walls could be read from this picture. It lies behind the plan to draw over: use the Add tools.".into()],
        offset: [0.0; 2],
        file: String::new(),
        labels: Vec::new(),
        at_pt: [x0, y0],
        ft_per_pt: k,
    })
}

/// Is a door swing drawn at the opening from `p0` to `p1`, `w` ft wide? A
/// swing is a curve, about a quarter circle: one end at a jamb (or at the
/// middle, for a pair of doors), its chord about the leaf's width times
/// the square root of two, and bulging away from the hinge.
fn has_swing(arcs: &[[[f64; 2]; 4]], p0: [f64; 2], p1: [f64; 2], w: f64) -> bool {
    if w < 1.5 {
        return false;
    }
    let mid = [(p0[0] + p1[0]) / 2.0, (p0[1] + p1[1]) / 2.0];
    let dist = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    arcs.iter().any(|c| {
        let chord = dist(c[0], c[3]);
        [(w, [p0, p1]), (w / 2.0, [mid, mid])].iter().any(|(leaf, jambs)| {
            let want = leaf * std::f64::consts::SQRT_2;
            let tol = 0.15 * leaf + 0.25;
            (chord - want).abs() <= 0.3 * want && [c[0], c[3]].iter().any(|e| jambs.iter().any(|j| dist(*e, *j) <= tol))
        })
    })
}

/// Why no plan was found, page by page, in words.
fn no_plans_why(pages: &[(Sheet, Option<ScanInfo>)]) -> String {
    let mut lines = 0;
    let mut pictures = 0;
    let mut empty = 0;
    for (sheet, scan) in pages {
        if scan.is_some() || (!sheet.images.is_empty() && sheet.strokes.len() < 50) {
            pictures += 1;
        } else if sheet.strokes.len() < 50 {
            empty += 1;
        } else {
            lines += 1;
        }
    }
    let mut why = format!("No plan views were found in this PDF ({} page{}).", pages.len(), if pages.len() == 1 { "" } else { "s" });
    if lines > 0 {
        why.push_str(&format!(" {lines} page{} drawn in lines, but no wall lines running in pairs a wall's thickness apart were found on them.", if lines == 1 { " is" } else { "s are" }));
    }
    if pictures > 0 {
        why.push_str(&format!(" {pictures} page{} pictures; their lines were traced but no walls came out (a scan reads best at 150 dpi or more, squared to the page).", if pictures == 1 { " is" } else { "s are" }));
    }
    if empty > 0 {
        why.push_str(&format!(" {empty} page{} almost nothing drawn.", if empty == 1 { " has" } else { "s have" }));
    }
    why
}

/// Give plan openings their heads and sills from the elevations. Each plan
/// storey takes the next finish floor up; an elevation's openings with
/// their bottom in that storey are matched to the openings in the plan's
/// exterior walls facing the same way, at the shift along the face that
/// lines up the most of them by position and width.
/// Answers which way north points on the plans (the first plan matched).
pub fn heads_from_elevations(views: &mut [ViewTakeoff], elevs: &[crate::elevation::Elevation], floors: &[f64]) -> Option<u16> {
    let mut north = None;
    let mut order: Vec<(u8, usize)> = views.iter().enumerate().filter_map(|(i, v)| v.storey().filter(|s| *s != 0 && *s != 3).map(|s| (s, i))).collect();
    order.sort();
    let mut fi = 0;
    let mut last = None;
    for (s, vi) in order {
        if last != Some(s) {
            if last.is_some() {
                fi += 1;
            }
            last = Some(s);
        }
        let Some(&floor) = floors.get(fi) else { break };
        let next = floors.get(fi + 1).copied().unwrap_or(f64::MAX);
        let v = &mut views[vi];
        // Plans are not always drawn north up: try each way the north arrow
        // may point and keep the one that matches the most openings.
        type Matched<'a> = Vec<(usize, &'a crate::elevation::Elevation, &'a crate::elevation::ElevOpening)>;
        let mut best: Option<(usize, u16, Matched)> = None;
        for rot in [0u16, 180, 90, 270] {
            let mut all = Vec::new();
            for e in elevs {
                all.extend(match_face(v, e, side_of(e.face, rot), floor, next).into_iter().map(|(i, o)| (i, e, o)));
            }
            if best.as_ref().is_none_or(|b| all.len() > b.0) {
                best = Some((all.len(), rot, all));
            }
        }
        let Some((n, rot, m)) = best.filter(|b| b.0 > 0) else { continue };
        north.get_or_insert(rot);
        let mut per: Vec<(String, usize)> = Vec::new();
        for (i, e, o) in m {
            let f = &mut v.finds[i];
            let head = o.top - floor;
            let sill = o.bottom - floor;
            f.props.push(("head_ft".into(), format!("{head:.2}")));
            f.props.push(("height_ft".into(), format!("{:.2}", o.top - o.bottom)));
            f.props.push(("sill_ft".into(), format!("{:.2}", sill.max(0.0))));
            f.props.push(("elevation".into(), format!("{} ({})", e.title, e.sheet)));
            let tall = o.top - o.bottom;
            if sill < 0.5 && tall >= 6.0 && f.kind == "filler/window" {
                // Down to the floor and full height: a door (a slider or a
                // patio door has no swing drawn on the plan).
                f.kind = "filler/door".into();
                f.why.push_str(&format!(" The {} shows it from the floor up, {} tall: a door.", e.title.to_lowercase(), ft(tall)));
            } else if sill >= 1.0 && f.kind == "filler/door" {
                f.kind = "filler/window".into();
                f.why.push_str(&format!(" The {} shows a window here: sill {} and head {} above the floor.", e.title.to_lowercase(), ft(sill), ft(head)));
            } else {
                f.why.push_str(&format!(" The {} shows it {} tall with its head {} above the floor.", e.title.to_lowercase(), ft(o.top - o.bottom), ft(head)));
            }
            match per.iter_mut().find(|p| p.0 == e.title) {
                Some(p) => p.1 += 1,
                None => per.push((e.title.clone(), 1)),
            }
        }
        let north = match rot {
            0 => "",
            180 => " North points down on this sheet (the elevations only match that way).",
            90 => " North points right on this sheet (the elevations only match that way).",
            _ => " North points left on this sheet (the elevations only match that way).",
        };
        v.notes.push(format!(
            "Heads and sills of {n} openings read from the elevations ({}).{north}",
            per.iter().map(|(t, k)| format!("{k} on the {}", t.to_lowercase())).collect::<Vec<_>>().join(", ")
        ));
    }
    north
}

/// Which side of the plan (as drawn) a face is on, when north points
/// `rot` degrees clockwise from up: 0 top, 1 right, 2 bottom, 3 left.
fn side_of(face: char, rot: u16) -> u8 {
    let f = match face {
        'N' => 0,
        'E' => 1,
        'S' => 2,
        _ => 3,
    };
    ((f + rot / 90) % 4) as u8
}

/// The openings of one elevation matched to the plan openings on `side`:
/// (find index, elevation opening), at the shift along the face that
/// lines up the most of them by position and width. None unless two match
/// (or the only one of each).
fn match_face<'e>(v: &ViewTakeoff, e: &'e crate::elevation::Elevation, side: u8, floor: f64, next: f64) -> Vec<(usize, &'e crate::elevation::ElevOpening)> {
    let outline = v.finds.iter().find(|f| f.key == "D").and_then(|f| match f.shape { Shape::Rect { x0, y0, x1, y1 } => Some([x0, y0, x1, y1]), _ => None }).unwrap_or([0.0, 0.0, v.size[0], v.size[1]]);
    let (cx, cy) = ((outline[0] + outline[2]) / 2.0, (outline[1] + outline[3]) / 2.0);
    let along_x = side.is_multiple_of(2);
    let faces = |w: &Find| -> bool {
        let Shape::Line { a, b, .. } = &w.shape else { return false };
        let runs_x = (a[1] - b[1]).abs() < 1e-6;
        w.kind == "wall"
            && w.prop("exterior") == Some("true")
            && match side {
                0 => runs_x && a[1] > cy,
                2 => runs_x && a[1] < cy,
                1 => !runs_x && a[0] > cx,
                _ => !runs_x && a[0] < cx,
            }
    };
    let walls: Vec<&str> = v.finds.iter().filter(|w| faces(w)).map(|w| w.key.as_str()).collect();
    let plan: Vec<(usize, f64, f64)> = v
        .finds
        .iter()
        .enumerate()
        .filter(|(_, f)| f.host.as_deref().is_some_and(|h| walls.contains(&h)) && (f.kind.starts_with("filler") || f.kind.starts_with("void")))
        .filter_map(|(i, f)| match &f.shape {
            Shape::Line { a, b, .. } => {
                let (p0, p1) = if along_x { (a[0], b[0]) } else { (a[1], b[1]) };
                Some((i, (p0 + p1) / 2.0, (p1 - p0).abs()))
            }
            _ => None,
        })
        .collect();
    let elev: Vec<&crate::elevation::ElevOpening> = e.openings.iter().filter(|o| o.bottom >= floor - 0.75 && o.bottom < next - 0.75).collect();
    if plan.is_empty() || elev.is_empty() {
        return Vec::new();
    }
    // Seen from outside: the top side's left is the plan's right, and so
    // on round.
    let sign = if side == 1 || side == 2 { 1.0 } else { -1.0 };
    let close = |w: f64, o: &crate::elevation::ElevOpening| (o.width() - w).abs() < 0.6;
    let pairs = |c: f64| -> Vec<(usize, usize, f64)> {
        let mut used = vec![false; elev.len()];
        let mut out = Vec::new();
        for (j, (_, p, w)) in plan.iter().enumerate() {
            let best = elev.iter().enumerate().filter(|(k, o)| !used[*k] && close(*w, o)).map(|(k, o)| (k, (p - (c + sign * o.mid())).abs())).filter(|(_, d)| *d < 0.75).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((k, d)) = best {
                used[k] = true;
                out.push((j, k, d));
            }
        }
        out
    };
    let mut best: Option<(f64, Vec<(usize, usize, f64)>)> = None;
    for (_, p, w) in &plan {
        for o in elev.iter().filter(|o| close(*w, o)) {
            let m = pairs(p - sign * o.mid());
            let err: f64 = m.iter().map(|x| x.2).sum();
            if best.as_ref().is_none_or(|(be, bm)| m.len() > bm.len() || (m.len() == bm.len() && err < *be)) {
                best = Some((err, m));
            }
        }
    }
    let Some((_, m)) = best else { return Vec::new() };
    if m.len() < 2 && !(plan.len() == 1 && elev.len() == 1 && m.len() == 1) {
        return Vec::new();
    }
    m.into_iter().map(|(j, k, _)| (plan[j].0, elev[k])).collect()
}

/// A wall for lining up: runs along x, its line, from, to, thickness, ft.
type W = (bool, f64, f64, f64, f64);

/// The shift that puts the most of `walls` with a face on a face of the
/// `placed` ones: `(length matched, dx, dy)`.
fn by_faces(placed: &[W], walls: &[W]) -> Option<(f64, f64, f64)> {
    let faces = |w: &W| [w.1 - w.4 / 2.0, w.1 + w.4 / 2.0];
    let meets = |r: &W, w: &W, d: f64| r.0 == w.0 && faces(r).iter().zip(faces(w)).any(|(a, b)| (a - b - d).abs() < 0.05);
    // Each direction's likely shifts, by how much wall they could match.
    let shifts = |x: bool| -> Vec<f64> {
        let mut c: Vec<i64> = vec![0];
        for r in placed.iter().filter(|r| r.0 == x) {
            for w in walls.iter().filter(|w| w.0 == x) {
                c.extend(faces(r).iter().zip(faces(w)).map(|(a, b)| ((a - b) * 48.0).round() as i64));
            }
        }
        c.sort();
        c.dedup();
        let mut s: Vec<(f64, f64)> = c.into_iter().map(|c| c as f64 / 48.0).map(|d| (walls.iter().filter(|w| w.0 == x && placed.iter().any(|r| meets(r, w, d))).map(|w| w.3 - w.2).sum(), d)).collect();
        s.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.abs().total_cmp(&b.1.abs())));
        s.truncate(40);
        s.into_iter().map(|s| s.1).collect()
    };
    let (dys, dxs) = (shifts(true), shifts(false));
    let score = |dx: f64, dy: f64| -> f64 {
        walls
            .iter()
            .map(|w| {
                let (across, along) = if w.0 { (dy, dx) } else { (dx, dy) };
                placed.iter().filter(|r| meets(r, w, across)).map(|r| (r.3.min(w.3 + along) - r.2.max(w.2 + along)).max(0.0)).fold(0.0, f64::max)
            })
            .sum()
    };
    dxs.iter()
        .flat_map(|dx| dys.iter().map(move |dy| (*dx, *dy)))
        .map(|(dx, dy)| (score(dx, dy), dx, dy))
        .max_by(|a, b| a.0.total_cmp(&b.0).then((b.1.abs() + b.2.abs()).total_cmp(&(a.1.abs() + a.2.abs()))))
}

/// The long straight lines of a view's picture, dashes joined, as walls of
/// no thickness.
fn long_lines(lines: &[[f32; 4]]) -> Vec<W> {
    /// The longest gap between two dashes, and the shortest line kept, ft.
    const GAP: f64 = 1.0;
    const LONG: f64 = 6.0;
    let mut runs: Vec<W> = lines
        .iter()
        .map(|l| l.map(f64::from))
        .filter_map(|[ax, ay, bx, by]| {
            if (ay - by).abs() < 0.01 {
                Some((true, (ay * 48.0).round() / 48.0, ax.min(bx), ax.max(bx), 0.0))
            } else if (ax - bx).abs() < 0.01 {
                Some((false, (ax * 48.0).round() / 48.0, ay.min(by), ay.max(by), 0.0))
            } else {
                None
            }
        })
        .collect();
    runs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    let mut out: Vec<W> = Vec::new();
    for r in runs {
        match out.last_mut() {
            Some(o) if o.0 == r.0 && (o.1 - r.1).abs() < 0.01 && r.2 - o.3 < GAP => o.3 = o.3.max(r.3),
            _ => out.push(r),
        }
    }
    out.retain(|o| o.3 - o.2 >= LONG);
    out
}

/// Shift each plan so its walls land on the lowest plan's: the shift that
/// puts the most wall length on top of a wall of the same thickness.
pub fn line_up(views: &mut [ViewTakeoff]) {
    let walls = |v: &ViewTakeoff| -> Vec<W> {
        v.finds
            .iter()
            .filter(|f| f.kind == "wall" || f.kind.starts_with("support/stem"))
            .filter_map(|f| match &f.shape {
                Shape::Line { a, b, width } if (a[1] - b[1]).abs() < 1e-6 => Some((true, a[1], a[0].min(b[0]), a[0].max(b[0]), *width)),
                Shape::Line { a, b, width } if (a[0] - b[0]).abs() < 1e-6 => Some((false, a[0], a[1].min(b[1]), a[1].max(b[1]), *width)),
                _ => None,
            })
            .collect()
    };
    let order: Vec<usize> = {
        let mut o: Vec<usize> = (0..views.len()).collect();
        o.sort_by_key(|&i| (views[i].storey().unwrap_or(9), views[i].page));
        o
    };
    let Some(&base) = order.first() else { return };
    let rw = walls(&views[base]);
    // Every wall lined up so far, in the set's frame.
    let mut placed: Vec<W> = rw.clone();
    for &i in &order[1..] {
        let vw = walls(&views[i]);
        let score = |dx: f64, dy: f64| -> f64 {
            let mut s = 0.0;
            for w in &vw {
                let (c, s0, s1) = if w.0 { (w.1 + dy, w.2 + dx, w.3 + dx) } else { (w.1 + dx, w.2 + dy, w.3 + dy) };
                let best = rw
                    .iter()
                    .filter(|r| r.0 == w.0 && (r.1 - c).abs() < 0.2 && (r.4 - w.4).abs() < 0.1)
                    .map(|r| (r.3.min(s1) - r.2.max(s0)).max(0.0))
                    .fold(0.0, f64::max);
                s += best;
            }
            s
        };
        let mut cands: Vec<(f64, f64)> = vec![(0.0, 0.0)];
        let (hs_r, vs_r): (Vec<&W>, Vec<&W>) = rw.iter().partition(|r| r.0);
        let (hs_v, vs_v): (Vec<&W>, Vec<&W>) = vw.iter().partition(|r| r.0);
        // A horizontal wall pair fixes dy; a vertical pair fixes dx.
        let mut dys: Vec<f64> = Vec::new();
        for r in &hs_r {
            for w in &hs_v {
                if (r.4 - w.4).abs() < 0.1 {
                    dys.push(r.1 - w.1);
                }
            }
        }
        let mut dxs: Vec<f64> = Vec::new();
        for r in &vs_r {
            for w in &vs_v {
                if (r.4 - w.4).abs() < 0.1 {
                    dxs.push(r.1 - w.1);
                }
            }
        }
        let q = |v: f64| (v * 48.0).round() / 48.0;
        dys.iter_mut().for_each(|v| *v = q(*v));
        dxs.iter_mut().for_each(|v| *v = q(*v));
        dys.sort_by(f64::total_cmp);
        dys.dedup();
        dxs.sort_by(f64::total_cmp);
        dxs.dedup();
        dxs.push(0.0);
        dys.push(0.0);
        for dx in &dxs {
            for dy in &dys {
                cands.push((*dx, *dy));
            }
        }
        let best = cands.into_iter().map(|(dx, dy)| (score(dx, dy), dx, dy)).max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.abs().total_cmp(&a.1.abs())).then(b.2.abs().total_cmp(&a.2.abs())));
        if let Some((mut s, mut dx, mut dy)) = best {
            // A stem wall is thicker than the wall on it, so nothing above
            // matches a plan of stem walls by thickness: match by a face,
            // on every plan lined up so far (ADR 0158).
            if s < 10.0 {
                // A small plan (a loft) also draws the storey below as an
                // outline: its long lines find the walls they stand for.
                let mut all = vw.clone();
                let own = |l: &W| vw.iter().any(|w| w.0 == l.0 && (w.1 - l.1).abs() < w.4 / 2.0 + 0.1);
                all.extend(long_lines(&views[i].lines).into_iter().filter(|l| !own(l)));
                if let Some(b) = by_faces(&placed, &all)
                    && b.0 > s
                {
                    (s, dx, dy) = b;
                }
            }
            views[i].offset = [dx, dy];
            if s < 10.0 {
                views[i].notes.push("Few walls line up with the lowest plan; check how this plan sits over it.".into());
            } else {
                placed.extend(vw.iter().map(|w| if w.0 { (true, w.1 + dy, w.2 + dx, w.3 + dx, w.4) } else { (false, w.1 + dx, w.2 + dy, w.3 + dy, w.4) }));
            }
        }
    }
}

/// The takeoff of one page.
pub fn sheet_takeoff(sheet: &Sheet, scan: Option<&ScanInfo>) -> Vec<ViewTakeoff> {
    sheet_views(sheet, scan, false)
}

/// The plan views on a sheet; `untitled` keeps CAD views with no plan
/// title too (a set whose text was exported as lines has no titles).
fn sheet_views(sheet: &Sheet, scan: Option<&ScanInfo>, untitled: bool) -> Vec<ViewTakeoff> {
    let mut layers = if scan.is_some() { Layers::scanned() } else { Layers::for_sheet(sheet) };
    layers.sketch = scan.is_some_and(|s| s.sketch);
    // No layer holds walls: the set was printed or flattened and its CAD
    // layers are gone. Read the walls from their line weight instead.
    let split;
    let mut by_weight = None;
    let flat = sheet.strokes.iter().map(|s| s.layer.as_str()).collect::<std::collections::BTreeSet<_>>().len() <= 2;
    let sheet = if scan.is_none() && (flat || !layers.finds_walls(sheet)) {
        split = weight_walls(sheet);
        layers = Layers::for_sheet(&split.0);
        by_weight = split.1;
        if let Some(w) = by_weight {
            layers.own_wall.retain(|l| Sheet::weight_of(l).is_some_and(|x| (x - w).abs() < 1e-6));
            // No door or window layers either: read the gaps the way a
            // scan's are (a gap in a wall line is an opening).
            layers.scanned = true;
        }
        &split.0
    } else {
        sheet
    };
    let label = sheet.number().unwrap_or_else(|| format!("Page {}", sheet.page));
    // Which layers and pen weight the walls were read from, put on each
    // wall find so the learner (ADR 0059) learns an office's layer names.
    let wall_layers: Vec<String> = if by_weight.is_some() {
        Vec::new()
    } else {
        sheet.layers().into_iter().filter(|l| layers.is_wall(l)).collect()
    };
    let wall_weight = by_weight.or_else(|| {
        let mut by: Vec<(f64, f64)> = Vec::new();
        for s in sheet.strokes.iter().filter(|s| layers.is_wall(&s.layer)) {
            let len: f64 = s.pieces.iter().flat_map(|p| p.windows(2)).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
            match by.iter_mut().find(|b| (b.0 - s.width).abs() < 1e-3) {
                Some(b) => b.1 += len,
                None => by.push((s.width, len)),
            }
        }
        by.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|b| b.0)
    });
    let mut read = crate::plan::plans(sheet, &layers);
    // A foundation plan drawn over an attached floor plan shows both: its
    // own walls are the ones on the foundation layers (ADR 0158).
    let own: Vec<String> = wall_layers.iter().filter(|l| !l.contains('|') && layer_is(l, FOUNDATION_LAYERS)).cloned().collect();
    if scan.is_none() && !own.is_empty() && own.len() < wall_layers.len() && read.iter().any(|v| storey_of(&v.title) == Some(0)) {
        let only = Layers { wall: vec![], own_wall: own, door: vec![], window: vec![], stair: vec![], any_stair: false, ..layers.clone() };
        let size = |v: &PlanView| v.outline.width() * v.outline.height();
        for v in crate::plan::plans(sheet, &only) {
            if let Some(o) = read.iter_mut().find(|o| o.title == v.title && storey_of(&o.title) == Some(0) && size(&v) > 0.7 * size(o)) {
                *o = v;
            }
        }
    }
    read
        .into_iter()
        .filter(|v| !skipped(&v.title))
        // A CAD sheet titles its plans; lines with no plan title there are
        // an elevation, a section or a detail. A scan has no titles to go by.
        .filter(|v| scan.is_some() || untitled || (v.title != "Plan" && !v.title.is_empty()))
        .filter(|v| v.outline.width().is_finite() && v.outline.width() >= 8.0 && v.outline.height() >= 8.0)
        .map(|v| {
            let mut t = view_takeoff(sheet, &v, &label, scan);
            if scan.is_none() {
                for f in t.finds.iter_mut().filter(|f| f.kind == "wall") {
                    f.props.push(("layer".into(), if wall_layers.is_empty() { "(none)".into() } else { wall_layers.join(", ") }));
                    if let Some(w) = wall_weight {
                        f.props.push(("line_weight_pt".into(), format!("{w:.2}")));
                    }
                }
            }
            if let Some(w) = by_weight {
                t.notes.push(format!("This PDF has no drawing layers (it was printed or flattened), so the walls were read from their line weight ({w:.2} pt) and doors, windows and stairs from the gaps and lines around them."));
            }
            t
        })
        .collect()
}

/// The sheet split into layers by line weight, and the wall weight: the
/// heaviest weight whose lines run in pairs a wall's thickness apart
/// (lighter pairs are dimension strings, casework and hatching). Heavier
/// lines inside the walls' reach join them (an office may pen its exterior
/// walls heavier); heavier lines outside it are the border and title block.
fn weight_walls(sheet: &Sheet) -> (Sheet, Option<f64>) {
    let mut split = sheet.split_by_weight();
    let paired = Layers::for_sheet(&split).own_wall;
    let Some(w) = paired.iter().filter_map(|l| Sheet::weight_of(l)).reduce(f64::max) else { return (split, None) };
    let is_w = |l: &str| Sheet::weight_of(l).is_some_and(|x| (x - w).abs() < 1e-6);
    let mut bb = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for (a, b, _) in split.segments(|l| is_w(l)) {
        for p in [a, b] {
            bb = [bb[0].min(p[0]), bb[1].min(p[1]), bb[2].max(p[0]), bb[3].max(p[1])];
        }
    }
    let wall_layer = paired.iter().find(|l| is_w(l)).cloned().unwrap_or_default();
    for s in &mut split.strokes {
        let heavier = Sheet::weight_of(&s.layer).is_some_and(|x| x > w + 1e-6);
        let inside = s.pieces.iter().flatten().all(|p| p[0] >= bb[0] && p[0] <= bb[2] && p[1] >= bb[1] && p[1] <= bb[3]);
        if heavier && inside {
            s.layer = wall_layer.clone();
        }
    }
    (split, Some(w))
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct L {
    pub a: [f64; 2],
    pub b: [f64; 2],
}

impl L {
    pub fn horizontal(&self) -> bool {
        (self.a[1] - self.b[1]).abs() < 0.02 * (self.a[0] - self.b[0]).abs().max(1e-9)
    }
    pub fn vertical(&self) -> bool {
        (self.a[0] - self.b[0]).abs() < 0.02 * (self.a[1] - self.b[1]).abs().max(1e-9)
    }
    pub fn len(&self) -> f64 {
        ((self.a[0] - self.b[0]).powi(2) + (self.a[1] - self.b[1]).powi(2)).sqrt()
    }
}

pub(crate) fn layer_is(layer: &str, names: &[&str]) -> bool {
    let l = layer.rsplit('|').next().unwrap_or(layer).trim().to_ascii_uppercase();
    names.iter().any(|n| l == *n || l.starts_with(&format!("{n}-")))
}

fn view_takeoff(sheet: &Sheet, v: &PlanView, label: &str, scan: Option<&ScanInfo>) -> ViewTakeoff {
    let k = v.ft_per_pt;
    let to_ft = |p: [f64; 2]| [(p[0] - v.origin_pt[0]) * k, (p[1] - v.origin_pt[1]) * k];
    let (w, h) = (v.outline.width(), v.outline.height());
    let near = |p: [f64; 2]| p[0] > -12.0 && p[1] > -12.0 && p[0] < w + 12.0 && p[1] < h + 12.0;
    let lines_on = |pick: &dyn Fn(&str) -> bool| -> Vec<L> {
        sheet.segments(|l| pick(l)).map(|(a, b, _)| L { a: to_ft(a), b: to_ft(b) }).filter(|l| near(l.a) && near(l.b) && l.len() > 0.05).collect()
    };
    let source = if scan.is_some() { Source::Scan } else { Source::Cad };
    let titled = !v.title.is_empty() && v.title != "Plan";
    // The curves near the view, ft: door swings among them.
    let arcs: Vec<[[f64; 2]; 4]> = sheet.arcs.iter().map(|c| [to_ft(c.a), to_ft(c.c1), to_ft(c.c2), to_ft(c.b)]).filter(|c| near(c[0]) && near(c[3])).collect();
    let swings_drawn = v.walls.iter().flat_map(|w| {
        let d = unit(w.a, w.b);
        w.openings.iter().map(move |o| {
            let p0 = [w.a[0] + d[0] * o.at_ft, w.a[1] + d[1] * o.at_ft];
            (p0, [p0[0] + d[0] * o.width_ft, p0[1] + d[1] * o.width_ft], o.width_ft)
        })
    }).filter(|(p0, p1, w)| has_swing(&arcs, *p0, *p1, *w)).count() >= 2;
    let storey = storey_of(&v.title);
    let mut finds = Vec::new();
    let mut notes = v.notes.clone();
    if let Some(s) = scan {
        notes.extend(s.notes.iter().cloned());
    }

    // The view's outline: the floor, roof or foundation it shows.
    let joists: Vec<L> = if scan.is_some() { lines_on(&|l: &str| l == DASHED) } else { lines_on(&|l: &str| layer_is(l, JOIST_LAYERS)) };
    let inside = |l: &L| [l.a, l.b].iter().all(|p| p[0] > 0.5 && p[1] > 0.5 && p[0] < w - 0.5 && p[1] < h - 0.5);
    let (mut along_x, mut along_y) = (0.0, 0.0);
    for j in joists.iter().filter(|l| inside(l)) {
        if j.horizontal() {
            along_x += j.len();
        } else if j.vertical() {
            along_y += j.len();
        }
    }
    let (dk, dwhy) = match storey {
        Some(3) => ("roof", "The view's title names the roof"),
        Some(0) => ("foundation", "The view's title names the foundation or basement"),
        _ if titled => ("floor", "The view is a floor plan; its outline is the floor diaphragm"),
        _ => ("floor", "A plan with no title read; its outline is taken as a floor diaphragm"),
    };
    let mut dprops = vec![("length_ft".to_string(), ft(w)), ("width_ft".to_string(), ft(h))];
    let mut dwhy = dwhy.to_string();
    if along_x + along_y > 20.0 && (along_x > 2.0 * along_y || along_y > 2.0 * along_x) {
        let span = if along_x > along_y { "x" } else { "y" };
        dprops.push(("span".into(), span.into()));
        dwhy.push_str(&format!("; joists run {} (from the {} lines inside it)", if span == "x" { "east-west" } else { "north-south" }, if scan.is_some() { "dashed" } else { "joist" }));
    }
    let narrow = w.max(h) > 4.0 * w.min(h).max(1e-9);
    if narrow {
        dwhy.push_str("; it is long and narrow, so it may be a title block or a schedule, not a plan");
    }
    finds.push(Find {
        key: "D".into(),
        kind: dk.into(),
        confidence: if narrow { 0.3 } else if titled { 0.9 } else { 0.6 },
        why: format!("{dwhy}. {} x {} ft.", ft(w), ft(h)),
        shape: Shape::Rect { x0: 0.0, y0: 0.0, x1: w, y1: h },
        host: None,
        props: dprops,
    });

    // Footing lines: the FOOTING layer, or a scan's dashed lines.
    let footing_lines: Vec<L> = join(if scan.is_some() { lines_on(&|l: &str| l == DASHED) } else { lines_on(&|l: &str| layer_is(l, FOOTING_LAYERS)) }, 1.25);

    // Walls, their openings and the footings under them.
    let foundation_view = storey == Some(0);
    let mut fcount = 0;
    for wall in &v.walls {
        let thk = wall.thickness_in;
        // Footings are read on foundation plans (and on scans, which have
        // no titles to say which plan is which).
        let footing = if foundation_view || (scan.is_some() && storey.is_none()) { footing_under(wall, &footing_lines) } else { None };
        let concrete = thk >= 7.0;
        let (kind, conf, why) = if foundation_view && (wall.exterior || concrete) {
            ("support/stem-wall", if scan.is_some() { 0.7 } else { 0.85 }, format!("A {} wall {thk}\" thick on the foundation plan", side(wall)))
        } else if footing.as_ref().is_some_and(|f| f.both) && concrete {
            ("support/stem-wall", 0.7, format!("A {thk}\" wall with footing lines along both faces"))
        } else if concrete {
            ("wall", if scan.is_some() { 0.55 } else { 0.75 }, format!("Two parallel lines {thk}\" apart (concrete or masonry thickness), {}", side(wall)))
        } else {
            ("wall", if scan.is_some() { 0.65 } else { 0.85 }, format!("Two parallel lines {thk}\" apart ({} stud), {}", wall.stud(), side(wall)))
        };
        let mut props = vec![("thickness_in".to_string(), format!("{thk}")), ("length_ft".to_string(), ft(wall.length())), ("exterior".to_string(), wall.exterior.to_string())];
        if kind == "wall" && !concrete {
            props.push(("stud".into(), wall.stud().into()));
        }
        finds.push(Find { key: wall.id.clone(), kind: kind.into(), confidence: conf, why: format!("{why}, {} ft long.", ft(wall.length())), shape: Shape::Line { a: wall.a, b: wall.b, width: thk / 12.0 }, host: None, props });
        for (i, o) in wall.openings.iter().enumerate() {
            let d = unit(wall.a, wall.b);
            let p0 = [wall.a[0] + d[0] * o.at_ft, wall.a[1] + d[1] * o.at_ft];
            let p1 = [p0[0] + d[0] * o.width_ft, p0[1] + d[1] * o.width_ft];
            // A door swings: a quarter circle the door's width across, from
            // a jamb. Where the plan draws swings, an opening with none is
            // a window, whatever layer it was drawn on.
            let swing = swings_drawn && has_swing(&arcs, p0, p1, o.width_ft);
            let (ok, oc, ow) = match o.kind {
                _ if swing => ("filler/door", 0.9, "A door swing drawn in the gap"),
                // An overhead or a sliding door has no swing.
                OpeningKind::Door if swings_drawn && o.width_ft >= 7.0 => ("filler/door", 0.8, "Drawn on the door layer with no swing, too wide to swing: an overhead or sliding door"),
                OpeningKind::Door if swings_drawn => ("filler/window", 0.75, "Drawn in the gap with no door swing (this plan draws its doors' swings)"),
                OpeningKind::Door => ("filler/door", 0.85, "A door drawn in the gap"),
                OpeningKind::Window => ("filler/window", if scan.is_some() { 0.65 } else { 0.85 }, "A window (glazing) drawn in the gap"),
                OpeningKind::Gap => ("void/opening", 0.55, "A gap in the wall line; the scan does not say door or window"),
            };
            finds.push(Find {
                key: format!("{}.O{}", wall.id, i + 1),
                kind: ok.into(),
                confidence: oc,
                why: format!("{ow}: {} wide, {} from the wall's start.", ft(o.width_ft), ft(o.at_ft)),
                shape: Shape::Line { a: p0, b: p1, width: thk / 12.0 },
                host: Some(wall.id.clone()),
                props: vec![("width_ft".into(), ft(o.width_ft)), ("at_ft".into(), ft(o.at_ft))],
            });
        }
        if let Some(f) = footing {
            fcount += 1;
            finds.push(Find {
                key: format!("F{fcount}"),
                kind: "support/footing".into(),
                confidence: if f.both { 0.8 } else { 0.55 },
                why: if f.both {
                    format!("Footing lines on both faces of {}, {}\" wide.", wall.id, f.width_in)
                } else {
                    format!("A footing line along one face of {}; taken as centered, {}\" wide.", wall.id, f.width_in)
                },
                shape: Shape::Line { a: f.a, b: f.b, width: f.width_in / 12.0 },
                host: Some(wall.id.clone()),
                props: vec![("form".into(), "continuous".into()), ("width_in".into(), format!("{}", f.width_in)), ("offset_in".into(), format!("{}", f.offset_in))],
            });
        }
    }

    // Pads: small closed squares off the walls.
    let box_lines: Vec<L> = lines_on(&|l: &str| l == SOLID || l == MARK || layer_is(l, FOOTING_LAYERS) || (!l.starts_with("SCAN-") && scan.is_none() && !FIXTURE_WORDS.iter().any(|w| l.to_ascii_uppercase().contains(w))));
    for (i, r) in pads(&box_lines, &v.walls).into_iter().enumerate() {
        let side_in = ((r.x1 - r.x0) * 12.0 * 4.0).round() / 4.0;
        // Below the first floor a square off the walls is a pad; above it,
        // a post.
        let (kind, why, props) = if storey.is_none_or(|s| s == 0) {
            ("support/footing", format!("A {side_in}\" square drawn off the walls: a pad footing."), vec![("form".to_string(), "spread".to_string()), ("width_in".to_string(), format!("{side_in}"))])
        } else {
            ("member/column/post", format!("A {side_in}\" square drawn off the walls: a post."), vec![("width_in".to_string(), format!("{side_in}"))])
        };
        finds.push(Find {
            key: format!("P{}", i + 1),
            kind: kind.into(),
            confidence: 0.5,
            why,
            shape: Shape::Rect { x0: r.x0, y0: r.y0, x1: r.x1, y1: r.y1 },
            host: None,
            props,
        });
    }

    // What the engineer drew and marked (ADR 0158).
    if scan.is_none() {
        let words = sheet
            .texts
            .iter()
            .filter(|t| t.size < 16.0)
            .map(|t| crate::structural::Word { text: t.text.clone(), at: to_ft(t.at) })
            .filter(|t| near(t.at))
            .collect();
        let here = crate::structural::Near { words, lines: &lines_on };
        if foundation_view {
            crate::structural::foundation(&here, FOOTING_LAYERS, &mut finds);
        } else if v.title.to_ascii_uppercase().contains("FRAMING") {
            crate::structural::framing(sheet, &to_ft, &near, &here, JOIST_LAYERS, &mut finds, &mut notes);
        }
    }

    // Stairs are holes in the floor.
    for (i, s) in v.stairs.iter().enumerate().filter(|_| storey != Some(3)) {
        finds.push(Find {
            key: format!("S{}", i + 1),
            kind: "void/opening".into(),
            confidence: 0.8,
            why: format!("A run of treads: a stair opening {} x {} ft in the floor.", ft(s.width()), ft(s.height())),
            shape: Shape::Rect { x0: s.x0, y0: s.y0, x1: s.x1, y1: s.y1 },
            host: Some("D".into()),
            props: vec![],
        });
    }

    // The picture: every line near the view.
    let mut lines: Vec<[f32; 4]> = sheet
        .segments(|l| l != crate::raster::FRAME)
        .map(|(a, b, _)| L { a: to_ft(a), b: to_ft(b) })
        .filter(|l| near(l.a) && near(l.b) && l.len() > 0.1)
        .map(|l| [l.a[0] as f32, l.a[1] as f32, l.b[0] as f32, l.b[1] as f32])
        .collect();
    if lines.len() > 12_000 {
        lines.sort_by(|a, b| (((b[0] - b[2]).powi(2) + (b[1] - b[3]).powi(2)) as f64).total_cmp(&(((a[0] - a[2]).powi(2) + (a[1] - a[3]).powi(2)) as f64)));
        lines.truncate(12_000);
        notes.push("Only the 12,000 longest lines are shown.".into());
    }

    // Labels on the plan: words near it that say what something is built
    // of, at their middle, ft.
    let labels = sheet
        .texts
        .iter()
        .filter_map(|t| {
            let at = to_ft([t.at[0] + 0.3 * t.size * t.text.chars().count() as f64, t.at[1] + 0.3 * t.size]);
            // A label worth reading gives a number or a material, not just
            // "JOIST".
            (near(at) && t.size < 16.0).then(|| crate::notes::label(&t.text).filter(|a| a.values.iter().any(|(k, _)| k != "framing")).map(|a| crate::notes::Label { text: t.text.trim().to_string(), at, assembly: a }))?
        })
        .collect();
    ViewTakeoff { sheet: label.to_string(), page: sheet.page, title: if titled { v.title.clone() } else { String::new() }, scale_text: v.scale_text.clone(), source, size: [w, h], finds, lines, notes, offset: [0.0, 0.0], file: String::new(), labels, at_pt: v.origin_pt, ft_per_pt: k }
}

fn side(w: &PlanWall) -> &'static str {
    if w.exterior { "exterior" } else { "interior" }
}

fn unit(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-9);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// Feet and inches to the quarter inch: `12'-4 3/4"`.
pub fn ft(v: f64) -> String {
    let neg = v < 0.0;
    let q = (v.abs() * 48.0).round() as i64;
    let (f, rest) = (q / 48, q % 48);
    let (i, frac) = (rest / 4, rest % 4);
    let frac = ["", " 1/4", " 1/2", " 3/4"][frac as usize];
    format!("{}{f}'-{i}{frac}\"", if neg { "-" } else { "" })
}

/// Join collinear pieces (dashes) whose gaps are at most `gap` ft.
pub(crate) fn join(mut ls: Vec<L>, gap: f64) -> Vec<L> {
    let mut out = Vec::new();
    for horizontal in [true, false] {
        let mut row: Vec<(f64, f64, f64)> = ls
            .iter()
            .filter(|l| if horizontal { l.horizontal() } else { l.vertical() })
            .map(|l| if horizontal { ((l.a[1] + l.b[1]) / 2.0, l.a[0].min(l.b[0]), l.a[0].max(l.b[0])) } else { ((l.a[0] + l.b[0]) / 2.0, l.a[1].min(l.b[1]), l.a[1].max(l.b[1])) })
            .collect();
        row.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut cur: Vec<(f64, f64, f64)> = Vec::new();
        for (c, s0, s1) in row {
            match cur.iter_mut().rev().find(|(cc, _, e)| (c - *cc).abs() < 0.05 && s0 - *e <= gap) {
                Some(x) => x.2 = x.2.max(s1),
                None => cur.push((c, s0, s1)),
            }
        }
        out.extend(cur.into_iter().map(|(c, s0, s1)| if horizontal { L { a: [s0, c], b: [s1, c] } } else { L { a: [c, s0], b: [c, s1] } }));
    }
    ls.clear();
    out
}

struct FootingRead {
    a: [f64; 2],
    b: [f64; 2],
    width_in: f64,
    /// From the wall's centerline to the footing's, in (to the left of the
    /// wall's direction is positive).
    offset_in: f64,
    both: bool,
}

/// Footing lines along a wall: lines parallel to it, 1 to 18 in past its
/// faces, along at least half its length.
fn footing_under(w: &PlanWall, lines: &[L]) -> Option<FootingRead> {
    let d = unit(w.a, w.b);
    let n = [-d[1], d[0]];
    let s_of = |p: [f64; 2]| p[0] * d[0] + p[1] * d[1];
    let o_of = |p: [f64; 2]| p[0] * n[0] + p[1] * n[1];
    let (ws0, ws1, wo) = (s_of(w.a).min(s_of(w.b)), s_of(w.a).max(s_of(w.b)), o_of(w.a));
    let half = w.thickness_in / 24.0;
    let mut left: Option<f64> = None;
    let mut right: Option<f64> = None;
    for l in lines {
        let e = unit(l.a, l.b);
        if (d[0] * e[1] - d[1] * e[0]).abs() > 0.02 {
            continue;
        }
        let (s0, s1) = (s_of(l.a).min(s_of(l.b)), s_of(l.a).max(s_of(l.b)));
        if s1.min(ws1) - s0.max(ws0) < 0.5 * (ws1 - ws0) {
            continue;
        }
        let off = o_of(l.a) - wo;
        let past = off.abs() - half;
        if !(1.0 / 12.0..=18.0 / 12.0).contains(&past) {
            continue;
        }
        let slot = if off > 0.0 { &mut left } else { &mut right };
        if slot.is_none_or(|x| off.abs() < x.abs()) {
            *slot = Some(off);
        }
    }
    let (lo, hi, both) = match (left, right) {
        (Some(l), Some(r)) => (r, l, true),
        (Some(l), None) => (-l, l, false),
        (None, Some(r)) => (r, -r, false),
        (None, None) => return None,
    };
    let q = |v: f64| (v * 12.0 * 4.0).round() / 4.0;
    let mid = (lo + hi) / 2.0;
    let shift = [n[0] * mid, n[1] * mid];
    Some(FootingRead { a: [w.a[0] + shift[0], w.a[1] + shift[1]], b: [w.b[0] + shift[0], w.b[1] + shift[1]], width_in: q(hi - lo), offset_in: q(mid), both })
}

/// Closed squares 9 in to 6 ft on a side, not on a wall.
fn pads(lines: &[L], walls: &[PlanWall]) -> Vec<Rect> {
    let hs: Vec<(f64, f64, f64)> = lines.iter().filter(|l| l.horizontal() && (0.6..=6.2).contains(&l.len())).map(|l| ((l.a[1] + l.b[1]) / 2.0, l.a[0].min(l.b[0]), l.a[0].max(l.b[0]))).collect();
    let vs: Vec<(f64, f64, f64)> = lines.iter().filter(|l| l.vertical() && (0.6..=6.2).contains(&l.len())).map(|l| ((l.a[0] + l.b[0]) / 2.0, l.a[1].min(l.b[1]), l.a[1].max(l.b[1]))).collect();
    let tol = 0.12;
    let mut out: Vec<Rect> = Vec::new();
    for (i, b) in hs.iter().enumerate() {
        for t in &hs[i + 1..] {
            let side = t.0 - b.0;
            let side = if side < 0.0 { continue } else { side };
            if !(0.75..=6.0).contains(&side) || (t.1 - b.1).abs() > tol || (t.2 - b.2).abs() > tol || ((b.2 - b.1) - side).abs() > tol * 2.0 {
                continue;
            }
            let (x0, x1, y0, y1) = (b.1, b.2, b.0, t.0);
            let has = |x: f64| vs.iter().any(|v| (v.0 - x).abs() < tol && (v.1 - y0).abs() < tol && (v.2 - y1).abs() < tol);
            if !(has(x0) && has(x1)) {
                continue;
            }
            let c = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
            let on_wall = walls.iter().any(|w| {
                let d = unit(w.a, w.b);
                let n = [-d[1], d[0]];
                let s = (c[0] - w.a[0]) * d[0] + (c[1] - w.a[1]) * d[1];
                let o = (c[0] - w.a[0]) * n[0] + (c[1] - w.a[1]) * n[1];
                s > -side / 2.0 && s < w.length() + side / 2.0 && o.abs() < w.thickness_in / 24.0 + side / 2.0
            });
            if on_wall || out.iter().any(|r| (r.x0 - x0).abs() < tol && (r.y0 - y0).abs() < tol) {
                continue;
            }
            out.push(Rect { x0, y0, x1, y1 });
        }
    }
    out.sort_by(|a, b| a.y0.total_cmp(&b.y0).then(a.x0.total_cmp(&b.x0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feet_and_inches() {
        assert_eq!(ft(12.0 + 4.75 / 12.0), "12'-4 3/4\"");
        assert_eq!(ft(0.5), "0'-6\"");
    }

    /// A quarter-circle swing from a jamb, as wide as the opening, makes a
    /// door; a curve of another size, or one off at the side, does not.
    #[test]
    fn a_door_swing_is_a_quarter_circle_from_a_jamb() {
        // A 3 ft gap from (10, 0) to (13, 0), hinged at (10, 0): the leaf
        // open to (10, 3), the swing from there round to (13, 0).
        let k = 0.5523 * 3.0;
        let swing = [[10.0, 3.0], [10.0 + k, 3.0], [13.0, k], [13.0, 0.0]];
        assert!(has_swing(&[swing], [10.0, 0.0], [13.0, 0.0], 3.0));
        // A pair of 2 ft 6 in doors in a 5 ft gap, hinged at each jamb.
        let half = [[15.0, 2.5], [15.0 + 0.5523 * 2.5, 2.5], [17.5, 0.5523 * 2.5], [17.5, 0.0]];
        assert!(has_swing(&[half], [15.0, 0.0], [20.0, 0.0], 5.0));
        // A small curve (a toilet, a sink) in the gap is not a swing.
        let small = [[11.0, 0.5], [11.2, 0.7], [11.5, 0.7], [11.7, 0.5]];
        assert!(!has_swing(&[small], [10.0, 0.0], [13.0, 0.0], 3.0));
        // A swing at another opening is not this one's.
        assert!(!has_swing(&[swing], [30.0, 0.0], [33.0, 0.0], 3.0));
    }

    #[test]
    fn storeys_from_titles() {
        assert_eq!(storey_of("FOUNDATION PLAN"), Some(0));
        assert_eq!(storey_of("SECOND FLOOR PLAN"), Some(2));
        assert_eq!(storey_of("ROOF PLAN"), Some(3));
        // A framing plan's walls are the storey under the framing.
        assert_eq!(storey_of("MAIN FLOOR FRAMING PLAN"), Some(0));
        assert_eq!(storey_of("SECOND FLOOR FRAMING PLAN"), Some(1));
        assert_eq!(storey_of("ROOF FRAMING PLAN"), Some(2));
        assert_eq!(storey_of("LOFT FRAMING"), Some(2));
        assert_eq!(storey_of("FOOTING & FOUNDATION PLAN"), Some(0));
        assert_eq!(storey_of("PLAN"), None);
    }

    #[test]
    fn footing_lines_on_both_faces_make_a_centered_footing() {
        let w = PlanWall { id: "W1".into(), a: [0.0, 0.0], b: [20.0, 0.0], thickness_in: 8.0, exterior: true, openings: vec![] };
        let lines = [L { a: [0.0, 10.0 / 12.0], b: [20.0, 10.0 / 12.0] }, L { a: [0.0, -10.0 / 12.0], b: [20.0, -10.0 / 12.0] }];
        let f = footing_under(&w, &lines).unwrap();
        assert!(f.both);
        assert_eq!(f.width_in, 20.0);
        assert_eq!(f.offset_in, 0.0);
    }

    #[test]
    fn a_square_off_the_walls_is_a_pad() {
        let sq = |x: f64, y: f64, s: f64| vec![L { a: [x, y], b: [x + s, y] }, L { a: [x, y + s], b: [x + s, y + s] }, L { a: [x, y], b: [x, y + s] }, L { a: [x + s, y], b: [x + s, y + s] }];
        let mut ls = sq(5.0, 5.0, 2.0);
        ls.extend(sq(0.0, -0.25, 1.0));
        let w = PlanWall { id: "W1".into(), a: [0.0, 0.0], b: [20.0, 0.0], thickness_in: 8.0, exterior: true, openings: vec![] };
        let p = pads(&ls, &[w]);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!((p[0].x0 - 5.0).abs() < 1e-9);
    }

    fn wall_find(key: &str, a: [f64; 2], b: [f64; 2]) -> Find {
        Find { key: key.into(), kind: "wall".into(), confidence: 0.8, why: String::new(), shape: Shape::Line { a, b, width: 1.0 }, host: None, props: vec![] }
    }

    /// Studs sit flush with the outside of a thicker stem wall.
    #[test]
    fn a_plan_lines_up_on_a_foundation_by_the_walls_faces() {
        let ring = |o: f64, t: f64| -> Vec<W> { let h = t / 2.0; vec![(true, h + o, o, 40.0 + o, t), (true, 30.0 - h + o, o, 40.0 + o, t), (false, h + o, o, 30.0 + o, t), (false, 40.0 - h + o, o, 30.0 + o, t)] };
        let (s, dx, dy) = by_faces(&ring(0.0, 8.0 / 12.0), &ring(3.0, 5.5 / 12.0)).unwrap();
        assert!(s > 130.0 && (dx + 3.0).abs() < 0.03 && (dy + 3.0).abs() < 0.03, "{s} {dx} {dy}");
    }

    #[test]
    fn plans_drawn_apart_line_up_on_their_walls() {
        let view = |title: &str, dx: f64| ViewTakeoff {
            sheet: "A1".into(),
            page: 1,
            title: title.into(),
            scale_text: String::new(),
            source: Source::Cad,
            size: [40.0, 30.0],
            finds: vec![wall_find("W1", [0.5 + dx, 0.5], [39.5 + dx, 0.5]), wall_find("W2", [0.5 + dx, 29.5], [39.5 + dx, 29.5]), wall_find("W3", [0.5 + dx, 0.5], [0.5 + dx, 29.5]), wall_find("W4", [39.5 + dx, 0.5], [39.5 + dx, 29.5])],
            lines: vec![],
            notes: vec![],
            offset: [0.0, 0.0],
            file: String::new(),
            labels: vec![], at_pt: [0.0; 2], ft_per_pt: 0.0,
        };
        let mut v = vec![view("SECOND FLOOR PLAN", 4.5), view("MAIN FLOOR PLAN", 0.0)];
        line_up(&mut v);
        assert_eq!(v[1].offset, [0.0, 0.0]);
        assert_eq!(v[0].offset, [-4.5, 0.0]);
    }
}
