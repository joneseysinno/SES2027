//! Plan views read off a sheet: where each plan is, its title and scale,
//! and its walls (paired wall lines become one wall with a centerline and
//! a thickness), stairs, doors and windows. Coordinates are ft from the
//! south-west corner of the plan's main outline, north up.
//!
//! A `PlanWall` is a proposal of a wall system (`ses_building::Thing::Wall`).
//! A door or a window on it is `OpeningKind::thing`. Accepting the proposal
//! writes those things. This reader does not keep a wall of its own.

use serde::Serialize;

use crate::pdf::Sheet;

/// Which layers mean what. CAD offices name layers their own way (one set
/// here has A-WALL on one sheet, `wall` on the next and an xref's
/// `flrpln 3 bsmt|wall` on a third), so names match without case, after any
/// xref prefix, with or without a `-SUFFIX`, except the suffixes in `skip`.
#[derive(Debug, Clone, PartialEq)]
pub struct Layers {
    pub wall: Vec<&'static str>,
    pub door: Vec<&'static str>,
    pub window: Vec<&'static str>,
    pub stair: Vec<&'static str>,
    /// Hatching and planned-but-not-built work are not walls.
    pub skip: Vec<&'static str>,
    /// The lines came from a picture ([`crate::raster`]): nothing says
    /// which gap is a door, so a gap in a wall line is an opening, glazing
    /// lines in a gap make it a window, and wall pairs that touch no other
    /// wall (dimension strings, schedule rows) are left out.
    pub scanned: bool,
    /// Wall layers this sheet names its own way (`A-FLOR-WALL-CMU`,
    /// `ARWALL`), found by [`Layers::for_sheet`].
    pub own_wall: Vec<String>,
    /// No layer on the sheet is named for stairs (an office drew the treads
    /// on `0` or `roof`): treads are looked for on every layer that is not
    /// walls, doors, dimensions, text or hatching, and a run needs five
    /// treads 9 to 13 in apart.
    pub any_stair: bool,
    /// A hand drawing a person boxed: every group of walls in the box is the
    /// building's, even one that only doors join to the rest.
    pub sketch: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            wall: vec!["A-WALL", "WALL", "WALLS", "FOUNDATION", "S-FNDN", "A-WALL-CONC"],
            door: vec!["A-DOOR", "DOOR", "DOORS"],
            window: vec!["A-GLAZ", "A-WIND", "WINDOW", "WINDOWS", "GLAZ"],
            stair: vec!["A-FLOR-STAR", "A-STAIR", "A-FLOR-STRS", "STAIR", "STAIRS"],
            skip: vec!["HATCH", "PATT", "FUTURE", "DEMO"],
            scanned: false,
            own_wall: vec![],
            any_stair: false,
            sketch: false,
        }
    }
}

impl Layers {
    /// The layers a scanned page is read into ([`crate::raster`]): every
    /// long solid line may be a wall face; there are no door, window or
    /// stair layers.
    pub fn scanned() -> Self {
        Self { wall: vec![crate::raster::SOLID], door: vec![], window: vec![], stair: vec![], skip: vec![], scanned: true, own_wall: vec![], any_stair: false, sketch: false }
    }

    /// The usual names, plus the sheet's own wall layers: any layer with
    /// WALL as a word or an ending (`A-FLOR-WALL-CMU`, `ARWALL`) that is not
    /// hatching or future work, and, where no layer is named for walls, the
    /// layers whose lines run in pairs a wall's thickness apart.
    pub fn for_sheet(sheet: &Sheet) -> Self {
        let mut l = Self::default();
        let named: Vec<String> = sheet
            .layers()
            .into_iter()
            .filter(|n| !l.is(n, &l.wall))
            .filter(|n| {
                let u = n.rsplit('|').next().unwrap_or(n).trim().to_ascii_uppercase();
                let words: Vec<&str> = u.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
                let walls = words.iter().any(|w| *w == "WALL" || *w == "WALLS" || (w.ends_with("WALL") && w.len() <= 7));
                let not = ["HATCH", "PATT", "FUTURE", "DEMO", "EXIST", "TEXT", "DIM", "ELEV", "SECT", "TAG", "IDEN", "NOTE"];
                walls && !words.iter().any(|w| not.iter().any(|x| w.starts_with(x)))
            })
            .collect();
        let any_named = sheet.layers().iter().any(|n| l.is(n, &l.wall)) || !named.is_empty();
        l.own_wall = named;
        if !any_named {
            l.own_wall = paired_layers(sheet);
        }
        l.any_stair = !sheet.layers().iter().any(|n| l.is(n, &l.stair));
        l
    }

    /// Whether any line on the sheet is on a wall layer.
    pub fn finds_walls(&self, sheet: &Sheet) -> bool {
        sheet.layers().iter().any(|l| self.is_wall(l))
    }

    /// A layer treads may be on.
    pub fn may_be_stair(&self, layer: &str) -> bool {
        if self.is(layer, &self.stair) {
            return true;
        }
        if !self.any_stair || self.is_wall(layer) || self.is(layer, &self.door) || self.is(layer, &self.window) {
            return false;
        }
        let u = layer.rsplit('|').next().unwrap_or(layer).trim().to_ascii_uppercase();
        let not = ["DIM", "TEXT", "TITLE", "HATCH", "HTCH", "PATT", "ANNO", "GRID", "PROP", "SITE", "LIGHT", "ELEC", "PLUMB", "FURN", "DEFPOINTS"];
        !not.iter().any(|w| u.contains(w))
    }

    pub fn is_wall(&self, layer: &str) -> bool {
        self.is(layer, &self.wall) || self.own_wall.iter().any(|w| w == layer)
    }

    pub fn is(&self, layer: &str, names: &[&str]) -> bool {
        let l = layer.rsplit('|').next().unwrap_or(layer).trim().to_ascii_uppercase();
        names.iter().any(|n| {
            l == *n || l.strip_prefix(n).and_then(|r| r.strip_prefix('-')).is_some_and(|suffix| !self.skip.iter().any(|x| suffix.contains(x)))
        })
    }
}

