//! Moving a placed piece, and reading or changing what holds one (ADR 0140).
//!
//! Dragging a piece moves it over the face it is on. What it was caught by
//! holds a little and then lets go; what was typed or pinned stays. The
//! piece in the hand is the one that changes: Tab asks for the other answer.

use super::snap::{Hand, Spot};
use super::*;
use crate::sets::Common;

/// One thing a picked piece says about itself. A `blank` can be clicked to
/// change it ([`Session::choices`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phrase {
    pub text: String,
    pub blank: Option<Blank>,
    pub pinned: bool,
}

/// The answers a placed piece has that can be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blank {
    Across,
    Along,
    Long,
    Row,
}

impl Blank {
    pub const ALL: [Blank; 4] = [Blank::Across, Blank::Along, Blank::Long, Blank::Row];
    pub fn name(self) -> &'static str {
        match self {
            Blank::Across => "across",
            Blank::Along => "along",
            Blank::Long => "long",
            Blank::Row => "row",
        }
    }
    pub fn from_name(s: &str) -> Option<Blank> {
        Blank::ALL.into_iter().find(|b| b.name() == s)
    }
    fn way(self) -> Option<usize> {
        match self {
            Blank::Across => Some(0),
            Blank::Along => Some(1),
            _ => None,
        }
    }
    fn pin(self) -> Option<usize> {
        match self {
            Blank::Long => Some(2),
            b => b.way(),
        }
    }
}

/// Another answer for a blank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Centered,
    Third,
    Quarter,
    /// Type a distance or a length next.
    Type,
    Pin,
    Unpin,
    /// Keep the place or length it has, but not why.
    LetGo,
}

impl Choice {
    pub const ALL: [Choice; 7] =
        [Choice::Centered, Choice::Third, Choice::Quarter, Choice::Type, Choice::Pin, Choice::Unpin, Choice::LetGo];
    pub fn name(self) -> &'static str {
        match self {
            Choice::Centered => "centered",
            Choice::Third => "third",
            Choice::Quarter => "quarter",
            Choice::Type => "type",
            Choice::Pin => "pin",
            Choice::Unpin => "unpin",
            Choice::LetGo => "let-go",
        }
    }
    pub fn from_name(s: &str) -> Option<Choice> {
        Choice::ALL.into_iter().find(|c| c.name() == s)
    }
    /// As a menu says it.
    pub fn label(self) -> &'static str {
        match self {
            Choice::Centered => "Centered",
            Choice::Third => "A third in",
            Choice::Quarter => "A quarter in",
            Choice::Type => "Type it…",
            Choice::Pin => "Pin it",
            Choice::Unpin => "Unpin it",
            Choice::LetGo => "Let go",
        }
    }
}

impl Session {
    /// The spot a drawn solid is moved by, when it is picked.
    pub(super) fn handle(&self) -> Option<(u32, LVec3)> {
        let p = self.drawing.get(self.selected?)?;
        if self.tool != Tool::Pull || !p.solid() || !matches!(p.shape, Shape::Drawn { .. }) {
            return None;
        }
        let foot = crate::line::foot(p);
        let mid = [0, 1].map(|k| p.at[k] + l((foot[k].low + foot[k].high) / 2.0));
        Some((p.id, self.drawing.plane(p.on)?.point(mid)))
    }

    pub(super) fn handle_at(&self, c: &Controls, px: (f64, f64)) -> Option<Grab> {
        let (piece, at) = self.handle()?;
        let s = c.camera.project(at)?;
        ((s.0 - px.0).hypot(s.1 - px.1) <= POINT_PX).then_some(Grab::Move { piece })
    }

