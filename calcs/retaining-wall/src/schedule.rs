//! Reinforcement schedule for the designed (or what-if) wall: every bar
//! mark with its size, spacing or count, length, shape and cover, and the
//! steel weight per foot of wall. Lengths are detailing estimates from the
//! sheet's geometry and development lengths; the drawings govern.

use std::fmt::Write;

use crate::calc::commas;
use crate::own::Vals;
use crate::cantilever::{hook, hook_for, lap};
use crate::inputs::{BaseFixity, Inputs, LayerOverride, WallType};
use crate::math::text_html;
use crate::rebar::{Bar, Layer, trim};

/// Clear cover at the top of the stem and at the footing ends, in.
const TOP_COVER: f64 = 2.0;
const END_COVER: f64 = 3.0;

/// Unit weight of a bar, lb/ft (ASTM A615).
pub fn bar_weight(bar: Bar) -> f64 {
    match bar {
        Bar::N3 => 0.376,
        Bar::N4 => 0.668,
        Bar::N5 => 1.043,
        Bar::N6 => 1.502,
        Bar::N7 => 2.044,
        Bar::N8 => 2.670,
        Bar::N9 => 3.400,
        Bar::N10 => 4.303,
        Bar::N11 => 5.313,
    }
}

/// How many of a mark there are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Quantity {
    /// Spaced along the wall, in. on centre.
    Spacing(f64),
    /// Spaced up the stem at this spacing, giving this many per face.
    PerFace { spacing: f64, count: u32 },
    /// A number of continuous bars.
    Count(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleRow {
    pub mark: &'static str,
    pub location: String,
    pub bar: Bar,
    pub qty: Quantity,
    /// Length of one bar, in. None for bars continuous along the wall.
    pub length: Option<f64>,
    pub shape: String,
    /// Clear cover, in.
    pub cover: f64,
    pub note: String,
    /// The engineer fixed this layer (what-if).
    pub overridden: bool,
    /// Steel weight per foot of wall, lb/ft.
    pub weight: f64,
}

/// Feet and inches to the nearest half inch.
pub fn ft_in(inches: f64) -> String {
    let total = (inches * 2.0).round() / 2.0;
    let feet = (total / 12.0).trunc();
    let rest = total - feet * 12.0;
    let r = if rest.fract() == 0.0 {
        format!("{rest:.0}")
    } else {
        format!("{rest:.1}")
    };
    if feet == 0.0 {
        format!("{r}\"")
    } else {
        format!("{feet:.0}'-{r}\"")
    }
}

fn spaced(l: Layer, length_in: f64) -> f64 {
    if l.spacing > 0.0 {
        12.0 / l.spacing * length_in / 12.0 * bar_weight(l.bar)
    } else {
        0.0
    }
}

/// Tension development length ℓ_d, ACI 318-19 Eq. (25.4.2.4a), with ψ_t = ψ_e
/// = ψ_g = 1, K_tr = 0, in.
fn dev_length(inp: &Inputs, l: Layer, cover: f64) -> f64 {
    crate::own::straight(inp, l, cover + l.bar.dia() / 2.0).0
}

/// Class B tension lap splice, 1.3 ℓ_d (ACI 318-19 25.5.2.1), in.
pub fn lap_length(inp: &Inputs, l: Layer, cover: f64) -> f64 {
    Vals::of(inp).lap * dev_length(inp, l, cover)
}

fn fixed(o: &LayerOverride) -> bool {
    !o.is_empty()
}

/// The schedule for a wall as designed (`Results` are not needed: every
/// length follows from the inputs and the development checks).
pub fn schedule(inp: &Inputs) -> Vec<ScheduleRow> {
    let inp = &crate::cantilever::centered(inp);
    let one = crate::cantilever::single(inp);
    let (w, ft) = (&inp.wall, &inp.footing);
    let ov = &inp.design.overrides;
    let cant = inp.kind == WallType::Cantilever;
    let stem_len = (w.height * 12.0 - TOP_COVER).max(0.0);
    let ftg_len = (ft.width * 12.0 - 2.0 * END_COVER).max(0.0);
    let mut rows = vec![];

    if cant {
        let hk = hook(inp);
        let (_, lap_b, _) = lap(inp);
        let db = w.vert_outside.bar.dia();
        let embed = hk.avail.max(0.0);
        let tail = 12.0 * db;
        let dowel = embed + lap_b + tail;
        rows.push(ScheduleRow {
            mark: "D1",
            location: "Dowels, stem soil face into footing".into(),
            bar: w.vert_outside.bar,
            qty: Quantity::Spacing(w.vert_outside.spacing),
            length: Some(dowel),
            shape: format!(
                "90° standard hook, {} tail toward the toe; {} into footing + {} lap",
                ft_in(tail),
                ft_in(embed),
                ft_in(lap_b)
            ),
            cover: ft.cover,
            note: format!(
                "ℓ_dh required {} in., available {} in. (ψ_r = {}); Class B lap {} in.",
                commas(hk.ldh, 1),
                commas(hk.avail, 1),
                commas(hk.psi_r, 1),
                commas(lap_b, 1)
            ),
            overridden: fixed(&ov.stem_soil),
            weight: spaced(w.vert_outside, dowel),
        });
        rows.push(ScheduleRow {
            mark: "V1",
            location: match w.curtain {
                crate::inputs::Curtain::Center => {
                    "Stem vertical, single curtain at mid-thickness".into()
                }
                crate::inputs::Curtain::SoilFace if cant => {
                    "Stem vertical, single curtain at the soil face".into()
                }
                _ => "Stem vertical, soil face (main bars)".into(),
            },
            bar: w.vert_outside.bar,
            qty: Quantity::Spacing(w.vert_outside.spacing),
            length: Some(stem_len),
            shape: "Straight, top of footing to top of wall".into(),
            cover: crate::cantilever::clear_covers(inp).0,
            note: "Laps with D1 at the base.".into(),
            overridden: fixed(&ov.stem_soil),
            weight: spaced(w.vert_outside, stem_len),
        });
        if !crate::cantilever::single(inp) {
            rows.push(ScheduleRow {
            mark: "V2",
            location: "Stem vertical, exposed face".into(),
            bar: w.vert_inside.bar,
            qty: Quantity::Spacing(w.vert_inside.spacing),
            length: Some(stem_len),
            shape: "Straight, top of footing to top of wall".into(),
            cover: w.cover_inside,
            note: "Holds the horizontal bars; carries any reverse moment from the load at the top."
                .into(),
            overridden: fixed(&ov.stem_front),
            weight: spaced(w.vert_inside, stem_len),
        });
        }
    } else {
        // Footing-to-stem dowels at the interior face, matching the interior bars.
        let l = w.vert_inside;
        let db = l.bar.dia();
        let embed = (ft.thickness - ft.cover - ft.bars.bar.dia()).max(0.0);
        let tail = 12.0 * db;
        let lap_b = Vals::of(inp).lap * dev_length(inp, l, w.cover_inside);
        let dowel = embed + lap_b + tail;
        rows.push(ScheduleRow {
            mark: "D1",
            location: if one { "Dowels, footing to wall, centered".into() } else { "Dowels, footing to wall, interior face".into() },
            bar: l.bar,
            qty: Quantity::Spacing(l.spacing),
            length: Some(dowel),
            shape: format!(
                "90° standard hook, {} tail; {} into footing + {} lap",
                ft_in(tail),
                ft_in(embed),
                ft_in(lap_b)
            ),
            cover: w.cover_inside,
            note: if w.base == BaseFixity::Fixed {
                "Class B lap with V1.".into()
            } else {
                "Class B lap with V1 (conservative: the moment is zero at a pinned base). Ties the wall to the footing and carries the base shear into it.".into()
            },
            overridden: fixed(if one { &ov.stem_soil } else { &ov.stem_front }),
            weight: spaced(l, dowel),
        });
        let base_note = "Laps with D1 at the base.";
        rows.push(ScheduleRow {
            mark: "V1",
            location: if one { "Wall vertical, single curtain at mid-thickness".into() } else { "Wall vertical, interior face (span moment)".into() },
            bar: w.vert_inside.bar,
            qty: Quantity::Spacing(w.vert_inside.spacing),
            length: Some(stem_len),
            shape: "Straight, top of footing to top of wall".into(),
            cover: w.cover_inside,
            note: base_note.into(),
            overridden: fixed(if one { &ov.stem_soil } else { &ov.stem_front }),
            weight: spaced(w.vert_inside, stem_len),
        });
        let base_bars = w.base_bars.filter(|_| w.base == BaseFixity::Fixed);
        if !one {
            rows.push(ScheduleRow {
            mark: "V2",
            location: "Wall vertical, soil face (full height)".into(),
            bar: w.vert_outside.bar,
            qty: Quantity::Spacing(w.vert_outside.spacing),
            length: Some(stem_len),
            shape: "Straight, top of footing to top of wall".into(),
            cover: w.cover_outside,
            note: match (w.base, base_bars) {
                (BaseFixity::Fixed, None) => {
                    "Carries the base fixing moment; hooked into the footing.".into()
                }
                (BaseFixity::Fixed, Some(_)) => {
                    "Minimum soil-face steel; V3 adds to it at the base.".into()
                }
                _ => String::new(),
            },
            overridden: fixed(&ov.stem_soil),
            weight: spaced(w.vert_outside, stem_len),
        });
        }
        if let Some(bb) = base_bars {
            let r = crate::calc::analyze(inp);
            let hk = hook_for(inp, bb);
            let embed = hk.avail.max(0.0);
            let tail = 12.0 * bb.bar.dia();
            let up = (r.base_bar_top * 12.0).min(stem_len);
            let len = embed + up + tail;
            rows.push(ScheduleRow {
                mark: "V3",
                location: "Wall vertical, soil face, base bars (cut off)".into(),
                bar: bb.bar,
                qty: Quantity::Spacing(bb.spacing),
                length: Some(len),
                shape: format!(
                    "90° standard hook, {} tail toward the interior; {} into footing + {} up the wall",
                    ft_in(tail),
                    ft_in(embed),
                    ft_in(up)
                ),
                cover: w.cover_outside,
                note: format!(
                    "Stops {} above the top of footing (see the cutoff step); ℓ_dh required {} in., available {} in.",
                    ft_in(up),
                    commas(hk.ldh, 1),
                    commas(hk.avail, 1)
                ),
                overridden: false,
                weight: spaced(bb, len),
            });
        }
    }

    let hs = w.horiz.spacing.max(1.0);
    let per_face = ((w.height * 12.0 - 2.0 * TOP_COVER).max(0.0) / hs).floor() as u32 + 1;
    let faces = if one { 1 } else { 2 };
    rows.push(ScheduleRow {
        mark: "H1",
        location: if one {
            "Horizontal, one layer on the single curtain".into()
        } else {
            "Horizontal, each face".into()
        },
        bar: w.horiz.bar,
        qty: Quantity::PerFace {
            spacing: w.horiz.spacing,
            count: per_face,
        },
        length: None,
        shape: "Continuous along the wall, Class B laps".into(),
        cover: w.cover_inside.min(w.cover_outside),
        note: if one {
            format!(
                "{} total, tied to the curtain on the side away from the soil.",
                per_face
            )
        } else {
            format!("{} per face, {} total.", per_face, 2 * per_face)
        },
        overridden: fixed(&ov.horiz),
        weight: faces as f64 * per_face as f64 * bar_weight(w.horiz.bar),
    });
    rows.push(ScheduleRow {
        mark: "F1",
        location: if cant {
            "Footing bottom, transverse (toe steel)".into()
        } else {
            "Footing bottom, transverse".into()
        },
        bar: ft.bars.bar,
        qty: Quantity::Spacing(ft.bars.spacing),
        length: Some(ftg_len),
        shape: "Straight, full footing width".into(),
        cover: ft.cover,
        note: String::new(),
        overridden: fixed(&ov.footing_bottom),
        weight: spaced(ft.bars, ftg_len),
    });
    if cant {
        rows.push(ScheduleRow {
            mark: "F2",
            location: "Footing top, transverse (heel steel)".into(),
            bar: ft.top_bars.bar,
            qty: Quantity::Spacing(ft.top_bars.spacing),
            length: Some(ftg_len),
            shape: "Straight, full footing width".into(),
            cover: ft.top_cover,
            note: String::new(),
            overridden: fixed(&ov.footing_top),
            weight: spaced(ft.top_bars, ftg_len),
        });
    }
    rows.push(ScheduleRow {
        mark: if cant { "F3" } else { "F2" },
        location: "Footing longitudinal".into(),
        bar: ft.long_bar,
        qty: Quantity::Count(ft.long_count),
        length: None,
        shape: "Continuous along the wall, Class B laps".into(),
        cover: ft.cover,
        note: format!("Temperature and shrinkage, {} A_g.", crate::own::num(Vals::of(inp).rho_long)),
        overridden: ov.long_bar.is_some() || ov.long_count.is_some(),
        weight: ft.long_count as f64 * bar_weight(ft.long_bar),
    });
    rows
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The schedule as an HTML table with the total steel weight.
pub fn schedule_html(inp: &Inputs) -> String {
    let rows = schedule(inp);
    let mut h = String::with_capacity(4096);
    h.push_str(r#"<table class="rebar-schedule"><thead><tr><th>Mark</th><th>Location</th><th>Size</th><th>Spacing / no.</th><th>Length</th><th>Shape</th><th class="r">Cover, in.</th><th class="r">lb/ft of wall</th><th>Notes</th></tr></thead><tbody>"#);
    let mut total = 0.0;
    let mut any_fixed = false;
    for r in &rows {
        total += r.weight;
        any_fixed |= r.overridden;
        let qty = match r.qty {
            Quantity::Spacing(s) => format!("@ {} in. o.c.", trim(s)),
            Quantity::PerFace { spacing, count } => {
                format!("@ {} in. o.c. ({count}/face)", trim(spacing))
            }
            Quantity::Count(n) => format!("{n} bars"),
        };
        let _ = write!(
            h,
            r#"<tr{}><td><b>{}</b>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class="r">{}</td><td class="r">{}</td><td>{}</td></tr>"#,
            if r.overridden {
                r#" class="fixed""#
            } else {
                ""
            },
            r.mark,
            if r.overridden { " ✎" } else { "" },
            esc(&r.location),
            r.bar.label(),
            qty,
            r.length.map(ft_in).unwrap_or_else(|| "cont.".into()),
            esc(&r.shape),
            trim(r.cover),
            commas(r.weight, 1),
            text_html(&r.note)
        );
    }
    let _ = write!(
        h,
        r#"</tbody><tfoot><tr><th colspan="7">Total reinforcing steel</th><th class="r">{}</th><th>lb per ft of wall</th></tr></tfoot></table>"#,
        commas(total, 1)
    );
    if any_fixed {
        h.push_str(r#"<p class="note">✎ Set by the engineer (what-if); the designer chose every other bar.</p>"#);
    }
    h.push_str(&format!(
        r#"<p class="note">Lengths are estimates from the calculation geometry ({} in. clear at the top of the stem, {} in. at the footing ends). {}</p>"#,
        trim(TOP_COVER),
        trim(END_COVER),
        text_html(&format!(
            "f_y = {} psi, f′c = {} psi.",
            commas(inp.wall.fy, 0),
            commas(inp.wall.fc, 0)
        ))
    ));
    h
}

/// Total steel, lb per ft of wall.
pub fn steel_weight(inp: &Inputs) -> f64 {
    schedule(inp).iter().map(|r| r.weight).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve;

    #[test]
    fn cantilever_schedule_lists_every_layer() {
        // Two curtains fixed, so every stem layer is listed.
        let mut i = Inputs::cantilever_example();
        i.design.curtain = Some(crate::inputs::Curtain::Double);
        let d = solve(&i).inputs;
        let rows = schedule(&d);
        let marks: Vec<_> = rows.iter().map(|r| r.mark).collect();
        assert_eq!(marks, ["D1", "V1", "V2", "H1", "F1", "F2", "F3"]);
        assert_eq!(rows[1].bar, d.wall.vert_outside.bar);
        assert!(rows.iter().all(|r| !r.overridden));
        assert!(steel_weight(&d) > 0.0);
        let html = schedule_html(&d);
        assert!(html.contains("Total reinforcing steel"));
    }

    #[test]
    fn propped_schedule_has_no_heel_steel() {
        let d = solve(&Inputs::default()).inputs;
        let marks: Vec<_> = schedule(&d).iter().map(|r| r.mark).collect();
        assert_eq!(marks, ["D1", "V1", "V2", "H1", "F1", "F2"]);
    }

    #[test]
    fn lengths_read_in_feet_and_inches() {
        assert_eq!(ft_in(142.0), "11'-10\"");
        assert_eq!(ft_in(8.25), "8.5\"");
    }
}
