//! A drawing set's finds as proposed things in the drawn model (ADR 0096).
//!
//! Each plan's storey becomes a level; each find that is not rejected
//! becomes a thing made from the nearest prototype in the library: one
//! whose kind the find's kind is (by the kind library's is-a), drawn the
//! way the find is shaped (a line by a path, an area by an outline), and
//! the closest in thickness to what was read. A find no prototype fits is
//! named in the notes, never forced. This module only plans: the server
//! draws the plan with the same calls a person's drawing uses.

use std::collections::BTreeMap;

use ses_ports::NodeRef;

use super::{FindPick, FindShape, ScanViewDto, Status, is_layout, storey_of};

/// A prototype a find could be made from.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub proto: String,
    pub kind: String,
    /// `path` or `polygon`.
    pub draw_by: String,
    pub thickness_in: Option<f64>,
    /// A variation of another prototype (the plain one wins a tie).
    pub variation: bool,
}

/// A storey of the set, as a level of the drawn model.
#[derive(Clone, Debug, PartialEq)]
pub struct StoreyLevel {
    pub storey: u32,
    pub name: String,
    /// Above the lowest proposed level.
    pub elevation_in: f64,
    /// No finish floor was read for it: a storey's usual height was used.
    pub assumed: bool,
    /// The views it was read from, whose lines lie under it in 3D.
    pub views: Vec<NodeRef>,
}

/// One find to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub find: NodeRef,
    pub key: String,
    pub storey: u32,
    pub proto: String,
    pub outline: bool,
    /// Inches on the level from its corner. A path is the run's side, so
    /// the drawn thing sits centred on the line that was read.
    pub points_in: Vec<[f64; 2]>,
    /// The same in the set's frame, ft, whatever else is in the set.
    pub points_ft: Vec<[f64; 2]>,
    pub status: Status,
    /// What was read: its kind and thickness, and the prototype nearest
    /// by thickness (the learner's lesson, once a person answers).
    pub kind: String,
    pub thick_in: Option<f64>,
    pub guess: String,
    /// What a person typed that its assembly has a value for: a wall's
    /// height and stud spacing.
    pub values: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Plan {
    pub levels: Vec<StoreyLevel>,
    pub wanted: Vec<Wanted>,
    pub notes: Vec<String>,
    /// How big the levels must be to hold it all, inches.
    pub extent_in: [f64; 2],
    /// A point of the set's frame (ft) is `p * 12 + shift_in` inches on
    /// a level.
    pub shift_in: [f64; 2],
}

/// A storey's height when the set gives no finish floors: a 9'-1 1/8"
/// wall plus a 12 19/32" floor (the starter prototypes).
pub const STOREY_IN: f64 = 109.125 + 12.59375;

/// Thickness read and prototype may differ by this much (inches); past
/// it the find is something else (a concrete wall is not a 2x6 wall).
pub const THICKNESS_SLACK_IN: f64 = 2.0;

/// The nearest prototype for a find of `kind` shaped `outline` and read
/// `thick_in` thick (`None` for an area), by `is_a(find kind, proto kind)`.
pub fn nearest<'a>(
    kind: &str,
    outline: bool,
    thick_in: Option<f64>,
    candidates: &'a [Candidate],
    is_a: &dyn Fn(&str, &str) -> bool,
) -> Result<&'a Candidate, String> {
    let draw_by = if outline { "polygon" } else { "path" };
    let fit: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| c.draw_by == draw_by && is_a(kind, &c.kind))
        .collect();
    if fit.is_empty() {
        return Err(format!(
            "no prototype in the library is a {kind} drawn by {}",
            if outline { "an outline" } else { "a path" }
        ));
    }
    let off = |c: &Candidate| match (thick_in, c.thickness_in) {
        (Some(t), Some(p)) => (t - p).abs(),
        _ => 0.0,
    };
    let best = fit
        .into_iter()
        .min_by(|a, b| {
            off(a)
                .total_cmp(&off(b))
                .then(a.variation.cmp(&b.variation))
                .then(a.proto.cmp(&b.proto))
        })
        .expect("not empty");
    if off(best) > THICKNESS_SLACK_IN {
        return Err(format!(
            "read {:.1}\" thick, and the nearest {kind} prototype ({}) is {:.1}\"",
            thick_in.unwrap_or(0.0),
            best.proto,
            best.thickness_in.unwrap_or(0.0)
        ));
    }
    Ok(best)
}

