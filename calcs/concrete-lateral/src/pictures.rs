//! Result pictures: the forces and stresses around each opening, the
//! strut-and-tie model of each lintel, and how its bars are placed. They are
//! drawn from a finished run, so every number on them is a result.

use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, View};
use ses_concrete::rebar::Bar;

use crate::shearwall::{OpeningInput, SegmentView, SpecialWallInput, SpecialWallResult, StmView};

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn label(id: impl Into<String>, at: [f64; 2], text: impl Into<String>) -> Item {
    Item::Label {
        id: id.into(),
        at,
        text: text.into(),
        input: None,
    }
}

fn note(id: impl Into<String>, at: [f64; 2], text: impl Into<String>, size: f64, anchor: Anchor) -> Item {
    Item::Note {
        id: id.into(),
        at,
        text: text.into(),
        size,
        anchor,
    }
}

fn arrow(id: impl Into<String>, at: [f64; 2], dir: [f64; 2], text: impl Into<String>) -> Item {
    Item::Arrow {
        id: id.into(),
        at,
        dir,
        text: text.into(),
        input: None,
    }
}

fn dim(
    id: impl Into<String>,
    a: [f64; 2],
    b: [f64; 2],
    offset: f64,
    text: impl Into<String>,
) -> Item {
    Item::Dim {
        id: id.into(),
        a,
        b,
        offset,
        text: text.into(),
        input: None,
    }
}

/// A bar seen end-on: a small filled square of the bar's diameter.
fn dot(id: impl Into<String>, x: f64, y: f64, d: f64) -> Item {
    let r = d / 2.0;
    Item::Region {
        id: id.into(),
        points: rect(x - r, y - r, x + r, y + r),
        fill: Fill::Structure,
    }
}

fn gravity(v: f64) -> String {
    if v.abs() < 0.05 { "–".into() } else { format!("{v:.1}") }
}

fn kip(v: f64) -> String {
    format!("{:.1} k", v.abs())
}

/// Every result picture, in reading order.
pub fn result_views(i: &SpecialWallInput, r: &SpecialWallResult) -> Vec<View> {
    let designed = i.with_design(&r.design);
    let i = &designed;
    let mut out = Vec::new();
    if !r.segments.is_empty() || !r.point_loads.is_empty() {
        out.push(View {
            id: "opening-forces".into(),
            title: if r.segments.is_empty() {
                "Point loads on the wall".into()
            } else {
                "Forces and stresses at the openings".into()
            },
            sketch: opening_forces(i, r),
        });
    }
    for (n, seg) in r.segments.iter().enumerate() {
        let Some(stm) = &seg.stm else { continue };
        let opening = opening_of(i, seg);
        out.push(View {
            id: format!("stm-{n}"),
            title: format!("{} — strut and tie", seg.name),
            sketch: lintel_stm(i, seg, stm, opening),
        });
        out.push(View {
            id: format!("lintel-bars-{n}"),
            title: format!("{} — bars, C-hooks and anchorage", seg.name),
            sketch: lintel_bars(i, seg, stm, opening),
        });
        out.push(View {
            id: format!("lintel-section-{n}"),
            title: format!("{} — section through the lintel", seg.name),
            sketch: lintel_section(i, seg, opening),
        });
    }
    out.push(View {
        id: "jamb-plan".into(),
        title: "Jamb and free edge — plan".into(),
        sketch: jamb_plan(i, r),
    });
    out
}

fn opening_of<'a>(i: &'a SpecialWallInput, seg: &SegmentView) -> Option<&'a OpeningInput> {
    i.openings.iter().find(|o| {
        (o.x_ft - seg.x0_ft).abs() < 1e-3 && ((o.sill_ft + o.height_ft) - seg.y0_ft).abs() < 1e-3
    })
}

