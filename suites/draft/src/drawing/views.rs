//! Discipline views: lenses that filter the placed items, group them into
//! a storey, project them to 2D and give each shape a style class. A view
//! is never stored; it is worked out from the drawing every time.
//!
//! The result is a [`Sheet`], a display list in inches with y up. The SVG
//! writer ([`super::svg`]) and the desktop both draw from it.

use serde::{Deserialize, Serialize};

use super::expr::ft_in;
use super::item::{Category, Draw, Role};
use super::model::{Drawing, Model, Resolved, Solid};
use crate::geom::*;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Discipline {
    #[default]
    Structural,
    Architectural,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    #[default]
    South,
    East,
    North,
    West,
}

impl Face {
    pub const ALL: [Face; 4] = [Face::South, Face::East, Face::North, Face::West];
    pub fn label(self) -> &'static str {
        match self {
            Face::South => "South",
            Face::East => "East",
            Face::North => "North",
            Face::West => "West",
        }
    }
    /// (horizontal on the sheet, toward the viewer) for a world point.
    fn project(self, p: V3) -> ([f64; 2], f64) {
        match self {
            Face::South => ([p[0], p[2]], -p[1]),
            Face::North => ([-p[0], p[2]], p[1]),
            Face::East => ([p[1], p[2]], p[0]),
            Face::West => ([-p[1], p[2]], -p[0]),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewSpec {
    /// A storey seen from above: the structural framing plan (the system
    /// and what holds it up) or the architectural plan (what stands on it,
    /// cut 4 ft above the finished floor).
    Plan {
        storey: String,
        #[serde(default)]
        discipline: Discipline,
        /// Show the walls under the system that hold nothing up.
        #[serde(default)]
        reference: bool,
    },
    Elevation {
        face: Face,
        /// Leave finishes off (structural elevation).
        #[serde(default)]
        structural: bool,
    },
    /// A 3D picture, looking from the south-west and above.
    Iso,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Shape2 {
    pub pts: Vec<V2>,
    /// Style classes ("framing dashed", "cut", "level").
    pub class: String,
    /// An open polyline rather than a closed region.
    #[serde(default)]
    pub open: bool,
}

/// Everything drawn for one placed item (or for the annotations).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Group {
    /// The placed item's id; "" for annotations.
    pub node: String,
    pub name: String,
    pub class: String,
    pub shapes: Vec<Shape2>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Note {
    pub at: V2,
    pub text: String,
    pub class: String,
    /// "start", "middle" or "end".
    pub anchor: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Sheet {
    pub title: String,
    pub groups: Vec<Group>,
    pub notes: Vec<Note>,
    /// min x, min y, max x, max y (inches, y up).
    pub bounds: [f64; 4],
}

impl Sheet {
    fn fit(&mut self) {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut take = |p: &V2| {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        };
        self.groups
            .iter()
            .flat_map(|g| &g.shapes)
            .flat_map(|s| &s.pts)
            .for_each(&mut take);
        self.notes.iter().map(|n| &n.at).for_each(&mut take);
        if !b[0].is_finite() {
            b = [0.0, 0.0, 120.0, 120.0];
        }
        self.bounds = b;
    }
}

/// Andrew's monotone chain; counterclockwise, no repeated last point.
pub fn hull(mut pts: Vec<V2>) -> Vec<V2> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: V2, a: V2, b: V2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower: Vec<V2> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 1e-12
        {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<V2> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 1e-12
        {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Seen from above.
fn footprint(s: &Solid) -> Vec<V2> {
    hull(s.shape.corners().iter().map(|c| [c[0], c[1]]).collect())
}

/// The cut a horizontal plane at `h` makes through a box.
fn cut(s: &Solid, h: f64) -> Option<Vec<V2>> {
    let c = s.shape.corners();
    let edges = [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut pts = Vec::new();
    for (a, b) in edges {
        let (p, q) = (c[a], c[b]);
        if (p[2] - h) * (q[2] - h) <= 0.0 && (p[2] - q[2]).abs() > 1e-12 {
            let t = (h - p[2]) / (q[2] - p[2]);
            pts.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
        }
    }
    let hl = hull(pts);
    (hl.len() >= 3).then_some(hl)
}

fn plan_class(s: &Solid) -> &'static str {
    match s.draw {
        Draw::Dashed => "framing dashed",
        Draw::Shaded => "framing shaded",
        Draw::Line => "framing",
        Draw::Hidden => "hidden",
    }
}

fn support_class(r: &Resolved) -> &'static str {
    match r.category {
        Category::Wall => "support wall",
        Category::Beam => "support beam",
        Category::Post => "support post",
        Category::Footing => "support footing",
        _ => "support",
    }
}

fn outline(r: &Resolved, class: &str) -> Shape2 {
    let b = r.plan;
    Shape2 {
        pts: vec![
            [b.min[0], b.min[1]],
            [b.max[0], b.min[1]],
            [b.max[0], b.max[1]],
            [b.min[0], b.max[1]],
        ],
        class: class.into(),
        open: false,
    }
}

/// Draw a view of the drawing.
pub fn sheet(d: &Drawing, m: &Model, spec: &ViewSpec) -> Result<Sheet, String> {
    let mut sh = match spec {
        ViewSpec::Plan {
            storey,
            discipline,
            reference,
        } => plan(d, m, storey, *discipline, *reference)?,
        ViewSpec::Elevation { face, structural } => elevation(d, m, *face, *structural),
        ViewSpec::Iso => iso(m),
    };
    sh.fit();
    Ok(sh)
}

fn plan(
    d: &Drawing,
    m: &Model,
    storey: &str,
    disc: Discipline,
    reference: bool,
) -> Result<Sheet, String> {
    let st = m
        .storeys(d)
        .into_iter()
        .find(|s| s.id == storey)
        .ok_or("That storey is not in the drawing")?;
    let h = m.get(&st.id).ok_or("That storey is not in the drawing")?;
    let mut sh = Sheet::default();
    match disc {
        Discipline::Structural => {
            sh.title = format!("{}: framing and what holds it up", st.name);
            // The system's own framing, office spec styles.
            let mut shapes = vec![outline(h, "outline")];
            for s in h
                .solids
                .iter()
                .filter(|s| s.role == Role::Structural && s.draw != Draw::Hidden)
            {
                shapes.push(Shape2 {
                    pts: footprint(s),
                    class: plan_class(s).into(),
                    open: false,
                });
            }
            sh.groups.push(Group {
                node: h.id.clone(),
                name: h.name.clone(),
                class: "system".into(),
                shapes,
            });
            for id in &st.supports {
                let Some(r) = m.get(id) else { continue };
                let shapes = r
                    .solids
                    .iter()
                    .filter(|s| s.role == Role::Structural)
                    .map(|s| Shape2 {
                        pts: footprint(s),
                        class: support_class(r).into(),
                        open: false,
                    })
                    .collect();
                sh.groups.push(Group {
                    node: r.id.clone(),
                    name: r.name.clone(),
                    class: "bearing".into(),
                    shapes,
                });
            }
            if reference {
                for id in &st.reference {
                    let Some(r) = m.get(id) else { continue };
                    let shapes = r
                        .solids
                        .iter()
                        .filter(|s| s.role == Role::Structural)
                        .map(|s| Shape2 {
                            pts: footprint(s),
                            class: "reference".into(),
                            open: false,
                        })
                        .collect();
                    sh.groups.push(Group {
                        node: r.id.clone(),
                        name: r.name.clone(),
                        class: "reference".into(),
                        shapes,
                    });
                }
            }
            // Supports first so the system's dashed framing reads on top.
            sh.groups.rotate_left(1);
        }
        Discipline::Architectural => {
            let ff = h.finished_top;
            let cut_at = ff + 48.0;
            sh.title = format!("{}: plan cut 4'-0\" above the finished floor", st.name);
            sh.groups.push(Group {
                node: h.id.clone(),
                name: h.name.clone(),
                class: "system".into(),
                shapes: vec![outline(h, "floor")],
            });
            for id in &st.on_it {
                let Some(r) = m.get(id) else { continue };
                let mut shapes = Vec::new();
                for s in &r.solids {
                    let b = s.shape.bounds();
                    let fin = if s.role == Role::Finish {
                        " finish"
                    } else {
                        ""
                    };
                    if b.min[2] <= cut_at && b.max[2] >= cut_at {
                        if let Some(c) = cut(s, cut_at) {
                            shapes.push(Shape2 {
                                pts: c,
                                class: format!("cut{fin}"),
                                open: false,
                            });
                        }
                    } else if b.max[2] < cut_at {
                        shapes.push(Shape2 {
                            pts: footprint(s),
                            class: format!("below{fin}"),
                            open: false,
                        });
                    }
                }
                sh.groups.push(Group {
                    node: r.id.clone(),
                    name: r.name.clone(),
                    class: "arch".into(),
                    shapes,
                });
            }
        }
    }
    let b = h.plan;
    if !b.is_empty() {
        sh.notes.push(Note {
            at: [b.min[0], b.max[1] + 18.0],
            text: format!("{}  T.O. {}", st.name, ft_in(st.top)),
            class: "label".into(),
            anchor: "start".into(),
        });
        sh.notes.push(Note {
            at: [(b.min[0] + b.max[0]) / 2.0, b.min[1] - 24.0],
            text: ft_in(b.max[0] - b.min[0]),
            class: "dim".into(),
            anchor: "middle".into(),
        });
        sh.groups.push(Group {
            node: String::new(),
            name: "Dimensions".into(),
            class: "annotation".into(),
            shapes: vec![Shape2 {
                pts: vec![[b.min[0], b.min[1] - 14.0], [b.max[0], b.min[1] - 14.0]],
                class: "dimline".into(),
                open: true,
            }],
        });
    }
    Ok(sh)
}

fn elevation(d: &Drawing, m: &Model, face: Face, structural: bool) -> Sheet {
    let mut sh = Sheet {
        title: format!(
            "{} elevation{}",
            face.label(),
            if structural { " (structural)" } else { "" }
        ),
        ..Default::default()
    };
    // Painter's order: farthest solids first.
    let mut all: Vec<(f64, &Resolved, &Solid)> = Vec::new();
    for r in &m.items {
        for s in &r.solids {
            if structural && s.role != Role::Structural {
                continue;
            }
            let c = s.shape.corners();
            let near = c
                .iter()
                .map(|p| face.project(*p).1)
                .fold(f64::NEG_INFINITY, f64::max);
            all.push((near, r, s));
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for (_, r, s) in &all {
        let pts: Vec<V2> = s
            .shape
            .corners()
            .iter()
            .map(|p| face.project(*p).0)
            .collect();
        pts.iter().for_each(|p| {
            lo = lo.min(p[0]);
            hi = hi.max(p[0]);
        });
        let class = if s.role == Role::Finish {
            "elev finish"
        } else {
            "elev"
        };
        let shape = Shape2 {
            pts: hull(pts),
            class: class.into(),
            open: false,
        };
        // Keep runs of one item in one group so a click picks the item.
        match sh.groups.last_mut() {
            Some(g) if g.node == r.id => g.shapes.push(shape),
            _ => sh.groups.push(Group {
                node: r.id.clone(),
                name: r.name.clone(),
                class: "item".into(),
                shapes: vec![shape],
            }),
        }
    }
    if lo.is_finite() {
        // The story pole: each storey's structural top, and the building.
        let mut lines = Vec::new();
        let x1 = hi + 24.0;
        // Storeys that top out at one height share a line and a label.
        let mut tops: Vec<(f64, Vec<String>)> = Vec::new();
        for st in m.storeys(d) {
            match tops.iter_mut().find(|(t, _)| (t - st.top).abs() < 0.0625) {
                Some((_, names)) => names.push(st.name.clone()),
                None => tops.push((st.top, vec![st.name.clone()])),
            }
        }
        for (top, names) in tops {
            lines.push(Shape2 {
                pts: vec![[lo - 12.0, top], [x1, top]],
                class: "level".into(),
                open: true,
            });
            sh.notes.push(Note {
                at: [x1 + 6.0, top + 3.0],
                text: format!("{}  T.O. {}", names.join(", "), ft_in(top)),
                class: "level".into(),
                anchor: "start".into(),
            });
        }
        if let Some((b, t)) = m.height() {
            lines.push(Shape2 {
                pts: vec![[lo - 30.0, b], [lo - 30.0, t]],
                class: "dimline".into(),
                open: true,
            });
            sh.notes.push(Note {
                at: [lo - 36.0, (b + t) / 2.0],
                text: format!("Height {}", ft_in(t - b)),
                class: "dim".into(),
                anchor: "end".into(),
            });
        }
        sh.groups.push(Group {
            node: String::new(),
            name: "Levels".into(),
            class: "annotation".into(),
            shapes: lines,
        });
    }
    sh
}

/// Screen axes for the 3D picture: the viewer stands to the south-west,
/// above (toward -x, -y, +z).
const VIEW: V3 = [-0.577_350_269, -0.577_350_269, 0.577_350_269];

fn iso_xy(p: V3) -> V2 {
    let e1 = [
        std::f64::consts::FRAC_1_SQRT_2,
        -std::f64::consts::FRAC_1_SQRT_2,
        0.0,
    ];
    let e2 = [0.408_248_29, 0.408_248_29, 0.816_496_58];
    [dot(p, e1), dot(p, e2)]
}

fn iso(m: &Model) -> Sheet {
    let mut sh = Sheet {
        title: "3D view from the south-west".into(),
        ..Default::default()
    };
    // Painter's order by solid (boxes read better whole than face by face).
    let mut solids: Vec<(f64, &Resolved, &Solid)> = Vec::new();
    for r in &m.items {
        for s in &r.solids {
            let c = s.shape.corners();
            let mid = scale(c.iter().fold([0.0; 3], |a, p| add(a, *p)), 0.125);
            solids.push((dot(mid, VIEW), r, s));
        }
    }
    solids.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, r, s) in solids {
        let fin = if s.role == Role::Finish {
            " finish"
        } else {
            ""
        };
        for (quad, n) in s.shape.faces() {
            if dot(n, VIEW) <= 1e-9 {
                continue;
            }
            let shade = if n[2] > 0.5 {
                "f-top"
            } else if n[0].abs() > n[1].abs() {
                "f-x"
            } else {
                "f-y"
            };
            let shape = Shape2 {
                pts: quad.iter().map(|p| iso_xy(*p)).collect(),
                class: format!("face {shade}{fin}"),
                open: false,
            };
            match sh.groups.last_mut() {
                Some(g) if g.node == r.id => g.shapes.push(shape),
                _ => sh.groups.push(Group {
                    node: r.id.clone(),
                    name: r.name.clone(),
                    class: "item".into(),
                    shapes: vec![shape],
                }),
            }
        }
    }
    sh
}
