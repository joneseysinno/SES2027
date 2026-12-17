//! The flat cut: the 3D layout seen from straight above, as SVG for
//! paper (ADR 0117). Nesting reads as plates inside plates; flow still
//! runs left to right; each link is a curve from the right side of where
//! it starts to the left side of where it ends. A link with more than two
//! ends in view meets at its hub, drawn as a dot.
//!
//! Pure: model and layout in, text out. The same layout the screen shows,
//! so drags and folds print as they are.

use std::fmt::Write;

use crate::{GraphModel, Layout};

/// SVG units per mm.
const S: f64 = 0.1;

/// Cut `s` to what fits `width` at `size` (a rough average glyph width),
/// ending in an ellipsis when cut.
fn fit(s: &str, width: f64, size: f64) -> String {
    let max = ((width / (size * 0.55)) as usize).max(4);
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('…');
        t
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// One printable page of what is shown. `title` heads the sheet.
pub fn flat_svg(m: &GraphModel, l: &Layout, title: &str) -> String {
    let shown: Vec<usize> = (0..m.nodes.len()).filter(|&i| l.nodes[i].shown).collect();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &i in &shown {
        let p = &l.nodes[i];
        x0 = x0.min(p.at[0] - p.half[0]);
        x1 = x1.max(p.at[0] + p.half[0]);
        // SVG y runs down; layout y runs away from the viewer.
        y0 = y0.min(-p.at[1] - p.half[1]);
        y1 = y1.max(-p.at[1] + p.half[1]);
    }
    if shown.is_empty() {
        (x0, y0, x1, y1) = (0.0, 0.0, 1000.0, 1000.0);
    }
    let pad = 600.0;
    let head = 900.0;
    let (vx, vy) = ((x0 - pad) * S, (y0 - pad - head) * S);
    let (vw, vh) = ((x1 - x0 + 2.0 * pad) * S, (y1 - y0 + 2.0 * pad + head) * S);
    let mut o = String::new();
    let _ = write!(
        o,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vx:.1} {vy:.1} {vw:.1} {vh:.1}" font-family="sans-serif">"#
    );
    o.push_str(r##"<defs><marker id="a" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M0,0L10,5L0,10z" fill="#555"/></marker></defs>"##);
    let _ = write!(
        o,
        r#"<text x="{:.1}" y="{:.1}" font-size="{:.1}" font-weight="bold">{}</text>"#,
        (x0 - pad) * S + 10.0,
        (y0 - head) * S,
        50.0,
        esc(title)
    );

    // Plates first, shallow to deep, so inner plates sit on outer ones.
    let mut plates: Vec<usize> = shown.iter().copied().filter(|&i| l.nodes[i].plate).collect();
    plates.sort_by(|a, b| l.nodes[*a].at[2].total_cmp(&l.nodes[*b].at[2]));
    for i in plates {
        let p = &l.nodes[i];
        let (x, y) = ((p.at[0] - p.half[0]) * S, (-p.at[1] - p.half[1]) * S);
        let _ = write!(
            o,
            r##"<rect x="{x:.1}" y="{y:.1}" width="{:.1}" height="{:.1}" rx="8" fill="#000" fill-opacity="0.04" stroke="#999"/><text x="{:.1}" y="{:.1}" font-size="22" fill="#666">{}</text>"##,
            2.0 * p.half[0] * S,
            2.0 * p.half[1] * S,
            x + 8.0,
            y + 26.0,
            esc(&m.nodes[i].title)
        );
    }

    // Links, under the cards.
    for (k, link) in m.links.iter().enumerate() {
        let ends: Vec<u32> = {
            let mut v: Vec<u32> = link.ends.iter().filter_map(|e| l.end_at(m, e.node)).collect();
            v.dedup();
            v
        };
        let right = |i: u32| {
            let p = &l.nodes[i as usize];
            ((p.at[0] + p.half[0]) * S, -p.at[1] * S)
        };
        let left = |i: u32| {
            let p = &l.nodes[i as usize];
            ((p.at[0] - p.half[0]) * S, -p.at[1] * S)
        };
        let curve = |o: &mut String, a: (f64, f64), b: (f64, f64), arrow: bool| {
            let dx = ((b.0 - a.0).abs() / 2.0).max(30.0);
            let _ = write!(
                o,
                r##"<path d="M{:.1},{:.1}C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="none" stroke="#555" stroke-width="2"{}/>"##,
                a.0,
                a.1,
                a.0 + dx,
                a.1,
                b.0 - dx,
                b.1,
                b.0,
                b.1,
                if arrow { r#" marker-end="url(#a)""# } else { "" }
            );
        };
        match (ends.as_slice(), l.hubs.get(k).copied().flatten()) {
            ([a, b], _) if a != b => curve(&mut o, right(*a), left(*b), link.directed),
            (many, Some(h)) if many.len() > 2 => {
                let hp = (h[0] * S, -h[1] * S);
                for (n, &e) in many.iter().enumerate() {
                    if n == 0 {
                        curve(&mut o, right(e), hp, false);
                    } else {
                        curve(&mut o, hp, left(e), link.directed);
                    }
                }
                let _ = write!(
                    o,
                    r##"<circle cx="{:.1}" cy="{:.1}" r="9" fill="#c80"/><text x="{:.1}" y="{:.1}" font-size="16" fill="#a60">{}</text>"##,
                    hp.0,
                    hp.1,
                    hp.0 + 12.0,
                    hp.1 - 10.0,
                    esc(&link.word)
                );
            }
            _ => {}
        }
    }

    // Cards on top.
    for &i in &shown {
        let p = &l.nodes[i];
        if p.plate {
            continue;
        }
        let n = &m.nodes[i];
        let (x, y) = ((p.at[0] - p.half[0]) * S, (-p.at[1] - p.half[1]) * S);
        let (w, h) = (2.0 * p.half[0] * S, 2.0 * p.half[1] * S);
        let folded = !m.children()[i].is_empty();
        let _ = write!(
            o,
            r##"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="6" fill="#fff" stroke="#333" stroke-width="{}"/><text x="{:.1}" y="{:.1}" font-size="15">{}</text>"##,
            if folded { 4 } else { 2 },
            x + 6.0,
            y + 20.0,
            esc(&fit(&n.title, w - 12.0, 15.0))
        );
        if !n.subtitle.is_empty() {
            let _ = write!(
                o,
                r##"<text x="{:.1}" y="{:.1}" font-size="11" fill="#666">{}</text>"##,
                x + 6.0,
                y + 38.0,
                esc(&fit(&n.subtitle, w - 12.0, 11.0))
            );
        }
    }
    o.push_str("</svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{End, Hints, Link, Node, lay_out};

    fn node(key: &str, parent: Option<u32>) -> Node {
        Node { key: key.into(), title: format!("{key} <x>"), parent, ..Default::default() }
    }

    fn link(ends: &[u32]) -> Link {
        Link {
            key: String::new(),
            kind: "feeds".into(),
            word: "feeds".into(),
            ends: ends.iter().map(|&n| End { node: Some(n), ..Default::default() }).collect(),
            directed: true,
        }
    }

    #[test]
    fn flat_cut_draws_plates_cards_links_and_hubs() {
        let m = GraphModel {
            nodes: vec![node("pod", None), node("a", Some(0)), node("b", Some(0)), node("c", None), node("d", None)],
            links: vec![link(&[1, 2]), link(&[2, 3, 4])],
            ..Default::default()
        };
        let l = lay_out(&m, &Hints::default());
        let svg = flat_svg(&m, &l, "Page & co");
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains("Page &amp; co"));
        assert!(svg.contains("a &lt;x&gt;"), "titles are escaped");
        // One plate (pod), four cards.
        assert_eq!(svg.matches("fill-opacity=\"0.04\"").count(), 1);
        assert_eq!(svg.matches("fill=\"#fff\"").count(), 4);
        // One plain link and one hub with three spokes.
        assert_eq!(svg.matches("fill=\"none\"").count(), 1 + 3);
        assert_eq!(svg.matches("<circle").count(), 1);
    }

    #[test]
    fn folded_pod_prints_as_one_card() {
        let m = GraphModel {
            nodes: vec![node("pod", None), node("a", Some(0)), node("b", Some(0))],
            links: vec![link(&[1, 2])],
            ..Default::default()
        };
        let mut h = Hints::default();
        h.folded.insert("pod".into());
        let l = lay_out(&m, &h);
        let svg = flat_svg(&m, &l, "t");
        assert_eq!(svg.matches("fill=\"#fff\"").count(), 1);
        assert_eq!(svg.matches("fill=\"none\"").count(), 0, "a link inside a fold is not drawn");
    }
}
