//! A detail's section, cut from the drawn model at a junction (ADR 0090).
//!
//! Nothing here is drawn by hand: the members each thing's prototype lays
//! out are boxes in the model's frame; a plane square to the junction's
//! run cuts them. What the plane cuts is drawn cut (a box with both
//! diagonals, the framing convention), what lies just beyond it as an
//! outline, each thing's own body as a dashed envelope (it holds what is
//! not drawn as members, such as sheathing). The detail's own members
//! (blocking) stand on the lower thing at the meeting line, inside the
//! upper one; its values become the notes.

/// A box in the model's frame (quanta), with what it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub thing: String,
    pub label: String,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    /// A sloped member's own eight corners, one side then the other
    /// ([`ses_system::Upright::corners`]); `lo` and `hi` are around them.
    pub corners: Option<[[f64; 3]; 8]>,
}

/// How a piece shows in the section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The plane cuts it.
    Cut,
    /// It lies beyond the plane, within the depth looked at.
    Beyond,
    /// A thing's own body: the outline of what holds the members.
    Envelope,
    /// A member of the detail itself.
    Detail,
}

/// A piece as the section shows it: section coordinates (u across, v
/// up), quanta.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub label: String,
    pub shown: Shown,
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    /// What of a sloped member shows, where that is not the whole box.
    pub outline: Option<Vec<[f64; 2]>>,
}

/// The plane: square to axis `normal` at `at` (quanta); `u` and `v` the
/// other two axes, `v` up when the plane is upright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub normal: usize,
    pub at: f64,
    pub u: usize,
    pub v: usize,
}

