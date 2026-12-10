//! Draws a method's `Sketch` as SVG. The sketch is in model units, y up; the
//! SVG flips y. Items that show an input are clickable and light up when that
//! input is hovered or focused in the form.

use dioxus::prelude::*;
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, normal};

const CSS: &str = r#"
.sk { border: 1px solid var(--line, #ddd); border-radius: 8px; padding: 6px; background: var(--panel, transparent); }
.sk svg { width: 100%; height: auto; max-height: 360px; display: block; }
.sk .r-concrete { fill: #c9c9c9; stroke: #555; }
.sk .r-soil { fill: #e3cfa6; stroke: none; opacity: .75; }
.sk .r-structure { fill: #5d6670; stroke: #333; }
.sk .r-snow { fill: #cfe3f7; stroke: #6a9cc9; opacity: .9; }
.sk .r-diagram { fill: #f4d9b0; stroke: #b9770e; opacity: .85; }
.sk .l-ground { stroke: #7a5b2e; }
.sk .l-outline { stroke: #333; }
.sk .l-hidden { stroke: #777; }
.sk .l-rebar { stroke: #7b1e1e; stroke-linecap: round; }
.sk .l-strut { stroke: #2b6cb0; opacity: .9; }
.sk .l-tie { stroke: #c0392b; stroke-linecap: round; }
.sk .r-opening { fill: #ffffff; stroke: #555; }
.sk .dim line, .sk .dim path { stroke: #2b6cb0; fill: none; }
.sk .dim text, .sk .arr text, .sk .lbl text { fill: currentColor; }
.sk .arr line { stroke: #b03a2e; }
.sk .arr path { fill: #b03a2e; stroke: none; }
.sk .pick { cursor: pointer; }
.sk .pick:hover text { text-decoration: underline; }
.sk .hot text { fill: var(--accent, #2b6cb0); font-weight: 700; }
.sk .hot line { stroke-width: 2.2px; }
.sk table.key { border-collapse: collapse; margin: 6px 0 0; font-size: 12px; font-variant-numeric: tabular-nums; }
.sk table.key th, .sk table.key td { padding: 2px 8px; border-bottom: 1px solid var(--line, #ddd); text-align: right; white-space: nowrap; }
.sk table.key th:first-child, .sk table.key td:first-child { text-align: left; font-weight: 600; }
.sk table.key th { font-weight: 600; color: var(--muted, #666); }
.sk .warn { margin: 4px 0 0; font-size: 12px; color: #b9770e; }
"#;

fn f(v: f64) -> String {
    format!("{v:.3}")
}

#[component]
pub fn SketchView(
    sketch: Sketch,
    /// The input path being hovered or focused in the form.
    #[props(default)]
    highlight: Option<String>,
    on_pick: EventHandler<String>,
) -> Element {
    let Some([x0, y0, x1, y1]) = sketch.bounds() else {
        return rsx! {};
    };
    let size = (x1 - x0).max(y1 - y0).max(1.0);
    let pad = size * 0.12;
    let fs = size * 0.035; // text height in model units
    let view = format!("{} {} {} {}", f(x0 - pad), f(-y1 - pad), f(x1 - x0 + 2.0 * pad), f(y1 - y0 + 2.0 * pad));
    let sw = size * 0.004; // hairline stroke width
    let tick = size * 0.015;
    // Draw order: soil, then structure, then lines, then annotations.
    let order = |i: &Item| match i {
        Item::Region { fill: Fill::Soil, .. } => 0,
        Item::Region { .. } => 1,
        Item::Line { .. } => 2,
        _ => 3,
    };
    let keys: Vec<(Vec<String>, Vec<Vec<String>>)> = sketch
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Key { head, rows, .. } => Some((head.clone(), rows.clone())),
            _ => None,
        })
        .collect();
    let mut items: Vec<Item> = sketch.items.iter().filter(|i| !matches!(i, Item::Key { .. })).cloned().collect();
    items.sort_by_key(order);

    let class_of = |input: &Option<String>, base: &str| -> String {
        let mut c = base.to_string();
        if input.is_some() {
            c.push_str(" pick");
        }
        if input.is_some() && *input == highlight {
            c.push_str(" hot");
        }
        c
    };
    let pick = move |input: Option<String>| {
        move |_| {
            if let Some(p) = &input {
                on_pick.call(p.clone());
            }
        }
    };

    let drawn = items.into_iter().enumerate().map(|(ix, item)| match item {
        Item::Region { points, fill, .. } => {
            let d: Vec<String> = points.iter().map(|p| format!("{},{}", f(p[0]), f(-p[1]))).collect();
            let cls = match fill {
                Fill::Concrete => "r-concrete",
                Fill::Soil => "r-soil",
                Fill::Structure => "r-structure",
                Fill::Snow => "r-snow",
                Fill::Diagram => "r-diagram",
                Fill::Opening => "r-opening",
            };
            // Dashes scale with the picture, like the stroke width.
            let dash = if matches!(fill, Fill::Opening) { format!("{} {}", f(sw * 3.0), f(sw * 2.0)) } else { String::from("none") };
            rsx! { polygon { key: "{ix}", class: cls, stroke_width: f(sw), stroke_dasharray: dash, points: d.join(" ") } }
        }
        Item::Line { a, b, stroke } => {
            let cls = match stroke {
                Stroke::Ground => "l-ground",
                Stroke::Outline => "l-outline",
                Stroke::Hidden => "l-hidden",
                Stroke::Rebar => "l-rebar",
                Stroke::Strut => "l-strut",
                Stroke::Tie => "l-tie",
            };
            let w = match stroke {
                Stroke::Ground => sw * 2.0,
                Stroke::Rebar => sw * 2.2,
                Stroke::Strut | Stroke::Tie => sw * 3.0,
                _ => sw,
            };
            // Dashes scale with the picture, like the stroke width.
            let dash = match stroke {
                Stroke::Hidden => format!("{} {}", f(sw * 4.0), f(sw * 3.0)),
                Stroke::Strut => format!("{} {}", f(w * 2.5), f(w * 1.5)),
                _ => String::from("none"),
            };
            rsx! { line { key: "{ix}", class: cls, stroke_width: f(w), stroke_dasharray: dash, x1: f(a[0]), y1: f(-a[1]), x2: f(b[0]), y2: f(-b[1]) } }
        }
        Item::Dim { a, b, offset, text, input, .. } => {
            let (nx, ny) = normal(a, b);
            let pa = [a[0] + nx * offset, a[1] + ny * offset];
            let pb = [b[0] + nx * offset, b[1] + ny * offset];
            let ext = offset.signum() * tick;
            let mid = [(pa[0] + pb[0]) / 2.0 + nx * (fs * 0.7) * offset.signum(), (pa[1] + pb[1]) / 2.0 + ny * (fs * 0.7) * offset.signum()];
            // Text along the line, kept upright.
            let mut ang = (-(pb[1] - pa[1])).atan2(pb[0] - pa[0]).to_degrees();
            if ang > 90.0 {
                ang -= 180.0;
            } else if ang <= -90.0 {
                ang += 180.0;
            }
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = (dx * dx + dy * dy).sqrt().max(1e-9);
            let (ux, uy) = (dx / len * tick, dy / len * tick);
            let t = |p: [f64; 2]| format!("M{},{} L{},{}", f(p[0] - nx * tick + ux), f(-(p[1] - ny * tick + uy)), f(p[0] + nx * tick - ux), f(-(p[1] + ny * tick - uy)));
            let ticks = format!("{} {}", t(pa), t(pb));
            rsx! {
                g { key: "{ix}", class: class_of(&input, "dim"), onclick: pick(input.clone()),
                    title { "{text}" }
                    line { stroke_width: f(sw), x1: f(a[0] + nx * ext * 0.4), y1: f(-(a[1] + ny * ext * 0.4)), x2: f(pa[0] + nx * ext), y2: f(-(pa[1] + ny * ext)) }
                    line { stroke_width: f(sw), x1: f(b[0] + nx * ext * 0.4), y1: f(-(b[1] + ny * ext * 0.4)), x2: f(pb[0] + nx * ext), y2: f(-(pb[1] + ny * ext)) }
                    line { stroke_width: f(sw), x1: f(pa[0]), y1: f(-pa[1]), x2: f(pb[0]), y2: f(-pb[1]) }
                    path { stroke_width: f(sw * 1.5), d: ticks }
                    text {
                        font_size: f(fs),
                        text_anchor: "middle",
                        dominant_baseline: "middle",
                        transform: format!("rotate({} {} {})", f(ang), f(mid[0]), f(-mid[1])),
                        x: f(mid[0]),
                        y: f(-mid[1]),
                        "{text}"
                    }
                }
            }
        }
        Item::Arrow { at, dir, text, input, .. } => {
            let tail = [at[0] - dir[0], at[1] - dir[1]];
            let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt().max(1e-9);
            let (ux, uy) = (dir[0] / len, dir[1] / len);
            // The head never eats the whole shaft on a short arrow.
            let h = (fs * 0.8).min(len * 0.45);
            let base = [at[0] - ux * h, at[1] - uy * h];
            let head = format!(
                "M{},{} L{},{} L{},{} Z",
                f(at[0]), f(-at[1]),
                f(base[0] - uy * h * 0.45), f(-(base[1] + ux * h * 0.45)),
                f(base[0] + uy * h * 0.45), f(-(base[1] - ux * h * 0.45)),
            );
            let anchor = if ux.abs() > uy.abs() { "end" } else { "middle" };
            let tx = if ux.abs() > uy.abs() { tail[0] - ux.signum() * fs * 0.3 } else { tail[0] };
            let ty = if ux.abs() > uy.abs() { tail[1] } else { tail[1] - uy.signum() * fs * 0.4 };
            let anchor = if ux < -0.5 { "start" } else { anchor };
            rsx! {
                g { key: "{ix}", class: class_of(&input, "arr"), onclick: pick(input.clone()),
                    title { "{text}" }
                    line { stroke_width: f(sw * 1.5), x1: f(tail[0]), y1: f(-tail[1]), x2: f(base[0]), y2: f(-base[1]) }
                    path { d: head }
                    if !text.is_empty() {
                        text { font_size: f(fs), text_anchor: anchor, dominant_baseline: "middle", x: f(tx), y: f(-ty), "{text}" }
                    }
                }
            }
        }
        Item::Note { at, text, size, anchor, .. } => {
            let a = match anchor {
                Anchor::Start => "start",
                Anchor::Middle => "middle",
                Anchor::End => "end",
            };
            rsx! {
                g { key: "{ix}", class: "lbl",
                    text { font_size: f(size), text_anchor: a, dominant_baseline: "middle", x: f(at[0]), y: f(-at[1]), "{text}" }
                }
            }
        }
        Item::Label { at, text, input, .. } => rsx! {
            g { key: "{ix}", class: class_of(&input, "lbl"), onclick: pick(input.clone()),
                text { font_size: f(fs), text_anchor: "middle", dominant_baseline: "middle", x: f(at[0]), y: f(-at[1]), "{text}" }
            }
        },
        Item::Key { .. } => rsx! {},
    });

    rsx! {
        style { {CSS} }
        div { class: "sk",
            svg { view_box: view, xmlns: "http://www.w3.org/2000/svg", role: "img",
                {drawn}
            }
            for (head, rows) in keys.into_iter() {
                table { class: "key",
                    thead { tr { for h in head.iter() { th { "{h}" } } } }
                    tbody {
                        for row in rows.iter() {
                            tr { for c in row.iter() { td { "{c}" } } }
                        }
                    }
                }
            }
            for w in sketch.warnings.iter() {
                p { class: "warn", "{w}" }
            }
        }
    }
}