    /// Move `id` over the face it is on, to where the hand is.
    pub(super) fn move_piece(&self, c: &Controls, d: &mut Drawing, id: u32, held: &Held, by: By) -> Result<(), String> {
        let By::Cursor(px) = by else { return Err("Click a distance below to type another".into()) };
        let p = d.get(id).cloned().ok_or("That piece is gone")?;
        let base = d.plane(p.on).ok_or("That face is gone")?;
        // Over the plane through where it was grabbed.
        let plane = Plane { frame: Frame::new(base.frame.rot, held.at) };
        let (from, to) = (meets(c, &plane, held.px).ok_or(AWAY)?, meets(c, &plane, px).ok_or(AWAY)?);
        let by = [to[0] - from[0], to[1] - from[1]];
        let per_px = self.per_px(c, held.at);
        if (0..2).all(|k| p.pins[k]) {
            return Err(format!("{} is pinned here. Click its distances below to unpin it", p.name()));
        }
        if d.between(id) {
            // A row holds on to the ones between its ends, then lets go.
            if by[0].hypot(by[1]) < per_px * 18.0 {
                return Ok(());
            }
            d.part(Common::Even, id);
        }
        let mut raw = [q(p.at[0]) + by[0], q(p.at[1]) + by[1]];
        for k in 0..2 {
            if p.pins[k] {
                raw[k] = q(p.at[k]);
            }
        }
        let step = q(c.snap_step()).max(1.0);
        let spot = self.settle_spot(d, Hand { piece: &p, moving: true, raw, per_px, step, turn: self.turn });
        let row = spot.row.filter(|_| !held.free && !p.pins[0] && !p.pins[1]);
        if let Some(o) = d.get_mut(id) {
            for k in (0..2).filter(|k| !p.pins[*k]) {
                o.at[k] = l(spot.at[k]);
                o.kept[k] = spot.kept[k].filter(|_| !held.free);
            }
        }
        if let Some(row) = row {
            d.join_row(row, id);
        }
        Ok(())
    }

    /// Bring the piece that the end of `id` runs up to along, so that end
    /// is `long` from its start.
    pub(super) fn bring(&self, d: &mut Drawing, id: u32, long: f64) -> Result<(), String> {
        let p = d.get(id).ok_or("That piece is gone")?;
        let to = p.upto.ok_or("It runs up to nothing")?;
        let frame = d.frames().get(&id).copied().unwrap_or_default();
        let by = frame.rot * DVec3::Z * (long - q(p.pull));
        let t = d.get(to.piece).cloned().ok_or("That piece is gone")?;
        let name = self.name_of(to.piece).unwrap_or_default();
        let plane = d.plane(t.on).ok_or("That face is gone")?;
        let go = [by.dot(plane.u()).round(), by.dot(plane.v()).round()];
        if t.thing().is_some() || by.length() > 1.0 && go[0].hypot(go[1]) < by.length() * 0.7 {
            return Err(format!("{name} cannot come along that way"));
        }
        if (0..2).any(|k| t.pins[k] && go[k] != 0.0) {
            return Err(format!("{name} is pinned, so it cannot come along"));
        }
        if by.length() <= 1.0 {
            return Ok(());
        }
        if d.between(t.id) {
            d.part(Common::Even, t.id);
        }
        let at = moved(t.at, go);
        let edge = d.measured_on(&t).and_then(|on| d.field(on)).map(|f| f.kept(at.map(q), [true; 2])).unwrap_or_default();
        if let Some(o) = d.get_mut(t.id) {
            o.at = at;
            for k in (0..2).filter(|k| go[*k] != 0.0) {
                o.kept[k] = edge[k];
            }
        }
        Ok(())
    }

    /// Whether the length of `id` is held by a pin, its own or that of one
    /// that is the same length.
    pub(super) fn length_pinned(d: &Drawing, id: u32) -> bool {
        let pinned = |id: u32| d.get(id).is_some_and(|p| p.pins[2]);
        pinned(id) || d.set_of(Common::Same, id).is_some_and(|s| s.members.iter().any(|m| pinned(*m)))
    }