/// Layers whose straight lines mostly run in pairs 2 1/2 to 14 in apart
/// (at 1/4" = 1'-0"): walls drawn on a layer with no wall name. At least
/// 40 ft of such lines, and over half of the layer's length paired.
fn paired_layers(sheet: &Sheet) -> Vec<String> {
    let k = 1.0 / 18.0;
    let mut out = Vec::new();
    for layer in sheet.layers() {
        let mut rows: Vec<(bool, f64, f64, f64)> = Vec::new();
        for (a, b, _) in sheet.segments(|l| l == layer) {
            let (a, b) = ([a[0] * k, a[1] * k], [b[0] * k, b[1] * k]);
            let (dx, dy) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
            if dx.max(dy) < 1.0 {
                continue;
            }
            if dy < 0.02 * dx {
                rows.push((true, a[1], a[0].min(b[0]), a[0].max(b[0])));
            } else if dx < 0.02 * dy {
                rows.push((false, a[0], a[1].min(b[1]), a[1].max(b[1])));
            }
        }
        let total: f64 = rows.iter().map(|r| r.3 - r.2).sum();
        if total < 40.0 {
            continue;
        }
        let paired: f64 = rows
            .iter()
            .filter(|r| {
                rows.iter().any(|o| {
                    o.0 == r.0 && (MIN_WALL_THK..=MAX_WALL_THK).contains(&(o.1 - r.1).abs()) && o.3.min(r.3) - o.2.max(r.2) > 0.5 * (r.3 - r.2)
                })
            })
            .map(|r| r.3 - r.2)
            .sum();
        if paired > 0.5 * total {
            out.push(layer);
        }
    }
    out
}

/// Office limits for reading walls, ft.
pub const MIN_WALL_THK: f64 = 2.5 / 12.0;
pub const MAX_WALL_THK: f64 = 14.0 / 12.0;
/// Wider gaps in a wall line are not one opening (garage doors run to
/// 18 ft).
pub const MAX_OPENING: f64 = 20.0;
/// Shorter wall pieces are symbols (posts, hold-downs), not walls.
pub const MIN_WALL_LEN: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpeningKind {
    Door,
    Window,
    /// A gap in a wall that the drawing does not name (read from a scan).
    Gap,
}

