//! Sizing a drafted thing from its loads (ADR 0110, step 4).
//!
//! A drafted beam or column carries what its links say
//! ([`super::loads`]). Here those loads go to the member calculators'
//! own sizing tables (NDS: `ses_wood::beam::size_options`,
//! `ses_wood::column::size_options`) and come back as offers: the lightest
//! section that passes in each family the office tries (built-up 2x, LVL,
//! glulam; for posts sawn, built-up, PSL, glulam). Nothing changes until
//! the engineer accepts one; several can be accepted as builder options,
//! one drawn and the rest printed as alternates.
//!
//! Steel has no calculator yet: a steel system is left as drawn and says so.

use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_wood::{SheetStarts, WoodStock};
use ses_wood::beam::{BearsOn, Support, SizeTry, WoodBeamInput};
use ses_wood::column::WoodColumnInput;

use super::loads::Loads;

/// One section a calculator offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub family: String,
    pub label: String,
    /// Across (b) and up (d), inches: the box the thing takes when this
    /// one is drawn.
    pub width_in: f64,
    pub depth_in: f64,
    pub ratio: f64,
    pub governs: String,
    pub passes: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sizing {
    /// The calculator that sized it (`wood.beam`, `wood.column`), empty
    /// when none can.
    pub method: String,
    pub offers: Vec<Offer>,
    pub notes: Vec<String>,
}

/// What one end of a drafted beam bears on, for the bearing check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Post,
    Wall,
    Hard,
}

fn end_support(e: End) -> Support {
    match e {
        End::Post => Support {
            on: BearsOn::Post,
            length_in: 5.5,
            ..Support::default()
        },
        End::Wall => Support {
            on: BearsOn::Plate,
            length_in: 3.5,
            ..Support::default()
        },
        End::Hard => Support {
            on: BearsOn::Hard,
            length_in: 3.5,
            ..Support::default()
        },
    }
}

/// A wood beam over its drawn span with the loads from its links.
pub fn beam(l: &Loads, ends: [End; 2], wood: &WoodStock, starts: &SheetStarts) -> Sizing {
    let mut out = Sizing {
        method: "wood.beam".into(),
        ..Sizing::default()
    };
    let span_ft = l.span_in / 12.0;
    if span_ft <= 0.5 {
        out.notes
            .push("Too short to size: give it two supports first".into());
        return out;
    }
    let seat = (end_support(ends[0]).length_in + end_support(ends[1]).length_in) / 2.0;
    // Points are measured from the beam's start; the span from the middle
    // of its first support. Taken as centred: the overhang each side.
    let off_in = ((l.length_in - l.span_in) / 2.0).max(0.0);
    let mut loads: Vec<TypedLoad> = Vec::new();
    for u in &l.uniform {
        let mut t = TypedLoad::entered(&u.why);
        t.cases = vec![CaseAmount::new(&u.load, u.plf, "plf")];
        if let Some([a, b]) = u.part.map(|p| p.map(|x| ((x - off_in) / 12.0).clamp(0.0, span_ft))) {
            (t.from_ft, t.to_ft) = (Some(a), Some(b));
        }
        loads.push(t);
    }
    for p in &l.points {
        let x = ((p.at_in - off_in) / 12.0).clamp(0.0, span_ft);
        let mut t = TypedLoad::entered(&p.why);
        t.x_ft = Some(x);
        t.cases = vec![CaseAmount::new(&p.load, p.lb, "lb")];
        loads.push(t);
    }
    if loads.is_empty() {
        out.notes
            .push("Nothing bears on it yet: sized for its own weight only".into());
    }
    let input = WoodBeamInput {
        loads,
        self_weight: true,
        ..WoodBeamInput::simple(((l.span_in - seat) / 12.0).max(0.5), end_support(ends[0]), end_support(ends[1]))
    };
    let input = starts.beam(&input).with_stock(wood);
    let tries = SizeTry::of(wood);
    let all = ses_wood::beam::size_options(&input, &tries);
    for t in 0..tries.len() {
        let Some(o) = all.iter().find(|o| o.try_index == t && o.passes) else {
            if let Some(f) = all.iter().find(|o| o.try_index == t) {
                out.notes.push(format!("No {} passes", f.family));
            }
            continue;
        };
        let mut trial = input.with_pick(&o.pick);
        trial.species = o.stock.species;
        trial.grading = o.stock.grading;
        trial.grade = o.stock.grade;
        trial.msr = o.stock.msr.clone();
        let Ok(r) = ses_wood::beam::check_beam(&trial) else {
            continue;
        };
        out.offers.push(Offer {
            family: o.family.clone(),
            label: o.label.clone(),
            width_in: r.section.b,
            depth_in: r.section.d,
            ratio: o.ratio,
            governs: o.governs.clone(),
            passes: true,
        });
    }
    out
}