    /// What the picked piece says about itself, a phrase at a time.
    pub fn sentence(&self, c: &Controls) -> Option<Vec<Phrase>> {
        let p = self.drawing.get(self.selected?).filter(|p| p.solid() && p.thing().is_none() && p.detail().is_none())?;
        let say = |text: String, blank: Option<Blank>| Phrase {
            text,
            blank,
            pinned: blank.and_then(Blank::pin).is_some_and(|k| p.pins[k]),
        };
        let name = |id: u32| self.name_of(id).unwrap_or_default();
        let mut out = vec![say(p.name(), None)];
        let long = c.format.format(p.pull.abs());
        out.push(say(
            match (self.ends_at(p), self.drawing.set_of(Common::Same, p.id)) {
                (Some(to), _) => format!("{long}, {to}"),
                (_, Some(s)) => {
                    let other = s.members.iter().find(|m| **m != p.id).map(|m| name(*m)).unwrap_or_default();
                    match s.members.len() {
                        2 => format!("{long}, same as {other}"),
                        n => format!("{long}, same as {} others", n - 1),
                    }
                }
                _ => format!("{long} long"),
            },
            Some(Blank::Long),
        ));
        // What its size comes to.
        let about = p.about(c.format);
        let sums = about.split(" · ").skip(2).map(|t| say(t.into(), None)).collect::<Vec<_>>();
        if let Some(on) = p.on {
            let on = self.drawing.measured_on(p).unwrap_or(on);
            out.push(say(format!("on {}", name(on.piece)), None));
        }
        if self.drawing.between(p.id) {
            let n = self.drawing.set_of(Common::Even, p.id).map_or(0, |s| s.members.len());
            out.push(say(format!("evenly spaced in a row of {n}"), Some(Blank::Row)));
            out.extend(sums);
            return Some(out);
        }
        for blank in [Blank::Across, Blank::Along] {
            let k = blank.way().unwrap_or_default();
            let words = match p.kept[k] {
                Some(keep) => keep.say(c.format, &name),
                // On open ground there is nothing to measure from.
                None if p.on.is_none() => match p.pins[k] {
                    true => "pinned here".into(),
                    false => "free".into(),
                },
                None => "not kept".into(),
            };
            out.push(say(format!("{words} {}", blank.name()), Some(blank)));
        }
        if let Some(s) = self.drawing.set_of(Common::Even, p.id) {
            out.push(say(format!("at the end of a row of {}", s.members.len()), Some(Blank::Row)));
        }
        out.extend(sums);
        Some(out)
    }

    /// The other answers for a blank of the picked piece.
    pub fn choices(&self, blank: Blank) -> Vec<Choice> {
        let Some(p) = self.selected.and_then(|s| self.drawing.get(s)) else { return Vec::new() };
        let pin = |k: usize| if p.pins[k] { Choice::Unpin } else { Choice::Pin };
        match blank {
            Blank::Row => vec![Choice::LetGo],
            Blank::Long => {
                let mut out = vec![Choice::Type, pin(2)];
                if p.upto.is_some() || self.drawing.set_of(Common::Same, p.id).is_some() {
                    // What it runs up to says how long it is: nothing to pin.
                    out = vec![Choice::Type, Choice::LetGo];
                }
                out
            }
            Blank::Across | Blank::Along => {
                let k = blank.way().unwrap_or_default();
                let mut out = Vec::new();
                if p.on.is_some() {
                    out.extend([Choice::Centered, Choice::Third, Choice::Quarter, Choice::Type]);
                } else if self.partner(p, k).is_some() {
                    out.push(Choice::Type);
                }
                out.push(pin(k));
                if p.kept[k].is_some() {
                    out.push(Choice::LetGo);
                }
                out
            }
        }
    }

    /// The piece on open ground that `p` can be a typed distance from.
    fn partner(&self, p: &Piece, k: usize) -> Option<u32> {
        let line = p.kept[k].and_then(|x| x.with()).or_else(|| p.kept[1 - k].and_then(|x| x.with()));
        let free = |id: &u32| *id != p.id && !self.drawing.leans_on(*id, p.id);
        line.or_else(|| self.awake_in(&self.drawing).into_iter().rev().find(free))
    }

