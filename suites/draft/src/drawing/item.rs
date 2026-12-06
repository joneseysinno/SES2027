//! Library items: an assembly, element or part described once with
//! parameters and boundary functions, placed many times.
//!
//! Words (IFC): an **assembly** (floor, deck, wall, roof) is made of
//! **elements** (joist, stud, beam, post, sheathing); an element is made of
//! **parts** (one ply of a built-up beam, one top plate). A piece's box is
//! written in the item's own axes: x along its length, y across, z up, with
//! z = 0 the face it bears on (the underside of a floor's joists, the
//! bottom of a wall's sole plate, a roof's bearing line).

use serde::{Deserialize, Serialize};

use super::expr::{Env, Expr, eval};
use crate::geom::*;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Assembly,
    Element,
    Part,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Assembly, Level::Element, Level::Part];
    pub fn label(self) -> &'static str {
        match self {
            Level::Assembly => "Assembly",
            Level::Element => "Element",
            Level::Part => "Part",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Floor,
    Deck,
    Wall,
    Roof,
    Beam,
    Post,
    Footing,
    Other,
}

impl Category {
    pub const ALL: [Category; 8] = [
        Category::Floor,
        Category::Deck,
        Category::Wall,
        Category::Roof,
        Category::Beam,
        Category::Post,
        Category::Footing,
        Category::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Category::Floor => "Floor",
            Category::Deck => "Deck",
            Category::Wall => "Wall",
            Category::Roof => "Roof",
            Category::Beam => "Beam",
            Category::Post => "Post",
            Category::Footing => "Footing",
            Category::Other => "Other",
        }
    }
    /// Floors, decks and roofs are the horizontal systems a storey is
    /// named after; everything else holds them up or stands on them.
    pub fn horizontal(self) -> bool {
        matches!(self, Category::Floor | Category::Deck | Category::Roof)
    }
}

/// What a piece is to the building. Only structural pieces set heights:
/// finishes (flooring, ceiling, drywall) are put on last and never move
/// what sits on the item.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Structural,
    Finish,
    Other,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::Structural, Role::Finish, Role::Other];
    pub fn label(self) -> &'static str {
        match self {
            Role::Structural => "Structural",
            Role::Finish => "Finish",
            Role::Other => "Other",
        }
    }
}

/// How a piece is drawn in a plan (office spec: joists dashed, beams and
/// posts shaded, sheathing not drawn over the framing).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Draw {
    #[default]
    Line,
    Dashed,
    Shaded,
    Hidden,
}

impl Draw {
    pub const ALL: [Draw; 4] = [Draw::Line, Draw::Dashed, Draw::Shaded, Draw::Hidden];
    pub fn label(self) -> &'static str {
        match self {
            Draw::Line => "Line",
            Draw::Dashed => "Dashed",
            Draw::Shaded => "Shaded",
            Draw::Hidden => "Hidden in plan",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    /// A number or a formula over the parameters above it.
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

impl Param {
    pub fn new(name: &str, value: &str, label: &str) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            label: label.into(),
        }
    }
}

/// One record for a row of equal pieces ("patterns are one record").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Repeat {
    pub count: String,
    /// Offset from one piece to the next.
    pub step: [String; 3],
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Piece {
    pub name: String,
    pub level: Level,
    #[serde(default)]
    pub role: Role,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// The element this part belongs to (a ply of a beam). A part follows
    /// its element's repeat and its `when`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// Corner of the box, before tilt and spin.
    pub at: [String; 3],
    /// Length (x), width (y), depth (z).
    pub size: [String; 3],
    /// Degrees about the piece's own x axis at `at` (raises +y toward +z):
    /// rafters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt: Option<String>,
    /// Degrees about z at `at`, counterclockwise from above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Kept only when this evaluates to non-zero (optional finishes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    #[serde(default, skip_serializing_if = "is_line")]
    pub draw: Draw,
}

