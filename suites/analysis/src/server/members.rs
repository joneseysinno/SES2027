//! Sheets of drawn members as drafting asks for them (ADR 0158, 0164).

use serde_json::Value;
use ses_calc::loads::{DRAWN_LOADS, TypedLoad};
use ses_calc_store::dto::{CalcNodeDto, CheckOf, NewCheck, SaveNode, ThingInput};
use ses_concrete::Bar;
use ses_concrete::footing::{FootingInput, FootingKind};
use ses_ports::{ExpectVersion, Marked, MemberCheck, MemberChecks, NodeRef, Principal, SesError, SesResult, SizeChoice, Sizes};
use ses_wood::StockFrom;
use ses_wood::Species;
use ses_wood::section::Nominal;
use ses_wood::stud::{StudInput, WORST_BLOCK, WindZone};
use ses_wood::beam::{BearsOn, PositionsTo, SizeOption, SizeTry, Support, WoodBeamInput, size_options};
use ses_wood::column::{ColumnKind, ColumnPick, Post, WoodColumnInput, check_column};

use super::AnalysisService;

const BEAM: &str = "wood.beam";
const COLUMN: &str = "wood.column";
const FOOTING: &str = "foundation";
const STUDS: &str = "wall_stud";

/// Why a sheet's answer means nothing yet: no load on it, or a surface the
/// drawing puts on it that the criteria give no dead load.
fn not_ready(c: &CalcNodeDto) -> Option<String> {
    let lists: &[&str] = match c.method.as_str() {
        BEAM => &["loads"],
        COLUMN | FOOTING => &["areas", "lines", "axial"],
        STUDS => &["areas", "lines"],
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
    if !any && !flows {
        return Some("has no loads yet".into());
    }
    // An inside wall takes some too, so none at all means nobody typed it.
    let sds = c.method == STUDS && c.result["missing"].is_string();
    let why = calm(c).then(|| "has no wind on the wall's face yet. For an outside wall, enter the building's sizes and wind speed, then verify it again. For an inside wall, type 5 psf on the sheet".to_string());
    why.or_else(|| sds.then(|| "has no SDS, so the earthquake on the wall is not checked: enter the project's seismic values".to_string()))
}

/// Studs with no wind on their face, typed or from the wind sheet.
fn calm(c: &CalcNodeDto) -> bool {
    c.method == STUDS && c.input["wind_psf"].as_f64().unwrap_or(0.0) == 0.0 && c.input["wind_block"].as_str().is_none_or(str::is_empty)
}

/// A member method keeps the section it settled on in its result as
/// `section`: words, or a record with a `label`. A method with no one
/// section has neither.
fn read(c: CalcNodeDto) -> MemberCheck {
    // A footing's size is in the words the plans use for it.
    let footing = (c.method == FOOTING).then(|| serde_json::from_value::<FootingInput>(c.input.clone()).ok()).flatten();
    let words: &[&str] = if footing.is_some() { &["/label"] } else { &["/section/label", "/section"] };
    let size = words.iter().find_map(|at| c.result.pointer(at)?.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    MemberCheck {
        sheet: c.id,
        size,
        ratio: c.governing.iter().map(|g| g.ratio).reduce(f64::max),
        passes: c.passes,
        stale: c.stale || c.needs_upgrade,
        not_ready: not_ready(&c),
        section_in: ["/section/b", "/section/d"].map(|at| c.result.pointer(at).and_then(Value::as_f64)).into_iter().collect::<Option<Vec<f64>>>().filter(|_| c.method != STUDS).map(|v| (v[0], v[1])),
        thick_in: footing.as_ref().map(|f| f.thickness_in),
        plan_in: footing.map(|f| (f.width_ft * 12.0, (f.kind == FootingKind::Spot).then_some(f.length_ft * 12.0))),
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

/// A sheet with each size it can take on it.
struct Offer {
    now: String,
    follows: Option<bool>,
    choices: Vec<(SizeChoice, Value)>,
}

impl AnalysisService {
    /// Whether the project's criteria give the wind on a wall's studs.
    fn has_face_wind(&self, project: NodeRef) -> SesResult<bool> {
        let c = self.load_criteria(project)?;
        Ok(ses_criteria::worst_wall_line(&c, &c.frame(), true).is_ok())
    }

    fn beam_options(&self, p: &Principal, c: &CalcNodeDto, i: &WoodBeamInput) -> SesResult<Vec<SizeOption>> {
        let mine = self.calcs.tries(p, c.id)?;
        let tries: Vec<SizeTry> = if mine.set { mine.tries.into_iter().filter_map(|t| serde_json::from_value(t).ok()).collect() } else { i.usual_tries() };
        Ok(size_options(i, &tries))
    }

    /// The same sizes the sheet's own page lists.
    fn offer(&self, p: &Principal, c: &CalcNodeDto) -> SesResult<Option<Offer>> {
        let criteria = self.load_criteria(c.project)?;
        let (asce7, wood) = (criteria.asce7_key(), criteria.materials.wood);
        let parse = |e: serde_json::Error| SesError::Internal(e.to_string());
        let input = c.input.clone();
        let follows = Some(c.input["follow"] == true);
        let choice = |size: &str, ratio: f64, governs: &str, passes: bool| SizeChoice { size: size.into(), ratio, governs: governs.into(), passes };
        let now = read(c.clone()).size.unwrap_or_default();
        let mut offer = match c.method.as_str() {
            BEAM => {
                let i = WoodBeamInput { asce7, ..serde_json::from_value(input).map_err(parse)? }.with_stock(&wood);
                let choices = self.beam_options(p, c, &i)?.iter().map(|o| Ok((choice(&o.label, o.ratio, &o.governs, o.passes), json(&WoodBeamInput { kept: true, ..i.with_option(o) })?))).collect::<SesResult<_>>()?;
                Some(Offer { now, follows: Some(!i.kept), choices })
            }
            COLUMN => {
                let i = WoodColumnInput { asce7, follow: false, ..serde_json::from_value(input).map_err(parse)? }.with_stock(&wood);
                let mut choices = ses_wood::column::size_options(&i).iter().map(|o| Ok((choice(&o.label, o.ratio, &o.governs, o.passes), json(&i.with_pick(&o.pick))?))).collect::<SesResult<Vec<_>>>()?;
                // Every sawn post, not only the smallest that work: a post is
                // often picked to match its beam.
                for post in Post::ALL {
                    let next = i.with_pick(&ColumnPick { kind: ColumnKind::Sawn, post, ..i.pick() });
                    let Ok(r) = check_column(&next) else { continue };
                    if !choices.iter().any(|(c, _)| c.size == r.section.label) {
                        let governs = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)).map(|g| g.name.as_str()).unwrap_or_default();
                        choices.push((choice(&r.section.label, r.ratio, governs, r.passes), json(&next)?));
                    }
                }
                Some(Offer { now, follows, choices })
            }
            FOOTING => {
                let i = FootingInput { asce7, follow: false, ..serde_json::from_value(input).map_err(parse)? };
                let choices = ses_concrete::footing::size_options(&i, 6).iter().map(|o| Ok((choice(&o.label, o.ratio, &o.governs, o.passes), json(&i.with_pick(&o.pick))?))).collect::<SesResult<_>>()?;
                Some(Offer { now, follows, choices })
            }
            STUDS => {
                let i = StudInput { asce7, follow: false, ..serde_json::from_value(input).map_err(parse)? }.with_stock(&wood);
                let choices = ses_wood::stud::size_options(&i).iter().map(|o| Ok((choice(&o.label, o.ratio, &o.governs, o.passes), json(&i.with_pick(&o.pick))?))).collect::<SesResult<_>>()?;
                Some(Offer { now, follows, choices })
            }
            _ => None,
        };
        // The one on it now, when the page lists only others.
        if let Some(o) = offer.as_mut().filter(|o| !o.now.is_empty() && !o.choices.iter().any(|(c, _)| c.size == o.now)) {
            let worst = c.governing.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio));
            let (ratio, governs) = worst.map_or((0.0, ""), |g| (g.ratio, g.label.as_str()));
            o.choices.insert(0, (choice(&o.now, ratio, governs, c.passes == Some(true)), c.input.clone()));
        }
        Ok(offer)
    }
}