/// Wall elevation with every pier and lintel tagged where it is, the forces
/// drawn as arrows, and the numbers in a key table under the picture so no two
/// labels can land on each other. Load to the right.
fn opening_forces(i: &SpecialWallInput, r: &SpecialWallResult) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let hw = i.hw_ft.max(0.1);
    // One text height for the whole picture, about 1/45 of the wall's larger side.
    let fs = (lw.max(hw) / 34.0).max(0.12);
    let u = fs * 2.6; // arrow length
    let mut items = vec![
        Item::Region {
            id: "wall".into(),
            points: rect(0.0, 0.0, lw, hw),
            fill: Fill::Concrete,
        },
        line([-0.5, 0.0], [lw + 0.5, 0.0], Stroke::Ground),
    ];
    for (n, o) in i.openings.iter().enumerate() {
        let x0 = o.x_ft.clamp(0.0, lw);
        let x1 = (o.x_ft + o.width_ft).clamp(x0, lw);
        let y0 = o.sill_ft.clamp(0.0, hw);
        let y1 = (o.sill_ft + o.height_ft).clamp(y0, hw);
        items.push(Item::Region {
            id: format!("hole-{n}"),
            points: rect(x0, y0, x1.max(x0 + 0.05), y1.max(y0 + 0.05)),
            fill: Fill::Opening,
        });
    }
    let mut stacked: Vec<f64> = Vec::new();
    for (k, case) in r.cases.iter().enumerate() {
        for (m, f) in case.forces.iter().enumerate() {
            let h = f.height_ft.clamp(0.0, hw);
            let n = stacked.iter().filter(|y| (**y - h).abs() < 1e-6).count() as f64;
            stacked.push(h);
            let y = (h - n * fs * 2.2).max(0.0);
            items.push(arrow(format!("applied-{k}-{m}"), [0.0, y], [u * 1.4, 0.0], String::new()));
            items.push(note(
                format!("applied-t-{k}-{m}"),
                [-u * 1.4 - fs * 0.4, y + fs * 1.2],
                format!("{} {}", case.kind.letter(), kip(f.kips)),
                fs,
                Anchor::Start,
            ));
        }
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut piers = 0;
    let mut lintels = 0;
    for (n, s) in r.segments.iter().enumerate() {
        let (x0, x1, y0, y1) = (s.x0_ft, s.x1_ft, s.y0_ft, s.y1_ft);
        let xm = (x0 + x1) / 2.0;
        let ym = (y0 + y1) / 2.0;
        if s.role == "pier" {
            piers += 1;
            let tag = format!("P{piers}");
            // Tag size shrinks to fit a narrow pier, never above the picture size.
            // The tag keeps to the middle half, so the axial arrow near the left edge stays clear.
            let t = fs.min((x1 - x0) * 0.5 / 1.35).max(fs * 0.4);
            items.push(note(format!("ptag-{n}"), [xm, ym], tag.clone(), t * 1.2, Anchor::Middle));
            // Axial from the couple, at the bottom of the band, off to the left of the tag.
            if s.pu_kips.abs() > 0.05 {
                let comp = s.pu_kips > 0.0;
                let xa = x0 + (x1 - x0) * 0.15;
                let (at, dir) = if comp {
                    ([xa, y0], [0.0, u * 0.6])
                } else {
                    ([xa, y0 - u * 0.6], [0.0, -u * 0.6])
                };
                items.push(arrow(format!("pp-{n}"), at, dir, String::new()));
            }
            rows.push(vec![
                tag.clone(),
                s.name.clone(),
                format!("{:.1}", s.vu_kips.abs()),
                if s.pu_kips > 0.05 {
                    format!("{:.1} C", s.pu_kips)
                } else if s.pu_kips < -0.05 {
                    format!("{:.1} T", -s.pu_kips)
                } else {
                    "0".into()
                },
                gravity(s.gravity_kips),
                format!("{:.1}", s.mu_kip_ft),
                format!("{:.0}", s.shear_stress_psi),
                format!("{:+.0} / {:+.0}", s.sigma_min_psi, s.sigma_max_psi),
                "–".into(),
                "–".into(),
            ]);
        } else if let Some(stm) = &s.stm {
            lintels += 1;
            let tag = format!("L{lintels}");
            // The model inside the lintel.
            let d = stm.d_prime_in / 12.0;
            let a = stm.panel_in / 12.0;
            for k in 0..stm.panels {
                let xa = x0 + k as f64 * a;
                items.push(line([xa, y1 - d], [xa + a, y0 + d], Stroke::Strut));
            }
            items.push(line([x0 - 0.3, y1 - d], [x1 + 0.3, y1 - d], Stroke::Tie));
            items.push(line([x0 - 0.3, y0 + d], [x1 + 0.3, y0 + d], Stroke::Tie));
            // End shears in double curvature: down at the left jamb, up at the right.
            items.push(arrow(format!("lv0-{n}"), [x0, y0 + d], [0.0, -u * 0.5], String::new()));
            items.push(arrow(format!("lv1-{n}"), [x1, y1 - d], [0.0, u * 0.5], String::new()));
            let t = fs.min((y1 - y0) * 0.5).max(fs * 0.5);
            // Step aside from a point-load arrow that comes down here.
            let mut lx = xm;
            for p in &i.point_loads {
                if (p.x_ft - lx).abs() < t * 1.2 {
                    lx = p.x_ft + if lx >= p.x_ft { 1.0 } else { -1.0 } * t * 1.6;
                }
            }
            items.push(note(
                format!("ltag-{n}"),
                // Above the wall top, clear of the strut and ties.
                [lx, y1 + t * 1.1],
                tag.clone(),
                t * 1.2,
                Anchor::Middle,
            ));
            rows.push(vec![
                tag.clone(),
                s.name.clone(),
                format!("{:.1}", s.vu_kips.abs()),
                "–".into(),
                gravity(s.gravity_kips),
                format!("±{:.1}", s.mu_kip_ft),
                format!("{:.0}", s.shear_stress_psi),
                format!("±{:.0}", s.sigma_max_psi),
                format!("{:.1}", stm.strut_kips),
                format!("{:.1}", stm.chord_kips),
            ]);
        }
    }
    // Base shear below the axial arrows that cross the ground line.
    items.push(arrow("base", [lw * 0.5, -u * 0.6 - fs * 0.9], [-u * 1.2, 0.0], String::new()));
    // Point loads come down on the top; their checks are a second key.
    let mut point_rows = Vec::new();
    for (n, p) in i.point_loads.iter().enumerate() {
        let tag = format!("G{}", n + 1);
        let x = p.x_ft.clamp(0.0, lw);
        items.push(arrow(format!("pt-{n}"), [x, hw], [0.0, -u], String::new()));
        items.push(note(format!("pt-t-{n}"), [x, hw + u + fs * 0.7], tag.clone(), fs, Anchor::Middle));
        if let Some(c) = r.point_loads.get(n) {
            point_rows.push(vec![
                tag,
                c.name.clone(),
                format!("{:.2}", c.x_ft),
                format!("{:.1}", c.pu_kips),
                format!("{:.0}", c.be_in),
                format!("{:.1}", c.phi_pn_kips),
                format!("{:.1}", c.phi_bn_kips),
                format!("{:.2}", c.axial_ratio.max(c.bearing_ratio)),
            ]);
        }
    }
    // The numbers go in a key under the picture: tags on the drawing, rows here.
    if !rows.is_empty() {
        items.push(Item::Key {
            id: "key".into(),
            head: [
                "", "Part", "V k", "P k", "Gravity k", "M k-ft", "τ psi", "σ psi", "Strut C k",
                "Ties T k",
            ]
            .map(String::from)
            .to_vec(),
            rows,
        });
    }
    if !point_rows.is_empty() {
        items.push(Item::Key {
            id: "point-key".into(),
            head: ["", "Point load", "x ft", "Pu k", "be in", "φPn k", "φBn k", "D/C"]
                .map(String::from)
                .to_vec(),
            rows: point_rows,
        });
    }
    Sketch {
        items,
        warnings: vec![
            "Load to the right; in an earthquake it reverses, and so does every force and stress. P is the axial from the overturning couple (arrows at the bottom of each pier). σ is psi at the bottom of the pier band, left edge / right edge, + compression (P/A ± Mc/I).".into(),
            "Lintel: blue dashed is the concrete strut (C), red the top and bottom bars as ties (T); arrows are its end shears.".into(),
            "Gravity: a pier's axial from the entered Pu and the point loads with the governing case (most compression); a lintel's end shear from point loads over its opening. G: point loads, with gravity alone (Pu), the effective length be (11.2.3.1), and the wall (φPn, 11.5.3.1) and bearing (φBn, 22.8) under each.".into(),
        ],
    }
}