/// A wood post `height_in` tall carrying the point loads at its top.
pub fn column(l: &Loads, wood: &WoodStock) -> Sizing {
    let mut out = Sizing {
        method: "wood.column".into(),
        ..Sizing::default()
    };
    let mut axial: Vec<TypedLoad> = Vec::new();
    for p in &l.points {
        let mut t = TypedLoad::entered(&p.why);
        t.cases = vec![CaseAmount::new(&p.load, p.lb, "lb")];
        axial.push(t);
    }
    if axial.is_empty() {
        out.notes
            .push("Nothing bears on it yet: sized for its own weight only".into());
    }
    let input = WoodColumnInput {
        height_ft: (l.length_in / 12.0).max(1.0),
        areas: Vec::new(),
        axial,
        self_weight: true,
        ..WoodColumnInput::default()
    }
    .with_stock(wood);
    let all = ses_wood::column::size_options(&input);
    let mut families: Vec<String> = Vec::new();
    for o in &all {
        if !families.contains(&o.family) {
            families.push(o.family.clone());
        }
    }
    for f in families {
        let Some(o) = all.iter().find(|o| o.family == f && o.passes) else {
            out.notes.push(format!("No {f} post passes"));
            continue;
        };
        let Ok(r) = ses_wood::column::check_column(&input.with_pick(&o.pick)) else {
            continue;
        };
        out.offers.push(Offer {
            family: o.family.clone(),
            label: o.label.clone(),
            width_in: r.section.b,
            depth_in: r.section.d,
            ratio: o.ratio,
            governs: o.governs.clone(),
            passes: true,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawn::loads::{Point, Uniform};
    use ses_system::ThingId;

    #[test]
    fn a_16_ft_floor_beam_gets_one_offer_per_family_deeper_with_more_load() {
        let l = |plf: f64| Loads {
            span_in: 192.0,
            length_in: 198.0,
            uniform: vec![
                Uniform {
                    area: None,
                    part: None,
                    load: "dead".into(),
                    plf: plf * 0.25,
                    from: ThingId::new("f"),
                    why: "floor".into(),
                },
                Uniform {
                    area: None,
                    part: None,
                    load: "live".into(),
                    plf,
                    from: ThingId::new("f"),
                    why: "floor".into(),
                },
            ],
            ..Loads::default()
        };
        let light = beam(&l(160.0), [End::Wall, End::Wall], &WoodStock::default(), &SheetStarts::default());
        let heavy = beam(&l(640.0), [End::Wall, End::Wall], &WoodStock::default(), &SheetStarts::default());
        assert!(light.offers.len() >= 2, "{light:?}");
        assert!(
            light
                .offers
                .iter()
                .all(|o| o.passes && o.ratio <= 1.0 && o.depth_in > 0.0)
        );
        let deepest = |s: &Sizing| {
            s.offers
                .iter()
                .map(|o| o.depth_in * o.width_in)
                .fold(0.0, f64::max)
        };
        assert!(deepest(&heavy) > deepest(&light), "{light:?}\n{heavy:?}");
    }

    #[test]
    fn a_post_under_8000_lb_gets_offers() {
        let l = Loads {
            span_in: 108.0,
            length_in: 108.0,
            points: vec![
                Point {
                    area: None,
                    load: "dead".into(),
                    lb: 2000.0,
                    at_in: 108.0,
                    from: ThingId::new("b"),
                    why: "beam".into(),
                },
                Point {
                    area: None,
                    load: "live".into(),
                    lb: 6000.0,
                    at_in: 108.0,
                    from: ThingId::new("b"),
                    why: "beam".into(),
                },
            ],
            ..Loads::default()
        };
        let s = column(&l, &WoodStock::default());
        assert!(!s.offers.is_empty(), "{s:?}");
        assert!(
            s.offers.iter().all(|o| o.passes && o.width_in >= 3.0),
            "{s:?}"
        );
    }
}