impl MemberChecks for AnalysisService {
    fn checks(&self, thing: NodeRef) -> SesResult<Vec<MemberCheck>> {
        Ok(self.calcs.checks_on(thing)?.into_iter().map(read).collect())
    }

    fn start(&self, p: &Principal, project: NodeRef, members: &Marked) -> SesResult<NodeRef> {
        let starts = self.load_criteria(project)?.sheet_starts.in_force();
        let (method, title, role, things, input, feeds): (_, _, _, _, Value, Vec<(&str, &str, &str)>) = match members {
            Marked::Beams { mark, things, clear, on_posts, fits_in } => {
                let mut i = WoodBeamInput { max_width_in: fits_in.unwrap_or(0.0), ..starts.beam(&WoodBeamInput::default()) };
                // Any opening's clear width makes it a header's sheet; the
                // span of a beam drawn post to post is then a little long,
                // never short.
                i.positions_to = if *clear { PositionsTo::NearFace } else { PositionsTo::Center };
                if *on_posts && !clear {
                    // Two beams share each inside post.
                    let half = fits_in.unwrap_or(5.5) / 2.0;
                    i.supports = [0.0, 6.0].map(|x_ft| Support { x_ft, on: BearsOn::Post, length_in: half, ..Support::default() }).into();
                }
                (BEAM, if mark.starts_with("Header") { mark.clone() } else { format!("Beam {mark}") }, "beam", things, json(&i)?, vec![("/supports/1/x_ft", "carried.beam/span_ft", "ft"), (DRAWN_LOADS, "carried.beam/loads", "")])
            }
            Marked::Posts { name, size, things } => {
                let (post, species) = match size {
                    Some(size) => sawn(size).ok_or_else(|| SesError::Invalid(format!("\"{size}\" is not a sawn post SES can check yet.")))?,
                    None => (Post::P4x4, Species::DougFirLarch),
                };
                // A post the plans name is of the wood they name.
                let wood_from = if size.is_some() { StockFrom::Sheet } else { StockFrom::Project };
                let i = WoodColumnInput { kind: ColumnKind::Sawn, post, species, wood_from, follow: size.is_none(), ..WoodColumnInput::default() };
                let mut v = json(&i)?;
                for list in ["areas", "axial"] {
                    v[list] = Value::Array(Vec::new());
                }
                (COLUMN, format!("Post {name}"), "post", things, v, vec![("/height_ft", "size.z", "ft"), (DRAWN_LOADS, "carried.post/areas", "")])
            }
            Marked::Studs { name, things, thick_in, outside } => {
                // The sheathing is on top of the stud.
                let nominal = if *thick_in < 5.25 { Nominal::N2x4 } else if *thick_in < 7.0 { Nominal::N2x6 } else { Nominal::N2x8 };
                // The example's wind is nobody's.
                let mut i = StudInput { nominal, follow: true, areas: Vec::new(), wind_psf: 0.0, ..starts.stud(&StudInput::default()) };
                if *outside && self.has_face_wind(project)? {
                    i.wind_block = WORST_BLOCK.into();
                }
                (STUDS, format!("Studs of {name}"), "stud", things, json(&i)?, vec![("/height_ft", "size.z", "ft"), (DRAWN_LOADS, "carried.wall/top", "")])
            }
            Marked::Footings { mark, things, pad, width_in, depth_in, flows, bars: text } => {
                let mut i = FootingInput { follow: width_in.is_none(), areas: Vec::new(), ..FootingInput::default() };
                if let Some(w) = width_in {
                    (i.width_ft, i.length_ft) = (w / 12.0, w / 12.0);
                }
                i.thickness_in = depth_in.unwrap_or(i.thickness_in);
                if let Some((n, bar)) = bars(text) {
                    (i.bars_b, i.bars_l, i.bar) = (n, n, bar);
                }
                let mut feeds = vec![if *flows { ("/loads", "flow.force", "") } else { (DRAWN_LOADS, "carried.pad/areas", "") }];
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
        // Soil, frost, concrete and SDS come from the project's criteria.
        if method == FOOTING || method == STUDS {
            self.calcs.auto_link(p, id, ExpectVersion::default())?;
        }
        // A beam takes the lightest section that works.
        self.calcs.rerun(p, id)?;
        Ok(id)
    }

    fn leave(&self, p: &Principal, sheet: NodeRef, thing: NodeRef) -> SesResult<()> {
        self.calcs.uncover(p, sheet, thing)?;
        self.calcs.rerun(p, sheet)
    }

    fn swap(&self, p: &Principal, sheet: NodeRef, things: &[(NodeRef, Option<NodeRef>)]) -> SesResult<()> {
        for (old, new) in things {
            if let Some(new) = new {
                self.calcs.cover_like(p, sheet, *old, *new)?;
            }
        }
        for (old, _) in things {
            self.calcs.uncover(p, sheet, *old)?;
        }
        self.calcs.rerun(p, sheet)
    }

    fn discard(&self, p: &Principal, sheet: NodeRef) -> SesResult<()> {
        self.calcs.delete(p, sheet)
    }

    fn join(&self, p: &Principal, sheet: NodeRef, like: NodeRef, thing: NodeRef) -> SesResult<()> {
        self.calcs.cover_like(p, sheet, like, thing)
    }

    fn sizes(&self, p: &Principal, sheet: NodeRef) -> SesResult<Option<Sizes>> {
        let c = self.calcs.get(p, sheet)?;
        if let Some(why) = not_ready(&c) {
            return Err(SesError::Invalid(format!("\"{}\" {why}.", c.title)));
        }
        Ok(self.offer(p, &c)?.map(|o| Sizes { title: c.title, now: o.now, follows: o.follows, choices: o.choices.into_iter().map(|(c, _)| c).collect() }))
    }

    fn resize(&self, p: &Principal, sheet: NodeRef, size: Option<&str>) -> SesResult<()> {
        let c = self.calcs.get(p, sheet)?;
        let save = |input: Value| self.calcs.save(p, sheet, SaveNode { title: c.title.clone(), input, exprs: c.exprs.clone() }, ExpectVersion::default());
        let none = || SesError::Invalid(format!("\"{}\" does not offer that size.", c.title));
        let offer = self.offer(p, &c)?.ok_or_else(none)?;
        let Some(size) = size else {
            if offer.follows.is_none() {
                return Err(none());
            }
            let mut input = c.input.clone();
            let (field, on) = if c.method == BEAM { ("kept", false) } else { ("follow", true) };
            input[field] = Value::Bool(on);
            save(input)?;
            // Nobody keeps one now, so it takes the lightest that works (ADR 0174).
            return self.calcs.rerun(p, sheet);
        };
        let (_, input) = offer.choices.into_iter().find(|(o, _)| o.size == size).ok_or_else(none)?;
        save(input).map(|_| ())
    }

    fn face_wind(&self, p: &Principal, sheet: NodeRef) -> SesResult<Option<String>> {
        let mut c = self.calcs.get(p, sheet)?;
        if calm(&c) && c.issued_at.is_none() && !c.needs_upgrade && self.has_face_wind(c.project)? {
            c.input["wind_block"] = Value::from(WORST_BLOCK);
            self.calcs.save(p, sheet, SaveNode { title: c.title.clone(), input: c.input.clone(), exprs: c.exprs.clone() }, ExpectVersion::default())?;
            c = self.calcs.get(p, sheet)?;
        }
        if c.method != STUDS || c.input["wind_block"].as_str().is_none_or(str::is_empty) {
            return Ok(None);
        }
        let mut i: StudInput = serde_json::from_value(c.input).map_err(|e| SesError::Internal(e.to_string()))?;
        i.wind_line = serde_json::from_value(c.result["wind_line"].clone()).ok();
        let zone = if i.wind_zone == WindZone::Corner { "zone 5, near a corner" } else { "zone 4" };
        Ok(i.followed().map(|w| format!("{:.1} psf on a stud ({zone}; {})", i.stud_wind(), w.block)))
    }

    fn refresh(&self, p: &Principal, sheet: NodeRef) -> SesResult<()> {
        self.calcs.rerun(p, sheet)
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
