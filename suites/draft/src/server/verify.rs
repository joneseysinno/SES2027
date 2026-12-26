//! Things an engineer has verified in the 3D window (ADR 0180), and what
//! follows: they join their systems, get their analysis sheets, and are
//! drawn at the size those sheets settle on.
//!
//! The 3D window is the source of truth: a find accepted on the PDF check
//! screen is read right, not verified. The mark is an edge from the thing to
//! the engineer, so the thing's own record does not change and no check goes
//! stale. It keeps what the thing was: moved since, it is no longer the
//! thing the engineer looked at, and its size is not drawn until they look
//! again. Sizes are read from the sheets each time and never copied.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{Edge, Endpoint, Marked, MemberCheck, NewEdge, NodeRef, Op, Principal, SesError, SesResult, SystemFunction};
use ses_system::{Model, Solved, Thing, ThingId};

use super::DraftService;
use crate::drawn::bearing::{bearing_walls, outside_walls};
use crate::drawn::loads::{Area, Loads, Roofs, loads, over_opening};
use crate::drawn::{self, Sized, openings};
use crate::dto::{DrawnDto, SizedDto, VerifiedDto, VerifyRequest};
use crate::kinds;
use crate::scan::{PieceSize, PieceSizes};

fn bad(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

fn kind_is(t: &Thing, words: &[&str]) -> bool {
    words.iter().any(|w| t.kind.as_str().contains(w))
}

fn is_beam(t: &Thing) -> bool {
    kind_is(t, &["beam", "header"])
}

fn is_post(t: &Thing) -> bool {
    kind_is(t, &["column", "post"])
}

fn is_footing(t: &Thing) -> bool {
    kind_is(t, &["footing"])
}

fn is_wall(t: &Thing) -> bool {
    t.kind.as_str().split('/').next() == Some("wall")
}

/// How members come to share one sheet.
#[derive(Clone, Copy, PartialEq)]
enum Shares {
    /// One of them covers the rest, and each would get the same size.
    Alike,
    /// They repeat (the studs of walls alike): one of them covers the rest.
    Repeats,
    /// The plans give them one mark, so they are one size: the worst of them
    /// governs.
    Mark,
}

/// The widest header a wall this thick takes, in.
fn header_room(thick_in: f64) -> f64 {
    if thick_in < 5.25 {
        3.5
    } else if thick_in < 7.0 {
        5.5
    } else {
        7.25
    }
}

/// Where a thing is and how long, as text. Not its section: that is the
/// sheet's to pick.
fn shape_text(t: &Thing) -> String {
    let s = t.body.sizes();
    let size = if is_beam(t) || is_post(t) {
        format!("{}", s.iter().max().map_or(0, |l| l.quanta()))
    } else if is_footing(t) {
        String::new()
    } else {
        s.map(|l| l.quanta().to_string()).join(",")
    };
    let at = t.place.as_ref().map(|p| format!("{} {} {},{} {} {} {}", p.on, p.face, p.at[0].quanta(), p.at[1].quanta(), p.gap.quanta(), p.turn, p.flip)).unwrap_or_default();
    format!("{}|{at}|{size}", t.kind)
}

/// The drawn model, solved once.
struct Look<'a> {
    sub: &'a Model,
    solved: Solved,
    /// One pound a square foot of each surface, by its id: what a thing
    /// carries as drawn, whatever the criteria weigh it at.
    unit: Vec<Area>,
    /// What is in the bearing system.
    bearing: BTreeSet<ThingId>,
    /// The sloped roofs.
    roofs: Roofs,
}