/// Plan the drawn model for a set: its views, what a person said of each
/// find, the finish floors read (ft, lowest first).
pub fn plan(
    views: &[ScanViewDto],
    picks: &BTreeMap<NodeRef, FindPick>,
    floors_ft: &[f64],
    candidates: &[Candidate],
    is_a: &dyn Fn(&str, &str) -> bool,
    learnt: &dyn Fn(&str, Option<f64>, &str) -> Option<String>,
    // Storeys that need a level for what is drawn another way, and the box
    // of that on plan in the set's frame, ft.
    others: &BTreeMap<u32, [f64; 4]>,
) -> Plan {
    let mut out = Plan::default();
    // Storeys by title (roof plans and the proposal's own layout aside),
    // then untitled views in reading order, as building does.
    let mut storeys: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, v) in views.iter().enumerate() {
        if is_layout(&v.title) {
            continue;
        }
        let s = storey_of(&v.title).map(u32::from).unwrap_or(10 + i as u32);
        if s == 3 {
            continue;
        }
        storeys.entry(s).or_default().push(i);
    }
    struct Raw {
        find: NodeRef,
        key: String,
        storey: u32,
        proto: String,
        outline: bool,
        pts_ft: Vec<[f64; 2]>,
        status: Status,
        kind: String,
        thick_in: Option<f64>,
        guess: String,
        values: Vec<(String, String)>,
    }
    let mut raw: Vec<Raw> = Vec::new();
    let mut misses: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut used: Vec<u32> = Vec::new();
    for (s, list) in &storeys {
        for &i in list {
            let v = &views[i];
            for f in &v.finds {
                let pick = picks.get(&f.id);
                let status = pick.map(|p| p.status).unwrap_or(Status::Unchecked);
                if status == Status::Rejected {
                    continue;
                }
                let kind = pick
                    .map(|p| p.kind.as_str())
                    .filter(|k| !k.is_empty())
                    .unwrap_or(&f.proposed);
                let shape = pick
                    .and_then(|p| p.moved.clone())
                    .unwrap_or_else(|| f.shape.clone());
                let (outline, thick, pts) = match shape {
                    FindShape::Line { a, b, width } => (false, Some(width * 12.0), vec![a, b]),
                    FindShape::Rect { x0, y0, x1, y1 } => {
                        (true, None, vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
                    }
                };
                // A line too short to draw, or a slanted one (runs are square).
                if !outline
                    && (pts[0][0] - pts[1][0]).abs() > 0.01
                    && (pts[0][1] - pts[1][1]).abs() > 0.01
                {
                    misses
                        .entry("slanted, and runs are drawn square".into())
                        .or_default()
                        .push(f.key.clone());
                    continue;
                }
                // What people chose for finds like this one before, when it
                // is a prototype that fits at all.
                let near = nearest(kind, outline, thick, candidates, is_a);
                let guess = near.as_ref().map(|c| c.proto.clone()).unwrap_or_default();
                let chosen = near.map(|c| {
                    learnt(kind, thick, &c.proto)
                        .and_then(|l| {
                            candidates.iter().find(|x| {
                                x.proto == l && x.draw_by == c.draw_by && is_a(kind, &x.kind)
                            })
                        })
                        .map(|x| {
                            if x.proto != c.proto {
                                out.notes.push(format!(
                                    "{} is a {} as before (nearest by thickness: {}).",
                                    f.key, x.proto, c.proto
                                ));
                            }
                            x
                        })
                        .unwrap_or(c)
                });
                match chosen {
                    Ok(c) => {
                        let pts_ft = pts
                            .iter()
                            .map(|p| [p[0] + v.offset[0], p[1] + v.offset[1]])
                            .collect();
                        if !used.contains(s) {
                            used.push(*s);
                        }
                        raw.push(Raw {
                            find: f.id,
                            key: f.key.clone(),
                            storey: *s,
                            proto: c.proto.clone(),
                            outline,
                            pts_ft,
                            status,
                            kind: kind.to_string(),
                            thick_in: thick,
                            guess,
                            values: pick.map(|p| typed(kind, p)).unwrap_or_default(),
                        });
                        // Centre a path on the line read (applied below).
                        if let (false, Some(t)) = (outline, c.thickness_in) {
                            let r = raw.last_mut().expect("pushed");
                            let (a, b) = (r.pts_ft[0], r.pts_ft[1]);
                            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                            if len > 0.0 {
                                let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
                                // The run's own y is d turned a quarter left.
                                let half = t / 24.0;
                                let shift = [d[1] * half, -d[0] * half];
                                r.pts_ft = vec![
                                    [a[0] + shift[0], a[1] + shift[1]],
                                    [b[0] + shift[0], b[1] + shift[1]],
                                ];
                            }
                        }
                    }
                    // The level drawn for its storey stands for it.
                    Err(_) if kind == "foundation" => {}
                    Err(why) => misses.entry(why).or_default().push(f.key.clone()),
                }
            }
        }
    }
    for (why, keys) in misses {
        out.notes
            .push(format!("Not proposed ({why}): {}", keys.join(", ")));
    }
    used.extend(others.keys().filter(|s| storeys.contains_key(s) && !used.contains(s)).copied().collect::<Vec<_>>());
    if used.is_empty() {
        return out;
    }
    // Levels: finish floors, lowest first, to the storeys that have things.
    used.sort();
    let mut floors = floors_ft.iter().copied();
    let mut first: Option<f64> = None;
    let mut last_in = 0.0;
    for (n, s) in used.iter().enumerate() {
        let read = if *s == 0 { None } else { floors.next() };
        let (elevation_in, assumed) = match (read, first) {
            (Some(e), Some(f0)) => ((e - f0) * 12.0, false),
            (Some(e), None) => {
                first = Some(e);
                (if n == 0 { 0.0 } else { last_in + STOREY_IN }, n != 0)
            }
            (None, _) if n == 0 => (0.0, false),
            (None, _) => (last_in + STOREY_IN, true),
        };
        last_in = elevation_in;
        let title = storeys
            .get(s)
            .and_then(|l| l.first())
            .map(|i| views[*i].title.trim().to_string())
            .unwrap_or_default();
        let name = if title.is_empty() {
            format!("Level {}", n + 1)
        } else {
            format!("Level {} ({})", n + 1, title_case(&title))
        };
        let views_of = storeys
            .get(s)
            .map(|l| l.iter().map(|i| views[*i].id).collect())
            .unwrap_or_default();
        out.levels.push(StoreyLevel {
            storey: *s,
            name,
            elevation_in,
            assumed,
            views: views_of,
        });
        if assumed {
            out.notes.push(format!(
                "{}: no finish floor read, so it is {:.0}\" above the one below (assumed).",
                out.levels.last().unwrap().name,
                STOREY_IN
            ));
        }
    }
    // Inches from the set's lowest, leftmost corner, so nothing is below a
    // level's corner.
    let lo = raw
        .iter()
        .flat_map(|r| r.pts_ft.iter())
        .fold([f64::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
    let hi = raw
        .iter()
        .flat_map(|r| r.pts_ft.iter())
        .fold([f64::MIN; 2], |m, p| [m[0].max(p[0]), m[1].max(p[1])]);
    // A little room past the corner for a run's other side.
    let pad = 1.0;
    let boxes = || others.values().filter(|_| raw.is_empty());
    let lo = boxes().fold(lo, |m, b| [m[0].min(b[0]), m[1].min(b[1])]);
    let hi = boxes().fold(hi, |m, b| [m[0].max(b[2]), m[1].max(b[3])]);
    out.extent_in = [
        (hi[0] - lo[0] + 2.0 * pad) * 12.0,
        (hi[1] - lo[1] + 2.0 * pad) * 12.0,
    ];
    out.shift_in = [(pad - lo[0]) * 12.0, (pad - lo[1]) * 12.0];
    let inch = |v: f64| (v * 12.0 * 16.0).round() / 16.0;
    for r in raw {
        out.wanted.push(Wanted {
            find: r.find,
            key: r.key,
            storey: r.storey,
            proto: r.proto,
            outline: r.outline,
            points_in: r
                .pts_ft
                .iter()
                .map(|p| [inch(p[0] - lo[0] + pad), inch(p[1] - lo[1] + pad)])
                .collect(),
            points_ft: r.pts_ft,
            status: r.status,
            kind: r.kind,
            thick_in: r.thick_in,
            guess: r.guess,
            values: r.values,
        });
    }
    out
}

/// What a person typed of a wall, as its assembly's values.
fn typed(kind: &str, p: &FindPick) -> Vec<(String, String)> {
    if kind != "wall" {
        return Vec::new();
    }
    let inches = |key: &str, by: f64| p.value(key)?.trim().parse::<f64>().ok().map(|v| v * by).filter(|v| *v > 3.0).map(|v| format!("{}\"", (v * 1000.0).round() / 1000.0));
    [("height", inches("plate_ft", 12.0)), ("spacing", inches("stud_spacing_in", 1.0))].into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))).collect()
}

