//! What a structural sheet shows (ADR 0171). There is no cut plane. A sheet
//! is about one floor or the roof, and it shows every member and system that
//! holds that up or braces it, down to the next floor, which has a sheet of
//! its own. So a window high in a bearing wall shows, with its header, and a
//! partition does not.
//!
//! The rule walks the built set the way its loads go down
//! ([`Takedown::under`]) and keeps why each thing is there. A person can
//! show anything else, or hide something ([`Pick`]).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ses_ports::NodeRef;
use ses_system::{Meaning, Model, Solved, Thing, ThingId};

use super::takedown::{Takedown, any_wall, is_floor, is_header, is_member, is_post, prop};

/// How far past a floor or a roof a wall that braces it may stand, ft.
const REACH: f64 = 2.0;

/// Framing this far over a floor is over the heads on it, ft.
const HEAD: f64 = 4.0;

/// What a sheet is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    /// Everything that takes the building to the ground, under this floor.
    /// A floor that steps is several things that stand on one level.
    Foundation(Vec<ThingId>),
    /// The floor that stands on the walls of level `on`.
    Floor { on: ThingId, parts: Vec<ThingId> },
    Roof,
}

impl About {
    /// How a person's picks name the sheet. It outlives its number, and a
    /// floor being split.
    pub fn key(&self) -> String {
        match self {
            About::Foundation(_) => "foundation".into(),
            About::Floor { on, .. } => format!("floor:{on}"),
            About::Roof => "roof".into(),
        }
    }
}

/// Why a thing is on a sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// It is the framing the sheet is about.
    Frames,
    /// It holds up this, which is on the sheet or stands on its floor.
    Holds(ThingId),
    /// It keeps the floor or roof from racking.
    Braces,
    /// An opening or a header in this wall.
    In(ThingId),
    /// It stands on the floor and lands on this. Drawn light.
    Lands(ThingId),
    /// Structure the rule cannot tie to anything it holds up. It is drawn,
    /// and the sheet says so.
    Loose,
    /// A person asked for it. Drawn light unless it is structure.
    Asked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: ThingId,
    pub why: Why,
}

/// What a person changed on one sheet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    pub show: BTreeSet<ThingId>,
    pub hide: BTreeSet<ThingId>,
    /// Pieces of the architect's own linework to show for reference, which
    /// nothing was built from: the plan view and a box on it, ft.
    pub trace: Vec<Trace>,
}

/// The lines of a plan view inside a box on it, ft from the view's corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub view: NodeRef,
    pub at: [f64; 4],
}

/// One sheet: what it is about, what it shows in the order found, and what
/// a person hid that the rule would show.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub about: About,
    pub shown: Vec<Shown>,
    pub hidden: Vec<Shown>,
}

impl Sheet {
    fn has(&self, id: &ThingId) -> bool {
        self.shown.iter().any(|s| s.id == *id)
    }
    fn add(&mut self, id: &ThingId, why: Why) -> bool {
        let new = !self.has(id);
        if new {
            self.shown.push(Shown { id: id.clone(), why });
        }
        new
    }
}

fn bears(t: &Thing) -> bool {
    prop(t, "bearing") == Some("true")
}

fn is_opening(t: &Thing) -> bool {
    matches!(t.kind.as_str().split('/').next(), Some("filler" | "void"))
}

fn is_footing(t: &Thing) -> bool {
    t.kind.as_str() == "support/footing"
}

/// Pieces that carry or brace something, whatever the rule finds.
pub fn structural(t: &Thing) -> bool {
    let k = t.kind.as_str();
    is_member(t) || is_post(t) || is_footing(t) || k == "support/stem-wall" || k == "hardware/hold-down" || (any_wall(t) && (bears(t) || prop(t, "shear") == Some("true")))
}

/// A piece a schedule gives a line of its own: a beam, a header, a post, a
/// footing, not a bay.
pub fn is_single(t: &Thing) -> bool {
    (is_member(t) && prop(t, "span").is_none()) || is_post(t) || is_footing(t)
}

