//! A method's `Sketch` as a self-contained SVG string, for printed pages.
//! It draws what `ses_calc_ui::SketchView` draws on screen, from the same
//! [`Frame`](ses_calc::sketch::Frame), with colours inline so it prints
//! without the app's stylesheet.

use std::fmt::Write;

use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, View, normal};

use crate::esc;

fn f(v: f64) -> String {
    format!("{v:.3}")
}

/// The sketch as `<svg>…</svg>` followed by its key tables and warnings.
/// Empty when the sketch draws nothing.
pub fn sketch_html(sketch: &Sketch) -> String {
    let Some(fr) = sketch.frame() else {
        return String::new();
    };
    let (fs, sw, tick) = (fr.fs, fr.sw, fr.tick);
    let mut items: Vec<&Item> = sketch
        .items
        .iter()
        .filter(|i| !matches!(i, Item::Key { .. }))
        .collect();
    items.sort_by_key(|i| match i {
        Item::Region { fill: Fill::Soil, .. } => 0,
        Item::Region { .. } => 1,
        Item::Line { .. } => 2,
        _ => 3,
    });
    let mut s = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{}" font-family="Segoe UI, Arial, sans-serif" role="img">"#,
        fr.view_box()
    );
    for item in items {
        match item {
            Item::Region { points, fill, .. } => {
                let (fill_c, stroke_c, op) = match fill {
                    Fill::Concrete => ("#c9c9c9", "#555", 1.0),
                    Fill::Soil => ("#e3cfa6", "none", 0.75),
                    Fill::Structure => ("#5d6670", "#333", 1.0),
                    Fill::Snow => ("#cfe3f7", "#6a9cc9", 0.9),
                    Fill::Diagram => ("#f4d9b0", "#b9770e", 0.85),
                    Fill::Opening => ("#ffffff", "#555", 1.0),
                };
                let pts: Vec<String> = points.iter().map(|p| format!("{},{}", f(p[0]), f(-p[1]))).collect();
                let dash = if matches!(fill, Fill::Opening) {
                    format!(r#" stroke-dasharray="{} {}""#, f(sw * 3.0), f(sw * 2.0))
                } else {
                    String::new()
                };
                let _ = write!(
                    s,
                    r#"<polygon points="{}" fill="{fill_c}" stroke="{stroke_c}" opacity="{op}" stroke-width="{}"{dash}/>"#,
                    pts.join(" "),
                    f(sw)
                );
            }
            Item::Line { a, b, stroke } => {
                let (c, w) = match stroke {
                    Stroke::Ground => ("#7a5b2e", sw * 2.0),
                    Stroke::Outline => ("#333", sw),
                    Stroke::Hidden => ("#777", sw),
                    Stroke::Rebar => ("#7b1e1e", sw * 2.2),
                    Stroke::Strut => ("#2b6cb0", sw * 3.0),
                    Stroke::Tie => ("#c0392b", sw * 3.0),
                };
                let dash = match stroke {
                    Stroke::Hidden => format!(r#" stroke-dasharray="{} {}""#, f(sw * 4.0), f(sw * 3.0)),
                    Stroke::Strut => format!(r#" stroke-dasharray="{} {}""#, f(w * 2.5), f(w * 1.5)),
                    _ => String::new(),
                };
                let _ = write!(
                    s,
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{c}" stroke-width="{}" stroke-linecap="round"{dash}/>"#,
                    f(a[0]),
                    f(-a[1]),
                    f(b[0]),
                    f(-b[1]),
                    f(w)
                );
            }
            Item::Dim { a, b, offset, text, .. } => {
                let (nx, ny) = normal(*a, *b);
                let pa = [a[0] + nx * offset, a[1] + ny * offset];
                let pb = [b[0] + nx * offset, b[1] + ny * offset];
                let ext = offset.signum() * tick;
                let sg = offset.signum();
                let mid = [
                    (pa[0] + pb[0]) / 2.0 + nx * (fs * 0.7) * sg,
                    (pa[1] + pb[1]) / 2.0 + ny * (fs * 0.7) * sg,
                ];
                let mut ang = (-(pb[1] - pa[1])).atan2(pb[0] - pa[0]).to_degrees();
                if ang > 90.0 {
                    ang -= 180.0;
                } else if ang <= -90.0 {
                    ang += 180.0;
                }
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = (dx * dx + dy * dy).sqrt().max(1e-9);
                let (ux, uy) = (dx / len * tick, dy / len * tick);
                let t = |p: [f64; 2]| {
                    format!(
                        "M{},{} L{},{}",
                        f(p[0] - nx * tick + ux),
                        f(-(p[1] - ny * tick + uy)),
                        f(p[0] + nx * tick - ux),
                        f(-(p[1] + ny * tick - uy))
                    )
                };
                let blue = "#2b6cb0";
                let _ = write!(
                    s,
                    r##"<g stroke="{blue}" fill="none" stroke-width="{w}"><line x1="{}" y1="{}" x2="{}" y2="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}"/><path stroke-width="{w2}" d="{} {}"/></g><text font-size="{fsz}" text-anchor="middle" dominant-baseline="middle" transform="rotate({} {} {})" x="{}" y="{}" fill="#111">{}</text>"##,
                    f(a[0] + nx * ext * 0.4),
                    f(-(a[1] + ny * ext * 0.4)),
                    f(pa[0] + nx * ext),
                    f(-(pa[1] + ny * ext)),
                    f(b[0] + nx * ext * 0.4),
                    f(-(b[1] + ny * ext * 0.4)),
                    f(pb[0] + nx * ext),
                    f(-(pb[1] + ny * ext)),
                    f(pa[0]),
                    f(-pa[1]),
                    f(pb[0]),
                    f(-pb[1]),
                    t(pa),
                    t(pb),
                    f(ang),
                    f(mid[0]),
                    f(-mid[1]),
                    f(mid[0]),
                    f(-mid[1]),
                    esc(text),
                    w = f(sw),
                    w2 = f(sw * 1.5),
                    fsz = f(fs),
                );
            }
            Item::Arrow { at, dir, text, .. } => {
                let tail = [at[0] - dir[0], at[1] - dir[1]];
                let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt().max(1e-9);
                let (ux, uy) = (dir[0] / len, dir[1] / len);
                let h = fr.head.min(len * 0.45);
                let base = [at[0] - ux * h, at[1] - uy * h];
                let red = "#b03a2e";
                let _ = write!(
                    s,
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{red}" stroke-width="{}"/><path fill="{red}" d="M{},{} L{},{} L{},{} Z"/>"#,
                    f(tail[0]),
                    f(-tail[1]),
                    f(base[0]),
                    f(-base[1]),
                    f(sw * 1.5),
                    f(at[0]),
                    f(-at[1]),
                    f(base[0] - uy * h * 0.45),
                    f(-(base[1] + ux * h * 0.45)),
                    f(base[0] + uy * h * 0.45),
                    f(-(base[1] - ux * h * 0.45)),
                );
                if !text.is_empty() {
                    let side = ux.abs() > uy.abs();
                    let anchor = if ux < -0.5 {
                        "start"
                    } else if side {
                        "end"
                    } else {
                        "middle"
                    };
                    let tx = if side { tail[0] - ux.signum() * fs * 0.3 } else { tail[0] };
                    let ty = if side { tail[1] } else { tail[1] - uy.signum() * fs * 0.4 };
                    let _ = write!(
                        s,
                        r##"<text font-size="{}" text-anchor="{anchor}" dominant-baseline="middle" x="{}" y="{}" fill="#111">{}</text>"##,
                        f(fs),
                        f(tx),
                        f(-ty),
                        esc(text)
                    );
                }
            }
            Item::Label { at, text, .. } => {
                let _ = write!(
                    s,
                    r##"<text font-size="{}" text-anchor="middle" dominant-baseline="middle" x="{}" y="{}" fill="#111">{}</text>"##,
                    f(fs),
                    f(at[0]),
                    f(-at[1]),
                    esc(text)
                );
            }
            Item::Note { at, text, size, anchor, .. } => {
                let a = match anchor {
                    Anchor::Start => "start",
                    Anchor::Middle => "middle",
                    Anchor::End => "end",
                };
                let _ = write!(
                    s,
                    r##"<text font-size="{}" text-anchor="{a}" dominant-baseline="middle" x="{}" y="{}" fill="#111">{}</text>"##,
                    f(size * fr.note_scale),
                    f(at[0]),
                    f(-at[1]),
                    esc(text)
                );
            }
            Item::Key { .. } => {}
        }
    }
    s.push_str("</svg>");
    for item in &sketch.items {
        if let Item::Key { head, rows, .. } = item {
            s.push_str(r#"<table class="key"><thead><tr>"#);
            for h in head {
                let _ = write!(s, "<th>{}</th>", esc(h));
            }
            s.push_str("</tr></thead><tbody>");
            for r in rows {
                s.push_str("<tr>");
                for c in r {
                    let _ = write!(s, "<td>{}</td>", esc(c));
                }
                s.push_str("</tr>");
            }
            s.push_str("</tbody></table>");
        }
    }
    for w in &sketch.warnings {
        let _ = write!(s, r#"<p class="cap">{}</p>"#, esc(w));
    }
    s
}

/// A named picture as a figure with its caption.
pub fn view_html(v: &View) -> String {
    let body = sketch_html(&v.sketch);
    if body.is_empty() {
        return String::new();
    }
    format!(
        r#"<figure class="fig">{body}<figcaption>{}</figcaption></figure>"#,
        esc(&v.title)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_every_item_with_balanced_tags() {
        let sk = Sketch {
            items: vec![
                Item::Region { id: "r".into(), points: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 1.0]], fill: Fill::Concrete },
                Item::Line { a: [0.0, 0.0], b: [10.0, 0.0], stroke: Stroke::Rebar },
                Item::Dim { id: "d".into(), a: [0.0, 0.0], b: [10.0, 0.0], offset: -1.0, text: "10 ft".into(), input: None },
                Item::Arrow { id: "a".into(), at: [5.0, 1.0], dir: [0.0, -1.0], text: "P < 5".into(), input: None },
                Item::Key { id: "k".into(), head: vec!["Tag".into()], rows: vec![vec!["P1".into()]] },
            ],
            warnings: vec!["Not to scale".into()],
        };
        let h = sketch_html(&sk);
        assert!(h.starts_with("<svg") && h.contains("</svg>"));
        assert!(h.contains("P &lt; 5"));
        assert_eq!(h.matches("<text").count(), h.matches("</text>").count());
        assert!(h.contains("<table class=\"key\">") && h.contains("Not to scale"));
        assert!(sketch_html(&Sketch::default()).is_empty());
    }
}
