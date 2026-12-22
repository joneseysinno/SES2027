//! A [`Drawing`] as self-contained SVG text, for printed pages.

use std::fmt::Write;

use ses_calc::Sketch;

use crate::{Drawing, Page, Shape, layout, style, text};

fn f(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Lay `sketch` out for `page` and write it. Empty when it draws nothing.
pub fn sketch_svg(sketch: &Sketch, page: &Page) -> String {
    layout(sketch, page).map(|d| svg(&d)).unwrap_or_default()
}

pub fn svg(d: &Drawing) -> String {
    let mut s = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="Segoe UI, Arial, sans-serif" role="img">"#,
        w = f(d.width),
        h = f(d.height),
    );
    for m in &d.marks {
        let mut look = format!(r#" fill="{}""#, m.fill.unwrap_or("none"));
        if let Some(c) = m.stroke {
            let _ = write!(look, r#" stroke="{c}" stroke-width="{}" stroke-linecap="round""#, f(m.width));
        }
        if let Some([a, b]) = m.dash {
            let _ = write!(look, r#" stroke-dasharray="{} {}""#, f(a), f(b));
        }
        if m.opacity < 1.0 {
            let _ = write!(look, r#" opacity="{}""#, f(m.opacity));
        }
        match &m.shape {
            Shape::Polygon(p) => {
                let pts: Vec<String> = p.iter().map(|p| format!("{},{}", f(p[0]), f(p[1]))).collect();
                let _ = write!(s, r#"<polygon points="{}"{look}/>"#, pts.join(" "));
            }
            Shape::Line(a, b) => {
                let _ = write!(s, r#"<line x1="{}" y1="{}" x2="{}" y2="{}"{look}/>"#, f(a[0]), f(a[1]), f(b[0]), f(b[1]));
            }
            Shape::Strokes(all) => {
                let _ = write!(s, r#"<path d="{}"{look}/>"#, strokes_path(all));
            }
            Shape::Text(t) => {
                let turn = if t.angle != 0.0 { format!(r#" transform="rotate({} {} {})""#, f(t.angle), f(t.at[0]), f(t.at[1])) } else { String::new() };
                let _ = write!(
                    s,
                    r#"<text font-size="{}" text-anchor="middle" fill="{}" stroke="{}" stroke-width="3" stroke-linejoin="round" paint-order="stroke"{turn}>"#,
                    f(t.size),
                    m.fill.unwrap_or(style::INK),
                    style::HALO,
                );
                for (k, line) in t.lines.iter().enumerate() {
                    let _ = write!(s, r#"<tspan x="{}" y="{}">{}</tspan>"#, f(t.at[0]), f(baseline(t.at[1], t.size, t.lines.len(), k)), esc(line));
                }
                s.push_str("</text>");
            }
        }
    }
    s.push_str("</svg>");
    s
}

/// A hatch as one SVG path.
pub fn strokes_path(all: &[[[f64; 2]; 2]]) -> String {
    all.iter().map(|[a, b]| format!("M{} {}L{} {}", f(a[0]), f(a[1]), f(b[0]), f(b[1]))).collect()
}

/// Where line `k` of `n` stands, for a block whose middle is at `y`.
pub fn baseline(y: f64, size: f64, n: usize, k: usize) -> f64 {
    let lead = size * text::LEADING;
    y - lead * (n - 1) as f64 / 2.0 + lead * k as f64 + size * 0.35
}
