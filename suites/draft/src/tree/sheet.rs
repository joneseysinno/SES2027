//! Sheets in the office style of the Rickert set (A-4, S-1, S-2, SD2):
//! framing plans, elevations and sections, all 2D, at 1/4" = 1'-0", on a
//! 36" x 24" sheet with the title block on the right. Trusses and rafters
//! are single lines. Every number on a sheet is read from the solved tree;
//! a sheet stores nothing.
//!
//! A [`View`] is drawn in world feet (y up). A [`Page`] places views on
//! the paper; [`super::svg`] writes it.

use serde::Serialize;
use ses_criteria::geometry::Side;
use ses_criteria::parts::{Link, PartKind, Placed, Structure};

use super::{Kind, Member, Role, Solved, Tree};
use crate::expr::ft_in;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Path {
    pub pts: Vec<[f64; 2]>,
    pub class: String,
    pub closed: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Text {
    pub at: [f64; 2],
    pub text: String,
    /// Height on paper, inches.
    pub size: f64,
    /// Degrees, counter-clockwise.
    pub rotate: f64,
    /// "start", "middle", "end".
    pub anchor: &'static str,
    pub class: String,
}

/// What is drawn for one node (or "" for notes and dimensions).
#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct Group {
    pub node: String,
    pub paths: Vec<Path>,
    pub texts: Vec<Text>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct View {
    pub title: String,
    pub scale: String,
    pub groups: Vec<Group>,
}

impl View {
    /// World bounds [x0, y0, x1, y1], ft.
    pub fn bounds(&self) -> [f64; 4] {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut take = |p: &[f64; 2]| {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        };
        for g in &self.groups {
            g.paths.iter().flat_map(|p| &p.pts).for_each(&mut take);
            g.texts.iter().map(|t| &t.at).for_each(&mut take);
        }
        if !b[0].is_finite() {
            return [0.0, 0.0, 10.0, 10.0];
        }
        b
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct Page {
    /// "S-1".
    pub number: String,
    /// "FRAMING PLANS".
    pub title: String,
    pub project: String,
    pub subtitle: String,
    /// Paper size, inches.
    pub size: [f64; 2],
    /// Feet of world per inch of paper (48 at 1/4" = 1'-0").
    pub scale: f64,
    /// Views and the paper cell each sits in: [x, y, w, h], inches from the
    /// top left.
    pub views: Vec<(View, [f64; 4])>,
}

/// A text the size of the Rickert notes (3/32").
const NOTE: f64 = 0.09;
const LABEL: f64 = 0.11;

// ---- small drawing helpers -------------------------------------------

#[derive(Default)]
struct Pen {
    g: Group,
}

impl Pen {
    fn new(node: &str) -> Self {
        Pen {
            g: Group {
                node: node.into(),
                ..Default::default()
            },
        }
    }
    fn line(&mut self, a: [f64; 2], b: [f64; 2], class: &str) {
        self.g.paths.push(Path {
            pts: vec![a, b],
            class: class.into(),
            closed: false,
        });
    }
    fn poly(&mut self, pts: Vec<[f64; 2]>, class: &str, closed: bool) {
        self.g.paths.push(Path {
            pts,
            class: class.into(),
            closed,
        });
    }
    fn rect(&mut self, r: [f64; 4], class: &str) {
        let [x0, y0, x1, y1] = r;
        self.poly(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], class, true);
    }
    fn text(
        &mut self,
        at: [f64; 2],
        text: impl Into<String>,
        size: f64,
        rotate: f64,
        anchor: &'static str,
        class: &str,
    ) {
        self.g.texts.push(Text {
            at,
            text: text.into(),
            size,
            rotate,
            anchor,
            class: class.into(),
        });
    }
    fn done(self) -> Group {
        self.g
    }
}

fn fi(ft: f64) -> String {
    ft_in(ft * 12.0)
}

/// A dimension string along x (`horizontal`) or y at `off`, with slash
/// ticks at every station and the length of each piece above the line.
fn dim_string(stations: &[f64], off: f64, horizontal: bool, scale: f64) -> Group {
    let mut p = Pen::new("");
    let mut s: Vec<f64> = stations.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    if s.len() < 2 {
        return p.done();
    }
    let pt = |a: f64, o: f64| if horizontal { [a, o] } else { [o, a] };
    let tick = 0.06 * scale;
    let ext = 0.1 * scale;
    p.line(pt(s[0] - ext, off), pt(s[s.len() - 1] + ext, off), "dim");
    for a in &s {
        let [x, y] = pt(*a, off);
        p.line([x - tick, y - tick], [x + tick, y + tick], "dim tick");
    }
    for w in s.windows(2) {
        let mid = (w[0] + w[1]) / 2.0;
        let gap = 0.05 * scale;
        let at = if horizontal {
            [mid, off + gap]
        } else {
            [off - gap, mid]
        };
        p.text(
            at,
            fi(w[1] - w[0]),
            NOTE,
            if horizontal { 0.0 } else { 90.0 },
            "middle",
            "dim",
        );
    }
    p.done()
}

pub(crate) fn placed<'a>(r: &'a Solved, id: &str) -> Option<&'a Placed> {
    r.parts.placed.get(id)
}