/// The lintel's truss, in inches, with the jamb stubs either side.
fn lintel_stm(
    i: &SpecialWallInput,
    seg: &SegmentView,
    m: &StmView,
    opening: Option<&OpeningInput>,
) -> Sketch {
    let ln = (seg.x1_ft - seg.x0_ft) * 12.0;
    let h = (seg.y1_ft - seg.y0_ft) * 12.0;
    let stub = (m.anchorage_in + 6.0).min(48.0).max(12.0);
    let d = m.d_prime_in;
    let a = m.panel_in;
    let mut items = vec![
        Item::Region {
            id: "lintel".into(),
            points: rect(-stub, 0.0, ln + stub, h),
            fill: Fill::Concrete,
        },
        Item::Region {
            id: "under".into(),
            points: rect(0.0, -h.min(24.0), ln, 0.0),
            fill: Fill::Opening,
        },
        Item::Region {
            id: "jamb-l".into(),
            points: rect(-stub, -h.min(24.0), 0.0, 0.0),
            fill: Fill::Concrete,
        },
        Item::Region {
            id: "jamb-r".into(),
            points: rect(ln, -h.min(24.0), ln + stub, 0.0),
            fill: Fill::Concrete,
        },
        line([-stub * 0.8, h - d], [ln + stub * 0.8, h - d], Stroke::Tie),
        line([-stub * 0.8, d], [ln + stub * 0.8, d], Stroke::Tie),
    ];
    for k in 0..m.panels {
        let xa = k as f64 * a;
        items.push(line([xa, h - d], [xa + a, d], Stroke::Strut));
        if k > 0 {
            items.push(line([xa, d], [xa, h - d], Stroke::Tie));
        }
    }
    let size = (ln + 2.0 * stub).max(h + h.min(24.0));
    let fs = size / 30.0;
    let gap = fs * 1.2;
    let theta = m.theta_deg.to_radians();
    // Strut force on the upper-right side of the first strut's midpoint.
    let (sx, sy) = (a / 2.0, h / 2.0);
    items.push(note(
        "strut",
        [sx + gap * theta.sin(), sy + gap * theta.cos()],
        format!("C {}", kip(m.strut_kips)),
        fs,
        Anchor::Start,
    ));
    items.push(note(
        "theta",
        // Inside the angle between strut and bottom tie, far enough left to clear the strut.
        [a - gap * 3.5, d + gap * 0.7],
        format!("θ {:.0}°", m.theta_deg),
        fs,
        Anchor::End,
    ));
    // Tie forces over the stubs, clear of the struts and the C-hooks.
    items.push(note(
        "top",
        [-stub * 0.9, h + gap],
        format!("top tie T {}", kip(m.chord_kips)),
        fs,
        Anchor::Start,
    ));
    items.push(note(
        "bot",
        [ln + stub * 0.9, -gap],
        format!("bottom tie T {}", kip(m.chord_kips)),
        fs,
        Anchor::End,
    ));
    if m.panels > 1 {
        items.push(note(
            "vtie",
            [a, h + gap],
            format!("C-hooks {} each", kip(m.hook_kips)),
            fs,
            Anchor::Middle,
        ));
    }
    items.push(dim(
        "z",
        [-stub, d],
        [-stub, h - d],
        gap * 1.5,
        format!("z = {:.1} in", m.z_in),
    ));
    items.push(dim(
        "ln",
        [0.0, -h.min(24.0)],
        [ln, -h.min(24.0)],
        -4.0,
        format!("ℓn = {ln:.0} in"),
    ));
    items.push(dim(
        "h",
        [ln + stub, 0.0],
        [ln + stub, h],
        -4.0,
        format!("h = {h:.0} in"),
    ));
    let mut warnings = vec![format!(
        "V {} through the lintel. End nodes are C-C-T. {} panel(s); struts at θ ≥ 25° to the ties (23.2.7). Strut D/C {:.2}, chord D/C {:.2}{}.",
        kip(m.strut_kips * m.theta_deg.to_radians().sin()),
        m.panels,
        m.strut_ratio,
        m.chord_ratio,
        if m.panels > 1 {
            format!(", C-hook D/C {:.2}", m.hook_ratio)
        } else {
            String::new()
        }
    )];
    if m.diagonal_required {
        warnings.push("ℓn/h < 2 and Vu > 4λ√f′c Acw: 18.10.7.2 asks for diagonal bars.".into());
    }
    if let Some(o) = opening {
        warnings.push(format!(
            "Ties: {:.0} {} top and bottom. Shear reverses, so the mirror truss uses the same bars.",
            o.lintel_count,
            o.lintel_bar.label()
        ));
    }
    let _ = i;
    Sketch { items, warnings }
}

