//! A drawing: library items placed in a project, related by "sits on".
//!
//! Nothing here holds an elevation that could go stale. An item that sits
//! on others starts at the highest structural top among them, so a floor's
//! height follows its walls and the building's height follows its members.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::expr::Env;
use super::item::{Boxed, Category, Item, Level, Role};
use crate::geom::*;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Drawing {
    pub name: String,
    pub items: Vec<Placed>,
}

/// One item placed in a drawing. It carries its own copy of the library
/// item, so a drawing never changes because someone edited the library.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Placed {
    /// Unique in the drawing ("a3").
    pub id: String,
    pub name: String,
    pub item: Item,
    /// Parameter values that differ from the item's (numbers or formulas).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub set: BTreeMap<String, String>,
    /// Plan position of the item's origin, in.
    pub at: [f64; 2],
    /// Elevation of the bearing face when the item sits on nothing, in.
    #[serde(default)]
    pub z: f64,
    /// Degrees counterclockwise from above.
    #[serde(default)]
    pub rot: f64,
    /// The items this one bears on (its load path down).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<String>,
    /// The library item it was placed from (`builtin:floor-tji` or a node).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

impl Placed {
    pub fn new(id: &str, item: Item) -> Self {
        Self {
            id: id.into(),
            name: item.name.clone(),
            item,
            set: BTreeMap::new(),
            at: [0.0, 0.0],
            z: 0.0,
            rot: 0.0,
            on: Vec::new(),
            source: String::new(),
        }
    }
    pub fn at(mut self, x: f64, y: f64) -> Self {
        self.at = [x, y];
        self
    }
    pub fn rot(mut self, r: f64) -> Self {
        self.rot = r;
        self
    }
    pub fn on(mut self, ids: &[&str]) -> Self {
        self.on = ids.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn set(mut self, k: &str, v: &str) -> Self {
        self.set.insert(k.into(), v.into());
        self
    }
    pub fn named(mut self, n: &str) -> Self {
        self.name = n.into();
        self
    }
}

/// A piece where the building puts it.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub key: String,
    pub piece: String,
    pub level: Level,
    pub role: Role,
    pub material: String,
    pub draw: super::item::Draw,
    pub shape: Boxed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub level: Level,
    /// Elevation of the bearing face.
    pub base: f64,
    /// Highest structural face: what an item sitting on this one starts at.
    pub top: f64,
    /// Highest face of anything, finishes included.
    pub finished_top: f64,
    pub bottom: f64,
    /// How `base` was found, for the heights table.
    pub base_from: String,
    pub env: Env,
    pub solids: Vec<Solid>,
    /// Plan outline (structural pieces), world.
    pub plan: Aabb,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub items: Vec<Resolved>,
    pub findings: Vec<String>,
}

impl Drawing {
    pub fn item(&self, id: &str) -> Option<&Placed> {
        self.items.iter().find(|p| p.id == id)
    }

    pub fn next_id(&self) -> String {
        (1..)
            .map(|n| format!("a{n}"))
            .find(|id| self.item(id).is_none())
            .unwrap_or_default()
    }

