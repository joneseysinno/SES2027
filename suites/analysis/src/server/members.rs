//! Sheets of drawn members as drafting asks for them (ADR 0158, 0164).

use serde_json::Value;
use ses_calc::loads::{DRAWN_LOADS, TypedLoad};
use ses_calc_store::dto::{CalcNodeDto, CheckOf, NewCheck, SaveNode, ThingInput};
use ses_concrete::Bar;
use ses_concrete::footing::{FootingInput, FootingKind};
use ses_ports::{ExpectVersion, Marked, MemberCheck, MemberChecks, NodeRef, Principal, SesError, SesResult};
use ses_wood::Species;
use ses_wood::beam::{BearsOn, PositionsTo, SizeTry, Support, WoodBeamInput, size_options, suggested};
use ses_wood::column::{ColumnKind, Post, WoodColumnInput};

use super::AnalysisService;

const BEAM: &str = "wood.beam";
const COLUMN: &str = "wood.column";
const FOOTING: &str = "foundation";

/// Why a sheet's answer means nothing yet: no load on it, or a surface the
/// drawing puts on it that the criteria give no dead load.
fn not_ready(c: &CalcNodeDto) -> Option<String> {
    let lists: &[&str] = match c.method.as_str() {
        BEAM => &["loads"],
        COLUMN | FOOTING => &["areas", "lines", "axial"],
        _ => return None,
    };
    let rows: Vec<TypedLoad> = lists.iter().filter_map(|l| serde_json::from_value::<Vec<TypedLoad>>(c.input.get(*l)?.clone()).ok()).flatten().collect();
    let amount = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) != 0.0;
    let flows = c.input.pointer("/loads/loads").and_then(Value::as_array).is_some_and(|l| l.iter().any(|x| ["axial", "shear", "moment"].iter().any(|k| amount(x, k))));
    let light = rows.iter().find(|r| r.drawn && !r.cases.is_empty() && r.amount("dead").is_none_or(|d| d.value <= 0.0));
    if let Some(r) = light {
        return Some(format!("has no dead load for \"{}\": enter it in the Building criteria", r.label));
    }
    let any = rows.iter().any(|r| r.cases.iter().any(|x| x.value != 0.0));
    (!any && !flows).then(|| "has no loads yet".to_string())
}

