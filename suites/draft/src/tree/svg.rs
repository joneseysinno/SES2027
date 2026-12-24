//! A [`Page`] as SVG in paper inches: black line work in the Rickert
//! office style, the title block down the right side, view titles
//! underlined with their scale. Each node's shapes are one `<g>` with
//! `data-node`, so a click on the sheet names the node.

use std::fmt::Write;

use super::sheet::{Group, Page, View};

/// Line work by class. Widths are paper inches.
pub const STYLE: &str = r#"
.ses-page { background: #fff; }
.ses-page text { font-family: "Arial Narrow", Arial, Helvetica, sans-serif; fill: #111; }
.ses-page path { fill: none; stroke: #111; stroke-width: 0.006; stroke-linejoin: miter; }
.ses-page .label { stroke: #fff; stroke-width: 0.03; paint-order: stroke; }
.ses-page .bearing { fill: #d9d9d9; stroke-width: 0.008; fill-rule: evenodd; }
.ses-page .wall { fill: #fff; stroke-width: 0.008; }
.ses-page .rim { stroke-width: 0.006; }
.ses-page .joist { stroke-dasharray: 0.06 0.035; stroke-width: 0.006; }
.ses-page .truss, .ses-page .rafter { stroke-dasharray: 0.06 0.035; stroke-width: 0.006; }
.ses-page .beam { stroke-dasharray: 0.09 0.03 0.015 0.03; stroke-width: 0.011; }
.ses-page .post { fill: #fff; stroke-width: 0.008; }
.ses-page .open { stroke-width: 0.004; }
.ses-page .edge { stroke-width: 0.01; }
.ses-page .tag { fill: #fff; stroke-width: 0.005; }
.ses-page .callout, .ses-page .leader { stroke-width: 0.005; }
.ses-page .dim { stroke-width: 0.004; }
.ses-page .dim.tick { stroke-width: 0.008; }
.ses-page .datum { stroke-width: 0.005; stroke-dasharray: 0.12 0.03 0.02 0.03; }
.ses-page .grade { stroke-width: 0.014; }
.ses-page .hidden { stroke-dasharray: 0.05 0.03; stroke-width: 0.005; }
.ses-page .elev { fill: #fff; stroke-width: 0.008; }
.ses-page .roof { stroke-width: 0.009; }
.ses-page .pitch { stroke-width: 0.005; }
.ses-page .cut { fill: #fff; stroke-width: 0.016; }
.ses-page .cutwall { fill: #fff; stroke-width: 0.016; }
.ses-page .cutthin { fill: #fff; stroke-width: 0.01; }
.ses-page .thin { stroke-width: 0.004; }
.ses-page .above { stroke: #8a8a8a; stroke-width: 0.005; }
.ses-page .ghost { stroke: #9db7d5; stroke-width: 0.006; }
.ses-page .ghost.piece { fill: #dbe8f6; fill-opacity: 0.6; }
.ses-page .hit { stroke: #000; stroke-opacity: 0; stroke-width: 0.12; stroke-dasharray: none; }
.ses-page .ghost.hit, .ses-page .above.hit { fill: #fff; fill-opacity: 0; stroke: none; pointer-events: all; }
.ses-page .finish { stroke-width: 0.004; stroke-dasharray: 0.03 0.02; }
.ses-page .beyond { stroke-width: 0.005; }
.ses-page .truss-line, .ses-page .rafter-line { stroke-width: 0.012; }
.ses-page .frame { stroke-width: 0.02; }
.ses-page .box { stroke-width: 0.012; }
.ses-page .picked path { stroke: #d35400 !important; }
"#;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) struct Place {
    /// Paper inches of the view's world origin mapping.
    pub(crate) ox: f64,
    pub(crate) oy: f64,
    pub(crate) bx0: f64,
    pub(crate) by1: f64,
    pub(crate) scale: f64,
}

impl Place {
    pub(crate) fn p(&self, q: [f64; 2]) -> (f64, f64) {
        (
            self.ox + (q[0] - self.bx0) / self.scale,
            self.oy + (self.by1 - q[1]) / self.scale,
        )
    }
}

pub(crate) fn group(out: &mut String, g: &Group, pl: &Place, picked: Option<&str>) {
    let pick = if !g.node.is_empty() && Some(g.node.as_str()) == picked {
        " class=\"picked\""
    } else {
        ""
    };
    if g.node.is_empty() {
        out.push_str("<g>");
    } else {
        let _ = write!(out, "<g data-node=\"{}\"{pick}>", esc(&g.node));
    }
    for p in &g.paths {
        let mut d = String::new();
        for (i, q) in p.pts.iter().enumerate() {
            let (x, y) = pl.p(*q);
            let _ = write!(d, "{}{x:.4} {y:.4}", if i == 0 { "M" } else { "L" });
        }
        if p.closed {
            d.push('Z');
        }
        let _ = write!(out, "<path class=\"{}\" d=\"{d}\"/>", esc(&p.class));
    }
    for t in &g.texts {
        let (x, y) = pl.p(t.at);
        let rot = if t.rotate.abs() > 1e-9 {
            format!(" transform=\"rotate({:.2} {x:.4} {y:.4})\"", -t.rotate)
        } else {
            String::new()
        };
        let _ = write!(
            out,
            "<text class=\"{}\" x=\"{x:.4}\" y=\"{y:.4}\" font-size=\"{:.3}\" text-anchor=\"{}\"{rot}>{}</text>",
            esc(&t.class),
            t.size,
            t.anchor,
            esc(&t.text)
        );
    }
    out.push_str("</g>");
}

/// One view centred in its cell, with its title underlined below.
fn view(out: &mut String, v: &View, cell: [f64; 4], scale: f64, picked: Option<&str>) {
    let [x0, y0, x1, y1] = v.bounds();
    let (w, h) = ((x1 - x0) / scale, (y1 - y0) / scale);
    let [cx, cy, cw, ch] = cell;
    let title_h = 0.6;
    let ox = cx + (cw - w) / 2.0;
    let oy = cy + (ch - title_h - h) / 2.0;
    let pl = Place {
        ox,
        oy,
        bx0: x0,
        by1: y1,
        scale,
    };
    for g in &v.groups {
        group(out, g, &pl, picked);
    }
    let tx = ox + w * 0.55;
    let ty = (oy + h + 0.45).min(cy + ch - 0.25);
    let _ = write!(
        out,
        "<text x=\"{tx:.3}\" y=\"{ty:.3}\" font-size=\"0.17\">{}</text><path class=\"box\" d=\"M{tx:.3} {:.3}L{:.3} {:.3}\"/><text x=\"{tx:.3}\" y=\"{:.3}\" font-size=\"0.1\">SCALE: {}</text>",
        esc(&v.title),
        ty + 0.05,
        tx + 3.2,
        ty + 0.05,
        ty + 0.2,
        esc(&v.scale)
    );
}

fn title_block(out: &mut String, p: &Page) {
    let [w, h] = p.size;
    let x = w - 3.3;
    let _ = write!(
        out,
        "<path class=\"frame\" d=\"M0.3 0.3L{:.2} 0.3L{:.2} {:.2}L0.3 {:.2}Z\"/>",
        w - 0.3,
        w - 0.3,
        h - 0.3,
        h - 0.3
    );
    let _ = write!(
        out,
        "<path class=\"frame\" d=\"M{x:.2} 0.3L{x:.2} {:.2}\"/>",
        h - 0.3
    );
    let bx = x + 0.15;
    let bw = 2.85;
    let boxes = [(0.45, 2.3, "ENGINEER SEAL"), (2.9, 3.6, "REVISIONS")];
    for (y0, bh, label) in boxes {
        let _ = write!(
            out,
            "<path class=\"box\" d=\"M{bx:.2} {y0:.2}h{bw:.2}v{bh:.2}h-{bw:.2}Z\"/>"
        );
        let _ = write!(
            out,
            "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"0.08\" text-anchor=\"middle\">{label}</text>",
            bx + bw / 2.0,
            if label == "REVISIONS" {
                y0 + 0.18
            } else {
                y0 + bh - 0.1
            }
        );
    }
    // The note block, as on every Rickert sheet.
    let ny = 6.7;
    let _ = write!(
        out,
        "<path class=\"box\" d=\"M{bx:.2} {ny:.2}h{bw:.2}v4.8h-{bw:.2}Z\"/>"
    );
    let note = "IT IS IMPORTANT FOR THE GENERAL CONTRACTOR TO UNDERSTAND THAT IT IS HIS/HER RESPONSIBILITY TO BE SURE THE PROJECT IS CONSTRUCTED IN FULL COMPLIANCE WITH ALL STATE AND LOCAL CODES AND ORDINANCES.";
    let words: Vec<&str> = note.split(' ').collect();
    let mut lines = vec![String::new()];
    for wd in words {
        if lines.last().unwrap().len() + wd.len() > 70 {
            lines.push(String::new());
        }
        let l = lines.last_mut().unwrap();
        if !l.is_empty() {
            l.push(' ');
        }
        l.push_str(wd);
    }
    for (i, l) in lines.iter().enumerate() {
        let lx = bx + 0.2 + i as f64 * 0.1;
        let _ = write!(
            out,
            "<text x=\"{lx:.2}\" y=\"{:.2}\" font-size=\"0.075\" transform=\"rotate(-90 {lx:.2} {:.2})\">{}</text>",
            ny + 4.7,
            ny + 4.7,
            esc(l)
        );
    }
    // Project and sheet title, written up the sheet.
    let py = 11.7;
    let _ = write!(
        out,
        "<path class=\"box\" d=\"M{bx:.2} {py:.2}h{bw:.2}v8.4h-{bw:.2}Z\"/><path class=\"box\" d=\"M{:.2} {py:.2}v8.4\"/>",
        bx + 2.2
    );
    let tx = bx + 0.75;
    let _ = write!(
        out,
        "<text x=\"{tx:.2}\" y=\"{:.2}\" font-size=\"0.42\" text-anchor=\"middle\" transform=\"rotate(-90 {tx:.2} {:.2})\">{}</text>",
        py + 4.2,
        py + 4.2,
        esc(&p.project.to_uppercase())
    );
    if !p.subtitle.is_empty() {
        let sx = tx + 0.45;
        let _ = write!(
            out,
            "<text x=\"{sx:.2}\" y=\"{:.2}\" font-size=\"0.16\" text-anchor=\"middle\" transform=\"rotate(-90 {sx:.2} {:.2})\">{}</text>",
            py + 4.2,
            py + 4.2,
            esc(&p.subtitle)
        );
    }
    let ttx = bx + 2.55;
    let _ = write!(
        out,
        "<text x=\"{ttx:.2}\" y=\"{:.2}\" font-size=\"0.22\" text-anchor=\"middle\" transform=\"rotate(-90 {ttx:.2} {:.2})\">{}</text>",
        py + 4.2,
        py + 4.2,
        esc(&p.title)
    );
    let ny2 = h - 2.6;
    let _ = write!(
        out,
        "<path class=\"box\" d=\"M{bx:.2} {ny2:.2}h{bw:.2}v2.1h-{bw:.2}Z\"/>"
    );
    let _ = write!(
        out,
        "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"0.75\" text-anchor=\"middle\">{}</text>",
        bx + bw / 2.0,
        ny2 + 1.35,
        esc(&p.number)
    );
}

/// The whole page; `picked` draws one node highlighted.
pub fn page_svg(p: &Page, picked: Option<&str>) -> String {
    let [w, h] = p.size;
    let mut out = String::new();
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"ses-page\" width=\"{w}in\" height=\"{h}in\" viewBox=\"0 0 {w} {h}\"><style>{STYLE}</style><rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>"
    );
    title_block(&mut out, p);
    for (v, cell) in &p.views {
        view(&mut out, v, *cell, p.scale, picked);
    }
    out.push_str("</svg>");
    out
}

/// One view alone (for the editor's preview), fitted to its own bounds.
pub fn view_svg(v: &View, picked: Option<&str>) -> String {
    let [x0, y0, x1, y1] = v.bounds();
    let scale = 4.0;
    let (w, h) = ((x1 - x0) / scale + 1.0, (y1 - y0) / scale + 1.2);
    let mut out = String::new();
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"ses-page\" viewBox=\"0 0 {w:.3} {h:.3}\" preserveAspectRatio=\"xMidYMid meet\"><style>{STYLE}</style><rect x=\"0\" y=\"0\" width=\"{w:.3}\" height=\"{h:.3}\" fill=\"#fff\"/>"
    );
    view(&mut out, v, [0.0, 0.0, w, h], scale, picked);
    out.push_str("</svg>");
    out
}