struct Rule<'a> {
    model: &'a Model,
    down: Takedown<'a>,
    under: BTreeMap<ThingId, BTreeSet<ThingId>>,
}

impl Rule<'_> {
    fn thing(&self, id: &ThingId) -> &Thing {
        self.model.get(id).expect("ids come from the model")
    }

    /// Whether a thing's outline is over or under that of `f`.
    fn over(&self, id: &ThingId, f: &ThingId) -> bool {
        self.down.plan(id).zip(self.down.plan(f)).is_some_and(|(a, b)| (0..2).all(|k| a.overlap(&b, k) > 0.0))
    }

    /// Whether wall `w` runs along `f`, near enough to brace it. One that
    /// only comes up to its corner does not.
    fn along(&self, w: &ThingId, f: &ThingId) -> bool {
        let run = self.down.runs(w);
        self.down.plan(w).zip(self.down.plan(f)).is_some_and(|(a, b)| a.overlap(&b, run) > 1.0 && a.overlap(&b, 1 - run) > -REACH)
    }

    /// Whether a floor is the loft inside attic trusses: the walls on it are
    /// under the trusses' own top chords and hold nothing.
    fn in_trusses(&self, f: &ThingId) -> bool {
        self.down.bays.iter().any(|b| b.attic && b.on.as_ref() == self.down.below(f) && self.over(&b.id, f)) && !self.down.bays.iter().any(|b| b.on.as_ref() == Some(f))
    }

    /// Whether a thing is up on the walls of its storey with no floor there.
    fn open_above(&self, id: &ThingId) -> bool {
        let Some((on, at)) = self.down.storey(id).zip(self.down.plan(id)) else { return false };
        let up = self.down.plan(on).is_some_and(|f| at.lo[2] > f.hi[2] + HEAD);
        up && !self.model.things.iter().any(|f| is_floor(f) && self.down.main(&f.id) == &f.id && self.down.below(&f.id) == Some(on) && self.over(id, &f.id))
    }

    /// The members that make floor `f`, or the roof (`None`).
    fn framing(&self, f: Option<&ThingId>) -> Vec<ThingId> {
        let below = f.and_then(|f| self.down.below(f));
        // Joists make a roof too, up on walls that no floor stands on.
        let roof = |t: &Thing| match prop(t, "plan") {
            Some("roof") => true,
            // A floor's own joists.
            Some("floor") => false,
            _ => !is_header(t) && self.open_above(&t.id),
        };
        let bay = |t: &Thing| self.down.bays.iter().find(|b| b.id == t.id);
        self.model
            .things
            .iter()
            .filter(|t| {
                let k = t.kind.as_str();
                let floor_part = k.ends_with("stringer") || k.contains("joist") && !roof(t) || prop(t, "what").is_some_and(|w| w.contains("floor")) || (is_header(t) && t.parent.as_ref().is_some_and(|p| is_floor(self.thing(p))) && prop(t, "plan").is_some_and(|p| p.starts_with("floor:")));
                match f {
                    None => match bay(t) {
                        Some(b) => b.roof || roof(t),
                        None => (k.starts_with("member/truss") || k.contains("rafter") || k == "system/beam") && !floor_part,
                    },
                    Some(f) => {
                        let mine = below.is_some() && self.down.storey(&t.id) == below && self.over(&t.id, f);
                        mine && match bay(t) {
                            Some(b) => !(b.roof || roof(t)) || b.attic,
                            None => floor_part,
                        }
                    }
                }
            })
            .map(|t| t.id.clone())
            .collect()
    }

    /// Follow the loads down from `from`, through the things `keep` allows.
    fn follow(&self, sheet: &mut Sheet, from: &[ThingId], keep: impl Fn(&ThingId, &ThingId) -> bool) {
        // Nearest first, so each says the framing it holds up over a beam
        // that only runs into it.
        let mut next: VecDeque<ThingId> = from.to_vec().into();
        while let Some(id) = next.pop_front() {
            for u in &self.under[&id] {
                if keep(&id, u) && sheet.add(u, Why::Holds(id.clone())) {
                    next.push_back(u.clone());
                }
            }
        }
    }

    /// The openings and headers in the walls shown.
    fn fill(&self, sheet: &mut Sheet) {
        for t in &self.model.things {
            if let Some(p) = &t.parent
                && (is_opening(t) || is_header(t))
                && any_wall(self.thing(p))
                && sheet.shown.iter().any(|s| s.id == *p && !matches!(s.why, Why::Lands(_)))
            {
                sheet.add(&t.id, Why::In(p.clone()));
            }
        }
    }

    /// What stands on floor `f` and brings load: its walls and posts.
    fn standing(&self, f: &ThingId) -> Vec<ThingId> {
        self.model.things.iter().filter(|t| t.parent.as_ref() == Some(f) && (is_post(t) || any_wall(t) && structural(t))).map(|t| t.id.clone()).collect()
    }

    /// Of `standing`, what lands on something other than a wall: the framer
    /// under the floor has to know where it comes down.
    fn landing(&self, sheet: &mut Sheet, standing: &[ThingId]) {
        for id in standing {
            if let Some(u) = self.under[id].iter().find(|u| sheet.has(u) && !any_wall(self.thing(u))) {
                sheet.add(id, Why::Lands(u.clone()));
            }
        }
    }

    /// The walls of storey `on` that brace what `reach` says they touch.
    fn braces(&self, sheet: &mut Sheet, on: &ThingId, reach: impl Fn(&ThingId) -> bool) {
        for t in &self.model.things {
            let says = prop(t, "shear") == Some("true") || t.rels.iter().any(|r| r.meaning == Meaning::Braces);
            if any_wall(t) && says && self.down.storey(&t.id) == Some(on) && reach(&t.id) {
                sheet.add(&t.id, Why::Braces);
            }
        }
    }
}