/// A member method keeps the section it settled on in its result as
/// `section`: words, or a record with a `label`. A method with no one
/// section has neither.
fn read(c: CalcNodeDto) -> MemberCheck {
    let size = ["/section/label", "/section"].iter().find_map(|at| c.result.pointer(at)?.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    MemberCheck {
        sheet: c.id,
        size,
        ratio: c.governing.iter().map(|g| g.ratio).reduce(f64::max),
        passes: c.passes,
        stale: c.stale || c.needs_upgrade,
        not_ready: not_ready(&c),
        title: c.title,
    }
}

/// "6x6 DF#2": the post and its species. `None`: not a sawn post.
fn sawn(size: &str) -> Option<(Post, Species)> {
    let u = size.to_ascii_uppercase();
    // The first word is the size and nothing more: "HSS4X4X1/4" is steel.
    let first = u.split_whitespace().next()?;
    let post = Post::ALL.into_iter().find(|p| p.label().eq_ignore_ascii_case(first))?;
    let species = if u.contains("HF") || u.contains("HEM") {
        Species::HemFir
    } else if u.contains("SPF") {
        Species::Spf
    } else {
        Species::DougFirLarch
    };
    Some((post, species))
}

/// "(3) #4 EW": three No. 4 bars.
fn bars(t: &str) -> Option<(f64, Bar)> {
    let n = t.split(['(', ')']).find_map(|w| w.trim().parse::<f64>().ok())?;
    let size: u32 = t.split('#').nth(1)?.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()?;
    Some((n, Bar::ALL.into_iter().find(|b| b.number() == size)?))
}

fn json<T: serde::Serialize>(v: &T) -> SesResult<Value> {
    serde_json::to_value(v).map_err(|e| SesError::Internal(e.to_string()))
}

impl AnalysisService {
    /// Until an engineer keeps a section, a beam's is the lightest that
    /// works, as its page shows it.
    fn follow_suggested(&self, p: &Principal, c: CalcNodeDto) -> SesResult<()> {
        if c.method != BEAM || not_ready(&c).is_some() {
            return Ok(());
        }
        let Ok(mut i) = serde_json::from_value::<WoodBeamInput>(c.input.clone()) else { return Ok(()) };
        if i.kept {
            return Ok(());
        }
        i.asce7 = self.load_criteria(c.project)?.asce7_key();
        let mine = self.calcs.tries(p, c.id)?;
        let tries: Vec<SizeTry> = if mine.set { mine.tries.into_iter().filter_map(|t| serde_json::from_value(t).ok()).collect() } else { SizeTry::defaults() };
        let options = size_options(&i, &tries);
        if let Some(best) = suggested(&options).filter(|o| !i.is_on_sheet(o)) {
            let save = SaveNode { title: c.title, input: json(&i.with_option(best))?, exprs: c.exprs };
            self.calcs.save(p, c.id, save, ExpectVersion::default())?;
        }
        Ok(())
    }
}

impl MemberChecks for AnalysisService {
    fn checks(&self, thing: NodeRef) -> SesResult<Vec<MemberCheck>> {
        Ok(self.calcs.checks_on(thing)?.into_iter().map(read).collect())
    }

    fn start(&self, p: &Principal, project: NodeRef, members: &Marked) -> SesResult<NodeRef> {
        let (method, title, role, things, input, feeds): (_, _, _, _, Value, Vec<(&str, &str, &str)>) = match members {
            Marked::Beams { mark, things, clear, on_posts, fits_in } => {
                let mut i = WoodBeamInput { max_width_in: fits_in.unwrap_or(0.0), ..WoodBeamInput::default() };
                // Any opening's clear width makes it a header's sheet; the
                // span of a beam drawn post to post is then a little long,
                // never short.
                i.positions_to = if *clear { PositionsTo::NearFace } else { PositionsTo::Center };
                if *on_posts && !clear {
                    // Two beams share each inside post.
                    let half = fits_in.unwrap_or(5.5) / 2.0;
                    i.supports = [0.0, 6.0].map(|x_ft| Support { x_ft, on: BearsOn::Post, length_in: half, ..Support::default() }).into();
                }
                (BEAM, format!("Beam {mark}"), "beam", things, json(&i)?, vec![("/supports/1/x_ft", "carried.beam/span_ft", "ft"), (DRAWN_LOADS, "carried.beam/loads", "")])
            }
            Marked::Posts { size, things } => {
                let (post, species) = sawn(size).ok_or_else(|| SesError::Invalid(format!("\"{size}\" is not a sawn post SES can check yet.")))?;
                let i = WoodColumnInput { kind: ColumnKind::Sawn, post, species, ..WoodColumnInput::default() };
                let mut v = json(&i)?;
                for list in ["areas", "axial"] {
                    v[list] = Value::Array(Vec::new());
                }
                (COLUMN, format!("Post {size}"), "post", things, v, vec![("/height_ft", "size.z", "ft"), (DRAWN_LOADS, "carried.post/areas", "")])
            }
            Marked::Footings { mark, things, pad, width_in, depth_in, bars: text } => {
                let mut i = FootingInput { areas: Vec::new(), ..FootingInput::default() };
                if let Some(w) = width_in {
                    (i.width_ft, i.length_ft) = (w / 12.0, w / 12.0);
                }
                i.thickness_in = depth_in.unwrap_or(i.thickness_in);
                if let Some((n, bar)) = bars(text) {
                    (i.bars_b, i.bars_l, i.bar) = (n, n, bar);
                }
                let mut feeds = vec![("/loads", "flow.force", "")];
                if !pad {
                    i.kind = FootingKind::Continuous;
                    feeds = vec![(DRAWN_LOADS, "carried.wall/areas", "")];
                }
                (FOOTING, format!("Footing {mark}"), "footing", things, json(&i)?, feeds)
            }
        };
        let new = NewCheck {
            method: method.into(),
            title,
            input: Some(input),
            of: things.iter().map(|t| CheckOf { thing: *t, role: role.into() }).collect(),
            reads: feeds
                .iter()
                .flat_map(|(field, reading, unit)| things.iter().map(move |t| ThingInput { field: field.to_string(), thing: *t, reading: reading.to_string(), unit: unit.to_string(), low: false }))
                .collect(),
        };
        let made = self.calcs.create_check(p, project, new)?;
        let id = made.id;
        // Soil, frost and concrete come from the project's criteria.
        let made = if method == FOOTING { self.calcs.auto_link(p, id, ExpectVersion::default())? } else { made };
        self.follow_suggested(p, made)?;
        Ok(id)
    }

    fn refresh(&self, p: &Principal, sheet: NodeRef) -> SesResult<()> {
        let c = self.calcs.get(p, sheet)?;
        if c.issued_at.is_some() {
            return Ok(());
        }
        let save = SaveNode { title: c.title, input: c.input, exprs: c.exprs };
        let c = self.calcs.save(p, sheet, save, ExpectVersion::default())?;
        self.follow_suggested(p, c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_post_and_its_bars_are_read_as_the_plans_word_them() {
        let label = |t: &str| sawn(t).map(|(p, s)| (p.label().to_string(), s));
        assert_eq!(label("6x6 DF#2"), label("6X6 DF-L NO.2"));
        assert_eq!(sawn("6x6 DF#2").unwrap().1, Species::DougFirLarch);
        assert_eq!(sawn("4x4 HF#2").unwrap().1, Species::HemFir);
        assert!(sawn("HSS4x4x1/4").is_none(), "steel is not sawn");
        assert_eq!(bars("(3) #4 EW"), Some((3.0, Bar::N4)));
        assert_eq!(bars("(2) #5"), Some((2.0, Bar::N5)));
        assert_eq!(bars("per detail"), None);
    }
}