    pub fn check(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("The drawing needs a name".into());
        }
        if self.items.len() > 2000 {
            return Err("A drawing holds 2000 items at most".into());
        }
        let mut seen = BTreeSet::new();
        for p in &self.items {
            if p.id.trim().is_empty() || !seen.insert(p.id.as_str()) {
                return Err(format!("Item id {} is blank or used twice", p.id));
            }
            if !p.at.iter().chain([&p.z, &p.rot]).all(|v| v.is_finite()) {
                return Err(format!("{}: position must be numbers", p.name));
            }
        }
        for p in &self.items {
            for o in &p.on {
                if o == &p.id {
                    return Err(format!("{} cannot sit on itself", p.name));
                }
                if self.item(o).is_none() {
                    return Err(format!(
                        "{} sits on {o}, which is not in the drawing",
                        p.name
                    ));
                }
            }
        }
        Ok(())
    }

    /// Remove an item and every "sits on" that names it.
    pub fn remove(&mut self, id: &str) {
        self.items.retain(|p| p.id != id);
        for p in &mut self.items {
            p.on.retain(|o| o != id);
        }
    }

    /// Place every item in the building.
    pub fn resolve(&self) -> Model {
        let mut model = Model::default();
        let index: BTreeMap<&str, usize> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i))
            .collect();
        let mut done: Vec<Option<Resolved>> = vec![None; self.items.len()];
        let mut state = vec![0u8; self.items.len()]; // 0 new, 1 visiting, 2 done
        for i in 0..self.items.len() {
            visit(self, i, &index, &mut done, &mut state, &mut model.findings);
        }
        model.items = done.into_iter().flatten().collect();
        model
    }

    /// Four walls standing on the edges of a floor or deck, inside its
    /// outline, each sitting on it. Returns the new ids.
    pub fn walls_around(&mut self, floor: &str, wall: &Item) -> Result<Vec<String>, String> {
        let f = self.item(floor).ok_or("No such floor")?.clone();
        let env = f.item.env(&f.set)?;
        let (l, w) = (
            *env.get("L").ok_or("The floor has no L")?,
            *env.get("W").ok_or("The floor has no W")?,
        );
        let t = wall
            .env(&BTreeMap::new())?
            .get("stud_d")
            .copied()
            .unwrap_or(5.5);
        let local = [
            ("S", [0.0, 0.0], 0.0, l),
            ("E", [l, t], 90.0, w - 2.0 * t),
            ("N", [l, w], 180.0, l),
            ("W", [0.0, w - t], 270.0, w - 2.0 * t),
        ];
        let mut ids = Vec::new();
        for (side, at, rot, len) in local {
            let id = self.next_id();
            let p = rot_z([at[0], at[1], 0.0], f.rot);
            let mut pl = Placed::new(&id, wall.clone())
                .named(&format!(
                    "{} wall {side}",
                    f.name.split(':').next().unwrap_or("").trim()
                ))
                .at(f.at[0] + p[0], f.at[1] + p[1])
                .rot(f.rot + rot)
                .on(&[floor])
                .set("L", &fmt_num(len));
            pl.source = format!("builtin:{}", wall.key);
            self.items.push(pl);
            ids.push(id);
        }
        Ok(ids)
    }
}

fn rot_z(p: V3, deg: f64) -> V3 {
    super::item::rot_z(p, deg)
}