/// Every sheet the built set needs, lowest first, with what each shows.
/// `picks` is what a person changed, by [`About::key`].
pub fn sheets(model: &Model, solved: &Solved, picks: &BTreeMap<String, Pick>) -> Vec<Sheet> {
    let down = Takedown::new(model, solved);
    let under = model.things.iter().map(|t| (t.id.clone(), down.under(&t.id))).collect();
    let r = Rule { model, down, under };
    // The floors, lowest first.
    let mut floors: Vec<ThingId> = model.things.iter().filter(|t| is_floor(t)).map(|t| t.id.clone()).collect();
    let height = |f: &ThingId| r.down.plan(f).map_or(0.0, |p| p.hi[2]);
    floors.sort_by(|a, b| height(a).total_cmp(&height(b)));
    let Some(low) = floors.first().map(|f| r.down.main(f)) else { return Vec::new() };
    let mut out: Vec<Sheet> = Vec::new();
    let blank = |about| Sheet { about, shown: Vec::new(), hidden: Vec::new() };

    // Floors that stand on one level are one floor, stepped or split.
    let on_level = |on: &ThingId| floors.iter().filter(|f| r.down.below(f) == Some(on)).cloned().collect::<Vec<_>>();

    // The foundation: what takes the first floor, and all that stands on
    // it, to the ground.
    let first = Some(on_level(low)).filter(|f| !f.is_empty() && r.thing(low).kind.as_str() == "foundation").unwrap_or_else(|| floors.iter().filter(|f| r.down.main(f) == low).cloned().collect());
    let crawl = !first.contains(low);
    {
        let mut s = blank(About::Foundation(first.clone()));
        let from: Vec<ThingId> = first.iter().flat_map(|f| r.standing(f).into_iter().chain(r.framing(Some(f)))).collect();
        r.follow(&mut s, &from, |_, u| is_footing(r.thing(u)) || r.down.storey(u) == Some(low));
        r.braces(&mut s, low, |w| crawl && first.iter().any(|f| r.along(w, f)));
        for t in model.things.iter().filter(|t| t.kind.as_str() == "hardware/hold-down" && r.down.storey(&t.id) == Some(low)) {
            s.add(&t.id, Why::Braces);
        }
        r.landing(&mut s, &from);
        r.fill(&mut s);
        out.push(s);
    }

    // Each floor with framing of its own. A slab on the ground has none.
    for on in &floors {
        let mut parts = on_level(on);
        parts.retain(|f| f != low && !r.framing(Some(f)).is_empty());
        if parts.is_empty() {
            continue;
        }
        let mut s = blank(About::Floor { on: on.clone(), parts: parts.clone() });
        let frames: Vec<ThingId> = parts.iter().flat_map(|f| r.framing(Some(f))).collect();
        for id in &frames {
            s.add(id, Why::Frames);
        }
        let stands: Vec<ThingId> = parts.iter().flat_map(|f| r.standing(f)).collect();
        let from: Vec<ThingId> = frames.iter().chain(&stands).cloned().collect();
        r.follow(&mut s, &from, |_, u| !is_footing(r.thing(u)) && r.down.storey(u) == Some(on));
        r.braces(&mut s, on, |w| parts.iter().any(|f| r.along(w, f)));
        r.landing(&mut s, &stands);
        r.fill(&mut s);
        out.push(s);
    }

    // The roof, over whichever storeys it sits on.
    let frames = r.framing(None);
    if !frames.is_empty() {
        let mut s = blank(About::Roof);
        for id in &frames {
            s.add(id, Why::Frames);
        }
        // Down to the floor the roof's walls stand on, whichever part.
        let level = |id: &ThingId| r.down.storey(id).map(|f| r.down.below(f).ok_or(f));
        r.follow(&mut s, &frames, |a, b| level(a) == level(b));
        let storeys: BTreeSet<&ThingId> = frames.iter().filter_map(|f| r.down.storey(f)).collect();
        for on in storeys {
            r.braces(&mut s, on, |w| frames.iter().any(|f| r.down.storey(f) == Some(on) && r.along(w, f)));
        }
        r.fill(&mut s);
        out.push(s);
    }

    // Structure no sheet found a use for goes where it would be looked for.
    for t in model.things.iter().filter(|t| structural(t)) {
        if out.iter().any(|s| s.has(&t.id)) {
            continue;
        }
        let on = r.down.storey(&t.id);
        if on.is_some_and(|f| r.in_trusses(f)) {
            continue;
        }
        let deep = is_footing(t) || on == Some(low) && crawl;
        let at = out.iter().rposition(|s| match &s.about {
            About::Foundation(_) => deep,
            About::Floor { on: o, .. } => !deep && Some(o) == on,
            About::Roof => !deep && frames.iter().any(|x| r.down.storey(x) == on),
        });
        let at = at.unwrap_or(if deep { 0 } else { out.len() - 1 });
        out[at].add(&t.id, Why::Loose);
    }

    for s in &mut out {
        let Some(p) = picks.get(&s.about.key()) else { continue };
        for id in p.show.iter().filter(|id| model.get(id).is_some()) {
            s.add(id, Why::Asked);
        }
        let (gone, kept) = std::mem::take(&mut s.shown).into_iter().partition(|x| p.hide.contains(&x.id));
        (s.hidden, s.shown) = (gone, kept);
    }
    out
}