impl OpeningKind {
    /// The element this mark proposes. Framing answers either with a
    /// header, trimmers, and kings. The door and the window stay different
    /// elements because the architect sees them differently.
    pub fn thing(self) -> ses_building::Thing {
        match self {
            OpeningKind::Door => ses_building::Thing::Door,
            OpeningKind::Window | OpeningKind::Gap => ses_building::Thing::Opening,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WallOpening {
    pub kind: OpeningKind,
    /// From the wall's `a` end along the wall, ft.
    pub at_ft: f64,
    pub width_ft: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanWall {
    pub id: String,
    /// Centerline ends, ft.
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// As drawn, in.
    pub thickness_in: f64,
    /// On the outline of the plan.
    pub exterior: bool,
    pub openings: Vec<WallOpening>,
}

impl PlanWall {
    pub fn length(&self) -> f64 {
        dist(self.a, self.b)
    }

    /// Runs east-west (within 1 degree).
    pub fn is_x(&self) -> bool {
        (self.b[1] - self.a[1]).abs() < 0.0175 * self.length()
    }

    pub fn is_y(&self) -> bool {
        (self.b[0] - self.a[0]).abs() < 0.0175 * self.length()
    }

    /// The stud the drawn thickness suggests (drawn walls are stud depth,
    /// sometimes with the finishes).
    pub fn stud(&self) -> &'static str {
        if self.thickness_in >= 5.0 { "2x6" } else { "2x4" }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }
    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanView {
    pub title: String,
    pub scale_text: String,
    /// Feet of building per point of paper.
    pub ft_per_pt: f64,
    /// Main outline (outer faces of the long exterior walls), ft, with the
    /// south-west corner at 0, 0.
    pub outline: Rect,
    /// Where the outline's south-west corner is on the sheet, pt.
    pub origin_pt: [f64; 2],
    pub walls: Vec<PlanWall>,
    pub stairs: Vec<Rect>,
    pub notes: Vec<String>,
}

impl PlanView {
    pub fn interior(&self) -> impl Iterator<Item = &PlanWall> {
        self.walls.iter().filter(|w| !w.exterior)
    }

    pub fn exterior(&self) -> impl Iterator<Item = &PlanWall> {
        self.walls.iter().filter(|w| w.exterior)
    }
}

/// `SCALE: 1/4" = 1'-0"` → ft of building per pt of paper.
pub fn parse_scale(text: &str) -> Option<f64> {
    let t = text.to_ascii_uppercase();
    let rest = t.split("SCALE").nth(1)?.trim_start_matches([':', ' ']);
    let (paper, real) = rest.split_once('=')?;
    let paper_in = inches(paper.trim().trim_end_matches('"'))?;
    let real_ft = feet(real.trim())?;
    (paper_in > 0.0).then(|| real_ft / (paper_in * 72.0))
}

/// `1/4`, `1 1/2`, `3/16`, `1` → in.
fn inches(s: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in s.split_whitespace() {
        total += match part.split_once('/') {
            Some((n, d)) => n.trim().parse::<f64>().ok()? / d.trim().parse::<f64>().ok()?,
            None => part.parse::<f64>().ok()?,
        };
    }
    Some(total)
}

/// `1'-0"`, `8'`, `1'-6"` → ft.
fn feet(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('"');
    let (f, i) = match s.split_once('\'') {
        Some((f, i)) => (f, i.trim_start_matches('-')),
        None => ("0", s),
    };
    let i = if i.trim().is_empty() { 0.0 } else { inches(i)? };
    Some(f.trim().parse::<f64>().ok()? + i / 12.0)
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

#[derive(Debug, Clone, Copy)]
struct Seg {
    a: [f64; 2],
    b: [f64; 2],
}

impl Seg {
    fn len(&self) -> f64 {
        dist(self.a, self.b)
    }
    fn dir(&self) -> [f64; 2] {
        let l = self.len().max(1e-12);
        [(self.b[0] - self.a[0]) / l, (self.b[1] - self.a[1]) / l]
    }
    fn bbox(&self) -> [f64; 4] {
        [self.a[0].min(self.b[0]), self.a[1].min(self.b[1]), self.a[0].max(self.b[0]), self.a[1].max(self.b[1])]
    }
}

/// A view title that names a plan: "MAIN FLOOR PLAN", or a structural
/// set's "ROOF FRAMING" and "LOFT FRAMING" with no PLAN in them.
fn is_plan_title(t: &str) -> bool {
    let u = t.to_ascii_uppercase();
    u.contains("PLAN") || (u.contains("FRAMING") && u.split_whitespace().count() <= 6)
}

/// Read every plan view on the sheet.
pub fn plans(sheet: &Sheet, layers: &Layers) -> Vec<PlanView> {
    let walls: Vec<Seg> = sheet.segments(|l| layers.is_wall(l)).map(|(a, b, _)| Seg { a, b }).filter(|s| s.len() > 0.5).collect();
    // Plans are clusters of wall lines; a sheet often holds several.
    // Wall lines break at doors and windows, so the reach is wide (8 ft at
    // 1/4" = 1'-0"); separate views on a sheet sit farther apart.
    let mut groups = clusters(&walls, 144.0);
    groups.retain(|g| {
        let bb = bbox_of(g.iter().map(|i| walls[*i]));
        bb[2] - bb[0] > 72.0 && bb[3] - bb[1] > 72.0
    });
    // A view's title is a "... PLAN" text with its scale right under it.
    let scale_under = |t: &crate::pdf::Text| {
        sheet
            .texts
            .iter()
            .filter(|s| s.text.to_ascii_uppercase().contains("SCALE") && (s.at[0] - t.at[0]).abs() < 50.0 && s.at[1] < t.at[1] && t.at[1] - s.at[1] < 4.0 * t.size)
            .find_map(|s| parse_scale(&s.text).map(|k| (s.text.clone(), k)))
    };
    let titles: Vec<(&crate::pdf::Text, Option<(String, f64)>)> =
        sheet.texts.iter().filter(|t| is_plan_title(&t.text) && t.size >= 12.0).map(|t| (t, scale_under(t))).collect();
    let scaled = titles.iter().any(|(_, s)| s.is_some());
    let mut out = Vec::new();
    for g in groups {
        let segs: Vec<Seg> = g.iter().map(|i| walls[*i]).collect();
        let bb = bbox_of(segs.iter().copied());
        // The title under the plan, nearest to it.
        let found = titles
            .iter()
            .filter(|(t, s)| t.at[1] < bb[1] && (s.is_some() || !scaled))
            .min_by(|(a, _), (b, _)| {
                let score = |t: &crate::pdf::Text| (bb[0] - t.at[0]).max(t.at[0] - bb[2]).max(0.0) + (bb[1] - t.at[1]);
                score(a).total_cmp(&score(b))
            });
        let title = found.map(|(t, _)| *t);
        let scale = found.and_then(|(_, s)| s.clone());
        let mut notes = Vec::new();
        let (scale_text, k) = scale.unwrap_or_else(|| {
            notes.push("No scale found under the plan's title; read at 1/4\" = 1'-0\".".into());
            (String::new(), 1.0 / 18.0)
        });
        let in_ft: Vec<Seg> = segs.iter().map(|s| Seg { a: [s.a[0] * k, s.a[1] * k], b: [s.b[0] * k, s.b[1] * k] }).collect();
        let pad = 2.0 / k;
        let near = |p: [f64; 2]| p[0] > bb[0] - pad && p[0] < bb[2] + pad && p[1] > bb[1] - pad && p[1] < bb[3] + pad;
        let marks: Vec<(OpeningKind, Seg)> = sheet
            .segments(|l| layers.is(l, &layers.door) || layers.is(l, &layers.window))
            .filter(|(a, b, _)| near(*a) && near(*b))
            .map(|(a, b, s)| (if layers.is(&s.layer, &layers.door) { OpeningKind::Door } else { OpeningKind::Window }, Seg { a: [a[0] * k, a[1] * k], b: [b[0] * k, b[1] * k] }))
            .collect();
        let mut found = find_walls(&in_ft, &marks, layers.scanned, if layers.sketch { 0.0 } else { 0.25 });
        // Walls drawn as one line all came out as 2x6: two faces another
        // distance apart are the sides of a narrow space between two walls.
        let one = |w: &PlanWall| (w.thickness_in / 12.0 - crate::sketch::DRAWN_ONCE).abs() < 0.005;
        if layers.sketch && found.iter().filter(|w| one(w)).count() * 5 >= found.len() * 4 {
            found.retain(one);
        }
        let (outline, origin) = main_outline(&found);
        for w in &mut found {
            w.a = [w.a[0] - origin[0], w.a[1] - origin[1]];
            w.b = [w.b[0] - origin[0], w.b[1] - origin[1]];
        }
        let stair_segs: Vec<Seg> = sheet
            .segments(|l| layers.may_be_stair(l))
            .filter(|(a, b, _)| near(*a) && near(*b))
            .map(|(a, b, _)| Seg { a: [a[0] * k - origin[0], a[1] * k - origin[1]], b: [b[0] * k - origin[0], b[1] * k - origin[1]] })
            .collect();
        let size = [outline[2] - outline[0], outline[3] - outline[1]];
        let stairs = join_runs(stairs(&stair_segs, size, layers.any_stair));
        out.push(PlanView {
            title: title.map(|t| t.text.trim().to_string()).unwrap_or_else(|| "Plan".into()),
            scale_text,
            ft_per_pt: k,
            outline: Rect { x0: 0.0, y0: 0.0, x1: outline[2] - outline[0], y1: outline[3] - outline[1] },
            origin_pt: [origin[0] / k, origin[1] / k],
            walls: found,
            stairs,
            notes,
        });
    }
    out.sort_by(|a, b| a.origin_pt[0].total_cmp(&b.origin_pt[0]));
    out
}

/// Stairs inside the outline: runs of four or more treads, parallel lines
/// of the same length side by side at a tread's spacing (6 to 14 in).
/// With `strict` (treads looked for on any layer) a run needs five treads
/// 9 to 13 in apart, 2 1/2 to 6 ft long, so shelving and siding are not
/// taken for a stair.
fn stairs(segs: &[Seg], size: [f64; 2], strict: bool) -> Vec<Rect> {
    let (lo_step, hi_step, min_run, min_len, max_len) = if strict { (9.0 / 12.0, 13.0 / 12.0, 5, 2.5, 6.0) } else { (6.0 / 12.0, 14.0 / 12.0, 4, 2.0, f64::MAX) };
    let inside = |p: [f64; 2]| p[0] > -0.1 && p[1] > -0.1 && p[0] < size[0] + 0.1 && p[1] < size[1] + 0.1;
    let mut out = Vec::new();
    for x_treads in [true, false] {
        // Treads running in x step along y, and the other way.
        let mut t: Vec<(f64, f64, f64)> = segs
            .iter()
            .filter(|s| inside(s.a) && inside(s.b) && s.len() > min_len && s.len() < max_len)
            .filter(|s| if x_treads { (s.a[1] - s.b[1]).abs() < 0.02 } else { (s.a[0] - s.b[0]).abs() < 0.02 })
            .map(|s| if x_treads { (s.a[1], s.a[0].min(s.b[0]), s.a[0].max(s.b[0])) } else { (s.a[0], s.a[1].min(s.b[1]), s.a[1].max(s.b[1])) })
            .collect();
        t.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used = vec![false; t.len()];
        for i in 0..t.len() {
            if used[i] {
                continue;
            }
            let mut run = vec![i];
            let mut last = i;
            for j in i + 1..t.len() {
                let step = t[j].0 - t[last].0;
                if step > hi_step {
                    break;
                }
                if step >= lo_step && (t[j].1 - t[i].1).abs() < 0.25 && (t[j].2 - t[i].2).abs() < 0.25 {
                    run.push(j);
                    last = j;
                }
            }
            if run.len() >= min_run {
                for r in &run {
                    used[*r] = true;
                }
                let (lo, hi) = (t[run[0]].0, t[*run.last().unwrap()].0);
                let (a, b) = (t[i].1, t[i].2);
                out.push(if x_treads { Rect { x0: a, y0: lo, x1: b, y1: hi } } else { Rect { x0: lo, y0: a, x1: hi, y1: b } });
            }
        }
    }
    out
}

/// One flight drawn with a break line reads as two runs: join runs that
/// share their width and sit within 2 ft of each other.
fn join_runs(mut r: Vec<Rect>) -> Vec<Rect> {
    let mut i = 0;
    while i < r.len() {
        let mut j = i + 1;
        let mut merged = false;
        while j < r.len() {
            let (a, b) = (&r[i], &r[j]);
            let same_x = (a.x0 - b.x0).abs() < 0.25 && (a.x1 - b.x1).abs() < 0.25 && (a.y0.max(b.y0) - a.y1.min(b.y1)) < 2.0;
            let same_y = (a.y0 - b.y0).abs() < 0.25 && (a.y1 - b.y1).abs() < 0.25 && (a.x0.max(b.x0) - a.x1.min(b.x1)) < 2.0;
            if same_x || same_y {
                let b = r.remove(j);
                let a = &mut r[i];
                *a = Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) };
                merged = true;
            } else {
                j += 1;
            }
        }
        if !merged {
            i += 1;
        }
    }
    r
}

fn bbox_of(segs: impl Iterator<Item = Seg>) -> [f64; 4] {
    segs.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, s| {
        let c = s.bbox();
        [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[2]), b[3].max(c[3])]
    })
}

/// Groups of segments whose boxes come within `gap` of each other.
fn clusters(segs: &[Seg], gap: f64) -> Vec<Vec<usize>> {
    let n = segs.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while p[r] != r {
            p[r] = p[p[r]];
            r = p[r];
        }
        r
    }
    let boxes: Vec<[f64; 4]> = segs.iter().map(Seg::bbox).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| boxes[*a][0].total_cmp(&boxes[*b][0]));
    for (ii, &i) in order.iter().enumerate() {
        for &j in &order[ii + 1..] {
            if boxes[j][0] > boxes[i][2] + gap {
                break;
            }
            let (a, b) = (boxes[i], boxes[j]);
            if a[1] <= b[3] + gap && b[1] <= a[3] + gap {
                let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                if ri != rj {
                    parent[ri] = rj;
                }
            }
        }
    }
    let mut map: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..n {
        let r = find(&mut parent, i);
        map.entry(r).or_default().push(i);
    }
    map.into_values().collect()
}

