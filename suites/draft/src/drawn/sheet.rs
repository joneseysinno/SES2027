//! One permit sheet from the drawn model (ADR 0092): a framing plan with
//! a callout at each joined junction, the details cut there (ADR 0090),
//! the checks the model's things carry (ADR 0091) and the notes of every
//! prototype used, in a title block. Pure: it lays out SVG; the server
//! gathers the pieces and `pdf` prints it.
//!
//! The sheet is 17 x 11 in. landscape, in points (1224 x 792).

/// A box of the plan, in plan inches (x right, y up).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanBox {
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    pub style: PlanStyle,
    /// The corners of a member that runs across the plan (a hip).
    pub turned: Option<[[f64; 2]; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanStyle {
    /// A wall below the framing: filled.
    WallBelow,
    /// A member of the framing (joist, rafter): its outline.
    Member,
    /// What holds members (a floor's outline): dashed.
    Outline,
}

/// A callout on the plan: detail `mark` of this sheet at a plan point.
#[derive(Clone, Debug, PartialEq)]
pub struct Callout {
    pub at: [f64; 2],
    pub mark: String,
}

/// A detail: its mark, title and the SVG the section drew.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub mark: String,
    pub title: String,
    pub svg: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sheet {
    pub project: String,
    pub number: String,
    pub title: String,
    pub plan_title: String,
    pub plan: Vec<PlanBox>,
    pub callouts: Vec<Callout>,
    pub details: Vec<Detail>,
    /// What is checked: thing, what plays, check.
    pub checks: Vec<[String; 3]>,
    pub notes: Vec<String>,
    /// Something on the sheet is not yet checked by an engineer.
    pub unchecked: bool,
    pub date: String,
}

pub const W: f64 = 1224.0;
pub const H: f64 = 792.0;

fn esc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Words wrapped to `n` characters a line.
fn wrap(text: &str, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for w in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + w.len() > n {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(w);
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// A drawn SVG (with `viewBox`) placed in the box x, y, w, h.
fn nest(svg: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    let Some(start) = svg.find("<svg") else {
        return String::new();
    };
    let Some(end) = svg[start..].find('>') else {
        return String::new();
    };
    let head = &svg[start..start + end];
    let view = head
        .split("viewBox=\"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .unwrap_or("0 0 100 100");
    let body = &svg[start + end + 1..];
    let body = body.strip_suffix("</svg>").unwrap_or(body);
    format!(
        "<svg x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" viewBox=\"{view}\" preserveAspectRatio=\"xMidYMin meet\">{body}</svg>"
    )
}

/// The whole sheet as SVG.
pub fn svg(s: &Sheet) -> String {
    let m = 24.0;
    let mut o = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {W} {H}\" width=\"{W}\" height=\"{H}\" font-family=\"Arial, Helvetica, sans-serif\" font-size=\"9\">\
<rect width=\"{W}\" height=\"{H}\" fill=\"#fff\"/>\
<rect x=\"{m}\" y=\"{m}\" width=\"{:.0}\" height=\"{:.0}\" fill=\"none\" stroke=\"#000\" stroke-width=\"1.5\"/>",
        W - 2.0 * m,
        H - 2.0 * m
    );
    // Title block: a strip on the right.
    let tb_w = 180.0;
    let tb_x = W - m - tb_w;
    o += &format!(
        "<line x1=\"{tb_x}\" y1=\"{m}\" x2=\"{tb_x}\" y2=\"{}\" stroke=\"#000\" stroke-width=\"1\"/>",
        H - m
    );
    let mut ty = H - m - 150.0;
    o += &format!(
        "<line x1=\"{tb_x}\" y1=\"{ty}\" x2=\"{}\" y2=\"{ty}\" stroke=\"#000\"/>",
        W - m
    );
    ty += 18.0;
    for line in wrap(&s.project, 28) {
        o += &format!(
            "<text x=\"{:.0}\" y=\"{ty:.0}\" font-size=\"11\" font-weight=\"bold\">{}</text>",
            tb_x + 8.0,
            esc(&line)
        );
        ty += 14.0;
    }
    for line in wrap(&s.title, 30) {
        o += &format!(
            "<text x=\"{:.0}\" y=\"{ty:.0}\" font-size=\"9\">{}</text>",
            tb_x + 8.0,
            esc(&line)
        );
        ty += 12.0;
    }
    o += &format!(
        "<text x=\"{:.0}\" y=\"{ty:.0}\" font-size=\"8\">{}</text>",
        tb_x + 8.0,
        esc(&s.date)
    );
    o += &format!(
        "<text x=\"{:.0}\" y=\"{:.0}\" font-size=\"36\" font-weight=\"bold\" text-anchor=\"end\">{}</text>",
        W - m - 10.0,
        H - m - 12.0,
        esc(&s.number)
    );
    if s.unchecked {
        o += &format!(
            "<text x=\"{:.0}\" y=\"{:.0}\" font-size=\"10\" font-weight=\"bold\" fill=\"#b5462f\">NOT FOR CONSTRUCTION</text><text x=\"{:.0}\" y=\"{:.0}\" font-size=\"8\" fill=\"#b5462f\">Unchecked prototypes or details</text>",
            tb_x + 8.0,
            H - m - 60.0,
            tb_x + 8.0,
            H - m - 48.0
        );
    }
    // Notes and checks, top of the strip.
    let mut ny = m + 18.0;
    o += &format!(
        "<text x=\"{:.0}\" y=\"{ny:.0}\" font-size=\"10\" font-weight=\"bold\">GENERAL NOTES</text>",
        tb_x + 8.0
    );
    ny += 14.0;
    for (k, n) in s.notes.iter().enumerate() {
        for (j, line) in wrap(n, 38).into_iter().enumerate() {
            if ny > H - m - 300.0 {
                break;
            }
            let lead = if j == 0 {
                format!("{}. ", k + 1)
            } else {
                "    ".into()
            };
            o += &format!(
                "<text x=\"{:.0}\" y=\"{ny:.0}\" font-size=\"7\">{}{}</text>",
                tb_x + 8.0,
                lead,
                esc(&line)
            );
            ny += 9.0;
        }
    }
    ny += 10.0;
    o += &format!(
        "<text x=\"{:.0}\" y=\"{ny:.0}\" font-size=\"10\" font-weight=\"bold\">CHECKS</text>",
        tb_x + 8.0
    );
    ny += 13.0;
    if s.checks.is_empty() {
        o += &format!(
            "<text x=\"{:.0}\" y=\"{ny:.0}\" font-size=\"7\">No checks on this sheet's things yet.</text>",
            tb_x + 8.0
        );
    }
    for c in &s.checks {
        if ny > H - m - 160.0 {
            break;
        }
        for line in wrap(&format!("{}: {} ({})", c[0], c[2], c[1]), 40) {
            o += &format!(
                "<text x=\"{:.0}\" y=\"{ny:.0}\" font-size=\"7\">{}</text>",
                tb_x + 8.0,
                esc(&line)
            );
            ny += 9.0;
        }
    }

    // Plan on the left, details on the right of it.
    let area_w = tb_x - m;
    let plan_w = if s.details.is_empty() {
        area_w - 2.0 * m
    } else {
        area_w * 0.6 - 60.0
    };
    let plan_x = m + 24.0;
    let plan_y = m + 24.0;
    let plan_h = H - 2.0 * m - 90.0;
    if let Some(lo) = s
        .plan
        .iter()
        .map(|b| b.lo)
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])
        && let Some(hi) = s
            .plan
            .iter()
            .map(|b| b.hi)
            .reduce(|a, b| [a[0].max(b[0]), a[1].max(b[1])])
    {
        let (pw, ph) = ((hi[0] - lo[0]).max(1.0), (hi[1] - lo[1]).max(1.0));
        let k = (plan_w / pw).min(plan_h / ph);
        let x = |v: f64| plan_x + (v - lo[0]) * k;
        let y = |v: f64| plan_y + plan_h - (plan_h - ph * k) / 2.0 - (v - lo[1]) * k;
        for b in &s.plan {
            let (x0, x1, y0, y1) = (x(b.lo[0]), x(b.hi[0]), y(b.hi[1]), y(b.lo[1]));
            let style = match b.style {
                PlanStyle::WallBelow => "fill=\"#bbb\" stroke=\"#000\" stroke-width=\"0.6\"",
                PlanStyle::Member => "fill=\"none\" stroke=\"#000\" stroke-width=\"0.35\"",
                PlanStyle::Outline => {
                    "fill=\"none\" stroke=\"#000\" stroke-width=\"0.8\" stroke-dasharray=\"8 4\""
                }
            };
            if let Some(corners) = &b.turned {
                let points: Vec<String> = corners.iter().map(|p| format!("{:.2},{:.2}", x(p[0]), y(p[1]))).collect();
                o += &format!("<polygon points=\"{}\" {style}/>", points.join(" "));
                continue;
            }
            o += &format!(
                "<rect x=\"{x0:.2}\" y=\"{y0:.2}\" width=\"{:.2}\" height=\"{:.2}\" {style}/>",
                (x1 - x0).max(0.3),
                (y1 - y0).max(0.3)
            );
        }
        for c in &s.callouts {
            let (cx, cy) = (x(c.at[0]), y(c.at[1]));
            o += &format!(
                "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"11\" fill=\"#fff\" stroke=\"#0b5394\" stroke-width=\"1\"/><line x1=\"{:.1}\" y1=\"{cy:.1}\" x2=\"{:.1}\" y2=\"{cy:.1}\" stroke=\"#0b5394\" stroke-width=\"0.6\"/><text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"7\" text-anchor=\"middle\" fill=\"#0b5394\">{}</text><text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"6\" text-anchor=\"middle\" fill=\"#0b5394\">{}</text>",
                cx - 11.0,
                cx + 11.0,
                cy - 2.0,
                esc(&c.mark),
                cy + 8.0,
                esc(&s.number)
            );
        }
        // Scale: a 4 ft bar.
        let bar = 48.0 * k;
        let by = plan_y + plan_h + 18.0;
        o += &format!(
            "<rect x=\"{plan_x:.1}\" y=\"{by:.1}\" width=\"{bar:.1}\" height=\"3\" fill=\"#000\"/><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"7\">4'-0\"</text>",
            plan_x + bar + 4.0,
            by + 4.0
        );
    }
    o += &format!(
        "<text x=\"{plan_x:.0}\" y=\"{:.0}\" font-size=\"12\" font-weight=\"bold\">{}</text>",
        H - m - 22.0,
        esc(&s.plan_title.to_uppercase())
    );
    if !s.details.is_empty() {
        let dx = m + area_w * 0.6;
        let dw = area_w * 0.4 - 12.0;
        let n = s.details.len().min(3) as f64;
        let dh = (H - 2.0 * m - 20.0) / n;
        for (k, d) in s.details.iter().take(3).enumerate() {
            let dy = m + 10.0 + dh * k as f64;
            o += &format!(
                "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#000\" stroke-width=\"0.6\"/>",
                dx - 6.0,
                m,
                dx - 6.0,
                H - m
            );
            o += &nest(&d.svg, dx, dy, dw, dh - 26.0);
            o += &format!(
                "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"9\" fill=\"none\" stroke=\"#000\"/><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"8\" text-anchor=\"middle\">{}</text><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"8\" font-weight=\"bold\">{}</text>",
                dx + 10.0,
                dy + dh - 14.0,
                dx + 10.0,
                dy + dh - 11.0,
                esc(&d.mark),
                dx + 24.0,
                dy + dh - 11.0,
                esc(&d.title.to_uppercase())
            );
        }
    }
    o += "</svg>";
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_holds_its_plan_callouts_details_and_title() {
        let s = Sheet {
            project: "Test house".into(),
            number: "S1".into(),
            title: "Framing plan and details".into(),
            plan_title: "Level 2 framing plan".into(),
            plan: vec![
                PlanBox { lo: [0.0, 0.0], hi: [288.0, 5.5], style: PlanStyle::WallBelow, turned: None },
                PlanBox { lo: [0.0, 0.0], hi: [288.0, 192.0], style: PlanStyle::Outline, turned: None },
            ],
            callouts: vec![Callout { at: [144.0, 0.0], mark: "1".into() }],
            details: vec![Detail { mark: "1".into(), title: "Floor to wall".into(), svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 640 400\" width=\"640\" height=\"400\"><rect width=\"10\" height=\"10\"/></svg>".into() }],
            checks: vec![["Wall 1".into(), "$wall".into(), "wood_shearwall".into()]],
            notes: vec!["Studs DF-L No. 2.".into()],
            unchecked: true,
            date: "2026-12-16".into(),
        };
        let out = svg(&s);
        assert!(out.starts_with("<svg") && out.ends_with("</svg>"));
        assert!(
            out.contains("viewBox=\"0 0 640 400\""),
            "the detail is nested with its own view"
        );
        assert!(
            out.contains("LEVEL 2 FRAMING PLAN")
                && out.contains("NOT FOR CONSTRUCTION")
                && out.contains(">S1<")
        );
        assert_eq!(out.matches("<svg").count(), 2);
    }
}