    /// Answer a blank of the picked piece another way: one step of undo.
    /// [`Choice::Type`] waits for the number and Enter.
    pub fn choose(&mut self, c: &mut Controls, blank: Blank, choice: Choice) -> bool {
        if self.held.is_some() || !self.choices(blank).contains(&choice) {
            return false;
        }
        let Some(id) = self.selected else { return false };
        self.said = None;
        self.typed.clear();
        self.last = None;
        self.offer = None;
        if choice == Choice::Type {
            self.asking = Some(blank);
            return true;
        }
        self.asking = None;
        let base = self.drawing.clone();
        let mut d = base.clone();
        let done = (|| {
            let p = d.get(id)?.clone();
            match (choice, blank) {
                (Choice::Pin, b) => d.get_mut(id)?.pins[b.pin()?] = true,
                (Choice::Unpin, b) => d.get_mut(id)?.pins[b.pin()?] = false,
                (Choice::LetGo, Blank::Row) => d.part(Common::Even, id),
                (Choice::LetGo, Blank::Long) => {
                    d.get_mut(id)?.upto = None;
                    d.part(Common::Same, id);
                }
                (Choice::LetGo, b) => {
                    let k = b.way()?;
                    let o = d.get_mut(id)?;
                    (o.kept[k], o.pins[k]) = (None, false);
                }
                (Choice::Centered | Choice::Third | Choice::Quarter, b) => {
                    let k = b.way()?;
                    let of = match choice {
                        Choice::Centered => 2,
                        Choice::Third => 3,
                        _ => 4,
                    };
                    let f = d.measured_on(&p).and_then(|on| d.field(on))?;
                    let s = f.run(p.at.map(q), k)?;
                    // From the edge it is nearer to.
                    let n = if of > 2 && s.to_ahead() < s.to_behind() { of - 1 } else { 1 };
                    let o = d.get_mut(id)?;
                    (o.kept[k], o.pins[k]) = (Some(Keep::Share { n, of }), false);
                }
                (Choice::Type, _) => {}
            }
            Some(())
        })();
        if done.is_none() {
            return false;
        }
        d.fit();
        self.drawing = d;
        self.keep(base);
        self.show(c);
        true
    }

    /// The number typed for the blank that was asked for.
    pub(super) fn answer(&mut self, c: &mut Controls, blank: Blank) -> Result<(), String> {
        let id = self.selected.ok_or("Nothing is picked")?;
        let n = ses_units::parse(&self.typed, c.grid.system).map_err(|e| format!("\"{}\": {e}", self.typed))?;
        let base = self.drawing.clone();
        let mut d = base.clone();
        let p = d.get(id).cloned().ok_or("That piece is gone")?;
        match blank {
            Blank::Row => {}
            Blank::Long => {
                if n <= Length::ZERO {
                    return Err("Type a length more than zero".into());
                }
                let way = if p.pull < Length::ZERO { -1 } else { 1 };
                if let Some(o) = d.get_mut(id) {
                    o.upto = None;
                    o.pins[2] = true;
                }
                d.lengthen(id, n * way);
            }
            Blank::Across | Blank::Along => {
                let k = blank.way().unwrap_or_default();
                if n < Length::ZERO {
                    return Err("Type a distance of zero or more".into());
                }
                let keep = match d.measured_on(&p).and_then(|on| d.field(on)) {
                    Some(f) => {
                        let s = f.run(p.at.map(q), k).ok_or("That face is gone")?;
                        Keep::Offset { high: s.to_ahead() < s.to_behind(), by: n }
                    }
                    None => {
                        let piece = self.partner(&p, k).ok_or("Point at a piece to measure from first")?;
                        self.away_from(&d, &p, piece, k, q(p.at[k]), n)
                    }
                };
                if let Some(o) = d.get_mut(id) {
                    (o.kept[k], o.pins[k]) = (Some(keep), true);
                }
            }
        }
        d.fit();
        d.check()?;
        self.drawing = d;
        self.keep(base);
        Ok(())
    }

    /// `n` from the middle of `piece` to the middle of `p`, on the side of
    /// it where `p` is.
    pub(super) fn away_from(&self, d: &Drawing, p: &Piece, piece: u32, k: usize, at: f64, n: Length) -> Keep {
        let middle = Keep::With { piece, its: Part::Mid, mine: Part::Mid, by: Length::ZERO };
        let zero = d.lined_up(p, k, middle, &d.frames()).map_or(0.0, q);
        Keep::With { piece, its: Part::Mid, mine: Part::Mid, by: if at < zero { -n } else { n } }
    }

    /// Where a click with the tool out would put a piece.
    pub(super) fn place_at(&self, c: &Controls, on: Option<On>, raw: [f64; 2]) -> Spot {
        let mut piece = point(on, [Length::ZERO; 2]);
        if self.tool == Tool::Profile {
            piece.shape = Shape::Named(self.profile.clone());
        }
        let Some(plane) = self.drawing.plane(on) else { return Spot::default() };
        let per_px = self.per_px(c, plane.point(raw.map(l)));
        let step = q(c.snap_step()).max(1.0);
        self.settle_spot(&self.drawing, Hand { piece: &piece, moving: false, raw, per_px, step, turn: self.turn })
    }
}
