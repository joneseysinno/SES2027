//! Adding what the reader missed (ADR 0173): any member or assembly, drawn
//! on the plan. Each tool says what a drag or a click makes; the ends are
//! snapped to the drawing before they get here. Plain geometry in the
//! view's own frame, ft.

use ses_ports::NodeRef;

use super::{AddFind, FindDto, FindPick, FindShape, Status, frame};

/// How a tool is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Draws {
    /// Dragged end to end, this wide, ft.
    Line(f64),
    /// Dragged corner to corner.
    Area,
    /// Clicked: a square this big, ft.
    Dot(f64),
    /// Clicked in a wall (this wide, ft), or dragged along it.
    InWall(f64),
    /// Clicked on a door or a window.
    OverOpening,
}

/// Where framing goes once drawn (ADR 0060).
#[derive(Debug, Clone, Copy, PartialEq)]
enum On {
    Plan,
    /// Over this plan's walls: the floor above, or the roof.
    Over,
    /// On this plan's walls.
    Walls,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tool {
    pub label: &'static str,
    pub kind: &'static str,
    pub draws: Draws,
    /// The heading it is under.
    pub group: &'static str,
    on: On,
}

const fn t(group: &'static str, label: &'static str, kind: &'static str, draws: Draws, on: On) -> Tool {
    Tool { label, kind, draws, group, on }
}

pub const TOOLS: &[Tool] = &[
    t("Walls", "Wall", "wall", Draws::Line(5.5 / 12.0), On::Plan),
    t("Walls", "Foundation wall", "support/stem-wall", Draws::Line(8.0 / 12.0), On::Plan),
    t("Walls", "Door", "filler/door", Draws::InWall(3.0), On::Plan),
    t("Walls", "Window", "filler/window", Draws::InWall(3.0), On::Plan),
    t("Framing", "Beam", "member/beam", Draws::Line(frame::BEAM_WIDTH_FT), On::Walls),
    t("Framing", "Header", "member/beam/header", Draws::OverOpening, On::Plan),
    t("Framing", "Post", "member/column/post", Draws::Dot(5.5 / 12.0), On::Plan),
    t("Framing", "Trusses", "member/truss", Draws::Area, On::Over),
    t("Framing", "Joists", "member/beam/joist", Draws::Area, On::Over),
    t("Framing", "Rafters", "member/beam/rafter", Draws::Area, On::Over),
    t("Foundation", "Footing", "support/footing", Draws::Line(1.5), On::Plan),
    t("Foundation", "Pad", "support/footing", Draws::Dot(2.0), On::Plan),
    t("Foundation", "Hold-down", "hardware/hold-down", Draws::Dot(0.5), On::Plan),
    t("Areas", "Floor", "floor", Draws::Area, On::Plan),
    t("Areas", "Roof", "roof", Draws::Area, On::Plan),
    t("Areas", "Deck", "floor/deck", Draws::Area, On::Plan),
    t("Areas", "Floor opening", "void/opening", Draws::Area, On::Plan),
];

impl Tool {
    /// What to do with it, in words.
    pub fn how(&self) -> &'static str {
        match self.draws {
            Draws::Line(_) => "Drag from one end to the other. It snaps to the drawing.",
            Draws::Area => "Drag from corner to corner. It snaps to the drawing.",
            Draws::Dot(_) => "Click where its middle is.",
            Draws::InWall(_) => "Click in a wall, or drag along it from jamb to jamb.",
            Draws::OverOpening => "Click the door or window it goes over.",
        }
    }
}

/// The plans framing drawn on a view belongs to: over its walls, on them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plans {
    pub over: String,
    pub walls: String,
}

/// A drag made square: the longer way wins.
pub fn square(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    if (b[0] - a[0]).abs() >= (b[1] - a[1]).abs() { [b[0], a[1]] } else { [a[0], b[1]] }
}

/// Where a find is now: moved, or as read.
pub fn now(f: &FindDto, p: &FindPick) -> FindShape {
    p.moved.clone().unwrap_or_else(|| f.shape.clone())
}

/// How far `p` is from a find, ft: 0 inside its box.
fn off(s: &FindShape, p: [f64; 2]) -> f64 {
    let b = s.bounds();
    (b[0] - p[0]).max(p[0] - b[2]).max(0.0).hypot((b[1] - p[1]).max(p[1] - b[3]).max(0.0))
}