/// How the bars go in: chords extended past each jamb, C-hooks around them,
/// jamb bars beside the opening.
fn lintel_bars(
    i: &SpecialWallInput,
    seg: &SegmentView,
    m: &StmView,
    opening: Option<&OpeningInput>,
) -> Sketch {
    let ln = (seg.x1_ft - seg.x0_ft) * 12.0;
    let h = (seg.y1_ft - seg.y0_ft) * 12.0;
    let ext = m.anchorage_in.max(12.0);
    let stub = ext + 8.0;
    let d = m.d_prime_in;
    let below = h.min(30.0);
    let mut items = vec![
        Item::Region {
            id: "lintel".into(),
            points: rect(-stub, 0.0, ln + stub, h),
            fill: Fill::Concrete,
        },
        Item::Region {
            id: "under".into(),
            points: rect(0.0, -below, ln, 0.0),
            fill: Fill::Opening,
        },
        Item::Region {
            id: "jamb-l".into(),
            points: rect(-stub, -below, 0.0, 0.0),
            fill: Fill::Concrete,
        },
        Item::Region {
            id: "jamb-r".into(),
            points: rect(ln, -below, ln + stub, 0.0),
            fill: Fill::Concrete,
        },
    ];
    // Chords, top and bottom, past both jambs.
    for (id, y) in [("top", h - d), ("bot", d)] {
        let _ = id;
        items.push(line([-ext, y], [ln + ext, y], Stroke::Rebar));
    }
    // C-hooks: a vertical leg with a 180° return around each chord.
    let (hook_bar, spacing) = opening
        .map(|o| (o.hook_bar, o.hook_spacing_in))
        .unwrap_or((Bar::N4, 0.0));
    if spacing > 0.0 {
        let n = ((ln - 4.0) / spacing).floor().max(0.0) as usize + 1;
        let used = (n.saturating_sub(1)) as f64 * spacing;
        let x_start = (ln - used) / 2.0;
        let r = (hook_bar.dia() * 3.0).max(1.0);
        for k in 0..n {
            let x = x_start + k as f64 * spacing;
            let (yb, yt) = (d - r * 0.5, h - d + r * 0.5);
            items.push(line([x, yb], [x, yt], Stroke::Rebar));
            items.push(line([x, yt], [x + r, yt], Stroke::Rebar));
            items.push(line([x + r, yt], [x + r, yt - r], Stroke::Rebar));
            items.push(line([x, yb], [x + r, yb], Stroke::Rebar));
            items.push(line([x + r, yb], [x + r, yb + r], Stroke::Rebar));
        }
        items.push(label(
            "hooks",
            [ln / 2.0, -h.min(30.0) * 0.35],
            format!("{} C-hooks @ {:.0} in", hook_bar.label(), spacing),
        ));
    } else {
        items.push(label("hooks", [ln / 2.0, h / 2.0], "no C-hooks entered"));
    }
    // Jamb bars beside the opening, from below into the lintel.
    let jb = opening.map(|o| o.jamb_bar).unwrap_or(Bar::N5);
    let cover = i.cover_in.unwrap_or(0.0).max(0.0);
    for (id, x) in [("jl", -cover - jb.dia()), ("jr", ln + cover + jb.dia())] {
        items.push(line([x, -below], [x, h - d - 1.0], Stroke::Rebar));
        items.push(line(
            [x, h - d - 1.0],
            [x + if id == "jl" { 4.0 } else { -4.0 }, h - d - 1.0],
            Stroke::Rebar,
        ));
    }
    if let Some(o) = opening {
        // Above the extension dims, so the two never share a row.
        let fs = (ln + 2.0 * ext).max(h + below) * 0.035;
        items.push(note(
            "chords",
            [ln / 2.0, h + 3.0 + fs * 2.4],
            format!(
                "{:.0} {} top, {:.0} {} bottom",
                o.lintel_count,
                o.lintel_bar.label(),
                o.lintel_count,
                o.lintel_bar.label()
            ),
            fs,
            Anchor::Middle,
        ));
        items.push(label(
            "jambs",
            [-stub / 2.0, -below / 2.0],
            format!("{:.0} {} jamb", o.jamb_count, o.jamb_bar.label()),
        ));
        items.push(label(
            "jambs-r",
            [ln + stub / 2.0, -below / 2.0],
            format!("{:.0} {} jamb", o.jamb_count, o.jamb_bar.label()),
        ));
    }
    items.push(dim(
        "ext-l",
        [-ext, h],
        [0.0, h],
        3.0,
        format!("{:.0} in", ext),
    ));
    items.push(dim(
        "ext-r",
        [ln, h],
        [ln + ext, h],
        3.0,
        format!("{:.0} in", ext),
    ));
    items.push(dim(
        "ln",
        [0.0, -below],
        [ln, -below],
        -3.0,
        format!("ℓn = {ln:.0} in"),
    ));
    Sketch {
        items,
        warnings: vec![
            format!(
                "Extend top and bottom bars {ext:.0} in past each jamb (straight ℓd at 1.25 fy, 23.11). A standard hook into the jamb may replace part of it."
            ),
            "C-hooks wrap the top and bottom bars with 180° returns, alternating the open side. They are the vertical ties and hold the single curtain in the form.".into(),
        ],
    }
}