/// A wall piece: where two parallel wall lines face each other.
#[derive(Debug, Clone, Copy)]
struct Piece {
    /// Unit direction (canonical: x ≥ 0, and y > 0 when x = 0).
    d: [f64; 2],
    /// Offset of the centerline along the normal.
    off: f64,
    s0: f64,
    s1: f64,
    thk: f64,
}

fn canonical(d: [f64; 2]) -> [f64; 2] {
    if d[0] < -1e-3 || (d[0].abs() <= 1e-3 && d[1] < 0.0) { [-d[0], -d[1]] } else { d }
}

/// A wall's two centerline ends.
type Ends = ([f64; 2], [f64; 2]);

fn find_walls(segs: &[Seg], marks: &[(OpeningKind, Seg)], scanned: bool, share: f64) -> Vec<PlanWall> {
    // 1. Pair facing parallel lines.
    let mut pieces: Vec<Piece> = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let d = canonical(s.dir());
        let n = [-d[1], d[0]];
        let (sa, sb) = (s.a[0] * d[0] + s.a[1] * d[1], s.b[0] * d[0] + s.b[1] * d[1]);
        let os = s.a[0] * n[0] + s.a[1] * n[1];
        for t in &segs[i + 1..] {
            let e = canonical(t.dir());
            if (d[0] * e[1] - d[1] * e[0]).abs() > 0.02 {
                continue;
            }
            let ot = t.a[0] * n[0] + t.a[1] * n[1];
            let gap = (ot - os).abs();
            if !(MIN_WALL_THK..=MAX_WALL_THK).contains(&gap) {
                continue;
            }
            let (ta, tb) = (t.a[0] * d[0] + t.a[1] * d[1], t.b[0] * d[0] + t.b[1] * d[1]);
            let lo = sa.min(sb).max(ta.min(tb));
            let hi = sa.max(sb).min(ta.max(tb));
            if hi - lo < 0.2 {
                continue;
            }
            pieces.push(Piece { d, off: (os + ot) / 2.0, s0: lo, s1: hi, thk: gap });
        }
    }
    // A line with partners on both sides pairs with the nearer one: drop a
    // piece that has a thinner piece inside it over the same stretch.
    let keep: Vec<bool> = pieces
        .iter()
        .map(|p| {
            !pieces.iter().any(|q| {
                q.thk < p.thk - 1e-6
                    && (p.d[0] * q.d[1] - p.d[1] * q.d[0]).abs() < 0.02
                    && (q.off - p.off).abs() + q.thk / 2.0 <= p.thk / 2.0 + 1e-6
                    && q.s1.min(p.s1) - q.s0.max(p.s0) > 0.5 * (p.s1 - p.s0)
            })
        })
        .collect();
    let mut pieces: Vec<Piece> = pieces.into_iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| p).collect();
    if scanned {
        pieces = one_partner(pieces);
    }

    // 2. Join pieces along the same centerline; bridge doors, windows and
    // the gaps where a crossing wall breaks one face.
    let mut lines: Vec<Vec<Piece>> = Vec::new();
    for p in pieces {
        match lines.iter_mut().find(|l| {
            let q = l[0];
            (p.d[0] * q.d[1] - p.d[1] * q.d[0]).abs() < 0.02 && (p.off - q.off).abs() < 1.5 / 12.0 && (p.thk - q.thk).abs() < 1.5 / 12.0
        }) {
            Some(l) => l.push(p),
            None => lines.push(vec![p]),
        }
    }
    let mut walls: Vec<(Piece, Vec<WallOpening>)> = Vec::new();
    for mut l in lines {
        l.sort_by(|a, b| a.s0.total_cmp(&b.s0));
        let mut cur = l[0];
        let mut openings = Vec::new();
        let mut wsum = cur.thk * (cur.s1 - cur.s0);
        let mut osum = cur.off * (cur.s1 - cur.s0);
        let mut lsum = cur.s1 - cur.s0;
        let flush = |cur: &Piece, openings: &mut Vec<WallOpening>, wsum: f64, osum: f64, len: f64, walls: &mut Vec<(Piece, Vec<WallOpening>)>| {
            let mut p = *cur;
            p.thk = wsum / len.max(1e-9);
            p.off = osum / len.max(1e-9);
            walls.push((p, std::mem::take(openings)));
        };
        for p in &l[1..] {
            let gap = p.s0 - cur.s1;
            let bridged = if gap <= MAX_WALL_THK + 0.1 {
                Some(None)
            } else if gap > MAX_OPENING {
                None
            } else if scanned {
                (gap >= MIN_GAP && gap <= MAX_GAP).then_some(Some(OpeningKind::Gap))
            } else {
                opening_in(marks, &cur, cur.s1, p.s0).map(Some)
            };
            match bridged {
                Some(kind) => {
                    if let Some(kind) = kind {
                        openings.push(WallOpening { kind, at_ft: cur.s1, width_ft: gap });
                    }
                    let len = p.s1 - p.s0;
                    wsum += p.thk * len;
                    osum += p.off * len;
                    lsum += len;
                    cur.s1 = cur.s1.max(p.s1);
                }
                None => {
                    flush(&cur, &mut openings, wsum, osum, lsum, &mut walls);
                    cur = *p;
                    wsum = p.thk * (p.s1 - p.s0);
                    osum = p.off * (p.s1 - p.s0);
                    lsum = p.s1 - p.s0;
                }
            }
        }
        flush(&cur, &mut openings, wsum, osum, lsum, &mut walls);
    }
    if scanned {
        walls = glazing(walls);
    }
    // An opening at a wall's end (a door at a corner) is still an opening:
    // the wall runs on to the next wall.
    let ends = |p: &Piece| {
        let n = [-p.d[1], p.d[0]];
        let pt = |s: f64| [p.d[0] * s + n[0] * p.off, p.d[1] * s + n[1] * p.off];
        (pt(p.s0), pt(p.s1))
    };
    // 3. Run each end to the centerline of the wall it meets.
    let snapshot: Vec<(Piece, Ends)> = walls.iter().map(|(p, _)| (*p, ends(p))).collect();
    for (w, _) in walls.iter_mut() {
        let n = [-w.d[1], w.d[0]];
        let mut best0: Option<f64> = None;
        let mut best1: Option<f64> = None;
        for (o, (oa, ob)) in &snapshot {
            let cross = w.d[0] * o.d[1] - w.d[1] * o.d[0];
            if cross.abs() < 0.5 {
                continue;
            }
            // Where w's line meets o's centerline, in w's s.
            let on = [-o.d[1], o.d[0]];
            let s = (o.off - n[0] * w.off * on[0] - n[1] * w.off * on[1]) / (w.d[0] * on[0] + w.d[1] * on[1]);
            let p = [w.d[0] * s + n[0] * w.off, w.d[1] * s + n[1] * w.off];
            // That point must be on o (within its thickness past its ends).
            let so = p[0] * o.d[0] + p[1] * o.d[1];
            let (lo, hi) = ((oa[0] * o.d[0] + oa[1] * o.d[1]).min(ob[0] * o.d[0] + ob[1] * o.d[1]), (oa[0] * o.d[0] + oa[1] * o.d[1]).max(ob[0] * o.d[0] + ob[1] * o.d[1]));
            if so < lo - w.thk || so > hi + w.thk {
                continue;
            }
            let reach = o.thk / 2.0 + w.thk + 0.1;
            if s < w.s0 && w.s0 - s <= reach && best0.is_none_or(|b| s > b) {
                best0 = Some(s);
            }
            if s > w.s1 && s - w.s1 <= reach && best1.is_none_or(|b| s < b) {
                best1 = Some(s);
            }
        }
        if let Some(s) = best0 {
            w.s0 = s;
        }
        if let Some(s) = best1 {
            w.s1 = s;
        }
    }
    if scanned {
        walls = connected(walls, share);
    }
    let mut out: Vec<PlanWall> = Vec::new();
    for (p, mut ops) in walls {
        if p.s1 - p.s0 < MIN_WALL_LEN {
            continue;
        }
        let (a, b) = ends(&p);
        // Openings were measured along the line; now from the wall's end.
        for o in &mut ops {
            o.at_ft = (o.at_ft - p.s0).max(0.0);
        }
        out.push(PlanWall { id: String::new(), a, b, thickness_in: (p.thk * 12.0 * 8.0).round() / 8.0, exterior: false, openings: ops });
    }
    // 4. Exterior walls see nothing on one side.
    let n = out.len();
    for i in 0..n {
        let w = &out[i];
        let mid = [(w.a[0] + w.b[0]) / 2.0, (w.a[1] + w.b[1]) / 2.0];
        let d = [(w.b[0] - w.a[0]) / w.length(), (w.b[1] - w.a[1]) / w.length()];
        let nrm = [-d[1], d[0]];
        let blocked = |sign: f64| {
            let r = [nrm[0] * sign, nrm[1] * sign];
            out.iter().enumerate().any(|(j, o)| j != i && ray_hits(mid, r, o.a, o.b, w.thickness_in / 24.0 + 0.05))
        };
        let ext = !blocked(1.0) || !blocked(-1.0);
        out[i].exterior = ext;
    }
    // A wall round a court sees the wall across it; the outdoors still
    // reaches it.
    for i in reached_from_outside(&out) {
        out[i].exterior = true;
    }
    out.sort_by(|a, b| (b.exterior, b.length()).partial_cmp(&(a.exterior, a.length())).unwrap_or(std::cmp::Ordering::Equal));
    for (i, w) in out.iter_mut().enumerate() {
        w.id = format!("W{}", i + 1);
    }
    out
}

