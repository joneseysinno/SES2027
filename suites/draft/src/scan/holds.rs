//! What a structural sheet shows (ADR 0165). There is no cut plane. A sheet
//! is about one floor or the roof, and it shows every member and system that
//! holds that up or braces it, down to the next floor, which has a sheet of
//! its own. So a window high in a bearing wall shows, with its header, and a
//! partition does not.
//!
//! The rule walks the built set the way its loads go down
//! ([`Takedown::under`]) and keeps why each thing is there. A person can
//! show anything else, or hide something ([`Pick`]).

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::NodeRef;
use ses_system::{Meaning, Model, Solved, Thing, ThingId};

use super::takedown::{Takedown, any_wall, is_floor, is_header, is_member, is_post, prop};

/// How far past a floor or a roof a wall that braces it may stand, ft.
const REACH: f64 = 2.0;

/// What a sheet is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    /// Everything that takes the building to the ground, under this floor.
    Foundation(ThingId),
    Floor(ThingId),
    Roof,
}

impl About {
    /// How a person's picks name the sheet. It outlives its number.
    pub fn key(&self) -> String {
        match self {
            About::Foundation(_) => "foundation".into(),
            About::Floor(f) => format!("floor:{f}"),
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

    /// The members that make floor `f`, or the roof (`None`).
    fn framing(&self, f: Option<&ThingId>) -> Vec<ThingId> {
        let below = f.and_then(|f| self.down.below(f));
        let bay = |t: &Thing| self.down.bays.iter().find(|b| b.id == t.id);
        self.model
            .things
            .iter()
            .filter(|t| {
                let k = t.kind.as_str();
                let floor_part = k.ends_with("stringer") || k.contains("joist") || prop(t, "what").is_some_and(|w| w.contains("floor")) || (is_header(t) && t.parent.as_ref().is_some_and(|p| is_floor(self.thing(p))) && prop(t, "plan").is_some_and(|p| p.starts_with("floor:")));
                match f {
                    None => match bay(t) {
                        Some(b) => b.roof,
                        None => (k.starts_with("member/truss") || k.contains("rafter") || k == "system/beam") && !floor_part,
                    },
                    Some(f) => {
                        let mine = below.is_some() && self.down.storey(&t.id) == below && self.over(&t.id, f);
                        mine && match bay(t) {
                            Some(b) => !b.roof || b.attic,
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
        let mut next: Vec<ThingId> = from.to_vec();
        while let Some(id) = next.pop() {
            for u in &self.under[&id] {
                if keep(&id, u) && sheet.add(u, Why::Holds(id.clone())) {
                    next.push(u.clone());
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
    let Some(low) = floors.first() else { return Vec::new() };
    let mut out: Vec<Sheet> = Vec::new();
    let blank = |about| Sheet { about, shown: Vec::new(), hidden: Vec::new() };

    // The foundation: what takes the first floor, and all that stands on
    // it, to the ground.
    let first = floors.iter().find(|f| r.down.below(f) == Some(low)).filter(|_| r.thing(low).kind.as_str() == "foundation").unwrap_or(low);
    {
        let mut s = blank(About::Foundation(first.clone()));
        let mut from = r.standing(first);
        from.extend(r.framing(Some(first)));
        r.follow(&mut s, &from, |_, u| is_footing(r.thing(u)) || r.down.storey(u) == Some(low));
        r.braces(&mut s, low, |w| r.along(w, first) && first != low);
        for t in model.things.iter().filter(|t| t.kind.as_str() == "hardware/hold-down" && r.down.storey(&t.id) == Some(low)) {
            s.add(&t.id, Why::Braces);
        }
        r.landing(&mut s, &from);
        r.fill(&mut s);
        out.push(s);
    }

    // Each floor with framing of its own. A slab on the ground has none.
    for f in floors.iter().filter(|f| *f != low) {
        let frames = r.framing(Some(f));
        let Some(on) = r.down.below(f).filter(|_| !frames.is_empty()) else { continue };
        let mut s = blank(About::Floor(f.clone()));
        for id in &frames {
            s.add(id, Why::Frames);
        }
        let stands = r.standing(f);
        let from: Vec<ThingId> = frames.iter().chain(&stands).cloned().collect();
        r.follow(&mut s, &from, |_, u| !is_footing(r.thing(u)) && r.down.storey(u) == Some(on));
        r.braces(&mut s, on, |w| r.along(w, f));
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
        r.follow(&mut s, &frames, |a, b| r.down.storey(a) == r.down.storey(b));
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
        let deep = is_footing(t) || on == Some(low) && first != low;
        let at = out.iter().rposition(|s| match &s.about {
            About::Foundation(_) => deep,
            About::Floor(f) => !deep && r.down.below(f) == on,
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