impl Look<'_> {
    fn new<'a>(s: &DraftService, project: NodeRef, sub: &'a Model) -> SesResult<Look<'a>> {
        let unit = s.areas_of(project)?.into_iter().map(|a| Area { psf: vec![(a.id.clone(), 1.0)], ..a }).collect();
        let solved = ses_system::solve(sub, &s.kind_library());
        let (roofs, _) = super::drawn::sloped(s.graph.as_ref(), project, sub, &solved)?;
        Ok(Look { sub, solved, unit, bearing: s.bearing_in(project)?, roofs })
    }

    fn loads(&self, id: &ThingId) -> Loads {
        let hole = self.sub.get(id).is_some_and(|t| crate::scene::is_hole(t.kind.as_str()));
        if hole { over_opening(self.sub, &self.solved, &self.unit, &self.bearing, &self.roofs, id).unwrap_or_default() } else { loads(self.sub, &self.solved, &self.unit, &self.bearing, &self.roofs, id) }
    }

    /// Whether a calculation for `b` holds for `a`: no longer, and no more
    /// of any load anywhere.
    fn covers(&self, b: &ThingId, a: &ThingId) -> bool {
        let sums = |l: &Loads| {
            let mut spots: BTreeMap<(i64, String), f64> = BTreeMap::new();
            for q in &l.points {
                *spots.entry(((q.at_in - l.first_in).round() as i64, q.load.clone())).or_default() += q.lb;
            }
            spots
        };
        let (la, lb) = (self.loads(a), self.loads(b));
        let (pa, pb) = (sums(&la), sums(&lb));
        let post = self.sub.get(a).is_some_and(|t| is_post(t) || is_footing(t));
        // A point load covers only one at the same place on the same span; on
        // a post every load is at its top.
        let spots = if post {
            let all = |p: &BTreeMap<(i64, String), f64>, k: &str| p.iter().filter(|((_, l), _)| l == k).map(|(_, v)| v).sum::<f64>();
            pa.keys().all(|(_, k)| all(&pa, k) <= all(&pb, k) * 1.001 + 0.5)
        } else {
            pa.is_empty() || ((la.span_in - lb.span_in).abs() < 0.1 && pa.iter().all(|(k, v)| *v <= pb.get(k).copied().unwrap_or(0.0) * 1.001 + 0.5))
        };
        let high = |l: &Loads| if post { l.length_in } else { l.span_in };
        let wall = self.sub.get(a).is_some_and(is_wall);
        // Line loads that come and go are compared place by place on the same
        // span; else the most of one with the least of the other.
        let under = |x: &BTreeMap<String, f64>, y: &BTreeMap<String, f64>| x.iter().all(|(k, v)| *v <= y.get(k).copied().unwrap_or(0.0) * 1.001 + 0.05);
        let lines = if (la.length_in - lb.length_in).abs() < 0.1 && (la.first_in - lb.first_in).abs() < 0.1 {
            la.stretches().into_iter().chain(lb.stretches()).all(|x| under(&la.line_at(x), &lb.line_at(x)))
        } else {
            let there = lb.stretches();
            la.stretches().into_iter().all(|x| there.iter().all(|y| under(&la.line_at(x), &lb.line_at(*y))))
        };
        (wall || high(&la) <= high(&lb) + 0.1) && spots && lines
    }

    fn one_covers(&self, all: &[ThingId]) -> bool {
        all.iter().any(|b| all.iter().all(|a| a == b || self.covers(b, a)))
    }

    /// Whether one sheet can speak for `all` of a mark. The worst of several
    /// is worked out from their line loads; one with a point load has to be
    /// covered by, or cover, the rest.
    fn one_mark(&self, all: &[ThingId]) -> bool {
        self.one_covers(all) || all.iter().all(|t| self.loads(t).points.is_empty())
    }

    fn all_same(&self, all: &[ThingId]) -> bool {
        all.iter().all(|b| all.iter().all(|a| a == b || self.covers(b, a)))
    }

    /// What `id` carries, as text: when it differs, its sheets run again.
    fn load_text(&self, id: &ThingId) -> String {
        let l = self.loads(id);
        let mut out = vec![format!("{:.0} {:.0} {:.0}", l.span_in, l.length_in, l.first_in)];
        out.extend(l.uniform.iter().map(|u| format!("{} {:.1} {:.0?}", u.from, u.plf, u.part)));
        out.extend(l.points.iter().map(|p| format!("{} {:.0} at {:.0}", p.from, p.lb, p.at_in)));
        out.extend(self.unit.iter().map(|a| a.id.clone()));
        out.extend(self.sub.get(id).and_then(|t| t.props.get(openings::NOTE)).cloned());
        out.join("; ")
    }

    fn supports(&self, id: &ThingId) -> Vec<&Thing> {
        self.loads(id).supports.iter().filter_map(|s| self.sub.get(s)).collect()
    }
}

fn drawn_as(t: &Thing, c: &SizedDto) -> Option<Sized> {
    if is_footing(t) {
        return Some(Sized::Footing { plan: c.plan_in?, thick: c.thick_in? });
    }
    let (b, d) = c.section_in?;
    if is_post(t) {
        Some(Sized::Post([b.min(d), b.max(d)]))
    } else {
        is_beam(t).then_some(Sized::Beam([b, d]))
    }
}

impl VerifiedDto {
    /// The sheets whose size is drawn: none while the thing needs a look.
    fn settled(&self) -> impl Iterator<Item = &SizedDto> {
        self.sheets.iter().filter(|c| self.again.is_none() && c.not_ready.is_none() && !c.stale && c.size.is_some())
    }

    /// Where one of its sheets stands, in a word or two for the drawing.
    pub(super) fn state(&self, c: &SizedDto) -> String {
        match c.passes {
            _ if self.again.is_some() => "to be verified again",
            _ if c.stale => "out of date",
            _ if c.not_ready.is_some() => "waiting for loads",
            Some(true) => "works",
            _ => "does not work",
        }
        .into()
    }

    /// What sizes the thing itself, and how it is drawn.
    pub(super) fn own(&self, t: &Thing) -> Option<(&SizedDto, Sized)> {
        self.settled().filter(|c| c.opening.is_none()).find_map(|c| Some((c, drawn_as(t, c)?)))
    }