fn is_line(d: &Draw) -> bool {
    *d == Draw::Line
}

impl Piece {
    pub fn new(name: &str, level: Level, at: [&str; 3], size: [&str; 3]) -> Self {
        Self {
            name: name.into(),
            level,
            role: Role::Structural,
            material: String::new(),
            of: None,
            at: at.map(String::from),
            size: size.map(String::from),
            tilt: None,
            spin: None,
            repeat: None,
            when: None,
            draw: Draw::Line,
        }
    }
    pub fn role(mut self, r: Role) -> Self {
        self.role = r;
        self
    }
    pub fn material(mut self, m: &str) -> Self {
        self.material = m.into();
        self
    }
    pub fn of(mut self, e: &str) -> Self {
        self.of = Some(e.into());
        self
    }
    pub fn tilt(mut self, t: &str) -> Self {
        self.tilt = Some(t.into());
        self
    }
    pub fn repeat(mut self, count: &str, step: [&str; 3]) -> Self {
        self.repeat = Some(Repeat {
            count: count.into(),
            step: step.map(String::from),
        });
        self
    }
    pub fn when(mut self, w: &str) -> Self {
        self.when = Some(w.into());
        self
    }
    pub fn draw(mut self, d: Draw) -> Self {
        self.draw = d;
        self
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    /// Stable library key ("floor-tji").
    pub key: String,
    pub name: String,
    pub level: Level,
    pub category: Category,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub params: Vec<Param>,
    pub pieces: Vec<Piece>,
}

/// A box in some axes: `origin` plus `size` along the unit axes `u v w`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Boxed {
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub w: V3,
    pub size: V3,
}

impl Boxed {
    pub fn corners(&self) -> [V3; 8] {
        let mut out = [[0.0; 3]; 8];
        for (k, c) in out.iter_mut().enumerate() {
            let a = if k & 1 == 1 { self.size[0] } else { 0.0 };
            let b = if k & 2 == 2 { self.size[1] } else { 0.0 };
            let d = if k & 4 == 4 { self.size[2] } else { 0.0 };
            *c = add(
                add(add(self.origin, scale(self.u, a)), scale(self.v, b)),
                scale(self.w, d),
            );
        }
        out
    }

    pub fn bounds(&self) -> Aabb {
        Aabb::of_points(self.corners())
    }

    /// Rotate about z by `deg` around the world origin, then move by `t`.
    pub fn placed(&self, deg: f64, t: V3) -> Boxed {
        let r = |p: V3| rot_z(p, deg);
        Boxed {
            origin: add(r(self.origin), t),
            u: r(self.u),
            v: r(self.v),
            w: r(self.w),
            size: self.size,
        }
    }

    /// The six faces as corner loops with outward normals.
    pub fn faces(&self) -> [([V3; 4], V3); 6] {
        let c = self.corners();
        let (u, v, w) = (self.u, self.v, self.w);
        [
            ([c[0], c[2], c[6], c[4]], scale(u, -1.0)),
            ([c[1], c[3], c[7], c[5]], u),
            ([c[0], c[1], c[5], c[4]], scale(v, -1.0)),
            ([c[2], c[3], c[7], c[6]], v),
            ([c[0], c[1], c[3], c[2]], scale(w, -1.0)),
            ([c[4], c[5], c[7], c[6]], w),
        ]
    }
}

pub fn rot_z(p: V3, deg: f64) -> V3 {
    let (s, c) = deg.to_radians().sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
}

fn rot_x(p: V3, deg: f64) -> V3 {
    let (s, c) = deg.to_radians().sin_cos();
    [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c]
}

/// One expanded piece, in the item's axes.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalSolid {
    /// "Joists #3", "Beam / Ply 2".
    pub key: String,
    pub piece: String,
    pub level: Level,
    pub role: Role,
    pub material: String,
    pub draw: Draw,
    pub of: Option<String>,
    pub shape: Boxed,
}

