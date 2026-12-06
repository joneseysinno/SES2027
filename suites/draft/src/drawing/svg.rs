//! A [`Sheet`] as SVG text: for export, documents and printing. One `<g>`
//! per placed item carries `data-node`, so a picked shape names the graph
//! node it came from. The desktop draws the same sheet with its own
//! elements; both read the classes below.

use std::fmt::Write;

use super::views::Sheet;

/// Styles keyed by the classes the views assign (office spec look).
pub const STYLE: &str = r#"
.ses-sheet text { font-family: Arial, Helvetica, sans-serif; }
.ses-sheet path { vector-effect: non-scaling-stroke; stroke-linejoin: round; }
.ses-sheet .outline { fill: none; stroke: #222; stroke-width: 1.6; }
.ses-sheet .framing { fill: none; stroke: #333; stroke-width: 0.8; }
.ses-sheet .framing.dashed { stroke-dasharray: 6 4; }
.ses-sheet .framing.shaded { fill: #c9ced6; }
.ses-sheet .support { fill: #b4bcc6; stroke: #333; stroke-width: 0.8; }
.ses-sheet .support.beam { fill: #d5dae1; stroke-dasharray: 8 4; stroke-width: 1.4; }
.ses-sheet .support.post { fill: #8f99a6; }
.ses-sheet .support.footing { fill: none; stroke: #6b7480; stroke-dasharray: 4 3; }
.ses-sheet .reference { fill: none; stroke: #a6adb6; stroke-width: 0.8; stroke-dasharray: 2 3; }
.ses-sheet .floor { fill: #faf8f3; stroke: #222; stroke-width: 1.2; }
.ses-sheet .cut { fill: #3b4048; stroke: #111; stroke-width: 0.6; }
.ses-sheet .cut.finish { fill: #e9e2d0; }
.ses-sheet .below { fill: none; stroke: #8a929c; stroke-width: 0.6; }
.ses-sheet .elev { fill: #ffffff; stroke: #333; stroke-width: 0.6; }
.ses-sheet .elev.finish { fill: #f1ece1; }
.ses-sheet .face { stroke: #2f343b; stroke-width: 0.4; }
.ses-sheet .f-top { fill: #eef1f5; }
.ses-sheet .f-x { fill: #cdd4dd; }
.ses-sheet .f-y { fill: #aeb8c4; }
.ses-sheet .face.finish { fill: #efe7d6; }
.ses-sheet .level { fill: none; stroke: #2b6cb0; stroke-width: 0.8; stroke-dasharray: 10 4 2 4; }
.ses-sheet .dimline { fill: none; stroke: #2b6cb0; stroke-width: 0.8; }
.ses-sheet text.level, .ses-sheet text.dim { fill: #2b6cb0; }
.ses-sheet text.label { fill: #222; font-weight: bold; }
.ses-sheet .picked path { stroke: #e67e22 !important; stroke-width: 2 !important; }
"#;

/// Sheet y (up) to SVG y (down).
pub fn y(v: f64) -> f64 {
    -v
}

/// Margin and text size in sheet inches for a sheet this big.
pub fn scale_of(s: &Sheet) -> (f64, f64) {
    let [x0, y0, x1, y1] = s.bounds;
    let size = (x1 - x0).max(y1 - y0).max(24.0);
    (size * 0.06, size / 55.0)
}

/// The view box: x, y, width, height in SVG units.
pub fn view_box(s: &Sheet) -> [f64; 4] {
    let [x0, y0, x1, y1] = s.bounds;
    let (m, _) = scale_of(s);
    [x0 - m, y(y1) - m, (x1 - x0) + 2.0 * m, (y1 - y0) + 2.0 * m]
}

pub fn path_d(pts: &[[f64; 2]], open: bool) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        let _ = write!(
            d,
            "{}{:.2} {:.2}",
            if i == 0 { "M" } else { "L" },
            p[0],
            y(p[1])
        );
    }
    if !open && pts.len() > 2 {
        d.push('Z');
    }
    d
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The whole sheet as a standalone SVG document. `picked` outlines one item.
pub fn to_svg(s: &Sheet, picked: Option<&str>) -> String {
    let vb = view_box(s);
    let (_, text) = scale_of(s);
    let mut o = String::new();
    let _ = write!(
        o,
        r#"<svg xmlns="http://www.w3.org/2000/svg" class="ses-sheet" viewBox="{:.2} {:.2} {:.2} {:.2}"><title>{}</title><style>{}</style>"#,
        vb[0],
        vb[1],
        vb[2],
        vb[3],
        esc(&s.title),
        STYLE
    );
    for g in &s.groups {
        let pick = if picked.is_some_and(|p| !g.node.is_empty() && p == g.node) {
            " picked"
        } else {
            ""
        };
        let _ = write!(
            o,
            r#"<g class="{}{pick}" data-node="{}"><title>{}</title>"#,
            esc(&g.class),
            esc(&g.node),
            esc(&g.name)
        );
        for sh in &g.shapes {
            let _ = write!(
                o,
                r#"<path class="{}" d="{}"/>"#,
                esc(&sh.class),
                path_d(&sh.pts, sh.open)
            );
        }
        o.push_str("</g>");
    }
    for n in &s.notes {
        let _ = write!(
            o,
            r#"<text class="{}" x="{:.2}" y="{:.2}" font-size="{:.2}" text-anchor="{}">{}</text>"#,
            esc(&n.class),
            n.at[0],
            y(n.at[1]),
            text,
            esc(&n.anchor),
            esc(&n.text)
        );
    }
    o.push_str("</svg>");
    o
}