/// On a scan, a wall face may also pair with a line just outside it (a
/// window well, a footing edge, a dimension line). Where two pieces share
/// a face over the same stretch, the one farther from the plan's usual
/// wall thickness goes (the shorter one, when they are as near).
fn one_partner(pieces: Vec<Piece>) -> Vec<Piece> {
    let len = |p: &Piece| p.s1 - p.s0;
    let clash = |q: &Piece, p: &Piece| {
        (p.d[0] * q.d[1] - p.d[1] * q.d[0]).abs() < 0.02
            && (q.off - p.off).abs() < (q.thk + p.thk) / 2.0 - 0.5 / 12.0
            && q.s1.min(p.s1) - q.s0.max(p.s0) > 0.5 * len(q)
    };
    // The thickness most of the drawn wall has (to the half inch): the
    // pair nearer it is the wall.
    let mut by_thk: std::collections::BTreeMap<i64, f64> = Default::default();
    for p in &pieces {
        *by_thk.entry((p.thk * 24.0).round() as i64).or_default() += len(p);
    }
    let usual = by_thk.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|(k, _)| *k as f64 / 24.0).unwrap_or(0.5);
    let better = |p: &Piece, q: &Piece| {
        let (dp, dq) = ((p.thk - usual).abs(), (q.thk - usual).abs());
        if (dp - dq).abs() > 1.0 / 12.0 { dp < dq } else { len(p) > len(q) + 1e-6 }
    };
    let drop: Vec<bool> = pieces
        .iter()
        .enumerate()
        .map(|(i, q)| pieces.iter().enumerate().any(|(j, p)| j != i && clash(q, p) && (better(p, q) || (!better(q, p) && j < i))))
        .collect();
    pieces.into_iter().zip(drop).filter(|(_, d)| !d).map(|(p, _)| p).collect()
}