/// What the rule says of a thing, in words.
pub fn because(model: &Model, s: &Shown) -> String {
    let name = |id: &ThingId| model.get(id).map(|t| t.name.clone()).unwrap_or_default();
    match &s.why {
        Why::Frames => "It is the framing this sheet is about.".into(),
        Why::Holds(id) => format!("It holds up {}.", name(id)),
        Why::Braces => "It braces what this sheet is about.".into(),
        Why::In(id) => format!("It is in {}, which is on this sheet.", name(id)),
        Why::Lands(id) => format!("It stands on the floor above and lands on {}.", name(id)),
        Why::Loose => "SES cannot tell what it holds up. Check that it reaches what it should carry.".into(),
        Why::Asked => "You asked for it.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_system::{Body, Level, Place};
    use ses_units::Length;

    /// A thing on top of `on`: its box in plan and its bottom and top, ft.
    fn thing(id: &str, kind: &str, on: &str, at: [f64; 4], z: [f64; 2], props: &[(&str, &str)]) -> Thing {
        let l = |v: f64| Length::from_in_f64(v * 12.0);
        let mut t = Thing::new(id, kind, Level::Element);
        t.name = id.into();
        t.parent = Some(ThingId::new(on));
        t.body = Body::new_box(l(at[2] - at[0]), l(at[3] - at[1]), l(z[1] - z[0]));
        t.place = Some(Place { on: ThingId::new(on), face: "top".into(), at: [l(at[0]), l(at[1])], gap: l(z[0]), turn: 0, flip: false, locked: false });
        t.props = props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        t
    }

    /// A 20 x 24 ft house on a stem wall foundation, trusses front to back.
    /// The back wall has a window up high with a header over it.
    fn house() -> Model {
        let bears = [("bearing", "true")];
        let mut low = thing("fdn", "foundation", "", [0.0, 0.0, 20.0, 24.0], [0.0, 0.5], &[]);
        (low.parent, low.place) = (None, None);
        Model {
            things: vec![
                low,
                thing("ftg", "support/footing", "fdn", [0.0, -0.5, 20.0, 0.5], [-1.5, -0.5], &[]),
                thing("lost pad", "support/footing", "fdn", [8.0, 5.0, 10.0, 7.0], [-1.5, -0.5], &[]),
                thing("stem front", "support/stem-wall", "fdn", [0.0, -0.25, 20.0, 0.25], [0.0, 8.0], &bears),
                thing("stem back", "support/stem-wall", "fdn", [0.0, 23.75, 20.0, 24.25], [0.0, 8.0], &bears),
                thing("main", "floor", "fdn", [0.0, 0.0, 20.0, 24.0], [8.0, 9.0], &[]),
                thing("front", "wall", "main", [0.0, -0.25, 20.0, 0.25], [0.0, 9.0], &bears),
                thing("back", "wall", "main", [0.0, 23.75, 20.0, 24.25], [0.0, 9.0], &bears),
                thing("side", "wall", "main", [-0.25, 0.5, 0.25, 23.5], [0.0, 9.0], &[("bearing", "false"), ("shear", "true")]),
                thing("partition", "wall", "main", [0.0, 11.75, 20.0, 12.25], [0.0, 9.0], &[("bearing", "false")]),
                thing("high window", "filler/window", "back", [6.0, 0.0, 10.0, 0.5], [-2.5, -1.0], &[]),
                thing("header", "member/beam/header", "back", [5.8, 0.0, 10.2, 0.5], [-1.0, 0.0], &[]),
                thing("bay", "member/truss", "main", [1.0, -1.0, 19.0, 25.0], [9.0, 10.0], &[("span", "y"), ("spacing_in", "24"), ("what", "truss")]),
            ],
        }
    }

    fn drawn(m: &Model, picks: &BTreeMap<String, Pick>) -> Vec<Sheet> {
        sheets(m, &ses_system::solve(m, &ses_system::builtin().unwrap()), picks)
    }

    fn why<'a>(s: &'a [Sheet], about: &str, id: &str) -> Option<&'a Why> {
        s.iter().find(|s| s.about.key() == about).unwrap().shown.iter().find(|s| s.id.as_str() == id).map(|s| &s.why)
    }

    #[test]
    fn a_roof_sheet_shows_what_holds_the_roof_and_no_more() {
        let s = drawn(&house(), &BTreeMap::new());
        let on = |id: &str| why(&s, "roof", id);
        assert_eq!(on("bay"), Some(&Why::Frames));
        assert_eq!(on("front"), Some(&Why::Holds("bay".into())));
        assert_eq!(on("side"), Some(&Why::Braces));
        // No cut: the window is high in the wall and still shows.
        assert_eq!(on("high window"), Some(&Why::In("back".into())));
        assert_eq!(on("header"), Some(&Why::In("back".into())));
        assert_eq!(on("partition"), None);
        assert_eq!(on("stem front"), None, "the foundation has a sheet of its own");
    }

    #[test]
    fn the_foundation_takes_it_to_the_ground_and_says_what_it_cannot_place() {
        let s = drawn(&house(), &BTreeMap::new());
        let on = |id: &str| why(&s, "foundation", id);
        assert_eq!(on("stem front"), Some(&Why::Holds("front".into())));
        assert_eq!(on("ftg"), Some(&Why::Holds("stem front".into())));
        assert_eq!(on("lost pad"), Some(&Why::Loose));
        assert_eq!((on("front"), on("high window")), (None, None));
    }

    #[test]
    fn a_floor_split_at_a_step_is_on_one_sheet() {
        let mut m = house();
        let high = thing("main high", "floor", "fdn", [20.0, 0.0, 30.0, 24.0], [9.0, 10.0], &[]);
        let bears = [("bearing", "true")];
        m.things.extend([
            thing("stem high", "support/stem-wall", "fdn", [20.0, -0.25, 30.0, 0.25], [0.0, 9.0], &bears),
            high,
            thing("front high", "wall", "main high", [0.0, -0.25, 10.0, 0.25], [0.0, 9.0], &bears),
        ]);
        let s = drawn(&m, &BTreeMap::new());
        assert_eq!(s.iter().filter(|s| s.about.key() == "foundation").count(), 1);
        assert_eq!(why(&s, "foundation", "stem front"), Some(&Why::Holds("front".into())));
        assert_eq!(why(&s, "foundation", "stem high"), Some(&Why::Holds("front high".into())));
    }

    #[test]
    fn a_piece_of_the_lowest_floor_is_not_a_storey_over_it() {
        let mut m = house();
        // A slab house: no foundation under it, and a garage 1 ft down.
        m.things.retain(|t| !["fdn", "ftg", "lost pad", "stem front", "stem back"].contains(&t.id.as_str()));
        m.things.iter_mut().find(|t| t.id.as_str() == "main").unwrap().place = None;
        m.things.push(thing("garage", "floor", "main", [20.0, 0.0, 40.0, 24.0], [-2.0, -1.0], &[("piece_of", "main")]));
        m.things.push(thing("garage pad", "support/footing", "garage", [1.0, -1.0, 21.0, 1.0], [-2.0, -1.0], &[]));
        m.things.push(thing("garage front", "wall", "garage", [0.0, -0.25, 20.0, 0.25], [0.0, 10.0], &[("bearing", "true")]));
        let s = drawn(&m, &BTreeMap::new());
        assert_eq!(s.iter().map(|s| s.about.key()).collect::<Vec<_>>(), ["foundation", "roof"]);
        assert_eq!(why(&s, "foundation", "garage pad"), Some(&Why::Holds("garage front".into())));
    }

    #[test]
    fn a_person_shows_and_hides_on_one_sheet() {
        let pick = Pick { show: ["partition".into()].into(), hide: ["header".into()].into(), trace: Vec::new() };
        let s = drawn(&house(), &[("roof".to_string(), pick)].into());
        assert_eq!(why(&s, "roof", "partition"), Some(&Why::Asked));
        assert_eq!(why(&s, "roof", "header"), None);
        let roof = s.iter().find(|s| s.about == About::Roof).unwrap();
        assert_eq!(roof.hidden, [Shown { id: "header".into(), why: Why::In("back".into()) }]);
        assert_eq!(why(&s, "foundation", "partition"), None);
    }
}