/// Cross section through the lintel: core, foam, the single curtain and a C-hook.
fn lintel_section(
    i: &SpecialWallInput,
    seg: &SegmentView,
    opening: Option<&OpeningInput>,
) -> Sketch {
    let t = i.tw_in.max(1.0);
    let h = ((seg.y1_ft - seg.y0_ft) * 12.0).max(4.0);
    let foam = 2.5;
    let (chord, count, hook) = opening
        .map(|o| (o.lintel_bar, o.lintel_count, o.hook_bar))
        .unwrap_or((Bar::N5, 2.0, Bar::N4));
    let cover = i.cover_in.unwrap_or(0.0).max(0.0);
    let db = chord.dia();
    let hd = hook.dia();
    let yb = cover + hd + db / 2.0;
    let yt = h - yb;
    let two = i.curtains.count() == 2;
    let mut items = vec![
        Item::Region {
            id: "core".into(),
            points: rect(0.0, 0.0, t, h),
            fill: Fill::Concrete,
        },
        line([-foam, 0.0], [-foam, h], Stroke::Hidden),
        line([t + foam, 0.0], [t + foam, h], Stroke::Hidden),
        label("foam", [t / 2.0, -5.5], "foam each side (not structure)"),
        line([-foam, 0.0], [t + foam, 0.0], Stroke::Outline),
    ];
    let xs: Vec<f64> = if two {
        vec![cover + hd + db / 2.0, t - cover - hd - db / 2.0]
    } else {
        // Single curtain: bars side by side at mid-thickness.
        let n = count.round().max(1.0) as usize;
        let gap = db * 1.5;
        let w = (n as f64 - 1.0) * gap;
        (0..n).map(|k| t / 2.0 - w / 2.0 + k as f64 * gap).collect()
    };
    for (k, x) in xs.iter().enumerate() {
        items.push(dot(format!("bt-{k}"), *x, yt, db));
        items.push(dot(format!("bb-{k}"), *x, yb, db));
    }
    // The C-hook: one leg up the middle with a return over the top and under the bottom bars.
    let xl = xs.iter().cloned().fold(f64::MAX, f64::min) - db / 2.0 - hd / 2.0;
    let xr = xs.iter().cloned().fold(f64::MIN, f64::max) + db / 2.0 + hd / 2.0;
    let top = yt + db / 2.0 + hd / 2.0;
    let bot = yb - db / 2.0 - hd / 2.0;
    items.push(line([xl, bot], [xl, top], Stroke::Rebar));
    items.push(line([xl, top], [xr, top], Stroke::Rebar));
    items.push(line(
        [xr, top],
        [xr, top - 2.0 * hd.max(0.5)],
        Stroke::Rebar,
    ));
    items.push(line([xl, bot], [xr, bot], Stroke::Rebar));
    items.push(line(
        [xr, bot],
        [xr, bot + 2.0 * hd.max(0.5)],
        Stroke::Rebar,
    ));
    items.push(dim(
        "t",
        [0.0, 0.0],
        [t, 0.0],
        -1.5,
        format!("core {:.1} in", i.tw_in),
    ));
    items.push(dim(
        "h",
        [-foam, 0.0],
        [-foam, h],
        2.0,
        format!("h = {h:.0} in"),
    ));
    let side = t + foam + 9.0;
    items.push(label(
        "chord-t",
        [side, yt],
        format!("{count:.0} {} top", chord.label()),
    ));
    items.push(label(
        "chord-b",
        [side, yb],
        format!("{count:.0} {} bottom", chord.label()),
    ));
    items.push(label(
        "hook",
        [side, h / 2.0],
        format!("{} C-hook", hook.label()),
    ));
    items.push(label(
        "cov",
        [side, h - cover / 2.0 + 2.5],
        format!("cover {cover:.2} in"),
    ));
    items.push(line([t + foam + 1.0, yt], [xr + 0.5, yt], Stroke::Hidden));
    items.push(line([t + foam + 1.0, yb], [xr + 0.5, yb], Stroke::Hidden));
    items.push(line(
        [t + foam + 1.0, h / 2.0],
        [xl, h / 2.0],
        Stroke::Hidden,
    ));
    Sketch {
        items,
        warnings: vec![if two {
            "Two curtains: the C-hook laps around both faces' bars.".into()
        } else {
            "Single curtain at mid-thickness. Foam forms are not structure: t is the core.".into()
        }],
    }
}