    /// The header over one of a wall's openings, inches.
    pub(super) fn header(&self, opening: &ThingId) -> Option<(f64, f64)> {
        self.settled().find(|c| c.opening.as_deref() == Some(opening.as_str()))?.section_in
    }

    /// One line a sheet for the drawing: what it is, its size, whose word.
    pub(super) fn lines(&self, name: &str, name_of: &dyn Fn(&str) -> String) -> Vec<String> {
        self.settled()
            .map(|c| {
                let what = c.opening.as_deref().map_or(name.to_string(), |o| format!("header at {} in {name}", name_of(o)));
                let works = match c.passes {
                    Some(true) => String::new(),
                    _ => ". IT DOES NOT WORK".into(),
                };
                format!("{what}: {} (sheet \"{}\"{works}).", c.size.as_deref().unwrap_or_default(), c.title)
            })
            .collect()
    }
}

impl DraftService {
    pub(super) fn mark_of(&self, thing: NodeRef) -> SesResult<Option<Edge>> {
        Ok(self.graph.edges_at(&thing, Some(kinds::VERIFIED))?.into_iter().find(|e| e.role("thing") == Some(thing)))
    }

    /// Every verified thing of the drawn model, with what its sheets say.
    pub(super) fn verified_in(&self, project: NodeRef, sub: &Model) -> SesResult<BTreeMap<ThingId, VerifiedDto>> {
        let mut out = BTreeMap::new();
        let mut look = None;
        for t in &sub.things {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else { continue };
            let Some(mark) = self.mark_of(node)? else { continue };
            if look.is_none() {
                look = Some(Look::new(self, project, sub)?);
            }
            let look = look.as_ref().expect("made above");
            let again = if mark.attr("shape") != Some(shape_text(t).as_str()) {
                Some("It moved or changed length since it was verified. Look at it again.".to_string())
            } else if mark.attr("loads") != Some(look.load_text(&t.id).as_str()) {
                Some("What it carries changed and its sheet has not run since. An engineer has to verify it again.".to_string())
            } else {
                None
            };
            let mut sheets: Vec<SizedDto> = self.member_sheets(node)?.into_iter().map(|c| sized(c, None)).collect();
            for o in openings::in_wall(sub, &t.id) {
                if let Ok(n) = o.id.as_str().parse::<NodeRef>() {
                    sheets.extend(self.member_sheets(n)?.into_iter().map(|c| sized(c, Some(o.id.as_str().into()))));
                }
            }
            out.insert(t.id.clone(), VerifiedDto { by: mark.attr("by").unwrap_or_default().into(), again, sheets });
        }
        Ok(out)
    }

    /// The sheets that size `thing`: not a wall's shear wall sheets, which
    /// have their own place.
    fn member_sheets(&self, thing: NodeRef) -> SesResult<Vec<MemberCheck>> {
        let all = self.members.checks(thing)?;
        if all.is_empty() {
            return Ok(all);
        }
        let shear: BTreeSet<NodeRef> = self.walls.checks(thing)?.into_iter().map(|c| c.sheet).collect();
        Ok(all.into_iter().filter(|c| !shear.contains(&c.sheet)).collect())
    }