/// On a scan, gaps from this wide to [`MAX_GAP`] in one wall line are
/// openings, ft.
pub const MIN_GAP: f64 = 1.5;
pub const MAX_GAP: f64 = 16.0;

/// A wall piece lying inside a thicker wall's band is the glazing drawn in
/// that wall's window (or a sill line), not a wall: drop it, and call the
/// gap it sits in a window.
fn glazing(walls: Vec<(Piece, Vec<WallOpening>)>) -> Vec<(Piece, Vec<WallOpening>)> {
    let inside = |q: &Piece, p: &Piece| {
        q.thk < p.thk - 1e-6 && (p.d[0] * q.d[1] - p.d[1] * q.d[0]).abs() < 0.02 && (q.off - p.off).abs() + q.thk / 2.0 <= p.thk / 2.0 + 1.0 / 12.0 && q.s0 >= p.s0 - 0.1 && q.s1 <= p.s1 + 0.1
    };
    let drop: Vec<bool> = walls.iter().map(|(q, _)| walls.iter().any(|(p, _)| inside(q, p))).collect();
    let mut out: Vec<(Piece, Vec<WallOpening>)> = Vec::new();
    for (i, (p, mut ops)) in walls.iter().cloned().enumerate() {
        if drop[i] {
            continue;
        }
        for o in ops.iter_mut().filter(|o| o.kind == OpeningKind::Gap) {
            let (g0, g1) = (o.at_ft, o.at_ft + o.width_ft);
            if walls.iter().enumerate().any(|(j, (q, _))| drop[j] && inside(q, &p) && q.s1 > g0 + 0.1 && q.s0 < g1 - 0.1) {
                o.kind = OpeningKind::Window;
            }
        }
        out.push((p, ops));
    }
    out
}

/// Walls of a building meet other walls. Keep the groups of walls that
/// touch (end to centerline), and only groups carrying at least `share` as
/// much wall as the biggest; lone pairs are dimension strings, schedule
/// rows and title block boxes.
fn connected(walls: Vec<(Piece, Vec<WallOpening>)>, share: f64) -> Vec<(Piece, Vec<WallOpening>)> {
    let n = walls.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while p[r] != r {
            p[r] = p[p[r]];
            r = p[r];
        }
        r
    }
    let ends = |p: &Piece| {
        let nr = [-p.d[1], p.d[0]];
        [[p.d[0] * p.s0 + nr[0] * p.off, p.d[1] * p.s0 + nr[1] * p.off], [p.d[0] * p.s1 + nr[0] * p.off, p.d[1] * p.s1 + nr[1] * p.off]]
    };
    // Does an end of `a` reach `b`'s band?
    let touches = |a: &Piece, b: &Piece| {
        let nb = [-b.d[1], b.d[0]];
        ends(a).iter().any(|e| {
            let s = e[0] * b.d[0] + e[1] * b.d[1];
            let o = e[0] * nb[0] + e[1] * nb[1];
            (o - b.off).abs() <= b.thk / 2.0 + a.thk + 0.25 && s >= b.s0 - a.thk - 0.25 && s <= b.s1 + a.thk + 0.25
        })
    };
    for i in 0..n {
        for j in 0..n {
            if i != j && (walls[i].0.d[0] * walls[j].0.d[1] - walls[i].0.d[1] * walls[j].0.d[0]).abs() > 0.5 && touches(&walls[i].0, &walls[j].0) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                if a != b {
                    parent[a] = b;
                }
            }
        }
    }
    let mut size: std::collections::BTreeMap<usize, (f64, usize)> = Default::default();
    for i in 0..n {
        let r = find(&mut parent, i);
        let e = size.entry(r).or_default();
        e.0 += walls[i].0.s1 - walls[i].0.s0;
        e.1 += 1;
    }
    let biggest = size.values().map(|v| v.0).fold(0.0, f64::max);
    let roots: Vec<usize> = (0..n).map(|i| find(&mut parent, i)).collect();
    walls.into_iter().enumerate().filter(|(i, _)| size[&roots[*i]].1 >= 2 && size[&roots[*i]].0 >= share * biggest).map(|(_, w)| w).collect()
}

/// Does a door or window drawing sit in the band of wall `p` between `s0`
/// and `s1`?
fn opening_in(marks: &[(OpeningKind, Seg)], p: &Piece, s0: f64, s1: f64) -> Option<OpeningKind> {
    let n = [-p.d[1], p.d[0]];
    let mut door = false;
    let mut window = false;
    for (k, m) in marks {
        for q in [m.a, m.b, [(m.a[0] + m.b[0]) / 2.0, (m.a[1] + m.b[1]) / 2.0]] {
            let s = q[0] * p.d[0] + q[1] * p.d[1];
            let o = q[0] * n[0] + q[1] * n[1];
            if s > s0 - 0.05 && s < s1 + 0.05 && (o - p.off).abs() <= p.thk / 2.0 + 0.1 {
                match k {
                    OpeningKind::Door => door = true,
                    OpeningKind::Window | OpeningKind::Gap => window = true,
                }
            }
        }
    }
    if window {
        Some(OpeningKind::Window)
    } else if door {
        Some(OpeningKind::Door)
    } else {
        None
    }
}