pub(crate) fn rect_of(p: &Placed) -> [f64; 4] {
    [
        p.rect.x,
        p.rect.y,
        p.rect.x + p.rect.length,
        p.rect.y + p.rect.width,
    ]
}

/// The parts an assembly sits on.
pub(crate) fn below(s: &Structure, id: &str) -> Vec<String> {
    s.links
        .iter()
        .find_map(|l| match l {
            Link::On { upper, lower } if upper == id => Some(lower.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// A wall drawn in plan: its outside and inside lines.
pub(crate) fn wall_plan(t: &Tree, r: &Solved, id: &str, class: &str) -> Option<Group> {
    let part = r.structure.part(id)?;
    let PartKind::Wall { side, .. } = part.kind else {
        return None;
    };
    let [x0, y0, x1, y1] = rect_of(placed(r, id)?);
    let th = t.assembly_num(id, "t", 5.5) / 12.0;
    let rect = match side {
        Side::South => [x0, y0, x1, y0 + th],
        Side::North => [x0, y1 - th, x1, y1],
        Side::West => [x0, y0, x0 + th, y1],
        Side::East => [x1 - th, y0, x1, y1],
    };
    let mut p = Pen::new(id);
    p.rect(rect, class);
    Some(p.done())
}

/// A foundation wall in plan: the outer and inner outline.
pub(crate) fn foundation_plan(t: &Tree, r: &Solved, id: &str) -> Option<Group> {
    let [x0, y0, x1, y1] = rect_of(placed(r, id)?);
    let th = t.assembly_num(id, "t", 8.0) / 12.0;
    let mut p = Pen::new(id);
    p.g.paths.push(Path {
        pts: vec![
            [x0, y0],
            [x1, y0],
            [x1, y1],
            [x0, y1],
            [x0, y0],
            [x0 + th, y0 + th],
            [x0 + th, y1 - th],
            [x1 - th, y1 - th],
            [x1 - th, y0 + th],
            [x0 + th, y0 + th],
        ],
        class: "bearing".into(),
        closed: true,
    });
    Some(p.done())
}

pub(crate) fn posts_plan(r: &Solved) -> Vec<Group> {
    let mut out = Vec::new();
    for part in &r.structure.parts {
        if !matches!(part.kind, PartKind::Posts { .. }) {
            continue;
        }
        let Some(at) = placed(r, &part.id) else {
            continue;
        };
        let [x0, y0, x1, y1] = rect_of(at);
        let mut p = Pen::new(&part.id);
        let h = 0.25;
        for st in r.structure.stations(&part.id, &r.parts) {
            let c = if (y1 - y0).abs() < 1e-9 {
                [x0 + st, y0]
            } else {
                [x0, y0 + st]
            };
            p.rect([c[0] - h, c[1] - h, c[0] + h, c[1] + h], "post");
        }
        let _ = x1;
        out.push(p.done());
    }
    out
}

/// A boxed tag ("B2-1") turned to the member.
fn tag(p: &mut Pen, at: [f64; 2], text: &str, vertical: bool) {
    let (w, h) = (text.len() as f64 * 0.3 + 0.6, 0.6);
    let r = if vertical {
        [
            at[0] - h / 2.0,
            at[1] - w / 2.0,
            at[0] + h / 2.0,
            at[1] + w / 2.0,
        ]
    } else {
        [
            at[0] - w / 2.0,
            at[1] - h / 2.0,
            at[0] + w / 2.0,
            at[1] + h / 2.0,
        ]
    };
    p.rect(r, "tag");
    let off = if vertical {
        [at[0] + 0.13, at[1]]
    } else {
        [at[0], at[1] - 0.13]
    };
    p.text(
        off,
        text,
        NOTE * 0.9,
        if vertical { 90.0 } else { 0.0 },
        "middle",
        "tag",
    );
}

fn member_plan(t: &Tree, m: &Member) -> Group {
    let n = t.node(&m.node);
    let mut p = Pen::new(&m.node);
    let line_at = |st: f64| {
        if m.run == 0 {
            ([m.start, st], [m.end, st])
        } else {
            ([st, m.start], [st, m.end])
        }
    };
    match m.kind {
        Kind::Joist | Kind::Truss | Kind::Rafter => {
            let class = match m.kind {
                Kind::Joist => "joist",
                Kind::Truss => "truss",
                _ => "rafter",
            };
            for st in &m.stations {
                let (a, b) = line_at(*st);
                p.line(a, b, class);
            }
        }
        Kind::Beam | Kind::Header => {
            for st in &m.stations {
                p.rect(m.rect_at(*st), "beam");
            }
            if let Some(mark) = n.map(|n| n.mark.as_str()).filter(|s| !s.is_empty()) {
                let st = m.stations[0];
                for f in [0.2, 0.8] {
                    let a = m.start + (m.end - m.start) * f;
                    let at = if m.run == 0 { [a, st] } else { [st, a] };
                    tag(&mut p, at, mark, m.run == 1);
                }
            }
        }
        Kind::Rim | Kind::Plate | Kind::Blocking => {
            for st in &m.stations {
                p.rect(m.rect_at(*st), "rim");
            }
        }
        Kind::Opening => {
            let [x0, y0, x1, y1] = m.envelope();
            p.rect([x0, y0, x1, y1], "open");
            p.line([x0, y0], [x1, y1], "open");
            p.line([x0, y1], [x1, y0], "open");
            if let Some(n) = n {
                p.text(
                    [(x0 + x1) / 2.0, (y0 + y1) / 2.0 + 0.6],
                    n.label().to_uppercase(),
                    NOTE,
                    0.0,
                    "middle",
                    "note",
                );
            }
        }
        _ => {}
    }
    p.done()
}

/// One diagonal callout across `r` with the pattern's call-out on it, the
/// way S-1 and S-2 write "11 7/8" TJI FLOOR JOISTS @ 16" O.C.".
fn span_callout(r: [f64; 4], text: &str) -> Group {
    let mut p = Pen::new("");
    let [x0, y0, x1, y1] = r;
    p.line([x0, y0], [x1, y1], "callout");
    let ang = (y1 - y0).atan2(x1 - x0).to_degrees();
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (nx, ny) = (-(y1 - y0), x1 - x0);
    let len = (nx * nx + ny * ny).sqrt().max(1e-9);
    p.text(
        [mx + nx / len * 0.3, my + ny / len * 0.3],
        text,
        NOTE,
        ang,
        "middle",
        "callout",
    );
    p.done()
}

fn callout_text(t: &Tree, m: &Member, what: &str) -> String {
    let spec = t.node(&m.node).map(|n| n.spec.clone()).unwrap_or_default();
    let sp = m
        .spacing
        .map(|s| format!(" @ {}\" O.C.", trim(s)))
        .unwrap_or_default();
    format!("{} {what}{sp}", spec.to_uppercase())
        .trim()
        .to_string()
}

fn trim(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// ---- views -----------------------------------------------------------

/// A floor framing plan (S-1 "MAIN FLOOR FRAMING PLAN"): the walls it
/// bears on, its rims, joists (dashed, at their stations), flush beams with
/// tags, openings, the posts, one span call-out and dimension strings.
pub fn floor_framing_plan(t: &Tree, r: &Solved, floor: &str, title: &str) -> View {
    let mut v = View {
        title: title.into(),
        scale: "1/4\" = 1'-0\"".into(),
        groups: Vec::new(),
    };
    for id in below(&r.structure, floor) {
        let g = match r.structure.part(&id).map(|p| &p.kind) {
            Some(PartKind::Foundation { .. }) => foundation_plan(t, r, &id),
            Some(PartKind::Wall { .. }) => wall_plan(t, r, &id, "bearing"),
            _ => None,
        };
        v.groups.extend(g);
    }
    let mine: Vec<&Member> = r
        .members
        .values()
        .filter(|m| t.assembly_of(&m.node) == floor && m.role == Role::Structural)
        .collect();
    for m in &mine {
        v.groups.push(member_plan(t, m));
    }
    v.groups.extend(posts_plan(r));
    let Some(at) = placed(r, floor) else { return v };
    let fr = rect_of(at);
    if let Some(j) = mine.iter().find(|m| m.kind == Kind::Joist) {
        v.groups
            .push(span_callout(fr, &callout_text(t, j, "FLOOR JOISTS")));
    }
    // Dimensions: beam lines across the top, overall on the left.
    let mut xs = vec![fr[0], fr[2]];
    for m in mine.iter().filter(|m| m.kind == Kind::Beam && m.run == 1) {
        xs.extend(&m.stations);
    }
    v.groups.push(dim_string(&xs, fr[3] + 3.0, true, 4.0));
    v.groups
        .push(dim_string(&[fr[0], fr[2]], fr[3] + 5.0, true, 4.0));
    v.groups
        .push(dim_string(&[fr[1], fr[3]], fr[0] - 4.0, false, 4.0));
    v.groups.push(legend(fr[2] + 4.0, fr[1]));
    v
}

fn legend(x: f64, y: f64) -> Group {
    let mut p = Pen::new("");
    p.text([x, y + 5.2], "LEGEND", LABEL, 0.0, "start", "label");
    let rows = [
        ("bearing", "BEARING WALL"),
        ("joist", "FLOOR JOISTS"),
        ("beam", "BEAM OR HEADER"),
    ];
    for (i, (class, text)) in rows.iter().enumerate() {
        let yy = y + 4.0 - i as f64 * 1.2;
        if *class == "bearing" || *class == "beam" {
            p.rect([x, yy - 0.2, x + 3.0, yy + 0.2], class);
        } else {
            p.line([x, yy], [x + 3.0, yy], class);
        }
        p.text([x + 3.6, yy - 0.15], *text, NOTE, 0.0, "start", "note");
    }
    p.done()
}

/// The roof framing plan (S-2): the walls under the roof, the roof edges
/// with their overhangs, trusses and rafters as single dashed lines, porch
/// beams with tags, posts and the truss call-out.
pub fn roof_framing_plan(t: &Tree, r: &Solved, title: &str) -> View {
    let mut v = View {
        title: title.into(),
        scale: "1/4\" = 1'-0\"".into(),
        groups: Vec::new(),
    };
    let roofs: Vec<&ses_criteria::parts::Part> = r
        .structure
        .parts
        .iter()
        .filter(|p| matches!(p.kind, PartKind::Roof { .. }))
        .collect();
    for roof in &roofs {
        for id in below(&r.structure, &roof.id) {
            v.groups.extend(wall_plan(t, r, &id, "wall"));
        }
        let Some(at) = placed(r, &roof.id) else {
            continue;
        };
        let [mut x0, mut y0, mut x1, mut y1] = rect_of(at);
        // The edge: overhangs from the roof's own trusses and rafters
        // (their run past the walls), rakes from the part.
        for m in r
            .members
            .values()
            .filter(|m| t.assembly_of(&m.node) == roof.id && m.kind.sloped())
        {
            if m.run == 1 {
                y0 = y0.min(m.start);
                y1 = y1.max(m.end);
            } else {
                x0 = x0.min(m.start);
                x1 = x1.max(m.end);
            }
        }
        if let PartKind::Roof { overhang, .. } = &roof.kind {
            x0 -= overhang.west;
            x1 += overhang.east;
            y0 -= overhang.south;
            y1 += overhang.north;
        }
        let mut p = Pen::new(&roof.id);
        p.rect([x0, y0, x1, y1], "edge");
        v.groups.push(p.done());
    }
    for m in r.members.values().filter(|m| m.kind.sloped()) {
        v.groups.push(member_plan(t, m));
    }
    for part in &r.structure.parts {
        if let (PartKind::Beam { .. }, Some(at)) = (&part.kind, placed(r, &part.id)) {
            let [x0, y0, x1, y1] = rect_of(at);
            let mut p = Pen::new(&part.id);
            let h = 0.25;
            let horizontal = (y1 - y0).abs() < 1e-9;
            let rr = if horizontal {
                [x0, y0 - h, x1, y0 + h]
            } else {
                [x0 - h, y0, x0 + h, y1]
            };
            p.rect(rr, "beam");
            let mark = t
                .assembly
                .get(&part.id)
                .and_then(|m| m.get("mark"))
                .cloned()
                .unwrap_or_default();
            if !mark.is_empty() {
                for f in [0.15, 0.5, 0.85] {
                    let at = if horizontal {
                        [x0 + (x1 - x0) * f, y0 + if y0 > 10.0 { 1.0 } else { -1.0 }]
                    } else {
                        [x0, y0 + (y1 - y0) * f]
                    };
                    tag(&mut p, at, &format!("{mark}-"), !horizontal);
                }
            }
            v.groups.push(p.done());
        }
    }
    v.groups.extend(posts_plan(r));
    // Truss call-out across the main roof.
    if let Some(tr) = r
        .members
        .values()
        .find(|m| m.kind == Kind::Truss && m.stations.len() > 1)
    {
        let env = [tr.lo(), tr.start + 1.0, tr.hi(), tr.end - 1.0];
        v.groups.push(span_callout(env, &callout_text(t, tr, "")));
        // Gable end note with a leader.
        if let Some(g) = r.members.values().find(|m| {
            m.kind == Kind::Truss && m.stations.len() == 1 && m.stations[0] > tr.hi() - 0.1
        }) {
            let mut p = Pen::new(&g.node);
            let at = [g.stations[0], (g.start + g.end) / 2.0 + 3.0];
            let to = [at[0] + 3.0, at[1] + 1.0];
            p.line(at, to, "leader");
            p.text(
                [to[0] + 0.3, to[1] - 0.15],
                "LOWER GABLE END",
                NOTE,
                0.0,
                "start",
                "note",
            );
            p.text(
                [to[0] + 0.3, to[1] - 0.75],
                "TRUSS PER DETAIL H/SD1",
                NOTE,
                0.0,
                "start",
                "note",
            );
            v.groups.push(p.done());
        }
    }
    if let Some(raf) = r
        .members
        .values()
        .find(|m| m.kind == Kind::Rafter && m.stations.len() > 1)
    {
        let mut p = Pen::new("");
        let mid = (raf.start + raf.end) / 2.0;
        let x = (raf.lo() + raf.hi()) / 2.0;
        p.text(
            [x, mid - 0.2],
            callout_text(t, raf, ""),
            NOTE,
            0.0,
            "middle",
            "callout",
        );
        v.groups.push(p.done());
    }
    v
}

/// Datum lines with labels at the left (A-4: RIDGE, TOP OF WALL, TOP OF
/// FLOOR, FINISH GRADE) and the stacked dimensions between them.
fn datums(levels: &mut Vec<(f64, String)>, x0: f64, x1: f64) -> Vec<Group> {
    levels.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    levels.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-3);
    let mut p = Pen::new("");
    for (z, name) in levels.iter() {
        p.line([x0 - 6.0, *z], [x1 + 2.0, *z], "datum");
        p.text(
            [x0 - 5.8, *z + 0.25],
            name.as_str(),
            NOTE,
            0.0,
            "start",
            "note",
        );
    }
    let zs: Vec<f64> = levels.iter().map(|l| l.0).collect();
    let mut out = vec![p.done()];
    out.push(dim_string(&zs, x0 - 7.0, false, 4.0));
    if let (Some(lo), Some(hi)) = (zs.first(), zs.last()) {
        let mut g = dim_string(&[*lo, *hi], x0 - 9.0, false, 4.0);
        for t in &mut g.texts {
            t.text.push('\u{b1}');
        }
        out.push(g);
    }
    out
}

/// A building elevation from a side (A-4). Horizontal is along the face
/// (x for north and south, y for east and west), vertical is height.
pub fn elevation(t: &Tree, r: &Solved, side: Side, title: &str) -> View {
    let mut v = View {
        title: title.into(),
        scale: "1/4\" = 1'-0\"".into(),
        groups: Vec::new(),
    };
    let along_x = matches!(side, Side::South | Side::North);
    // Looking at the north or west face, the drawing is mirrored.
    let flip = matches!(side, Side::North | Side::East);
    let h = |x: f64, y: f64| -> f64 {
        let a = if along_x { x } else { y };
        if flip { -a } else { a }
    };
    let span = |r4: [f64; 4]| -> (f64, f64) {
        let (a, b) = if along_x {
            (h(r4[0], 0.0), h(r4[2], 0.0))
        } else {
            (h(0.0, r4[1]), h(0.0, r4[3]))
        };
        (a.min(b), a.max(b))
    };
    let mut levels: Vec<(f64, String)> = vec![(0.0, "FINISH GRADE".into())];
    let (mut gx0, mut gx1) = (f64::INFINITY, f64::NEG_INFINITY);
    for part in &r.structure.parts {
        let Some(at) = placed(r, &part.id) else {
            continue;
        };
        let (a0, a1) = span(rect_of(at));
        let mut p = Pen::new(&part.id);
        match &part.kind {
            PartKind::Foundation { .. } => {
                // Below grade, dashed, down to the footing.
                let foot = r
                    .structure
                    .parts
                    .iter()
                    .filter(|f| {
                        matches!(f.kind, PartKind::Footing { .. })
                            && below(&r.structure, &part.id).contains(&f.id)
                    })
                    .filter_map(|f| placed(r, &f.id))
                    .map(|f| f.top)
                    .fold(at.bottom, f64::min);
                p.rect([a0, foot, a1, 0.0], "hidden");
                p.rect([a0, 0.0, a1, at.top], "elev");
                gx0 = gx0.min(a0);
                gx1 = gx1.max(a1);
            }
            PartKind::Footing { .. } => p.rect([a0 - 0.5, at.bottom, a1 + 0.5, at.top], "hidden"),
            PartKind::Floor { .. } => {
                p.rect([a0, at.bottom, a1, at.top], "elev");
                levels.push((at.top, "TOP OF FLOOR".into()));
            }
            PartKind::Wall { side: ws, .. } => {
                // Only the walls facing the viewer show as a face.
                if *ws == side {
                    p.rect([a0, at.bottom, a1, at.top], "elev");
                    levels.push((at.top, "TOP OF WALL".into()));
                }
            }
            PartKind::Beam { .. } => {
                p.rect([a0, at.bottom, a1.max(a0 + 0.3), at.top], "elev");
            }
            PartKind::Posts { .. } => {
                let [x0, y0, x1, y1] = rect_of(at);
                for st in r.structure.stations(&part.id, &r.parts) {
                    let c = if (y1 - y0).abs() < 1e-9 {
                        h(x0 + st, y0)
                    } else {
                        h(x0, y0 + st)
                    };
                    p.rect([c - 0.25, at.bottom, c + 0.25, at.top], "elev");
                }
                let _ = x1;
            }
            PartKind::Roof {
                pitch, overhang, ..
            } => {
                // The roof from its trusses or rafters: a gable seen on its
                // eave side is a band from eave to ridge; on its gable end
                // a triangle; a porch roof a sloped band or a slope.
                let ms: Vec<&Member> = r
                    .members
                    .values()
                    .filter(|m| t.assembly_of(&m.node) == part.id && m.kind.sloped())
                    .collect();
                let Some(m) = ms.iter().find(|m| m.stations.len() > 1).or(ms.first()) else {
                    continue;
                };
                let top = &m.profile[0];
                let zs = top.iter().map(|q| q[1]);
                let (zlo, zhi) = zs.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| {
                    (a.min(z), b.max(z))
                });
                let runs_along_view = (m.run == 0) == along_x;
                let rake = |a: f64, b: f64| match side {
                    Side::South | Side::North => (
                        a - overhang.west.max(overhang.east),
                        b + overhang.west.max(overhang.east),
                    ),
                    _ => (
                        a - overhang.south.max(overhang.north),
                        b + overhang.south.max(overhang.north),
                    ),
                };
                if runs_along_view {
                    // Gable end or porch side: the profile itself.
                    let pts: Vec<[f64; 2]> = top
                        .iter()
                        .map(|q| [if flip { -q[0] } else { q[0] }, q[1]])
                        .collect();
                    p.poly(pts.clone(), "roof", false);
                    let thick: Vec<[f64; 2]> = pts.iter().map(|q| [q[0], q[1] - 0.6]).collect();
                    p.poly(thick, "roof", false);
                    if top.len() >= 3 && *pitch > 0.0 {
                        // Pitch triangle on the left slope.
                        let (q0, q1) = (pts[0], pts[1]);
                        let mx = q0[0] + (q1[0] - q0[0]) * 0.55;
                        let my = q0[1] + (q1[1] - q0[1]) * 0.55 + 1.2;
                        let d = if q1[0] > q0[0] { 1.0 } else { -1.0 };
                        p.poly(
                            vec![
                                [mx, my],
                                [mx + d * 1.0, my],
                                [mx + d * 1.0, my + pitch / 12.0],
                            ],
                            "pitch",
                            false,
                        );
                        p.text(
                            [mx + d * 0.5, my + 0.12],
                            "12",
                            NOTE * 0.9,
                            0.0,
                            "middle",
                            "note",
                        );
                        p.text(
                            [mx + d * 1.15, my + pitch / 24.0 - 0.1],
                            trim(*pitch),
                            NOTE * 0.9,
                            0.0,
                            if d > 0.0 { "start" } else { "end" },
                            "note",
                        );
                    }
                } else {
                    let (b0, b1) = rake(a0, a1);
                    p.rect([b0, zlo, b1, zhi], "roof");
                    p.line([b0, zlo + 0.5], [b1, zlo + 0.5], "roof");
                }
                if m.profile.len() > 1 || ms.iter().any(|m| m.kind == Kind::Truss) {
                    levels.push((zhi, "RIDGE".into()));
                }
            }
        }
        if !p.g.paths.is_empty() {
            v.groups.push(p.done());
        }
    }
    // The grade line.
    let mut g = Pen::new("");
    g.line([gx0 - 8.0, 0.0], [gx1 + 8.0, 0.0], "grade");
    v.groups.push(g.done());
    v.groups.extend(datums(&mut levels, gx0, gx1));
    v
}

/// A section cut north-south (or east-west) through the building at `at`
/// ft (SD2 "TYPICAL SECTION"): what the plane cuts is heavy, trusses and
/// rafters are single-line profiles, footings and walls below grade cut.
pub fn section(t: &Tree, r: &Solved, along_y: bool, at: f64, title: &str) -> View {
    let mut v = View {
        title: title.into(),
        scale: "1/4\" = 1'-0\"".into(),
        groups: Vec::new(),
    };
    let cut_axis: u8 = if along_y { 0 } else { 1 };
    let a = |x: f64, y: f64| if along_y { y } else { x };
    for part in &r.structure.parts {
        let Some(pl) = placed(r, &part.id) else {
            continue;
        };
        let [x0, y0, x1, y1] = rect_of(pl);
        let inside = if along_y {
            x0 - 1e-6 <= at && at <= x1 + 1e-6
        } else {
            y0 - 1e-6 <= at && at <= y1 + 1e-6
        };
        let (lo, hi) = (a(x0, y0), a(x1, y1));
        let mut p = Pen::new(&part.id);
        match &part.kind {
            PartKind::Foundation { .. } if inside => {
                let th = t.assembly_num(&part.id, "t", 8.0) / 12.0;
                let bottom = r
                    .structure
                    .parts
                    .iter()
                    .find(|f| {
                        matches!(f.kind, PartKind::Footing { .. })
                            && below(&r.structure, &part.id).contains(&f.id)
                    })
                    .and_then(|f| placed(r, &f.id))
                    .map(|f| f.top)
                    .unwrap_or(pl.bottom);
                p.rect([lo, bottom, lo + th, pl.top], "cut");
                p.rect([hi - th, bottom, hi, pl.top], "cut");
            }
            PartKind::Footing { .. } if inside => {
                p.rect([lo - 0.5, pl.bottom, lo + 1.17, pl.top], "cut");
                p.rect([hi - 1.17, pl.bottom, hi + 0.5, pl.top], "cut");
            }
            PartKind::Wall { side, .. } if inside => {
                let cut = matches!(
                    (side, along_y),
                    (Side::South | Side::North, true) | (Side::East | Side::West, false)
                );
                if cut {
                    let th = t.assembly_num(&part.id, "t", 5.5) / 12.0;
                    let face = match side {
                        Side::South | Side::West => lo,
                        _ => hi - th,
                    };
                    p.rect([face, pl.bottom, face + th, pl.top], "cutwall");
                    // Plates: one bottom, two top.
                    for z in [pl.bottom + 0.125, pl.top - 0.125, pl.top - 0.25] {
                        p.line([face, z], [face + th, z], "thin");
                    }
                }
            }
            PartKind::Beam { .. } => {
                let horizontal = (y1 - y0).abs() < 1e-9;
                if horizontal == along_y {
                    let c = a(x0, y0);
                    p.rect([c - 0.15, pl.bottom, c + 0.15, pl.top], "cut");
                }
            }
            PartKind::Posts { .. } => {
                let horizontal = (y1 - y0).abs() < 1e-9;
                if horizontal == along_y {
                    let c = a(x0, y0);
                    p.rect([c - 0.25, pl.bottom, c + 0.25, pl.top], "beyond");
                }
            }
            _ => {}
        }
        if !p.g.paths.is_empty() {
            v.groups.push(p.done());
        }
    }
    for m in r.members.values() {
        let mut p = Pen::new(&m.node);
        let env = m.envelope();
        let crosses = if along_y {
            env[0] - 1e-6 <= at && at <= env[2] + 1e-6
        } else {
            env[1] - 1e-6 <= at && at <= env[3] + 1e-6
        };
        if !crosses {
            continue;
        }
        let arch = m.role == Role::Architectural;
        if m.kind.sloped() {
            // The member nearest the cut, as single lines.
            if m.run == cut_axis {
                continue;
            }
            for chord in &m.profile {
                p.poly(
                    chord.clone(),
                    if m.kind == Kind::Truss {
                        "truss-line"
                    } else {
                        "rafter-line"
                    },
                    false,
                );
            }
        } else if m.kind.layer() {
            let (lo, hi) = if along_y {
                (env[1], env[3])
            } else {
                (env[0], env[2])
            };
            p.rect(
                [lo, m.z0, hi, m.z1],
                if arch { "finish" } else { "cutthin" },
            );
        } else if m.kind == Kind::Opening {
            continue;
        } else if m.run == cut_axis {
            // Cut across: one small section per station.
            for st in &m.stations {
                p.rect([st - m.b / 2.0, m.z0, st + m.b / 2.0, m.z1], "cut");
            }
        } else {
            // Running along the cut: seen in length (beyond).
            for st in &m.stations {
                let near = (st - at).abs() <= m.b / 2.0 + 1e-6;
                p.rect(
                    [m.start, m.z0, m.end, m.z1],
                    if near { "cut" } else { "beyond" },
                );
            }
        }
        if !p.g.paths.is_empty() {
            v.groups.push(p.done());
        }
    }
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for g in &v.groups {
        for q in g.paths.iter().flat_map(|p| &p.pts) {
            lo = lo.min(q[0]);
            hi = hi.max(q[0]);
        }
    }
    let mut g = Pen::new("");
    g.line([lo - 4.0, 0.0], [hi + 4.0, 0.0], "grade");
    g.text([lo - 3.8, 0.25], "FINISH GRADE", NOTE, 0.0, "start", "note");
    v.groups.push(g.done());
    v
}

// ---- pages -----------------------------------------------------------

pub(crate) fn page(number: &str, title: &str, project: &str, views: Vec<View>, grid: (usize, usize)) -> Page {
    let (w, h) = (36.0, 24.0);
    let usable = (w - 0.5 - 3.4, h - 1.0);
    let (cols, rows) = grid;
    let cw = usable.0 / cols as f64;
    let ch = usable.1 / rows as f64;
    let views = views
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            let (c, rr) = (i % cols, i / cols);
            (v, [0.5 + c as f64 * cw, 0.5 + rr as f64 * ch, cw, ch])
        })
        .collect();
    Page {
        number: number.into(),
        title: title.into(),
        project: project.into(),
        subtitle: String::new(),
        size: [w, h],
        scale: 4.0,
        views,
    }
}

/// The sheet set for a building: A-4 elevations, S-1 floor framing, S-2
/// second floor and roof framing with a typical section.
pub fn sheet_set(t: &Tree, r: &Solved, project: &str) -> Vec<Page> {
    let floors: Vec<(String, String)> = {
        let mut f: Vec<(f64, String, String)> = r
            .structure
            .parts
            .iter()
            .filter(|p| matches!(p.kind, PartKind::Floor { .. }))
            .filter_map(|p| placed(r, &p.id).map(|at| (at.bottom, p.id.clone(), p.name.clone())))
            .collect();
        f.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        f.into_iter().map(|(_, id, name)| (id, name)).collect()
    };
    let title = |name: &str| format!("{} FRAMING PLAN", name.to_uppercase());
    let mut pages = Vec::new();
    let elevations = vec![
        elevation(t, r, Side::South, "FRONT ELEVATION"),
        elevation(t, r, Side::East, "SIDE ELEVATION"),
        elevation(t, r, Side::North, "REAR ELEVATION"),
        elevation(t, r, Side::West, "SIDE ELEVATION"),
    ];
    pages.push(page(
        "A-4",
        "BUILDING ELEVATIONS",
        project,
        elevations,
        (2, 2),
    ));
    let fplans: Vec<View> = floors
        .iter()
        .map(|(id, name)| floor_framing_plan(t, r, id, &title(name)))
        .collect();
    let mut it = fplans.into_iter();
    let first: Vec<View> = it.by_ref().take(2).collect();
    pages.push(page("S-1", "FRAMING PLANS", project, first, (2, 1)));
    let mut second: Vec<View> = it.collect();
    second.push(roof_framing_plan(t, r, "ROOF FRAMING PLAN"));
    let mid_x = r
        .structure
        .parts
        .iter()
        .find(|p| matches!(p.kind, PartKind::Foundation { .. }))
        .and_then(|p| placed(r, &p.id))
        .map(|p| p.rect.x + p.rect.length * 0.25)
        .unwrap_or(5.0);
    let sec = section(t, r, true, mid_x, "TYPICAL SECTION");
    if second.len() < 2 {
        second.push(sec);
        pages.push(page("S-2", "FRAMING PLANS", project, second, (2, 1)));
    } else {
        pages.push(page("S-2", "FRAMING PLANS", project, second, (2, 1)));
        pages.push(page(
            "SD2",
            "SECTIONS & DETAILS",
            project,
            vec![sec],
            (1, 1),
        ));
    }
    pages
}