impl Plane {
    /// The plane square to the longest run of `meet` (a box where two
    /// ports touch), through its middle.
    pub fn across(meet: &([f64; 3], [f64; 3])) -> Plane {
        let (lo, hi) = meet;
        let run = |k: usize| hi[k] - lo[k];
        let normal = (0..3)
            .max_by(|a, b| run(*a).total_cmp(&run(*b)))
            .unwrap_or(0);
        let (u, v) = match normal {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        Plane {
            normal,
            at: (lo[normal] + hi[normal]) / 2.0,
            u,
            v,
        }
    }

    fn flat(&self, lo: &[f64; 3], hi: &[f64; 3]) -> ([f64; 2], [f64; 2]) {
        ([lo[self.u], lo[self.v]], [hi[self.u], hi[self.v]])
    }
}

/// Members the plane cuts, those within `depth` beyond it, and the
/// envelopes. A member that only touches the plane counts as cut only if
/// the plane is inside it.
pub fn slice(plane: &Plane, members: &[Piece], envelopes: &[Piece], depth: f64) -> Vec<Drawn> {
    let n = plane.normal;
    let mut out = Vec::new();
    for e in envelopes {
        if e.lo[n] <= plane.at && plane.at <= e.hi[n] {
            let (lo, hi) = plane.flat(&e.lo, &e.hi);
            out.push(Drawn {
                label: e.label.clone(),
                shown: Shown::Envelope,
                lo,
                hi,
                outline: None,
            });
        }
    }
    for m in members {
        let shown = if m.lo[n] < plane.at && plane.at < m.hi[n] {
            Shown::Cut
        } else if m.lo[n] >= plane.at && m.lo[n] < plane.at + depth {
            Shown::Beyond
        } else {
            continue;
        };
        let (mut lo, mut hi) = plane.flat(&m.lo, &m.hi);
        let outline = m.corners.as_ref().map(|c| sloped(plane, c, shown == Shown::Cut)).filter(|o| o.len() > 2);
        if let Some(o) = &outline {
            lo = [0, 1].map(|k| o.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
            hi = [0, 1].map(|k| o.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
        }
        out.push(Drawn {
            label: m.label.clone(),
            shown,
            lo,
            hi,
            outline,
        });
    }
    // Beyond first, so what is cut draws over it.
    out.sort_by_key(|d| match d.shown {
        Shown::Envelope => 0,
        Shown::Beyond => 1,
        Shown::Cut => 2,
        Shown::Detail => 3,
    });
    out
}

/// What shows of a sloped member with these `corners`: where the plane goes
/// through it when `cut`, else all of it as seen past the plane.
fn sloped(plane: &Plane, corners: &[[f64; 3]; 8], cut: bool) -> Vec<[f64; 2]> {
    let flat = |p: [f64; 3]| [p[plane.u], p[plane.v]];
    if !cut {
        return hull(corners.map(flat).to_vec());
    }
    let edges = (0..4).flat_map(|i| [(i, (i + 1) % 4), (i + 4, (i + 1) % 4 + 4), (i, i + 4)]);
    let through = edges.filter_map(|(a, b)| {
        let (a, b) = (corners[a], corners[b]);
        let (da, db) = (a[plane.normal] - plane.at, b[plane.normal] - plane.at);
        (da * db < 0.0).then(|| flat([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * da / (da - db))))
    });
    hull(through.collect())
}

/// The outline around `points`, in order.
fn hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    let half = |points: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for p in points {
            while let [.., a, b] = out[..] {
                if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut points.iter().copied());
    out.extend(half(&mut points.iter().rev().copied()));
    out
}

/// Where a detail member of section `w` wide by `d` deep goes: standing
/// on the lower body's top at the meeting, inside the upper body, flush
/// with the meeting line. `lower` and `upper` are the two bodies in
/// section coordinates; `meet_u` the meeting's u.
pub fn stand_on(
    lower: ([f64; 2], [f64; 2]),
    upper: ([f64; 2], [f64; 2]),
    meet_u: f64,
    w: f64,
    d: f64,
) -> ([f64; 2], [f64; 2]) {
    let base = lower.1[1];
    // Into the upper body from the meeting line.
    let mid_upper = (upper.0[0] + upper.1[0]) / 2.0;
    let (u0, u1) = if mid_upper >= meet_u {
        (meet_u, meet_u + w)
    } else {
        (meet_u - w, meet_u)
    };
    ([u0, base], [u1, base + d])
}

/// The section as SVG, `px` wide: what is drawn, then a label per kind of
/// member at the right, the notes under it, and the title.
pub fn svg(
    title: &str,
    drawn: &[Drawn],
    notes: &[String],
    around: ([f64; 2], [f64; 2]),
    px: f64,
) -> String {
    let q = ses_units::length::Q_PER_IN as f64;
    let (lo, hi) = around;
    let (wq, hq) = ((hi[0] - lo[0]).max(q), (hi[1] - lo[1]).max(q));
    let draw_w = px * 0.62;
    let s = draw_w / wq;
    let draw_h = hq * s;
    let m = 24.0;
    let notes_h = 16.0 * notes.len() as f64 + 40.0;
    let h = (draw_h + 2.0 * m).max(20.0 * label_rows(drawn) as f64 + 2.0 * m) + notes_h;
    let x = |u: f64| m + (u - lo[0]) * s;
    let y = |v: f64| m + draw_h - (v - lo[1]) * s;
    let esc = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut o = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {px:.0} {h:.0}\" width=\"{px:.0}\" height=\"{h:.0}\" font-family=\"Arial, sans-serif\" font-size=\"11\">\
<rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>\
<defs><clipPath id=\"win\"><rect x=\"{m}\" y=\"{m}\" width=\"{draw_w:.1}\" height=\"{draw_h:.1}\"/></clipPath></defs><g clip-path=\"url(#win)\">"
    );
    for d in drawn {
        let (x0, x1, y0, y1) = (x(d.lo[0]), x(d.hi[0]), y(d.hi[1]), y(d.lo[1]));
        let (w, hh) = ((x1 - x0).max(0.5), (y1 - y0).max(0.5));
        let style = match d.shown {
            Shown::Envelope => {
                "fill=\"none\" stroke=\"#888\" stroke-width=\"0.8\" stroke-dasharray=\"6 3\""
            }
            Shown::Beyond => "fill=\"none\" stroke=\"#999\" stroke-width=\"0.6\"",
            Shown::Cut => "fill=\"#f4ead8\" stroke=\"#222\" stroke-width=\"1.2\"",
            Shown::Detail => "fill=\"#dcebf7\" stroke=\"#0b5394\" stroke-width=\"1.4\"",
        };
        if let Some(outline) = &d.outline {
            let points: Vec<String> = outline.iter().map(|p| format!("{:.2},{:.2}", x(p[0]), y(p[1]))).collect();
            o += &format!("<polygon points=\"{}\" {style}/>", points.join(" "));
            continue;
        }
        o += &format!(
            "<rect x=\"{x0:.2}\" y=\"{y0:.2}\" width=\"{w:.2}\" height=\"{hh:.2}\" {style}/>"
        );
        if matches!(d.shown, Shown::Cut | Shown::Detail) {
            let c = if d.shown == Shown::Cut {
                "#222"
            } else {
                "#0b5394"
            };
            o += &format!(
                "<path d=\"M{x0:.2} {y0:.2}L{x1:.2} {y1:.2}M{x1:.2} {y0:.2}L{x0:.2} {y1:.2}\" stroke=\"{c}\" stroke-width=\"0.5\"/>"
            );
        }
    }
    o += "</g>";
    // One label per kind of cut member, with a leader to the first one.
    let lx = m + draw_w + 16.0;
    let mut row = 0;
    let mut seen: Vec<&str> = Vec::new();
    let inside = |d: &Drawn| {
        let c = [(d.lo[0] + d.hi[0]) / 2.0, (d.lo[1] + d.hi[1]) / 2.0];
        (0..2).all(|k| lo[k] <= c[k] && c[k] <= hi[k])
    };
    // Highest first, so the leaders do not cross.
    let mut labelled: Vec<&Drawn> = drawn
        .iter()
        .filter(|d| matches!(d.shown, Shown::Cut | Shown::Detail) && inside(d))
        .collect();
    labelled.sort_by(|a, b| (b.lo[1] + b.hi[1]).total_cmp(&(a.lo[1] + a.hi[1])));
    for d in labelled {
        if seen.contains(&d.label.as_str()) {
            continue;
        }
        seen.push(&d.label);
        let ty = m + 12.0 + 20.0 * row as f64;
        let (cx, cy) = (x((d.lo[0] + d.hi[0]) / 2.0), y((d.lo[1] + d.hi[1]) / 2.0));
        let c = if d.shown == Shown::Detail {
            "#0b5394"
        } else {
            "#222"
        };
        o += &format!(
            "<path d=\"M{cx:.1} {cy:.1}L{:.1} {:.1}L{:.1} {:.1}\" fill=\"none\" stroke=\"{c}\" stroke-width=\"0.5\"/><circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"1.6\" fill=\"{c}\"/><text x=\"{lx:.1}\" y=\"{:.1}\" fill=\"{c}\">{}</text>",
            lx - 10.0,
            ty - 4.0,
            lx - 2.0,
            ty - 4.0,
            ty,
            esc(&d.label)
        );
        row += 1;
    }
    let mut ny = h - notes_h + 14.0;
    for n in notes {
        o += &format!("<text x=\"{m}\" y=\"{ny:.1}\">{}</text>", esc(n));
        ny += 16.0;
    }
    o += &format!(
        "<line x1=\"{m}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#222\"/><text x=\"{m}\" y=\"{:.1}\" font-size=\"13\" font-weight=\"bold\">{}</text>",
        h - 26.0,
        px - m,
        h - 26.0,
        h - 10.0,
        esc(title)
    );
    o += "</svg>";
    o
}

fn label_rows(drawn: &[Drawn]) -> usize {
    let mut seen: Vec<&str> = Vec::new();
    for d in drawn
        .iter()
        .filter(|d| matches!(d.shown, Shown::Cut | Shown::Detail))
    {
        if !seen.contains(&d.label.as_str()) {
            seen.push(&d.label);
        }
    }
    seen.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const Q: f64 = ses_units::length::Q_PER_IN as f64;

    fn piece(label: &str, lo: [f64; 3], hi: [f64; 3]) -> Piece {
        Piece {
            thing: "t".into(),
            label: label.into(),
            lo: lo.map(|v| v * Q),
            hi: hi.map(|v| v * Q),
            corners: None,
        }
    }

    #[test]
    fn a_plane_across_a_wall_line_cuts_the_plates_and_sees_the_studs_beyond() {
        // A wall along x, 5 1/2" thick: plates the whole run, studs at 16".
        let mut m = vec![
            piece("2x6 plate", [0.0, 0.0, 0.0], [288.0, 5.5, 1.5]),
            piece("2x6 plate", [0.0, 0.0, 106.125], [288.0, 5.5, 107.625]),
        ];
        for i in 0..19 {
            let x = 16.0 * i as f64;
            m.push(piece("2x6 stud", [x, 0.0, 1.5], [x + 1.5, 5.5, 106.125]));
        }
        let meet = (
            [0.0, 0.0, 109.125].map(|v| v * Q),
            [288.0, 0.0, 109.125].map(|v| v * Q),
        );
        let p = Plane::across(&meet);
        assert_eq!((p.normal, p.u, p.v), (0, 1, 2));
        assert_eq!(p.at / Q, 144.0);
        let d = slice(&p, &m, &[], 24.0 * Q);
        let cut: Vec<_> = d.iter().filter(|d| d.shown == Shown::Cut).collect();
        // 144" is a stud's start (16 x 9): it lies beyond, not cut.
        assert_eq!(cut.len(), 2, "{cut:?}");
        assert_eq!(d.iter().filter(|d| d.shown == Shown::Beyond).count(), 2);
        assert!((cut[0].hi[0] / Q - 5.5).abs() < 1e-9);
        let svg = svg(
            "1 / WALL",
            &d,
            &["note".into()],
            (([-12.0 * Q, -12.0 * Q]), [24.0 * Q, 120.0 * Q]),
            600.0,
        );
        assert!(svg.starts_with("<svg") && svg.contains("2x6 plate") && svg.ends_with("</svg>"));
    }

    #[test]
    fn a_detail_member_stands_on_the_lower_body_inside_the_upper() {
        let wall = ([0.0, 0.0], [5.5, 109.125]);
        let floor = ([0.0, 109.125], [192.0, 121.0]);
        let (lo, hi) = stand_on(wall, floor, 0.0, 1.5, 9.25);
        assert_eq!((lo, hi), ([0.0, 109.125], [1.5, 118.375]));
        // The floor the other way: the member goes the other way.
        let floor = ([-192.0, 109.125], [0.0, 121.0]);
        assert_eq!(stand_on(wall, floor, 0.0, 1.5, 9.25).0[0], -1.5);
    }
}