/// Does the ray from `o` along `r` (starting `skip` out) cross segment a-b?
fn ray_hits(o: [f64; 2], r: [f64; 2], a: [f64; 2], b: [f64; 2], skip: f64) -> bool {
    let e = [b[0] - a[0], b[1] - a[1]];
    let den = r[0] * e[1] - r[1] * e[0];
    if den.abs() < 1e-12 {
        return false;
    }
    let w = [a[0] - o[0], a[1] - o[1]];
    let t = (w[0] * e[1] - w[1] * e[0]) / den;
    let u = (w[0] * r[1] - w[1] * r[0]) / den;
    t > skip && (-1e-6..=1.0 + 1e-6).contains(&u)
}

/// The walls the outdoors reaches on one side only, found by filling the
/// ground round the plan (0.5 ft squares) up to the walls. Empty when the
/// plan is not closed: where walls already known to be exterior are wet on
/// both sides, the fill has leaked in and says nothing.
fn reached_from_outside(walls: &[PlanWall]) -> Vec<usize> {
    const CELL: f64 = 0.5;
    const ROOM: f64 = 2.0;
    let b = walls.iter().flat_map(|w| [w.a, w.b]).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    if walls.is_empty() || b[2] - b[0] > 1000.0 || b[3] - b[1] > 1000.0 {
        return Vec::new();
    }
    let (nx, ny) = ((((b[2] - b[0] + 2.0 * ROOM) / CELL).ceil() as usize).max(1), (((b[3] - b[1] + 2.0 * ROOM) / CELL).ceil() as usize).max(1));
    let cell = |p: [f64; 2]| -> usize {
        let at = |v: f64, lo: f64, n: usize| (((v - lo + ROOM) / CELL).floor().max(0.0) as usize).min(n - 1);
        at(p[1], b[1], ny) * nx + at(p[0], b[0], nx)
    };
    let along = |w: &PlanWall, step: f64| -> Vec<[f64; 2]> {
        let n = (w.length() / step).ceil().max(1.0) as usize;
        (0..=n).map(|i| i as f64 / n as f64).map(|t| [w.a[0] + t * (w.b[0] - w.a[0]), w.a[1] + t * (w.b[1] - w.a[1])]).collect()
    };
    let mut wall = vec![false; nx * ny];
    for w in walls {
        for p in along(w, CELL / 2.0) {
            wall[cell(p)] = true;
        }
    }
    let mut wet = vec![false; nx * ny];
    wet[0] = true;
    let mut todo = vec![0usize];
    while let Some(c) = todo.pop() {
        let (x, y) = (c % nx, c / nx);
        for (ok, n) in [(x > 0, c.wrapping_sub(1)), (x + 1 < nx, c + 1), (y > 0, c.wrapping_sub(nx)), (y + 1 < ny, c + nx)] {
            if ok && !wall[n] && !wet[n] {
                wet[n] = true;
                todo.push(n);
            }
        }
    }
    // How much of a wall is wet on each side.
    let sides = |w: &PlanWall| -> [f64; 2] {
        let l = w.length().max(1e-9);
        let nrm = [-(w.b[1] - w.a[1]) / l, (w.b[0] - w.a[0]) / l];
        let off = w.thickness_in / 24.0 + 1.5 * CELL;
        let pts = along(w, CELL);
        [1.0, -1.0].map(|s| pts.iter().filter(|p| wet[cell([p[0] + s * off * nrm[0], p[1] + s * off * nrm[1]])]).count() as f64 / pts.len() as f64)
    };
    let one_side = |s: [f64; 2]| s[0].max(s[1]) > 0.5 && s[0].min(s[1]) < 0.35;
    let known: Vec<&PlanWall> = walls.iter().filter(|w| w.exterior && w.length() > 3.0).collect();
    let all: f64 = known.iter().map(|w| w.length()).sum();
    let good: f64 = known.iter().filter(|w| one_side(sides(w))).map(|w| w.length()).sum();
    if good < 0.8 * all {
        return Vec::new();
    }
    walls.iter().enumerate().filter(|(_, w)| one_side(sides(w))).map(|(i, _)| i).collect()
}