pub fn fmt_num(v: f64) -> String {
    let s = format!("{:.4}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn visit(
    d: &Drawing,
    i: usize,
    index: &BTreeMap<&str, usize>,
    done: &mut Vec<Option<Resolved>>,
    state: &mut Vec<u8>,
    findings: &mut Vec<String>,
) -> Option<(f64, String)> {
    let p = &d.items[i];
    match state[i] {
        2 => return done[i].as_ref().map(|r| (r.top, r.name.clone())),
        1 => {
            findings.push(format!(
                "{} is in a loop of \"sits on\"; it was set on its own elevation",
                p.name
            ));
            return None;
        }
        _ => {}
    }
    state[i] = 1;
    let mut base = p.z;
    let mut from = "set".to_string();
    let mut best: Option<(f64, String)> = None;
    for o in &p.on {
        if let Some(&j) = index.get(o.as_str())
            && let Some((top, name)) = visit(d, j, index, done, state, findings)
            && best.as_ref().is_none_or(|b| top > b.0)
        {
            best = Some((top, name));
        }
    }
    if let Some((top, name)) = best {
        base = top;
        from = format!("on {name}");
    }
    let r = resolve_one(p, base, from);
    if let Some(e) = &r.error {
        findings.push(format!("{}: {e}", p.name));
    }
    state[i] = 2;
    let out = Some((r.top, r.name.clone()));
    done[i] = Some(r);
    out
}

fn resolve_one(p: &Placed, base: f64, base_from: String) -> Resolved {
    let t = [p.at[0], p.at[1], base];
    let (env, solids, error) = match p.item.expand(&p.set) {
        Ok(x) => {
            let solids = x
                .solids
                .into_iter()
                .map(|s| Solid {
                    key: s.key,
                    piece: s.piece,
                    level: s.level,
                    role: s.role,
                    material: s.material,
                    draw: s.draw,
                    shape: s.shape.placed(p.rot, t),
                })
                .collect::<Vec<_>>();
            (x.env, solids, None)
        }
        Err(e) => (Env::new(), Vec::new(), Some(e)),
    };
    let structural: Vec<&Solid> = solids
        .iter()
        .filter(|s| s.role == Role::Structural)
        .collect();
    let pick: Vec<&Solid> = if structural.is_empty() {
        solids.iter().collect()
    } else {
        structural
    };
    let b = pick
        .iter()
        .map(|s| s.shape.bounds())
        .fold(Aabb::EMPTY, Aabb::union);
    let all = solids
        .iter()
        .map(|s| s.shape.bounds())
        .fold(Aabb::EMPTY, Aabb::union);
    let (top, bottom) = if b.is_empty() {
        (base, base)
    } else {
        (b.max[2], b.min[2])
    };
    Resolved {
        id: p.id.clone(),
        name: p.name.clone(),
        category: p.item.category,
        level: p.item.level,
        base,
        top,
        finished_top: if all.is_empty() { top } else { all.max[2] },
        bottom,
        base_from,
        env,
        solids,
        plan: b,
        error,
    }
}

/// One storey of the structural set: a floor, deck or roof and the walls,
/// beams and posts it bears on (followed down until the next horizontal
/// system).
#[derive(Clone, Debug, PartialEq)]
pub struct Storey {
    pub id: String,
    pub name: String,
    pub base: f64,
    pub top: f64,
    /// Elements that hold this system up (bearing, other load path).
    pub supports: Vec<String>,
    /// Walls under the system that hold nothing up: drawn lighter, left out
    /// of the calc package unless turned on.
    pub reference: Vec<String>,
    /// What stands on the system (architectural plan of this storey).
    pub on_it: Vec<String>,
}

impl Model {
    pub fn get(&self, id: &str) -> Option<&Resolved> {
        self.items.iter().find(|r| r.id == id)
    }

    /// Storeys from the bottom up.
    pub fn storeys(&self, d: &Drawing) -> Vec<Storey> {
        let mut out = Vec::new();
        for h in self.items.iter().filter(|r| r.category.horizontal()) {
            let mut supports = Vec::new();
            let mut stack: Vec<String> = d.item(&h.id).map(|p| p.on.clone()).unwrap_or_default();
            while let Some(s) = stack.pop() {
                if supports.contains(&s) {
                    continue;
                }
                let Some(r) = self.get(&s) else { continue };
                if r.category.horizontal() {
                    continue;
                }
                supports.push(s.clone());
                if let Some(p) = d.item(&s) {
                    stack.extend(p.on.iter().cloned());
                }
            }
            let reference = self
                .items
                .iter()
                .filter(|r| r.category == Category::Wall && !supports.contains(&r.id))
                .filter(|r| (r.top - h.base).abs() < 0.5 && overlaps(r.plan, h.plan))
                .map(|r| r.id.clone())
                .collect();
            // Upward: what stands on h, through walls and posts, stopping at
            // the next horizontal system.
            let mut on_it: Vec<String> = Vec::new();
            let mut frontier = vec![h.id.clone()];
            while let Some(x) = frontier.pop() {
                for p in d.items.iter().filter(|p| p.on.contains(&x)) {
                    let Some(r) = self.get(&p.id) else { continue };
                    if r.category.horizontal() || on_it.contains(&p.id) {
                        continue;
                    }
                    on_it.push(p.id.clone());
                    frontier.push(p.id.clone());
                }
            }
            out.push(Storey {
                id: h.id.clone(),
                name: h.name.clone(),
                base: h.base,
                top: h.top,
                supports,
                reference,
                on_it,
            });
        }
        out.sort_by(|a, b| a.base.total_cmp(&b.base).then(a.name.cmp(&b.name)));
        out
    }

    /// Lowest bearing face to highest structural face.
    pub fn height(&self) -> Option<(f64, f64)> {
        let lo = self
            .items
            .iter()
            .map(|r| r.bottom.min(r.base))
            .fold(f64::INFINITY, f64::min);
        let hi = self
            .items
            .iter()
            .map(|r| r.top)
            .fold(f64::NEG_INFINITY, f64::max);
        (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
    }

    pub fn bounds(&self) -> Aabb {
        self.items
            .iter()
            .flat_map(|r| r.solids.iter())
            .map(|s| s.shape.bounds())
            .fold(Aabb::EMPTY, Aabb::union)
    }
}

fn overlaps(a: Aabb, b: Aabb) -> bool {
    !(a.is_empty() || b.is_empty())
        && a.min[0] < b.max[0] + 0.5
        && b.min[0] < a.max[0] + 0.5
        && a.min[1] < b.max[1] + 0.5
        && b.min[1] < a.max[1] + 0.5
}