    /// Verify a drawn thing, or take that back. Verified, it joins the
    /// systems it is plainly part of and gets its sheets. One undo step.
    pub fn verify_thing(&self, p: &Principal, project: NodeRef, thing: &str, body: VerifyRequest) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden("Only an engineer can verify what is drawn.".into()));
        }
        let mut notes = Vec::new();
        let mut out = self.journaled(p, project, || {
            notes = self.verify_now(p, project, &ThingId::new(thing), body.on, body.revision)?;
            self.drawn_of(project, &self.system().load(p, project)?)
        })?;
        out.notes.splice(0..0, notes);
        Ok(out)
    }

    /// Verify one, or take that back, without journaling (the caller's edit
    /// is). Answers what the engineer has to know.
    pub(super) fn verify_now(&self, p: &Principal, project: NodeRef, id: &ThingId, on: bool, mut revision: u64) -> SesResult<Vec<String>> {
        let node: NodeRef = id.as_str().parse().map_err(|_| bad(format!("{id} is not a saved thing")))?;
        let mut saved = self.system().load(p, project)?;
        let mark = self.mark_of(node)?;
        if !on {
            let ops = mark.iter().map(|e| Op::Unlink(e.id)).collect();
            self.system().commit(p, project, revision, ops)?;
            return Ok(vec!["No longer verified. Its systems and its sheets are left as they are.".into()]);
        }
        // Verifying a proposed thing says it was read right, too.
        if saved.model.get(id).and_then(|t| t.props.get(super::propose::PROPOSED)).is_some_and(|s| s == "unchecked") {
            revision = self.check_proposed_now(p, project, id.as_str(), true, revision)?.revision;
            saved = self.system().load(p, project)?;
        }
        let model = Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
        let sub = drawn::sub_model(&saved.model, &model);
        let t = sub.get(id).ok_or_else(|| SesError::NotFound(format!("{id} is not drawn in this project")))?;
        if !drawn::may_join_system(t.kind.as_str()) {
            return Err(bad(format!("{} is not a member or an assembly. Verify the wall, floor, roof, beam, post or footing it belongs to.", t.name)));
        }
        let look = Look::new(self, project, &sub)?;
        let mut ops = Vec::new();
        for f in functions(&look, t) {
            ops.extend(self.join_ops(project, &f, &[node].into())?);
        }
        ops.extend(mark.iter().map(|e| Op::Unlink(e.id)));
        ops.push(verified_edge(node, p, &shape_text(t), &look.load_text(id)));
        self.system().commit(p, project, revision, ops)?;
        self.size_up(p, project, &look, id)
    }

    /// Start or run again the sheets of verified `id`, and answer what the
    /// engineer has to know. A sheet that cannot start says why; the thing
    /// stays verified.
    pub(super) fn sheets_for(&self, p: &Principal, project: NodeRef, thing: NodeRef) -> SesResult<Vec<String>> {
        let saved = self.system().load(p, project)?;
        let Some(model) = Self::model_id(&saved).filter(|_| p.can_run_analysis()) else { return Ok(Vec::new()) };
        let sub = drawn::sub_model(&saved.model, &model);
        if self.mark_of(thing)?.is_none() {
            return Ok(Vec::new());
        }
        self.size_up(p, project, &Look::new(self, project, &sub)?, &ThingId::new(thing.to_string()))
    }

    fn size_up(&self, p: &Principal, project: NodeRef, look: &Look<'_>, id: &ThingId) -> SesResult<Vec<String>> {
        let Some(t) = look.sub.get(id) else { return Ok(Vec::new()) };
        let node: NodeRef = id.as_str().parse().map_err(|_| bad(format!("{id} is not a saved thing")))?;
        let name = t.name.clone();
        // The set's own sheet for the same mark has the plain name.
        let called = |word: &str| {
            let short = name.strip_prefix(word).map_or(name.as_str(), str::trim_start);
            if t.props.contains_key(super::propose::FROM) { format!("{short} (3D window)") } else if short.is_empty() { name.clone() } else { short.to_string() }
        };
        let made = self.made_from(node)?.map(|m| m.proto.as_str().to_string()).unwrap_or_default();
        let chain = self.protos_of(project)?.resolve(&ses_system::ProtoRef::new(made.as_str())).map(|r| r.chain.iter().map(|c| c.as_str().to_string()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let is = |w: &str| chain.contains(w) || t.kind.as_str().contains(w);
        let systems = self.works_as(project, node)?;
        let on = look.loads(id);
        let mut said = Vec::new();

        if is_beam(t) || is_post(t) {
            if is("steel") {
                said.push(format!("{name} is steel, and SES has no steel sheet yet: size it by hand and link its sheet."));
                return Ok(said);
            }
            if is("concrete") {
                said.push(format!("{name} is concrete: start its concrete sheet from Analysis. SES sizes only wood by itself here."));
                return Ok(said);
            }
            // The engineer's own pick, else what the plans say, is kept.
            let kept = drawn::kept_sizes(&t.props);
            let picked = t.props.get(drawn::SIZE_DRAWN).and_then(|x| x.parse::<usize>().ok()).and_then(|k| kept.get(k)).map(|o| o.label.clone());
            if let Some((like, new)) = is_beam(t).then(|| self.marked(look, node)).transpose()?.flatten().filter(|_| picked.is_none()) {
                self.one_sheet(p, project, look, node, &like, Shares::Mark, &new, None, &mut said)?;
                return Ok(said);
            }
            let new = if is_beam(t) {
                let supports = look.supports(id);
                Marked::Beams { mark: called("Beam"), things: vec![node], clear: false, on_posts: !supports.is_empty() && supports.iter().all(|s| is_post(s)), fits_in: None }
            } else {
                Marked::Posts { name: called("Column"), size: self.read_size(node)?, things: vec![node] }
            };
            let like = format!("{} {made}", if is_beam(t) { "beam" } else { "post" });
            self.one_sheet(p, project, look, node, &like, Shares::Alike, &new, picked.as_deref(), &mut said)?;
        } else if is_footing(t) {
            let new = Marked::Footings { mark: name.clone(), things: vec![node], pad: on.uniform.is_empty(), flows: false, width_in: None, depth_in: None, bars: String::new() };
            let like = format!("footing {made} {}", on.uniform.is_empty());
            self.one_sheet(p, project, look, node, &like, Shares::Alike, &new, None, &mut said)?;
            if !on.uniform.is_empty() && !on.points.is_empty() && !t.props.contains_key(crate::scan::model::SAID) {
                said.push(format!("{name} also carries a point load from {}. Its sheet has only the line loads: add it there.", names(look, on.points.iter().map(|q| &q.from))));
            }
        } else if is_wall(t) {
            let wood = !["concrete", "icf", "cmu", "masonry", "brick"].iter().any(|w| is(w));
            if systems.is_empty() {
                said.push(format!("{name} is an inside wall that is not marked bearing, so it may be a partition: it is in no system and has no sheet. Click Bearing if it holds something up, or Lateral if it braces."));
            }
            if !wood && !systems.is_empty() {
                said.push(format!("{name} is not wood framed: start its concrete sheet from Analysis."));
            }
            if wood && systems.contains(&SystemFunction::bearing()) {
                let [_, thick, high] = t.body.sizes().map(|l| l.to_in_f64());
                let outside = outside_walls(look.sub, &look.solved).contains(id);
                if outside {
                    for c in self.member_sheets(node)? {
                        self.members.face_wind(p, c.sheet)?;
                    }
                }
                let new = Marked::Studs { name: name.clone(), things: vec![node], thick_in: thick, outside };
                // One stud speaks for every wall like this one. An outside
                // wall's has wind on it, so an inside one's does not serve.
                let side = if outside { " outside" } else { "" };
                self.one_sheet(p, project, look, node, &format!("studs {made} {thick:.1} {high:.0}{side}"), Shares::Repeats, &new, None, &mut said)?;
                if outside {
                    for c in self.member_sheets(node)? {
                        if let Some(wind) = self.members.face_wind(p, c.sheet)? {
                            said.push(format!("Wind on {name} is from the project's wind sheet: {wind}."));
                        }
                    }
                }
                if !on.points.is_empty() {
                    said.push(format!("{} on {name} at one place: the studs' sheet does not have that load. Put a post under it.", names(look, on.points.iter().map(|q| &q.from))));
                }
                for o in openings::in_wall(look.sub, id) {
                    let Ok(hole) = o.id.as_str().parse::<NodeRef>() else { continue };
                    if let Some((like, new)) = self.marked(look, hole)? {
                        self.one_sheet(p, project, look, hole, &like, Shares::Mark, &new, None, &mut said)?;
                        continue;
                    }
                    let fits = header_room(thick);
                    let new = Marked::Beams { mark: format!("Header: {} in {name}", o.name), things: vec![hole], clear: true, on_posts: false, fits_in: Some(fits) };
                    self.one_sheet(p, project, look, hole, &format!("header {fits}"), Shares::Alike, &new, None, &mut said)?;
                }
            }
            if wood && systems.contains(&SystemFunction::lateral()) && self.walls.checks(node)?.is_empty() {
                match self.walls.start(p, project, node, &name) {
                    Ok(_) => said.push(format!("Started a shear wall sheet for {name}. Enter its wind and seismic load there.")),
                    Err(SesError::Invalid(why)) => said.push(format!("{name} has no shear wall sheet: {why}")),
                    Err(e) => return Err(e),
                }
            }
        } else {
            said.push(format!("{name} is verified. SES does not start joist, truss or diaphragm sheets by itself yet, so size it from Analysis."));
        }
        Ok(said)
    }

    /// Run `thing`'s sheet again, or put it on the sheet of a member like
    /// it, or start one. Members share a sheet when one of them covers the
    /// rest (no shorter, no lighter), so the sheet's one calculation holds
    /// for all of them; and, when they are only alike, only when it is the size
    /// the smaller one would get by itself. Those of one mark share theirs
    /// whatever each needs ([`Shares`]).
    #[allow(clippy::too_many_arguments)]
    fn one_sheet(&self, p: &Principal, project: NodeRef, look: &Look<'_>, thing: NodeRef, like: &str, how: Shares, new: &Marked, picked: Option<&str>, said: &mut Vec<String>) -> SesResult<()> {
        let id = ThingId::new(thing.to_string());
        let name = look.sub.get(&id).map(|t| t.name.clone()).unwrap_or_default();
        let mut have = self.member_sheets(thing)?;
        // One that no longer fits the calculation it shares gets its own.
        if let [c] = have.as_slice()
            && self.like_of(thing)?.is_some()
            && let with = self.on_sheet(look, c.sheet)?
            && with.len() > 1
            && with.contains(&id)
            && !(if how == Shares::Mark { look.one_mark(&with) } else { look.one_covers(&with) })
        {
            self.members.leave(p, c.sheet, thing)?;
            said.push(format!("{name} no longer fits \"{}\", so it has a sheet of its own.", c.title));
            have.clear();
        }
        if !have.is_empty() {
            for c in &have {
                self.members.refresh(p, c.sheet)?;
            }
        } else if !(how != Shares::Alike && picked.is_none() && self.share(p, look, thing, like, how, None, said)?) {
            match self.members.start(p, project, new) {
                Ok(sheet) => {
                    let own = match picked {
                        // A size the engineer drew it at stays.
                        Some(size) => {
                            if self.members.resize(p, sheet, Some(size)).is_err() {
                                said.push(format!("{size}, drawn for {name}, is not a size its sheet offers: check the size there."));
                            }
                            None
                        }
                        None if how != Shares::Alike => None,
                        None => self.member_sheets(thing)?.into_iter().find(|c| c.sheet == sheet),
                    };
                    if let Some(own) = own
                        && self.share(p, look, thing, like, how, Some(&own), said)?
                    {
                        // Nobody has seen it yet: the shared one stands for it.
                        self.members.discard(p, sheet)?;
                    }
                }
                Err(SesError::Invalid(why)) => said.push(format!("{name} has no sheet: {why}")),
                Err(e) => return Err(e),
            }
        }
        self.remember_like(project, thing, like)?;
        for c in self.member_sheets(thing)? {
            said.push(match (&c.not_ready, &c.size) {
                (Some(why), _) => format!("\"{}\" {why}, so it sizes nothing yet.", c.title),
                (None, Some(size)) if c.passes == Some(true) => format!("\"{}\": {size}{}.", c.title, c.ratio.map(|r| format!(", {:.0}% used", r * 100.0)).unwrap_or_default()),
                (None, Some(size)) => format!("\"{}\": {size} does not work. Open the sheet.", c.title),
                (None, None) => format!("\"{}\" has not settled on a size.", c.title),
            });
        }
        Ok(())
    }

    /// Put `thing` on the sheet of a member like it that covers it, or that
    /// it covers. `own` is what a sheet of its own says: the size has to be
    /// the same. Answers whether it did.
    fn share(&self, p: &Principal, look: &Look<'_>, thing: NodeRef, like: &str, how: Shares, own: Option<&MemberCheck>, said: &mut Vec<String>) -> SesResult<bool> {
        let id = ThingId::new(thing.to_string());
        let mut seen = BTreeSet::new();
        for t in &look.sub.things {
            let Some(node) = t.id.as_str().parse::<NodeRef>().ok().filter(|n| *n != thing) else { continue };
            if self.like_of(node)?.as_deref() != Some(like) {
                continue;
            }
            for c in self.member_sheets(node)?.into_iter().filter(|c| own.is_none_or(|o| o.sheet != c.sheet)) {
                if !seen.insert(c.sheet) || own.is_some_and(|o| o.not_ready != c.not_ready || o.size != c.size) {
                    continue;
                }
                let mut with = self.on_sheet(look, c.sheet)?;
                with.push(id.clone());
                // With no loads yet every size is the starting one, so only
                // members that are the same share.
                let fits = match how {
                    Shares::Mark => look.one_mark(&with),
                    _ if own.is_some_and(|o| o.not_ready.is_some()) => look.all_same(&with),
                    _ => look.one_covers(&with),
                };
                if fits && self.members.join(p, c.sheet, node, thing).is_ok() {
                    let name = look.sub.get(&id).map(|t| t.name.clone()).unwrap_or_default();
                    let others = if with.len() > 2 { format!("{} others", with.len() - 1) } else { t.name.clone() };
                    said.push(match how {
                        Shares::Mark => format!("{name} has the same mark as {others} on \"{}\", so one size serves them all: the worst of them sets it.", c.title),
                        _ => format!("{name} fits \"{}\", so it is linked to that sheet with {others}.", c.title),
                    });
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// The mark the plans give the beam or header drawn as `thing`, with its
    /// drawing set. An opening has the mark of the header over it.
    fn plan_mark(&self, thing: NodeRef) -> SesResult<Option<(NodeRef, String)>> {
        for e in self.graph.edges_at(&thing, Some(super::propose::DRAWN))? {
            if let Some(find) = e.role("find").filter(|_| e.role("thing") == Some(thing) && e.attr("kind").is_some_and(|k| k.starts_with("member/beam")))
                && let Some(mark) = self.find_value(find, "mark")?
            {
                return Ok(Some((self.scan_of_find(find)?, mark)));
            }
        }
        Ok(None)
    }

    /// The sheet for the mark of `thing`, and what its members are known by;
    /// `None` when the plans give it no mark. The sheet suits every member
    /// of the mark that is drawn, verified yet or not.
    fn marked(&self, look: &Look<'_>, thing: NodeRef) -> SesResult<Option<(String, Marked)>> {
        let Some(mine) = self.plan_mark(thing)? else { return Ok(None) };
        let (mut clear, mut on_posts, mut room) = (false, true, None::<f64>);
        for t in &look.sub.things {
            let hole = crate::scene::is_hole(t.kind.as_str());
            let Some(node) = t.id.as_str().parse::<NodeRef>().ok().filter(|_| hole || is_beam(t)) else { continue };
            if self.plan_mark(node)?.as_ref() != Some(&mine) {
                continue;
            }
            if hole {
                clear = true;
                if let Some(wall) = t.parent.as_ref().and_then(|w| look.sub.get(w)) {
                    let fits = header_room(wall.body.sizes()[1].to_in_f64());
                    room = Some(room.map_or(fits, |r| r.min(fits)));
                }
            } else {
                let supports = look.supports(&t.id);
                on_posts &= !supports.is_empty() && supports.iter().all(|s| is_post(s));
            }
        }
        let (scan, mark) = mine;
        let new = Marked::Beams { mark: format!("{mark} (3D window)"), things: vec![thing], clear, on_posts: on_posts && !clear, fits_in: room.or(on_posts.then_some(5.5)) };
        Ok(Some((format!("mark {scan} {mark}"), new)))
    }

    /// The drawn things `sheet` checks.
    fn on_sheet(&self, look: &Look<'_>, sheet: NodeRef) -> SesResult<Vec<ThingId>> {
        let mut out = Vec::new();
        for t in &look.sub.things {
            if let Ok(n) = t.id.as_str().parse::<NodeRef>()
                && self.members.checks(n)?.iter().any(|c| c.sheet == sheet)
            {
                out.push(t.id.clone());
            }
        }
        Ok(out)
    }

    /// What a thing was sized as.
    fn like_of(&self, thing: NodeRef) -> SesResult<Option<String>> {
        Ok(self.graph.edges_at(&thing, Some(kinds::SIZED_AS))?.iter().find_map(|e| e.attr("like").map(str::to_string)))
    }

    fn remember_like(&self, project: NodeRef, thing: NodeRef, like: &str) -> SesResult<()> {
        if self.like_of(thing)?.as_deref() == Some(like) {
            return Ok(());
        }
        let mut ops: Vec<Op> = self.graph.edges_at(&thing, Some(kinds::SIZED_AS))?.into_iter().map(|e| Op::Unlink(e.id)).collect();
        ops.push(Op::Link(NewEdge::new(kinds::SIZED_AS, vec![Endpoint::new("thing", thing), Endpoint::new("project", project)]).attr("like", like)));
        self.graph.apply(ops)?;
        Ok(())
    }

    /// After an edit: the sheets of verified things that now carry
    /// something else run again. Answers whether any did.
    pub(super) fn size_again(&self, p: &Principal, project: NodeRef) -> SesResult<bool> {
        if !p.can_run_analysis() {
            return Ok(false);
        }
        let saved = self.system().load(p, project)?;
        let Some(model) = Self::model_id(&saved) else { return Ok(false) };
        let sub = drawn::sub_model(&saved.model, &model);
        let mut marks = Vec::new();
        for t in &sub.things {
            if let Ok(node) = t.id.as_str().parse::<NodeRef>()
                && let Some(e) = self.mark_of(node)?
            {
                marks.push((node, t.id.clone(), e));
            }
        }
        if marks.is_empty() {
            return Ok(false);
        }
        let look = Look::new(self, project, &sub)?;
        let mut any = false;
        for (node, id, e) in marks {
            let now = look.load_text(&id);
            if e.attr("loads") == Some(now.as_str()) || self.size_up(p, project, &look, &id).is_err() {
                continue;
            }
            let person = e.role("person").unwrap_or(p.person);
            let kept = NewEdge::new(kinds::VERIFIED, vec![Endpoint::new("thing", node), Endpoint::new("person", person)])
                .attr("by", e.attr("by").unwrap_or_default())
                .attr("shape", e.attr("shape").unwrap_or_default())
                .attr("loads", now);
            self.graph.apply(vec![Op::Unlink(e.id), Op::Link(kept)])?;
            any = true;
        }
        Ok(any)
    }

    /// The sheet that sizes a verified thing (or a header, by its opening).
    fn sizing_sheet(&self, thing: &str) -> SesResult<MemberCheck> {
        let node: NodeRef = thing.parse().map_err(|_| bad(format!("{thing} is not a saved thing")))?;
        self.member_sheets(node)?.into_iter().next().ok_or_else(|| bad("No analysis sheet sizes this yet: verify it first."))
    }

    fn is_in(&self, p: &Principal, project: NodeRef, thing: &str) -> SesResult<()> {
        let there = self.system().load(p, project)?.model.get(&ThingId::new(thing)).is_some();
        there.then_some(()).ok_or_else(|| SesError::NotFound(format!("{thing} is not in this project")))
    }

    /// The sizes a verified thing can be.
    pub fn thing_sizes(&self, p: &Principal, project: NodeRef, thing: &str) -> SesResult<PieceSizes> {
        self.access(p, project)?;
        self.is_in(p, project, thing)?;
        let check = self.sizing_sheet(thing)?;
        let s = self.members.sizes(p, check.sheet)?.ok_or_else(|| bad("Its sheet has no one size to change. Change it there."))?;
        let saved = self.system().load(p, project)?;
        let mut pieces = 0;
        for t in &saved.model.things {
            if let Ok(n) = t.id.as_str().parse::<NodeRef>() {
                pieces += usize::from(self.members.checks(n)?.iter().any(|c| c.sheet == check.sheet));
            }
        }
        let sizes = s.choices.into_iter().map(|c| PieceSize { size: c.size, ratio: c.ratio, governs: c.governs, works: c.passes }).collect();
        Ok(PieceSizes { sheet: s.title, pieces, now: s.now, follows: s.follows, stale: check.stale, sizes })
    }

    /// Change a verified thing's size on its sheet, which every drawing of
    /// it reads.
    pub fn resize_thing(&self, p: &Principal, project: NodeRef, thing: &str, size: Option<&str>) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        self.is_in(p, project, thing)?;
        self.members.resize(p, self.sizing_sheet(thing)?.sheet, size)?;
        self.drawn_model(p, project)
    }

    /// What sizes a find on the structural sheets: the sheets of the thing
    /// drawn from it once that is verified, because the 3D window is the
    /// source of truth; else those of what the set itself built.
    pub(super) fn checks_of_find(&self, find: NodeRef, verified: &BTreeMap<ThingId, VerifiedDto>, built: NodeRef) -> SesResult<Vec<MemberCheck>> {
        for e in self.graph.edges_at(&find, Some(super::propose::DRAWN))? {
            let Some(node) = e.role("thing") else { continue };
            // A header's thing is its opening, which its wall was verified with.
            let id = node.to_string();
            let Some(v) = verified.get(&ThingId::new(id.as_str())).or_else(|| verified.values().find(|v| v.sheets.iter().any(|c| c.opening.as_deref() == Some(id.as_str())))) else { continue };
            let mut checks = self.member_sheets(node)?;
            // One still waiting for its loads has no size to give: what the
            // set worked out from the plans stays until it has.
            if v.again.is_some() || checks.iter().any(|c| c.not_ready.is_none()) {
                checks.iter_mut().for_each(|c| c.stale |= v.again.is_some());
                return Ok(checks);
            }
        }
        self.members.checks(built)
    }

    /// What sizes a drawn thing on the structural sheets: its own sheets
    /// (an opening's are its header's), out of date while it has to be
    /// verified again.
    pub(super) fn checks_drawn(&self, verified: &BTreeMap<ThingId, VerifiedDto>, node: NodeRef) -> SesResult<Vec<MemberCheck>> {
        let id = node.to_string();
        let v = verified.get(&ThingId::new(id.as_str())).or_else(|| verified.values().find(|v| v.sheets.iter().any(|c| c.opening.as_deref() == Some(id.as_str()))));
        let mut checks = self.member_sheets(node)?;
        checks.iter_mut().for_each(|c| c.stale |= v.is_some_and(|v| v.again.is_some()));
        Ok(checks)
    }

    /// What the plans call the size of a post drawn from a find.
    fn read_size(&self, thing: NodeRef) -> SesResult<Option<String>> {
        for e in self.graph.edges_at(&thing, Some(super::propose::DRAWN))? {
            if let Some(find) = e.role("find")
                && let Some(size) = self.find_value(find, "size")?
            {
                return Ok(Some(size));
            }
        }
        Ok(None)
    }
}

fn names<'a>(look: &Look<'_>, ids: impl Iterator<Item = &'a ThingId>) -> String {
    let set: BTreeSet<String> = ids.map(|i| look.sub.get(i).map_or_else(|| i.to_string(), |t| t.name.clone())).collect();
    set.into_iter().collect::<Vec<_>>().join(", ")
}

/// The systems a thing is plainly part of. An inside wall may be a
/// partition or a shear wall, and one in the bearing system takes load off
/// its neighbours, so only an outside or a marked one goes there (ADR 0208).
fn functions(look: &Look<'_>, t: &Thing) -> Vec<SystemFunction> {
    if !is_wall(t) {
        return vec![SystemFunction::bearing()];
    }
    let says = |k: &str| t.props.get(k).is_some_and(|v| v == "yes" || v == "true");
    let mut out = Vec::new();
    if bearing_walls(look.sub, &look.solved, &look.bearing).contains(&t.id) || says("bearing") {
        out.push(SystemFunction::bearing());
    }
    if says("shear") {
        out.push(SystemFunction::lateral());
    }
    out
}

fn verified_edge(thing: NodeRef, p: &Principal, shape: &str, loads: &str) -> Op {
    Op::Link(NewEdge::new(kinds::VERIFIED, vec![Endpoint::new("thing", thing), Endpoint::new("person", p.person)]).attr("by", p.name.clone()).attr("shape", shape).attr("loads", loads))
}

fn sized(c: MemberCheck, opening: Option<String>) -> SizedDto {
    SizedDto { sheet: c.sheet, title: c.title, size: c.size, ratio: c.ratio, passes: c.passes, stale: c.stale, not_ready: c.not_ready, opening, section_in: c.section_in, plan_in: c.plan_in, thick_in: c.thick_in }
}