/// The outline of the long exterior walls, outer faces: bump-outs (a
/// fireplace, a bay) are left out. Returns the box and its south-west
/// corner.
fn main_outline(walls: &[PlanWall]) -> ([f64; 4], [f64; 2]) {
    let ext: Vec<&PlanWall> = walls.iter().filter(|w| w.exterior).collect();
    let all = if ext.is_empty() { walls.iter().collect() } else { ext };
    let span = |ws: &[&PlanWall]| {
        ws.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, w| {
            let t = w.thickness_in / 24.0;
            [b[0].min(w.a[0].min(w.b[0]) - t), b[1].min(w.a[1].min(w.b[1]) - t), b[2].max(w.a[0].max(w.b[0]) + t), b[3].max(w.a[1].max(w.b[1]) + t)]
        })
    };
    let bb = span(&all);
    // Each side is the face carrying the most wall among the faces in the
    // outer part of the plan on that side; a bump-out (a fireplace, an
    // areaway) carries less.
    let side = |x: bool, low: bool| -> f64 {
        let (lo, hi) = if x { (bb[0], bb[2]) } else { (bb[1], bb[3]) };
        let band = 0.3 * (hi - lo);
        let mut faces: Vec<(f64, f64)> = Vec::new();
        for w in all.iter().filter(|w| if x { w.is_y() } else { w.is_x() }) {
            let c = if x { (w.a[0] + w.b[0]) / 2.0 } else { (w.a[1] + w.b[1]) / 2.0 };
            let t = w.thickness_in / 24.0;
            let f = if low { c - t } else { c + t };
            if (low && f > lo + band) || (!low && f < hi - band) {
                continue;
            }
            // Only a wall that looks out that way makes the side: a court's
            // wall looks into the court, at the rest of the plan.
            let mid = [(w.a[0] + w.b[0]) / 2.0, (w.a[1] + w.b[1]) / 2.0];
            let sign = if low { -1.0 } else { 1.0 };
            let out = if x { [sign, 0.0] } else { [0.0, sign] };
            if all.iter().any(|o| !std::ptr::eq(*o, *w) && ray_hits(mid, out, o.a, o.b, t + 0.05)) {
                continue;
            }
            match faces.iter_mut().find(|(x, _)| (x - f).abs() < 0.1) {
                Some(e) => e.1 += w.length(),
                None => faces.push((f, w.length())),
            }
        }
        faces.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(f, _)| f).unwrap_or(if low { lo } else { hi })
    };
    let b = [side(true, true), side(false, true), side(true, false), side(false, false)];
    (b, [b[0], b[1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_on_a_plan_is_an_opening_element() {
        assert_eq!(OpeningKind::Window.thing(), ses_building::Thing::Opening);
        assert_eq!(OpeningKind::Door.thing(), ses_building::Thing::Door);
        assert_eq!(OpeningKind::Window.thing().rank(), ses_building::Rank::Element);
    }

    /// A U: the walls of the court face each other and are outdoors.
    #[test]
    fn the_walls_round_a_court_are_exterior() {
        let w = |a: [f64; 2], b: [f64; 2]| PlanWall { id: String::new(), a, b, thickness_in: 5.5, exterior: false, openings: vec![] };
        let mut u = vec![w([0.0, 0.0], [60.0, 0.0]), w([0.0, 0.0], [0.0, 40.0]), w([60.0, 0.0], [60.0, 40.0]), w([0.0, 40.0], [20.0, 40.0]), w([40.0, 40.0], [60.0, 40.0])];
        u.iter_mut().for_each(|w| w.exterior = true);
        u.extend([w([20.0, 15.0], [20.0, 40.0]), w([40.0, 15.0], [40.0, 40.0]), w([20.0, 15.0], [40.0, 15.0]), w([0.0, 20.0], [20.0, 20.0])]);
        assert_eq!(reached_from_outside(&u), (0..8).collect::<Vec<_>>(), "all but the partition");
        // The court's walls, longer than the ends beside them, do not pull
        // the plan's side in.
        let mut e = u.clone();
        e[5].exterior = true;
        e[6].exterior = true;
        e[2].b = [60.0, 28.0];
        e[6].a = [50.0, 5.0];
        e[6].b = [50.0, 40.0];
        let (o, _) = main_outline(&e);
        assert!((o[2] - 60.0 - 5.5 / 24.0).abs() < 0.01, "{o:?}");
        // Take the front off: the fill gets in, so nothing is claimed.
        u.remove(0);
        assert!(reached_from_outside(&u).is_empty());
    }

    #[test]
    fn layer_names_match_loosely() {
        let l = Layers::default();
        for yes in ["A-WALL", "wall", "flrpln 3 bsmt|wall", "A-WALL-INTR", "WALL"] {
            assert!(l.is(yes, &l.wall), "{yes}");
        }
        for no in ["WALL-HATCH", "wall-future", "A-WALL-PATT", "WINDOW WELL", "ELEC"] {
            assert!(!l.is(no, &l.wall), "{no}");
        }
        assert!(!l.is("WINDOW WELL", &l.window));
    }

    #[test]
    fn a_sheet_names_its_own_wall_layers() {
        let stroke = |layer: &str, a: [f64; 2], b: [f64; 2]| crate::pdf::Stroke { layer: layer.into(), width: 1.0, pieces: vec![vec![a, b]], filled: false, stroked: true };
        let mut sheet = Sheet::default();
        for l in ["A-FLOR-WALL-CMU", "A-WALL-PATT", "A-Dim"] {
            sheet.strokes.push(stroke(l, [0.0, 0.0], [720.0, 0.0]));
        }
        let l = Layers::for_sheet(&sheet);
        assert_eq!(l.own_wall, vec!["A-FLOR-WALL-CMU".to_string()]);
        assert!(l.is_wall("A-FLOR-WALL-CMU") && !l.is_wall("A-WALL-PATT") && !l.is_wall("A-Dim"));
        // No wall name at all: the layer whose lines run in pairs a wall
        // apart (8 in at 1/4" = 1'-0" is 12 pt) is taken.
        let mut sheet = Sheet::default();
        for y in [0.0, 12.0, 300.0, 312.0] {
            sheet.strokes.push(stroke("0", [0.0, y], [720.0, y]));
        }
        sheet.strokes.push(stroke("TEXT", [0.0, 500.0], [720.0, 500.0]));
        assert_eq!(Layers::for_sheet(&sheet).own_wall, vec!["0".to_string()]);
    }

    #[test]
    fn scales_read_from_titles() {
        assert!((parse_scale("SCALE: 1/4\" = 1'-0\"").unwrap() - 1.0 / 18.0).abs() < 1e-12);
        assert!((parse_scale("SCALE: 1/8\" = 1'-0\"").unwrap() - 1.0 / 9.0).abs() < 1e-12);
        assert!((parse_scale("Scale: 1 1/2\" = 1'-0\"").unwrap() - 1.0 / 108.0).abs() < 1e-12);
        assert!(parse_scale("NOT TO SCALE").is_none());
    }

    /// Two rooms side by side, 2x6 outside and a 2x4 between, a door in
    /// the partition.
    #[test]
    fn paired_lines_become_walls() {
        let t6 = 5.5 / 12.0;
        let t4 = 3.5 / 12.0;
        let mut s = Vec::new();
        let mut line = |a: [f64; 2], b: [f64; 2]| s.push(Seg { a, b });
        // Outer faces 0..20 x 0..10, inner faces offset t6.
        line([0.0, 0.0], [20.0, 0.0]);
        line([20.0, 0.0], [20.0, 10.0]);
        line([20.0, 10.0], [0.0, 10.0]);
        line([0.0, 10.0], [0.0, 0.0]);
        line([t6, t6], [20.0 - t6, t6]);
        line([20.0 - t6, t6], [20.0 - t6, 10.0 - t6]);
        line([20.0 - t6, 10.0 - t6], [t6, 10.0 - t6]);
        line([t6, 10.0 - t6], [t6, t6]);
        // Partition at x = 12 with a 3 ft door from y = 2 to 5.
        for (y0, y1) in [(t6, 2.0), (5.0, 10.0 - t6)] {
            line([12.0, y0], [12.0, y1]);
            line([12.0 + t4, y0], [12.0 + t4, y1]);
        }
        let door = [(OpeningKind::Door, Seg { a: [12.0, 2.0], b: [15.0, 5.0] })];
        let w = find_walls(&s, &door, false, 0.25);
        assert_eq!(w.iter().filter(|w| w.exterior).count(), 4, "{w:#?}");
        let part: Vec<&PlanWall> = w.iter().filter(|w| !w.exterior).collect();
        assert_eq!(part.len(), 1, "{w:#?}");
        assert_eq!(part[0].stud(), "2x4");
        assert_eq!(part[0].openings.len(), 1);
        assert_eq!(part[0].openings[0].kind, OpeningKind::Door);
        // The partition runs centerline to centerline of the long walls.
        assert!((part[0].length() - (10.0 - t6)).abs() < 0.05, "{}", part[0].length());
        let (o, _) = main_outline(&w);
        assert!((o[2] - o[0] - 20.0).abs() < 0.02 && (o[3] - o[1] - 10.0).abs() < 0.02, "{o:?}");
    }
}