/// What an item expands to for one set of parameter values.
#[derive(Clone, Debug, Default)]
pub struct Expanded {
    pub env: Env,
    pub solids: Vec<LocalSolid>,
}

/// Most pieces a single item may expand to.
pub const MAX_PIECES: usize = 4000;

impl Item {
    /// Parameter values, in order, with `set` replacing defaults (a value
    /// may be a formula over the parameters above it).
    pub fn env(&self, set: &std::collections::BTreeMap<String, String>) -> Result<Env, String> {
        let mut env = Env::new();
        for p in &self.params {
            let src = set.get(&p.name).unwrap_or(&p.value);
            let v = eval(src, &env).map_err(|e| format!("{}: {e}", p.name))?;
            env.insert(p.name.clone(), v);
        }
        Ok(env)
    }

    pub fn param(&self, name: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name == name)
    }

    /// The rules a stored item keeps.
    pub fn check(&self) -> Result<(), String> {
        if self.key.trim().is_empty() || self.name.trim().is_empty() {
            return Err("An item needs a key and a name".into());
        }
        if self.pieces.is_empty() {
            return Err(format!("{} has no pieces", self.name));
        }
        let mut seen = std::collections::BTreeSet::new();
        for p in &self.params {
            if p.name.is_empty()
                || !p.name.chars().all(|c| c.is_alphanumeric() || c == '_')
                || p.name.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                return Err(format!(
                    "\"{}\" is not a parameter name (letters, digits and _)",
                    p.name
                ));
            }
            if p.name == "i" || p.name == "pi" || !seen.insert(p.name.as_str()) {
                return Err(format!("Parameter {} is used twice or reserved", p.name));
            }
        }
        let mut names = std::collections::BTreeSet::new();
        for p in &self.pieces {
            if p.name.trim().is_empty() || !names.insert(p.name.as_str()) {
                return Err(format!(
                    "Every piece needs its own name ({} repeats or is blank)",
                    p.name
                ));
            }
        }
        for p in &self.pieces {
            if let Some(of) = &p.of {
                let parent = self
                    .pieces
                    .iter()
                    .find(|q| &q.name == of)
                    .ok_or_else(|| format!("{}: there is no element {of}", p.name))?;
                if parent.of.is_some() {
                    return Err(format!("{}: {of} is itself part of another piece", p.name));
                }
            }
        }
        self.expand(&Default::default()).map(|_| ())
    }

    /// Expand every piece with these parameter overrides.
    pub fn expand(
        &self,
        set: &std::collections::BTreeMap<String, String>,
    ) -> Result<Expanded, String> {
        let env = self.env(set)?;
        let mut out = Vec::new();
        for p in &self.pieces {
            // An element made of parts is drawn as its parts.
            if p.of.is_none()
                && self
                    .pieces
                    .iter()
                    .any(|q| q.of.as_deref() == Some(p.name.as_str()))
            {
                continue;
            }
            let parent =
                p.of.as_ref()
                    .and_then(|o| self.pieces.iter().find(|q| &q.name == o));
            // A part repeats with its element and is dropped with it.
            let (pcount, pstep) = match parent {
                Some(e) => {
                    if !when(e, &env)? {
                        continue;
                    }
                    reps(e, &env)?
                }
                None => (1, [0.0; 3]),
            };
            if !when(p, &env)? {
                continue;
            }
            let (n, step) = reps(p, &env)?;
            for k in 0..pcount {
                for j in 0..n {
                    let mut e = env.clone();
                    e.insert("i".into(), if p.repeat.is_some() { j } else { k } as f64);
                    let ctx = |what: &str, s: &str| format!("{} {what} \"{s}\"", p.name);
                    let num = |s: &String, what: &str| {
                        eval(s, &e).map_err(|x| format!("{}: {x}", ctx(what, s)))
                    };
                    let at = [
                        num(&p.at[0], "x")?,
                        num(&p.at[1], "y")?,
                        num(&p.at[2], "z")?,
                    ];
                    let size = [
                        num(&p.size[0], "length")?,
                        num(&p.size[1], "width")?,
                        num(&p.size[2], "depth")?,
                    ];
                    if size.iter().any(|s| *s <= 0.0) {
                        // A zero-size piece (a finish set to 0") is left out.
                        continue;
                    }
                    let tilt = p
                        .tilt
                        .as_ref()
                        .map(|t| num(t, "tilt"))
                        .transpose()?
                        .unwrap_or(0.0);
                    let spin = p
                        .spin
                        .as_ref()
                        .map(|t| num(t, "spin"))
                        .transpose()?
                        .unwrap_or(0.0);
                    let off = add(scale(pstep, k as f64), scale(step, j as f64));
                    let r = |a: V3| rot_z(rot_x(a, tilt), spin);
                    let shape = Boxed {
                        origin: add(at, off),
                        u: r([1.0, 0.0, 0.0]),
                        v: r([0.0, 1.0, 0.0]),
                        w: r([0.0, 0.0, 1.0]),
                        size,
                    };
                    let me = if n > 1 {
                        format!("{} #{}", p.name, j + 1)
                    } else {
                        p.name.clone()
                    };
                    let key = match &p.of {
                        Some(of) if pcount > 1 => format!("{of} #{} / {me}", k + 1),
                        Some(of) => format!("{of} / {me}"),
                        None => me,
                    };
                    out.push(LocalSolid {
                        key,
                        piece: p.name.clone(),
                        level: p.level,
                        role: p.role,
                        material: p.material.clone(),
                        draw: p.draw,
                        of: p.of.clone(),
                        shape,
                    });
                    if out.len() > MAX_PIECES {
                        return Err(format!(
                            "{} makes more than {MAX_PIECES} pieces; check the spacing",
                            self.name
                        ));
                    }
                }
            }
        }
        Ok(Expanded { env, solids: out })
    }

    /// Every formula in the item parses (used by the editor to point at the
    /// field that is wrong).
    pub fn formulas(&self) -> Vec<(String, String)> {
        let mut v = Vec::new();
        for p in &self.pieces {
            for s in
                p.at.iter()
                    .chain(&p.size)
                    .chain(p.tilt.iter())
                    .chain(p.spin.iter())
                    .chain(p.when.iter())
            {
                v.push((p.name.clone(), s.clone()));
            }
            if let Some(r) = &p.repeat {
                v.push((p.name.clone(), r.count.clone()));
                r.step
                    .iter()
                    .for_each(|s| v.push((p.name.clone(), s.clone())));
            }
        }
        v
    }
}

fn when(p: &Piece, env: &Env) -> Result<bool, String> {
    match &p.when {
        None => Ok(true),
        Some(w) if w.trim().is_empty() => Ok(true),
        Some(w) => Ok(eval(w, env).map_err(|e| format!("{} when: {e}", p.name))? != 0.0),
    }
}

fn reps(p: &Piece, env: &Env) -> Result<(usize, V3), String> {
    match &p.repeat {
        None => Ok((1, [0.0; 3])),
        Some(r) => {
            let mut e = env.clone();
            e.insert("i".into(), 0.0);
            let c = eval(&r.count, &e).map_err(|x| format!("{} count: {x}", p.name))?;
            if !(0.0..=MAX_PIECES as f64).contains(&c) {
                return Err(format!("{}: {c} pieces is out of range", p.name));
            }
            let s = |k: usize| eval(&r.step[k], &e).map_err(|x| format!("{} step: {x}", p.name));
            Ok((c.round() as usize, [s(0)?, s(1)?, s(2)?]))
        }
    }
}

/// Names a formula reads, for the editor's hints.
pub fn reads(s: &str) -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(e) = Expr::parse(s) {
        e.names(&mut v);
    }
    v
}