/// The nearest live find within `reach` of `p` that `is`.
pub fn nearest<'a>(finds: &'a [(FindDto, FindPick)], p: [f64; 2], reach: f64, is: impl Fn(&str) -> bool) -> Option<&'a (FindDto, FindPick)> {
    finds
        .iter()
        .filter(|(_, k)| k.status != Status::Rejected && is(&k.kind))
        .map(|x| (off(&now(&x.0, &x.1), p), x))
        .filter(|(d, _)| *d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, x)| x)
}

fn is_wall(k: &str) -> bool {
    matches!(k, "wall" | "support/stem-wall")
}

/// What `tool` makes of a drag from `a` to `b` (the same point: a click).
/// `word` is its mark, size or product, where the person gave one.
pub fn make(tool: &Tool, view: NodeRef, a: [f64; 2], b: [f64; 2], word: &str, plans: &Plans, finds: &[(FindDto, FindPick)]) -> Result<AddFind, String> {
    let add = |shape: FindShape, host: Option<NodeRef>| {
        let plan = match tool.on {
            On::Plan => None,
            On::Over => Some(plans.over.clone()),
            On::Walls => Some(plans.walls.clone()),
        };
        let key = super::fields::words_for(tool.kind).map(|w| w.key);
        let mut props: Vec<(String, String)> = key.filter(|_| !word.trim().is_empty()).map(|k| (k.to_string(), word.trim().to_string())).into_iter().collect();
        if tool.kind == "support/footing" {
            let d = shape.bounds();
            let (form, w) = match &shape {
                FindShape::Rect { .. } => ("spread", d[2] - d[0]),
                FindShape::Line { width, .. } => ("continuous", *width),
            };
            props.push(("form".into(), form.into()));
            props.push(("width_in".into(), format!("{}", (w * 12.0 * 100.0).round() / 100.0)));
        }
        AddFind { view, kind: tool.kind.into(), host, shape, plan: plan.filter(|p| !p.is_empty()), props }
    };
    match tool.draws {
        Draws::Line(usual) => {
            let b = square(a, b);
            if (b[0] - a[0]).hypot(b[1] - a[1]) < 1.0 {
                return Err(tool.how().into());
            }
            // Low end first, as the reader has them.
            let (a, b) = if b[0] + b[1] < a[0] + a[1] { (b, a) } else { (a, b) };
            // As thick as the wall it carries on from.
            let width = nearest(finds, a, 0.3, |k| k == tool.kind).or_else(|| nearest(finds, b, 0.3, |k| k == tool.kind)).and_then(|(f, p)| match now(f, p) {
                FindShape::Line { width, .. } if is_wall(tool.kind) => Some(width),
                _ => None,
            });
            Ok(add(FindShape::Line { a, b, width: width.unwrap_or(usual) }, None))
        }
        Draws::Area => {
            let r = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
            if r[2] - r[0] < 1.0 || r[3] - r[1] < 1.0 {
                return Err(tool.how().into());
            }
            Ok(add(FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] }, None))
        }
        Draws::Dot(size) => {
            let h = size / 2.0;
            let host = if tool.kind == "hardware/hold-down" {
                Some(nearest(finds, a, 2.0, is_wall).ok_or("A hold-down goes on a wall: click nearer one.")?.0.id)
            } else {
                None
            };
            Ok(add(FindShape::Rect { x0: a[0] - h, y0: a[1] - h, x1: a[0] + h, y1: a[1] + h }, host))
        }
        Draws::InWall(wide) => {
            let (f, p) = nearest(finds, a, 2.0, is_wall).ok_or("Click in a wall.")?;
            let FindShape::Line { a: w0, b: w1, width } = now(f, p) else { return Err("Click in a wall.".into()) };
            let d = [w1[0] - w0[0], w1[1] - w0[1]];
            let len = d[0].hypot(d[1]).max(1e-9);
            let along = |q: [f64; 2]| (((q[0] - w0[0]) * d[0] + (q[1] - w0[1]) * d[1]) / len).clamp(0.0, len);
            let (mut s0, mut s1) = (along(a).min(along(b)), along(a).max(along(b)));
            if s1 - s0 < 0.5 {
                let w = wide.min(len - 0.5).max(0.5);
                let m = ((s0 + s1) / 2.0).clamp(w / 2.0, (len - w / 2.0).max(w / 2.0));
                (s0, s1) = (m - w / 2.0, m + w / 2.0);
            }
            let q = |s: f64| [w0[0] + d[0] * s / len, w0[1] + d[1] * s / len];
            Ok(add(FindShape::Line { a: q(s0), b: q(s1), width }, Some(f.id)))
        }
        Draws::OverOpening => {
            let (f, p) = nearest(finds, a, 2.0, |k| k.starts_with("filler") || k.starts_with("void")).ok_or("Click the door or window it goes over.")?;
            let shape = now(f, p);
            if f.host.is_none() || !matches!(shape, FindShape::Line { .. }) {
                return Err("A header goes over a door or a window in a wall.".into());
            }
            Ok(add(shape, Some(f.id)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(label: &str) -> &'static Tool {
        TOOLS.iter().find(|t| t.label == label).unwrap()
    }

    fn plan() -> Vec<(FindDto, FindPick)> {
        let f = |i: u128, kind: &str, a, b, host: Option<u128>| {
            let id = NodeRef::new(54, i);
            (FindDto { id, key: format!("W{i}"), proposed: kind.into(), confidence: 1.0, why: String::new(), shape: FindShape::Line { a, b, width: 0.6 }, host: host.map(|h| NodeRef::new(54, h)), props: vec![], made: None }, FindPick::new(id, Status::Confirmed, kind))
        };
        vec![f(1, "wall", [0.0, 0.3], [20.0, 0.3], None), f(2, "filler/window", [4.0, 0.3], [8.0, 0.3], Some(1))]
    }

    fn draw(label: &str, a: [f64; 2], b: [f64; 2], word: &str) -> Result<AddFind, String> {
        make(tool(label), NodeRef::new(53, 1), a, b, word, &Plans { over: "roof".into(), walls: "walls:MAIN".into() }, &plan())
    }

    #[test]
    fn every_tool_makes_its_kind() {
        let lib = ses_system::builtin().unwrap();
        for t in TOOLS {
            assert!(lib.kinds.iter().any(|k| k.id.as_str() == t.kind), "the library has no {}", t.kind);
            let made = make(t, NodeRef::new(53, 1), [5.0, 0.4], [11.0, if t.draws == Draws::Area { 9.0 } else { 0.4 }], "X1", &Plans::default(), &plan()).unwrap_or_else(|e| panic!("{}: {e}", t.label));
            assert_eq!(made.kind, t.kind);
        }
    }

    #[test]
    fn a_beam_is_square_and_marked_and_on_the_walls() {
        let b = draw("Beam", [12.0, 9.0], [2.0, 9.4], " B2-3 ").unwrap();
        assert!(matches!(b.shape, FindShape::Line { a: [x0, y0], b: [x1, y1], .. } if x0 == 2.0 && x1 == 12.0 && y0 == 9.0 && y1 == 9.0));
        assert_eq!((b.plan.as_deref(), b.props), (Some("walls:MAIN"), vec![("mark".to_string(), "B2-3".to_string())]));
        assert!(draw("Beam", [2.0, 9.0], [2.3, 9.0], "").is_err(), "a click is no beam");
        assert_eq!(draw("Trusses", [0.0, 0.0], [20.0, 9.0], "").unwrap().plan.as_deref(), Some("roof"));
    }

    #[test]
    fn what_goes_in_a_wall_finds_it() {
        let w = draw("Window", [12.0, 1.0], [12.0, 1.0], "").unwrap();
        assert_eq!((w.host, w.shape), (Some(NodeRef::new(54, 1)), FindShape::Line { a: [10.5, 0.3], b: [13.5, 0.3], width: 0.6 }));
        let end = draw("Door", [19.9, 0.3], [19.9, 0.3], "").unwrap();
        assert_eq!(end.shape.bounds()[2], 20.0, "it stays in its wall");
        assert!(draw("Window", [12.0, 9.0], [12.0, 9.0], "").is_err());
        let h = draw("Header", [6.0, 0.5], [6.0, 0.5], "B2-1").unwrap();
        assert_eq!(h.host, Some(NodeRef::new(54, 2)));
        assert_eq!(draw("Hold-down", [0.2, 0.2], [0.2, 0.2], "STHD14").unwrap().props[0], ("product".to_string(), "STHD14".to_string()));
        // A new wall that carries on from one is as thick.
        assert!(matches!(draw("Wall", [20.0, 0.3], [30.0, 0.3], "").unwrap().shape, FindShape::Line { width, .. } if width == 0.6));
        assert!(draw("Pad", [5.0, 5.0], [5.0, 5.0], "S24").unwrap().props.contains(&("form".to_string(), "spread".to_string())));
    }
}