fn title_case(t: &str) -> String {
    t.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::FindDto;

    fn find(n: u128, key: &str, kind: &str, shape: FindShape) -> FindDto {
        FindDto {
            id: NodeRef::new(54, n),
            key: key.into(),
            proposed: kind.into(),
            confidence: 0.8,
            why: String::new(),
            shape,
            host: None,
            props: vec![],
            made: None,
        }
    }

    fn view(title: &str, offset: [f64; 2], finds: Vec<FindDto>) -> ScanViewDto {
        ScanViewDto {
            id: NodeRef::new(53, 1),
            sheet: "A1".into(),
            page: 1,
            title: title.into(),
            scale_text: String::new(),
            source: "cad".into(),
            size: [60.0, 40.0],
            notes: vec![],
            lines: vec![],
            finds,
            offset,
            file: String::new(),
        }
    }

    fn library() -> Vec<Candidate> {
        vec![
            Candidate {
                proto: "wall/wood-2x6-16".into(),
                kind: "wall".into(),
                draw_by: "path".into(),
                thickness_in: Some(5.9375),
                variation: false,
            },
            Candidate {
                proto: "wall/wood-2x4-16".into(),
                kind: "wall".into(),
                draw_by: "path".into(),
                thickness_in: Some(3.9375),
                variation: true,
            },
            Candidate {
                proto: "floor/wood-diaphragm".into(),
                kind: "floor".into(),
                draw_by: "polygon".into(),
                thickness_in: None,
                variation: false,
            },
        ]
    }

    fn is_a(k: &str, a: &str) -> bool {
        k == a || k.starts_with(&format!("{a}/"))
    }

    #[test]
    fn the_nearest_prototype_is_the_closest_thickness_of_the_same_kind() {
        let lib = library();
        assert_eq!(
            nearest("wall", false, Some(6.0), &lib, &is_a)
                .unwrap()
                .proto,
            "wall/wood-2x6-16"
        );
        assert_eq!(
            nearest("wall", false, Some(4.5), &lib, &is_a)
                .unwrap()
                .proto,
            "wall/wood-2x4-16"
        );
        assert_eq!(
            nearest("floor/deck", true, None, &lib, &is_a)
                .unwrap()
                .proto,
            "floor/wood-diaphragm"
        );
        let concrete = nearest("wall", false, Some(10.0), &lib, &is_a).unwrap_err();
        assert!(concrete.contains("10.0\""), "{concrete}");
        assert!(nearest("support/footing", false, Some(20.0), &lib, &is_a).is_err());
    }

    #[test]
    fn storeys_become_levels_and_finds_become_centred_runs_and_outlines() {
        let main = view(
            "MAIN FLOOR PLAN",
            [0.0, 0.0],
            vec![
                find(
                    1,
                    "D",
                    "floor",
                    FindShape::Rect {
                        x0: 0.0,
                        y0: 0.0,
                        x1: 30.0,
                        y1: 20.0,
                    },
                ),
                find(
                    2,
                    "W1",
                    "wall",
                    FindShape::Line {
                        a: [0.0, 0.25],
                        b: [30.0, 0.25],
                        width: 0.5,
                    },
                ),
                find(
                    3,
                    "W2",
                    "wall",
                    FindShape::Line {
                        a: [0.0, 0.0],
                        b: [10.0, 10.0],
                        width: 0.5,
                    },
                ),
                find(
                    4,
                    "W3",
                    "wall",
                    FindShape::Line {
                        a: [5.0, 5.0],
                        b: [5.0, 15.0],
                        width: 0.5,
                    },
                ),
                find(
                    5,
                    "F1",
                    "support/footing",
                    FindShape::Line {
                        a: [0.0, 0.0],
                        b: [30.0, 0.0],
                        width: 2.0,
                    },
                ),
            ],
        );
        let upper = view(
            "SECOND FLOOR PLAN",
            [2.0, 0.0],
            vec![find(
                6,
                "W1",
                "wall",
                FindShape::Line {
                    a: [0.0, 0.25],
                    b: [20.0, 0.25],
                    width: 0.33,
                },
            )],
        );
        let roof = view(
            "ROOF PLAN",
            [0.0, 0.0],
            vec![find(
                7,
                "R1",
                "roof",
                FindShape::Rect {
                    x0: 0.0,
                    y0: 0.0,
                    x1: 30.0,
                    y1: 20.0,
                },
            )],
        );
        let mut picks = BTreeMap::new();
        picks.insert(
            NodeRef::new(54, 4),
            FindPick::new(NodeRef::new(54, 4), Status::Rejected, "wall"),
        );
        picks.insert(
            NodeRef::new(54, 2),
            FindPick::new(NodeRef::new(54, 2), Status::Confirmed, "wall"),
        );
        let p = plan(
            &[main, upper, roof],
            &picks,
            &[100.0, 111.0],
            &library(),
            &is_a,
            &|_, _, _| None,
            &BTreeMap::new(),
        );
        assert_eq!(p.levels.len(), 2);
        assert_eq!(
            (p.levels[0].elevation_in, p.levels[1].elevation_in),
            (0.0, 132.0)
        );
        assert!(p.levels[0].name.starts_with("Level 1 (Main Floor Plan)"));
        let keys: Vec<(&str, &str, Status)> = p
            .wanted
            .iter()
            .map(|w| (w.key.as_str(), w.proto.as_str(), w.status))
            .collect();
        assert_eq!(
            keys,
            [
                ("D", "floor/wood-diaphragm", Status::Unchecked),
                ("W1", "wall/wood-2x6-16", Status::Confirmed),
                ("W1", "wall/wood-2x4-16", Status::Unchecked)
            ]
        );
        // W1 read on y = 0.25 ft (3"); the 2x6 run's side is 2 31/32" lower,
        // and everything is shifted by the set's corner less a foot.
        let w1 = &p.wanted[1];
        assert_eq!(w1.points_in[0][0], 12.0);
        assert!(
            (w1.points_in[0][1] - (3.0 - 5.9375 / 2.0 + 12.0)).abs() < 1.0 / 16.0,
            "{:?}",
            w1.points_in
        );
        assert_eq!(p.wanted[2].storey, 2);
        assert_eq!(p.wanted[2].points_in[0][0], 36.0, "the upper plan's offset");
        assert!(
            p.notes
                .iter()
                .any(|n| n.contains("slanted") && n.contains("W2"))
        );
        assert!(p.notes.iter().any(|n| n.contains("F1")));
        assert!(
            !p.notes.iter().any(|n| n.contains("R1")),
            "roof plans are not storeys here"
        );
        // Learnt: walls read near 6" were made 2x4 before.
        let learnt = |k: &str, t: Option<f64>, _: &str| {
            (k == "wall" && t.is_some_and(|t| t > 5.0)).then(|| "wall/wood-2x4-16".to_string())
        };
        let main2 = view(
            "MAIN FLOOR PLAN",
            [0.0, 0.0],
            vec![
                find(
                    1,
                    "D",
                    "floor",
                    FindShape::Rect {
                        x0: 0.0,
                        y0: 0.0,
                        x1: 30.0,
                        y1: 20.0,
                    },
                ),
                find(
                    2,
                    "W1",
                    "wall",
                    FindShape::Line {
                        a: [0.0, 0.25],
                        b: [30.0, 0.25],
                        width: 0.5,
                    },
                ),
            ],
        );
        let p = plan(&[main2], &BTreeMap::new(), &[], &library(), &is_a, &learnt, &BTreeMap::new());
        assert_eq!(p.wanted[1].proto, "wall/wood-2x4-16");
        assert!(p.notes.iter().any(|n| n.contains("as before")));
        // Centred for the 2x4's thickness.
        assert!((p.wanted[1].points_in[0][1] - (3.0 - 3.9375 / 2.0 + 12.0)).abs() < 1.0 / 16.0);
    }
}