/// Plan at a jamb or the free end: how the horizontal bar ends.
fn jamb_plan(i: &SpecialWallInput, r: &SpecialWallResult) -> Sketch {
    let t = i.tw_in.max(1.0);
    let len = 24.0;
    let cover = i.cover_in.unwrap_or(0.0).max(0.0);
    let h_bar = i.horizontal_bar;
    let hd = h_bar.dia();
    let (jbar, jcount) = i
        .openings
        .first()
        .map(|o| (o.jamb_bar, o.jamb_count))
        .unwrap_or((i.left.bar, i.left.count));
    let jd = jbar.dia();
    let two = i.curtains.count() == 2;
    let edge_hooks = r
        .steps
        .iter()
        .any(|s| s.note.contains("standard hook around the edge bars"));
    let mut items = vec![
        Item::Region {
            id: "wall".into(),
            points: rect(0.0, 0.0, len, t),
            fill: Fill::Concrete,
        },
        Item::Region {
            id: "void".into(),
            points: rect(len, 0.0, len + 8.0, t),
            fill: Fill::Opening,
        },
    ];
    let x_edge = len - cover - hd - jd / 2.0;
    let rows: Vec<f64> = if two {
        vec![cover + hd + jd / 2.0, t - cover - hd - jd / 2.0]
    } else {
        vec![t / 2.0]
    };
    let n = jcount.round().max(1.0) as usize;
    for (k, y) in rows.iter().enumerate() {
        for j in 0..n.div_ceil(rows.len()).max(1) {
            items.push(dot(
                format!("jb-{k}-{j}"),
                x_edge - j as f64 * jd * 2.0,
                *y,
                jd,
            ));
        }
    }
    let y = rows[0];
    let back = x_edge - (n.div_ceil(rows.len()).max(1) as f64 - 1.0) * jd * 2.0;
    if two {
        // U-bar around the edge bars, spliced to both curtains.
        let (y0, y1) = (rows[0] - jd / 2.0 - hd / 2.0, rows[1] + jd / 2.0 + hd / 2.0);
        let xe = x_edge + jd / 2.0 + hd / 2.0;
        items.push(line([2.0, y0], [xe, y0], Stroke::Rebar));
        items.push(line([xe, y0], [xe, y1], Stroke::Rebar));
        items.push(line([xe, y1], [2.0, y1], Stroke::Rebar));
        items.push(label(
            "u",
            [len / 2.0, t + 1.2],
            format!(
                "{} U-bar around the edge bars, lap to each curtain",
                h_bar.label()
            ),
        ));
    } else {
        // Single curtain: the horizontal bar hooks 180° around the last jamb bar.
        let xe = x_edge + jd / 2.0 + hd / 2.0;
        let r = jd / 2.0 + hd / 2.0;
        items.push(line([0.0, y - r], [xe, y - r], Stroke::Rebar));
        items.push(line([xe, y - r], [xe, y + r], Stroke::Rebar));
        items.push(line([xe, y + r], [back - 2.0, y + r], Stroke::Rebar));
        items.push(label(
            "hk",
            [len / 2.0, t + 1.2],
            format!(
                "{} horizontal: 180° hook around the jamb bars",
                h_bar.label()
            ),
        ));
    }
    items.push(label(
        "jl",
        [x_edge - 4.0, -1.4],
        format!("{jcount:.0} {} jamb or edge bars", jbar.label()),
    ));
    items.push(dim(
        "t",
        [0.0, 0.0],
        [0.0, t],
        1.2,
        format!("{:.1} in", i.tw_in),
    ));
    Sketch {
        items,
        warnings: vec![if edge_hooks {
            "Vu ≥ λ√f′c Acv: 18.10.6.5(b) requires this hook (or U-stirrups) on horizontal bars that end at the edge.".into()
        } else {
            "Vu < λ√f′c Acv: 18.10.6.5(b) does not require the hook, but it is good practice at a jamb.".into()
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shearwall::{Curtains, evaluate};

    #[test]
    fn an_icf_wall_with_a_window_draws_every_picture_finite() {
        let mut i = SpecialWallInput::example();
        i.tw_in = 6.0;
        i.curtains = Curtains::One;
        i.lw_ft = 16.0;
        i.hw_ft = 10.0;
        i.loads[0].kips = 20.0;
        i.include_self_weight = false;
        i.openings = vec![OpeningInput {
            name: "W1".into(),
            x_ft: 6.0,
            sill_ft: 3.0,
            width_ft: 4.0,
            height_ft: 4.0,
            jamb_count: 2.0,
            jamb_bar: Bar::N5,
            lintel_count: 2.0,
            lintel_bar: Bar::N5,
            hook_bar: Bar::N4,
            hook_spacing_in: 8.0,
        }];
        let r = evaluate(&i, None).unwrap();
        let views = result_views(&i, &r);
        let ids: Vec<_> = views.iter().map(|v| v.id.as_str()).collect();
        assert!(ids.contains(&"opening-forces"), "{ids:?}");
        assert!(ids.iter().any(|v| v.starts_with("stm-")), "{ids:?}");
        assert!(ids.iter().any(|v| v.starts_with("lintel-bars-")), "{ids:?}");
        assert!(
            ids.iter().any(|v| v.starts_with("lintel-section-")),
            "{ids:?}"
        );
        for v in &views {
            let b = v.sketch.bounds().unwrap();
            assert!(b.iter().all(|x| x.is_finite()), "{}", v.id);
        }
        let forces = &views[0].sketch;
        let struts = forces
            .items
            .iter()
            .filter(|it| {
                matches!(
                    it,
                    Item::Line {
                        stroke: Stroke::Strut,
                        ..
                    }
                )
            })
            .count();
        assert!(struts >= 1);
    }
}
