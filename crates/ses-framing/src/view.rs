//! The framing plan, drawn to the office's drafting standard. The
//! standard says how each kind of member is drawn (aj: a dashed line for
//! floor joists), so a change of standard redraws every plan.

use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};

use crate::expand::{Framing, Level, MemberKind};

/// How each kind of member is drawn on a framing plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingSpec {
    pub joist: Stroke,
    /// Doubled joists, trimmers and headers.
    pub built_up: Stroke,
    pub rim: Stroke,
    pub blocking: Stroke,
    /// Walls standing on the floor.
    pub wall_above: Stroke,
    /// Draw each ply of a built-up member as its own line.
    pub show_plies: bool,
}

/// The office standard: joists dashed, built-up members and rims solid.
pub const OFFICE: DrawingSpec = DrawingSpec {
    joist: Stroke::Hidden,
    built_up: Stroke::Outline,
    rim: Stroke::Outline,
    blocking: Stroke::Outline,
    wall_above: Stroke::Ground,
    show_plies: true,
};

fn fmt_ft(ft: f64) -> String {
    let total_in = (ft * 12.0 * 4.0).round() / 4.0;
    let feet = (total_in / 12.0).floor();
    let inches = total_in - feet * 12.0;
    let whole = inches.floor();
    let frac = match ((inches - whole) * 4.0).round() as i32 {
        1 => " 1/4",
        2 => " 1/2",
        3 => " 3/4",
        _ => "",
    };
    format!("{feet:.0}'-{whole:.0}{frac}\"")
}

/// The framing plan of `f`.
pub fn framing_plan(f: &Framing, spec: &DrawingSpec) -> View {
    let mut items = Vec::new();
    let o = f.outline;
    for m in &f.members {
        let stroke = match m.kind {
            MemberKind::Joist | MemberKind::Tail => spec.joist,
            MemberKind::Doubled | MemberKind::Trimmer | MemberKind::Header => spec.built_up,
            MemberKind::Rim => spec.rim,
            MemberKind::Blocking => spec.blocking,
            MemberKind::Beam => {
                let (dx, dy) = (m.b[0] - m.a[0], m.b[1] - m.a[1]);
                let len = (dx * dx + dy * dy).sqrt().max(1e-9);
                let (nx, ny) = (-dy / len * 0.15, dx / len * 0.15);
                items.push(Item::Region {
                    id: m.id.clone(),
                    points: vec![[m.a[0] + nx, m.a[1] + ny], [m.b[0] + nx, m.b[1] + ny], [m.b[0] - nx, m.b[1] - ny], [m.a[0] - nx, m.a[1] - ny]],
                    fill: Fill::Structure,
                });
                items.push(Item::Label { id: format!("{}-mark", m.id), at: [(m.a[0] + m.b[0]) / 2.0 + 0.4, (m.a[1] + m.b[1]) / 2.0], text: m.label.clone(), input: None });
                continue;
            }
        };
        if m.plies > 1 && spec.show_plies {
            let (dx, dy) = (m.b[0] - m.a[0], m.b[1] - m.a[1]);
            let len = (dx * dx + dy * dy).sqrt().max(1e-9);
            let gap = 0.06;
            for k in 0..m.plies {
                let off = (k as f64 - (m.plies as f64 - 1.0) / 2.0) * gap * 2.0;
                let (nx, ny) = (-dy / len * off, dx / len * off);
                items.push(Item::Line { a: [m.a[0] + nx, m.a[1] + ny], b: [m.b[0] + nx, m.b[1] + ny], stroke });
            }
        } else {
            items.push(Item::Line { a: m.a, b: m.b, stroke });
        }
    }
    // Walls standing on the floor: both faces, thin, so the joists under
    // them read through.
    for w in &f.walls_above {
        let (a, b) = ([o.x + w.a[0], o.y + w.a[1]], [o.x + w.b[0], o.y + w.b[1]]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-9);
        let h = 1.75 / 12.0;
        let (nx, ny) = (-dy / len * h, dx / len * h);
        for s in [1.0, -1.0] {
            items.push(Item::Line { a: [a[0] + nx * s, a[1] + ny * s], b: [b[0] + nx * s, b[1] + ny * s], stroke: spec.wall_above });
        }
    }
    // The callout across the floor, like a hand-drafted framing plan.
    items.push(Item::Label {
        id: "callout".into(),
        at: [o.x + o.length * 0.25, o.y + o.width * 0.5],
        text: format!("{}: {} @ {}\" o.c.", f.mark, f.section, f.spacing_in),
        input: Some("/system/joist".into()),
    });
    // Bay dimensions along the south edge.
    let mut xs: Vec<f64> = f.members.iter().filter(|m| m.kind == MemberKind::Beam).map(|m| m.a[0]).collect();
    if f.span == crate::spec::Axis::X {
        xs.push(o.x);
        xs.push(o.x + o.length);
        xs.sort_by(f64::total_cmp);
        for (i, p) in xs.windows(2).enumerate() {
            items.push(Item::Dim { id: format!("bay{i}"), a: [p[1], o.y], b: [p[0], o.y], offset: 1.5, text: fmt_ft(p[1] - p[0]), input: None });
        }
    }
    items.push(Item::Dim { id: "length".into(), a: [o.x + o.length, o.y], b: [o.x, o.y], offset: 3.0, text: fmt_ft(o.length), input: None });
    items.push(Item::Dim { id: "width".into(), a: [o.x, o.y], b: [o.x, o.y + o.width], offset: 1.5, text: fmt_ft(o.width), input: None });
    let warnings = f.findings.iter().filter(|x| x.level == Level::Problem).map(|x| x.text.clone()).collect();
    View { id: "framing".into(), title: format!("{} framing plan", f.mark), sketch: Sketch { items, warnings, ..Default::default() } }
}

#[cfg(test)]
mod tests {
    use super::fmt_ft;

    #[test]
    fn feet_and_inches() {
        assert_eq!(fmt_ft(17.0 + 1.25 / 12.0), "17'-1 1/4\"");
        assert_eq!(fmt_ft(38.0), "38'-0\"");
    }
}
